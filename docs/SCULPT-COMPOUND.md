# Sculpt on compound bodies: one skin, remesh, collisions (design note)

Internal working note for the sculpt engine (`sf-sculpt`, `sf-sculpt-brep`, the Sculpt tab).
It answers three findings from testing a figure made of several bodies that poke into each other
(a body with wings, beak and tail):

1. the parts keep their inner geometry inside the skin;
2. `sculpt.remesh` does not weld the parts into one volume;
3. outer surfaces pass through each other while sculpting and make self-crossing triangles.

## What the engine already did, and what was really wrong

* `sf-sculpt-brep::install::bodies` already groups the bodies of a part that touch or overlap and
  gives every member the B-rep union (`fuse_all` + `unify`) as the shape its skin is made on. The
  skin is meshed from the faces of that union, so the inner walls are not part of it and the
  skin is one closed surface. `sculpt.remesh` on a body skin makes the skin anew from the same
  union, so it fuses too.
* The window did not know which bodies a skin covers. `show_skins` put the skin in the place of
  the one body the sculpt names and left every other body of the group drawn as CAD faces and
  edges. The wings were therefore still seen, inside and through the skin, which looks exactly
  like "no common skin" and like a remesh that does not fuse.
* Two gaps in the engine: a body that is itself several overlapping solids was not fused, and a
  union that fails fell back to the separate bodies without saying so.
* No brush looked at the rest of the skin: a stroke could push a surface through another one.

## Decisions

### 1. One outer skin (B-rep union first)

The union stays on the B-rep side (exact, keeps the link to the CAD faces that "3D Model is the
boss" needs; a voxel skin would lose the faces the layers are anchored to).

* `bodies` fuses the solids of each body and the bodies of each touching group; the result is
  checked (one solid per connected group). `BrepFrame` keeps the names of the bodies its skin
  covers (`Frame::covers`).
* The summary of every sculpt command on a body skin says `covers: [...]`; the scene has
  `SculptView::covers`; the window hides every covered body (no faces, no edges), keeping its
  number and name so the tree and the selection keep working.
* A union that fails is reported in the summary (`fused: false` with the bodies it could not
  fuse) instead of being silent.

### 2. Remesh fuses

`sculpt.remesh` already rebinds to the union; it now reports `covers`. A sculpt made while a
part was apart and a part moved into the body afterwards gets a new skin over the union (the
existing "grow" path: new faces). Tests cover both.

Not built: a voxel remesh of the sculpted shape itself (see `KNOWN-LIMITS.md`).

### 3. Collisions: brushes stop at surfaces

A stroke is checked before it is kept (`brush.collide`, default on, in the command and in the
tab). The check works on the evaluated skin (bare frame plus visible layers):

* Only the anchors under the brush can move (every brush weights by the fall-off of the bare
  distance to the centre), so only their triangles are tested, against the triangles whose box
  meets the box of the moved ones.
* A defect is a pair of triangles that crosses after the stroke and did not before (pairs that
  share a corner are tested on the edges opposite the shared corner), or a moved triangle whose
  normal turns round.
* The stroke is tried at full strength; if it makes a defect it is tried at 1/8, 2/8, ... of its
  strength until the first defect, then bisected (5 steps) between the last good and the first
  bad step, and kept at the last good strength (0 = the stroke does nothing). Every brush is
  linear or monotone in its strength, and a stored stroke (draw, grab, pinch) is stored with the
  reduced strength, so a replay gives the same result.
* Each symmetry instance is limited on its own.
* The reply says how many strokes were stopped and the fraction kept.

Detection for what is already there: `sculpt.health` already counts self-crossing triangle
pairs (`self_intersections`).

## Testing (independent oracles)

* Volumes of unions in closed form: box with a box wing poking in (exact), two equal spheres
  (lens formula), sphere with a cylinder from the centre out through the top (spherical
  cylinder cap formula).
* Closed and oriented: every edge used twice, once each way.
* No inner material: no skin vertex lies strictly inside any of the bodies (closed-form
  inside tests of spheres, cylinders and boxes).
* No self-crossings: a separating-axis triangle-triangle test written in the test (17 axes,
  strict overlap), different from the segment test the engine uses.
* Collisions: a thin plate pushed through itself, a grab of one part into another; the oracle
  finds crossings without `collide`, none with it, and the stroke still went most of the way.
* Mutation checks on the fusing, on the covering list and on the collision limiter.
