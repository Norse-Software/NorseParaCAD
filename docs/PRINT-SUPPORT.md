# Supports as real bodies (F16.4, F16.5, F16.6, F16.8, F16.10a to f)

Norse ParaCAD makes its own supports for the pre-slicer: real, closed meshes that are exported in the
3MF as objects with the role `support` and printed like any other object. The slicer's own
support can be left off. This file is the support part of [PRINT.md](PRINT.md); the code is in
`crates/sf-print/src/support/` (no GUI), the commands are `print.support_*` in the same registry
as the other `print.*` commands, so the window, agents and the MCP tools (`print_support_*`) do the
same thing.

## Kept as parameters, made when used

A support is **not stored as geometry**. The print recipe (`extra/print.json`, so undo, redo and
save carry it) keeps per support:

| Field | Meaning |
|---|---|
| `id` | its number (from 1) |
| `body` | the body it holds up |
| `type` | `shark_fin`, `thumbtack`, `mouse_ear`, `pillar`, `brim`, `comb`, `tunnel`, `sprue_ear` or `tree`, with its sizes (a tunnel block also its `removal`, a tree its `contacts`) |
| `anchor` | a point of the body **as modelled** where it meets the body (the middle of a fin's top, the point over a tip, the corner of an ear) |
| `gap` | the air between support and model, mm |
| `slot` | filament slot (the body's slot when left out) |
| `include` | printed and exported, or kept but left out |
| `suggested` | made by `print.support_suggest` and not changed since |

Because the place is a point of the body as modelled, a support moves and turns with the body
(`print.place`, `print.orient`), and its height and the contour of its top are found again
against the model every time it is used (`print.support_list`, `print.export`). When a parameter
of the model changes (a shelf goes up, gets shorter), the support follows: it gets taller, or is
reported as `no_model_above` and left out of the export with a warning.

A recipe without supports is written exactly as before (the field is left out), and an older
recipe reads with no supports.

## The gap rule

Every support under the model keeps at least `gap` of air from it, **measured in space**
(triangle to triangle on the meshes: corners against triangles, edges against edges, an edge
through a triangle is 0; plus a test that the support is not inside the model), not only
straight up. Each piece that reaches up (a fin's tine with the wall under it, a thumbtack, a
pillar) starts as high as the model's lowest downward face over it allows (`underside - gap`,
found exactly on the triangles' planes over the piece's area) and is lowered by halving the step
(48 steps) until it keeps the gap:

* under a **level** face the first height works: the top is exactly `underside - gap`;
* under a **sloping** face the top is lower, so that the nearest point of the piece is exactly
  `gap` from the face (straight up the air is then `gap / cos(slope)` or more).

The flat kinds (mouse ear, brim, and the feet of fins and thumbtacks) are checked against the
model seen from above within the layer up to their height plus the gap: no overlap of area, and
at least `gap` apart in the plane (a lower bound for the distance in space).

`print.support_list` gives per support `clearance_mm` (the shortest distance to the model,
measured on the final mesh, cut off at gap + 10 mm), `contacts` (the tops of the pieces that hold
the model up) and `air_under_model` (the model's lowest face straight over each contact, less
the contact's height).

## The kinds (the recommended numbers are the defaults)

**Shark fin** (`preslicer.md` 3.1). A thin upright wall (`thickness`, recommended 0.8 to 1.2 mm, default
1.0) along `along` (a direction of the body as modelled; `angle` on the plate when added) with an
elliptical foot (`foot_height` 0.4 to 0.6, default 0.5; `foot_width` 6 across, `foot_margin` 1.5
past each end). Its top is a row of **level tines** (`tine_height` 0.5, `tine_width` 0.5 to 1.0,
default 0.8, `tine_gap` 0.6 of air between them): never upright posts against a sloping face. Each
tine (with the stretch of wall under it, up to half-way across the air on each side) gets its
own height, so under a slope the tines step down with it (each one level). Tines that have no
model over them or no room are cut off; the longest run is kept (`trimmed`). If the foot would
touch the model it is made narrower and shorter (down to the wall plus 1 mm), else the fin is
`blocked`.

**Thumbtack** (3.2). A foot (`foot_diameter` 8 to 15, default 10; `foot_height` 0.5), a stem
(`stem_diameter` 2 to 3, default 2.5) and a cone (`tip_length` 2.0) to a tip (`tip_diameter` 0.5
to 0.8, default 0.6) that stops `gap` under the model (recommended: 0.15 to 0.20 below the point;
default gap 0.2, set 0.15 to 0.18 for her lower values). `count` > 1 makes a cluster on one foot
(the round hull of the stems grown by the foot's radius), `spacing` apart on a square grid round
the anchor (the middle first, then by distance and angle). Thumbtacks with nothing over them are
left out; a foot that would touch the model shrinks (down to the stem plus 0.5 mm).

**Mouse ear** (3.5, standard ear). A disc (`diameter` 10 to 15, default 12; `height` 0.20 to
0.32, default 0.24) round a corner of the outline that rests on the plate, without the corner's
inside: it touches the body's two walls (default gap 0, like a brim; with a gap, both edges are
moved out by it and the arc starts there). Clicking near a corner snaps to the nearest corner
within the ear's radius. If the walls next to the corner are shorter than the ear, the ear would
overlap the model and is `blocked`.

**Pillar** (F16.4). A round post (`diameter` 3) with a cone (`tip_length` 1.5) to a tip
(`tip_diameter` 1.0), from the plate or, when the model is under it (an upward face under the
overhang), from the model with the gap (`on_model: true`).

**Brim** (F16.4). A flat ring (`width` 5, `height` 0.2) round the convex hull of what the body
has within the brim's height plus the gap, `gap` (default 0) from it. With a gap the inner edge
has its corners on a circle a little larger than the gap, so no point of it comes nearer.

**Support comb** (`comb`, 3.4, F16.10c). For a wide arch, dome or round underside, where one
fin holds only a line. A block whose top follows the model over it, made of upright columns
(steps of `cell`, default 1 mm, along the lamellae): across, one row per lamella (`lamella`, recommended
0.8 to 1.0, default 0.9 thick) and one per air between (`lamella_gap`, recommended 0.6 to 1.0, default
0.8); as many lamellae as fit in `width` (default 20), along `length` (default 20) in the
direction `along` (`angle` on the plate when added). Each lamella column is as high as the model
allows with `gap` (0.2) over it and `side_gap` (recommended 0.3) beside it; the block between two
lamellae stops `depth` (recommended 3 to 5, default 4) under the lower of them (at least 1 mm over the
plate, never above the lamellae), so the top `depth` is split like the teeth of a comb. **Grip
holes** (`grip_width` 3 along the comb, `grip_height` 2, every `grip_spacing` 10, 0 for none) run
across every row through the block, their top 0.8 under its lowest top in their stretch (left out,
and said, where the block is lower than that plus 0.6 over the plate), so pliers can go in and
pull along the comb. Columns with nothing over them or no room are left out (`trimmed`).

**Tunnel / bridge block** (`tunnel`, 3.3, F16.10e). For a level bridge, a tunnel or a cut-out:
a block made of columns like the comb's (without the split), each `gap` (recommended 0.2) under the
model and `side_gap` (recommended 0.3) from it beside. It is **fitted to the walls** that stand on the
plate: from its place, each of its four sides goes out until a thin probe up to 1 mm over the
plate keeps `side_gap` from the model, at most to half its `length` and `width` (default 30
each). How it comes out after printing, `removal`:

* `plain`: the block.
* `labeled`: the word "Support" engraved 0.4 mm deep in its longer side (a 5 x 7 pixel font,
  41 columns; the pixel 0.8 mm, smaller to fit, at least 0.4; from 1 mm over the plate), and a
  screwdriver slot 4 mm wide, 1.2 high, 2 deep at the start of that side. The letters are drawn
  so that no two pixels meet only at a corner (a test checks it), so the engraved block stays one
  clean surface. Left out, and said, when the side is too short or the block too low.
* `crushable`: walls of `wall` (default 1.2) round a diamond-shaped channel through the block
  along its length, in steps of 0.4 mm across (each step's half height
  `(H/2 - wall)(1 - |v| / (W/2 - wall))` at its outer edge, so the steps stay inside the
  diamond), centred at half the lowest column `H`: squeezed flat with pliers, pulled out.
* `twistable`: a hexagonal column `hex` (default 8) across the flats under the place, its top
  found like a pillar's (the gap over it, `side_gap` beside it): the flats are the grip, a
  quarter turn breaks it off.

**Sprue mouse ear** (`sprue_ear`, 3.5 second kind, F16.10d). For a thin or sharp tip resting on
the plate: the disc (`diameter`, recommended 10 to 12, default 11; `height` 0.2) lies **outside** the
tip, `sprue_length` (default 3) from it along the corner's bisector, joined only by a channel
`sprue_width` wide (recommended 1.5 to 2.0, default 1.8). At the tip the channel ends on the corner's two
walls (moved out by the gap, like the mouse ear's), so it holds the tip along both walls for as
far as the channel is wide, and does not overlap the model. A click snaps to the nearest corner
within `sprue_length + diameter`.

**Tree** (`tree`, F16.8, 3.6, F16.10f). The plain, quick kind. One tree holds the model at up to
12 `contacts` (points of the body as modelled): a **foot** on the plate (`foot_diameter` 10,
`foot_height` 0.5), a round **trunk** (`trunk_diameter` 4) up to the merge point, a **hub** there
(`hub_height` 1, as wide as the branches' feet need), and per contact a **branch**
(`branch_diameter` 2) leaning at most `branch_angle` (default 40) degrees from the vertical, with
level round sections (a leaning cylinder), ending in a cone (`tip_length` 1.5) to the tip
(`tip_diameter` 0.8) the gap under the model. The merge point is as high as the leaning limit
allows for the branch that reaches furthest (a contact too far for a merge point over the foot
is left out); the branches' feet stand on the hub in the order of their directions, evenly round
a ring just large enough that they keep 0.4 mm apart (a contact nearer the middle than the ring
stands in the middle). Each branch is lowered by halving the step until it keeps the gap; one
that cannot, or that comes within 0.1 mm of another, is left out and said. Placed by hand at a
point, a tree takes the overhang area over that point (faces steeper than 45 degrees), its
points 5 mm apart within 12 mm of the click; moved, every contact moves with it.

Every support is one closed, outward mesh without crossings: a foot or plate is a slab with the
wall's or stems' feet cut out of its top and the wall or stems standing in them (shared corner
points), so there are no shells inside each other. Feet are 48-gons, stems 24-gons. The comb and the tunnel block are one mesh of their columns: a
top and a bottom face per solid stretch of a column, and an upright wall on every grid edge where
one side is solid and the other not, split at every height where a neighbouring stretch starts or
ends (no T-joints). Two columns that would meet only at a corner (higher than both their other
neighbours) would give an edge four faces; the higher one is lowered to its neighbour's height
first (only material is taken away, the gap is kept). A block keeps its largest group of columns
that share sides. A tree's foot, trunk, hub and branches share their rings (the hub has the trunk
standing under it and the branches on it). At most 20 000 columns a block (`too_many_triangles`,
said before any search).

Limits (refused outside them): see `Kind::sizes` in `support/model.rs`; sizes outside the recommended
ranges are allowed and listed in `notes`. The gap is 0.05 to 2 mm under the model, 0 to 2 for the
flat kinds. At most 500 supports per recipe.

## Commands

| Command | What it does |
|---|---|
| `print.support_suggest` | Propose supports (below) and keep them in the recipe (`apply: false` only answers); earlier suggestions that were not changed are replaced (`replace`), and new ones keep away from the supports that stay. |
| `print.support_add` | `type`, where (`at` [x, y] on the plate or `near` [x, y, z] on the body as modelled), `angle` (fin, comb, tunnel block), `gap`, `slot`, sizes, `removal` (tunnel block). `no_model_above` when nothing is over the place, `no_corner` for an ear or sprue ear with no corner near. |
| `print.support_move` | `at`, `by` [dx, dy] or `near`; `angle` turns a fin. A brim is not moved. |
| `print.support_set` | sizes, `removal` (tunnel block), `gap`, `slot` (0: the body's), `include`. |
| `print.support_remove` | `id`, `ids`, `body` or `all: true`. |
| `print.support_list` | every support made against the model (read command): status (`built`, `trimmed`, `no_model_above`, `blocked`, `no_corner`, `too_many_triangles`, `left_out`), sizes, `at`, `top`, `contacts`, `air_under_model`, `clearance_mm`, `touches`, triangles, volume, notes. |

A changed support is no longer `suggested`. Supports that come closer than 0.1 mm to each other
are listed in `touches` and warned about in `print.support_list` and `print.export` (the slicer
reports conflicting paths there; found in Bambu Studio, see below). `print.support_add` does not
refuse them.

## The suggestion (half-automatic, F16.6)

From the body as it stands on the plate:

1. the **overhang** of the placed mesh, with the print check's rule (`sf_sculpt::export::overhangs`,
   faces steeper than `max_overhang_angle`, default 45 degrees from the vertical, not resting on
   the plate), grouped into areas that share edges. Areas smaller than `min_area` (1 mm2) or
   lower than 1.5 mm over the plate are left alone with a note.
2. per area, seen from above (middle and long axis from its exact second moments of area):
   up to 3 mm across, a thumbtack under its lowest point; roundish up to 12 mm, a cluster of
   thumbtacks (count by area, 1 to 9); else shark fins along the long axis, one per `spacing`
   (default 8 mm) across it but never closer than a foot's width, each as long as the area is
   under its line less the foot margin, the gap and 0.5 mm at each end (shorter than 4 mm: a
   thumbtack). `pillars: true`: plain pillars on a grid of `spacing` under the area instead.
   Before the fins (`combs`, `tunnels`, both on by default): an area wider than 12 mm that is
   level (its faces within 5 degrees of their mean) with walls on both sides at the plate (along
   or across it, within 3 mm past its ends) gets a **tunnel block** fitted to them; one whose
   faces spread 20 degrees or more (a dome, an arch) gets a **comb** under its middle along its
   long axis. `tree: true`: **trees** under every area instead (points 0.6 `spacing` apart under
   it, grouped up to 8 a tree within 1.5 `spacing` of the first).
   **A flank that rolls off the plate** (a cylinder lying on its side: the overhang starts at the
   contact line, its lowest point is under 1.5 mm): only the faces whose corners are all 1.5 mm
   or more over the plate are held, each connected piece as an area of its own, so the fins go
   under the flank along the contact line (a cylinder of radius 10 gets one on each side at 5.3
   to 7.1 mm from the line). The part nearer the plate is too low for a support and a note says
   how much (`print.check` counts it as not held). Tested in `tests/support_flank.rs`.
3. corners resting on the plate sharper than `corner_angle` (default 100 degrees) get a
   mouse ear (`mouse_ears: false` leaves them out; `sprue_ears: true` gives sprue ears
   instead); two ears closer than an ear's width: the second is left out. `brim: true` adds a
   brim.
4. every proposal is made against the model; one that cannot be made, or that would touch a
   support proposed before it or one that stays, is left out with a note.

## Export

`print.export` writes each made support as its own object (`normal_part` in the slicer's
project file, role `support` in Norse ParaCAD's metadata, plus `paracad:support_id`,
`paracad:support_type` and `paracad:parent_body`), named `<body> <type> <id>`, in its slot,
with its body's build transform (the mesh is written in the body's coordinates). Supports that
are not made are not in the file, and the export says why.

## The window (Print tab, "Supports", preview)

Behind the setting "Show Print (preview)", the ribbon button **Supports** opens the Supports
window (`crates/sf-gui/src/printsupport.rs`). It gives the same `print.support_*` commands:

* **Quick switches** (UI point 2.2), On/Off with short and long tips: *Show supports*,
  *Show overhang* (the faces `print.support_list` gives with `overhang: true`), *Print supports*
  (`include` of all), *Mouse ears* (used by Suggest), *Brim* (adds or removes a brim round each
  body on the plate), and for Suggest *Support comb* (On), *Tunnel / bridge block* (On), *Sprue
  mouse ear* (Off: mouse ears) and *Tree support* (Off). Grey and Off, said plainly "not built
  yet": what the engine cannot do yet.
* **Suggest supports** with the overhang angle, the gap and "Fins and thumbtacks" or "Pillars";
  **Remove all**.
* **Place:** a toolbar Shark Fin, Thumbtack, Mouse Ear, Pillar, Brim, Support Comb, Tunnel
  Block, Sprue Ear, Tree (and the direction of a fin, a comb's lamellae or a tunnel block):
  a click on the model in the 3D view adds one there (`near` = the point clicked, on the plate
  turned back to the body as modelled); the engine snaps it (under the face, an ear to the
  nearest corner resting on the plate). Or **press a type button and drag it onto the model**: a ghost (the engine makes the support against the model, at most every 100 ms, `preview: true` on `print.support_add`) follows the point under the pointer, let go places it, Esc or letting go over the window places nothing. Esc stops placing.
* the **list** (number, kind, body, status, clearance, left out), *Include*, *Remove*; the
  selected support's gap, slot and sizes, each change sent when the field is let go and made
  again against the model; for a tunnel block its *Removal* (Plain, Labeled, Crushable,
  Twistable).
* in the 3D view a click on a support selects it (accent colour), **dragging** it moves it by the
  distance dragged on the plate (`print.support_move` `by`, on the level plane through the point
  grabbed) with a ghost of the remade support while it is dragged, **Delete** removes it, **Esc** stops a drag, then the tool, then the selection. The selected support has **handles**: a round one turns a fin, comb or tunnel block (`print.support_move` `angle`; Shift: steps of 15 degrees), a square one resizes it (fin `length`, thumbtack `foot_diameter`, ear and pillar `diameter`, comb and tunnel `width`; `print.support_set`; the size grows by twice the distance dragged), each with its value and a ghost; a dry run is `preview: true` on `print.support_add`, `print.support_move` and `print.support_set` (answers with the `mesh`, stores nothing, no undo step); `print.support_list` gives a fin's `angle`.
* warnings: supports that touch each other (from the list, also in the status line), and the
  note that the supports are separate bodies, so the slicer may still warn about a floating
  cantilever (also in the export's status line when there are supports).

The supports are drawn in the 3D view in the colour of their slot when "Show on plate" is on
(moved with their body), and as a lighter ghost of it with the part as modelled.
`print.support_list` gives what is drawn: `meshes: true` adds each made support's triangles and
`overhang: true` the overhang of every body, both in the body's coordinates as modelled.

Tests: `crates/sf-gui/tests/print_support_drag.rs` (8: toolbar drag with ghost, anchor = ray hit within 1e-3, Esc, let go over the window, click still works, move ghost, rotation and size handles with worked-out values, undo) and `crates/sf-print/tests/support_preview.rs` (2: a dry run stores nothing); `crates/sf-gui/tests/print_support_ui.rs` (6, real pointer events, headless),
`crates/sf-print/tests/support_draw.rs` (2). Suggest in the window gives the same list as the
command, fins drawn with their top at 19.8 and on the plate moved by the body's place; a
thumbtack clicked on the wing's underside has its anchor where the ray through the pixel meets
the level underside (1e-3), a mouse ear clicked near the column's foot snaps to the corner; a
dragged thumbtack moves by the distance the release ray meets the grabbed point's level plane;
Delete, Remove, Esc; the gap field dragged gives top = 20 - gap, drawn there; the switches; the
drawn mesh's volume is the support's and it stays as modelled when the body is turned; the
overhang of the T is 300 mm2 at z = 20. **Mutations 14 of 14 red.** Not verified: in a real
window with a person (Tux runs the AppImage separately), the window's size on small screens
(it covers part of the view; move it), dragging on a body turned on the plate (computed with
the body's turn, tested only unturned).

Tests of the new kinds in the window: `crates/sf-gui/tests/print_support_contour_ui.rs` (3, real
pointer events): a Support Comb clicked on the wing's underside with its direction dragged in the
window (anchor where the ray meets the underside, lamellae along the dragged angle, top 19.8), a
Tree clicked there (branches to 19.8, drawn); a tunnel block's Removal chosen in the list's combo
(crushable: less than the plain block; twistable: the hexagon's volume); the four switches that
were grey are enabled, start On/On/Off/Off, Tree support makes Suggest give trees, Sprue mouse ear
sprue ears. **Mutations 3 of 3 red** (the removal combo, the tree switch, the comb's direction).

## Background, caps, determinism

The commands run on the session thread like `print.check`; the list is a read command, so the
window can ask without blocking drawing. A body with more than **100 000 triangles** gets no
supports (`too_many_triangles`; the search measures the support against the model's triangles
near it many times). A suggestion makes at most 200 supports. Everything is plain arithmetic in
a fixed order: the same recipe gives the same supports and the same 3MF bytes every time
(tested).

## Tests

`crates/sf-print/tests/support_pure.rs` (11) and `crates/sf-print/tests/support.rs` (12), and
`crates/sf-mcp/tests/print_support_tools.rs` (3). Expected numbers are worked out in the tests:

* triangulation of polygons with holes: the areas add up (outline less holes, a staircase
  profile), `n + 2h - 2` triangles, all counter-clockwise; a hole is never joined through itself;
* the grown hull: `a b + 2 r (a + b) +` the 48-gon of radius `r`;
* the meshes (slab with posts, wall on an ellipse, ring, pac-man) are closed, outward, without
  crossings, and their volumes are the prism and frustum formulas (`h/3 (A1 + A2 + sqrt(A1 A2))`
  for the cone of similar 24-gons);
* a thumbtack under a level shelf at z = 20: top exactly 19.8 (gap 0.2), volume
  `48-gon(5) 0.5 + 24-gon(1.25) 17.3 + frustum(24-gon(1.25), 24-gon(0.3), 2)`; the shelf moved to
  30 by its parameter: top 29.8; the body moved on the plate and turned 90 degrees: the support
  goes with it; the shelf shortened to the column: `no_model_above`, not exported, said;
* a fin 10 mm under the shelf: 7 tines 1.4 apart, all at exactly 19.8, level, volume
  `10 (19.3 - 0.5) + 7 x 0.8 x 0.5` (wall, 1 thick) `+ 24 x 6.5 x 3 sin(7.5) x 0.5` (foot);
  longer than the wing: `trimmed`;
* the T turned 15 degrees: every point of the fin and of a thumbtack (gap 0.3) is at least the
  gap from the sloping underside's plane and the nearest is the gap within 1e-4; the tines step
  down;
* mouse ears on a 20 mm box: 4, each `36 x 0.5 x 6^2 sin(7.5) x 0.24`, none inside the footprint;
  a click near a corner snaps to it; with a gap the edges keep it;
* brim: `2 x 5 x 40 + 48-gon(5)` (x 0.2); with gap 0.5 and width 4 the inner corners on
  `0.5 / cos(3.75 degrees)` and the clearance 0.5;
* a pillar in a C-shaped part stands on the lower arm: from 4.2 to 19.8; a thumbtack there is
  `blocked`;
* the suggestion on the T: one fin per wing, tines at 19.8, every support at least its gap from
  the model and not inside it, apart from the others; again: replaced, a changed one kept (and its
  new twin left out); `apply: false` changes nothing; pillars instead; on a body turned 30
  degrees the fins run exactly along the wing's long side, 10.6 long;
* undo, redo, save and open give the same supports; two exports are the same bytes; in the file
  every support is an object with role `support`, closed, where it was made (box and volume);
* a damaged support in the recipe is refused (`bad_print_data`); errors (unknown type, a size the
  kind does not have, `angle` on a thumbtack, nothing over the place, gap 0 under the model, size
  out of limits, an unknown field, an unknown id) change nothing;
* MCP: the six tools with schemas and examples, the read-only server keeps only the list, and
  the same supports come through the server as from the commands in process.

**Mutations: 24 of 24 red** (`tools/mutate.sh`): the starting height of a tine and of a
thumbtack, the gap test always true, no edge-through-triangle test, the point-to-triangle
distance, the inside test, the slab's top turned, the tine columns, the ear's gap, the pillar's
plate check, the corner angle, the brim's inner edge inside the gap, the export frame, the
least gap under the model, replacing suggestions, the least area, the second moments, the
anchor frame, the fin's foot check, both checks that a hole is not joined through itself
(each alone is covered by the other), the registration line, the export hook, the recipe check,
touching supports.

## The comb, the tunnel block, the sprue ear and the tree: tests

`crates/sf-print/tests/support_contour.rs` (9) and `crates/sf-mcp/tests/print_support_contour_tools.rs`
(2). Worked out in the tests:

* a comb under a level top at z = 20 (a wall 6 x 30 x h and a top 40 x 30 x 4): `floor((20 + 0.8)
  / 1.7)` = 12 lamellae, their tops 19.8 (air 0.2 over each, clearance 0.2), the block between
  them at 15.8, two grip holes at -5 and 5; volume `20 (12 x 0.9 x 19.8 + 11 x 0.8 x 15.8) - 2 x 3
  x 2 x 19.6`; the top to 30 by its parameter: 29.8 and the volume again; set to 0.8 / 1.0 / no
  holes / depth 3: 11 lamellae and its volume; depth 6 noted as outside the recommended range; one reaching
  the wall leaves out the columns within the side gap; one of more than 20 000 columns is refused
  at once;
* a comb under a dome (a block 40 x 40 x 16 less a ball of 12): every lamella top at most
  `sqrt((R - gap)^2 - rho^2)` (rho the column's furthest corner from the axis, grown by the side
  gap less the gap) and not 0.6 under it, higher in the middle than at the rim by more than 3 mm;
  the nearest it comes is the gap within 0.1;
* a tunnel block in a bridge opening of 20 (legs 5 x 10 x 10, a deck 4 thick at z = 10): 19.4 x
  10 x 9.8 (volume), its sides 5.3 and 24.7 from the bridge's end, 0.3 from the legs (measured on
  the legs' triangles), 0.2 under the deck;
* in an opening of 40: labeled, `39.4 x 10 x 9.8 - 97 p^2 0.4 - 4 x 1.2 x 2` with `p = (39.4 -
  7) / 41` (97 pixels, counted by hand: S 19, u 13, p 14 + 14, o 16, r 9, t 12), and no two
  pixels meeting only at a corner; crushable, the block less the 0.4 rows of the diamond
  (`l 0.4 2 hh` each); twistable, `sqrt 3 / 2 x 8^2 x 9.8`; an unknown removal, and one on a
  thumbtack, refused;
* a sprue ear on a box corner: at the corner, its area `pi r^2 + w t0 - (a sqrt(r^2 - a^2) + r^2
  asin(a / r)) + a^2 cot 45` (a disc of 5.5 whose edge is 3 from the tip, a channel of 1.8 ending
  on the walls, a = 0.9) within the 48-gon's 0.4 %, the disc's middle on the bisector, no point
  inside the box, the channel on both walls at `a sqrt 2` from the corner; Suggest with sprue
  ears: one on each corner, the same area;
* a tree: a branch from (0, 0) at 5 to (6, 0) at 15 has the volume of the upright cylinder and
  its cone (Cavalieri); under the T's wing a tree with merged branches (tips 19.8), the volume
  foot + trunk + hub + every branch, each leaning at most 40 degrees, the feet 0.4 apart; one
  contact: the exact volume (hub as wide as the trunk and 0.3, branch from 18.3); six contacts
  round a circle: the ring `(rb + 0.2) / sin 30`, neighbours `2 rb + 0.4` apart, each toward its
  contact; the top up to 25: tips 24.8;
* every made support is closed, outward, one piece without crossings, at least its gap from the
  model and not inside it; the columns' mesher on a checkerboard (lowered, closed, the volume of
  its columns) and with a hole (less exactly the hole);
* undo, redo, save, open give the same supports; two exports the same bytes, each support an
  object of its type, closed, its volume; Suggest gives a comb under the dome (not with `combs:
  false`), a tunnel block in the bridge (volume 19.4 x 10 x 9.8), trees with `tree: true`, the
  same every time;
* MCP: the tools take every new size, `removal`, and Suggest's `combs`, `tunnels`, `sprue_ears`,
  `tree`; an agent gets the same four kinds through the server as the commands in process,
  changes and undoes, and exports 4 support objects.

**Mutations: 23 of 23 red** (`tools/mutate.sh`, two of them after adding tests that caught them):
the walls' facing, the corner lowering, the side gap's growth, the overlap needed over a column,
the grid lines' round-off, the comb's depth, its grip holes, its lamella count, the label's
heights, the crush channel's rows, the tunnel's fit to the walls, the slot's depth, the sprue's
wall points and direction, the tree's lean (merge height), the feet's ring, the hub's width,
Suggest's comb rule, its walls rule, its sprue ears, the removal names, the sprue ear lying flat,
the column cap.

## Checked in Bambu Studio 2.8.2.61 (flatpak, GUI and CLI), 25 Oct 2026

A T (column 10 x 10 x 20, shelf 40 x 10 x 4) at (128, 128) with the suggestion (a fin under each
wing, 8 tines each) and the supports in slot 2 (red), written with writer `bambu_studio`:

* the GUI opens it **without a dialog**: two filaments, the T grey, the fins red with their
  elliptical feet where they were made; **Slice plate** works (filament 2: 0.19 m for the
  supports). The slicer warns "floating cantilever ... enable support generation" for the T: it
  does not know that the separate support objects hold it up (expected; see below);
* with a thumbtack cluster added by hand on top of the right fin, the slicer reported
  "Conflicts of gcode paths ... (thumbtack 3 <-> shark fin 2)": that is what made the `touches`
  check and warning above;
* CLI `--info` on the same plate written with writer `norse_paracad`: every support object
  `manifold = yes`, one part each, heights 19.8, the fin's volume 234.43 mm3 as Norse ParaCAD gives
  it.

## The comb, tunnel blocks, sprue ears and trees in Bambu Studio 2.8.2.61 (25 Oct 2026)

Three plates written by `print.export` with the supports in slot 2 (red), once with writer
`bambu_studio` (for the window) and once with `norse_paracad` (for the command line):

* **comb**: a block 50 x 50 x 22 less a ball of 18 at the middle of its bottom, a comb 24 x 24
  under the dome (14 lamellae, 2 grip holes, top 17.73, clearance 0.206, 7756 triangles);
* **tunnel**: a bridge on four legs (5 x 10 x 10 at x = 0, 45, 90, 135, a deck 140 x 10 x 4 at
  z = 10) with a labeled, a crushable and a twistable block, each 39.4 x 10 x 9.8 (the hexagon 8
  across);
* **tree**: the T with a tree under each wing (5 branches each, merging at 13.25) and sprue ears
  on two corners of the column.

What was seen:

* **Command line** (`--info`, writer `norse_paracad`): every support object `manifold = yes`, one
  part, sizes and volumes as Norse ParaCAD gives them (comb 24 x 23 x 17.73, 6522.43 mm3; blocks
  39.4 x 10 x 9.8, 3827.37 and 2866.84 mm3, the hexagon 9.24 x 8 x 9.8, 543.17 mm3; trees 12 x 10
  x 19.8, 315.45 mm3; sprue ears 12.78 x 12.78 x 0.2, 20.21 mm3). `--arrange 0 --slice 0` works
  for all three (exit 0, "Success"; without `--arrange 0` the command line moves the objects
  apart). The G-code read layer by layer (each object's extrusions drawn): at 15.0 mm the comb is
  separate thin loops, one per lamella, inside the dome; at 11.0 the block in the middle with the
  lamellae round it; at 6.0 the block cut in three by the two grip holes running across it; at 4.4
  the labeled block's front edge has the notches of the letters and the crushable one is two thin
  walls (the channel between); at 1.2 the screwdriver slot is the deeper notch at the start of the
  front; the hexagon a hexagon at every layer; the trees five separate round branches with their
  tips at 15.0, the feet discs at 0.2, the sprue ears discs joined to the column's corners by
  their channels.
* **Window** (writer `bambu_studio`, opened by the program with the file, the input guarded on
  the slicer being the active window): each file opens **without a dialog**, two filaments (1
  PLA Basic grey, 2 red); **Slice plate** works for all three (filament 2: comb 1.56 m, tunnel
  blocks 1.82 m, trees and sprue ears 0.27 m). In the layer view at 15.00 mm (layer 75 of 110)
  the comb is red stripes inside the dome's opening; at 4.40 mm (layer 22 of 70) the labeled
  block shows its infill and the letters' notches along its front, the crushable block the
  channel's walls, the hexagon its outline. Before slicing the engraved letters are seen as light
  marks on the labeled block's side (too small at that zoom to read). The tree plate shows the
  trees with their branches, feet and the two sprue ears; the slicer warns "floating cantilever"
  for the T, as before (separate objects).

Not verified: printing any of them (whether the lamellae and the letters print cleanly at 0.4 mm
nozzle, whether the crushable block crushes, the twist-off, the sprue's 2 mm joint), other slicers,
other slicer versions.

## Chamfer with brim, rafts, zero gap on the supports, the check (F16.10h, i, j; agent D)

Code: `crates/sf-print/src/bottom.rs`, `bottom_cmds.rs` (`print.chamfer_brim`, `print.raft`),
`support/interface.rs`, `support_check.rs`; the switches in the Supports window.

**Chamfer with brim** (`print.chamfer_brim`, per body: `chamfer` 0.5, `brim_height` 0.2,
`brim_width` 5, `slot`). Made on the exact solid: the body is put where it stands on the plate,
every edge of the outer wires of its faces lying on the plate (not the holes' edges, not an edge
between two such faces) gets an equal-distance chamfer (45 degrees on an upright wall), and the
brim is a layer `brim_height` high over the footprint's outer wire grown by `brim_width` (round
corners), less the footprint's holes and less the chamfered body. So the brim fills the chamfer's
wedge and meets the body `chamfer - brim_height` (0.3 mm) inside the outer wall. The chamfered
body replaces the body in the export (regions and interfaces are cut from it); the brim is its
own piece (role support, the body's slot unless `slot`). Refused: a brim not lower than the
chamfer. A body on a raft gets none (switching one on switches the other off).

**Rafts** (`print.raft`, `type` `anti_warp` or `velcro`, per body). The body is lifted by the raft
(`crate::bottom::lift`: the raft's contact top plus its gap), in `print.get`, the plate view, the
check (its bottom rests on the raft: no overhang) and the export.
* *anti-warp*: the convex hull of what the body has at its lowest level grown by `margin` (3 mm,
  round corners), `thickness` 1.0, `gap` 0.2 of air to the body, zipper struts (`strut_diameter`
  1.0, as high as the gap) under every corner of the footprint sharper than `corner_angle` (150;
  each strut touches both edges of its corner: its middle `r / sin(angle/2)` along the bisector),
  and a cut-out in the first layer from below (`cut_depth` 0.2): a circle (`cut_diameter` 10, made
  smaller to keep `cut_rim` 2 mm of raft round it) and four arms `cut_width` 2 wide at 45, 135, 225
  and 315 degrees on the plate, each to `cut_rim` from the raft's edge (the distance to the edge
  is found exactly on the grown hull);
* *velcro*: `thickness` 4 (recommended 3 to 5), the same outline, ribs `rib_width` 0.45 wide,
  `rib_height` 1.0 high, `rib_pitch` 2 apart along `rib_angle` (0: along X), through the middle,
  only the ribs that fit in the footprint's width and only under the body's bottom faces
  (intersected with them), meeting the body (`gap` 0; recommended: or 0.1).

**Zero gap on the supports and the raft** (`print.region_interface` with `target`): `supports`
makes every support of the body that holds it up (not mouse ears, brims, sprue ears) with the
interface's `gap_mm` (0 is made as 0.00001 mm, so a tine never reaches into a sloping face) and
splits off, per contact (tine, tip), the part within `layers x layer_height` (0.4 mm) under that
contact's top that hangs together with it: a level cut of the mesh, both sides closed with flat
faces (a contact that is not the top of its piece gets no band; `print.support_list` gives
`interface` with `band_mm3`, `rest_mm3` or the `problem`). `raft`: the raft meets the body with
`gap_mm` (no struts at 0) and its top layers under the body's bottom faces are their own piece.
The bands are pieces in the interface's slot (`paracad:piece` `interface`,
`interface_gap_mm`, `interface_layers`), named "<support> - Interface" and "<body> - Raft
interface".

**One object per body in the 3MF.** Bambu Studio drops every object that does not rest on the
plate onto it, or refuses it: with the pieces as separate objects the command line slicer said
"gcode path conflicts found between Velcro - Raft and Velcro" (the body dropped into its raft)
and the window "The following object(s) have empty initial layer ... Velcro - Raft interface".
So a body that is exported as several pieces (its cut solids, brim, raft, interface bands and its
supports) is now **one object of components** (3MF core `<components>`, each piece a mesh object
with the body's transform, one build item for the whole), and `model_settings.config` gives that
object one `normal_part` per piece with its own `extruder`. A body exported whole is a plain
object as before. The reader (`threemf::read`) gives the groups and an item per piece with the
transforms put together, so every earlier test reads the same objects. Not written for groups:
`Slic3r_PE_model.config` (it wants one mesh per object).

**`print.check` with the supports** (`support_check.rs`): it stops the print (an issue, `ready`
false) when a support, brim or raft reaches outside the plate, two supports touch (closer than 0.1
mm), a support touches another body, a support comes nearer its own body than its gap (a guard:
the engine never makes that), or a brim or raft touches another body or a support. Per body with
supports: `supported_mm2` is the overhang (faces' own area) within `support_reach` (default 4 mm)
of a support's contacts seen from above (the hull of its contacts grown by the reach, 48-gon
corners; the overhang triangles less these convex areas, cut exactly into convex pieces) and
`unsupported_mm2` the rest; the note says how much no support reaches. `supports` in the answer
lists every support (outside, touching bodies) and the touching pairs. The Print window shows
"(x held by supports, y not reached)" per body and a line "Supports: n of m made, k pair(s)
touching, reach r mm".

**The window.** The Supports window's switches *Chamfer with brim*, *Zero-gap interface*,
*Anti-warp raft* and *Velcro raft* (On/Off with short and long tips, keys `print:Chamfer with
brim`, `print:Zero-gap supports`, `print:Anti-warp raft`, `print:Velcro raft`) send the commands for
every body on the plate; the plate view draws the brim and the raft as parts in their slot colour.

**Tests.** `crates/sf-print/tests/bottom.rs` (7: a box 20 x 30 loses `(a + b) d^2 - 4 d^3/3` to
the chamfer, the brim is `h (a b + 2 w (a + b) + pi w^2)` less the box in it, its top meets the box
0.3 inside; turned on its side; a cylinder by Pappus `pi d^2 (r - d/3)`; a hole keeps its edge; the
anti-warp raft `ab + 2m(a+b) + pi m^2` less the star `pi R^2 + 4 (w L - (w/2) sqrt(R^2 - w^2/4) -
R^2 asin(w/2R))` times 0.2 plus four struts, the struts at (90.5, 90.5) ..., the arms to `10 sqrt 2
+ 3 - 2`; the velcro raft with 9 ribs; the zero-gap raft with its 160 mm3 band and the grouping),
`support_interface.rs` (3: 7 tines x 0.8 x 1 x 0.4, the thumbtack's frustum, the tops at 20 within
2e-5, the bands per tine under a 15 degree slope, a pure split of a block), `support_check.rs` (4:
the convex difference, the T with a thumbtack holds the 48-gon of 4 and leaves `300 - 24 x 16 sin
7.5`, touching, off the plate, another body, a raft reaching another body, the body on a raft has no
overhang), `crates/sf-mcp/tests/print_bottom_tools.rs` (2), `crates/sf-gui/tests/print_bottom_ui.rs`
(2, real pointer events). **Mutations 34 of 34 red** (two were green first and got a test each: a
piece above the cut whose top is not the contact, a contact beside the piece).

**Seen in Bambu Studio 2.8.2.61 (flatpak), 25 Oct 2026**, one plate: a T with a fin and a
thumbtack and a zero-gap interface (slot 2, red), a box on an anti-warp raft, a box on a velcro raft
with a raft interface (slot 4, green), a box with a chamfer with brim (brim in slot 3, blue).
* Command line, writer `norse_paracad`: `--info` every object `manifold = yes`, the bodies with their
  pieces as one object each (the T with its four support pieces: one object, its 11 separate shells counted as parts); volumes as Norse ParaCAD gives them within the round corners'
  tessellation (chamfered box 5987.67, brim 123.57, anti-warp raft 894.91, velcro interface 48.6 = 9
  x 30 x 0.45 x 0.4, fin bands 2.24, thumbtack band 0.198). `--arrange 0 --slice 0`: exit 0,
  "Success" (only the floating cantilever warning for the T). The G-code read layer by layer: at
  0.2 nothing within 4 mm of the anti-warp raft's middle (the cut-out), at 0.4 the raft is whole
  there; at 1.2 (the air gap) only the four struts at the corners, the box from 1.4; the velcro ribs
  are single lines at y = 62, 64, ..., 78 from 4.2 to 5.0 and the box starts at 5.2; the fin's
  tines are printed up to 20.0 and the shelf from 20.2 (zero gap).
* Before the grouping (separate objects) the same plate failed: "gcode path conflicts found between
  Velcro - Raft and Velcro" (command line) and "empty initial layer ... Velcro - Raft interface"
  (window); a re-export by the command line showed every object dropped onto the plate.
* Window, writer `bambu_studio` (the input guarded on the slicer being the active window): opens
  without a dialog, four filaments; a note "Isolated objects detected: Chamfered - Brim, Solid1 shark
  fin 1 ... move them closer" (parts of one object that do not touch; nothing to do); **Slice plate**
  works (filament 2 a few mm, 3: 0.07 m, 4: 0.03 m, 5 filament changes), only the floating cantilever
  warning. Layer view: layer 1 (0.20) the anti-warp raft with the circle and X cut out and the blue
  brim round the chamfered box; layer 6 (1.20) the raft's top with four dots (the struts); layer 24
  (4.80) the velcro ribs green; layer 100 (20.00) the fin's tines red under the shelf.
* Not verified: printing (warp, the brim tearing off at 0.3 mm, the raft coming off in one piece,
  the ribs snapping, PETG on PLA at zero gap), other slicers, the slicer's handling of a part in
  another filament touching the body (only seen to slice).

## Zero gap per support (Tux, 26 Oct 2026)

Code: `crates/sf-print/src/support/interface.rs` (`zero_gap`, `interface_of`, `as_made`),
`region_cmds.rs`, the Supports window.

A support has its own flag, `interface` (`print.support_set` `id` + `interface: true|false`; the
list gives `interface_set`, the flag as kept, and `zero_gap`, what it comes to). Only a support
whose flag is on is made with the interface's gap (0.0, as 0.00001 mm) and gets its top contact
layers (`layers` x `layer_height`, default 2 x 0.2) as an object of its own in the interface slot
(`Solid1 shark fin 1 - Interface`); the others keep their air gap and are exported whole. The
slot, layers and layer height are the body's interface settings (`print.region_interface` with
`target` `supports`); turning the flag on for a support on a body that has none makes them, switched
off, so no other support changes. A mouse ear, brim or sprue ear lies beside the model, has no
contact layers, and refuses the flag.

* **The "all" shortcut.** `print.region_interface` with `target` `supports` and `enabled` sets
  the flag of every support with contact layers under that body; the window's *Zero-gap
  interface* switch does that, and shows On when every such support is ticked. A support added later
  follows the body's setting until its own box is touched.
* **Old recipes.** A support without the field (all recipes from before) follows the body's
  setting, so they read, build and export as before; an unset flag is not written.
* **Window.** Each row of the support list has a *Zero gap* box (greyed for the flat kinds).

Tests: `crates/sf-print/tests/support_interface.rs` (four more: two fins under the T's wings, only
the first flagged: band 7 x 0.8 x 1 x 0.4 = 2.24 mm3 and 0.2 x 1.0 x 10 more wall for that one,
none and no change for the other, in the file too; the all switch and taking one back; undo,
save, reopen, equal bytes; an old recipe), `crates/sf-gui/tests/print_zero_gap_ui.rs` (real pointer
events). Mutations 11 of 11 red (three were green first and got a check each: the flat kinds in the
engine, in the "all" switch and in the window).

## Brim modes: ring, mouse ears, single pad with "Remove" (Tux, 26 Oct 2026)

Code: `crates/sf-print/src/support/pad.rs`, `model.rs` (`BrimMode`), the letters in `tunnel.rs`
(`GLYPHS`, `word_pixels`), the combo *Brim mode* beside the Brim switch.

A brim support has a `mode` (`print.support_add` / `print.support_set` `mode`): `ring` (the original
brim, written as before), `mouse_ears` or `single_pad`.

* **Single pad.** One flat pad, `height` (0.2 mm) high: the convex outline of what rests on the plate
  grown by `width` (5 mm, round corners), with the **footprint** cut out of it where the body rests
  flat on the plate (the loops of the faces lying on the plate), so a notch in an L-shaped footprint
  is filled, which the ring leaves open (the L of 30 x 10 and 10 x 20: 200 mm2 more). If the pad round
  that footprint would overlap the model within `height` of the plate (a body that is wider just above
  the plate), the convex outline is cut out instead, as the ring does, and the notes say so. With a
  `gap` above 0 the convex outline is used too. It never overlaps the model.
* **The word.** "Remove" is pressed 0.1 mm into the pad's top (half of 0.2), in the 5 x 7 pixel
  font of the labeled tunnel block (R, e, m, v added to its o), left to right with the top row of
  the letters at the largest y, so it reads from above on the plate. A pixel is a pocket `pitch`
  wide and 0.85 `pitch` high (neighbours in a row run together), with 0.15 `pitch` between two rows,
  so no two pockets touch; the engraved volume is `0.1 x pixels x pitch x 0.85 pitch`. The pitch is the
  largest of 0.8, 0.6, 0.5 mm that fits (35 pixels wide, 7 high, plus a pixel at each end and half
  a pixel above and below, and 0.4 mm clear of the pad's edge and the footprint): in the free margin
  below the footprint, then above it, then the four corners of the pad. Where none fits (a 4 mm body
  has a pad 14 mm wide, the word needs 18.5), or the pad is lower than 0.2 mm, the word is left out and
  `detail` / the notes say why. The pad's top over the word is a regular grid, so the surface is one
  closed mesh (no triangulation of dozens of holes).
* **Mouse ears.** An ear (12 mm, the brim's `height`) on every corner resting on the plate that is
  sharper than 100 degrees, as `print.support_suggest` does; ears closer than an ear's width to a
  first one are left out and the notes say so. One support, one object with an ear per corner.
* **Window.** *Brim mode* (Ring / Mouse ears / Single pad) chooses the shape the Brim switch makes
  and changes a brim that exists.

Tests: `crates/sf-print/tests/support_brim_modes.rs` (8: a pad of 20 x 30 is `2 w (a + b)` and a 48-gon
of radius `w` less the pockets, the pockets' points against the letters written out a second time
in the test, in the file read back; pitch 0.8 where the margin is 12; no word on a small body or a low
pad; the L; a footprint wider above the plate; a sphere; the ears by their 270-degree fans and the
ones left out; the old brim written without a mode), `crates/sf-gui/tests/print_brim_mode_ui.rs`.
Mutations 13 of 14 red (11 of 12 in the engine tests, 2 of 2 in the window test); the green one is the
final overlap check of the finished pad, a guard that cannot fire after the earlier fallback
(equivalent by construction).

**Seen in Bambu Studio 2.8.2.61 (command line, writer `norse_paracad`, 26 Oct 2026):** a box 20 x 30 x 10
with a single pad: `--info` `manifold = yes`, volume 6113.622 (6000 and the pad's 113.6231 as
Norse ParaCAD gives it); with mouse ears 6067.665 (6000 + 67.6648), manifold; both slice
("Success."). **Not verified:** whether the word survives slicing. A pocket 0.1 mm deep in a 0.2 mm
first layer sits exactly at the slicer's cut height of a 0.2 mm layer (half way up), so it may come
out as nothing; it needs a first layer of 0.1 mm or a finer layer height, or a deeper pad. Printing.

## Mouse ear with chamfer (Tux, 26 Oct 2026)

Code: `crates/sf-print/src/support/build.rs` (`chamfered_ear`), `model.rs` (`Ear.chamfer`,
`EAR_CHAMFER`), `crates/sf-print/src/bottom.rs` (`ear_chamfer_applies`, `chamfer_bottom_at`,
the `ear_chamfer` branch of `make`).

A mouse ear has `chamfer` (default false, not written when false): `print.support_add`,
`print.support_set`, `print.support_suggest` (`chamfer: true` for all its ears; `options.chamfer`
in the answer). It is the "Mouse ear + chamfer" option: the model's two bottom edges at the ear's corner
are chamfered **0.5 mm x 45 degrees** when the print is split (the exact solid, with the same kernel
chamfer as *Chamfer with brim*, so `print.export` writes the chamfered body), and the ear fills that
chamfer up to its height as well as lying round the corner, so it meets the chamfer and breaks off
`0.5 - height` (0.26 mm for the 0.24 mm ear) inside the model's outline. The ear is a loft of its
outline at the plate (the chamfer 0.5 deep into each wall) and at its top (`0.5 - height` deep):
the disc the model leaves free, and along each wall a strip of the ear's radius whose inner face is
the chamfer plane, the two planes meeting along the miter.

* **Rules.** The ear's `gap` must be 0 (it meets the chamfer) and its `height` at most 0.4 mm
  (refused otherwise). The corner needs straight upright walls along both edges for the ear's
  radius, solid behind them (probed against the model at several heights): else the ear is
  *blocked* with that reason, and `print.support_suggest` makes a plain ear there and notes
  "has no chamfer". A body printed as its sculpted shape (`print.set_sculpt`), or with *Chamfer with
  brim* (which chamfers every edge itself) or a raft, takes no ear chamfer: `support_add` /
  `support_set` refuse it, Suggest warns and makes plain ears, and an ear that had the flag before
  is made plain. If the kernel cannot cut the chamfer, `print.export` keeps plain ears for that body
  and warns.
* **The separate switch stays.** *Chamfer with brim* alone still chamfers every bottom edge and adds
  the ring.
* **Window.** A box *with chamfer* beside the Mouse ears switch, enabled only while Mouse ears is on
  (used by Suggest and by a mouse ear placed with a click), and a *Chamfer* box in the selected ear's
  details.

Tests: `crates/sf-print/tests/support_ear_chamfer.rs` (6): the volume `h fan + r (c^2 - (c-h)^2) -
(c^3 - (c-h)^3) / 3` (21.358 mm3 for the 12 mm ear, 0.24 high) for a corner of 90 degrees and, by the
strips' pentagon integrated with Simpson's rule, for 60 degrees; the ear's height; the body in the file
less the wedges (`c^2/2 (a+b) - c^3/3` for one corner, `(a+b) c^2 - 4 c^3/3` for four); no ear point
inside the chamfered body and points on the chamfer's plane (the model is never entered, the gap rule),
the top meeting it 0.26 inside; closed meshes; equal bytes; undo, save, reopen; the refusals and the
plain fallback. `crates/sf-gui/tests/print_ear_chamfer_ui.rs` (real pointer events). Mutations 16 of 16
red.

**Seen in Bambu Studio 2.8.2.61 (command line, writer `norse_paracad`):** a box 20 x 30 x 10 with four
chamfered ears: `manifold = yes`, volume 6073.098 (5987.667 for the chamfered body and 4 x 21.358 as
Norse ParaCAD gives them), slices ("Success."). **Not verified:** that the ears break off where meant when
printed, other slicers.

## Internal cavities: checkerboard relief, stress breakers, corrugated walls (EXPERIMENTAL, 26 Oct 2026)

Toggles 2, 5 and 6 (F16.10k). **Experimental**: the label *experimental* stays in the switch names
and tooltips until a part has been printed. The model stays as modelled; the cavities are cut only in the
**printed object** (the exact solid, with the kernel, in plate coordinates, after the chamfer with brim and
before the colour regions), so `print.export` writes the cut body as one object with the metadata
`paracad:cavity=<kind>` (several kinds: a comma list). Code: `crates/sf-print/src/cavity.rs`,
`cavity_cmds.rs` (`print.cavity_add`, `print.cavity_set`, `print.cavity_remove`, `print.cavity_list`, MCP
`print_cavity_*`); stored as `cavities` in `extra/print.json` (`#[serde(default)]`: older files read as before,
no member is written when there are none). A body printed as its sculpted shape refuses them (`sculpt_body`;
at export a warning and nothing is cut). Every number is a parameter; the recommended ranges only warn
(`outside_recommended_range`), the hard limits refuse nonsense. Window: three On/Off switches in the Supports window
(on for every body on the plate), tooltips short and long. Cuts are deterministic (no random choice).

**Parameter panel and Show cuts (26 Oct 2026; code `crates/sf-gui/src/printcavity.rs`, `printview.rs`).** Under the
switches, each kind that is on has a panel with every number of the table (fields apply on Enter or when they lose
focus, as `print.cavity_set` on every body that has the kind; the `side` of the grooves is a list, the `positions`
of the breakers a text `x y; x y`), the recommended range and the hard limits as hint text (`limits` in the answer of
`print.cavity_list`), the engine's `outside_recommended_range` text in amber and a refusal in red under the field (the value
is not applied and the field shows the old number), one answer line (mm3 removed, number of cuts, share of the
cross-section left at the weakest layer over all kinds) and *Reset to defaults*. **Show cuts** (Supports
window, under the panels; it switches *Show on plate* on and goes with the window) draws the **printed** object: the
split bodies of `print.region_preview` are the body as exported (cut), now also asked for when a cavity is on.
*Section* uses the 3D view's own section across Z (`Doc::section`), a slider *Section height* (starts in the middle of
the slits, 0.75 mm) and a **cap**: the cut face is built on the CPU by `printview::cap_faces` (every triangle cut by
the plane, the segments filled with the even-odd rule, so slits are holes), drawn light, the body dimmed: the slits
are the dark gaps. A face lying exactly at the height counts as over the plane (the slit's floor is solid there, as
the slicer sees it). *X-ray* draws the body see-through (opacity 0.2) and the removed solids
(`print.region_preview` with `cavities: true`, `cavity_solids` in plate coordinates, `BodyCavities::removed_solids`)
solid cyan. Chosen: the existing section machinery plus a computed cap, not a second renderer; the cap is not a
kernel boolean, so moving the slider costs a pass over the triangles, no re-cut. **Tests:**
`crates/sf-gui/tests/print_cavity_panel_ui.rs` (6, typed numbers with the real keyboard and pointer: the formula for
the volume, refusal, recommended range, reset, panel only for enabled kinds), `print_cuts_view.rs` (software Vulkan read-back:
slit pixels differ from cut-face pixels at the section height and not at 3 mm, default framing, x-ray slits and
grooves in cyan), `print_cuts_cap.rs` (areas of the cap). Mutations: 9 of 9 red (cap pairing, no dimming, no x-ray solids, default height, value sent, refusal text, panel for off kinds, reset, engine tools). **Not verified:** the real window
(layout of the panels in the window, the scroll area of the panels), other graphics cards, a section across other
axes (the view is only across Z).

| | numbers (the recommended range; default) | what it does |
|---|---|---|
| **checkerboard** | `slit_width` 0.4-0.8 (0.6), `height` 0.5, `start_z` 0.5, `pitch` 20-25 (25), `wall` 1.2 | slits from 0.5 mm over the body's bottom; the footprint is divided evenly into squares of at most `pitch` (`ceil(width / pitch)` per direction); slits stop `wall` from the outer wall and holes and keep `wall` of material over them (needs a body at least `start_z + height + wall` = 2.2 mm high) |
| **stress_breakers** | `diameter` 1-2 (1.5), `count` 4, `bottom_margin` 1.5, `top_margin` 1.5, `wall` 1.2, optional `positions` | closed vertical cylinders in an even pattern (2 x 2 at a quarter and three quarters of the footprint for 4), from 1.5 over the local bottom to 1.5 under the local top (read from the mesh); a place without room (wall round it) is left out and said |
| **corrugated** | `depth` 0.5-1.0 (0.6), `width` <= 1.0 (0.8), `pitch` 10, `min_length` 30, `end_margin` 5, `side` outside/inside/both | grooves along flat rectangular vertical walls at least `min_length` long, from the plate to the top; a groove that would leave less than `wall` behind it is left out |

**Tests** (`crates/sf-print/tests/cavity.rs`, 15; `crates/sf-mcp/tests/print_cavity_tools.rs`, 2;
`crates/sf-gui/tests/print_cavity_ui.rs`, real pointer clicks): the slits' volume `h sw ((nx-1)(B-2w) + (ny-1)(A-2w) -
(nx-1)(ny-1) sw^2)`, the same for a disc (strips cut by the inset circle, equal to the kernel's volume within 1e-6),
cylinders `n pi r^2 L`, grooves `depth x width x height`; the body in the file is the body less what was cut
(planar cavities exactly, round ones within the tessellation's 0.5 %); positions as specified; no vertex nearer the
outer wall than `wall`; nothing under 0.5 mm; undo, save, reopen, equal bytes every time, a raft, a colour region.
Mutations: 10 of 10 red in the engine (start height, wall inset, margin, groove wall check, side, bottom height,
warning limit, metadata name, square count, pattern), 3 of 3 in the window.

**Strength loss.** `print.check` (and `print.cavity_list`) give, per body with cavities, `remaining_fraction`: the
share of the cross-section left at the weakest layer (the volume of a 0.05 mm slice of the cut body over that of the
whole body, at the middle of each layer between the heights where a cavity starts or ends), and warn
("needs attention") under **0.8**. It is a geometric measure only: it says nothing about how the slits cut a layer
into islands, or about notches. A 100 x 100 x 5 plate with the default slits keeps 96.5 % (weakest layer at 0.75 mm).

### Seen in Bambu Studio 2.8.2.61 (command line, writer `norse_paracad`, 26 Oct 2026)

Plates written by `print.export`, sliced with `--arrange 0 --slice 0` (Bambu Lab A1 0.4 nozzle, 0.20 mm Standard,
2 walls, 20 % infill, *Slice gap closing radius* 0.049 mm, resolution 0.01; layer height 0.2, line width 0.4), the
G-code read layer by layer (every extrusion drawn at its line width; scripts kept out of the repo). All slice with
"Success.", no warning, `--info` says `manifold = yes` (the enclosed cavity surfaces count as extra "parts").

* **Checkerboard** (100 x 100 x 5, 4 x 4 squares, slits 0.2, 0.4, 0.6 and 0.8 wide): **survives**. In the layers
  whose slice plane is inside the slit (layers 4 and 5, z 0.8 and 1.0, planes 0.7 and 0.9) the slits are open gaps in
  100 % of the sampled points along every slit line, measured 0.20 / 0.40 / 0.59 / 0.77 mm wide, with the slicer
  drawing outer and inner walls round each of the 16 squares (93 outer-wall and 185 inner-wall paths against 5 and 5
  for the same plate without slits). Layer 3 (z 0.4-0.6, plane 0.5) is closed: the slit's floor is exactly at its
  slice plane, so it counts as solid there (the slicer puts a top surface on it, 2200 more top-surface paths); layers
  1 and 2 are whole. The layer over the slit (layer 6) is a bridge across it (0.4 mm slit: 3-6 % of the sampled
  points stay open at 0.05 mm, the gap is bridged almost closed; 0.6 and 0.8: closed). Conclusion: the squares
  separate in **two layers** (2 of the 0.5 mm height; 0.5 mm of slit is 2.5 layers at 0.2), and over them the slicer
  bridges. The slits close only below about twice the *Slice gap closing radius* (0.098 mm); the engine's
  hard lowest width is 0.2 mm, so this was not reached. Use 0.4 mm or more to have a margin for printer tolerances.
* **Stress breakers** (40 x 40 x 20, four cylinders, dia 1.0, 1.5 and 2.0): **survive**. Every layer whose plane is
  between 1.5 and 18.5 mm (84 layers) shows all four holes as open gaps (0.9, 1.4 and 1.9 mm wide, within the line
  width of the diameter) with an outer wall and an inner wall round each: hole perimeters in every layer. The
  sparse infill is hardly interrupted by a 1 mm hole (the infill lines pass beside the wall), so the effect on the
  infill is smaller than the specification assumes; larger or more cylinders interrupt more.
* **Corrugated walls** (60 x 40 x 15, grooves 0.5 x 0.4, 0.6 x 0.8 and 1.0 x 1.0): **survive** in all 75 layers:
  the outer wall's outer edge lies 0.48, 0.58 and 0.98 mm in at the groove centres (the groove depth less the 0.02 mm
  pixel step of the reading) and on the wall plane between them; the control box without grooves has none.
* **Window** (writer `bambu_studio`): the plate with checkerboard slits opens without a dialog and shows the 100 x 100
  plate as a plain block (the slits cannot be seen from outside); the slice was not driven in the window (the
  synthetic mouse and key input did not reach the slicer's canvas; nothing was clicked in Norse ParaCAD), so there is **no
  layer-preview screenshot**. The slicer's settings page shows *Slice gap closing radius* 0.049 mm and *Resolution*
  0.012 mm.
* **Settings that change it**: *Slice gap closing radius* (Quality > Precision, 0.049 mm default: gaps narrower than
  about twice it are closed), *Resolution*, the *wall loops* (a slit narrower than twice the line width has no room for
  its own two walls and then relies on the closing radius), *Bottom/top shell layers* (the first three layers are solid
  anyway), *Detect thin wall* and *Arachne* (not changed), *Layer height* (a 0.5 mm slit is 2 layers at 0.2, 5 at 0.1;
  slits whose floor lies on a slice plane lose a layer).

**Not verified:** nothing was printed: warping is not shown to be reduced by the slits, the stress breakers' effect on
the walls, or the grooves' effect on corners; the slits' effect on strength (no pull test; only the geometric
`remaining_fraction`); other slicers (Orca, Prusa); other printers' profiles; slits under 0.2 mm; bodies with
sloping walls (the wall rule uses the section at the bottom and the top of the slit band); grooves on curved walls
(left alone); a 3MF with the cavity shells read by another slicer (they are closed inner surfaces of one mesh).

## Not built, not verified

* Not built: interface bands on tops that are not level (comb, tunnel block, tree tips are cut where they are
  within the band of their highest point only; not tested); supports standing on a raft (they
  stand on the plate; the check says when they touch it). The tree is a first version: one hub per tree (no merging in
  several levels), level branch sections (a leaning cylinder, not a curved organic branch), no
  branch that bends round the model; the suggestion groups contacts by distance only. The comb's
  and the tunnel block's tops follow the model in steps of `cell` (1 mm; a column under a slope
  keeps the gap at its highest corner, so the air over the rest of its top is more), and a
  comb's lamellae near the rim of a dome stand free down to the 1 mm block floor.
* Supports put by hand may touch each other (warned, not refused; `print.check` says the print
  is not ready); they are made against their own body only, and `print.check` reports one that
  touches another body.
* Not verified: printing the result (tine break-off, foot adhesion, the 0.2 mm air under a
  0.2 mm layer), other slicers (Orca and Prusa are not installed on this machine), other
  printers' presets, other Bambu Studio versions. The slicer's "floating cantilever" warning
  stays: a support object is a printed part to the slicer.
