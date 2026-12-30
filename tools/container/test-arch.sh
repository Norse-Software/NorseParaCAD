#!/bin/bash
# runs inside a clean Arch container (tools/arch-package-test.sh)
set -u
bad=0; ok() { echo "OK: $*"; }; no() { echo "FAIL: $*"; bad=1; }
is() { if [ "$2" = "$3" ]; then ok "$1"; else no "$1: got '$2', wanted '$3'"; fi; }
pacman -Syu --noconfirm vulkan-swrast xorg-server-xvfb imagemagick desktop-file-utils >/tmp/pac.txt 2>&1 || { tail -5 /tmp/pac.txt; exit 1; }
useradd -m demo; install -d -m700 -o demo /run/demo; run() { runuser -u demo -- env HOME=/home/demo XDG_RUNTIME_DIR=/run/demo "$@"; }
# a machine from before: an AppImage, the link to it, and a menu entry of its own
run mkdir -p /home/demo/.local/bin /home/demo/.local/share/applications /home/demo/.config/norseparacad /home/demo/Models
run cp /old/old.AppImage /home/demo/NorseParaCAD-old.AppImage; run ln -s /home/demo/NorseParaCAD-old.AppImage /home/demo/.local/bin/norseparacad
echo '{"look":"rose"}' > /home/demo/.config/norseparacad/gui.json; echo keep > /home/demo/Models/a.sforge
before=$(sha256sum /home/demo/.config/norseparacad/gui.json /home/demo/Models/a.sforge)

pacman -U --noconfirm "/p/$1" >/tmp/inst.txt 2>&1 && ok "installed" || { no "install"; tail /tmp/inst.txt; exit 1; }
pacman -Q norse-paracad; pacman -Qkk norse-paracad | tail -1
is "the link in /usr/bin" "$(readlink -f /usr/bin/norseparacad)" /usr/lib/norseparacad/bin/norseparacad
miss=$(ldd /usr/lib/norseparacad/bin/norseparacad /usr/lib/norseparacad/lib/*.so* | grep 'not found'); is "every library is found" "$miss" ""
ldd /usr/lib/norseparacad/bin/norseparacad | grep libTKernel
run /usr/bin/norseparacad --version
run /usr/bin/norseparacad --selftest >/tmp/self.txt 2>&1; is "self test" $? 0; tail -3 /tmp/self.txt
d=/usr/share/applications/no.norsesoftware.norseparacad.desktop
desktop-file-validate $d && ok "menu entry is valid"; is "menu starts" "$(sed -n 's/^Exec=//p' $d)" "/usr/bin/norseparacad %F"
is "an old link hides the package in a shell" "$(run env PATH=/home/demo/.local/bin:/usr/bin sh -c 'command -v norseparacad')" /home/demo/.local/bin/norseparacad
run rm /home/demo/.local/bin/norseparacad /home/demo/NorseParaCAD-old.AppImage
is "after the clean-up" "$(run env PATH=/home/demo/.local/bin:/usr/bin sh -c 'command -v norseparacad')" /usr/bin/norseparacad
# the window
run Xvfb :7 -screen 0 1600x900x24 >/dev/null 2>&1 & sleep 2
run env DISPLAY=:7 /usr/bin/norseparacad --no-spacemouse >/tmp/win.txt 2>&1 & w=$!; sleep 15
if kill -0 $w 2>/dev/null; then ok "the window is up"; else no "the window closed"; tail -5 /tmp/win.txt; fi
# the agent way in (an AI program starts it with --mcp-stdio, and it reaches the window that is open)
n=$(printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | (cat; sleep 3) | run timeout 30 /usr/bin/norseparacad --mcp-stdio 2>/dev/null | grep -o '"commands_find"' | head -1)
is "the agent's tool list" "$n" '"commands_find"'
run env DISPLAY=:7 import -window root /tmp/win.png && cp /tmp/win.png /out/norse-paracad-arch-window.png
pkill -x norseparacad; sleep 1
pacman -R --noconfirm norse-paracad >/dev/null && ok "removed"; is "nothing left" "$(ls -d /usr/lib/norseparacad /usr/bin/norseparacad 2>/dev/null)" ""
[ -f /home/demo/Models/a.sforge ] && ok "models kept" || no "models gone"; [ -f /home/demo/.config/norseparacad/gui.json ] && ok "settings kept" || no "settings gone"
is "the model is as it was" "$(sha256sum /home/demo/Models/a.sforge)" "$(tail -1 <<<"$before")"
exit $bad
