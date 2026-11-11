#!/usr/bin/env bash
# Sign a release for the in-app updater (crates/norse-update), the same way for every Norse app.
#
#   tools/release-sign.sh [<folder>]      default folder: dist/
#
# What it does, in order:
#   1. takes the AppImage of this version from the folder: NorseParaCAD-<tools/version.sh --file>-x86_64.AppImage;
#   2. writes <folder>/SHA256SUMS with its SHA-256 (sha256sum format);
#   3. signs it with the release key: <folder>/SHA256SUMS.sig (Ed25519 over the bytes of SHA256SUMS);
#   4. verifies the signature with the public keys built into crates/norse-update/release-keys.txt, and the hash;
#   5. prints the files to upload to the GitHub release (tag = the version).
#
# The secret key file is $NORSE_RELEASE_KEY, else $XDG_CONFIG_HOME/norse-release/release.key (or
# ~/.config/norse-release/release.key). Only the person who publishes releases has it. The key is only read by the tool
# norse-release, never copied or printed. This builds norse-release once (feature `sign`; it is never part of the program);
# set NORSE_RELEASE_TOOL to use a binary built before.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
case "${1:-}" in
  -h | --help) sed -n '2,17p' "$0"; exit 0 ;;
esac
DIR="${1:-$ROOT/dist}"
[[ -d "$DIR" ]] || { echo "not a folder: $DIR" >&2; exit 2; }
DIR="$(cd "$DIR" && pwd)"

VERSION="$(bash "$ROOT/tools/version.sh" --file)"
APP="NorseParaCAD-$VERSION-x86_64.AppImage"
[[ -f "$DIR/$APP" ]] || { echo "no $APP in $DIR (build it first: tools/container-build.sh or tools/appimage.sh)" >&2; exit 1; }

KEY="${NORSE_RELEASE_KEY:-${XDG_CONFIG_HOME:-$HOME/.config}/norse-release/release.key}"
[[ -f "$KEY" ]] || { echo "no release key at the place NORSE_RELEASE_KEY names (or the default); only the publisher has it" >&2; exit 1; }
export NORSE_RELEASE_KEY="$KEY"

TOOL="${NORSE_RELEASE_TOOL:-}"
if [[ -z "$TOOL" ]]; then
  echo "==> building norse-release"
  (cd "$ROOT" && nice -n 19 flock /tmp/norseparacad-cargo.lock \
    cargo build --release -q -p norse-update --features sign --bin norse-release -j2)
  TOOL="${CARGO_TARGET_DIR:-$ROOT/target}/release/norse-release"
fi
[[ -x "$TOOL" ]] || { echo "norse-release not found: $TOOL" >&2; exit 1; }

echo "==> SHA256SUMS"
(cd "$DIR" && sha256sum "$APP" >SHA256SUMS)
cat "$DIR/SHA256SUMS"

echo "==> signing with key $("$TOOL" pubkey | awk '{print $2}')"
"$TOOL" sign --force "$DIR/SHA256SUMS"

echo "==> verifying"
if "$TOOL" verify --files "$DIR/SHA256SUMS"; then
  echo "    the signature matches a key built into this version of the program"
else
  keys="$(mktemp)"
  trap 'rm -f "$keys"' EXIT
  "$TOOL" pubkey >"$keys"
  "$TOOL" verify --keys "$keys" --files "$DIR/SHA256SUMS"
  echo
  echo "WARNING: the signature is good, but this key is NOT in crates/norse-update/release-keys.txt of this build."
  echo "         Copies built from this tree will refuse to install the update. Add this line to that file and rebuild:"
  echo "         $(cat "$keys")"
fi

echo
echo "==> make a GitHub release with the tag $VERSION (mark it pre-release while the version has a label),"
echo "    and upload these three files to it, unchanged:"
echo "    $DIR/$APP"
echo "    $DIR/SHA256SUMS"
echo "    $DIR/SHA256SUMS.sig"
