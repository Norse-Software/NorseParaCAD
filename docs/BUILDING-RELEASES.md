# Building a release AppImage

A release is built inside an **Ubuntu 22.04 container** (glibc 2.35) with rootless **podman**. A
program built against an old C library runs on old and new Linux systems; one built on a current
rolling distribution does not run on older ones. The container also makes the build the same on every
machine.

The AppImage is *slim*: it holds the program, the OpenCASCADE libraries, the Netgen mesher libraries
with Norse ParaCAD's small shim, and a fallback copy of the C++ runtime. It does **not** hold a graphics
driver, the Vulkan loader, the C library, X11, Wayland or any other system library. The machine that
runs it needs a Vulkan driver (see `QUICKSTART.md`); if the GPU driver fails it tries once with the
system's own lavapipe software driver when one is installed, and without any working driver the
program prints one clear message and stops.

## 1. Install podman

Rootless podman is all that is needed (no root, no Docker).

- Ubuntu, Debian: `sudo apt install podman`
- Fedora: `sudo dnf install podman`
- Arch: `sudo pacman -S podman` (and `slirp4netns` or `passt` for the network, if it asks)
- Slackware: build it from SlackBuilds, or use a machine with one of the above.

Check with `podman run --rm docker.io/library/ubuntu:22.04 echo hello`. The build needs network
access (packages, the Rust toolchain, the OpenCASCADE and Netgen sources, the pinned appimagetool).
Disk: about 15 GB for the cache after the first build. Memory: the build uses 3 compile jobs for
OpenCASCADE and 2 for the rest; it runs at the lowest priority so the computer stays usable.

## 2. Build

From the top folder of the repository:

```bash
bash tools/container-build.sh
```

This does, in order:

1. Builds the image `norseparacad-build` from `tools/container/Containerfile` (Ubuntu 22.04, compilers,
   CMake, Ninja, the Rust toolchain pinned there, and a software Vulkan driver for the self-test).
2. Starts the container with the repository mounted **read-only** and copies the source (tracked
   files and new files that are not ignored) to a working copy in the cache folder.
3. Builds OpenCASCADE 7.9.3 (`tools/occt.sh`) and Netgen (`tools/netgen.sh`) once. This is the long
   part: one to several hours. Later runs find them in the cache and only check them.
4. Builds the release program and the slim AppDir (`tools/appimage.sh`, `tools/appdir.sh`), checks
   it (`tools/appdir-check.sh`: nothing but the C and C++ runtime is needed from outside the folder,
   and no symbol needs more than glibc 2.35 or GLIBCXX 3.4.30), and makes the AppImage with the
   pinned appimagetool.
5. Copies the file to `dist/NorseParaCAD-<version>-x86_64.AppImage` (for example
   `NorseParaCAD-26.11.1-alpha-x86_64.AppImage`) and prints its SHA-256.
6. Starts two **clean** Ubuntu 22.04 containers (only what the base system has; one of them with
   `mesa-vulkan-drivers` added) and runs `--selftest` on the finished file there. It also lists
   every library the program needs and does not find.

Parts can be run alone: `tools/container-build.sh image`, `build` (no tests), `test` (only the tests
on the file in `dist/`), `shell` (a shell in the build container).

## 3. Where things go

| What | Where |
|---|---|
| The finished AppImage | `dist/` in the repository (ignored by git) |
| Cargo registry, target folder, OpenCASCADE and Netgen builds, working copy, appimagetool | the cache folder: `RF_CACHE`, by default a folder `.container-cache` **next to** the repository folder, outside it |
| Source code | read-only; the container never writes into the repository except `dist/` |

To also copy the file to another folder (as `tools/deliver-appimage.sh` does), set
`NORSE_PARACAD_RELEASES_DIR` to an existing folder before the build.

## 4. Repeat or start over

- Run the same command again for a new build: it reuses the cache, so only the Rust part is built
  again (minutes). The same version replaces the same file in `dist/`.
- **A new version** is one line in the root `Cargo.toml`: `version` under `[workspace.package]`
  (year.month.number, for example `26.11.2`). The word after it (`alpha`) is `label` under
  `[workspace.metadata.release]`. Together they make the version the program shows (About,
  `--version`, the home screen, the MCP server, the `application` written into documents:
  `26.11.1 alpha`) and the one in the file name (`26.11.1-alpha`); `tools/version.sh` prints both
  for the scripts.
- Changing `tools/occt.sh` or `tools/netgen.sh` (a new version or other build options) rebuilds that
  part. Deleting the cache folder starts from nothing.
- To change the Rust version, edit `RUST_VERSION` at the top of `tools/container/Containerfile`.
- `OCCT_JOBS`, `NETGEN_JOBS` and `CARGO_BUILD_JOBS` set the number of compile jobs (3, 2, 2).

## 5. A build without the container

`bash tools/appimage.sh` on the machine itself builds the same way with that machine's compilers and
C library. The result then runs only on systems at least as new as the build machine; use it for
trying things, not for releases. `RF_APPDIR_MODE=host bash tools/appimage.sh` makes the old large
development AppImage that also carries a Vulkan loader and a software driver.

## 6. On GitHub

The workflow `.github/workflows/ci.yml` has a job `appimage` that does the same on a GitHub runner.
It runs only when started by hand (**Actions**, **CI**, **Run workflow**, tick *Also build the release
AppImage*) and keeps the file as a workflow artefact. It does not publish anything.

## 7. Signing a release

The program's **Check for updates** button (and `norseparacad update`) installs a new version only
when the release on GitHub carries a `SHA256SUMS` file signed with the Norse release key, the
Ed25519 key shared by all Norse apps. Its public half is built into the program
(`crates/norse-update/release-keys.txt`, one `release <id> <key>` line per trusted key). The private
half is held only by the publisher, Tux of Valhalla, offline, outside every repository and synced folder; no one else can sign
a release, and nothing here ever needs to see the key.

For each release:

1. Check the version (`tools/version.sh`, set in the root `Cargo.toml`) and build the AppImage (§2).
   It ends up in `dist/` as `NorseParaCAD-<version>-x86_64.AppImage`, for example
   `NorseParaCAD-26.11.1-alpha-x86_64.AppImage`.
2. `bash tools/release-check.sh` must say `ok` (it fails while `release-keys.txt` trusts no key;
   `tools/appimage.sh` prints a warning then).
3. Point the signing tool at the key for this terminal only, then sign:

   ```bash
   export NORSE_RELEASE_KEY=<the path of your release key file>
   bash tools/release-sign.sh dist
   ```

   Without `NORSE_RELEASE_KEY` the tool looks in `~/.config/norse-release/release.key`. The script
   builds the signing tool `norse-release` (a separate program, never part of Norse ParaCAD), writes
   `dist/SHA256SUMS` for this version's AppImage, signs it into `dist/SHA256SUMS.sig`, and checks the
   signature against the keys built into this tree and the checksum against the file. A `WARNING`
   means the key that signed is not in `release-keys.txt`: copies built from this tree would refuse
   the update.
4. On GitHub (`Norse-Software/NorseParaCAD`, public from the first release on), make a release whose
   **tag is the version** as in the file name (`26.11.1-alpha`; a leading `v` is fine too). Tick
   *Set as a pre-release* while the version has a label such as `alpha`; an alpha copy also looks at
   pre-releases. Write short release notes: the first lines show in the program's update card.
5. Upload **all three files, unchanged**: the AppImage, `SHA256SUMS` and `SHA256SUMS.sig`. A release
   without the two checksum files is shown, but not installed.

Anyone can check a download by hand: `sha256sum -c --ignore-missing SHA256SUMS` next to the files,
and `norse-release verify --files SHA256SUMS` (built with
`cargo build --release -p norse-update --features sign --bin norse-release`) for the signature.

Changing the key later: make a new key with a new id and add its public line to `release-keys.txt`
next to the old one. Releases signed with the old key then bring that list to everyone; once they
have it, sign with the new key, and remove the old line last. (A `SHA256SUMS.sig` may hold one line
per key; one valid line by a trusted key is enough.)
