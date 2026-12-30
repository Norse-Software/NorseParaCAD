#!/usr/bin/env bash
# The AppDir of the egui probe, started the way an AppImage is: in a clean environment, with the
# libraries it carries. Also that nothing it needs is outside the folder except the C library (and,
# in the slim AppDir, the C++ runtime, which has a fallback copy in the folder).
#
# Host AppDir (RF_APPDIR_MODE=host): on the real GPU, with the software driver forced, and with no
# Vulkan driver visible at all (it must fall back to the software one and not crash).
# Slim AppDir (the default): on the real GPU, and with no Vulkan driver visible (it must say so in
# one clear message). Both need a display; without one (WAYLAND_DISPLAY and DISPLAY empty, as in a
# container) only the self-test and the file checks run.
#
# Also: no symbol of the program or of any library in it needs a newer C library than glibc 2.35 or
# a newer C++ runtime than GLIBCXX 3.4.30 (Ubuntu 22.04). That is a hard failure when
# RF_ENFORCE_BASELINE=1 (the container build), else it is only reported.
#
#   tools/appdir-check.sh [outdir]
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
out=${1:-$(mktemp -d)}
fail=0
ok()  { printf '  ok    %s\n' "$*"; }
bad() { printf '  FAIL  %s\n' "$*"; fail=1; }
bash tools/appdir.sh "$out" | sed 's/^/  /'
A=$out/NorseParaCAD.AppDir
slim=1; [ -e "$A/usr/lib/libvulkan_lvp.so" ] && slim=0
extra=${RF_ALLOWED_SYSTEM_LIBS:-}   # more system libraries to accept, as a regex, e.g. "libz\.so" (default none)
allowed="libc\.so|libm\.so|ld-linux"
if [ "$slim" = 1 ]; then allowed="$allowed|libstdc\+\+|libgcc_s|libdl\.so|libpthread\.so|librt\.so"; fi
[ -n "$extra" ] && allowed="$allowed|$extra"
outside=$(env -i /usr/bin/ldd "$A/usr/bin/norseparacad" | grep -E "not found|=> /" | grep -v "$A" | grep -vE "$allowed" || true)
[ -z "$outside" ] && ok "every library it needs but the C library${extra:+ (and $extra)} is inside the folder" || bad "outside the folder: $outside"
# the C and C++ runtime versions that the program and every library in the folder ask for
maxver() { # file prefix : highest version number after the prefix in the dynamic symbols, e.g. GLIBC_2.34 -> 2.34
    objdump -T "$1" 2>/dev/null | grep -o "$2_[0-9][0-9.]*" | sed "s/^$2_//" | sort -V | tail -1
}
over=""; gmax=0; xmax=0
while IFS= read -r f; do
    g=$(maxver "$f" GLIBC); x=$(maxver "$f" GLIBCXX)
    [ -n "$g" ] && [ "$(printf '%s\n%s\n' "$g" "$gmax" | sort -V | tail -1)" = "$g" ] && gmax=$g
    [ -n "$x" ] && [ "$(printf '%s\n%s\n' "$x" "$xmax" | sort -V | tail -1)" = "$x" ] && xmax=$x
    [ -n "$g" ] && [ "$(printf '%s\n%s\n' "$g" 2.35 | sort -V | tail -1)" != 2.35 ] && over="$over ${f#$A/}:GLIBC_$g"
    [ -n "$x" ] && [ "$(printf '%s\n%s\n' "$x" 3.4.30 | sort -V | tail -1)" != 3.4.30 ] && over="$over ${f#$A/}:GLIBCXX_$x"
done < <(find "$A/usr" -type f \( -name '*.so' -o -name '*.so.*' -o -path '*/usr/bin/*' \) | sort)
if [ -z "$over" ]; then ok "needs at most GLIBC_$gmax and GLIBCXX_$xmax (Ubuntu 22.04 has GLIBC 2.35, GLIBCXX 3.4.30)"
elif [ "${RF_ENFORCE_BASELINE:-0}" = 1 ]; then bad "needs a newer C or C++ runtime than Ubuntu 22.04 has:$over"
else echo "  note  newer than Ubuntu 22.04 (a release is built in the container):$over"; fi
# no file in the folder may name a home folder (the neutral /home/user the build maps to is fine) or
# the folder the build ran in; build-metadata files of OpenCASCADE and Netgen (env.sh, *.cmake) must not be there
leaks=$(grep -raoE '/home/[A-Za-z0-9_.-]+' "$A" 2>/dev/null | grep -v ':/home/user$' | sort -u | head -5 || true)
here=$(pwd -P)
leaks="$leaks$(grep -rlaF -e "$here" "$A" 2>/dev/null | head -5 || true)"
meta=$(find "$A" -name 'env.sh' -o -name '*.cmake' | head -5)
[ -z "$leaks$meta" ] && ok "no file in the folder names a home folder or the build folder, and no build-metadata files" || bad "build paths or metadata in the folder: $leaks $meta"
run() { env -i HOME="$HOME" XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-}" WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}" DISPLAY="${DISPLAY:-}" PATH=/usr/bin:/bin "$@"; }
display=0; [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ] && display=1
if [ "$display" = 0 ]; then
    echo "  skip  no display here: the window starts (GPU, software driver, no driver) are not tried"
else
empty=$out/no-vulkan.json
echo '{"file_format_version":"1.0.0","ICD":{"library_path":"/nonexistent.so","api_version":"1.0.0"}}' > "$empty"
adapter() { grep '"event":"created"' | head -1 | sed 's/.*"adapter":"\([^"]*\)".*/\1/'; }
hw=$(run timeout 60 "$A/AppRun" --exit-after 3 --no-spacemouse 2>/dev/null | adapter)
[ -n "$hw" ] && ok "starts on the GPU: $hw" || bad "does not start"
if [ "$slim" = 0 ]; then
sw=$(run timeout 120 "$A/AppRun" --force-software --exit-after 3 --no-spacemouse 2>/dev/null | adapter)
case "$sw" in *llvmpipe*) ok "starts with the software driver forced: $sw";; *) bad "software driver: '$sw'";; esac
nv=$(run VK_ICD_FILENAMES="$empty" timeout 120 "$A/AppRun" --exit-after 3 --no-spacemouse 2>/dev/null | tee "$out/nv.txt" | adapter)
case "$nv" in *llvmpipe*) grep -q software_fallback "$out/nv.txt" && ok "with no Vulkan driver it falls back to the software one and says so" || bad "fell back without saying so";; *) bad "no-Vulkan: '$nv'";; esac
else
# SF_SOFTWARE=1 says the software fallback was already tried, so a system lavapipe is not used either
nv=$(run VK_ICD_FILENAMES="$empty" SF_SOFTWARE=1 timeout 120 "$A/AppRun" --exit-after 3 --no-spacemouse 2>&1 >/dev/null)
echo "$nv" | grep -q "Norse ParaCAD needs a Vulkan-capable graphics driver. No Vulkan device was found." \
    && ok "with no Vulkan driver it prints the one clear message" || bad "no-Vulkan message missing: '$nv'"
fi
fi
rule=$(run "$A/AppRun" --print-udev-rule)
case "$rule" in *'idVendor}=="256f"'*) ok "AppRun --print-udev-rule gives the rule for the SpaceMouse";; *) bad "udev rule";; esac
st=$(run timeout 300 "$A/AppRun" --selftest 2>/dev/null)
echo "$st" | grep -q '"event":"selftest_done","ok":true' && ok "--selftest is green from inside the folder" || bad "selftest: $(echo "$st" | grep '"ok":false' | head -3)"
bash tools/appdir-netgen-check.sh "$A" || fail=1
[ -f "$A/no.norsesoftware.norseparacad.png" ] && [ -f "$A/usr/share/licenses/OFL-1.1.txt" ] && [ -f "$A/usr/share/licenses/THIRD-PARTY-NOTICES.md" ] && ok "icon and licence files are in the folder" || bad "icon or licence files missing"
D=$A/no.norsesoftware.norseparacad.desktop
[ -f "$D" ] && grep -qx "Name=ParaCAD" "$D" && grep -qx "StartupWMClass=no.norsesoftware.norseparacad" "$D" \
    && grep -qx "Icon=no.norsesoftware.norseparacad" "$D" && grep -q "^Exec=norseparacad" "$D" \
    && ok "the desktop entry names the program, its icon and its window class" || bad "desktop entry missing or wrong"
want="X-AppImage-Version=$(bash tools/version.sh)"
grep -qx "$want" "$D" 2>/dev/null && ok "the desktop entry carries the version ($want)" || bad "the desktop entry lacks $want"
bash tools/pack-examples.sh --check "$A" >/dev/null 2>&1 && ok "the examples of the start screen are in the folder" || bad "the examples are missing from the folder (tools/pack-examples.sh)"
# the licence files that must travel with the AppImage (more are copied when they exist)
L=$A/usr/share/licenses/norseparacad
miss=""
for f in LICENSE THIRD-PARTY-NOTICES.md SOURCE-OFFER.txt; do [ -s "$L/$f" ] || miss="$miss $f"; done
[ -z "$miss" ] && ok "LICENSE, THIRD-PARTY-NOTICES.md and SOURCE-OFFER.txt are in usr/share/licenses/norseparacad" || bad "missing in usr/share/licenses/norseparacad:$miss"
grep -q 'OpenCASCADE' "$L/SOURCE-OFFER.txt" 2>/dev/null && grep -q 'Netgen' "$L/SOURCE-OFFER.txt" 2>/dev/null && grep -q 'commit [0-9a-f]\{40\}' "$L/SOURCE-OFFER.txt" 2>/dev/null \
    && ok "SOURCE-OFFER.txt names OpenCASCADE and Netgen" || bad "SOURCE-OFFER.txt is incomplete"
exit "$fail"
