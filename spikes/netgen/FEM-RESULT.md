# Netgen meshes through sf-fem: is the mesh good enough for stress?

Date 2026-10-25. Netgen v6.2.2608 (`tools/netgen.sh`), the spike's `mesh_stl` (second order, STL mode
unless "given surface"), sf-fem from commit `f7a658c` plus the loader `sf_fem::netgen` and the
quality module `sf_fem::quality` added with this file. Steel, E = 210 000 MPa, nu = 0.3. All
solves are sf-fem's sparse Cholesky in a release build, one thread (no rayon), on the shared
16-core machine. Reproduce:

    bash tools/netgen.sh                 # once: build nglib into third_party/netgen (git-ignored)
    bash spikes/netgen/run_fem.sh        # about 10 s: the meshes, into spikes/netgen/out/fem/
    unset LD_LIBRARY_PATH
    cargo test -p sf-fem -j2 --release --test netgen -- --ignored --nocapture

The test `netgen_experiments` prints the tables below (it passes with "SKIPPED" when Netgen or the
meshes are missing). Three small meshes are committed as fixtures in `crates/sf-fem/tests/data/`
(264 KB) so the default `cargo test -p sf-fem` runs the loader, quality and FEM checks on real
Netgen output without Netgen installed.

## Verdict: GO WITH CONDITIONS

Netgen's second-order tetrahedra are good enough for the stress check. On the plate with a hole
they reach the converged stress concentration of a structured reference mesh within **0.2 to
1.3 %** once the elements at the hole are at most a quarter of its radius, and the cantilever is
within 0.8 % (deflection) and 0.01 % (bending stress) even with 2 elements through the depth. The
accuracy is set by the **element size at the stress raiser**, not by the few flat elements Netgen
leaves: those (6.2 to 9.7 degrees, at most 3 per mesh) all lay at least two hole radii away from
the hole and changed nothing measurable. Without local refinement at the hole the peak is
under-predicted by 3 to 13 %, so refinement at small radii is a condition, not an option.

## The two references for the plate

* **Formula** (plane stress, finite-width strip, central hole, tension): Peterson/Heywood,
  referred to the **net section**: `Kt_net = 3.0 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3`,
  `sigma_nom = F / ((W - d) t)`. d/W = 0.4: **2.2330**; d/W = 0.1: **2.7211**.
* **Structured reference** (sf-fem, quarter model with symmetry planes x = 0, y = 0 and the
  mid-plane z = 0, polar blocks with the hole nodes on the circle, T10, same plate, same length,
  tension on the ends). Three refinements: d/W = 0.4: 2.2504 / 2.2526 / **2.2527** (5 k / 35 k / 74 k
  nodes); d/W = 0.1: 2.7302 / 2.7371 / **2.7377**. Converged to 0.01 %; it lies +0.88 % (d/W 0.4)
  and +0.61 % (d/W 0.1) above the formula: finite length (L = 2 W), the plate's thickness (3D) and
  the accuracy of the series fit. The Netgen meshes are judged against this value; the formula
  error is shown as well.

## How Kt is measured (and the caveat)

* Load: tension 10 MPa on both ends (equal and opposite tractions), held by a statically
  determinate 3-2-1 support (one node fixed in x, y, z; one in y, z; one in y). The loads balance,
  so the support carries no force (checked: reactions below 1e-6 of the load). No symmetry is used
  on the Netgen meshes.
* **Kt fit** (the main number): nodal `sigma_xx` of all hole-wall nodes within 20 degrees of the
  net section (|theta| = 90), all through the thickness, fitted by `a + c phi^2`; `Kt = a /
  sigma_net`. A thickness average at the net section: comparable with the plane-stress formula.
* **Kt peak**: the largest nodal `sigma_xx` on the hole wall (what a colour map shows). It is the
  3D peak through the thickness, so it lies 1.5 to 3 % above the fit.
* **Kt gauss**: the largest `sigma_xx` at any integration point. Integration points are inside the
  elements, so this is 1 to 3 % below the nodal peak.
* Nodal stress is each element's own `D B u` evaluated at the node and averaged (unweighted) over
  the elements around it. At a stress peak on a free surface all those elements lie on one side,
  so the average is not smoothed across the peak; but it mixes elements of different sizes and
  quality, which is why the peak is noisier (+-0.5 %) than the fit (+-0.1 %).

## (a) Cantilever 200 x 20 x 10, T10, 100 N on the end face, clamped end

Timoshenko 0.191962 mm; `M c / I` at L/2 = 15 MPa (nodal `sigma_xx` of the top-face nodes within
20 mm of mid-span, straight-line fit at x = 100).

| maxh | tets | nodes | tip (mm) | error | sigma_xx L/2 (MPa) | error | dihedral min | radius ratio min | solve s |
|---|---|---|---|---|---|---|---|---|---|
| 10 | 264 | 681 | 0.190399 | -0.81 % | 14.999 | -0.00 % | 29.0 | 0.608 | 0.01 |
| 5 | 1824 | 3562 | 0.190846 | -0.58 % | 14.999 | -0.01 % | 30.9 | 0.567 | 0.04 |
| 2.5 | 14051 | 23321 | 0.191030 | -0.49 % | 15.000 | +0.00 % | 25.9 | 0.401 | 0.62 |

Better than the structured Kuhn meshes of the same size (`bending.rs`: -1.56 / -0.81 / -0.56 %).
The remaining -0.5 % is the clamp stopping the Poisson contraction (beam theory does not have it).

## (b) Plate 100 x 50 x 5, hole d = 20, d/W = 0.4

Netgen's midside nodes "as meshed" (STL mode: moved onto the STL facets; given-surface mode:
straight). `hb` = `Ng_RestrictMeshSizeBox` of that size around the hole (-12..12 in x and y, after
`Ng_STL_MakeEdges`). "given" = given-surface mode: Netgen's own surface mesh of the named run, its
hole nodes moved radially onto the exact circle, fed back with `Ng_AddSurfaceElement` and only
volume-meshed (`Ng_Generate_SecondOrder`, straight midside nodes).

| mesh | h at hole / r | tets | nodes | Kt fit | vs formula | vs structured | Kt peak | peak vs structured | Kt gauss | dihedral min | p1 | radius ratio min | flat (< 10 deg) | Jacobian ratio min | verdict | solve s |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| maxh 10 | 1.0 | 349 | 813 | 1.9659 | -11.96 % | -12.73 % | 2.1804 | -4.54 % | 2.0224 | 20.77 | 22.28 | 0.398 | 0 | 0.621 | Good | 0.01 |
| maxh 5 | 0.5 | 1296 | 2797 | 2.1744 | -2.63 % | -3.48 % | 2.2673 | -0.73 % | 2.1564 | 7.47 | 29.06 | 0.145 | 1 | 0.785 | Warn | 0.02 |
| maxh 2.5 | 0.25 | 6373 | 12514 | 2.2237 | -0.42 % | -1.29 % | 2.2724 | -0.51 % | 2.1841 | 13.54 | 21.04 | 0.333 | 0 | 0.789 | Good | 0.20 |
| maxh 10, hb 1.5 | 0.15 | 2801 | 5099 | 2.2338 | +0.04 % | -0.84 % | 2.2929 | +0.39 % | 2.2056 | 7.43 | 27.48 | 0.147 | 1 | 0.813 | Warn | 0.07 |
| maxh 5, hb 1 | 0.1 | 9891 | 15754 | 2.2427 | +0.43 % | -0.45 % | 2.2956 | +0.50 % | 2.2242 | 6.53 | 30.67 | 0.123 | 3 | 0.809 | Warn | 0.45 |
| maxh 5, hb 0.5 | 0.05 | 72202 | 102200 | 2.2481 | +0.68 % | -0.21 % | 2.2949 | +0.47 % | 2.2758 | 17.10 | 30.59 | 0.304 | 0 | 0.828 | Good | 16.57 |
| given (surface of maxh 2.5), maxh 2.5 | 0.25 | 8340 | 15145 | 2.2221 | -0.49 % | -1.36 % | 2.2734 | -0.47 % | 2.1817 | 23.71 | 32.58 | 0.449 | 0 | 1.000 | Good | 0.33 |
| given (surface of hb 1), maxh 5 | 0.1 | 4681 | 8782 | 2.2452 | +0.55 % | -0.34 % | 2.3015 | +0.76 % | 2.2418 | 6.53 | 27.01 | 0.123 | 2 | 1.000 | Warn | 0.16 |
| given (surface of hb 0.5), maxh 5 | 0.05 | 15842 | 26870 | 2.2496 | +0.75 % | -0.14 % | 2.2875 | +0.15 % | 2.2444 | 15.84 | 28.20 | 0.297 | 0 | 1.000 | Good | 0.99 |

Structured reference: Kt fit 2.2527, peak 2.2841, gauss 2.2774.

### Midside nodes: straight, as meshed, on the exact circle (Kt fit, error against the structured reference)

| mesh | straight | as meshed (on the STL) | on the circle |
|---|---|---|---|
| maxh 10 | -12.76 % | -12.73 % | -12.72 % |
| maxh 5 | **-5.66 %** | **-3.48 %** | -3.45 % |
| maxh 2.5 | -1.47 % | -1.29 % | -1.31 % |
| maxh 10, hb 1.5 | -0.90 % | -0.84 % | -0.85 % |
| maxh 5, hb 1 | -0.39 % | -0.45 % | -0.45 % |
| maxh 5, hb 0.5 | -0.23 % | -0.21 % | -0.19 % |
| given, surface of maxh 2.5 | -1.36 % | -1.36 % | -1.23 % |
| given, surface of hb 1 | -0.34 % | -0.34 % | -0.42 % |
| given, surface of hb 0.5 | -0.14 % | -0.14 % | -0.15 % |

## (c) Plate 200 x 100 x 5, hole d = 10, d/W = 0.1

| mesh | h at hole / r | tets | nodes | Kt fit | vs formula | vs structured | Kt peak | peak vs structured | dihedral min | flat | Jacobian ratio min | verdict | solve s |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| maxh 10 | (2.0) | 1488 | 3179 | 2.4704 | -9.21 % | -9.76 % | 2.6517 | -5.58 % | 6.23 | 1 | 0.572 | Warn | 0.03 |
| maxh 10, hb 1 | 0.2 | 5395 | 9284 | 2.7087 | -0.46 % | -1.06 % | 2.8589 | +1.79 % | 9.67 | 1 | 0.690 | Warn | 0.21 |
| maxh 10, hb 0.5 | 0.1 | 30308 | 45054 | 2.7295 | +0.31 % | -0.30 % | 2.8293 | +0.74 % | 14.75 | 0 | 0.838 | Good | 5.65 |
| given (surface of hb 0.5), maxh 10 | 0.1 | 13425 | 22501 | 2.7312 | +0.37 % | -0.24 % | 2.8155 | +0.25 % | 14.75 | 0 | 1.000 | Good | 1.04 |

Structured reference: Kt fit 2.7377, peak 2.8085. Midside nodes, maxh 10 without refinement:
straight -16.60 %, as meshed -9.76 %, on the circle -9.71 %; with hb 1 or 0.5 the three agree
within 0.15 %.

## Findings

1. **Element size at the hole decides the accuracy.** Error of Kt (fit) against the converged
   reference, by element size at the hole over its radius: 1.0: -12.7 %; 0.5: -3.5 %; 0.25: -1.3 %;
   0.2: -1.1 %; 0.15: -0.8 %; 0.1: -0.3 to -0.45 %; 0.05: -0.2 %. Netgen's curvature refinement in
   STL mode alone (no size box) is not enough: at maxh 10 a hole of radius 5 or 10 is meshed with
   about 10 to 15 segments.
2. **Mesh quality did not drive the error.** Six of the thirteen Netgen meshes have 1 to 3 elements
   below 10 degrees (minimum 6.2 degrees, radius ratio at least 0.12), and their errors follow the
   size rule as well as those of the clean meshes. The worst element was at (-21.2, 7.0), (45.9,
   -3.0), (21.1, -22.9), (-95.5, -7.5), (70.4, -6.6) mm: always near an outer edge or an end, at
   least two hole radii from the hole, where the stress is near nominal. No element below 5
   degrees or radius ratio 0.12 was seen in STL mode. (The spike's given-surface run with the raw
   STL triangles did give 0.3 degrees: a bad surface makes a bad volume mesh.)
3. **Curved T10 midside nodes help on a coarse hole only.** Netgen moves them onto the STL; putting
   them back on straight edges loses 2.2 % (maxh 5) and 6.8 % (d/W 0.1, maxh 10) of Kt. With the
   hole refined to r/4 or finer the difference is below 0.2 %. Moving the hole nodes from the
   96-gon STL onto the exact circle changed Kt by at most 0.13 % (fit) and 0.5 % (peak): with a
   fine STL tessellation (3.75 degrees) projection onto the B-rep is not needed for accuracy.
4. **All curved elements are valid.** Every element of every mesh has a positive Jacobian at the 4
   integration points and the 10 nodes; the smallest Jacobian ratio (min / max) was 0.57 (coarse
   hole), typically 0.79 to 0.86. Every Netgen tetrahedron came out negatively oriented and was
   turned by the loader (corners 1 and 2 swapped, midside nodes by their edges).
5. **Given-surface mode** with a good, graded surface gives the same accuracy with fewer elements
   (the volume is not refined around the hole, only the surface): d/W 0.4 at r/20 with 15.8 k tets
   instead of 72 k (-0.14 % vs -0.21 %), d/W 0.1 with 13.4 k instead of 30.3 k. It keeps the given
   surface exactly (hole nodes on the circle). It only improves the minimum angle when the surface
   is uniform; flat elements next to a graded surface stay.
6. **Nodal peak, thickness average and integration points differ by a few percent**: peak (3D,
   colour map) 1.5 to 3 % above the thickness-average fit, Gauss maximum 1 to 3 % below the nodal
   peak. The formula is 2D (thickness average). The GUI should show the nodal value and say it is
   indicative.

## Solve time and memory (release, one thread)

| case | tets | nodes (DOF) | solve s |
|---|---|---|---|
| plate d/W 0.4, maxh 5, hb 1 | 9 891 | 15 754 (47 k) | 0.45 |
| plate d/W 0.1, given surface | 13 425 | 22 501 (68 k) | 1.04 |
| box maxh 2.5 | 14 051 | 23 321 (70 k) | 0.62 |
| plate d/W 0.1, hb 0.5 | 30 308 | 45 054 (135 k) | 5.65 |
| plate d/W 0.4, hb 0.5 (largest) | 72 202 | 102 200 (307 k) | 16.6 to 19.5 |

"solve" is `Problem::solve` (element matrices, assembly, Cholesky, residual check); stresses add a
little. The whole experiment process (all cases one after another, the largest last but one)
peaked at 4.8 GB resident, which is the 102 k-node case's Cholesky factor: plan on roughly
40 to 50 kB per T10 node at that size (estimate from one measurement). Meshing itself is fast: the
largest mesh took 1.7 s in Netgen.

## Recommendation

**GO WITH CONDITIONS** for wiring Netgen into `analysis.check`:

1. **Second order always**: `Ng_STL_Generate_SecondOrder` (STL mode) and the loader's orientation
   fix and T10 permutation (`sf_fem::netgen`, done). Never T4 for stress.
2. **Size rules** (from the measurements above):
   * global `maxh = min(bounding-box diagonal / 20, smallest wall thickness)` (plate: 5.6 and 5 ->
     5; box: 10 and 10 -> 10: both gave good global results);
   * every cylindrical, conical or toroidal B-rep face of radius `r` (holes, fillets, grooves)
     gets a local size `h = r / 5` (target error about 1 %; `r / 10` for about 0.5 %) by
     `Ng_RestrictMeshSizeBox` around the face's bounding box, after `Ng_STL_MakeEdges`;
   * faces with loads or supports: `maxh / 2` (not tested here: a rule of thumb against the
     singular stresses at support edges);
   * the STL handed to Netgen: angular deflection 3.75 degrees or finer (the 96-gon); then no
     projection onto the B-rep is needed.
3. **Quality gate** `sf_fem::quality::check` with the defaults:
   * **Reject**: any Jacobian not positive at an integration point or a node, no elements, or the
     mesh volume more than 1 % off the B-rep volume. Action: re-mesh once with `maxh / 2`; if it
     still fails, refuse with the message.
   * **Poor** (dihedral below 5 degrees, radius ratio below 0.05, or Jacobian ratio below 0.1):
     re-mesh automatically with a point refinement (`Ng_RestrictMeshSizePoint`, half the local
     size) at the worst element's location, at most twice; if still poor, solve but show the
     message ("very flat elements near ...") with the result.
   * **Warn** (below 10 degrees, 0.1 or 0.3): solve and show the message with the location. If
     the worst element is within two local element sizes of the highest stress, re-mesh there and
     solve again (not tested: no such case occurred).
   * The limits come from this experiment: flat elements of 6 to 10 degrees were harmless away
     from the peak, nothing below 5 degrees appeared in STL mode, and curved elements stayed at a
     Jacobian ratio of 0.57 or more.
4. **Element cap and time**: about 9 k to 30 k T10 tets for a part with one or two holes at the
   size rules above (0.2 to 6 s). Cap at about 100 k nodes (about 5 GB and 20 s single-threaded on
   this machine); above that refuse with a message suggesting a coarser size. Run the solve off the
   GUI thread; nglib and the solver have no cancel, so cancel between phases.
5. **Results**: colour by nodal von Mises; report the peak with the "indicative" note and say that
   it depends on the element size at the stress raiser. A two-mesh check (re-solve with the local
   size halved at the peak and report the change) is recommended before calling a peak
   converged (not implemented).
6. The spike's API conditions still hold: C shim with a mutex, `Ng_GetNE > 0` check, fd 1
   redirected, LGPL-2.1 libraries as separate files, nearest-face mapping of loads and supports.

## Not verified

Load and support faces other than flat ends (pressure on curved faces with T10 face weights:
`add_traction` assumes flat faces); fillets, grooves and small radii other than a through hole;
re-entrant corners (singular, no converged value); several bodies; the re-mesh loop and the
point refinement at the worst element (not built); memory per case (only the whole run's peak);
the "maxh / 2 near supports" rule; Netgen's 3D optimiser settings (`optsteps_3d`), which might
remove the few flat elements; repeatability across Netgen versions (one pinned version).
