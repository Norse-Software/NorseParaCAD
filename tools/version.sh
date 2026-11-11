#!/usr/bin/env bash
# Prints the release version, read from the root Cargo.toml: `version` under [workspace.package]
# (year.month.number, what cargo reports) and `label` under [workspace.metadata.release] (the word
# after it, "alpha" while the program is in alpha). Those two lines are the only place the version
# is kept: the program builds the same text from them (sf_core::DISPLAY_VERSION, see
# crates/sf-core/build.rs).
#
#   tools/version.sh           26.11.1 alpha    what the program shows (About, --version)
#   tools/version.sh --file    26.11.1-alpha    in the AppImage file name
#   tools/version.sh --cargo   26.11.1          the cargo version alone
set -euo pipefail
toml=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/Cargo.toml
value() { # value <section> <key>: the quoted value of <key> in [<section>]
    awk -v sec="[$1]" -v key="$2" '
        /^\[/ { inside = ($0 == sec) }
        inside && $1 == key && $2 == "=" { v = $3; gsub(/"/, "", v); print v; exit }
    ' "$toml"
}
ver=$(value workspace.package version)
label=$(value workspace.metadata.release label)
[ -n "$ver" ] || { echo "ERROR: no version under [workspace.package] in $toml" >&2; exit 1; }
case "${1:-}" in
    --cargo) echo "$ver" ;;
    --file) echo "$ver${label:+-$label}" ;;
    "") echo "$ver${label:+ $label}" ;;
    *) echo "usage: $0 [--file | --cargo]" >&2; exit 2 ;;
esac
