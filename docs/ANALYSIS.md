# Stress check (indicative)

> **Indicative result, not a certification.** The stress check is either hand-book engineering
> on a simplified model of the part (the beam check) or a linear finite element analysis on a
> mesh of it (F17.5, below). It shows where a part is likely to be weak and roughly by how much.
> It must not be used to sign off a part that people's safety depends on.

The check lives in the crate `sf-analysis`. Everything is a command (`analysis.*`), so the
window (*Inspect > Stress check*), agents and the MCP tools do the same thing.

## Setting it up

| Command | What it does |
|---|---|
| `analysis.materials` | The structural materials: E, Poisson's ratio, G, yield and ultimate strength (MPa), density, brittle, anisotropic, note, source. |
| `analysis.material` | One material, or the one the check of the part uses. |
| `analysis.set_options` | Material (else the one standing for the part's own material), beam `axis` (`auto_axis: true` goes back), `buckling_k` (1.0 pinned-pinned, 2.0 cantilever, 0.5 fixed-fixed, 0.7 fixed-pinned; `auto_k: true` goes back), `two_supports` (`simple` or `clamped`), `min_wall`, `notch_radius`, `stations`, `method` (`auto`, `beam`, `fem`), `mesh_size` (mm; 0 goes back to the size rule), `node_limit` (the most mesh nodes, 10 000 to 300 000; 0 goes back to 100 000; above 100 000 the check warns about memory and time). |
| `analysis.add_support` | A face held `fixed` (clamped) or `pinned` (held, free to turn). |
| `analysis.add_load` | `force` (N) or `moment` (N mm) on a face or at a point, `pressure` (MPa) into a face, `gravity`. |
| `analysis.setup`, `analysis.remove`, `analysis.clear` | List, remove, clear. |
| `analysis.check` | Run the check; `overlay: true` adds the colour map data; `body` chooses the body of a part with several; `method` overrides the setup's for this run. |
| `analysis.report` | Run the check and write `<name>.txt` and `<name>.png` (inside the project folder; by default `<document>-stress-report` next to the document); `body`, `method` as `analysis.check`. |

Every answer carries `disclaimer: "Indicative result, not a certification"`, and the check's
`report` starts with it.

The setup is stored in the document as `extra/analysis.json` (undo, redo and save carry it);
results are worked out again each time, never stored. Faces are kept as stable references and
follow the part when it changes. When a face cannot be found again, `analysis.setup` lists the
support or load under `lost` and `analysis.check` refuses with `lost_face`, naming it.

Printed plastics are anisotropic: the table uses conservative isotropic values near the
strength *across* the layers, and says so in each material's `note`.

## What is computed (the beam check)

The method (`method`): `beam` is the check below; `fem` is the finite element analysis
(section "Finite element check (F17.5 phase B)"); `auto`, the default, takes the beam check for
a slender body and the finite element analysis for any other body when the mesher is there.

1. **The beam.** The part's long axis is the direction its volume is spread furthest along
   (largest eigenvalue of the volume covariance), snapped to X, Y or Z when within 5 degrees.
   The body's mesh is cut by planes square to the axis at about 80 stations (plus one at each
   support and load). Each cut gives the section's area `A`, centroid and second moments
   `Iuu`, `Ivv`, `Iuv` by Green's theorem (the shoelace formulas, summed over the cut
   segments; holes count negative). A part longer than 4 times its section is slender; a
   shorter one gets a warning that the beam numbers are rough.
2. **Supports.** One support: a cantilever, clamped there. Two: a beam on two simple
   supports (two clamped ends are treated as simple supports, which over-estimates the moment
   in the middle; on the safe side). With `two_supports: "clamped"` and both supports `fixed`,
   the beam is clamped at both ends: the two end couples are the unknowns, found so that the
   beam does not turn at either support (`integral kappa ds = 0` and
   `integral (s - s_A) kappa ds = 0` over the span, in both bending planes: four linear
   equations). For a constant section that gives `M = F L / 8` at both ends and in the middle
   for a central load (`F a b^2 / L^2` at the near end for a load off the middle) and
   `delta = F L^3 / (192 E I)`; it also holds for a section that changes along the span. The
   axial force still goes to one end (on the safe side for that end). More than two supports:
   the two furthest apart are used.
3. **Internal forces.** At a station, the axial force `N` and the bending moment `M` about the
   section's centroid are the sum of everything acting beyond it (loads and reactions); where
   something acts at the station itself, the side giving the larger stress is taken. A face
   load acts at the face's centroid; a pressure is `-p` times the face's area vector; gravity
   is the weight of each slice at its centroid. Twisting about the axis is not checked (a
   warning says how big it is).
4. **Stress.** Normal stress is linear over the section:
   `sigma = N / A + alpha_u u + alpha_v v`, with
   `[Iuu Iuv; Iuv Ivv] [alpha_u; alpha_v] = [-M.v; M.u]`.
   For a symmetric section this is `sigma = M c / I`; it is also right for any other section.
   The largest `|sigma|` is at a corner of the section. Shear stress is not included.
5. **Safety factor.** `n = yield strength / max |sigma|` (for cast iron and printed plastics,
   which do not yield first, the tensile strength).
6. **Deflection.** Curvature `-(alpha_u, alpha_v) / E` integrated twice along the axis
   (curvature linear between stations, exact for a constant section with point loads).
   Cantilever: no deflection or slope at the support; two supports: no deflection at either.
   For a cantilever this gives `F L^3 / (3 E I)`, for a central load on two supports
   `F L^3 / (48 E I)`.
7. **Buckling (Euler).** `Pcr = pi^2 E I_min / (K L)^2`, with `I_min` the smallest principal
   second moment along the column, `L` the column length (support to furthest load for a
   cantilever, support to support otherwise) and `K` = 2 for a cantilever, 1 for two simple
   supports and 0.5 for clamped ends unless set (the window offers pinned-pinned 1.0,
   cantilever 2.0, fixed-fixed 0.5, fixed-pinned 0.7: the theoretical Euler values; design
   codes use somewhat larger ones for real clamps, e.g. 0.65 and 0.8). Safety `Pcr / P` for the
   largest compression `P`.
8. **Sharp inside corners (rough).** On the welded mesh, an edge where the faces turn inwards by
   more than 30 degrees is a sharp inside corner (a rounded corner is many small turns and is
   not listed). Its stress concentration factor is estimated as `Kt = 1 + 2 sqrt(t / r)`
   (elliptical notch), capped at 3, with `t` the change in the section's outline across the
   corner and `r` the radius a sharp corner really has when made (`notch_radius`, 0.5 mm).
   Notch stress = `Kt` times the largest beam stress near the corner. It counts in the status
   only for brittle materials (cast iron, printed plastics): a ductile metal yields locally under
   a steady load, so there it matters for fatigue and is shown, not counted.
9. **Thin walls.** The wall thickness of `sculpt.health` (a ray from each triangle inwards)
   lists walls thinner than `min_wall` (1.2 mm for printed plastics, 1.0 mm otherwise). No
   safety factor is given for them. Skipped above 6000 triangles.

The **status** comes from the smallest safety factor that counts: `ok` (2 or more), `marginal`
(below 2), `weak` (below 1.2), `fails` (below 1).

## Several bodies

A part with more than one body is checked one body at a time (`body`, or the list in the
window). Only the supports and loads on the faces of that body count; a load at a point counts
for the body whose box is nearest to the point; gravity pulls on every body. Without `body`,
the only body is checked, or (with several) the first one that has a support, and a warning
lists all of them. `analysis.setup` lists the bodies with the supports and loads on each.
Bodies are not joined to each other: two bodies touching are two separate beams. To check them
as one assembly, joined where they touch, use **all bodies together** (finite elements only,
below).

## All bodies together (F17.6)

`analysis.check {all_bodies: true}` (and `analysis.report`; the window: *All bodies together* in
the Body list) checks every body of the part in one finite element analysis:

* Each body is meshed on its own (its own size rules, a share of the node cap by its volume, its
  own volume check); the meshes are put into one problem with their nodes kept apart
  (`TetMesh::merged`). The progress bar goes through the bodies' meshing in turn; a cancel stops
  in any of them.
* Where two bodies touch (`sf_fem::find_contact`), a boundary face of one lies on a boundary face
  of the other: the integration points (6 per face) of one side within a quarter of the element
  size of the other's faces, the two facing opposite ways (normals within 45 degrees of
  opposite). Of the two sides the one with more touching faces (the finer mesh) is the slave:
  each of its points is tied to the nearest point of the other side's face through that face's
  shape functions.
* The setup's **`contact`** (`analysis.set_options`, the window's Contact list) says how:
  * `bonded` (the default): every direction is tied, as if glued or welded;
  * `frictionless`: only the direction across the faces, and only while they press; a place that
    would pull is let go and the system is solved again until no place changes (at most 30
    passes, `contact.passes`, `contact.settled`). The faces slide freely along each other. Small
    sliding: the places found at the start are kept; a gap that is open at the start is not
    closed unless `contact_gap` is set (below).
* **`contact_gap`** (mm, up to 50; `analysis.set_options`, the window's "Gap (mm)" field next to
  the Contact list when it is Frictionless): faces up to this far apart also count as a contact,
  one that starts open. Each place's spring starts from its gap `g` (the energy is
  `k (n . (u_s - u_m) + g)^2 / 2` while it presses), so it pushes only once the load has closed
  the gap. Small displacements: the place on the other face and its normal are those of the
  start (no large sliding). The search reaches `max(h / 4, contact_gap)`. An overlap at the start
  counts as touching (no press fit). The gaps are those of the meshes: on curved faces they
  include the faceting of the surface. The passes: places that start open stay open until they
  go in; first rough passes take only the open places that go in deeper than 0.8 of the deepest
  (flat faces pressed together over a large region at once, as two beams that meet only at their
  tips, would otherwise be let go a row of places per pass), then exact passes (take every place
  that goes in, let go of every place that pulls, within rounding). Per pair the answer gives
  `start_gap_mm` (smallest and largest), `closed_points` (places that started apart and press)
  and `gap_closed`; the report says "a gap of ... at the start, closed at ... places" or "not
  closed". A bonded contact does not close gaps (a warning says so).
* **`contact_stabilise`** (true; the window's "Hold sideways" box): weak springs along the two
  directions in the plane of a frictionless contact at every place, of `1e-6 E_min / D` per unit
  area (`D` the diagonal of the box around all the bodies). A body held only by pressing on
  another (two bars stacked, the upper held by nothing but the joint) is then not free to slide
  or turn, and the check runs instead of stopping with `not_held`. The force they pass is given
  per pair (`stabilising_force_n`); when it is more than 1 % of the force through the joint a
  warning says the result leans on them. They do not hold a body that is pulled off.
* **A material per body** (`analysis.set_body_material {body, material}`, empty material goes
  back; the window's folded list "Materials of the bodies", one list per body): kept in the setup
  by the body's stable identity, the feature that made it (`body_materials_by_origin`; a renamed body keeps its material; files from older builds keep the entries by the body's name in `body_materials`, matched by name and moved to the identity the next time a body material is set; the answer of `analysis.setup` still shows `body_materials` by the names now; `analysis.setup` gives `body_materials_used` per body and
  `body_materials_unknown` for names the part no longer has), undone with undo. Each body then
  uses its own E, Poisson's ratio, density (gravity) and strength: the elements of each body get
  their own material (`Problem::set_element_materials`), each node's safety factor is its own
  body's strength over its von Mises stress, and the weakest place is the smallest safety factor
  (not the highest stress). The answer has `materials` (per body), `material` (the weakest
  body's: the one the smallest safety factor is taken against), and per body in `fem.bodies` the
  material, the largest von Mises stress, the smallest safety factor and the largest
  displacement; the report lists the materials and the results per body. A body checked alone
  uses its own material too. The penalty is `1000 E_max / h` (the stiffest body).
* The joint is a penalty: stiff springs of `1000 E / h` per unit area (`h` the finest element
  size of the bodies) at each integration point. It gives way like a layer of the material
  `h / 1000` thick (for two bars 2.5 mm meshes in compression, 0.002 % of the shortening).
* Every support and load counts, on whichever body it is; a load at a point acts on the nearest
  node of any body; gravity pulls on all. A body that touches no other must be held by its own
  supports (a warning says it); a body held only through a frictionless contact is usually not
  held sideways (`not_held`, with a hint that says why).
* The answer has `all_bodies: true`, `body` ("Solid1 + Solid2"), `weakest.body` and
  `max_deflection.body`, `fem.bodies` (per body nodes, elements, element size, volume), and
  `contact` (the kind, the penalty, `passes`, `settled`, and per pair of touching bodies the
  touching area, the number of points, how many press, and the force the second puts on the
  first through the joint). The colour map covers all the bodies. The beam check refuses
  (`beam_one_body`); `auto` takes the finite element analysis.

Verification (`crates/sf-fem/tests/contact.rs`, structured T10 meshes; `crates/sf-analysis/tests/fem_bodies.rs`,
Netgen; `crates/sf-gui/tests/stress_bodies.rs`; `crates/sf-mcp/tests/analysis_bodies.rs`):

| Case | Hand calculation | Finite elements |
|---|---|---|
| Two bars 10 x 10 x 50 stacked, pushed (20 MPa), symmetry supports, matching meshes on the joint, bonded and frictionless | `w = F (L1 + L2) / (E A) + F / (penalty A)`, `sigma = F / A`, joint force `F` | to `1e-9` (bonded and frictionless, one pass) |
| Same, non-matching meshes (2 x 2 against 3 x 3) | the same | within 0.2 %, joint force exact, sideways force under 0.1 % |
| Same, pulled apart | bonded: `w` as above; frictionless: the upper bar comes off | bonded to `1e-9`; frictionless `not held` (translation along Z) |
| Two layers 200 x 20 x 5 stacked into a cantilever, clamped, 100 N on the end of the upper | bonded = one beam of depth 10, Timoshenko 0.76339 mm; frictionless = two beams of depth 5 sliding, `4 F L^3 / (3 E I) + F L / (kappa G A)` = 3.04910 mm | structured: one block 0.75716, bonded 0.75716, frictionless 3.01798 (one pass); Netgen at 5 mm: bonded 0.75844 (-0.65 %), frictionless 3.02288 (-0.86 %, 7 passes); no tangential force through the frictionless joint |
| Two bars 10 x 10 x 50 stacked, bottom fixed, 10 MPa on top, Netgen 2.5 mm, bonded, against one bar 10 x 10 x 100 | `sigma L / E` = 4.762 um | 4.7484 um against one bar's 4.7485 um (the held bottom stops the swelling, -0.3 % for both); 10.000 MPa at mid-height, 10.000 at the joint; joint force 1000 N |
| Two bars apart (gap 10), each held | `sigma L / E` for the pushed one | within 1 %; "touches no other body" for both; one support removed: not held |

Second part (`crates/sf-fem/tests/contact_gap.rs`, structured and mapped T10 meshes;
`crates/sf-analysis/tests/fem_bodies_more.rs`, Netgen; `crates/sf-gui/tests/stress_bodies_more.rs`;
`crates/sf-mcp/tests/analysis_bodies_more.rs`):

| Case | Hand calculation | Finite elements |
|---|---|---|
| Two bars 10 x 10 x 50 stacked, steel (210000) below and aluminium (70000, nu 0.33) above, pushed 20 MPa, symmetry supports | in series `w = F L / (E1 A) + F L / (E2 A) + F / (penalty A)`, `sigma = F / A` in both, `f . u / 2` = strain energy + spring energy | to `1e-9`; von Mises 20 MPa at nodes and integration points to `1e-7`; energy to `1e-9` |
| The same with a gap of 0.01, the top moved down by `d` | `d < g`: no force, the faces stay open; `d > g`: `F = (d - g) / (L / (E1 A) + L / (E2 A) + 1 / (penalty A))` | `d = 0.6 g`: no place presses, no stress, one pass; `d = 1.5 g`, `4 g`: to `1e-9` |
| Two cantilevers 200 x 20 x 5 with a gap of 1 (steel above, E/3 below, same nu), 100 N on the upper tip | Timoshenko tip compliances `s1`, `s2`: they meet at the tip, `R = (F s1 - g) / (s1 + s2)` = 20.900 N; upper tip `g + R s2`; with `F s1 < g` no contact | 20.916 N (+0.08 %), 8 places press; tip -0.95 % (the structured beam's own -0.8 %); 0 places with the small load |
| Steel cylinder R 10 on an aluminium block, plane strain, a quarter by symmetry, the core moved down 0.05 (mapped meshes, 0.08 to 0.1 mm at the contact) | Hertz line contact: `b = sqrt(4 P R / (pi E*))`, `p0 = 2 P / (pi b)`, `1 / E* = (1 - nu1^2) / E1 + (1 - nu2^2) / E2`; the mean of `x^2` under the pressure is `b^2 / 4`; the mean pressure over a strip `[x1, x2]` is `p0 / (x2 - x1) [x / 2 sqrt(1 - x^2/b^2) + b / 2 asin(x / b)]` | P = 1243.8 N/mm: `b` 0.5191 against 0.5198 (-0.13 %, within 3 %); strips of b / 4: 1524 / 1367 / 1211 MPa against 1507 / 1407 / 1181 (+1.1 %, -2.9 %, +2.6 %; within 5, 5 and 8 %); the last pressing place within one element of `b`; 12 passes |
| Two bars stacked, the upper held only through a frictionless contact | not held without help; with the weak springs `w = F L / (E A)` as before and the springs carry nothing; a sideways push of 1 N on the upper bar is carried by them alone | `not_held` (translation along X); with them to `1e-6`, they carry under `1e-6` of the load; the 1 N to `1e-6` |
| Netgen, element size 2.5: the two bars of steel S235 and aluminium 6061-T6 (68900), bottom held, 10 MPa | `sigma (L / E1 + L / E2)` = 9.638 um; the upper bar's safety factor away from the joint 240 / 10, the lower's 235 / 10; gravity alone: the support carries `g (rho1 + rho2) V` | 9.612 um (-0.27 %, the held bottom); colour map at mid-height within 2 % of 23.5 and 24.0; at the joint the two would swell sideways differently (`nu sigma / E`) and the bonded joint stops it, a few per cent more stress there; weight to `1e-6` |
| Netgen, element size 5: the two cantilevers with a gap of 2 (aluminium below), `contact_gap` 3 | `R = (F s1 - g) / (s1 + s2)` = 16.602 N | 16.564 N (-0.23 %), 3 of 2340 places press, settled in 22 passes; without `contact_gap` no contact (2 mm is more than h / 4); 10 N: not closed |
| Netgen: the two stacked bars, frictionless, the upper held only through the joint | `sigma L / E` | `not_held` without the weak springs (the hint names `contact_stabilise`); with them within 1 %, they carry 0 N of the 1000 N, no warning |

Mutations (all red): the gap's offset on the right-hand side and in the stretch, the gap ignored,
the rough passes off, all places starting closed, the gap margin as large as the old one, the
residual floor, one tangent direction twice, the stabilising force counted as joint force; the
element's own material in the stiffness, the nodal and integration-point stresses and the strain
energy; in the check: one material for every element, one density, one strength, the largest
instead of the smallest safety factor, the search not reaching over the gap, no stabilising
springs, the body's own material not looked up, the closed places not counted; in the window:
Hold sideways sent the wrong way, the material sent for the wrong body, the gap sent wrong, the
gap's limit of 50 mm in the field, the gap row shown for a bonded contact, "Same as the part"
sending a material.

Also: the energy of the springs counts in the balance `f . u / 2` = strain energy + spring
energy (to `1e-9`), cancel during the second body's meshing (the bar never goes back, nothing
changed), the report names the contact and the force through the joint, `all_bodies` with
`body` or the beam check is refused, `contact` is kept in the setup and undone. The golden tests
of the solver (`golden.rs`) are unchanged: without springs the solve is the same arithmetic as
before.

Limits of the contact: penalty, not exact (the layer above); the frictionless contact is
small-sliding and without friction; a gap closes only up to `contact_gap` and with the places and
directions of the start (no large sliding); the contact pressure at a single place swings by tens
of per cent around the true curve (one place against a quadratic face): only the force over a
strip of the contact is close (5 % in the Hertz case), and the peak pressure needs a mesh several
elements across the contact width, which a Netgen mesh of a real part seldom has (the Hertz check
is on purpose-made meshes, not on a mesh of a part); the weak stabilising springs take some of a
load that would make a body slide (warned above 1 %); where two faces touch without
pressing (two layers bent together) the force at each point is noise around zero and only the
sum means something; non-matching meshes pass a uniform stress across the joint only nearly
(0.2 % above); curved touching faces are found within a quarter element size (their facets do
not quite meet); the Hertz check closes a gap on mapped curved meshes, not on Netgen meshes of
curved parts; no bolts, no preload (friction: the third part, below). Materials per body follow the body (the feature that made it), so a rename keeps them; an old file's entries by name are matched by name until the next change (`body_materials_unknown` lists entries no body has).

### Friction between bodies (F17.6, third part)

`contact: "friction"` with `contact_friction` (the Coulomb coefficient `mu`, 0 to 2; 0.3 when not
given, a middle value for dry steel, not a property of the materials) in `analysis.set_options`.
Across the faces it is the frictionless contact (push-only penalty springs; the gap that closes and
the weak stabilising springs work the same). Along the faces (`sf_fem::ContactKind::Friction`,
`ContactOptions::friction`):

* The six integration points of one slave face **stick or slip together**: the face's trial force
  `|sum k g|` (k the penalty spring of each point, the same as across the faces; g its relative
  displacement along the faces) is compared with the face's `mu N` (N the sum of its pressing
  forces). A single point's force swings by tens of per cent around the face's mean (the penalty
  ties more points than the face has nodes; the same noise as the pressure above), and a
  condition per point let points slip that should not: on a block pulled at 0.2 `mu N` points
  slipped, and the slipping spread until the whole block slid away.
* **Stick**: two tangential springs per point (stiffness `k`), so the force along the faces is
  `k g`. **Slip**: no stiffness along the slip direction `t` (the direction of the trial force),
  the face's `mu N` along `t` as a load, shared by area among its pressing points, and the
  stiffness `mu N / |g|` across `t` (the tangent of the slip force, so a body sliding one way is
  held the other way). A sticking face slips when its trial force passes `mu N (1 + 1e-6)`; a
  slipping one sticks again when it comes below `mu N (1 - 1e-6)` or turns against the way it
  slipped (that last rule stands for unloading in a load-stepped analysis; without it a block
  pulled at 0.9 `mu N` overshot from pass to pass, slipping one way and then the other, and slid
  away).
* `N` of a face is the force of its springs that carried in the pass before (a spring taken back
  in this pass has no force yet: counting the depth it went in by as its force made the normal
  forces of a dragged block grow without end). It is a fixed point, not Newton's method: the
  passes go on until the pressing places, the states and the slip forces (as vectors) no longer
  change by more than `FRICTION_TOL = 1e-4` of the largest `mu N`, at most 30 passes. When that is
  not reached the answer has `settled: false` and a warning ("did not settle ... treat the contact
  forces as rough"): the last pass is in equilibrium but may break the friction law at some places.
* **One load step, small sliding**: the relative displacement is counted from the unloaded start
  (total, not incremental). For loads that grow together from zero this is what a load-stepped
  analysis would give; a load taken off again, loads one after another (press, then pull) or a
  load that turns are not followed (no history). The places and directions on the faces are those
  of the start.
* **No equilibrium**: a body held only by friction against a load along the faces above `mu N`
  (driven by a force) slides further each pass; once a face has slid more than a tenth of the
  model's size (and ten times the largest prescribed displacement) the solve stops with
  `not_held`, with a hint about friction. A slip with a known friction force is reached by driving
  it: a support that moves the body (a prescribed displacement), or other supports that take the
  rest of the load.
* `mu = 0` is the frictionless contact exactly (the same springs, the same passes).

Answer: per pair `sticking_points`, `slipping_points`, `friction_force_n` (the part of `force_n`
that friction carries along the faces, master on slave) and `friction_limit_n` (`mu` times the
pressing force); `contact.friction` (the coefficient) and a `friction_note`; the report line
"Friction (coefficient 0.300): ... places stick, ... slip; friction carries ... N along the faces,
limit ... N". Window: Friction in the Contact list and a small field marked with the Greek mu
(accessible name "Friction coefficient", empty for 0.3, refused out of 0 to 2, a comma is a
decimal point) on the same row as the gap and Hold sideways (the row does not grow taller and
stays inside the window); the contact line adds "N stick, M slip".

Verification (`crates/sf-fem/tests/contact_friction.rs`, structured T10 meshes;
`crates/sf-analysis/tests/fem_bodies_friction.rs`, Netgen; `crates/sf-gui/tests/stress_friction.rs`;
`crates/sf-mcp/tests/analysis_friction.rs`):

| Case | Hand calculation | Finite elements |
|---|---|---|
| Block 20 x 20 x 4 on a slab 20 x 20 x 10 (held at its bottom, matching meshes), 10 MPa on top (`N` = 4000 N), `mu` 0.3, pulled by a shear traction `T` = 0.2 `mu N` = 240 N on top | the block is held only through the joint: joint force `(-T, 0, N)` exactly; all stick, so the area-weighted mean relative displacement is `T / (k A)` | joint and friction force to `1e-9`; all 192 points stick; mean slide to `1e-6` of `T / (k A)`; the same top displacement as the bonded contact to `1e-9`; on every face the force along the faces `<= mu N` |
| The same pulled by 1.5 `mu N` | no static equilibrium | `not_held` (translation along X) |
| The same pulled by 0.9 `mu N` | holds; the pull tips the block forward, so the back (pressed less) slips first | settled in 11 passes, 24 points (the front faces) stick, 168 slip; the joint carries `T` to `1e-9`; on every face the force along `<= mu N` |
| The block's top dragged 0.01 mm along x (the load stepping a slip needs: drive it) | all slip, friction `mu N` = 1200 N, on each face `mu` times its own normal force; the top is held with `mu N`; with `2 mu` 2400 N; dragged 1e-5 mm (below the block's own shear at `mu N`) it sticks with less | 1199.9985 N (-1.2e-6), 8 passes, all 192 slip, each face within 0.2 %, the top's reaction the same; 2400 within 2e-4; the small drag sticks |
| Two layers 200 x 20 x 5 as a cantilever (clamped), squeezed by 1 MPa on both outer faces, 100 N down on the end of the upper | friction passes the shear flow `q = mu p b` (all slip) up to what full composite action needs (`1.5 F / (b h)` = 0.75 MPa): each layer bends with `(F - q h / 2)(L - x) / 2`, tip `max(1 - q h / (2 F), 1/4) * 4 F L^3 / (3 E I) + F L / (kappa G A)` | frictionless 3.01797 (hand 3.04910), bonded 0.75715 (0.76339); `mu` 0.1: 2.71054 (hand 2.74434, -1.2 %; the hand share between the two FE limits 2.71653, -0.2 %), 0.25: 2.24947 (2.28720, -1.6 %; 2.26436, -0.7 %), 0.5: 1.48124 (1.52530, -2.9 %; 1.51076, -2.0 %); friction along the joint 401.8 / 1002.2 / 1997.6 N against `mu p A` = 400 / 1000 / 2000; `mu` 2: 0.75728 (1848 of 1920 points stick); 8 to 10 passes; monotone in `mu` |
| The same layers, `mu` = 0, 1e-4, 1000 | 0: frictionless; very large: every place presses and sticks, `k (n n^T + t1 t1^T + t2 t2^T) = k I`, bonded | 0: the same numbers and passes as frictionless (bit for bit); 1e-4: within 1e-3 of the span; 1000: all stick, bonded to `1e-6` |
| Netgen 2.5 mm: block 10 x 10 x 5 on a bar 10 x 10 x 50 (held at the bottom), 10 MPa and 100 N along x on top, the default `mu` 0.3 | joint `(100, 0, 1000)` N, friction carries the 100 N, limit 300 N | 100.0 N and 1000.0 N (1e-3), limit 300.009 N, all 199 pressing points stick (5 of 204 open), settled; 500 N: `not_held`, the hint names the friction coefficient |

Mutations (all red): in the solver the reversal rule, the slip force not shared by area, the
pressing force of springs taken back counted, `mu = 0` not made frictionless, half the stick
stiffness, no stiffness across the slip, no stop for a body that slides away, a looser settling
tolerance, the slip load the wrong way, a sticking face slipping only at twice the limit, 0.9
`mu N` as the limit, the slip force left out of the reported friction; in the check the
coefficient not passed (no friction), the pressing force for the limit zero, sticking counted as
slipping, the friction hint left out, another default, the report line, the range of
`contact_friction`, the coefficient not kept, the friction kind sent as frictionless; in the
window the Friction entry left out, the coefficient not sent, the field's range, the stick/slip
words of the contact line, the field's tip key and the comma. (`mu = 0` not made frictionless was
first green: the friction path then gives the same numbers, one pass later; the test now also
asks for the same passes.)

Limits of the friction: one load step and no history (above); small sliding with the places of the
start (no new pairs under load); the state is per slave face, not per point (a face half in stick
and half in slip is taken as one); `N` and the slip direction lag one pass (a fixed point), so a
case with much slip and a strong coupling between pressure and friction (a tall block dragged at
its top tips forward) can need many passes or not settle (`settled: false`); the penalty `k` is
the same along and across the faces, so a sticking joint gives way by `T / (k A)` (a layer
`h / 1000` thick, as across); no static friction apart from sliding friction, no dependence on
speed or temperature; the friction work (heat) is not in `energy_nmm`. No bolt preload (not
built).

## The report

`analysis.report` (and *Save report* in the window) runs the check and writes two files with
the same name: a text file and a PNG picture. The text has the disclaimer at the top and at the
bottom, the document, the body, the date, the material with all its constants (and where they
come from and what to check), the supports and loads, the method with the formulas and the
numbers put in at the weakest station (`sigma = N / A + M c / I`, `n = strength / sigma`,
`Pcr = pi^2 E I_min / (K L)^2`), the results along the beam (every few stations), corners,
thin walls, the warnings and the status. The picture (1500 x 1000 pixels) shows the part in an
isometric view painted with its safety factor, the `min` marker, the scale, the main numbers
and the disclaimer at the top and the bottom. It is drawn by the drawing's own PNG writer
(the embedded font), with the faces sorted far to near: a part with hidden faces may show
small gaps between triangles.

## Reading the colour map

Run in the window paints the body: **red** at a safety factor of 1 or less (it yields),
**orange** at 1.2, **yellow** at 2 and **green** at 3 or more. Each corner of the mesh takes the
stress of the beam section at its place along the axis, at its own place across the section,
so the side in tension or compression is red and the middle of a bent beam stays green. A
sharp inside corner that counts paints its surroundings with the notch factor. The weakest
place has a `min` marker, and the place that moves most a blue square marked
`max deflection 0.762 mm` (its value with 3 significant digits, so 0.0002 mm is `0.000200`, not `0.000`); its text turns to the left of the square when it would run into the window or the view's edge. Both are in the PNG of the report too. An answer with no reliable value (see below) has no colours and no markers. A finite element
result paints the mesh's own surface with the safety factor at each node. The scale is at the bottom of the window. When the model changes,
the colours are taken off until Run is pressed again.

## Limits

* One body at a time, as a prismatic beam along one straight axis. Plates, shells, frames,
  brackets with several arms and solid blocks are outside what beam theory describes well.
  Bodies do not carry load to each other.
* No shear stress, no torsion, no contact, no bolt preload, no fatigue, no plastic flow, no
  large deflections, no temperature.
* Two supports are simple supports unless `two_supports` is `clamped`; then the clamps are
  perfectly rigid, which a real clamp is not (it moves moment to the middle of the span).
* The notch factor is a rough estimate; the thin-wall check samples one ray per triangle.
* The colour map is painted over the view without depth: on a part with hidden faces in front
  of others, faces behind can show through.
* A face reference that the naming finds a plausible match for (a flat face replaced by another
  flat face facing the same way) is followed to that face rather than reported lost.
* The material table is typed from memory of the standards and hand-books (see below) and must
  be checked by a person against the documents before it is relied on.

## The material table (checked again in F17.3)

Each value is the **conservative end** of what the standards and the common hand-books give:
the minimum strength (or the softest temper, or the thinnest stock where a thicker one is
weaker), and the lower modulus (more deflection, a lower buckling load). The table below is the
table in `crates/sf-analysis/src/materials.rs` row for row (a test holds them together); E in
MPa, strengths in MPa, density in g/cm3; the ranges are what the value was picked from.

| Material | E | nu | Yield | Rm | Density | Typical range | Basis |
|---|---|---|---|---|---|---|---|
| Steel S235 | 210000 | 0.3 | 235 | 360 | 7.85 | E 200000-215000; nu 0.27-0.3; yield 215-235; Rm 360-510; density 7.8-7.87 | Minimum yield for the thinnest stock (t <= 16 mm) and minimum tensile strength. |
| Steel S355 | 210000 | 0.3 | 355 | 470 | 7.85 | E 200000-215000; nu 0.27-0.3; yield 315-355; Rm 470-630; density 7.8-7.87 | Minimum yield for the thinnest stock (t <= 16 mm) and minimum tensile strength. |
| Stainless steel 304 | 193000 | 0.29 | 190 | 500 | 8 | E 193000-200000; nu 0.27-0.3; yield 190-230; Rm 500-750; density 7.9-8 | The lowest minimum of the products (bar, EN 10088-3) and the lower modulus. |
| Aluminium 6061-T6 | 68900 | 0.33 | 240 | 260 | 2.7 | E 68300-70000; nu 0.32-0.34; yield 240-276; Rm 260-310; density 2.7-2.71 | Minimum values of the extruded bar, which are the lowest of the products. |
| Aluminium 5083 | 70000 | 0.33 | 125 | 275 | 2.66 | E 70000-72000; nu 0.32-0.34; yield 125-215; Rm 275-350; density 2.65-2.67 | The soft temper (O / H111), the weakest, and the lower modulus. |
| Brass | 97000 | 0.34 | 100 | 300 | 8.5 | E 96000-110000; nu 0.33-0.35; yield 100-350; Rm 300-500; density 8.4-8.5 | The soft temper (yield about 100 MPa) and the lower modulus of the two alloys. |
| Copper | 110000 | 0.34 | 60 | 220 | 8.94 | E 110000-130000; nu 0.33-0.36; yield 60-250; Rm 220-360; density 8.89-8.94 | Annealed, the softest temper, and the lower modulus. |
| Titanium Ti-6Al-4V | 110000 | 0.34 | 828 | 895 | 4.43 | E 110000-120000; nu 0.31-0.35; yield 828-950; Rm 895-1000; density 4.42-4.43 | Minimum values of the standard and the lower modulus. |
| Grey cast iron | 88000 | 0.26 | 200 | 200 | 7.2 | E 78000-113000; nu 0.24-0.27; yield 150-300; Rm 150-300; density 7.05-7.25 | Grade EN-GJL-200 (not 250), its minimum tensile strength, and the low end of its modulus. |
| PLA (printed) | 2300 | 0.36 | 25 | 30 | 1.24 | E 2000-3500; nu 0.33-0.38; yield 15-40; Rm 20-45; density 1.24-1.25 | Across the layers, low in the range. |
| PETG (printed) | 1900 | 0.38 | 20 | 25 | 1.27 | E 1700-2200; nu 0.35-0.4; yield 15-35; Rm 20-40; density 1.27-1.29 | Across the layers, low in the range. |
| ABS (printed) | 1800 | 0.35 | 15 | 20 | 1.04 | E 1600-2400; nu 0.33-0.37; yield 10-30; Rm 15-35; density 1.03-1.06 | Across the layers, low in the range (ABS layers part easily when cooled fast). |
| Nylon (printed) | 1200 | 0.39 | 20 | 30 | 1.14 | E 1000-2500; nu 0.35-0.42; yield 15-40; Rm 20-50; density 1.13-1.15 | Across the layers, low in the range; the modulus of nylon that has taken up water. |

**Changed in F17.3** (from the F17.0 values): stainless 304 yield 205 to 190 MPa and Rm 515 to
500 (EN 10088-3 bar is the lowest product); aluminium 5083 E 71 to 70 GPa; brass yield 200 to
100 MPa and Rm 400 to 300 (the temper is unknown: soft CuZn37 instead of half-hard free-cutting
brass); copper E 117 to 110 GPa; Ti-6Al-4V E 113.8 to 110 GPa; grey cast iron EN-GJL-250 to
EN-GJL-200 (Rm 250 to 200, E 110 to 88 GPa); printed PLA 30/35 to 25/30, PETG 25/30 to 20/25,
ABS 20/25 to 15/20, nylon 25/35 to 20/30 MPa (yield/Rm, across the layers). Kept: S235, S355,
6061-T6 (240 / 260: EN 755-2 extruded minimum), the densities and Poisson's ratios.

**Not certain, for a person to check against the documents:**

* Every number: they are written from memory of the standards, not copied from them.
* Brass and copper: EN 1652 gives only a *maximum* proof stress for the soft tempers (R300,
  R220), so 100 and 60 MPa are hand-book figures, not minimums of a standard.
* Grey cast iron: the strength inside a casting falls with the wall thickness (EN 1561 gives
  lower values for thick walls), and the modulus range 88-113 GPa for EN-GJL-200 is from
  memory. A brittle material should have a larger safety factor than the status limits (2 for
  ok): hand-books ask for about 3 to 4 against the tensile strength.
* Printed plastics: no standard gives the strength across layers; it depends on the printer,
  the temperature, the layer height and the infill. Test a printed sample.
* S235 / S355 thicker than 16 mm have a lower yield (225 / 345 MPa up to 40 mm and so on).

Finite element analysis (tetrahedral mesh, von Mises stress, convergence) is F17.4 and F17.5:
the engine is the next section, the mesher after it, and since phase B it is behind
`analysis.check` (`method: "fem"`, or `auto` for a body that is not slender) and the window
(section "Finite element check (F17.5 phase B)" at the end).

## F17.5 engine (sf-fem)

The crate `sf-fem` is a linear static finite element solver on tetrahedra, in Rust, with no
window and no commands yet. It takes a mesh, one material, supports and loads, and gives
displacements, stresses (von Mises), reactions and the strain energy. Units are the caller's,
consistently (mm, N, MPa in the tests). Sparse linear algebra is faer (MIT); there are no other
numerical dependencies. **Indicative, like the rest of the stress check.**

### What exists

| Part | API | What it does |
|---|---|---|
| Mesh | `mesh::TetMesh { nodes, kind, conn }` | T4 (4 nodes) or T10 (10 nodes); `tet(t)`, `volume()`, `boundary_faces()`, `faces_where(centroid, normal)`, `nodes_where(point)`, `face_nodes`. |
| T4 to T10 | `TetMesh::to_t10()` | One midside node per edge, at its middle, shared by every tetrahedron around the edge. |
| Grid mesher | `mesh::grid_tets(min, max, h, inside)` | Regular grid of boxes (each axis in `ceil(length / h)` equal steps), keeps the boxes whose centre is `inside`, six tetrahedra per box (Kuhn), unused nodes removed. At most `MAX_GRID_CELLS` (2 000 000) boxes. |
| Exact box | `mesh::box_tets(lx, ly, lz, nx, ny, nz)` | The box `0..lx x 0..ly x 0..lz`. |
| Structured blocks | `mesh::hexes_to_tets(nodes, hexes)` | Hexahedra (8 corners in index order) split by Kuhn; used by the tests to mesh a plate with a hole. |
| Material | `Material::new(E, nu)` | Isotropic, `E > 0`, `-1 < nu < 0.5`. |
| Supports | `Problem::fix(nodes, [x, y, z])`, `Problem::prescribe(node, component, value)` | Fixed or given displacement components on node sets. |
| Loads | `add_point_force`, `add_traction(faces, t)`, `add_pressure(faces, p)`, `add_body_force(b)`, `add_gravity(density, g)` | Consistent nodal forces. |
| Solve | `Problem::solve() -> Result<Solution, FemError>`, `solve_with(&dyn Control)` | See below. `set_threads(n)` (1 to `MAX_THREADS` = 4) and `set_ordering(Ordering::{Auto, MinimumDegree, NestedDissection})` choose how, never what (see "Progress, cancel and speed" below). |
| Results | `Solution { displacement, load, reaction, residual, times }`, `gauss_stresses(t)`, `stress_at(t, l)`, `nodal_stresses()`, `nodal_von_mises()`, `strain_energy()`, `load_and_reaction_totals()`, `max_displacement()` | |
| Netgen mesh text | `netgen::read_netgen_file(path)`, `netgen::parse_netgen_text(text)` -> `ImportedMesh { mesh, boundary, flipped }` | Reads the text written by `spikes/netgen/mesh_stl` (T4 or T10). Netgen's tetrahedra are negatively oriented: corners 1 and 2 are swapped. Netgen's midside nodes 4..10 lie on the edges 01, 02, 03, 12, 13, 23; each is put on its edge in our order (`netgen::tet_from_netgen`). |
| Element quality | `quality::check(mesh, &QualityLimits::default())` -> `QualityReport` | Per element: dihedral angles, radius ratio `3 r_in / R_circ`, edge ratio, Jacobian ratio (min / max at the integration points and nodes). Summary (min, mean, 1st percentile, max), counts, the worst element and its location, a verdict `Good` / `Warn` / `Poor` / `Reject` and a message for the user. |

### Elements and formulas

* Node order: corners 0-3, then the midside nodes of the edges 01, 12, 20, 03, 13, 23.
  Positive orientation: `(p1 - p0) . ((p2 - p0) x (p3 - p0)) > 0` (the mesher turns every
  tetrahedron that way).
* Shape functions in barycentric coordinates `L0..L3`: T4 `N_i = L_i`; T10 corners
  `N_i = L_i (2 L_i - 1)`, midside nodes `N_ij = 4 L_i L_j`.
* Elasticity matrix (Voigt order `xx, yy, zz, xy, yz, zx`, engineering shear strain):
  `lambda + 2 G` on the normal diagonal, `lambda` off it, `G` for shear, with
  `G = E / (2 (1 + nu))` and `lambda = E nu / ((1 + nu) (1 - 2 nu))`.
* Element stiffness `K = sum_g w_g B^T D B det J_g`. T4: one point (the strain is constant).
  T10: the 4-point rule with barycentric points `(a, b, b, b)` and permutations,
  `a = 0.5854101966249685`, `b = 0.1381966011250105`, weight `1/24` each on the reference
  tetrahedron (volume 1/6); exact for degree 2, which is the stiffness integrand of a
  straight-sided T10. A Jacobian determinant that is not positive stops the solve
  (`FemError::Inverted`, naming the tetrahedron).
* Uniform traction on a flat face of area `A`: linear triangle `A/3` per corner; 6-node
  triangle `0` at the corners and `A/3` at each midside node. Pressure is a traction of `-p`
  along the outward normal.
* Body force: `integral N_i dV` per node (straight-sided T10: `-V/20` at corners, `V/5` at
  midside nodes; T4: `V/4`).
* Supports by elimination: fixed unknowns move to the right-hand side
  (`f_free -= K_free,fixed u_fixed`); the free stiffness is assembled straight into compressed
  sparse columns (lower triangle) and factored by faer's sparse Cholesky (`LLT`, fill-reducing
  ordering).
* Before factoring, every connected piece of the mesh is checked for rigid-body motion: the
  six rigid motions are evaluated at the fixed components; a motion that moves none of them is
  free, and the solve stops with `FemError::RigidBodyModes` listing them in words
  ("translation along Y", "rotation about X", ...). A pivot that is not positive in the
  factorisation gives `FemError::Singular`; a solution whose relative residual
  `|K u - f|_free / |K u|` exceeds `1e-6` gives `FemError::Inaccurate`.
* Reactions `R = K u - f` at fixed components (the force of the support on the body);
  loads plus reactions sum to zero.
* Stress `sigma = D B u` at a point. `gauss_stresses` gives it at the integration points;
  `nodal_stresses` evaluates each element's stress at its own nodes and averages over the
  tetrahedra sharing the node (unweighted). Von Mises:
  `sqrt(((sx - sy)^2 + (sy - sz)^2 + (sz - sx)^2) / 2 + 3 (txy^2 + tyz^2 + tzx^2))`.
* Strain energy `1/2 sum_e u_e^T K_e u_e`.

### Verification (tests in `crates/sf-fem/tests/`)

| Test | Result |
|---|---|
| Patch test, distorted unit cube, linear displacement on the boundary | T4 and T10 reproduce the field and the constant stress to `1e-9`. |
| Bar 100 x 10 x 10 pulled by 1000 N, symmetry supports | `sigma = F/A`, elongation `F L / (E A)` and the sideways contraction exact for T4 and T10; reactions `-F`; energy `F delta / 2`. |
| Cantilever 200 x 20 x 10 steel, 100 N on the end face, clamped face fixed in x, y, z | Timoshenko `delta = F L^3 / (3 E I) + F L / (kappa G A)`, `kappa = 5/6`: 0.191962 mm. T10, boxes 10x2x1 / 20x4x2 / 40x8x4: tip -1.56 % / -0.81 % / -0.56 %; `sigma_xx` at mid-span top edge against `M c / I = 15 MPa`: +1.52 % / +0.42 % / +0.11 %. Asserted: falling errors, within 1 % and 3 % on the finest. |
| Same cantilever, T4 on 20x4x2 | 0.1294 mm, 67 % of Timoshenko (T10 on the same mesh 99.2 %): **locking**. |
| Stress at the clamp | Top edge: 32.0 / 32.7 / 35.1 MPa against `6 F L / (b h^2) = 30 MPa`: it grows with refinement. The clamp also stops the sideways contraction, so the stress there is singular and is not compared to a tolerance. |
| Plate 200 x 100 x 1 with a hole d = 10 (d/W = 0.1), quarter model with symmetry, structured T10 with the hole's midside nodes on the circle | Peterson/Heywood series referred to the net section, `Kt_net = 3.0 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3 = 2.7211`. Measured `sigma_xx` at the top of the hole divided by `sigma_nom,net`: 2.7398 / 2.7354 / 2.7335 (+0.69 / +0.52 / +0.45 %) for 4/8/16 divisions per 45 degrees. Asserted: falling error, within 5 %. |
| Equilibrium and energy (block under gravity, a point force and a pressure) | Reactions balance the loads; `f . u / 2` equals the strain energy to `1e-9`, T4 and T10. |
| Body not held | Six free motions with no support; three (translation along Y and Z, rotation about X) with only x held on one end; two separate pieces are checked one by one. |

### Limits

* **Linear tetrahedra (T4) lock in bending:** they are far too stiff (67 % of the deflection on
  a mesh where T10 gives 99 %). Use T10 for anything that bends; T4 is for tension, compression
  and checks.
* Straight-sided elements are assumed for loads (traction weights) and `TetMesh::volume`; the
  stiffness and stress handle curved T10 (midside nodes moved onto a surface).
* Linear elasticity only: small displacements, one isotropic material, no contact, no plastic
  flow, no temperature, no dynamics.
* The grid mesher's boundary is a staircase of box faces: good for beams and blocks, not for
  stress at holes and fillets (that needs a surface-following mesher, F17.4).
* Stress at sharp re-entrant corners and at fully clamped faces is singular: it grows with
  refinement and has no converged value.
* Nodal stress is a plain average of the elements around the node.
* The solver is a direct sparse Cholesky: memory grows quickly with the mesh (tens of
  thousands of T10 nodes are fine, millions are not).

## Netgen meshes through sf-fem (F17.4)

Question: is Netgen's tetrahedral mesh (second order, `spikes/netgen/mesh_stl`) good enough for
the stress analysis, and which quality gate and re-meshing rules does it need? Full tables, method
and reproduction: `spikes/netgen/FEM-RESULT.md`. Tests: `crates/sf-fem/tests/netgen.rs` (default
tests on three committed Netgen meshes in `crates/sf-fem/tests/data/`, 264 KB: **Netgen mesh,
indicative accuracy**; the ignored `netgen_experiments` prints all the tables and skips when
Netgen or the meshes are missing).

**Answer: go with conditions.** With second-order elements and local refinement at small radii
the stress concentration at a hole is within 0.2 to 1.3 % of a converged structured mesh, and a
cantilever within 0.8 % (deflection) and 0.01 % (bending stress). The accuracy is set by the
element size at the stress raiser; the few flat elements Netgen leaves (6 to 10 degrees, at most 3
per mesh) were all far from the peak and did not change the result.

### References for the plate

Peterson/Heywood, central hole in a strip in tension, plane stress, referred to the **net
section**: `Kt_net = 3.0 - 3.14 (d/W) + 3.667 (d/W)^2 - 1.527 (d/W)^3` with
`sigma_nom = F / ((W - d) t)`: 2.2330 at d/W = 0.4 (plate 100 x 50 x 5, hole 20), 2.7211 at
d/W = 0.1 (200 x 100 x 5, hole 10). Second reference: sf-fem's structured quarter model of the
same plate (polar blocks, hole nodes on the circle), converged to 0.01 %: 2.2527 (+0.88 % over the
formula) and 2.7377 (+0.61 %). The Netgen numbers are compared with the structured value.

Kt is the nodal `sigma_xx` of the hole-wall nodes within 20 degrees of the net section, through the
whole thickness, fitted by `a + c phi^2` and divided by `sigma_nom` (a thickness average, like the
2D formula). The largest nodal value on the wall (the colour map's peak, the 3D maximum through the
thickness) is 1.5 to 3 % higher; the largest integration-point value is 1 to 3 % below the nodal
peak, because integration points lie inside the elements. Nodal values are the elements' own
values at the node, averaged; at a free-surface peak the elements all lie on one side, so the
average does not smooth the peak away, but it mixes elements of different size and shape: the peak
is noisier (about 0.5 %) than the fit (about 0.1 %).

Tension is applied on both ends; a 3-2-1 support (one node fixed in x, y, z, one in y, z, one in y)
only stops rigid motion and carries no force. No symmetry is used on the Netgen meshes.

### Results (T10, Netgen midside nodes as meshed)

| case | element size at the hole / r | tets | Kt | vs structured | vs formula | smallest dihedral (deg) | verdict |
|---|---|---|---|---|---|---|---|
| cantilever, maxh 10 / 5 / 2.5 | - | 264 / 1824 / 14051 | tip -0.81 / -0.58 / -0.49 %, `sigma` at L/2 -0.00 / -0.01 / +0.00 % (Timoshenko, `M c / I`) | | | 29.0 / 30.9 / 25.9 | Good |
| d/W 0.4, maxh 10 | 1.0 | 349 | 1.9659 | -12.73 % | -11.96 % | 20.8 | Good |
| d/W 0.4, maxh 5 | 0.5 | 1296 | 2.1744 | -3.48 % | -2.63 % | 7.5 | Warn |
| d/W 0.4, maxh 2.5 | 0.25 | 6373 | 2.2237 | -1.29 % | -0.42 % | 13.5 | Good |
| d/W 0.4, maxh 10, hole box 1.5 | 0.15 | 2801 | 2.2338 | -0.84 % | +0.04 % | 7.4 | Warn |
| d/W 0.4, maxh 5, hole box 1 | 0.1 | 9891 | 2.2427 | -0.45 % | +0.43 % | 6.5 | Warn |
| d/W 0.4, maxh 5, hole box 0.5 | 0.05 | 72202 | 2.2481 | -0.21 % | +0.68 % | 17.1 | Good |
| d/W 0.4, given surface (of box 0.5), maxh 5 | 0.05 | 15842 | 2.2496 | -0.14 % | +0.75 % | 15.8 | Good |
| d/W 0.1, maxh 10 | (2.0) | 1488 | 2.4704 | -9.76 % | -9.21 % | 6.2 | Warn |
| d/W 0.1, maxh 10, hole box 1 | 0.2 | 5395 | 2.7087 | -1.06 % | -0.46 % | 9.7 | Warn |
| d/W 0.1, maxh 10, hole box 0.5 | 0.1 | 30308 | 2.7295 | -0.30 % | +0.31 % | 14.8 | Good |
| d/W 0.1, given surface (of box 0.5), maxh 10 | 0.1 | 13425 | 2.7312 | -0.24 % | +0.37 % | 14.8 | Good |

* **Size, not shape.** The error follows the element size at the hole (r/2: -3.5 %, r/4: -1.3 %,
  r/5: -1.1 %, r/10: -0.3 to -0.45 %), and meshes with a 6.5 degree element are as accurate as
  clean ones of the same size. The worst elements sat near the outer edges and ends, at least two
  hole radii away. No element below 5 degrees or a radius ratio of 0.12 appeared in STL mode.
* **Curved midside nodes** (Netgen moves them onto the STL) matter on a coarse hole: straight
  ones lose another 2.2 % (d/W 0.4, maxh 5) or 6.8 % (d/W 0.1, maxh 10). With the hole at r/4 or
  finer the difference is below 0.2 %. Moving the hole nodes from the 96-gon STL onto the exact
  circle changed Kt by at most 0.13 %: with a 3.75 degree tessellation no projection onto the B-rep
  is needed.
* **Valid curved elements.** Every Jacobian was positive at the integration points and nodes; the
  smallest Jacobian ratio was 0.57 (coarse hole), typically 0.79 to 0.86.
* **Given-surface mode** with a good graded surface reaches the same accuracy with 2 to 5 times
  fewer elements (only the surface is refined) and keeps the hole exact.
* **Time and memory** (release, one thread): 9.9 k tets 0.45 s, 30 k tets 5.7 s, 72 k tets (102 k
  nodes, 307 k unknowns) 17 to 19 s; the whole experiment peaked at 4.8 GB resident (the largest
  case's factor; about 40 to 50 kB per T10 node at that size, one measurement).

### Quality gate (`quality::QualityLimits::default`)

* **Reject**: a Jacobian not positive at an integration point or a node (folded or inverted).
* **Poor**: smallest dihedral below 5 degrees, radius ratio below 0.05 or Jacobian ratio below 0.1.
* **Warn**: below 10 degrees, 0.1 or 0.3.
* Verdict of the mesh: the worst element's. The message names the count and the location of the
  worst element, for example "The mesh has 3 flat elements (smallest angle between faces below 10
  degrees or radius ratio below 0.1); the worst (6.5 degrees, ratio 0.123) is near (21.11, -22.92,
  2.50). Check that this is not where the stress is highest."
* Why: elements of 6 to 10 degrees were harmless away from the peak (warn and say where); none
  below 5 degrees appeared in STL mode, so one that does is a sign of a bad surface or a tight
  spot and worth a re-mesh; curved elements never went below a Jacobian ratio of 0.57.

### Rules for wiring Netgen into `analysis.check` (conditions)

1. Second order always (`Ng_STL_Generate_SecondOrder`), loaded with `sf_fem::netgen`.
2. Global `maxh = min(bounding-box diagonal / 20, smallest wall thickness)`; every cylindrical,
   conical or toroidal face of radius `r` gets `r / 5` locally (`Ng_RestrictMeshSizeBox` around it
   after `Ng_STL_MakeEdges`; `r / 10` for about 0.5 %); faces with loads or supports `maxh / 2`
   (not tested); STL tessellation 3.75 degrees or finer.
3. After meshing: `Ng_GetNE > 0`, volume within 1 % of the B-rep volume, `quality::check`.
   Reject: re-mesh once with `maxh / 2`, then refuse with the message. Poor: re-mesh with a point
   refinement (half size) at the worst element, at most twice, then solve and show the message.
   Warn: solve, show the message; re-mesh locally if the worst element is within two element
   sizes of the highest stress.
4. Cap about 100 k nodes (about 3 GB, 7 s of solving here, measured: see "Memory and time by node limit"); refuse above with a message to use a coarser
   size; solve off the GUI thread.
5. Show nodal von Mises with the "indicative" note; a two-mesh check of the peak (halve the size
   there, report the change) is recommended (not built).

Not verified: loads on curved faces, fillets and grooves, re-entrant corners, several bodies, the
re-mesh loop itself, the support rule, Netgen's optimiser settings, other Netgen versions.

## Netgen runtime (F17.5 phase A)

Netgen is used as an **optional, replaceable shared library**, opened while the program runs.
Nothing in Norse ParaCAD links to it when it is built; without it the program starts, works, and the
mesher reports `mesher not available`. `analysis.check` uses it since phase B (last section).

### Pieces

* `crates/sf-netgen/cpp/shim.cpp`: our C shim (MIT), built by `tools/netgen.sh` into
  `third_party/netgen/install/lib/librf_netgen.so` next to `libnglib.so` and `libngcore.so` (RUNPATH
  `$ORIGIN`). Plain C functions with an interface version (`rf_ng_abi`, now 3), `rf_ng_version`
  (Netgen's run-time version), `rf_ng_built_against`, `rf_ng_mesh`,
  `rf_ng_result_nodes/tets/surface_triangles/free`, `rf_ng_last_error`, and since interface 2
  `rf_ng_progress` (the step the meshing is in and Netgen's own percent) and `rf_ng_cancel` (sets
  Netgen's stop flag; the meshing ends at Netgen's next check with code 9, cancelled). Interface 3
  adds Netgen's own refinement and optimisation to the options (`sf_netgen::NetgenTuning`, zero
  for Netgen's default): `curvature_safety` (elements per radius of curvature; it sets
  `mparam.curvaturesafety` and turns on the triangle surface's curvature rule
  `STLParameters::resthsurfcurv`, off by default: measured on the housing at 11 mm without our
  rules, 0 gives 32 881 nodes and 2 gives 223 469; `mparam.curvaturesafety` alone changes nothing
  for a triangle surface), `chart_distance` and `line_length` (`resthchartdistfac`,
  `resthlinelengthfac`; below zero off; the STL parameters are one global object in the
  library, put back to their defaults at the start of every meshing), and the optimisation
  passes `opt_steps_3d`/`opt_steps_2d`. `MeshOptions::new` asks for 6 volume optimisation passes
  instead of 3 (fewer flat elements on the housing for about 10 % more time); the rest is
  Netgen's default. Inside: the
  surface goes in with `Ng_STL_NewGeometry` + `Ng_STL_AddTriangle` (never `Ng_STL_LoadGeometry`),
  refinement boxes and points after `Ng_STL_MakeEdges`, second order with
  `Ng_STL_Generate_SecondOrder`. A process-wide mutex (Netgen's parameters and STL reader are
  globals), stdout and stderr pointed at `/dev/null` during the call and restored (both C and C++
  buffers flushed on the way in and out), every C++ exception caught and returned as a code and a
  message, and the counts checked (no surface triangles, or no tetrahedra after "success", are
  errors). `Ng_Init`/`Ng_Exit` are empty functions in this release; they are called around each
  meshing. The STL geometry, which nglib cannot delete, is deleted through its own type after the
  mesh.
* Refinement boxes are sampled by the shim itself with points at most `h` apart and both ends
  included: Netgen's own `Ng_RestrictMeshSizeBox` loops `x < max`, so a flat box (a plane face)
  did nothing. At most 2 million samples per box (checked in Rust and in the shim).
* `crates/sf-netgen` (Rust): `Mesher::load()` searches, in order, `NORSE_PARACAD_NETGEN_DIR`,
  `<exe dir>/../lib`, `<exe dir>/lib`, `third_party/netgen/install/lib` under the program's folder
  and up to four folders above it, and the workspace this crate was built in. It checks the
  interface version. The only `unsafe` code is in `src/ffi.rs` (the guard
  `sf-guards/tests/no_unsafe.rs` admits that one file). The library is never unloaded.
* Packaging: `tools/appdir.sh` builds the libraries if they are missing, copies the three files
  (stripped) into `usr/lib`, the LGPL-2.1 text to `usr/share/licenses/netgen/LICENSE` and a
  `NOTICE.txt` (tag, commit, build script, "separate files that can be replaced");
  `tools/appdir-netgen-check.sh` (called by `appdir-check.sh`) checks the files, that `ldd` finds
  everything inside the folder, and the notice. The self-check (`norseparacad --selftest`) meshes a
  10 mm cube (volume 1000 within 0.5 %) and reports `"skipped": "mesher not available"` (green)
  without the library.

### Using it (for `analysis.check`)

```rust
let mesher = sf_netgen::Mesher::load()?;          // Err(NetgenError::Unavailable { tried, why })
let surface = sf_netgen::SurfaceMesh { verts, tris }.welded(1e-6 * diagonal);
let options = sf_netgen::size_rules(diagonal, thinnest_wall, &curved_faces, &load_faces);
let meshed = sf_netgen::mesh_with_quality(&mesher, &surface, &options, &QualityLimits::default())?;
// meshed.mesh: sf_fem::TetMesh (T10, our node order, positive), meshed.report, meshed.attempts,
// meshed.message, meshed.info (nodes, tets, seconds, flipped, surface_volume, mesh_volume)
```

* **Input**: one closed, manifold triangle surface per solid, counter-clockwise from outside
  (outward normals). Weld the points of a face-by-face tessellation first (`welded`). Checked
  before Netgen is called (`SurfaceError`: `Empty`, `NotFinite`, `BadIndex`, `Degenerate`,
  `OpenEdges`, `NonManifold`, `Inconsistent`, `ZeroVolume`); a surface with every normal inwards
  (negative volume) is turned round and `MeshInfo::flipped` says so. Several separate shells in
  one surface are not tested.
* **Errors** (`NetgenError`): `Unavailable` (show "mesher not available"), `Surface`,
  `BadOptions`, `TooLarge { nodes, limit, estimated }` (estimated: refused before meshing because
  the rough estimate is 10 times the cap; otherwise the real count after meshing; default cap
  100 000 nodes), `Failed { kind, message }` (Netgen's own failures: `SurfaceRejected`,
  `EdgesFailed`, `SurfaceMeshFailed`, `VolumeMeshFailed`, `NoElements`, `Exception`, ...),
  `Convert`, `Refused { message, attempts }` (the quality loop gave up), `Cancelled` (never
  turned into a retry, a coarser mesh or a fallback).
* **Volume check**: compare the solid's volume with `MeshInfo::mesh_volume`, the volume of the
  curved T10 elements. The corner volume (`TetMesh::volume`) cuts the chords of Netgen's own
  (coarser) surface mesh: on a sphere of radius 10 from 1280 triangles at maxh 2, corners -1.9 %,
  curved T10 -0.005 % against the polyhedron.
* **Size rules** (`size_rules`): `maxh = min(diagonal / 20, thinnest wall)`; each curved face of
  radius `r`: a box (its bounding box grown by `r`) with size `r / 5`; each face with a load or
  support: its bounding box grown by `maxh / 2`, size `maxh / 2`. A box too fine for its size is
  refused by `MeshOptions::validate` (`BadOptions`).
* **Quality loop** (`mesh_with_quality`, `sf_fem::quality::check`): Reject (inverted) -> once
  more with `maxh / 2`, then refused (or the last Poor mesh, if there was one); Poor (very flat)
  -> a refinement point at the worst element's centre with half its mean edge length, at most
  twice, then accepted with the message; Warn or Good -> accepted. `attempts` logs each meshing
  (why, maxh, points, verdict, counts, time, message) for the window.
* **Threads and time**: meshing is serialised in the shim (two threads both succeed, one after
  the other); call it off the GUI thread. While it runs, the process's stdout and stderr go to
  `/dev/null` (other threads' output in that moment is lost). Measured here (Netgen release, one
  run each): 10 mm cube maxh 2.5: 293 T10 elements, 0.014 s; sphere r 10 at maxh 2: 1804
  elements, 0.15 s; 40 x 20 x 10 box with a 1 mm box: 11 051 elements. The spike
  (`spikes/netgen/RESULT.md`) meshed 97 k elements in 2.7 s; solving such a mesh takes much
  longer.
* **Progress and cancel** (`Mesher::mesh_with(surface, options, &dyn sf_fem::Control)`, and
  `mesh_with_quality_with` / `mesh_within_cap_with`): a watcher thread polls the shim every 50 ms,
  reports the step ("Meshing the surface", "Meshing the volume", "Meshing: second-order nodes", ...)
  with Netgen's percent, and passes a cancel on as `rf_ng_cancel`. The watcher is joined before the
  call returns. Netgen's stop flag is process-wide, so meshings are also serialised on the Rust
  side: a cancel stops only its own meshing, and the next meshing starts with the flag cleared.

### Tests (`crates/sf-netgen/tests/`)

`rules.rs` (27, no Netgen): surface checks and fixes, welding, size rule formulas, option checks,
box sample counts, node estimate, search order, ABI check, missing or bad library, and every
branch of the quality loop with a fake mesher. `netgen.rs` (17, skip with `SKIPPED` when the
library is missing; `SF_NETGEN_REQUIRE=1` makes that a failure): cube (exact volume, all T10
Jacobians positive), sphere (curved volume within 1 % of the polyhedron), refinement box (near
62 -> 8937 elements, far 82 -> 72), flat box on a face, refinement point, inward surface turned,
open and empty surfaces refused, node cap exact and estimated, 20 repeated meshings identical,
two threads at once, stdout and stderr clean (a child process prints markers around the call),
a long meshing (60 mm cube at 1.2) cancelled in its surface stage and in its volume stage (ends
0.004 to 0.6 s after the cancel, and the next meshing is whole),
the libraries are found as separate files next to the shim (a copy of the shim alone is
`Unavailable` naming `libngcore`/`libnglib`, with copies of the two libraries it meshes), the
quality loop on the real mesher, and the self-check.

Not verified: other platforms (Windows, macOS: the shim uses `dup`/`dup2` and `/dev/null`), a
different Netgen version behind the same shim (the interface version only guards our shim;
`Mesher::built_against` against `netgen_version` shows a mismatch, nothing refuses it), crashes
inside Netgen (a segmentation fault cannot be caught; only C++ exceptions are), several shells or
internal voids, the quality loop's point refinement on a real Poor mesh (no Poor mesh came out of
the test shapes).

## Finite element check (F17.5 phase B)

`analysis.check` with `method: "fem"` (or `auto` on a body that is not slender) runs a linear
static finite element analysis of the body and answers with the same fields as the beam check
(`status`, `min_safety`, `weakest`, `regions`, `warnings`, `report`, `overlay`, `disclaimer`)
plus `fem` and `max_deflection`. Code: `crates/sf-analysis/src/fem.rs`. **Indicative, not a
certification.**

### Which method

| `method` | What runs |
|---|---|
| `beam` | The beam check (above). |
| `fem` | The finite element analysis; refused with `mesher_unavailable` when the mesher library is not there. |
| `auto` (default, not stored) | The beam check for a slender body (length more than 4 times its section, the beam check's own test); for any other body the finite element analysis when the mesher is there, else the beam check with a warning that says why. |

When `auto` takes the finite element analysis, the answer is the beam check's answer (its `beam`,
its options and its thin walls) with the finite element results over it; the beam check's
warnings come first, marked "Beam check (for comparison)". A slender bar is therefore checked
exactly as before F17.5. `analysis.check` and `analysis.report` take `method` for one run;
`analysis.set_options` stores it (and `mesh_size`).

### No reliable value

`auto` on a body that is not slender needs the finite element analysis. When that cannot be made
(no mesher, a mesh over the cap, a refused mesh, a body that is not held), the beam check is not
a stand-in: its numbers for a block are rough to the point of meaning nothing (a stress of 0.0 MPa
and a safety factor of 7993 were seen). The answer keeps the beam data under `beam` and a warning
that says why the finite element analysis failed (with the hint), but has `reliable: false`,
`status: "no_reliable_value"`, `message` ("No reliable value: the body is not slender and the
finite element analysis could not be made"), `min_safety: null`, `weakest.location: null`,
`max_deflection: {mm: null, location: null}`, no `overlay` and no stress or deflection line in
`report`. The window shows only that sentence (no numbers, no colour map, no markers); the text
report has a Results section with the sentence, the picture has it in place of the numbers. A
slender body, an explicit `method: "beam"` and a finite element answer are unchanged
(`reliable` is true for the finite element answer and equals "slender" for the beam answer).

### How it is made

1. **Surface.** The kernel's triangles of the body, face by face, welded (`SurfaceMesh::welded`,
   1e-6 of the diagonal) into one closed surface.
2. **Sizes** (`sf_netgen::global_size`, `sf_netgen::surface_rules_with`, `sf_netgen::add_wall_rules`):
   `maxh = min(diagonal / 20, thinnest wall)`. The wall thickness is measured by
   `sf_netgen::wall_thickness`: the surface is cut into pieces of about equal area (about 40 000
   in all, at least one per triangle, so a body of any number of triangles is measured), a ray
   goes from each piece's centre straight into the body, and the first face it leaves through
   (not at a grazing angle, cosine at least 0.5) gives the thickness; a tree of boxes keeps each
   ray to the triangles near it, and everything is in a fixed order (the same surface always
   gives the same answer). The thinnest wall is the smallest thickness that holds, within 25 %,
   over an area of at least its square (a single short ray near an edge is not a wall). Every
   piece whose wall `t` gives `t / 3.25 < maxh` is refined at that size (never below
   `maxh / 10`), and so is its copy moved to the middle of the wall, so the size inside the wall
   does not grow with the grading away from both faces (`WALL_DIVISOR` 2.5 elements across,
   times `NETGEN_SIZE_FACTOR` 1.3: Netgen's elements came out 1.2 to 1.6 times the size asked
   for in the housing's ribs); the pieces are grouped by size in steps of 1.1, one refinement
   surface per group. Curved faces (cylinder, cone, sphere, torus) of radius `r`: a hollow one
   (its centre of curvature outside the body by its own triangles' normals: a hole, a fillet in
   a corner; `fem::is_hollow`) gets `max(r / 5, maxh / 10)`, a rounded one (a round on an outer
   edge, the outside of a cylinder) `max(r / 2, maxh / 10)` (`fem::ROUNDED_PER_RADIUS`, two
   elements per radius as Netgen's own curvature rule; `r / 5` on every curved face took most
   of the node budget on the housing: 211 000 nodes at 8 mm, against 184 000 with `r / 2` on
   the rounded ones and 95 000 with `r / 2` on all); none when that is `maxh` or more; faces
   with a support or a
   load `maxh / 2`. `mesh_size` replaces the global size (the curved and load rules follow it;
   no wall rule). With the automatic sizes the walls come first (`fem::HOLLOW_STEPS`): the rules
   with the walls are meshed once each (no coarsening) with the hollow faces at `r / 5`, then
   `r / 3`, then `r / 2` (a try whose estimate is above 1.5 times the cap is skipped without
   meshing), and the first that fits is used (a warning names the coarser holes and fillets);
   when none fits (the plate with a hole of the F17.4 test: the whole plate is a 5 mm wall,
   339 000 nodes wanted), the body is meshed as before the wall rule (hollow faces `r / 5`, with
   the coarsening below) and the answer says so; the elements across the thinnest wall are then
   warned about. `fem.walls_refined` and `fem.hollow_per_radius` say which was used. After meshing, `sf_netgen::elements_across` puts 99 points of a line across
   the thinnest wall in the elements that hold them; the wall's thickness over the mean corner
   edge of those elements is `fem.thinnest_wall.elements_across` (with `element_size_mm`,
   `elements_on_line`, the line's ends and middle), and below 2 the quality verdict is at least
   Warn and the message says where (the elements a line passes through are not a count of the
   elements across: a line through one layer of flat elements of a 1 mm plate passed through
   three). The local sizes are set **on the faces
   themselves** (`RefineSurface`: the face's triangles are sampled at most `h` apart when the
   mesh is made, one sample per cube of `h / 2`), not in the faces' bounding boxes: a round of
   2 mm on the rim of a 150 mm flange made a box of more than 2 000 000 samples at `r / 5`, and
   every size failed. The node estimate before meshing (`sf_netgen::estimate_nodes_for`) counts
   these refinements: the size field `h + 0.3 * distance` (the grading) up to `maxh` around each
   face, `1.5 * 6 sqrt 2` nodes per cube of the local size, each layer cut to the body's volume.
   It falls whenever a size grows, and measured 0.6 to 1.3 times Netgen's count (beam 0.86 to
   1.26, plate with a hole 0.85, cylinder with a hole 1.10 to 1.21, a block refined on one face
   1.23, the bearing housing 0.59 at 20 mm and 0.84 at 12 mm, where Netgen refines small rounds
   and the rib junctions on its own as well). A request above 3 times the cap by the estimate
   is refused before meshing.
3. **Mesh** with the quality loop (`mesh_with_quality`, `QualityLimits::default()`), at most
   the node limit (100 000, or the setup's `node_limit`, up to 300 000). The quality message is a warning when the verdict is not Good. Curved
   elements that come out inverted or nearly folded (Jacobian ratio at most
   `poor_jacobian_ratio`, 0.1) with good corners are first made straight-sided
   (`sf_fem::quality::straighten_distorted`: the midside nodes back on the straight edges,
   repeated for the elements that share them) and checked again; the count is in the message,
   in `fem.straightened_elements` and per attempt. Netgen's midside nodes on a tight curve
   (a 16 mm element on a 2 mm round) fold such elements; before, the loop halved the element
   size, which on a part with small rounds went over the node cap and attributed the count of
   the halved mesh to the size given. `fem.quality.min_jacobian_ratio` is the smallest
   Jacobian ratio of the mesh used (positive: no element inverted).
   **Coarsening to the cap** (`sf_netgen::mesh_within_cap`): when the automatic size rule would
   give more nodes than the cap (counted after a meshing, or estimated before it), every size of
   the rule (global, curved-face and load boxes, refinement points) is multiplied by the cube
   root of the excess over 80 % of the cap (at least 1.1, with 3 % to spare) and the part is
   meshed again, at most 6 times. The answer then has a warning ("The element size is X mm,
   coarser than the size rule wanted (Y mm): that mesh would have had about N nodes ..."), and
   `fem.coarsened` (`wanted_maxh_mm`, `wanted_nodes`, `factor`, `tries`). The global size may not
   grow past twice the thinnest wall or a quarter of the diagonal; if it would, the command is
   refused with `mesh_too_large` and says that even the coarsest size that still resolves the
   thinnest wall gives too many nodes. A size the person gave (`mesh_size`, the window's
   "Element size (mm)" field) is never changed: too many nodes is refused at once, naming the
   size they gave. (Example from a real-window test: a 100 mm cylinder with a hole wanted
   294 133 nodes; it is now meshed at about 80 000.) Tests lower the cap per session with
   `fem::NodeCap`.
4. **Volume check:** the curved T10 volume (`MeshInfo::mesh_volume`) against the solid's
   (`Shape::properties`); more than 1 % apart is refused (`mesh_volume`).
5. **Faces.** Each boundary face of the mesh goes to the face of the body it lies on: the nearest
   face whose triangles its centroid is within `0.25 maxh` of and that faces the same way
   (normals within cos 0.7). Every face of the body competes, so a load pad 1 mm above a parallel
   face does not take that face's elements. The covered area is given per support and load
   (`fem.faces`); more than 2 % off the face's area is a warning.
6. **Supports.** `fixed`: the three displacements of every node of the face are held. `pinned`
   (held, free to turn): on a flat face square to X, Y or Z the two components in the face's
   plane are held and the one along its normal is free, except at the node nearest the face's
   middle (for the first pinned face), which stops the body sliding along the normal; a pinned
   face that is curved or tilted is held fixed, with a warning. `two_supports` is a beam-check
   option: in the finite element analysis two fixed faces are simply clamped.
7. **Loads.** A force on a face is an even traction `F / A` over it (the beam check puts it at
   the face's centroid: on a long face the two give different deflections, the same moment at
   the support); a pressure pushes square into the face; a couple on a face is spread over its
   nodes by their area shares, `f_i = w_i (omega x r_i)` with
   `sum w_i (|r_i|^2 I - r_i r_i^T) omega = M` (no net force); a force or a couple at a point acts
   on the nearest node (a warning: the stress there is not meaningful); gravity is the weight of
   each element (`density x 1e-6 kg/mm3 x g`).
8. **Solve** (`sf_fem::Problem::solve`). A body that can still move gives `not_held` naming the
   free motions ("rotation about Y").
9. **Results.** Von Mises stress at the nodes (each element's value at the node, averaged), the
   safety factor `strength / sigma_v` at each node, the smallest (`min_safety`, status as for the
   beam check) and where (`weakest`, kind `von_mises`), the largest displacement and where
   (`max_deflection`), and in `fem`: nodes, elements, element size, the rule, the mesher and its
   version, times, quality (with every meshing attempt), volumes, the faces, the largest von
   Mises stress and where, the largest away from the held faces (more than one element size from
   them) and where, the largest displacement, the summed loads and reactions, the strain energy and
   the residual. When the highest stress lies at a held face, a warning says that it is singular
   (it grows as the mesh gets finer) and gives the highest one away from the held faces.
10. **Colour map** (`overlay`): the mesh's surface, each 6-node boundary face cut into 4 triangles
    at its midside nodes, wound outwards, the safety factor at every node.

Errors in plain words: `mesher_unavailable` ("The finite element analysis needs the mesher, which
is not available here (mesher not available: ...)", hint: the beam check, or the library next
to the program), `mesh_too_large`, `mesh_volume`, `bad_surface`, `mesh_refused`, `mesh_failed`,
`bad_mesh_options`, `face_not_meshed`, `not_held`, `fem_failed`. The session can be told where to
look for the mesher (`fem::MesherPlaces`; the tests use an empty folder for "not there").

The check runs on the session's thread: the window goes on drawing while the part is meshed and
solved, and other commands wait for it, except `session.progress` and `session.cancel` (below).
The node cap keeps a run to about 20 s and 5 GB in a release build.

### Progress, cancel and speed (wave 2B)

**Progress.** `analysis.check` and `analysis.report` put a job on the session's job board (shared
outside the session's thread) with the stage, the stage's share and the whole run's share (it never
goes back) and the seconds so far. Stages: "Preparing the surface", Netgen's steps ("Meshing:
reading the surface", "Meshing the surface", "Meshing the volume", "Meshing: second-order nodes",
...), "Checking the mesh quality", "Putting the supports and loads on the mesh", "Element
stiffness", "Assembling the stiffness", "Factorising", "Solving", "Stresses", "Gathering the
results" (the window shows "Waiting for the session" until the session takes the check up).
`session.progress` lists the jobs (`jobs: [{id, command, origin, stage, stage_fraction, fraction,
seconds, cancel_requested}]`). The window shows a bar ("Meshing the volume: 24 % (4 s)"). Over MCP a
request with a `progressToken` gets `notifications/progress` every 250 ms (progress = the share in
percent, the message = the stage). `sf-mcp` writes the protocol to a copy of standard output
taken at start: the mesher points the process's standard output at `/dev/null` while it meshes,
and answers and notifications sent in that moment were lost before (a `session_cancel` answer
could vanish).

**Cancel.** `session.cancel {job?}` (without `job`: every job of the caller) asks the job to stop;
a caller may cancel only its own jobs (`not_your_job`), the window may cancel any. A client that
cancels its MCP request (`notifications/cancelled`) cancels its jobs. The run stops at the next
safe point: between steps, in the mesher (Netgen's stop flag), every 256 elements in the element
loop, every 4096 in the assembly, before and after the factorisation, before the stresses, and in
the report before any file is written. It answers `{code: "cancelled", message: "Cancelled.",
hint: "Nothing was changed: ..."}`: the part, its setup and the files are as they were, the mesh
and the matrices are dropped, no thread is left. `auto` never falls back to the beam check after a
cancel. The window's Cancel button (and a cancel pressed before the session has started the check)
does this and then says "Cancelled."; closing the session cancels a running check instead of
waiting for it. Measured on a block 100 x 50 x 50 at 4 mm: the answer came 0.005 to 0.05 s after a
cancel in the meshing, the element loop or the report; in the Netgen volume stage up to 0.6 s.
**The factorisation itself cannot be stopped part way** (faer has no hook): a cancel there takes
effect when it ends (up to about 4 s on that block in release, longer near the node cap).

**Speed.** The element stiffnesses, the nodal stresses and the strain energy run on up to 4
threads (`sf_fem::MAX_THREADS`, from 2000 elements); each element's numbers are computed as before
and summed in element order, so the results do not depend on the thread count. The factorisation
uses minimum degree (AMD) or a geometric nested dissection (`Ordering`); `Auto` takes minimum
degree for fewer than 3000 unknowns or a thin part (smallest side of its box under 0.1 of the
largest, `THIN`) and otherwise computes both orderings and keeps the one with the smaller factor.
The answer's `fem.times` has `surface_s, mesh_s, setup_s, elements_s, assembly_s,
factorisation_s, ordering_s, ordering, factor_entries, substitution_s, check_s, stresses_s,
results_s, threads, unknowns, stiffness_entries`. Debug builds compile `sf-fem` at opt-level 2
(root `Cargo.toml`; the same floating point results).

Release times (`crates/sf-analysis/tests/fem_cancel.rs`, `benchmark_plate_times`, ignored; "before"
is one thread and minimum degree, the solve as it was; two runs each, a shared machine):

| Case | Before | After | Where the time goes (after) |
|---|---|---|---|
| Benchmark plate (29 879 nodes, 88 392 unknowns) | 1.88 / 1.89 s | 1.76 / 1.78 s | mesh 0.63, factorisation 0.77, assembly 0.16, elements 0.083 -> 0.022, stresses 0.034 -> 0.009 |
| Block 100 x 50 x 50 at 4 mm (48 807 nodes) | 5.86 / 5.82 s | 5.85 / 5.96 s | factorisation 4.0 to 4.4 (163 M factor entries); both orderings tried, minimum degree kept (+0.27 s) |
| Box 200 x 40 x 40, 64 x 14 x 12 T10 (93 k nodes, `sf-fem/tests/timing.rs`) | 35.3 s | 20.5 s | nested dissection: factor 574 M entries against 683 M (about 5.5 GB) |

So the gain on the benchmark is small (6 %): the factorisation is about 45 % of the plate and 70
to 95 % of solid parts, and it runs on one thread (faer's parallel Cholesky needs a further
dependency, not taken). The result is unchanged: `Kt_net` 2.7915, largest von Mises 27.914688744
MPa in both runs.

**Same numbers.** `crates/sf-fem/tests/golden.rs` keeps the results of the solver as it was before
these changes (hole plate, the Netgen plate, a cantilever with a given displacement: weighted sums
of the displacements, von Mises and reactions, the energy) and checks them to `1e-9` relative, for
each ordering with 1 and 4 threads, and a solid block's whole field with both orderings to `1e-9`
of its largest value. `the_benchmark_plate_gives_the_same_answer_with_any_ordering_and_thread_count`
does the same for `analysis.check` on the benchmark plate.

Tests: `sf-core/tests/host.rs` (a long command watched and stopped while the session is busy),
`sf-netgen/tests/netgen.rs` and `rules.rs` (cancel in each stage; a cancel is never a refusal or
a fallback), `sf-analysis/tests/fem_cancel.rs` (cancel in the meshing, the element loop and the
report; nothing changed or written; stages in order; `auto` does not fall back),
`sf-mcp/tests/analysis_progress.rs` (`session_cancel` answered while the check runs; a client's
`notifications/cancelled`), `sf-gui/tests/stress_cancel.rs` (the bar and Cancel with the mouse,
their tips with a real middle press, Cancel before the session starts) and `sf-gui/src/live.rs`
(closing the session stops a long check).

### Verification (`crates/sf-analysis/tests/fem.rs`, debug build, Netgen 6.2.2608)

| Case | Hand calculation | Finite elements |
|---|---|---|
| Cantilever 200 x 20 x 10, S235, 100 N on the end face, default rule (maxh 10, 970 nodes) | `F L^3 / (3 E I)` = 0.76190 mm; with shear (Timoshenko) 0.76339 mm | tip 0.75721 mm (-0.62 % / -0.81 %); `sigma` at mid-span top and bottom within 3 % of `6 F (L - x) / (b h^2)` (30 MPa); away from the clamp 56.2 MPa at x = 11.1 against 56.7 (-0.8 %); at the clamp 61.4 MPa (singular, warned) |
| Same, element size 10 / 5 / 2.5 (970 / 4933 / 28 947 nodes) | Timoshenko 0.76339 mm | tip -0.810 / -0.646 / -0.605 %; strain energy 37.833 / 37.896 / 37.911 N mm, rising as it must; `F delta / 2` = strain energy within 1 %; stress at the clamp 61.4 / 63.6 / 78.3 MPa (grows: singular) |
| Clamped at both ends, 400 N on a 2 x 20 x 1 pad in the middle, element size 5 | `F L^3 / (192 E I)` = 0.04762 mm, with shear 0.04910 mm; `sigma = F L / 8 c / I` = 30 MPa; `M(x) = F x / 2 - F L / 8` | 0.04840 mm (+1.6 % / -1.4 %); bottom at x = 75, 90, 110, 125 and top at x = 10, 25, 175, 190 within 3 % of `M(x) c / I`; under the load 28.40 MPa (-5.3 %: within one beam depth of the load the beam formula does not hold; asserted within 7 % and below 30) |
| Pinned at both ends, same load | `F L^3 / (48 E I)` + shear = 0.19196 mm; bottom at x = 75: 45 MPa | 0.19167 mm (-0.15 %); 45.06 MPa |
| Plate 200 x 100 x 5, hole 10 (d/W = 0.1), 4500 N, default rule (maxh 5, hole r / 5 = 1 mm, 29 879 nodes) | Peterson/Heywood `Kt_net` = 2.7211 (gross 3.02) | `Kt_net` 2.7915 (+2.6 %: the largest nodal value through the thickness is 1.5 to 3 % above the 2D formula, see F17.4); gross 3.10 |
| Couple 10 000 N mm on the end face | `M L^2 / (2 E I)` = 0.571 mm, `M c / I` = 30 MPa | within 2 %, no reaction force |
| Pressure 0.05 MPa on the top | `w L^4 / (8 E I)` = 0.571 mm | within 2 %; reaction 200 N |
| Gravity | reaction `rho g V`; `w L^4 / (8 E I)` | reaction exact; deflection within 3 % |

Also tested: coarsening to the cap with a fake mesher (`sf-netgen/tests/rules.rs`: the factor,
every size scaled, stepwise, the largest size, other errors not retried) and with Netgen on a
cylinder with a hole under a lowered cap, a given size refused with its name, `auto` giving no
reliable value (answer, text report, picture), numbers with significant digits (3: a deflection
of 0.0002 mm is `0.000200`, in the window, the marker, the PNG, the text report and the
commands' `report` lines), the Element size field and its tip, and the marker text staying inside
the view and left of the window when the point is near it. The method kept in the setup (undo, bad values), `auto` for a slender bar and for a
block, the order run > setup > auto, the plain message without the mesher (and `auto` falling back
with a warning), the node cap, the report, one pinned face alone (`not_held`, "rotation about"),
and pure functions (point-triangle distance, which face a mesh face lies on, the couple's forces,
the volume check). The window: `crates/sf-gui/tests/stress.rs`
(`finite_elements_are_chosen_with_the_mouse_and_the_largest_deflection_is_marked`); MCP:
`crates/sf-mcp/tests/analysis_tools.rs`. The tests that mesh skip with `SKIPPED` when the
mesher is missing; `SF_NETGEN_REQUIRE=1` makes that a failure.

### Memory and time by node limit

Measured, not estimated: the bearing housing of `crates/sf-analysis/tests/fem_housing.rs` (the
demonstration scene; steel, fixed flange underside, 50 kN on the hub top) checked with
`method: "fem"` in a release build, each case run twice (the two runs agree within 5 %).
Machine: AMD Ryzen 7 9850X3D (8 cores, 16 threads), 31 GB RAM, Linux; the solver used 4 threads;
another build ran on the machine at the same time (load 1.5 to 3 at the start of
most runs, 15 at the start of the last), so times are rough. Peak memory is `VmHWM` of the
process (it includes the model and the mesher).

| `node_limit` | Element size | Nodes (elements) | Unknowns | Peak memory | Mesh | Factorisation | Solve in all | Check in all |
|---|---|---|---|---|---|---|---|---|
| 100 000 (default) | automatic (8 mm) | 95 749 (56 373) | 274 000 | 2.8 GB | 10.3 s | 6.0 s | 6.8 s | 18.2 s and 18.3 s |
| 200 000 | 4.5 mm | 191 591 (118 389) | 547 000 | 7.6 GB | 9.6 s and 10.0 s | 32.1 s and 32.3 s | 34.2 s and 34.4 s | 46.2 s and 46.8 s |
| 300 000 | 2.75 mm | 268 564 (166 402) | 756 000 | 12.7 GB | 13.2 s and 13.1 s | 79.1 s and 77.2 s | 82.2 s and 80.4 s | 97.7 s and 95.8 s |
| 300 000 | 2.6 mm | 284 896 (176 352) | 798 000 | 15.3 GB | 14.6 s and 14.4 s | 109.9 s and 112.1 s | 113.3 s and 118.8 s | 131.3 s and 136.7 s |

* "Solve in all" is ordering, element loops, assembly, factorisation, substitution and the
  residual check; "Check in all" adds the surface, the mesh, the stresses and the results.
* The factorisation (a sparse direct solve) takes most of the time and its factor most of the
  memory: 0.23, 0.78 and 1.7 billion entries for the cases above. Memory and time grow faster than
  the node count (190 000 nodes is twice the nodes of the default, but 2.7 times the memory and
  5 times the solve).
* The node counts do not follow the element size smoothly: the wall rules refine thin walls
  and small rounds first, so the housing has 82 000 nodes at 14 mm and 143 000 at 10 mm. The
  automatic size under a limit of 300 000 gave 184 000 nodes (8 mm) in a first run (7.3 GB, 41 s).
* A limit of 300 000 cannot be filled by this housing: at 2.5 mm the mesh would have 389 700 nodes
  and the check refuses it with a message; 2.6 mm (285 000 nodes) was the finest size that meshed
  in these runs.
* Other parts differ (the factor grows with the part's thickest cross-section), so the figures
  are a guide, not a promise. The window and the check warn above the default limit.

### Limits of the finite element check

* Linear elastic, isotropic materials (one per body), small displacements; no contact (except
  between bodies checked together, F17.6), no plastic flow, no preload, no fatigue. Nodal stresses are averages; stress at a fully held face and at a sharp
  inside corner is singular (it has no converged value).
* Loads are spread with flat-face weights (a load on a curved face is not checked against a hand
  calculation). A pinned face must be flat and square to X, Y or Z. No sliding support.
* One body at a time, or all bodies together with a bonded or frictionless contact (F17.6, see
  "All bodies together"). No two-mesh check of the peak, no local re-mesh at the
  peak. Cancel waits for a factorisation that has started. `mesh_size` is the "Element size (mm)"
  field of the window (empty = automatic; a number from 0.1 to 1000 mm, taken when Enter is pressed
  or the field is left).
* Not checked: a session in the real window, memory in a release build (times: see "Progress,
  cancel and speed"), a pressurised cylinder.
