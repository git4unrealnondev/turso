//! The facts that the driver writes for each crate that it compiles, and that
//! the command reads.
//!
//! A facts file has one fact on each line, with tab-separated fields. The
//! first line identifies the code of the tool, so that the command does not
//! read the facts of an other version of the tool.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

/// The first line of a facts file. A change to the code of the tool changes
/// it.
const VERSION: &str = concat!(
    "turso-visibility facts ",
    env!("TURSO_VISIBILITY_CODE_HASH")
);

/// The place of a definition: its file, relative to the workspace root, and
/// the byte offset of its name in the file, for example `core/lib.rs:1234`.
/// A crate root has the key `<file>:crate`. The lib build and the test build
/// of a crate give the same key to a definition.
pub(crate) type Key = String;

/// A visibility.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Vis {
    /// `pub`.
    Public,
    /// Visible in the module with this key and in its descendants.
    In(Key),
}

/// A module. The crate root has no parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Module {
    pub(crate) parent: Option<Key>,
    pub(crate) name: String,
}

/// An item or a field that has `pub` in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    /// For example "method `Pager::new`".
    pub(crate) desc: String,
    /// The name of the item. For a trait, also the names of its items: a
    /// method call needs the trait, but code names only the method.
    pub(crate) names: Vec<String>,
    /// The module that contains the item. For a field, the module of the
    /// struct. For an associated item, the module of the `impl` block.
    pub(crate) home: Key,
    pub(crate) vis: Vis,
    /// The file of the item, relative to the workspace root.
    pub(crate) file: String,
    /// The byte range of `pub...` in the file.
    pub(crate) vis_bytes: (usize, usize),
    /// The first and the last line of the declaration, without the body and
    /// without the attributes.
    pub(crate) head_lines: (usize, usize),
    pub(crate) marker: Option<Marker>,
    /// The struct of a field, or the self type of an associated item. Other
    /// crates reach the item only through its container.
    pub(crate) container: Option<Key>,
    /// True if other crates can reach the item. Then `rustc` does not report
    /// the item as unused, even if no code uses it.
    pub(crate) reachable: bool,
    /// True if a build without `cfg(test)` compiles the item.
    pub(crate) in_normal_build: bool,
    /// True if `rustc` counts the item as used even if no code uses it: for
    /// example with `allow(dead_code)` or `#[no_mangle]`.
    pub(crate) always_used: bool,
}

/// A `keep_visibility` attribute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Marker {
    pub(crate) bytes: (usize, usize),
    pub(crate) lines: (usize, usize),
}

/// A lower limit for the visibility of an item, from a rule other than its
/// uses.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Bound {
    /// The item that the bound applies to.
    pub(crate) item: Key,
    pub(crate) at_least: Vis,
    /// The item whose signature uses `item`. The bound is never wider than the
    /// visibility of this item. `None` for a re-export: `pub use` cannot be
    /// wider than the item that it re-exports.
    pub(crate) from: Option<Key>,
}

/// A use of a definition in a module.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Use {
    pub(crate) item: Key,
    pub(crate) module: Key,
    /// False if the use only writes a field. `rustc` does not count a write
    /// as a use for the `dead_code` lint.
    pub(crate) reads: bool,
    /// True if the use is in a build with `cfg(test)`.
    pub(crate) in_test_build: bool,
}

/// A crate, and the code of the crate that the builds do not compile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Crate {
    /// The directory of the package, relative to the workspace root.
    pub(crate) dir: String,
    /// True if other crates can use the crate.
    pub(crate) library: bool,
    /// The names in the code of the crate that the builds do not compile.
    pub(crate) unseen: BTreeSet<String>,
    /// The names in the doctests of the crate.
    pub(crate) doctests: BTreeSet<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) modules: BTreeMap<Key, Module>,
    pub(crate) items: BTreeMap<Key, Item>,
    pub(crate) uses: BTreeSet<Use>,
    pub(crate) bounds: BTreeSet<Bound>,
    /// The crates, by the key of the crate root. The command adds a package
    /// that no build compiled, with the key `<package directory>:package`.
    pub(crate) crates: BTreeMap<Key, Crate>,
    /// The source files that the builds compiled, relative to the workspace
    /// root.
    pub(crate) files: BTreeSet<String>,
    /// The packages that the code of each package can use: its path
    /// dependencies of all kinds, and their dependencies. The command adds
    /// them. They are not in the facts files.
    pub(crate) packages: BTreeMap<String, BTreeSet<String>>,
}

impl Facts {
    pub(crate) fn merge(&mut self, other: Facts) {
        self.modules.extend(other.modules);
        for (key, item) in other.items {
            match self.items.entry(key) {
                Entry::Vacant(entry) => {
                    entry.insert(item);
                }
                // The lib build and the test build of a crate both have the
                // item.
                Entry::Occupied(mut entry) => {
                    let known = entry.get_mut();
                    known.reachable |= item.reachable;
                    known.in_normal_build |= item.in_normal_build;
                    known.always_used |= item.always_used;
                }
            }
        }
        self.uses.extend(other.uses);
        self.bounds.extend(other.bounds);
        // The lib build and the test build of a crate both have the crate.
        for (key, krate) in other.crates {
            let known = self.crates.entry(key).or_default();
            known.dir = krate.dir;
            known.library |= krate.library;
            known.unseen.extend(krate.unseen);
            known.doctests.extend(krate.doctests);
        }
        self.files.extend(other.files);
    }

    pub(crate) fn write(&self, path: &Path) -> std::io::Result<()> {
        let mut out = format!("{VERSION}\n");
        for (key, module) in &self.modules {
            let parent = module.parent.as_deref().unwrap_or("");
            writeln!(out, "mod\t{key}\t{parent}\t{}", module.name).unwrap();
        }
        for (key, item) in &self.items {
            let marker = match &item.marker {
                Some(m) => format!("{}:{}:{}:{}", m.bytes.0, m.bytes.1, m.lines.0, m.lines.1),
                None => String::new(),
            };
            let container = item.container.as_deref().unwrap_or("");
            let flags = flags(&[
                (item.reachable, "reachable"),
                (item.in_normal_build, "normal"),
                (item.always_used, "always-used"),
            ]);
            writeln!(
                out,
                "item\t{key}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{marker}\t{container}\t{flags}\t{}\t{}",
                item.home,
                vis_text(&item.vis),
                item.file,
                item.vis_bytes.0,
                item.vis_bytes.1,
                item.head_lines.0,
                item.head_lines.1,
                item.names.join(","),
                item.desc
            )
            .unwrap();
        }
        for u in &self.uses {
            let flags = flags(&[(u.reads, "reads"), (u.in_test_build, "test")]);
            writeln!(out, "use\t{}\t{}\t{flags}", u.item, u.module).unwrap();
        }
        for bound in &self.bounds {
            let from = bound.from.as_deref().unwrap_or("");
            writeln!(
                out,
                "bound\t{}\t{}\t{from}",
                bound.item,
                vis_text(&bound.at_least)
            )
            .unwrap();
        }
        for (key, krate) in &self.crates {
            let flags = flags(&[(krate.library, "library")]);
            writeln!(out, "crate\t{key}\t{}\t{flags}", krate.dir).unwrap();
            if !krate.unseen.is_empty() {
                writeln!(out, "unseen\t{key}\t{}", join(&krate.unseen)).unwrap();
            }
            if !krate.doctests.is_empty() {
                writeln!(out, "doctests\t{key}\t{}", join(&krate.doctests)).unwrap();
            }
        }
        for file in &self.files {
            writeln!(out, "file\t{file}").unwrap();
        }
        std::fs::write(path, out)
    }

    /// Returns `None` if the file does not exist, or if an other version of
    /// the tool wrote it.
    pub(crate) fn read(path: &Path) -> Option<Facts> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut lines = text.lines();
        if lines.next() != Some(VERSION) {
            return None;
        }
        let mut facts = Facts::default();
        for line in lines {
            let fields: Vec<&str> = line.split('\t').collect();
            facts
                .add(&fields)
                .unwrap_or_else(|| panic!("bad fact in {}: {line}", path.display()));
        }
        Some(facts)
    }

    fn add(&mut self, fields: &[&str]) -> Option<()> {
        match *fields {
            ["mod", key, parent, name] => {
                let parent = (!parent.is_empty()).then(|| parent.to_string());
                let name = name.to_string();
                self.modules
                    .insert(key.to_string(), Module { parent, name });
            }
            ["item", key, home, vis, file, vis_lo, vis_hi, head_first, head_last, marker, container, flags, names, desc] =>
            {
                let marker = if marker.is_empty() {
                    None
                } else {
                    let n: Vec<usize> = marker
                        .split(':')
                        .map(|n| n.parse().ok())
                        .collect::<Option<_>>()?;
                    let [lo, hi, first, last] = n[..] else {
                        return None;
                    };
                    Some(Marker {
                        bytes: (lo, hi),
                        lines: (first, last),
                    })
                };
                let item = Item {
                    desc: desc.to_string(),
                    names: names
                        .split(',')
                        .filter(|name| !name.is_empty())
                        .map(str::to_string)
                        .collect(),
                    home: home.to_string(),
                    vis: parse_vis(vis),
                    file: file.to_string(),
                    vis_bytes: (vis_lo.parse().ok()?, vis_hi.parse().ok()?),
                    head_lines: (head_first.parse().ok()?, head_last.parse().ok()?),
                    marker,
                    container: (!container.is_empty()).then(|| container.to_string()),
                    reachable: has_flag(flags, "reachable"),
                    in_normal_build: has_flag(flags, "normal"),
                    always_used: has_flag(flags, "always-used"),
                };
                self.items.insert(key.to_string(), item);
            }
            ["use", item, module, flags] => {
                let (item, module) = (item.to_string(), module.to_string());
                let (reads, in_test_build) = (has_flag(flags, "reads"), has_flag(flags, "test"));
                self.uses.insert(Use {
                    item,
                    module,
                    reads,
                    in_test_build,
                });
            }
            ["bound", item, at_least, from] => {
                let from = (!from.is_empty()).then(|| from.to_string());
                let item = item.to_string();
                self.bounds.insert(Bound {
                    item,
                    at_least: parse_vis(at_least),
                    from,
                });
            }
            ["crate", key, dir, flags] => {
                let krate = self.crates.entry(key.to_string()).or_default();
                krate.dir = dir.to_string();
                krate.library = has_flag(flags, "library");
            }
            ["unseen", key, names] => {
                let krate = self.crates.entry(key.to_string()).or_default();
                krate.unseen.extend(names.split(' ').map(str::to_string));
            }
            ["doctests", key, names] => {
                let krate = self.crates.entry(key.to_string()).or_default();
                krate.doctests.extend(names.split(' ').map(str::to_string));
            }
            ["file", file] => {
                self.files.insert(file.to_string());
            }
            _ => return None,
        }
        Some(())
    }
}

/// The names, separated by spaces.
fn join(names: &BTreeSet<String>) -> String {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    names.join(" ")
}

/// The names of the true flags, separated by commas.
fn flags(flags: &[(bool, &str)]) -> String {
    let names: Vec<&str> = flags
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| *name)
        .collect();
    names.join(",")
}

fn has_flag(flags: &str, name: &str) -> bool {
    flags.split(',').any(|flag| flag == name)
}

fn vis_text(vis: &Vis) -> &str {
    match vis {
        Vis::Public => "pub",
        Vis::In(module) => module,
    }
}

fn parse_vis(text: &str) -> Vis {
    match text {
        "pub" => Vis::Public,
        module => Vis::In(module.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_the_same_facts() {
        let mut facts = Facts::default();
        let root = "a/lib.rs:crate".to_string();
        let module = Module {
            parent: None,
            name: "crate".into(),
        };
        facts.modules.insert(root.clone(), module);
        let module = Module {
            parent: Some(root.clone()),
            name: "m".into(),
        };
        facts.modules.insert("a/lib.rs:10".into(), module);
        let item = Item {
            desc: "function `m::f`".into(),
            names: vec!["f".into()],
            home: "a/lib.rs:10".into(),
            vis: Vis::Public,
            file: "a/lib.rs".into(),
            vis_bytes: (20, 23),
            head_lines: (3, 4),
            marker: Some(Marker {
                bytes: (5, 15),
                lines: (2, 2),
            }),
            container: None,
            reachable: true,
            in_normal_build: false,
            always_used: true,
        };
        facts.items.insert("a/lib.rs:20".into(), item.clone());
        let container = Some("a/lib.rs:20".into());
        let item = Item {
            marker: None,
            vis: Vis::In(root.clone()),
            container,
            in_normal_build: true,
            always_used: false,
            ..item
        };
        facts.items.insert("a/lib.rs:40".into(), item);
        let (item, module) = ("a/lib.rs:20".to_string(), root.clone());
        facts.uses.insert(Use {
            item: item.clone(),
            module: module.clone(),
            reads: true,
            in_test_build: false,
        });
        facts.uses.insert(Use {
            item,
            module,
            reads: false,
            in_test_build: true,
        });
        let from = Some("a/lib.rs:40".into());
        let at_least = Vis::In(root.clone());
        facts.bounds.insert(Bound {
            item: "a/lib.rs:20".into(),
            at_least,
            from,
        });
        facts.bounds.insert(Bound {
            item: "a/lib.rs:20".into(),
            at_least: Vis::Public,
            from: None,
        });
        let krate = Crate {
            dir: "a".into(),
            library: true,
            unseen: ["g".to_string(), "h".to_string()].into(),
            doctests: ["f".to_string()].into(),
        };
        facts.crates.insert(root.clone(), krate);
        let krate = Crate {
            dir: String::new(),
            library: false,
            ..Crate::default()
        };
        facts.crates.insert("main.rs:crate".into(), krate);
        facts.files.insert("a/lib.rs".into());

        let dir = std::env::temp_dir().join(format!("turso-visibility-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.facts");
        facts.write(&path).unwrap();
        assert_eq!(Facts::read(&path), Some(facts));
        std::fs::write(&path, "turso-visibility facts 0\n").unwrap();
        assert_eq!(Facts::read(&path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn merges_the_flags_of_an_item_from_two_builds() {
        let item = Item {
            desc: "function `f`".into(),
            names: vec!["f".into()],
            home: "a/lib.rs:crate".into(),
            vis: Vis::Public,
            file: "a/lib.rs".into(),
            vis_bytes: (0, 3),
            head_lines: (1, 1),
            marker: None,
            container: None,
            reachable: false,
            in_normal_build: true,
            always_used: false,
        };
        let mut facts = Facts::default();
        facts.items.insert("a/lib.rs:7".into(), item.clone());
        let mut test_build = Facts::default();
        let test_item = Item {
            reachable: true,
            in_normal_build: false,
            always_used: true,
            ..item.clone()
        };
        test_build.items.insert("a/lib.rs:7".into(), test_item);
        facts.merge(test_build);
        assert_eq!(
            facts.items["a/lib.rs:7"],
            Item {
                reachable: true,
                always_used: true,
                ..item
            }
        );
    }

    #[test]
    fn merges_a_crate_from_two_builds() {
        let lib = Crate {
            dir: "a".into(),
            library: true,
            unseen: ["f".to_string()].into(),
            doctests: ["d".to_string()].into(),
        };
        let mut facts = Facts::default();
        facts.crates.insert("a/lib.rs:crate".into(), lib);
        // The test build of a library is not a library, and it has other code
        // with `cfg`.
        let test = Crate {
            dir: "a".into(),
            library: false,
            unseen: ["g".to_string()].into(),
            doctests: Default::default(),
        };
        let mut test_build = Facts::default();
        test_build.crates.insert("a/lib.rs:crate".into(), test);
        facts.merge(test_build);
        let expected = Crate {
            dir: "a".into(),
            library: true,
            unseen: ["f".to_string(), "g".to_string()].into(),
            doctests: ["d".to_string()].into(),
        };
        assert_eq!(facts.crates["a/lib.rs:crate"], expected);
    }
}
