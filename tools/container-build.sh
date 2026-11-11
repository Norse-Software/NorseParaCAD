#!/usr/bin/env bash
# Builds the release AppImage in an Ubuntu 22.04 (glibc 2.35) container with rootless podman, so the
# file runs on old and new distributions alike, and tests it in clean Ubuntu 22.04 containers.
#
#   tools/container-build.sh            # image, build, AppImage in dist/, tests in clean containers
#   tools/container-build.sh image      # only (re)build the build image
#   tools/container-build.sh build      # image + build + AppImage (no tests)
#   tools/container-build.sh test       # only the tests, on the AppImage that is in dist/
#   tools/container-build.sh shell      # a shell in the build container, for looking around
#
# The repository is mounted read-only; nothing is written into it except dist/. The cache folder
# (RF_CACHE, default: a folder ".container-cache" next to the repository folder, outside it) holds
# the cargo registry, the target folder, the OpenCASCADE and Netgen builds (the first run builds
# them: hours; later runs only check them), a working copy of the source and appimagetool.
# Delete the folder to start from nothing. See docs/BUILDING-RELEASES.md.
#
# Environment: RF_CACHE, NORSE_PARACAD_RELEASES_DIR (a second place to copy the AppImage to, as in
# tools/deliver-appimage.sh; unset = dist/ only), OCCT_JOBS (3), NETGEN_JOBS (2), CARGO_BUILD_JOBS (2).
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$root"
cmd=${1:-all}
cache=${RF_CACHE:-$root/../.container-cache}
image=norseparacad-build
base=docker.io/library/ubuntu:22.04
command -v podman >/dev/null || { echo "podman is not installed: see docs/BUILDING-RELEASES.md" >&2; exit 1; }

make_image() {
    echo "== build image $image"
    podman build --quiet -t "$image" -f tools/container/Containerfile tools/container
}
rel_args=()
releases=${NORSE_PARACAD_RELEASES_DIR:-}
if [ -n "$releases" ] && [ -d "$releases" ]; then
    rel_args=(-v "$releases:/releases" -e NORSE_PARACAD_RELEASES_DIR=/releases)
fi
build() {
    mkdir -p "$cache"/{cargo,target,occt,netgen,work,appimagetool} dist
    cache=$(cd "$cache" && pwd)
    echo "== cache folder: $cache"
    podman run --rm --name norseparacad-build \
        -v "$root:/src:ro" -v "$cache:/cache" -v "$root/dist:/out" "${rel_args[@]}" \
        -e OCCT_JOBS -e NETGEN_JOBS -e CARGO_BUILD_JOBS -e RF_ALLOWED_SYSTEM_LIBS \
        "$image" bash /src/tools/container/inside.sh
}
# the finished file in a container that has only what Ubuntu 22.04 comes with, and then with a
# Vulkan driver package installed (a software GPU), and with a virtual display but no Vulkan
# (the program must print its one clear message)
run_tests() {
    local rc=0
    for mode in bare gpu novulkan; do
        echo "== test in a clean Ubuntu 22.04 container: $mode"
        podman run --rm -v "$root/tools/container:/t:ro" -v "$root/dist:/dist:ro" "$base" \
            bash /t/test-bare.sh "$mode" || rc=1
    done
    return $rc
}
case "$cmd" in
    image) make_image ;;
    build) make_image; build ;;
    test) run_tests ;;
    shell) make_image; mkdir -p "$cache"/{cargo,target,occt,netgen,work,appimagetool}
           podman run --rm -it -v "$root:/src:ro" -v "$cache:/cache" -v "$root/dist:/out" "$image" bash ;;
    all) make_image; build; run_tests ;;
    *) echo "usage: $0 [all|image|build|test|shell]" >&2; exit 2 ;;
esac
