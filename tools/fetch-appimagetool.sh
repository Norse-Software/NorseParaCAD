#!/usr/bin/env bash
# Downloads appimagetool (the program that turns an AppDir into one AppImage file) into
# third_party/appimagetool/ and checks it against the SHA-256 in tools/appimagetool.sha256.
# tools/appimage.sh calls this when the folder is missing. Nothing is run from the download until
# the checksum has matched.
#
#   tools/fetch-appimagetool.sh
#
# Source: the numbered release 1.9.1 (18 Nov 2025) of https://github.com/AppImage/appimagetool. A
# numbered release is not replaced, so the pinned checksum stays valid. The checksum in
# tools/appimagetool.sha256 is the digest GitHub lists for that asset; if a download ever does not
# match, the script stops. To move to a newer release, change the version below and the checksum
# (one line: "<sha256>  appimagetool-x86_64.AppImage"; `gh api repos/AppImage/appimagetool/releases/tags/<tag>`
# lists the digest).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
file=appimagetool-x86_64.AppImage
url="https://github.com/AppImage/appimagetool/releases/download/1.9.1/$file"
dir=third_party/appimagetool
sums=tools/appimagetool.sha256
[ -f "$sums" ] || { echo "missing $sums" >&2; exit 1; }
want=$(awk -v f="$file" '$2 == f || $2 == "*" f {print $1; exit}' "$sums")
[[ "$want" =~ ^[0-9a-f]{64}$ ]] || { echo "$sums holds no SHA-256 for $file" >&2; exit 1; }
if [ -x "$dir/$file" ] && [ "$(sha256sum "$dir/$file" | cut -d' ' -f1)" = "$want" ]; then
    echo "appimagetool is in place: $dir/$file"
    exit 0
fi
mkdir -p "$dir"
tmp=$(mktemp "$dir/.download.XXXXXX")
trap 'rm -f "$tmp"' EXIT
echo "downloading $url"
if command -v curl >/dev/null; then
    curl --fail --location --silent --show-error --output "$tmp" "$url"
else
    wget --quiet --output-document="$tmp" "$url"
fi
got=$(sha256sum "$tmp" | cut -d' ' -f1)
if [ "$got" != "$want" ]; then
    echo "checksum mismatch for the download: wanted $want, got $got" >&2
    exit 1
fi
chmod +x "$tmp"
mv -f "$tmp" "$dir/$file"
trap - EXIT
echo "appimagetool downloaded and checked: $dir/$file"
