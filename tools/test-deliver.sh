#!/usr/bin/env bash
# Tests deliver-appimage.sh without a build: dummy AppImage, temporary DIST_DIR and
# NORSE_PARACAD_RELEASES_DIR.
set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
deliver=$here/deliver-appimage.sh
name=NorseParaCAD
ver=$(bash "$here/version.sh" --file)
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }
head -c 1048576 /dev/urandom > "$t/in.AppImage"
mkdir "$t/rel"; echo old > "$t/rel/$name-0.0.0-x86_64.AppImage"
export DIST_DIR=$t/dist NORSE_PARACAD_RELEASES_DIR=$t/rel
f=$name-$ver-x86_64.AppImage

out=$("$deliver" "$t/in.AppImage" "$name" 2>&1); rc=$?
check "exit 0" "[ $rc = 0 ]"
check "dist copy identical" "cmp -s '$t/in.AppImage' '$t/dist/$f'"
check "releases copy identical" "cmp -s '$t/in.AppImage' '$t/rel/$f'"
check "name has the version ($f)" "[ -f '$t/dist/$f' ]"
check "older file untouched" "[ \"\$(cat '$t/rel/$name-0.0.0-x86_64.AppImage')\" = old ]"
check "no .part left" "[ -z \"\$(find '$t' -name '*.part')\" ]"
check "prints sha256" "echo \"\$out\" | grep -q \"$(sha256sum "$t/in.AppImage" | cut -d' ' -f1)\""
check "copy is executable" "[ -x '$t/rel/$f' ]"

head -c 1048576 /dev/urandom > "$t/in.AppImage"
"$deliver" "$t/in.AppImage" "$name" >/dev/null 2>&1; rc=$?
check "second run exit 0" "[ $rc = 0 ]"
check "second run replaced dist" "cmp -s '$t/in.AppImage' '$t/dist/$f'"
check "second run replaced releases" "cmp -s '$t/in.AppImage' '$t/rel/$f'"
check "second run: still one file per place" "[ \$(ls '$t/rel' | wc -l) = 2 ] && [ \$(ls -A '$t/dist' | wc -l) = 1 ]"

rm -rf "$t/dist"; export NORSE_PARACAD_RELEASES_DIR=$t/missing
out=$("$deliver" "$t/in.AppImage" "$name" 2>&1); rc=$?
check "missing Releases: WARNING" "echo \"\$out\" | grep -q '^WARNING'"
check "missing Releases: exit 0, dist copy exists" "[ $rc = 0 ] && cmp -s '$t/in.AppImage' '$t/dist/$f'"
check "missing Releases: not created" "[ ! -e '$t/missing' ]"
check "no .part left (2)" "[ -z \"\$(find '$t' -name '*.part')\" ]"

# no Releases folder named at all: dist/ only, a note, exit 0
rm -rf "$t/dist"; unset NORSE_PARACAD_RELEASES_DIR
out=$("$deliver" "$t/in.AppImage" "$name" 2>&1); rc=$?
check "no Releases variable: exit 0, dist copy exists" "[ $rc = 0 ] && cmp -s '$t/in.AppImage' '$t/dist/$f'"
check "no Releases variable: a note, no WARNING" "echo \"\$out\" | grep -q '^note: NORSE_PARACAD_RELEASES_DIR' && ! echo \"\$out\" | grep -q '^WARNING'"

export DIST_DIR=/proc/nope NORSE_PARACAD_RELEASES_DIR=$t/missing
"$deliver" "$t/in.AppImage" "$name" >/dev/null 2>&1; rc=$?
check "dist and Releases both fail: non-zero" "[ $rc != 0 ]"
# the examples that go into the AppDir (tools/pack-examples.sh)
check "examples are packed" "bash '$here/pack-examples.sh' '$t/app' >/dev/null"
check "packed examples pass the check" "bash '$here/pack-examples.sh' --check '$t/app' >/dev/null"
rm "$t/app/usr/share/norseparacad/examples/hinge/Arm.sforge"
check "a missing example fails the check" "! bash '$here/pack-examples.sh' --check '$t/app' >/dev/null 2>&1"
[ "$fail" = 0 ] && echo "ALL OK" || { echo "SOME FAILED"; exit 1; }
