# Third-party notices

Norse ParaCAD is made by Tux of Valhalla for Norse Software, and is licensed under the MIT licence (`LICENSE`).

## Origin

Based on Datum (now InventCraft, MIT licence), Copyright (c) 2026 SIA IITEG.

The licence text of that original work is kept unchanged in
`LICENSES/Origin-MIT.txt`.

The original project was renamed to InventCraft from its version 0.3.0 (MIT licence, unchanged;
source: https://github.com/Artis-98/inventcraft, checked 29 Oct 2026).
The `oracle/` folder holds scripts, reference data and images that come from that project or were
produced by it; the notice above applies to them. `crates/sf-io/src/legacy.rs` only reads its old
file format (data, no code copied).

## Libraries

### OpenCASCADE Technology (OCCT) 7.9.3

The geometry kernel. Licence: GNU LGPL version 2.1 with the Open CASCADE
exception (texts: `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt` in the
OCCT source).

- Source: <https://github.com/Open-Cascade-SAS/OCCT>, tag `V7_9_3`, commit
  `a016080bf6738d6aeae020badee4e888ad1540a5`, built unmodified by `tools/occt.sh`.
- Norse ParaCAD links OCCT as shared libraries and ships them as separate files, so
  anyone can replace them with their own build of the same library.
- Built without the Visualization and Draw modules and without optional
  third-party components (FreeType, Tcl/Tk, TBB, Draco, RapidJSON, VTK, OpenGL).

### Liberation Sans (Regular and Bold)

The lettering of drawings in pictures, and the table of letter widths every
drawing file is laid out by (`crates/sf-drawing/fonts/`). Licence: SIL Open
Font License 1.1 (`LICENSES/OFL-1.1.txt`). The fonts are unmodified. Their own
notice reads: "Digitized data copyright (c) 2010 Google Corporation.
Copyright (c) 2012 Red Hat, Inc."

### Noto Sans Regular

The text of the program's windows (`assets/fonts/NotoSans-Regular.ttf`, version 2.015, 0.6 MB,
compiled into the program by `crates/sf-gui/src/fonts.rs` and also shipped as a file in the
AppImage). Licence: SIL Open Font License 1.1 (`assets/fonts/NotoSans-LICENSE.txt`, which holds
the text of `LICENSES/OFL-1.1.txt`). The font is unmodified. Its own notice reads: "Copyright 2022
The Noto Project Authors (https://github.com/notofonts/latin-greek-cyrillic)".

### Noto Sans Medium

The titles and captions of the program's windows (`assets/fonts/NotoSans-Medium-subset.ttf`,
version 2.015, 0.13 MB, compiled into the program by `crates/sf-gui/src/fonts.rs`). It is cut
down with fontTools `pyftsubset` to the Latin letters, punctuation, currency signs, arrows and
mathematical signs (the hinting is kept); nothing else is changed. The Open Font License allows
this; the font declares no Reserved Font Name. Licence: SIL Open Font License 1.1
(`assets/fonts/NotoSans-LICENSE.txt`). Its own notice reads: "Copyright 2022 The Noto Project
Authors (https://github.com/notofonts/latin-greek-cyrillic)".

### DejaVu Sans

The geometric symbols the ribbon and a few labels use, which the other fonts lack; the program
reads it from the system (or from `usr/share/fonts` in the AppImage, which carries the file and
its licence in `usr/share/licenses/dejavu-fonts`). Licence: the Bitstream Vera / DejaVu font
licence (free to use, copy and ship). The font is unmodified.

### egui default fonts (inside the `epaint_default_fonts` crate)

egui, the window toolkit, carries four fonts that are compiled into the program as fall-backs
behind Noto Sans: Hack (MIT, with the Bitstream Vera notice, `LICENSES/Hack-font-licence.txt`),
Ubuntu-Light (Ubuntu Font Licence 1.0, `LICENSES/Ubuntu-font-1.0.txt`), Noto Emoji (SIL OFL 1.1,
`LICENSES/OFL-1.1-egui-default-fonts.txt`) and emoji-icon-font (MIT,
`LICENSES/emoji-icon-font-MIT.txt`). They are unmodified. The Ubuntu Font Licence allows use and
redistribution with the licence text; it is not on the usual open-source lists of permissive
licences, so it is named here on purpose.

### tiny-skia (BSD-3-Clause), ttf-parser (MIT or Apache-2.0), blake2 (MIT or Apache-2.0)

Drawing a sheet as a picture, reading the outlines of the letters, and
fingerprinting the files a drawing refers to.

### Netgen 6.2.2608 (nglib), optional

The tetrahedral mesher of the stress analysis (`crates/sf-netgen`). Licence: GNU LGPL version 2.1
(the text is `LICENSE` in the Netgen source, shipped as `usr/share/licenses/netgen/LICENSE` with a
`NOTICE.txt` in the AppImage). Also compiled into it: gzstream (LGPL-2.1 or later, Copyright (C)
2001 Deepak Bandyopadhyay, Lutz Kettner) and moodycamel ConcurrentQueue (Boost Software License
1.0). The licence reading is in `spikes/netgen/LICENCE-AUDIT.md`.

- Why: a boundary-fitting, second-order tetrahedral mesh of a part, with local size control; the
  simple grid mesher of `sf-fem` gives stair-stepped boundaries that are no good at holes.
- Source: <https://github.com/NGSolve/netgen>, tag `v6.2.2608`, commit
  `96e5682f6ea43ba77ba3bb2ae4bb4bd1791f506e`, built unmodified by `tools/netgen.sh` (the mesher
  library only: no GUI, Python, OpenCASCADE interface or MPI).
- Replaceable: `libnglib.so` and `libngcore.so` are separate shared files. Norse ParaCAD does not
  link to them when it is built; it opens its own small C shim `librf_netgen.so` (MIT, source
  `crates/sf-netgen/cpp/shim.cpp`) at run time, which finds the two libraries next to itself.
  Anyone can replace them with their own build of the same Netgen version. Without them Norse ParaCAD
  works and says "mesher not available".

### libloading 0.8 (ISC)

Opens the mesher's shim library at run time (`crates/sf-netgen`). Source:
<https://github.com/nagisa/rust_libloading>. It brings in `cfg-if` (MIT or Apache-2.0).

### norse-update (MIT), vendored in `crates/norse-update`

The updater behind Check for updates: Copyright (c) 2026 Norse Office contributors, from the Norse
Charts source of the same organisation, licensed there as MIT OR Apache-2.0 and taken here under
MIT (text in `crates/norse-update/LICENSE` and `LICENSES/norse-update-MIT.txt`). It is the only
code of the program that makes a network request, and only when the person asks. Its HTTPS goes
through ureq (MIT or Apache-2.0), rustls (Apache-2.0, ISC or MIT) with ring (Apache-2.0 and ISC),
and the Mozilla root certificates of webpki-roots (CDLA-Permissive-2.0, `LICENSES/CDLA-Permissive-2.0.txt`);
signatures are checked with ed25519-dalek (BSD-3-Clause). They are listed with the other crates
below.

### Interface icons (`crates/sf-icons/house`)

The interface icon set and its generator are adapted from the interface icons of Norse Vecpixel, Copyright (c) 2026 Norse Software, MIT licence (the text of `LICENSE`); they are rasterised by resvg (MIT or Apache-2.0).

## Libraries bundled in the AppImage

The release AppImage is built in an Ubuntu 22.04 container (`tools/container-build.sh`, see
`docs/BUILDING-RELEASES.md`) and is slim: it carries only the libraries below, in `usr/lib`. It does not
carry a graphics driver or any system library: the C library, the Vulkan loader and driver, Mesa, LLVM,
X11, Wayland, `libxkbcommon`, `libudev`, OpenGL/EGL, `libdrm` and ICU are the system's own and are not
shipped. The folder `usr/share/licenses/` of the AppImage holds this file and every text in `LICENSES/`.

| Library (files in the AppImage) | Version | Licence | Used for |
|---|---|---|---|
| OpenCASCADE `usr/lib/libTK*.so.7.9` | 7.9.3 (built by `tools/occt.sh`) | LGPL-2.1 with the Open CASCADE exception | Geometry kernel (see above) |
| Netgen `usr/lib/libnglib.so`, `usr/lib/libngcore.so` | 6.2.2608 (built by `tools/netgen.sh`) | LGPL-2.1 | Mesher of the stress analysis (see above) |
| `usr/lib/librf_netgen.so` | this source tree | MIT | Our shim that opens the two Netgen libraries |
| `usr/lib/compat/libstdc++.so.6`, `usr/lib/compat/libgcc_s.so.1` | GCC 12 runtime of Ubuntu 22.04 (`libstdc++6` and `libgcc-s1` 12.3.0-1ubuntu1~22.04.3) | GPL-3.0-or-later with the GCC Runtime Library Exception 3.1 | C++ runtime that OpenCASCADE and Netgen need. Used only when the system has none or an older one; otherwise the system's own is used (`AppRun` decides) |

The libraries are built or copied unmodified on Ubuntu 22.04 (glibc 2.35). No symbol of the program
or of these libraries needs a newer C library than glibc 2.35 or a newer C++ runtime than GLIBCXX
3.4.30; `tools/appdir-check.sh` checks that on every build. Two system libraries that the AppImage
needs are left to the system on purpose, because every Linux system has them: the C library
(`libc`, `libm` and its partners) and, for Netgen, zlib (`libz.so.1`).

Fonts shipped as files: Noto Sans Regular and DejaVu Sans (see above); Noto Sans Medium is compiled
into the program only. Liberation Sans is not a file in
the AppImage: it is compiled into the program (SIL OFL 1.1).

### Written offer of source for the LGPL libraries

This applies to OpenCASCADE and Netgen (with gzstream; GNU LGPL 2.1 or later), and, though its runtime
exception means no such duty, to `libstdc++` and `libgcc_s` as well.

The complete corresponding source of each library in the table, in the version that is in the AppImage,
can be obtained:

- OpenCASCADE 7.9.3: <https://github.com/Open-Cascade-SAS/OCCT>, tag `V7_9_3`, commit
  `a016080bf6738d6aeae020badee4e888ad1540a5`. Built unmodified; the build script is `tools/occt.sh`
  in the Norse ParaCAD source.
- Netgen 6.2.2608: <https://github.com/NGSolve/netgen>, tag `v6.2.2608`, commit
  `96e5682f6ea43ba77ba3bb2ae4bb4bd1791f506e`. Built unmodified; the build script is `tools/netgen.sh`.
- `libstdc++` and `libgcc_s` (GCC 12 runtime of Ubuntu 22.04): the Ubuntu source package `gcc-12` of the
  same version (<https://packages.ubuntu.com>, source files at
  <https://archive.ubuntu.com/ubuntu/pool/main/g/gcc-12/>); upstream project: <https://gcc.gnu.org>.

You may replace any of these libraries with your own build of the same library: they are separate
files in `usr/lib` of the AppImage (run `NorseParaCAD-<version>-x86_64.AppImage --appimage-extract` to
unpack it, replace the file, and start `AppRun`). If the links above stop working, ask for the source
in an issue at <https://github.com/Norse-Software/NorseParaCAD/issues> (no e-mail address is needed) and it
will be provided. This offer is valid for at least three years from the date of each release that
contains the library. The AppImage holds the same offer in `usr/share/licenses/norseparacad/SOURCE-OFFER.txt`.

## Catalogue data

The tables of the parts catalogue (`crates/sf-standards/data`) are dimensions re-keyed by the
program's makers from the standards they cite (licence `facts`: no text, figures or table layout
of any standard are reproduced), and a few choices of the program itself (MIT). No values are
copied from third-party data yet. Every row names its source, licence and verified flag; the
sources are listed in `crates/sf-standards/data/sources.toml` and by the command `catalog.sources`.
The rules, the allowed licences and the meaning of the verified flag are in
`docs/CATALOGUE-DATA.md`, which will also carry the credit for any openly licensed data that is
copied later.

## Crates from crates.io

The program is written in Rust and links the crates below. The table is generated: run
`python3 tools/gen-notices.py` (no network; it reads `Cargo.lock` and the cargo registry cache) to
rewrite it, `--check` to see whether it is current. Where a crate offers a choice of licences ("A OR B")
the most permissive one is taken (order: MIT, MIT-0, Apache-2.0, BSD-3-Clause, BSD-2-Clause, ISC, Zlib,
and so on), and that choice is made here for each crate. The licence texts are in `LICENSES/`; the
crates' own licence files with their copyright lines are in `LICENSES/crate-licence-files.txt`.

<!-- crates:begin (generated by tools/gen-notices.py, do not edit by hand) -->

577 crates from crates.io (one row per name and version), read from `Cargo.lock` and the `Cargo.toml` of each crate in the cargo registry cache. This is a superset of what is linked into the program: it also holds crates that run only at build time and crates for other platforms.

| Crate | Version | Licence as declared (SPDX) | Licence taken here |
|---|---|---|---|
| ab_glyph | 0.2.32 | Apache-2.0 | Apache-2.0 |
| ab_glyph_rasterizer | 0.1.10 | Apache-2.0 | Apache-2.0 |
| accesskit | 0.24.1 | MIT OR Apache-2.0 | MIT |
| accesskit_atspi_common | 0.18.1 | MIT OR Apache-2.0 | MIT |
| accesskit_consumer | 0.35.0 | MIT OR Apache-2.0 | MIT |
| accesskit_consumer | 0.36.0 | MIT OR Apache-2.0 | MIT |
| accesskit_consumer | 0.38.0 | MIT OR Apache-2.0 | MIT |
| accesskit_macos | 0.26.3 | MIT OR Apache-2.0 | MIT |
| accesskit_unix | 0.21.1 | MIT OR Apache-2.0 | MIT |
| accesskit_windows | 0.32.1 | MIT OR Apache-2.0 | MIT |
| accesskit_winit | 0.32.2 | Apache-2.0 | Apache-2.0 |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | MIT |
| ahash | 0.8.12 | MIT OR Apache-2.0 | MIT |
| allocator-api2 | 0.2.21 | MIT OR Apache-2.0 | MIT |
| android-activity | 0.6.1 | MIT OR Apache-2.0 | MIT |
| android-properties | 0.2.2 | MIT | MIT |
| android_system_properties | 0.1.6 | MIT OR Apache-2.0 | MIT |
| anstyle | 1.0.14 | MIT OR Apache-2.0 | MIT |
| approx | 0.5.1 | Apache-2.0 | Apache-2.0 |
| arboard | 3.6.1 | MIT OR Apache-2.0 | MIT |
| arrayref | 0.3.9 | BSD-2-Clause | BSD-2-Clause |
| arrayvec | 0.7.8 | MIT OR Apache-2.0 | MIT |
| as-raw-xcb-connection | 1.0.1 | MIT OR Apache-2.0 | MIT |
| ash | 0.38.0+1.3.281 | MIT OR Apache-2.0 | MIT |
| async-broadcast | 0.7.2 | MIT OR Apache-2.0 | MIT |
| async-channel | 2.5.0 | Apache-2.0 OR MIT | MIT |
| async-executor | 1.14.0 | Apache-2.0 OR MIT | MIT |
| async-io | 2.6.0 | Apache-2.0 OR MIT | MIT |
| async-lock | 3.4.2 | Apache-2.0 OR MIT | MIT |
| async-process | 2.5.0 | Apache-2.0 OR MIT | MIT |
| async-recursion (compile-time (proc-macro)) | 1.2.0 | MIT OR Apache-2.0 | MIT |
| async-signal | 0.2.14 | Apache-2.0 OR MIT | MIT |
| async-task | 4.7.1 | Apache-2.0 OR MIT | MIT |
| async-trait (compile-time (proc-macro)) | 0.1.92 | MIT OR Apache-2.0 | MIT |
| atomic-waker | 1.1.2 | Apache-2.0 OR MIT | MIT |
| atspi | 0.29.0 | Apache-2.0 OR MIT | MIT |
| atspi-common | 0.13.0 | Apache-2.0 OR MIT | MIT |
| atspi-proxies | 0.13.0 | Apache-2.0 OR MIT | MIT |
| autocfg | 1.5.1 | Apache-2.0 OR MIT | MIT |
| base64 | 0.22.1 | MIT OR Apache-2.0 | MIT |
| base64 | 0.23.1 | MIT OR Apache-2.0 | MIT |
| bit-set | 0.10.0 | Apache-2.0 OR MIT | MIT |
| bit-vec | 0.9.1 | Apache-2.0 OR MIT | MIT |
| bitflags | 1.3.2 | MIT OR Apache-2.0 | MIT |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | MIT |
| blake2 | 0.10.6 | MIT OR Apache-2.0 | MIT |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 | MIT |
| block-buffer | 0.12.1 | MIT OR Apache-2.0 | MIT |
| block2 | 0.5.1 | MIT | MIT |
| block2 | 0.6.2 | MIT | MIT |
| blocking | 1.7.0 | Apache-2.0 OR MIT | MIT |
| bumpalo | 3.20.3 | MIT OR Apache-2.0 | MIT |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| bytemuck_derive (compile-time (proc-macro)) | 1.12.1 | Zlib OR Apache-2.0 OR MIT | MIT |
| byteorder | 1.5.0 | Unlicense OR MIT | MIT |
| byteorder-lite | 0.1.0 | Unlicense OR MIT | MIT |
| bytes | 1.12.1 | MIT | MIT |
| calloop | 0.13.0 | MIT | MIT |
| calloop | 0.14.5 | MIT | MIT |
| calloop-wayland-source | 0.3.0 | MIT | MIT |
| calloop-wayland-source | 0.4.1 | MIT | MIT |
| cc | 1.6.0 | MIT OR Apache-2.0 | MIT |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | MIT |
| cfg_aliases | 0.2.2 | MIT | MIT |
| cgl | 0.3.2 | MIT OR Apache-2.0 | MIT |
| chrono | 0.4.45 | MIT OR Apache-2.0 | MIT |
| clap | 4.6.7 | MIT OR Apache-2.0 | MIT |
| clap_builder | 4.6.7 | MIT OR Apache-2.0 | MIT |
| clap_lex | 1.1.1 | MIT OR Apache-2.0 | MIT |
| clipboard-win | 5.4.1 | BSL-1.0 | BSL-1.0 |
| codespan-reporting | 0.13.1 | Apache-2.0 | Apache-2.0 |
| color | 0.3.3 | Apache-2.0 OR MIT | MIT |
| combine | 4.6.8 | MIT | MIT |
| concurrent-queue | 2.5.0 | Apache-2.0 OR MIT | MIT |
| const-random | 0.1.18 | MIT OR Apache-2.0 | MIT |
| const-random-macro (compile-time (proc-macro)) | 0.1.16 | MIT OR Apache-2.0 | MIT |
| core-foundation | 0.9.4 | MIT OR Apache-2.0 | MIT |
| core-foundation-sys | 0.8.7 | MIT OR Apache-2.0 | MIT |
| core-graphics | 0.23.2 | MIT OR Apache-2.0 | MIT |
| core-graphics-types | 0.1.3 | MIT OR Apache-2.0 | MIT |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 | MIT |
| cpufeatures | 0.3.1 | MIT OR Apache-2.0 | MIT |
| crc32fast | 1.5.2 | MIT OR Apache-2.0 | MIT |
| crossbeam-utils | 0.8.23 | MIT OR Apache-2.0 | MIT |
| crunchy | 0.2.4 | MIT | MIT |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 | MIT |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 | MIT |
| cursor-icon | 1.2.0 | MIT OR Apache-2.0 OR Zlib | MIT |
| curve25519-dalek | 5.0.0 | BSD-3-Clause | BSD-3-Clause |
| curve25519-dalek-derive (compile-time (proc-macro)) | 0.1.1 | MIT OR Apache-2.0 | MIT |
| cxx | 1.0.203 | MIT OR Apache-2.0 | MIT |
| cxx-build | 1.0.203 | MIT OR Apache-2.0 | MIT |
| cxxbridge-cmd | 1.0.203 | MIT OR Apache-2.0 | MIT |
| cxxbridge-flags | 1.0.203 | MIT OR Apache-2.0 | MIT |
| cxxbridge-macro (compile-time (proc-macro)) | 1.0.203 | MIT OR Apache-2.0 | MIT |
| darling | 0.24.1 | MIT | MIT |
| darling_core | 0.24.1 | MIT | MIT |
| darling_macro (compile-time (proc-macro)) | 0.24.1 | MIT | MIT |
| data-url | 0.3.2 | MIT OR Apache-2.0 | MIT |
| defer | 0.2.1 | MIT OR Apache-2.0 | MIT |
| digest | 0.10.7 | MIT OR Apache-2.0 | MIT |
| digest | 0.11.3 | MIT OR Apache-2.0 | MIT |
| dispatch | 0.2.0 | MIT | MIT |
| dispatch2 | 0.3.1 | Zlib OR Apache-2.0 OR MIT | MIT |
| displaydoc (compile-time (proc-macro)) | 0.2.7 | MIT OR Apache-2.0 | MIT |
| dlib | 0.5.3 | MIT | MIT |
| document-features (compile-time (proc-macro)) | 0.2.12 | MIT OR Apache-2.0 | MIT |
| downcast-rs | 1.2.1 | MIT OR Apache-2.0 | MIT |
| dpi | 0.1.2 | Apache-2.0 AND MIT | Apache-2.0 AND MIT |
| duplicate (compile-time (proc-macro)) | 2.0.1 | MIT OR Apache-2.0 | MIT |
| dyn-clone | 1.0.20 | MIT OR Apache-2.0 | MIT |
| dyn-stack | 0.13.2 | MIT | MIT |
| dyn-stack-macros (compile-time (proc-macro)) | 0.1.3 | MIT | MIT |
| ecolor | 0.36.2 | MIT OR Apache-2.0 | MIT |
| ed25519 | 3.0.0 | Apache-2.0 OR MIT | MIT |
| ed25519-dalek | 3.0.0 | BSD-3-Clause | BSD-3-Clause |
| eframe | 0.36.2 | MIT OR Apache-2.0 | MIT |
| egui | 0.36.2 | MIT OR Apache-2.0 | MIT |
| egui-wgpu | 0.36.2 | MIT OR Apache-2.0 | MIT |
| egui-winit | 0.36.2 | MIT OR Apache-2.0 | MIT |
| egui_dock | 0.21.1 | MIT | MIT |
| egui_glow | 0.36.2 | MIT OR Apache-2.0 | MIT |
| either | 1.19.0 | MIT OR Apache-2.0 | MIT |
| emath | 0.36.2 | MIT OR Apache-2.0 | MIT |
| endi | 1.1.1 | MIT | MIT |
| enum-as-inner (compile-time (proc-macro)) | 0.6.1 | MIT OR Apache-2.0 | MIT |
| enumflags2 | 0.7.12 | MIT OR Apache-2.0 | MIT |
| enumflags2_derive (compile-time (proc-macro)) | 0.7.12 | MIT OR Apache-2.0 | MIT |
| epaint | 0.36.2 | MIT OR Apache-2.0 | MIT |
| epaint_default_fonts | 0.36.2 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 | MIT AND OFL-1.1 AND Ubuntu-font-1.0 |
| equator | 0.2.2 | MIT | MIT |
| equator | 0.6.0 | MIT | MIT |
| equator-macro (compile-time (proc-macro)) | 0.2.1 | MIT | MIT |
| equator-macro (compile-time (proc-macro)) | 0.6.0 | MIT | MIT |
| equivalent | 1.0.2 | Apache-2.0 OR MIT | MIT |
| errno | 0.3.14 | MIT OR Apache-2.0 | MIT |
| error-code | 3.4.0 | BSL-1.0 | BSL-1.0 |
| euclid | 0.22.14 | MIT OR Apache-2.0 | MIT |
| event-listener | 5.4.2 | Apache-2.0 OR MIT | MIT |
| event-listener-strategy | 0.5.4 | Apache-2.0 OR MIT | MIT |
| faer | 0.24.4 | MIT | MIT |
| faer-traits | 0.24.0 | MIT | MIT |
| fastrand | 2.5.0 | Apache-2.0 OR MIT | MIT |
| fax | 0.2.7 | MIT | MIT |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 | MIT |
| fearless_simd | 0.4.1 | Apache-2.0 OR MIT | MIT |
| fiat-crypto | 0.3.0 | MIT OR Apache-2.0 OR BSD-1-Clause | MIT |
| find-msvc-tools | 0.1.14 | MIT OR Apache-2.0 | MIT |
| flate2 | 1.1.10 | MIT OR Apache-2.0 | MIT |
| float-cmp | 0.9.0 | MIT | MIT |
| foldhash | 0.2.0 | Zlib | Zlib |
| font-types | 0.12.6 | MIT OR Apache-2.0 | MIT |
| foreign-types | 0.5.0 | MIT OR Apache-2.0 | MIT |
| foreign-types-macros (compile-time (proc-macro)) | 0.2.4 | MIT OR Apache-2.0 | MIT |
| foreign-types-shared | 0.3.1 | MIT OR Apache-2.0 | MIT |
| form_urlencoded | 1.2.2 | MIT OR Apache-2.0 | MIT |
| futures | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-channel | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-core | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-executor | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-io | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-lite | 2.6.1 | Apache-2.0 OR MIT | MIT |
| futures-macro (compile-time (proc-macro)) | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-sink | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-task | 0.3.34 | MIT OR Apache-2.0 | MIT |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | MIT |
| gemm | 0.19.0 | MIT | MIT |
| gemm-c32 | 0.19.0 | MIT | MIT |
| gemm-c64 | 0.19.0 | MIT | MIT |
| gemm-common | 0.19.0 | MIT | MIT |
| gemm-f16 | 0.19.0 | MIT | MIT |
| gemm-f32 | 0.19.0 | MIT | MIT |
| gemm-f64 | 0.19.0 | MIT | MIT |
| generativity | 1.2.1 | MIT OR Apache-2.0 | MIT |
| generic-array | 0.14.7 | MIT | MIT |
| gethostname | 1.1.0 | Apache-2.0 | Apache-2.0 |
| getrandom | 0.2.17 | MIT OR Apache-2.0 | MIT |
| getrandom | 0.3.4 | MIT OR Apache-2.0 | MIT |
| getrandom | 0.4.3 | MIT OR Apache-2.0 | MIT |
| gl_generator | 0.14.0 | Apache-2.0 | Apache-2.0 |
| glam | 0.30.10 | MIT OR Apache-2.0 | MIT |
| glam | 0.31.1 | MIT OR Apache-2.0 | MIT |
| glam | 0.32.1 | MIT OR Apache-2.0 | MIT |
| glam | 0.33.12 | MIT OR Apache-2.0 | MIT |
| glifo | 0.2.0 | Apache-2.0 OR MIT | MIT |
| glow | 0.17.0 | MIT OR Apache-2.0 OR Zlib | MIT |
| glutin | 0.32.3 | Apache-2.0 | Apache-2.0 |
| glutin-winit | 0.5.0 | MIT | MIT |
| glutin_egl_sys | 0.7.1 | Apache-2.0 | Apache-2.0 |
| glutin_glx_sys | 0.6.1 | Apache-2.0 | Apache-2.0 |
| glutin_wgl_sys | 0.6.1 | Apache-2.0 | Apache-2.0 |
| gpu-allocator | 0.28.0 | MIT OR Apache-2.0 | MIT |
| guillotiere | 0.7.0 | MIT OR Apache-2.0 | MIT |
| half | 2.7.1 | MIT OR Apache-2.0 | MIT |
| harfrust | 0.12.0 | MIT | MIT |
| hashbrown | 0.16.1 | MIT OR Apache-2.0 | MIT |
| hashbrown | 0.17.1 | MIT OR Apache-2.0 | MIT |
| heck | 0.5.0 | MIT OR Apache-2.0 | MIT |
| hermit-abi | 0.5.3 | MIT OR Apache-2.0 | MIT |
| hex | 0.4.3 | MIT OR Apache-2.0 | MIT |
| http | 1.5.0 | MIT OR Apache-2.0 | MIT |
| httparse | 1.10.1 | MIT OR Apache-2.0 | MIT |
| hybrid-array | 0.4.15 | MIT OR Apache-2.0 | MIT |
| iana-time-zone | 0.1.65 | MIT OR Apache-2.0 | MIT |
| iana-time-zone-haiku | 0.1.2 | MIT OR Apache-2.0 | MIT |
| icu_collections | 2.3.0 | Unicode-3.0 | Unicode-3.0 |
| icu_locale_core | 2.3.0 | Unicode-3.0 | Unicode-3.0 |
| icu_normalizer | 2.3.0 | Unicode-3.0 | Unicode-3.0 |
| icu_normalizer_data | 2.3.0 | Unicode-3.0 | Unicode-3.0 |
| icu_properties | 2.3.0 | Unicode-3.0 | Unicode-3.0 |
| icu_properties_data | 2.3.0 | Unicode-3.0 | Unicode-3.0 |
| icu_provider | 2.3.1 | Unicode-3.0 | Unicode-3.0 |
| ident_case | 1.0.1 | MIT OR Apache-2.0 | MIT |
| idna | 1.1.0 | MIT OR Apache-2.0 | MIT |
| idna_adapter | 1.2.2 | Apache-2.0 OR MIT | MIT |
| image | 0.25.10 | MIT OR Apache-2.0 | MIT |
| imagesize | 0.13.0 | MIT | MIT |
| indexmap | 2.14.2 | Apache-2.0 OR MIT | MIT |
| interpol (compile-time (proc-macro)) | 0.2.1 | MIT | MIT |
| itertools | 0.15.0 | MIT OR Apache-2.0 | MIT |
| itoa | 1.0.18 | MIT OR Apache-2.0 | MIT |
| jni | 0.22.4 | MIT OR Apache-2.0 | MIT |
| jni-macros (compile-time (proc-macro)) | 0.22.4 | MIT OR Apache-2.0 | MIT |
| jni-sys | 0.3.1 | MIT OR Apache-2.0 | MIT |
| jni-sys | 0.4.1 | MIT OR Apache-2.0 | MIT |
| jni-sys-macros (compile-time (proc-macro)) | 0.4.1 | MIT OR Apache-2.0 | MIT |
| jobserver | 0.1.35 | MIT OR Apache-2.0 | MIT |
| js-sys | 0.3.106 | MIT OR Apache-2.0 | MIT |
| khronos-egl | 6.0.0 | MIT OR Apache-2.0 | MIT |
| khronos_api | 3.1.0 | Apache-2.0 | Apache-2.0 |
| kurbo | 0.11.3 | Apache-2.0 OR MIT | MIT |
| kurbo | 0.13.1 | Apache-2.0 OR MIT | MIT |
| libc | 0.2.190 | MIT OR Apache-2.0 | MIT |
| libloading | 0.8.9 | ISC | ISC |
| libm | 0.2.16 | MIT | MIT |
| libredox | 0.1.25 | MIT | MIT |
| linebender_resource_handle | 0.1.1 | Apache-2.0 OR MIT | MIT |
| link-cplusplus | 1.0.12 | MIT OR Apache-2.0 | MIT |
| linux-raw-sys | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | MIT |
| linux-raw-sys | 0.4.15 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | MIT |
| litemap | 0.8.3 | Unicode-3.0 | Unicode-3.0 |
| litrs | 1.0.0 | MIT OR Apache-2.0 | MIT |
| lock_api | 0.4.14 | MIT OR Apache-2.0 | MIT |
| log | 0.4.34 | MIT OR Apache-2.0 | MIT |
| matrixmultiply | 0.3.11 | MIT OR Apache-2.0 | MIT |
| memchr | 2.8.3 | Unlicense OR MIT | MIT |
| memmap2 | 0.9.11 | MIT OR Apache-2.0 | MIT |
| memoffset | 0.9.1 | MIT | MIT |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 | MIT |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 | MIT |
| mio | 1.2.4 | MIT | MIT |
| moxcms | 0.8.1 | BSD-3-Clause OR Apache-2.0 | Apache-2.0 |
| naga | 30.0.1 | MIT OR Apache-2.0 | MIT |
| naga-types | 30.0.1 | MIT OR Apache-2.0 | MIT |
| nalgebra | 0.35.0 | Apache-2.0 | Apache-2.0 |
| nano-gemm | 0.2.2 | MIT | MIT |
| nano-gemm-c32 | 0.2.1 | MIT | MIT |
| nano-gemm-c64 | 0.2.1 | MIT | MIT |
| nano-gemm-codegen | 0.2.1 | MIT | MIT |
| nano-gemm-core | 0.2.1 | MIT | MIT |
| nano-gemm-f32 | 0.2.1 | MIT | MIT |
| nano-gemm-f64 | 0.2.1 | MIT | MIT |
| ndk | 0.9.0 | MIT OR Apache-2.0 | MIT |
| ndk-context | 0.1.1 | MIT OR Apache-2.0 | MIT |
| ndk-sys | 0.6.0+11769913 | MIT OR Apache-2.0 | MIT |
| nohash-hasher | 0.2.0 | Apache-2.0 OR MIT | MIT |
| num-bigint | 0.4.8 | MIT OR Apache-2.0 | MIT |
| num-complex | 0.4.6 | MIT OR Apache-2.0 | MIT |
| num-integer | 0.1.47 | MIT OR Apache-2.0 | MIT |
| num-rational | 0.4.2 | MIT OR Apache-2.0 | MIT |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | MIT |
| num_cpus | 1.17.0 | MIT OR Apache-2.0 | MIT |
| num_enum | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | MIT |
| num_enum_derive (compile-time (proc-macro)) | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 | MIT |
| objc-sys | 0.3.5 | MIT | MIT |
| objc2 | 0.5.3 | MIT | MIT |
| objc2 | 0.6.5 | MIT | MIT |
| objc2-app-kit | 0.2.2 | MIT | MIT |
| objc2-app-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| objc2-cloud-kit | 0.2.2 | MIT | MIT |
| objc2-contacts | 0.2.2 | MIT | MIT |
| objc2-core-data | 0.2.2 | MIT | MIT |
| objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| objc2-core-graphics | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| objc2-core-image | 0.2.2 | MIT | MIT |
| objc2-core-location | 0.2.2 | MIT | MIT |
| objc2-encode | 4.1.0 | MIT | MIT |
| objc2-foundation | 0.2.2 | MIT | MIT |
| objc2-foundation | 0.3.2 | MIT | MIT |
| objc2-io-surface | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| objc2-link-presentation | 0.2.2 | MIT | MIT |
| objc2-metal | 0.2.2 | MIT | MIT |
| objc2-metal | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| objc2-quartz-core | 0.2.2 | MIT | MIT |
| objc2-quartz-core | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| objc2-symbols | 0.2.2 | MIT | MIT |
| objc2-ui-kit | 0.2.2 | MIT | MIT |
| objc2-ui-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT |
| objc2-uniform-type-identifiers | 0.2.2 | MIT | MIT |
| objc2-user-notifications | 0.2.2 | MIT | MIT |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | MIT |
| orbclient | 0.3.55 | MIT | MIT |
| ordered-float | 5.5.0 | MIT | MIT |
| ordered-stream | 0.2.0 | MIT OR Apache-2.0 | MIT |
| owned_ttf_parser | 0.25.1 | Apache-2.0 | Apache-2.0 |
| parking | 2.2.1 | Apache-2.0 OR MIT | MIT |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | MIT |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 | MIT |
| paste (compile-time (proc-macro)) | 1.0.15 | MIT OR Apache-2.0 | MIT |
| pastey (compile-time (proc-macro)) | 0.2.3 | MIT OR Apache-2.0 | MIT |
| peniko | 0.6.1 | Apache-2.0 OR MIT | MIT |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 | MIT |
| phf | 0.13.1 | MIT | MIT |
| phf_generator | 0.13.1 | MIT | MIT |
| phf_macros (compile-time (proc-macro)) | 0.13.1 | MIT | MIT |
| phf_shared | 0.13.1 | MIT | MIT |
| pico-args | 0.5.0 | MIT | MIT |
| pin-project | 1.1.13 | Apache-2.0 OR MIT | MIT |
| pin-project-internal (compile-time (proc-macro)) | 1.1.13 | Apache-2.0 OR MIT | MIT |
| pin-project-lite | 0.2.17 | Apache-2.0 OR MIT | MIT |
| piper | 0.2.5 | MIT OR Apache-2.0 | MIT |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 | MIT |
| plain | 0.2.3 | MIT OR Apache-2.0 | MIT |
| png | 0.17.16 | MIT OR Apache-2.0 | MIT |
| png | 0.18.1 | MIT OR Apache-2.0 | MIT |
| polling | 3.11.0 | Apache-2.0 OR MIT | MIT |
| pollster | 0.4.0 | Apache-2.0 OR MIT | MIT |
| pollster | 1.0.1 | Apache-2.0 OR MIT | MIT |
| polycool | 0.4.0 | MIT OR Apache-2.0 | MIT |
| portable-atomic | 1.15.0 | Apache-2.0 OR MIT | MIT |
| portable-atomic-util | 0.2.8 | Apache-2.0 OR MIT | MIT |
| potential_utf | 0.1.6 | Unicode-3.0 | Unicode-3.0 |
| presser | 0.3.1 | MIT OR Apache-2.0 | MIT |
| private-gemm-x86 | 0.1.22 | MIT | MIT |
| proc-macro-crate | 3.5.0 | MIT OR Apache-2.0 | MIT |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | MIT |
| proc-macro2-diagnostics | 0.10.1 | MIT OR Apache-2.0 | MIT |
| profiling | 1.0.18 | MIT OR Apache-2.0 | MIT |
| pulp | 0.22.3 | MIT | MIT |
| pulp-wasm-simd-flag | 0.1.1 | MIT | MIT |
| pxfm | 0.1.30 | BSD-3-Clause OR Apache-2.0 | Apache-2.0 |
| qd | 0.8.0 | MIT | MIT |
| quick-error | 2.0.1 | MIT OR Apache-2.0 | MIT |
| quick-xml | 0.41.0 | MIT | MIT |
| quote | 1.0.47 | MIT OR Apache-2.0 | MIT |
| r-efi | 5.3.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | MIT |
| r-efi | 6.0.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later | MIT |
| range-alloc | 0.1.5 | MIT OR Apache-2.0 | MIT |
| raw-cpuid | 11.6.0 | MIT | MIT |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib | MIT |
| raw-window-metal | 1.1.0 | MIT OR Apache-2.0 | MIT |
| rawpointer | 0.2.1 | MIT OR Apache-2.0 | MIT |
| read-fonts | 0.41.0 | MIT OR Apache-2.0 | MIT |
| reborrow | 0.5.5 | MIT | MIT |
| redox_syscall | 0.4.1 | MIT | MIT |
| redox_syscall | 0.5.18 | MIT | MIT |
| redox_syscall | 0.9.4 | MIT | MIT |
| ref-cast | 1.0.27 | MIT OR Apache-2.0 | MIT |
| ref-cast-impl (compile-time (proc-macro)) | 1.0.27 | MIT OR Apache-2.0 | MIT |
| renderdoc-sys | 1.1.0 | MIT OR Apache-2.0 | MIT |
| resvg | 0.45.1 | Apache-2.0 OR MIT | MIT |
| rgb | 0.8.53 | MIT | MIT |
| rhai | 1.26.1 | MIT OR Apache-2.0 | MIT |
| rhai_codegen (compile-time (proc-macro)) | 3.2.0 | MIT OR Apache-2.0 | MIT |
| ring | 0.17.14 | Apache-2.0 AND ISC | Apache-2.0 AND ISC |
| rmcp | 3.5.1 | Apache-2.0 | Apache-2.0 |
| rmcp-macros (compile-time (proc-macro)) | 3.5.1 | Apache-2.0 | Apache-2.0 |
| roxmltree | 0.20.0 | MIT OR Apache-2.0 | MIT |
| rustc-hash | 1.1.0 | Apache-2.0 OR MIT | MIT |
| rustc-hash | 2.1.3 | Apache-2.0 OR MIT | MIT |
| rustc_version | 0.4.1 | MIT OR Apache-2.0 | MIT |
| rustix | 0.38.44 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | MIT |
| rustix | 1.1.5 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | MIT |
| rustls | 0.23.46 | Apache-2.0 OR ISC OR MIT | MIT |
| rustls-pki-types | 1.15.1 | MIT OR Apache-2.0 | MIT |
| rustls-webpki | 0.103.16 | ISC | ISC |
| rustversion (compile-time (proc-macro)) | 1.0.23 | MIT OR Apache-2.0 | MIT |
| safe_arch | 1.2.0 | Zlib OR Apache-2.0 OR MIT | MIT |
| same-file | 1.0.6 | Unlicense OR MIT | MIT |
| schemars | 1.2.2 | MIT | MIT |
| schemars_derive (compile-time (proc-macro)) | 1.2.2 | MIT | MIT |
| scoped-tls | 1.0.1 | MIT OR Apache-2.0 | MIT |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 | MIT |
| scratch | 1.0.9 | MIT OR Apache-2.0 | MIT |
| sctk-adwaita | 0.10.1 | MIT | MIT |
| self_cell | 1.3.0 | Apache-2.0 OR GPL-2.0-only | Apache-2.0 |
| semver | 1.0.28 | MIT OR Apache-2.0 | MIT |
| seq-macro (compile-time (proc-macro)) | 0.3.6 | MIT OR Apache-2.0 | MIT |
| serde | 1.0.229 | MIT OR Apache-2.0 | MIT |
| serde_core | 1.0.229 | MIT OR Apache-2.0 | MIT |
| serde_derive (compile-time (proc-macro)) | 1.0.229 | MIT OR Apache-2.0 | MIT |
| serde_derive_internals | 0.30.0 | MIT OR Apache-2.0 | MIT |
| serde_json | 1.0.151 | MIT OR Apache-2.0 | MIT |
| serde_repr (compile-time (proc-macro)) | 0.1.21 | MIT OR Apache-2.0 | MIT |
| serde_spanned | 1.1.2 | MIT OR Apache-2.0 | MIT |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | MIT |
| sha2 | 0.11.1 | MIT OR Apache-2.0 | MIT |
| shlex | 2.0.1 | MIT OR Apache-2.0 | MIT |
| signal-hook-registry | 1.4.8 | MIT OR Apache-2.0 | MIT |
| signature | 3.0.0 | Apache-2.0 OR MIT | MIT |
| simba | 0.10.2 | Apache-2.0 | Apache-2.0 |
| simd-adler32 | 0.3.10 | MIT | MIT |
| simd_cesu8 | 1.2.0 | Apache-2.0 OR MIT | MIT |
| simdutf8 | 0.1.5 | MIT OR Apache-2.0 | MIT |
| simplecss | 0.2.2 | Apache-2.0 OR MIT | MIT |
| siphasher | 1.0.4 | MIT OR Apache-2.0 | MIT |
| skrifa | 0.44.0 | MIT OR Apache-2.0 | MIT |
| slab | 0.4.12 | MIT | MIT |
| slotmap | 1.1.1 | Zlib | Zlib |
| smallvec | 1.16.3 | MIT OR Apache-2.0 | MIT |
| smartstring | 1.0.1 | MPL-2.0+ | MPL-2.0-or-later |
| smithay-client-toolkit | 0.19.2 | MIT | MIT |
| smithay-client-toolkit | 0.20.0 | MIT | MIT |
| smithay-clipboard | 0.7.3 | MIT | MIT |
| smol_str | 0.2.2 | MIT OR Apache-2.0 | MIT |
| socket2 | 0.6.5 | MIT OR Apache-2.0 | MIT |
| spirv | 0.4.0+sdk-1.4.341.0 | Apache-2.0 | Apache-2.0 |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 | MIT |
| static_assertions | 1.1.0 | MIT OR Apache-2.0 | MIT |
| strict-num | 0.1.1 | MIT | MIT |
| strsim | 0.11.1 | MIT | MIT |
| subtle | 2.6.1 | BSD-3-Clause | BSD-3-Clause |
| svgtypes | 0.15.3 | Apache-2.0 OR MIT | MIT |
| syn | 1.0.109 | MIT OR Apache-2.0 | MIT |
| syn | 2.0.119 | MIT OR Apache-2.0 | MIT |
| syn | 3.0.6 | MIT OR Apache-2.0 | MIT |
| synstructure | 0.14.0 | MIT | MIT |
| sysctl | 0.6.0 | MIT | MIT |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | MIT |
| termcolor | 1.4.1 | Unlicense OR MIT | MIT |
| thin-vec | 0.2.21 | MIT OR Apache-2.0 | MIT |
| thiserror | 1.0.69 | MIT OR Apache-2.0 | MIT |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | MIT |
| thiserror-impl (compile-time (proc-macro)) | 1.0.69 | MIT OR Apache-2.0 | MIT |
| thiserror-impl (compile-time (proc-macro)) | 2.0.21 | MIT OR Apache-2.0 | MIT |
| tiff | 0.11.3 | MIT | MIT |
| tiny-keccak | 2.0.2 | CC0-1.0 | CC0-1.0 |
| tiny-skia | 0.11.4 | BSD-3-Clause | BSD-3-Clause |
| tiny-skia-path | 0.11.4 | BSD-3-Clause | BSD-3-Clause |
| tinystr | 0.8.4 | Unicode-3.0 | Unicode-3.0 |
| tokio | 1.53.2 | MIT | MIT |
| tokio-macros (compile-time (proc-macro)) | 2.7.2 | MIT | MIT |
| tokio-util | 0.7.20 | MIT | MIT |
| toml | 1.1.8+spec-1.1.0 | MIT OR Apache-2.0 | MIT |
| toml_datetime | 1.1.2+spec-1.1.0 | MIT OR Apache-2.0 | MIT |
| toml_edit | 0.25.17+spec-1.1.0 | MIT OR Apache-2.0 | MIT |
| toml_parser | 1.1.5+spec-1.1.0 | MIT OR Apache-2.0 | MIT |
| toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | MIT |
| tracing | 0.1.44 | MIT | MIT |
| tracing-attributes (compile-time (proc-macro)) | 0.1.31 | MIT | MIT |
| tracing-core | 0.1.36 | MIT | MIT |
| ttf-parser | 0.25.1 | MIT OR Apache-2.0 | MIT |
| type-map | 0.5.1 | MIT OR Apache-2.0 | MIT |
| typed-path | 0.12.3 | MIT OR Apache-2.0 | MIT |
| typenum | 1.20.1 | MIT OR Apache-2.0 | MIT |
| uds_windows | 1.2.1 | MIT | MIT |
| unicode-general-category | 1.1.0 | Apache-2.0 | Apache-2.0 |
| unicode-ident | 1.0.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | MIT AND Unicode-3.0 |
| unicode-segmentation | 1.13.3 | MIT OR Apache-2.0 | MIT |
| unicode-width | 0.2.2 | MIT OR Apache-2.0 | MIT |
| untrusted | 0.9.0 | ISC | ISC |
| ureq | 3.5.1 | MIT OR Apache-2.0 | MIT |
| ureq-proto | 0.7.1 | MIT OR Apache-2.0 | MIT |
| url | 2.5.8 | MIT OR Apache-2.0 | MIT |
| usvg | 0.45.1 | Apache-2.0 OR MIT | MIT |
| utf8-zero | 0.8.1 | MIT OR Apache-2.0 | MIT |
| utf8_iter | 1.0.4 | Apache-2.0 OR MIT | MIT |
| uuid | 1.28.0 | Apache-2.0 OR MIT | MIT |
| vello_common | 0.1.0 | Apache-2.0 OR MIT | MIT |
| vello_cpu | 0.1.0 | Apache-2.0 OR MIT | MIT |
| version_check | 0.9.5 | MIT OR Apache-2.0 | MIT |
| walkdir | 2.5.0 | Unlicense OR MIT | MIT |
| wasi | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | MIT |
| wasip2 | 1.0.4+wasi-0.2.12 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | MIT |
| wasm-bindgen | 0.2.129 | MIT OR Apache-2.0 | MIT |
| wasm-bindgen-futures | 0.4.79 | MIT OR Apache-2.0 | MIT |
| wasm-bindgen-macro (compile-time (proc-macro)) | 0.2.129 | MIT OR Apache-2.0 | MIT |
| wasm-bindgen-macro-support | 0.2.129 | MIT OR Apache-2.0 | MIT |
| wasm-bindgen-shared | 0.2.129 | MIT OR Apache-2.0 | MIT |
| wayland-backend | 0.3.17 | MIT | MIT |
| wayland-client | 0.31.15 | MIT | MIT |
| wayland-csd-frame | 0.3.0 | MIT | MIT |
| wayland-cursor | 0.31.14 | MIT | MIT |
| wayland-protocols | 0.32.13 | MIT | MIT |
| wayland-protocols-experimental | 20250721.0.1 | MIT | MIT |
| wayland-protocols-misc | 0.3.12 | MIT | MIT |
| wayland-protocols-plasma | 0.3.12 | MIT | MIT |
| wayland-protocols-wlr | 0.3.12 | MIT | MIT |
| wayland-scanner (compile-time (proc-macro)) | 0.31.11 | MIT | MIT |
| wayland-sys | 0.31.11 | MIT | MIT |
| web-sys | 0.3.106 | MIT OR Apache-2.0 | MIT |
| web-time | 1.1.0 | MIT OR Apache-2.0 | MIT |
| webbrowser | 1.2.4 | MIT OR Apache-2.0 | MIT |
| webpki-roots | 1.0.11 | CDLA-Permissive-2.0 | CDLA-Permissive-2.0 |
| weezl | 0.1.12 | MIT OR Apache-2.0 | MIT |
| wgpu | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-core | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-core-deps-apple | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-core-deps-emscripten | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-core-deps-wasm | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-core-deps-windows-linux-android | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-hal | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-naga-bridge | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wgpu-types | 30.0.1 | MIT OR Apache-2.0 | MIT |
| wide | 1.7.1 | Zlib OR Apache-2.0 OR MIT | MIT |
| winapi-util | 0.1.11 | Unlicense OR MIT | MIT |
| windows | 0.62.2 | MIT OR Apache-2.0 | MIT |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 | MIT |
| windows-core | 0.62.2 | MIT OR Apache-2.0 | MIT |
| windows-future | 0.3.2 | MIT OR Apache-2.0 | MIT |
| windows-implement (compile-time (proc-macro)) | 0.60.2 | MIT OR Apache-2.0 | MIT |
| windows-interface (compile-time (proc-macro)) | 0.59.3 | MIT OR Apache-2.0 | MIT |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | MIT |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 | MIT |
| windows-result | 0.4.1 | MIT OR Apache-2.0 | MIT |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 | MIT |
| windows-sys | 0.52.0 | MIT OR Apache-2.0 | MIT |
| windows-sys | 0.59.0 | MIT OR Apache-2.0 | MIT |
| windows-sys | 0.60.2 | MIT OR Apache-2.0 | MIT |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | MIT |
| windows-targets | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows-targets | 0.53.5 | MIT OR Apache-2.0 | MIT |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 | MIT |
| windows_aarch64_gnullvm | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_aarch64_gnullvm | 0.53.1 | MIT OR Apache-2.0 | MIT |
| windows_aarch64_msvc | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_aarch64_msvc | 0.53.1 | MIT OR Apache-2.0 | MIT |
| windows_i686_gnu | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_i686_gnu | 0.53.1 | MIT OR Apache-2.0 | MIT |
| windows_i686_gnullvm | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_i686_gnullvm | 0.53.1 | MIT OR Apache-2.0 | MIT |
| windows_i686_msvc | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_i686_msvc | 0.53.1 | MIT OR Apache-2.0 | MIT |
| windows_x86_64_gnu | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_x86_64_gnu | 0.53.1 | MIT OR Apache-2.0 | MIT |
| windows_x86_64_gnullvm | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_x86_64_gnullvm | 0.53.1 | MIT OR Apache-2.0 | MIT |
| windows_x86_64_msvc | 0.52.6 | MIT OR Apache-2.0 | MIT |
| windows_x86_64_msvc | 0.53.1 | MIT OR Apache-2.0 | MIT |
| winit | 0.30.13 | Apache-2.0 | Apache-2.0 |
| winnow | 1.0.4 | MIT | MIT |
| wit-bindgen | 0.57.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | MIT |
| writeable | 0.6.4 | Unicode-3.0 | Unicode-3.0 |
| x11-dl | 2.21.0 | MIT | MIT |
| x11rb | 0.13.2 | MIT OR Apache-2.0 | MIT |
| x11rb-protocol | 0.13.2 | MIT OR Apache-2.0 | MIT |
| xcursor | 0.3.11 | MIT | MIT |
| xkbcommon-dl | 0.4.2 | MIT | MIT |
| xkeysym | 0.2.1 | MIT OR Apache-2.0 OR Zlib | MIT |
| xml-rs | 0.8.29 | MIT | MIT |
| xmlwriter | 0.1.0 | MIT | MIT |
| yoke | 0.8.3 | Unicode-3.0 | Unicode-3.0 |
| yoke-derive (compile-time (proc-macro)) | 0.8.4 | Unicode-3.0 | Unicode-3.0 |
| zbus | 5.19.0 | MIT | MIT |
| zbus-lockstep | 0.5.2 | MIT | MIT |
| zbus-lockstep-macros (compile-time (proc-macro)) | 0.5.2 | MIT | MIT |
| zbus_macros (compile-time (proc-macro)) | 5.19.0 | MIT | MIT |
| zbus_names | 4.3.4 | MIT | MIT |
| zbus_xml | 5.2.1 | MIT | MIT |
| zcheapstr | 1.1.0 | MIT | MIT |
| zerocopy | 0.8.62 | BSD-2-Clause OR Apache-2.0 OR MIT | MIT |
| zerocopy-derive (compile-time (proc-macro)) | 0.8.62 | BSD-2-Clause OR Apache-2.0 OR MIT | MIT |
| zerofrom | 0.1.8 | Unicode-3.0 | Unicode-3.0 |
| zerofrom-derive (compile-time (proc-macro)) | 0.1.8 | Unicode-3.0 | Unicode-3.0 |
| zeroize | 1.9.1 | Apache-2.0 OR MIT | MIT |
| zerotrie | 0.2.5 | Unicode-3.0 | Unicode-3.0 |
| zerovec | 0.11.8 | Unicode-3.0 | Unicode-3.0 |
| zerovec-derive (compile-time (proc-macro)) | 0.11.6 | Unicode-3.0 | Unicode-3.0 |
| zip | 9.0.0 | MIT | MIT |
| zlib-rs | 0.6.8 | Zlib | Zlib |
| zmij | 1.0.23 | MIT | MIT |
| zopfli | 0.8.3 | Apache-2.0 | Apache-2.0 |
| zune-core | 0.5.3 | MIT OR Apache-2.0 OR Zlib | MIT |
| zune-jpeg | 0.5.15 | MIT OR Apache-2.0 OR Zlib | MIT |
| zvariant | 5.15.0 | MIT | MIT |
| zvariant_derive (compile-time (proc-macro)) | 5.15.0 | MIT | MIT |
| zvariant_utils | 4.2.0 | MIT | MIT |

Count per licence taken (a crate with `AND` counts once per licence):

- MIT: 517
- Apache-2.0: 26
- Unicode-3.0: 19
- BSD-3-Clause: 5
- ISC: 4
- Zlib: 3
- BSL-1.0: 2
- BSD-2-Clause: 1
- CC0-1.0: 1
- CDLA-Permissive-2.0: 1
- MPL-2.0-or-later: 1
- OFL-1.1: 1
- Ubuntu-font-1.0: 1

Crates whose licence taken here is weak copyleft (MPL-2.0: the licence applies to the files of that crate only; Norse ParaCAD does not change them; the source is at the link):

- smartstring 1.0.1 (MPL-2.0-or-later): <https://github.com/bodil/smartstring>

75 of these crates have no licence file in their published package, so their copyright lines are not in `LICENSES/crate-licence-files.txt`; their licence is the one declared above (the texts are in `LICENSES/`), and the copyright lines are at the upstream repository named in each crate's `Cargo.toml`: accesskit 0.24.1, accesskit_atspi_common 0.18.1, accesskit_consumer 0.35.0, accesskit_consumer 0.36.0, accesskit_consumer 0.38.0, accesskit_macos 0.26.3, accesskit_unix 0.21.1, accesskit_windows 0.32.1, accesskit_winit 0.32.2, block2 0.5.1, block2 0.6.2, clipboard-win 5.4.1, dispatch 0.2.0, dispatch2 0.3.1, ecolor 0.36.2, eframe 0.36.2, egui 0.36.2, egui-wgpu 0.36.2, egui-winit 0.36.2, egui_glow 0.36.2, emath 0.36.2, epaint 0.36.2, epaint_default_fonts 0.36.2, equator 0.2.2, equator-macro 0.2.1, faer-traits 0.24.0, gl_generator 0.14.0, jni 0.22.4, jni-macros 0.22.4, jni-sys-macros 0.4.1, khronos_api 3.1.0, nano-gemm 0.2.2, nano-gemm-c32 0.2.1, nano-gemm-c64 0.2.1, nano-gemm-codegen 0.2.1, nano-gemm-core 0.2.1, nano-gemm-f32 0.2.1, nano-gemm-f64 0.2.1, ndk 0.9.0, ndk-context 0.1.1, ndk-sys 0.6.0+11769913, objc-sys 0.3.5, objc2 0.5.3, objc2 0.6.5, objc2-app-kit 0.2.2, objc2-app-kit 0.3.2, objc2-cloud-kit 0.2.2, objc2-contacts 0.2.2, objc2-core-data 0.2.2, objc2-core-foundation 0.3.2, objc2-core-graphics 0.3.2, objc2-core-image 0.2.2, objc2-core-location 0.2.2, objc2-encode 4.1.0, objc2-foundation 0.2.2, objc2-foundation 0.3.2, objc2-io-surface 0.3.2, objc2-link-presentation 0.2.2, objc2-metal 0.2.2, objc2-metal 0.3.2, objc2-quartz-core 0.2.2, objc2-quartz-core 0.3.2, objc2-symbols 0.2.2, objc2-ui-kit 0.2.2, objc2-ui-kit 0.3.2, objc2-uniform-type-identifiers 0.2.2, objc2-user-notifications 0.2.2, profiling 1.0.18, pulp-wasm-simd-flag 0.1.1, r-efi 5.3.0, r-efi 6.0.0, rhai_codegen 3.2.0, rmcp 3.5.1, rmcp-macros 3.5.1, spirv 0.4.0+sdk-1.4.341.0.

<!-- crates:end -->
