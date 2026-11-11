# Netgen (nglib) licence audit

Source audited: `NGSolve/netgen` tag `v6.2.2608`, commit `96e5682f6ea43ba77ba3bb2ae4bb4bd1791f506e`
(`third_party/netgen/src`, fetched by `tools/netgen.sh`; the `pybind11` submodule was **not** fetched).
Date of audit: 2026-10-25. This is a technical reading of the files, not legal advice.

How it was done: read `LICENSE`, `pyproject.toml`, `README.md`, `AUTHORS`, `CLA.pdf`; searched
`libsrc/`, `nglib/`, `include/`, `rules/` and `cmake/` for copyright, licence, GPL, BSD, MIT, Boost,
Apache, zlib, public domain, "taken from", "adapted from" and similar; took the list of source files
that are really compiled into `libnglib.so` / `libngcore.so` from `build/compile_commands.json`
(149 translation units: meshing 48, csg 25, interface 23, core 16, gprim 8, stlgeom 8, linalg 5,
geom2d 4, general 2, rules 8, nglib 1, ng/onetcl.cpp 1).

## Result in one line

Everything that goes into `libnglib.so` and `libngcore.so` is LGPL-2.1 (the project licence) or
permissive (Boost-1.0). No GPL, AGPL, non-commercial or unclear-copyleft code was found in the
compiled files. Open points are listed at the end (no per-file headers, "only" versus "or later",
a patent question that a licence reading cannot answer).

## Table

| # | Component | Files | Licence found | Where the licence text is | Linked into nglib? | Compatible with an MIT project shipping a separate replaceable .so? |
|---|---|---|---|---|---|---|
| 1 | Netgen own code: meshing, stlgeom, csg, geom2d, gprim, linalg, general, interface, core, `nglib/nglib.cpp`, `nglib/nglib.h`, `rules/*.rls` | all of `libsrc/*` and `nglib/*` except the rows below. **No per-file licence headers** (grep finds no copyright or licence line in these files) | LGPL-2.1: `LICENSE` is the unmodified GNU LGPL v2.1 text (428 lines, sha256 `a190dc9c...cee7`, no extra exception); `pyproject.toml` says `license = "LGPL-2.1-only"`; `README.md` says "open source based on the LGPL license" | `LICENSE`, `pyproject.toml` line 14 | yes | Yes, as a shared library (see conditions in RESULT.md) |
| 2 | gzstream (iostream wrapper for zlib) | `libsrc/general/gzstream.h`, `libsrc/general/gzstream.cpp` | LGPL, "version 2.1 of the License, or (at your option) any later version"; Copyright (C) 2001 Deepak Bandyopadhyay, Lutz Kettner | header of both files | yes (`gzstream.cpp` is compiled) | Yes |
| 3 | moodycamel ConcurrentQueue | `libsrc/core/concurrentqueue.h` (used by `libsrc/core/taskmanager.cpp`, so it is in `libngcore.so`) | Boost Software License 1.0 (full text in the file header). The upstream project is, as far as I know, also offered under the Simplified BSD licence; **not checked here** | file header lines 7-13 | yes (header only, compiled into libngcore) | Yes (permissive). Keep the notice in source copies; binary-only distribution needs no notice under Boost-1.0 |
| 4 | zlib | external, not bundled: `find_package(ZLIB)` finds the system `libz.so.1` (1.3.1) | zlib licence | system | yes (dynamic, `NEEDED libz.so.1`) | Yes |
| 5 | C++ runtime and C library | system `libstdc++.so.6`, `libgcc_s.so.1`, `libm.so.6`, `libc.so.6` | GPL-3.0 with GCC Runtime Library Exception (libstdc++, libgcc_s); LGPL-2.1+ (glibc) | system | yes (dynamic) | Yes (system libraries; the app needs them anyway) |
| 6 | Comment citing Stack Overflow | `libsrc/core/simd_avx.hpp` line 18 (`_mm256` idiom: "setting m256i to the value of two m128i values") | none stated; Stack Overflow answers are CC BY-SA by site terms. A one-line intrinsics idiom, but I cannot tell if code was copied | n/a | header is parsed in `libngcore` only if AVX code paths are enabled; we build with `USE_NATIVE_ARCH=OFF` | Low risk, flagged for completeness |
| 7 | Internal copies | `libsrc/meshing/curvedelems.cpp` ("COPIED FROM CurvedElements::CalcSurfaceTransformation"), `libsrc/geom2d/geometry2d.cpp` | copies within Netgen itself | n/a | yes | n/a |
| 8 | Contributor agreement | `CLA.pdf` (referenced from `CONTRIBUTING.md`): contributors grant TU Wien (Technische Universitaet Wien) a perpetual, irrevocable, sublicensable licence ("Werknutzungsbewilligung") | CLA | `CLA.pdf` | n/a | Supports the claim that the project can license everything as LGPL-2.1; read only the first part of the PDF |
| 9 | pybind11 (NGSolve fork) | `external_dependencies/pybind11` (git submodule, **not fetched**, empty directory) | BSD-3-Clause upstream; fork not read | n/a | **no** (only with `USE_PYTHON=ON`) | n/a for our build |
| 10 | Togl 2.1 (Tk OpenGL widget) | `ng/Togl2.1/*`, `ng/Togl2.1/LICENSE` | BSD-like (Tcl-style) licence, copyright Brian Paul, Benjamin Bederson, Greg Couch | `ng/Togl2.1/LICENSE` | **no** (GUI only, `USE_GUI=OFF`) | n/a for our build |
| 11 | OpenCASCADE interface | `libsrc/occ/*`, `nglib/nglib_occ.cpp` | LGPL-2.1 (OCCT: LGPL-2.1 plus its exception) | n/a | **no** (`USE_OCC=OFF`; the superbuild would download OCCT V8_0_1, not used) | n/a for our build |
| 12 | Optional libraries | MKL (`taskmanager.cpp` `#include <mkl.h>` behind a switch), MPI (`USE_MPI`), CGNS (`rw_cgns.cpp`, `USE_CGNS`), libjpeg, FFmpeg (`cmake/cmake_modules/FindFFMPEG.cmake` is only a find module), spdlog (`USE_SPDLOG`), Tcl/Tk, OpenGL, `libsrc/visualization/*` | various | n/a | **no** (all off; `ldd libnglib.so` shows only libz, libngcore and system libraries) | n/a for our build |

## What was checked in the built result

`readelf -d libnglib.so`: `NEEDED` = libz.so.1, libngcore.so, libstdc++.so.6, libm.so.6,
libgcc_s.so.1, libc.so.6. `libngcore.so` needs only system libraries. No third-party code is
statically embedded except the header-only ConcurrentQueue and the code of rows 1 and 2.

## Flags (nothing found that blocks shipping, but be honest about these)

1. **No per-file headers.** Almost all Netgen files carry no copyright or licence line; the licence
   rests on the repository `LICENSE`, `pyproject.toml` and the CLA. That is normal for this project
   and is also how the upstream distributes it, but it is not as explicit as OCCT. Keep the
   upstream `LICENSE` and the tag/commit in `THIRD-PARTY-NOTICES.md`.
2. **"2.1 only" versus "or later".** `pyproject.toml` says `LGPL-2.1-only`; `gzstream` says
   "or later". No effect on an MIT project (we do not relicense), but the combined binary is
   LGPL-2.1-only, not upgradable to LGPL-3 without the authors.
3. **LGPL-2.1 duties when shipping** (section 6 of the licence): ship the licence text, say that the
   library is used, offer or include the corresponding source, and let the user replace the library
   with a modified one (a separate `.so` found by the normal loader satisfies this; the same
   arrangement as OCCT). Our own C shim and Rust code stay MIT. `nglib.h` contains only
   declarations plus the `Ng_Meshing_Parameters` class; no inline code of meaningful size.
4. **No patent grant.** LGPL-2.1 has no explicit patent grant (unlike LGPL-3 / Apache-2.0). Netgen's
   advancing-front and Delaunay algorithms are decades old; I did not search patent databases.
5. **Row 6** (Stack Overflow idiom) is a low-risk curiosity; a lawyer would not care, but it is
   reported because the audit asked for everything found.
6. **Not verified:** the pybind11 fork and the PDF CLA were not read in full; Boost/BSD dual
   licensing of ConcurrentQueue upstream is from memory.
