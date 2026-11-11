#!/usr/bin/env bash
# Runs INSIDE a clean ubuntu:22.04 container (started by tools/container-build.sh): unpacks the
# finished AppImage, lists what the program needs and does not find (the base system only), and runs
# the self-test. With the argument "gpu" it first installs the Vulkan driver package (a software GPU,
# lavapipe) the way a user's machine would have it. With "novulkan" it installs a virtual display
# (Xvfb) but no Vulkan packages, and checks that the program then prints the one clear message.
#
# /dist = dist/ of the repository (read-only). Nothing is installed in the AppImage by this.
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive
img=$(ls -t /dist/NorseParaCAD-*-x86_64.AppImage | head -1)
echo "== $(. /etc/os-release; echo "$PRETTY_NAME"), glibc $(ldd --version | head -1 | awk '{print $NF}'); $img"
if [ "${1:-}" = gpu ]; then
    apt-get update -qq >/dev/null && apt-get install -y -qq --no-install-recommends libvulkan1 mesa-vulkan-drivers >/dev/null 2>&1 \
        && echo "== installed libvulkan1 and mesa-vulkan-drivers" || echo "== could not install the Vulkan packages"
fi
if [ "${1:-}" = novulkan ]; then
    apt-get update -qq >/dev/null && apt-get install -y -qq --no-install-recommends xvfb xauth libxkbcommon-x11-0 libxkbcommon0 libxcursor1 libxrandr2 libxi6 >/dev/null 2>&1 \
        && echo "== installed xvfb (a display, no Vulkan)" || { echo "== could not install xvfb"; exit 1; }
    mkdir -p /tmp/x && cd /tmp/x && cp "$img" ./rf.AppImage && chmod +x rf.AppImage && ./rf.AppImage --appimage-extract >/dev/null
    out=$(xvfb-run -a /tmp/x/squashfs-root/AppRun --exit-after 2 --no-spacemouse 2>&1); code=$?
    echo "$out" | head -4 | cut -c1-300 | sed 's/^/   /'
    echo "exit code: $code"
    echo "$out" | grep -q "Norse ParaCAD needs a Vulkan-capable graphics driver. No Vulkan device was found." && [ "$code" = 2 ] \
        && { echo "OK: the clear message and exit code 2"; exit 0; } || { echo "FAIL: message or exit code missing"; exit 1; }
fi
mkdir -p /tmp/x && cd /tmp/x && cp "$img" ./rf.AppImage && chmod +x rf.AppImage
./rf.AppImage --appimage-extract >/dev/null
A=/tmp/x/squashfs-root
echo "== ldd of the program (lines with 'not found' are the missing ones):"
ldd "$A/usr/bin/norseparacad" | sed 's/^/   /'
for f in "$A"/usr/lib/*.so*; do
    n=$(ldd "$f" 2>/dev/null | grep -c "not found")
    [ "$n" = 0 ] || { echo "   $f:"; ldd "$f" | grep "not found" | sed 's/^/      /'; }
done
echo "== AppRun --selftest"
"$A/AppRun" --selftest > /tmp/x/selftest.txt 2>&1; code=$?
tail -3 /tmp/x/selftest.txt
grep -c '"ok":false' /tmp/x/selftest.txt | sed 's/^/failed checks: /'
echo "selftest exit code: $code"
echo "== the program with no display (the window cannot open; the message of the error is shown):"
timeout 60 "$A/AppRun" --exit-after 2 --no-spacemouse 2>&1 | head -5 | sed 's/^/   /'
exit "$code"
