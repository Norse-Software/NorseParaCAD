#!/usr/bin/env bash
# Builds the egui probe as an AppDir (what an AppImage is made from) in <outdir>/NorseParaCAD.AppDir.
# It does not turn the folder into one file: that needs appimagetool (tools/appimage.sh,
# tools/container-build.sh).
#
#   tools/appdir.sh [--host] [outdir]
#
# Two modes:
#   slim (the default, what a release is): the program, the OpenCASCADE libraries, the Netgen
#       libraries with our shim, the C++ runtime (libstdc++, libgcc_s) as a fallback for systems
#       whose own is older, two fonts, the licences, the udev rule for the SpaceMouse and an AppRun.
#       No graphics driver and no system library: the Vulkan loader and driver, X11, Wayland, the C
#       library and so on are the system's. A machine with no Vulkan driver gets a message from the
#       program (crates/sf-gui/src/novulkan.rs).
#   --host (development builds on the machine that builds): also the Vulkan loader, the lavapipe
#       software driver with the LLVM it needs, and every other library the build machine's ldd
#       lists, so the file runs on a machine with no graphics driver. Large (about 120 MB).
#
# Environment (all optional): RF_APPDIR_MODE (slim or host), CARGO_TARGET_DIR (where cargo put the release program; default
# target), OCCT_BASE and NETGEN_BASE (where tools/occt.sh and tools/netgen.sh built; default
# third_party/occt and third_party/netgen).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
mode=${RF_APPDIR_MODE:-slim}   # RF_APPDIR_MODE=host is the same as --host
if [ "${1:-}" = "--host" ]; then mode=host; shift; fi
tdir=${CARGO_TARGET_DIR:-target}
occt_base=${OCCT_BASE:-third_party/occt}
netgen_base=${NETGEN_BASE:-third_party/netgen}
out=${1:-$tdir/appdir}
app=$out/NorseParaCAD.AppDir
bin=$tdir/release/norseparacad
[ -x "$bin" ] || { echo "build sf-gui with --release first" >&2; exit 1; }
rm -rf "$app"; mkdir -p "$app/usr/bin" "$app/usr/lib" "$app/usr/share/fonts" \
    "$app/usr/share/norseparacad" "$app/usr/share/licenses"
[ "$mode" = host ] && mkdir -p "$app/usr/share/vulkan/icd.d"
cp "$bin" "$app/usr/bin/norseparacad"
strip "$app/usr/bin/norseparacad"

# what is left to the system: the C library, the loader's own partners and the GPU drivers
skip='/(ld-linux|libc\.|libm\.|libdl\.|libpthread\.|librt\.|libresolv\.|libutil\.|libnsl\.|libGL|libEGL|libGLX|libdrm|libgbm|libwayland|libxkbcommon)'
# slim mode copies only these (OpenCASCADE and our mesher files are copied by name below); the C++
# runtime goes to usr/lib/compat, see AppRun
slim_wanted='^(libTK|libstdc\+\+|libgcc_s)'
bundle() { # files... : copy what they need, and them
    for f in "$@"; do
        # (the program was linked with run paths that point into the source folder; its OpenCASCADE libraries
        # are looked up in the install folder here instead)
        env LD_LIBRARY_PATH="$occt_base/install/lib" ldd "$f" 2>/dev/null | awk '/=> \//{print $3}' | while read -r lib; do
            if echo "$lib" | grep -Eq "$skip"; then continue; fi
            b=$(basename "$lib")
            if [ "$mode" = slim ]; then
                echo "$b" | grep -Eq "$slim_wanted" || { echo "$b" >> "$out/.not-bundled"; continue; }
                case "$b" in libstdc++*|libgcc_s*) dst="$app/usr/lib/compat/$b";; *) dst="$app/usr/lib/$b";; esac
                mkdir -p "$(dirname "$dst")"
            else
                dst="$app/usr/lib/$b"
            fi
            [ -e "$dst" ] || cp -L "$lib" "$dst"
        done
    done
}
rm -f "$out/.not-bundled"
if [ "$mode" = host ]; then
    # the system's library folder: lib64 on Slackware, lib on Arch
    libdir=/usr/lib64; [ -e "$libdir/libvulkan_lvp.so" ] || libdir=/usr/lib
    lvp=$libdir/libvulkan_lvp.so
    loader=$libdir/libvulkan.so.1
    cp -L "$lvp" "$app/usr/lib/libvulkan_lvp.so"
    cp -L "$loader" "$app/usr/lib/libvulkan.so.1"
    bundle "$bin" "$app/usr/lib/libvulkan_lvp.so" "$app/usr/lib/libvulkan.so.1"
else
    bundle "$bin"
fi
# OpenCASCADE: the libraries the program names are copied above with the ones they need; any other
# OCCT library of the install that those need is found by the loop below
# the optional mesher (F17.5): our shim and the two Netgen libraries (LGPL-2.1) as separate files
# the user can replace with an own build; the program loads them at run time and works without them
ng=$netgen_base/install/lib
if [ ! -f "$ng/librf_netgen.so" ] || [ crates/sf-netgen/cpp/shim.cpp -nt "$ng/librf_netgen.so" ]; then
    NETGEN_BASE=$netgen_base bash tools/netgen.sh >&2
fi
for f in librf_netgen.so libnglib.so libngcore.so; do
    cp -L "$ng/$f" "$app/usr/lib/$f"
    strip --strip-unneeded "$app/usr/lib/$f"
done
bundle "$app/usr/lib/librf_netgen.so" "$app/usr/lib/libnglib.so" "$app/usr/lib/libngcore.so"
mkdir -p "$app/usr/share/licenses/netgen"
cp "$netgen_base/src/LICENSE" "$app/usr/share/licenses/netgen/LICENSE"
. "$netgen_base/PINNED"
cat > "$app/usr/share/licenses/netgen/NOTICE.txt" <<NOTICE
Netgen mesher library (nglib): usr/lib/libnglib.so and usr/lib/libngcore.so

Licence: GNU Lesser General Public License version 2.1 (the text is in LICENSE next to this file).
Copyright: the Netgen authors (Joachim Schoeberl and contributors, https://ngsolve.org).
Also compiled into these libraries: gzstream (LGPL-2.1 or later, Copyright (C) 2001 Deepak
Bandyopadhyay, Lutz Kettner) and moodycamel ConcurrentQueue (Boost Software License 1.0).

Source: https://github.com/NGSolve/netgen, tag $NETGEN_TAG, commit $NETGEN_COMMIT, built
unmodified (mesher library only: no GUI, Python, OpenCASCADE interface or MPI) by the script
tools/netgen.sh in the Norse ParaCAD source.

The libraries are separate files that Norse ParaCAD opens at run time through its own small C shim
(usr/lib/librf_netgen.so, MIT licence, source crates/sf-netgen/cpp/shim.cpp). You can replace
libnglib.so and libngcore.so with your own build of the same Netgen version (run tools/netgen.sh,
change it as you like, and copy the two files over these). Norse ParaCAD works without them too: the
analysis then says "mesher not available".
NOTICE
# the libraries it just brought may need more
for _ in 1 2 3; do bundle "$app"/usr/lib/*.so*; done
# every library finds its neighbours next to it, whatever the system has
# (the host mode's AppRun puts the same folder first in LD_LIBRARY_PATH, so without patchelf it
# still starts; the slim mode needs patchelf)
if command -v patchelf >/dev/null; then
    patchelf --set-rpath '$ORIGIN/../lib' "$app/usr/bin/norseparacad"
    for f in "$app"/usr/lib/*.so*; do patchelf --set-rpath '$ORIGIN' "$f" 2>/dev/null || true; done
    for f in "$app"/usr/lib/compat/*.so*; do [ -e "$f" ] && patchelf --set-rpath '$ORIGIN' "$f" 2>/dev/null || true; done
elif [ "$mode" = slim ]; then
    echo "patchelf is needed for the slim AppDir" >&2; exit 1
else
    echo "patchelf is not installed: the libraries are found through AppRun's LD_LIBRARY_PATH only" >&2
fi

# the highest C++ runtime symbol version the bundled copy offers: AppRun compares it with the system's
if ls "$app"/usr/lib/compat/libstdc++.so.6* >/dev/null 2>&1; then
    grep -ao 'GLIBCXX_3\.4\.[0-9]*' "$app"/usr/lib/compat/libstdc++.so.6* | sed 's/.*\.//' | sort -n | tail -1 \
        > "$app/usr/lib/compat/GLIBCXX_MINOR"
fi

if [ "$mode" = host ]; then
# the software driver's description, with the path to its library relative to the file
cat > "$app/usr/share/vulkan/icd.d/lvp_icd.json" <<'JSON'
{
    "ICD": {
        "api_version": "1.4.354",
        "library_arch": "64",
        "library_path": "../../../lib/libvulkan_lvp.so"
    },
    "file_format_version": "1.0.1"
}
JSON
fi
# the examples the start screen shows
bash tools/pack-examples.sh "$app"
# DejaVu Sans: Arch keeps it in TTF/, Debian and Ubuntu in truetype/dejavu/
for f in /usr/share/fonts/TTF/DejaVuSans.ttf /usr/share/fonts/truetype/dejavu/DejaVuSans.ttf; do
    [ -f "$f" ] && { cp "$f" "$app/usr/share/fonts/"; break; }
done
[ -f "$app/usr/share/fonts/DejaVuSans.ttf" ] || { echo "DejaVuSans.ttf not found (package fonts-dejavu-core)" >&2; exit 1; }
# the text font (Noto Sans Regular, SIL OFL 1.1) is compiled into the program (crates/sf-gui/src/fonts.rs);
# the file and its licence travel with the AppImage too, as the licence asks
cp assets/fonts/NotoSans-Regular.ttf "$app/usr/share/fonts/"
mkdir -p "$app/usr/share/licenses/noto-sans"
cp assets/fonts/NotoSans-LICENSE.txt "$app/usr/share/licenses/noto-sans/"
cp THIRD-PARTY-NOTICES.md "$app/usr/share/licenses/"
cp LICENSES/* "$app/usr/share/licenses/"
if [ -d /usr/share/licenses/ttf-dejavu ]; then
    cp -r /usr/share/licenses/ttf-dejavu "$app/usr/share/licenses/dejavu-fonts"
elif [ -f /usr/share/doc/fonts-dejavu-core/copyright ]; then
    mkdir -p "$app/usr/share/licenses/dejavu-fonts"
    cp /usr/share/doc/fonts-dejavu-core/copyright "$app/usr/share/licenses/dejavu-fonts/LICENSE"
fi
cat > "$app/usr/share/norseparacad/70-norseparacad-spacemouse.rules" <<'RULES'
# Lets the person at the keyboard read a 3Dconnexion SpaceMouse (raw HID), which a program
# otherwise cannot do without being root. Copy to /etc/udev/rules.d/ and run
#   sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=hidraw
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="256f", TAG+="uaccess"
SUBSYSTEM=="hidraw", ATTRS{idVendor}=="046d", ATTRS{idProduct}=="c62?|c63?|c64?|c65?", TAG+="uaccess"
RULES
if [ "$mode" = host ]; then
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export APPDIR="$HERE"
export SF_LAVAPIPE_ICD="$HERE/usr/share/vulkan/icd.d/lvp_icd.json"
case "${1:-}" in
    --print-udev-rule)
        cat "$HERE/usr/share/norseparacad/70-norseparacad-spacemouse.rules"
        echo "# (as root: put the lines above in /etc/udev/rules.d/70-norseparacad-spacemouse.rules)"
        exit 0 ;;
esac
# the program's own libraries first, and whatever the caller had after them
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/norseparacad" "$@"
RUN
else
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export APPDIR="$HERE"
case "${1:-}" in
    --print-udev-rule)
        cat "$HERE/usr/share/norseparacad/70-norseparacad-spacemouse.rules"
        echo "# (as root: put the lines above in /etc/udev/rules.d/70-norseparacad-spacemouse.rules)"
        exit 0 ;;
esac
# The program and its libraries find each other through their own run paths (no LD_LIBRARY_PATH).
# The C++ runtime is the one thing taken from the system when it is at least as new as the copy in
# usr/lib/compat: a newer graphics driver (Mesa) needs a newer runtime than the one this AppImage was
# built with, and two runtimes in one process would break it. Only when the system has none, or an
# older one, the copy in usr/lib/compat is put first.
want=$(cat "$HERE/usr/lib/compat/GLIBCXX_MINOR" 2>/dev/null || echo 0)
sys=$(PATH="$PATH:/sbin:/usr/sbin" ldconfig -p 2>/dev/null | awk '/libstdc\+\+\.so\.6 .*x86-64/ {print $NF; exit}')
have=0
[ -n "$sys" ] && [ -r "$sys" ] && have=$(grep -ao 'GLIBCXX_3\.4\.[0-9]*' "$sys" 2>/dev/null | sed 's/.*\.//' | sort -n | tail -1)
[ -n "$have" ] || have=0
if [ "$have" -lt "$want" ]; then
    export LD_LIBRARY_PATH="$HERE/usr/lib/compat${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec "$HERE/usr/bin/norseparacad" "$@"
RUN
fi
chmod +x "$app/AppRun"
# The desktop entry and the icon: the application id is the Wayland app id / X11 window class the
# program sets (sf_core::names::APP_ID), so a desktop can match the window to the entry.
id=no.norsesoftware.norseparacad
cat > "$app/$id.desktop" <<'DESK'
[Desktop Entry]
Type=Application
Name=ParaCAD
GenericName=Parametric CAD
Comment=Parametric 3D design for parts, assemblies, drawings and print preparation
Exec=norseparacad %F
Icon=no.norsesoftware.norseparacad
Terminal=false
StartupNotify=true
StartupWMClass=no.norsesoftware.norseparacad
Categories=Graphics;Engineering;3DGraphics;
Keywords=cad;parametric;3d;sketch;part;assembly;drawing;step;3mf;print;
X-AppImage-Name=Norse ParaCAD
DESK
# the version the program shows (26.11.1 alpha), from the one place it is kept
echo "X-AppImage-Version=$(bash tools/version.sh)" >> "$app/$id.desktop"
cp assets/icon/norseparacad-256.png "$app/$id.png"
for size in 16 32 48 64 128 256; do
    mkdir -p "$app/usr/share/icons/hicolor/${size}x${size}/apps"
    cp "assets/icon/norseparacad-$size.png" "$app/usr/share/icons/hicolor/${size}x${size}/apps/$id.png"
done
mkdir -p "$app/usr/share/icons/hicolor/scalable/apps" "$app/usr/share/applications"
cp assets/icon/norseparacad.svg "$app/usr/share/icons/hicolor/scalable/apps/$id.svg"
cp "$app/$id.desktop" "$app/usr/share/applications/$id.desktop"
# Licence texts for whoever receives the AppImage: the project licence, the notices, every licence
# text that exists in LICENSES/ at build time, the OpenCASCADE LGPL texts, and the written offer of
# the source of the LGPL parts (OpenCASCADE, Netgen) and of the system libraries that travel along.
lic=$app/usr/share/licenses/norseparacad
mkdir -p "$lic"
cp LICENSE THIRD-PARTY-NOTICES.md "$lic/"
[ -d LICENSES ] && cp -r LICENSES "$lic/"
for f in LICENSE_LGPL_21.txt OCCT_LGPL_EXCEPTION.txt; do
    if [ -f "$occt_base/src/$f" ]; then
        mkdir -p "$lic/opencascade"
        cp "$occt_base/src/$f" "$lic/opencascade/"
    else
        echo "warning: $occt_base/src/$f is missing, the OpenCASCADE licence text is not in the AppDir" >&2
    fi
done
occt_tag=$(sed -n 's/^OCCT_TAG="\(.*\)"$/\1/p' tools/occt.sh)
occt_commit=$(sed -n 's/^OCCT_COMMIT="\([0-9a-f]*\)".*/\1/p' tools/occt.sh)
occt_url=$(sed -n 's/^OCCT_URL="\(.*\)"$/\1/p' tools/occt.sh)
occt_ver=$(echo "$occt_tag" | sed 's/^V//; s/_/./g')
syslibs=$(cd "$app/usr/lib" && ls | grep -Ev '^libTK|^libngcore|^libnglib|^librf_netgen|^libvulkan_lvp' | sed 's/^/  /')
if [ "$mode" = slim ]; then
    cxxpkg=$(dpkg-query -W -f='${Package} ${Version}' libstdc++6 2>/dev/null || true)
    gccpkg=$(dpkg-query -W -f='${Package} ${Version}' libgcc-s1 2>/dev/null || true)
    [ -n "$cxxpkg" ] || cxxpkg="the GNU C++ runtime of the build machine"
    section3="3. The C++ runtime (usr/lib/compat/libstdc++.so.6 and libgcc_s.so.1)
   These two files are copied, without changes, from the distribution that built this AppImage
   (Ubuntu 22.04: $cxxpkg; $gccpkg). They are only used when the system has no C++ runtime or an
   older one (AppRun decides); otherwise the system's own is used. They fall under the GNU General
   Public License version 3 with the GCC Runtime Library Exception 3.1. Their source is the Ubuntu
   source package gcc-12 of the same version (https://packages.ubuntu.com, source files at
   https://archive.ubuntu.com/ubuntu/pool/main/g/gcc-12/) and the GNU Compiler Collection
   (https://gcc.gnu.org). They are separate files, so you can replace them with your own build.

   Nothing else is copied from the build machine: the C library, the Vulkan loader and drivers, X11,
   Wayland, xkbcommon, udev and the like are the system's own."
else
    section3="3. System libraries copied from the build machine
   These were copied as they came from the distribution that built the AppImage, without changes
   (the Vulkan loader, the Mesa software Vulkan driver and the LLVM library it needs, the C++
   runtime and their dependencies):
$syslibs
   Their source is the source package of the distribution that built this AppImage, for the same
   version as the file name shows, and is also published by the upstream projects (for example
   the GNU Compiler Collection for libstdc++ and libgcc_s, the LLVM project, the Mesa project,
   the Khronos Vulkan-Loader and SPIRV-Tools projects). The libraries are separate files, so you
   can replace each of them with your own build."
fi
cat > "$lic/SOURCE-OFFER.txt" <<OFFER
Where to get the source of the parts of Norse ParaCAD that you may ask for

Norse ParaCAD itself (MIT licence) is published as source code in the repository this file came
with; the licence texts are next to this file. This AppImage also carries libraries under the GNU
Lesser General Public License (LGPL) and other licences. For them you get the following.

1. OpenCASCADE Technology $occt_ver (LGPL 2.1 with the OCCT exception; the texts are in opencascade/)
   The libraries usr/lib/libTK*.so* are built, unmodified, from
     $occt_url  tag $occt_tag, commit $occt_commit
   by the script tools/occt.sh in the Norse ParaCAD source (the exact build settings are in that script).
   Because they are shared libraries in their own files, you can replace them with your own build of
   the same version.

2. Netgen mesher library (LGPL 2.1; the text and notice are in ../netgen/)
   usr/lib/libnglib.so and usr/lib/libngcore.so are built, unmodified, from
     https://github.com/NGSolve/netgen  tag $NETGEN_TAG, commit $NETGEN_COMMIT
   by the script tools/netgen.sh in the Norse ParaCAD source. Our small shim usr/lib/librf_netgen.so
   (MIT) is built from crates/sf-netgen/cpp/shim.cpp in the same source.

$section3

If you cannot get any of this source from the places named above, ask for it in an issue in the
Norse ParaCAD repository on GitHub (https://github.com/Norse-Software/NorseParaCAD, the Issues tab; no e-mail
address is needed). The offer is valid for as long as this version of Norse ParaCAD is distributed, and
for at least three years after it was last distributed. The source is free of charge; at most the
cost of the copy is asked.
OFFER

# The bundled libraries were built elsewhere (OpenCASCADE, Netgen, ...) and some carry the folder they
# were built in, in assertion messages. The bytes of such a path are overwritten with a neutral one
# of the same length (/src followed by slashes, which any path accepts), so nothing is shifted.
# A rebuild with tools/occt.sh and tools/netgen.sh maps the folder by itself and then finds nothing.
python3 - "$app" "$PWD" "${HOME:-}" <<'PY'
import os, re, sys
app, *roots = sys.argv[1:]
roots = sorted({r.rstrip("/") for r in roots if len(r.rstrip("/")) >= 6}, key=len, reverse=True)
# a folder the libraries were built in, wherever that was: everything from a home folder up to the
# project's third_party folder (OpenCASCADE and Netgen sources lie below it)
built_in = re.compile(rb"/home/[^/\x00]+/[^\x00]*?(?=/third_party/)")
changed = 0
for d, _, files in os.walk(os.path.join(app, "usr")):
    for f in files:
        p = os.path.join(d, f)
        if os.path.islink(p) or not (f.endswith(".so") or ".so." in f or d.endswith("/bin")):
            continue
        data = open(p, "rb").read()
        new = data
        for r in roots:
            b = r.encode()
            new = new.replace(b, b"/src" + b"/" * (len(b) - 4))
        new = built_in.sub(lambda m: b"/src" + b"/" * (len(m.group(0)) - 4), new)
        if new != data:
            os.chmod(p, os.stat(p).st_mode | 0o200)
            open(p, "wb").write(new)
            changed += 1
print("build folders overwritten in %d file(s)" % changed)
PY
du -sk "$app" | awk '{printf "AppDir: %.1f MB\n", $1/1024}'
mksquashfs "$app" "$out/NorseParaCAD.squashfs" -comp zstd -Xcompression-level 19 -noappend -quiet 2>/dev/null \
    && du -k "$out/NorseParaCAD.squashfs" | awk '{printf "squashfs (what an AppImage holds, plus a runtime of about 0.5 MB): %.1f MB\n", $1/1024}' \
    || true
