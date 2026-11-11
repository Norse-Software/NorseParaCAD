#!/usr/bin/env bash
# The optional mesher in an AppDir (F17.5): the shim and the two Netgen libraries are in usr/lib,
# every library they need is found inside the folder (or is the C library), and the LGPL-2.1
# text and the notice with the pinned tag, commit and build script are there. Called by
# tools/appdir-check.sh; can be run alone on any AppDir:
#
#   tools/appdir-netgen-check.sh <path>/NorseParaCAD.AppDir
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
A=${1:?usage: tools/appdir-netgen-check.sh <AppDir>}
fail=0
ok()  { printf '  ok    %s\n' "$*"; }
bad() { printf '  FAIL  %s\n' "$*"; fail=1; }
netgen_ok=1
for f in librf_netgen.so libnglib.so libngcore.so; do
    [ -f "$A/usr/lib/$f" ] || { bad "the mesher library $f is missing"; netgen_ok=0; continue; }
    deps=$(env -i /usr/bin/ldd "$A/usr/lib/$f")
    missing=$(echo "$deps" | grep "not found" || true)
    [ -z "$missing" ] || { bad "$f needs what is not there: $missing"; netgen_ok=0; }
    # (the slim AppDir leaves the C++ runtime to the system, with a fallback copy in usr/lib/compat)
    allowed="libc\.so|libm\.so|ld-linux"
    [ -d "$A/usr/lib/compat" ] && allowed="$allowed|libstdc\+\+|libgcc_s"
    [ -n "${RF_ALLOWED_SYSTEM_LIBS:-}" ] && allowed="$allowed|$RF_ALLOWED_SYSTEM_LIBS"
    outside=$(echo "$deps" | grep "=> /" | grep -v "$A" | grep -vE "$allowed" || true)
    [ -z "$outside" ] || { bad "$f needs a library outside the folder: $outside"; netgen_ok=0; }
done
[ "$netgen_ok" = 1 ] && ok "the mesher libraries are in the folder and find everything they need there"
. "${NETGEN_BASE:-third_party/netgen}/PINNED"
lic=$A/usr/share/licenses/netgen/LICENSE
notice=$A/usr/share/licenses/netgen/NOTICE.txt
if grep -q "GNU LESSER GENERAL PUBLIC LICENSE" "$lic" 2>/dev/null && grep -q "Version 2.1" "$lic" \
    && grep -q "tag $NETGEN_TAG, commit $NETGEN_COMMIT" "$notice" 2>/dev/null \
    && grep -q "tools/netgen.sh" "$notice" && grep -q "separate files" "$notice"; then
    ok "the Netgen licence (LGPL-2.1) and the notice (tag $NETGEN_TAG, commit, build script) are in the folder"
else
    bad "the Netgen licence or notice is missing or incomplete"
fi
exit "$fail"
