#!/usr/bin/env bash
# Finds the items that this branch adds or changes and that have more visibility
# than their uses need. Usage: scripts/lint/visibility.sh [--fix] [--base <commit>] [-- <cargo arguments>]
# Run it with --help for the details.
#
# The tool in tools/visibility links to the compiler, so it needs the rustc-dev
# component of the toolchain in rust-toolchain.toml. This script installs the
# component if it is missing. The tool uses the same target directory as the
# workspace.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if ! rustup component list --installed | grep -q '^rustc-dev'; then
    rustup component add rustc-dev
fi
target_dir="$(scripts/cargo-target-dir)"
# The tool uses unstable compiler crates. RUSTC_BOOTSTRAP lets the stable
# toolchain build it.
RUSTC_BOOTSTRAP=1 cargo build --quiet --locked --manifest-path tools/visibility/Cargo.toml --target-dir "$target_dir"
exec "$target_dir/debug/turso-visibility" "$@"
