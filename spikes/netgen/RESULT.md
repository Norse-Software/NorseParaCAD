# Netgen (nglib) spike: result

Date 2026-10-25. Netgen `v6.2.2608`, commit `96e5682f6ea43ba77ba3bb2ae4bb4bd1791f506e` (LGPL-2.1).
GCC 16.2.1, CMake 4.4.4, Ninja, Linux x86-64. Nothing in the Rust workspace or the default build
was touched. Everything is reproducible with:

    bash tools/netgen.sh            # fetch, build, install into third_party/netgen/ (git-ignored)
    bash spikes/netgen/run_all.sh   # build mesh_stl, make STLs, mesh, analyse (about 5 s)
    python3 -I spikes/netgen/summarize.py

Files: `tools/netgen.sh`, `spikes/netgen/{make_stl.py, mesh_stl.cpp, build.sh, analyze.py, stl2surf.py,
summarize.py, scale.py, run_all.sh, LICENCE-AUDIT.md, RESULT.md}`; raw output is in `spikes/netgen/out/`
(ignored).

## Verdict: GO, with conditions

nglib can be built alone, on the first try, in two minutes, as two shared libraries (7.7 MB stripped)
with no dependencies beyond zlib and the C/C++ runtime. It produces valid, deterministic
tetrahedral meshes of an STL surface, fast, with working local size control and a built-in
second-order step. The licence reading found nothing that stops shipping it as a separate `.so`
under MIT + LGPL-2.1, in the same way as OCCT. The conditions are about the API, which is old,
global-state, C++-ABI-bound and silent about failures (details below), and about geometry: the mesh
follows the STL facets, not the exact B-rep, so a curved hole is a polygon unless we feed a fine
surface or project the boundary nodes ourselves.

## 1. Licence (full table in LICENCE-AUDIT.md)

Netgen code: LGPL-2.1 (`LICENSE`, `pyproject.toml`: `LGPL-2.1-only`), no per-file headers.
Also in the compiled libraries: gzstream (LGPL-2.1+), moodycamel ConcurrentQueue (Boost-1.0).
Dynamically linked system libraries: zlib, libstdc++/libgcc_s (GPL + runtime exception), glibc.
Not built: pybind11 fork, Togl (BSD-like), OCCT interface, MKL, MPI, CGNS, GUI. No GPL, AGPL,
non-commercial or unclear code in what is compiled. Flags: no per-file headers, "2.1 only", no
patent grant, one Stack Overflow idiom comment. Conditions to ship: licence text and notice in
`THIRD-PARTY-NOTICES.md`, source (tag + commit, or an offer), `libnglib.so` and `libngcore.so` as
separate files the user can replace (LGPL-2.1 section 6), our C shim stays MIT.

## 2. Build

* Configure: `-DUSE_SUPERBUILD=OFF -DUSE_GUI=OFF -DUSE_PYTHON=OFF -DUSE_OCC=OFF -DUSE_MPI=OFF
  -DUSE_NATIVE_ARCH=OFF` (plus JPEG/MPEG/CGNS off), Release, target `nglib`. `-DBUILD_STUB_VISUALIZATION`
  does not exist in this release (CMake reports it as unused); it is not needed.
* nglib builds stand-alone. No submodule is needed (pybind11 only with Python), no network after the
  clone (shallow clone, 18 MB). Target `nglib` pulls in `ngcore` by itself.
* Time: **2 min 03 s wall** with `-j2` (234 s user), 160 Ninja steps. Re-running the script: 0.1 s.
* Warnings: 3, all `-Wdeprecated-declarations` in `libsrc/interface/nginterface.cpp`; none in the
  mesher.
* Needed shared libraries (`ldd`/`readelf`): `libz.so.1`, `libngcore.so`, `libstdc++.so.6`,
  `libm.so.6`, `libgcc_s.so.1`, `libc.so.6`. RUNPATH `$ORIGIN:$ORIGIN/../lib`.
* The install step copies all `libsrc` headers (a few MB); only `nglib.h` is needed to compile the shim.
* Release means `-O3` here. OCCT crashed with GCC 16.2 at `-O3` (see `tools/occt.sh`); I saw no
  problem in Netgen, but `-O2` would be the prudent choice in the pinned script. Not tried.
* Not tried: shrinking the library with `USE_CSG=OFF` / `USE_GEOM2D=OFF` (nglib.cpp may reference them).

## 3. Size (item 4)

| file | unstripped | stripped | gzip -9 (nglib) |
|---|---|---|---|
| `libnglib.so` | 8,027,552 B | **7,172,272 B** | 3,049,570 B |
| `libngcore.so` | 663,728 B | **553,968 B** | not measured |
| total to ship | | **about 7.7 MB** (about 3.3 MB compressed in the AppImage's squashfs, estimated) | |

That is about 7 percent on top of the 100+ MB we ship now. The other dependencies are system
libraries the application already needs (zlib is the only one that might not be bundled yet). The
C shim is a few kB.

## 4. Mesh tests

Test solids (`make_stl.py`, ASCII STL, checked closed, consistently oriented, outward normals,
positive signed volume): `box.stl` 200 x 20 x 10 mm (12 triangles, V = 40000); `plate.stl`
100 x 50 x 5 mm with a 20 mm hole of 96 segments (784 triangles, polygon volume 23430.3249, true
circle 23429.2037). `mesh_stl` runs in-process: Ng_Init, STL, edges, surface mesh, volume mesh.
Times are wall times inside the process (one run each, a 16-core machine shared with other work).
Metrics are computed by `analyze.py` from the text output (nodes, tets, surface triangles).

| case | nodes | tets | time s | volume error (rel) | dihedral min / max (deg) | quality min / mean (3 r_in / R) | degenerate (V <= 1e-12) | tets per face > 2 |
|---|---|---|---|---|---|---|---|---|
| box maxh 10 | 140 | 264 | 0.017 | 1.8e-16 | 29.0 / 125.5 | 0.608 / 0.776 | 0 | 0 |
| box maxh 5 | 612 | 1824 | 0.069 | 1.1e-15 | 30.9 / 129.0 | 0.567 / 0.855 | 0 | 0 |
| box maxh 2.5 | 3550 | 14051 | 0.387 | -2.4e-15 | 25.9 / 144.4 | 0.401 / 0.863 | 0 | 0 |
| plate maxh 10 | 155 | 349 | 0.028 | 5.0e-03 | 20.8 / 129.8 | 0.398 / 0.733 | 0 | 0 |
| plate maxh 5 | 502 | 1296 | 0.072 | 2.3e-03 | 7.5 / 168.7 | 0.145 / 0.814 | 0 | 0 |
| plate maxh 2.5 | 2105 | 6373 | 0.294 | 5.0e-04 | 13.5 / 147.3 | 0.333 / 0.748 | 0 | 0 |
| plate maxh 10 + hole box h 1.5 | 831 | 2801 | 0.126 | 2.2e-04 | 7.4 / 165.0 | 0.147 / 0.810 | 0 | 0 |
| plate maxh 5 + hole box h 1.0 | 2328 | 9891 | 0.306 | 1.4e-04 | 6.5 / 170.3 | 0.123 / 0.826 | 0 | 0 |
| plate maxh 10 + size file h 1.0 | 803 | 2325 | 0.133 | 1.4e-04 | 8.4 / 160.8 | 0.187 / 0.752 | 0 | 0 |

Volume error for the plate is against the polygon volume (23430.3249). Against the true circle the
numbers differ by another 5e-5. Box volume is exact to rounding. All meshes: no unused nodes, the
tet faces are manifold, the mesh's own boundary triangles are exactly the faces owned by one tet.

Scaling (`scale.py`, 16-core box, other jobs running): plate maxh 1: 97 k tets, 2.7 s, 94 MB peak;
box maxh 1: 160 k tets, 4.1 s, 113 MB; box maxh 0.6: 938 k tets, 20.7 s wall (48 s CPU), 419 MB.
Runs are deterministic (identical output twice, and identical with NGS_NUM_THREADS=1 and default).

Quality remarks. The box is clean (minimum dihedral 26 to 31 deg). The plate meshes have a few poor
tets: a minimum dihedral of 6.5 to 8 deg and a minimum radius ratio of 0.12 to 0.15 at maxh 5 and
with hole refinement, with plenty of good ones (mean 0.73 to 0.83). The plate is only 5 mm thick, so
maxh 5 gives one layer of tets through the thickness. I did not tune `optsteps_3d` or the other
optimiser knobs. For a stress mesh that is workable with quadratic elements but should be watched
(count tets below a threshold and warn).

### Size control

* `maxh`, `minh`, `grading`, `fineness`, `elementsperedge`, `elementspercurve`, `closeedge*` are
  fields of `Ng_Meshing_Parameters`. I used `maxh`, `grading` (default 0.3), `fineness` (default 0.5).
* `Ng_RestrictMeshSizePoint/Box` work when called after `Ng_STL_MakeEdges` and before
  `Ng_STL_GenerateSurfaceMesh`: hole nodes at maxh 5 went from 26 to 272, volume error from 2.3e-3
  to 1.4e-4.
* A mesh-size file (`meshsize_filename`: point list with h, then line list with h) also works and is
  read inside `Ng_STL_MakeEdges`, so it also refines the edge meshing (hole nodes 268 at maxh 10).
  The shim would have to write a temporary file; the point/box calls need no file.
* No per-face or per-body sizes through nglib in STL mode.

### Boundary conformity and the circle

Two ways to feed the surface, both tested:

1. **STL mode** (`Ng_STL_*`): Netgen re-meshes the surface. Literal result: **none** of the 12 box
   triangles or 784 plate triangles survive as faces (0/12, 0/784). What holds instead:
   all boundary nodes lie on the STL surface (distance 3e-9 or less in all runs, typically 1e-12), the box boundary
   area equals the STL area to 1e-15, all 8 box corners are nodes. For the plate the boundary area is
   larger than the STL area by 0.39 percent (maxh 10), 0.19 percent (5), 0.05 percent (2.5) and
   0.01 to 0.02 percent (hole refinement), and the mesh volume is larger than the polygon volume by
   the same order: the mesh polygon of the hole is coarser than the 96-gon, so chords cut less
   material away (face centroids are up to 0.57 mm off the STL at maxh 10, 0.23 at maxh 5, 0.05 at
   maxh 2.5, 0.02 to 0.04 with hole
   refinement). Only 10 to 27 of the 392 STL vertices survive as nodes.refinement). Only 10 to 27 of the 392 STL vertices survive as nodes. Hole nodes lie at
   r = 9.9946 to 10.0000 mm (on the STL facets); only 2 to 4 sit exactly on the 10 mm circle (the
   surviving STL vertices). So **the circle is not recovered**, only the STL polygon, and with fewer
   facets than the STL unless hole refinement is requested.
2. **Given surface mode** (`Ng_AddPoint`, `Ng_AddSurfaceElement` with `Ng_NewMesh`, then
   `Ng_GenerateVolumeMesh`): the triangles go in as the boundary mesh and stay. Plate fed with
   `plate.stl` as is: 784/784 triangles present, 192/192 hole nodes exactly at r = 10 (error 0),
   area error 2e-15. But the tet quality is exactly as poor as the input surface: that STL has long
   slivers, edges from 0.34 to 46 mm, and gave a minimum dihedral of 0.3 deg and a mean quality of
   0.10 (the box fed as 12 triangles gives 6 tets of quality 0.1). Fed with a good surface (Netgen's
   own surface mesh from the maxh 2.5 run): minimum dihedral 19.4 to 23.7 deg, minimum quality
   0.45, mean 0.83 to 0.84, 8 to 8.3 k tets, valid volume.
   Consequence: an OCCT `BRepMesh` triangulation can be passed straight through only if it is a
   good surface mesh (graded, near-equilateral, no slivers); a plain BRepMesh output is not.

### Second-order elements

`Ng_STL_Generate_SecondOrder(geom, mesh)` (or `Ng_Generate_SecondOrder(mesh)` without STL
geometry) after the volume mesh yields `NG_TET10` from `Ng_GetVolumeElement` (10 indices). So nglib
produces T10; we do not add midside nodes ourselves. Measured (plate maxh 5, box maxh 5):
* Node order: nodes 4..9 (0-based) are the midpoints of the edges (0,1), (0,2), (0,3), (1,2), (1,3), (2,3)
  of the four corner nodes 0..3, in every tet of both meshes. This is not the VTK/Gmsh/Abaqus order
  and needs a permutation on our side.
* On the flat box the midside nodes are exact midpoints (deviation 3e-14). On the plate, 51 midside
  nodes (102 incidences) on the hole wall are moved off the straight midpoint by up to 0.295 mm,
  onto the STL surface. So boundary tets come out curved. Not verified: that all curved tets
  have positive Jacobians (we only checked the corner nodes).
* Cost: 0.8 ms for 1296 tets.

### Orientation

All Netgen tets come out with negative signed volume under the right-hand rule on the node order
(264 of 264, etc.). Swapping two corner nodes (and the matching midside nodes for T10) fixes it. The
analysis script handles this by taking absolute volumes.

## 5. API limitations and risks found

1. **Failures are silent.** `Ng_GenerateVolumeMesh` returned `NG_OK` with 0 tets when the surface
   triangles were given inward-facing ("Meshing of domain 1 failed ... too many attempts" goes to
   stdout only). Always check `Ng_GetNE > 0` and validate the result (volume sum against OCCT
   volume, no negative or tiny Jacobians).
2. **`Ng_STL_LoadGeometry` on a missing file** printed about 1 MB of "STL Triangle degenerated" and
   went on. Never use it. `Ng_STL_NewGeometry` + `Ng_STL_AddTriangle` works and is what Rust would
   call (tested: same counts, coordinates differ in the last digits). An open STL is reported
   cleanly by `Ng_STL_InitSTLGeometry` (messages "TRIG n has 2 neighbours" on stdout, error code returned).
3. **Console output** goes to stdout/stderr with `cout`; not controllable through nglib.h. The shim
   should redirect fd 1 while meshing, or accept the noise (ngcore reads an `NG_MESSAGE_LEVEL`
   environment variable; whether it silences these messages was not tested).
4. **Global state**: the meshing parameters are the global `netgen::mparam`; `Ng_Init`/`Ng_Exit`
   are process-wide. Treat nglib as non-reentrant: one meshing at a time per process, behind a mutex.
   Repeated `Ng_Init`/`Ng_Exit` cycles in one process were not tested (every run was a fresh process).
5. **C++ ABI**: `nglib.h` declares the C++ class `Ng_Meshing_Parameters` with a library-side
   constructor; the shim must be C++ compiled against the exact header of the shipped library. A user
   replacing `libnglib.so` with a different Netgen version could break the layout. State "same
   version, rebuilt from source" in the notice, and have the shim check a version string
   at load (Netgen exposes its version in `libngcore`; not tested).
6. **Threads**: CPU time is about 2.3 times wall time on large runs (the Delaunay step defaults to 4
   threads, `mparam.nthreads`). `NGS_NUM_THREADS` made no difference to CPU time. `netgen::mparam` is exported
   from the library, so a shim could switch `parallel_meshing` off (not tested).
7. **Geometry identity is lost.** In STL mode there is no way, through nglib, to know which OCCT face
   a boundary triangle came from (`Ng_AddSurfaceElement` hard-codes face index 1). Loads and
   fixtures on faces need a nearest-face lookup on our side after meshing (centroid to B-rep), or
   given-surface mode with our own triangle-to-face table (the order of surface elements in the
   output was not checked; the sets are equal).
8. **No progress or cancel** through nglib.h (not examined further).
9. **Quality** is decent but not tuned: expect a few poor tets near thin features and refined
   edges (6.5 deg minimum dihedral seen).
10. **Maintenance**: the nglib interface (`nglib.cpp`) is old and has little change; the upstream
    focus is the Python/NGSolve interface. Pin tag and commit (done in `tools/netgen.sh`).

## 6. Not verified

Windows/macOS builds; loading by `dlopen` from Rust; behaviour with several bodies, internal voids
and non-manifold input; very thin or very small features; the Jacobians of curved T10 elements;
repeated init/exit; thread safety; message silencing; version string at runtime; a patent search;
`-O2` build; stripping unused modules from the build; tuning of the 3D optimiser; face indices of
surface elements in given-surface mode; Netgen's own `check_overlap` options.

## 7. What the Rust side needs

1. **C shim** (our MIT code, one C++ file, built by a script like `tools/netgen.sh` next to
   `libnglib.so`, own `.so`, say `libsf_mesher.so`, plain C ABI), about 6 functions:
   `sf_mesh_open()` / `sf_mesh_close()` (Ng_Init, mutex), `sf_mesh_set_surface(points, tris, n)`
   (Ng_STL_NewGeometry + Ng_STL_AddTriangle), `sf_mesh_set_options(maxh, grading, fineness, order2,
   size boxes/points)`, `sf_mesh_generate()` (InitSTLGeometry, MakeEdges, restrictions, GenerateSurfaceMesh,
   GenerateVolumeMesh, optional SecondOrder, with `NE > 0` check and fd 1 redirected),
   `sf_mesh_get(nodes, tets, order)` (copy out nodes, tets with orientation fixed and T10 order
   permuted, and the boundary triangles). Plus a mode taking a ready surface mesh.
2. **Loading**: link at build time against the shim only, and let the shim `dlopen` `libnglib.so` (or
   link it with `$ORIGIN` RUNPATH like OCCT). Either way the libraries sit as separate files in the AppImage
   (`lib/libnglib.so`, `lib/libngcore.so`) with `NETGEN-LICENSE` (the LGPL text) and the source reference.
3. **Input**: from OCCT `BRepMesh`, one merged triangle list per solid with outward normals
   (watertight: shared vertices merged by tolerance, `BRepMesh` per face leaves duplicate vertices).
   Use a fine angular deflection (3.75 deg gives the 96-gon here; the polygon error of a hole of
   radius r is r * (1 - cos(half angle))) and let Netgen remesh, or give a good graded surface mesh in
   given-surface mode.
4. **After meshing** (our Rust code): project boundary nodes (and the T10 midside nodes) onto the
   B-rep with OCCT if exact circles matter, check Jacobians, map boundary triangles to B-rep faces
   by nearest face, run the checks used in `analyze.py` (volume sum against OCCT volume, minimum
   quality, degenerate tets) and refuse or warn otherwise.
5. **Size field**: expose maxh, grading, and point/box refinements (holes, fillets, load and
   fixture regions) from the UI; hole refinement by `Ng_RestrictMeshSizeBox` around B-rep
   feature locations.
6. **Notices**: `THIRD-PARTY-NOTICES.md` entry (Netgen v6.2.2608, commit, LGPL-2.1, gzstream,
   ConcurrentQueue), `tools/netgen.sh` in the release process, and keep the fallback own Rust mesher
   from the roadmap for the case where Netgen fails.
