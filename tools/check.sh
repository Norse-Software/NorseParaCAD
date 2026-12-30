#!/usr/bin/env bash
# One command for "is the tree healthy": format, lints, tests.
# The library path is cleared so host libraries cannot shadow the toolchain's.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export -n LD_LIBRARY_PATH 2>/dev/null || true
unset LD_LIBRARY_PATH
cargo fmt --all -- --check
# the house icons are generated from their sources: the files must be up to date
python3 -I crates/sf-icons/house/make_icons.py --check
cargo clippy --workspace --all-targets -- -D warnings
# a test that hangs (OpenCASCADE can loop on bad input) must not stall the run
timeout --kill-after=10 1200 cargo test --workspace
# the old copies of the test programs are not wanted any more (see tools/prune-target.sh)
bash tools/prune-target.sh
