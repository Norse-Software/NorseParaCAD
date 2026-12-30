# Sculpt API for the Sculpt tab (engine side)

Everything is a command (`Live::command`, answers in `Shell::answered`) plus the `Scene`
(`sf-bridge`). All numbers are millimetres, Z up. Registry: `sf_mcp::build_registry()` already
installs the body support (`sf_sculpt_brep::install()`), so call nothing else.

## 1. Scene: `Scene::sculpts: Vec<sf_bridge::sculpt::SculptView>`

Built with the rest of the scene (so it is refreshed whenever the document changes, also by an
agent, undo or a rebuilt body). Empty for documents that are not parts or have no sculpts.

```rust
pub struct SculptView {
    pub name: String,             // the `sculpt` argument of every command
    pub body: Option<String>,     // body of the part the skin hangs on (None for box/cylinder/sphere)
    pub frame: String,            // "box" | "cylinder" | "sphere" | "body"
    pub revision: u64,            // same mesh => same revision: upload only when it changes
    pub positions: Vec<[f32; 3]>, // the evaluated skin (frame + visible layers), live vertices only
    pub normals: Vec<[f32; 3]>,   // unit, area weighted, same index as positions
    pub heat: Vec<f32>,           // stretch ratio per vertex, 1.0 = untouched, 2.0 = edge twice as long
    pub anchors: Vec<[u32; 3]>,   // anchor of each vertex (what the commands call a place)
    pub params: Vec<[f64; 3]>,    // frame parameter of each vertex (box: unit cube, body: [face,u,v])
    pub triangles: Vec<[u32; 3]>, // indices into the vertex arrays, wound outwards
    pub loose: Vec<SculptLoose>,  // { layer, anchor, position } offsets whose place has gone
    pub layers: Vec<SculptLayer>, // { name, mode, weight, visible, offsets, strokes, loose, masked }
    pub masks: Vec<SculptMask>,   // { layer, values: Vec<f32> } per vertex, only layers that have a mask
    pub volume: f64,
    pub error: Option<String>,    // e.g. the body is gone; the mesh is then empty
}
```

`mode` is `keep_depth`, `keep_proportions` or `free`. The heat map is relative to the frame the
layers were made on (it resets when the whole sculpt is re-baked or retargeted).

### Picking

```rust
let hit: Option<SculptPick> = scene.pick_sculpt(ray_origin_mm, ray_dir);   // or sf_bridge::sculpt::pick(&scene.sculpts, o, d)
// SculptPick { sculpt: String, index: usize, point: [f64;3], normal: [f64;3], distance: f64,
//              triangle: usize, anchor: [u32;3], param: [f64;3] }
```

`point` is on the evaluated skin (back faces count). Send it to the stroke as `at_point`;
`anchor`/`param` are the nearest vertex of the hit triangle (use `anchor` for `sculpt.loose_*`).

## 2. Commands

All take optional `doc` and `sculpt` (the only sculpt of the document when left out).

### `sculpt.create`

Box/cylinder/sphere (as before): `{"name":"vase","shape":"cylinder","radius":30,"height":80,"resolution":24}`.
A real body of the open part (new):

```json
{"name":"skin","frame":{"kind":"body","body":"Solid1"},"resolution":16}
```

`body` is the body name (as `part.surfaces` names them) or its number; it may be left out when
the part has one body. `resolution` = cells along the longest side of the body (1..96).
Give `shape` or `frame`, not both. Answer: summary with `frame:{"shape":"body","body":..,"edge_mm":..,"faces":..}`,
`anchors`, `triangles`, `volume`, `layers`. The sculpt is stored in `extra/sculpt.json`
(binding to the body: face references, skin points, triangles); a saved file reopens and
re-binds to the rebuilt body. When the part is rebuilt (`param.set`, features) the skin follows
by itself; `sculpt.resize_frame` is refused for a body (`not_for_a_body`). Offsets on faces that
vanish become loose (`sculpt.loose_list`, `sculpt.loose_reattach`, `sculpt.loose_delete`).

In memory the sculpts are kept as typed data, not JSON: the JSON of `extra/sculpt.json` is made
only when the document is saved (same file format as before). `sculpt.stroke`, `sculpt.strokes`
and `sculpt.mask_set` keep only the anchors they changed as their undo step (old and new
offset, base and mask, and the strokes they added); every other command's undo step is the
document as it was. `volume_before`, `volume` and `volume_change` are the same numbers, to the
bit, as a full evaluation of the mesh gives.

Bodies that touch each other (a second box made as a new body on top of the first) carry ONE
skin over their union: any of them names it, and `body` may be left out when all bodies of the
part touch. A feature that is added and changes the shape of the body (a box joined on top, even
with the same footprint, so that every face is found again) makes a new skin over the new body;
the sculpt stays where it was on the surface that is still outer surface, and what lay on a face
that is inside the body now is gone. Editing a dimension of an existing feature is not that: the
skin follows the faces and the sculpt is stretched with them.

### `sculpt.stroke`

```json
{"layer":"dents","at_point":[30,20,10],"radius":8,"depth":-2,
 "brush":{"kind":"draw","falloff":"smooth","strength":1.0},
 "symmetry":{"mirror":["x"],"radial":6,"radial_axis":"z"},
 "drag":[0,0,0]}
```

* Where: exactly one of `at_point` (world point; alias `point`; moved to the nearest place on the
  frame; use the pick's `point`) or `centre` (frame parameter; box `[0.5,0.5,1]`, body
  `[face,u,v]`).
* `radius` mm (required). `depth` mm along the surface normal (needed by `draw` and `inflate`,
  negative cuts in). `drag` vector mm (needed by `grab`, optional for `draw`).
* `brush.kind`: `draw` (default), `smooth`, `pinch`, `inflate`, `flatten`, `grab`.
  `draw`/`grab`/`pinch` are stored as strokes (a `sculpt.retarget` replays them); `smooth`
  (Laplacian on the layer's offsets), `inflate` (along each vertex's own normal on the shape as
  it is), `flatten` (towards the average plane under the brush) are baked into the offsets.
* `brush.falloff`: `smooth` (default), `linear`, `sharp`, `constant`. `brush.strength` 0..1 (default 1).
* `symmetry.mirror`: any of `"x"`,`"y"`,`"z"` (mirror planes through the middle of the frame's
  bounding box; two axes = four strokes). `symmetry.radial`: N-fold turns (2..64) about
  `radial_axis` (default `z`). Strokes on a plane of symmetry are not doubled.
* The mask of the layer multiplies every stroke (0 = untouched).
* Answer: the sculpt summary plus `stroke: {layer, kind, centre, affected_anchors, instances,
  volume_before, volume_change, strokes_on_layer}`.

### `sculpt.mask_set`

Example: `{"layer":"dents","action":"set","point":[20,20,10],"radius":8,"value":0,"falloff":"constant"}`.
`action`: `set` (ball by `centre`/`point` + `radius`, or the whole skin when none is given; `value`
0..1, default 0; `falloff` default `constant`), `invert` (every point 1 - mask), `clear`.
Answer: `{changed, masked, anchors, mask_min, mask_max, layer}`. The mask is in the Scene as
`SculptView::masks` (per vertex, 0 protected .. 1 free); `layers[i].masked` counts masked points.

### `sculpt.heat`

`{"threshold":1.5,"limit":100}` -> `{"summary":{"anchors","max_ratio","mean_ratio","threshold","anchors_above"},
"above":[{"anchor":[..],"ratio":2.5,"position":[x,y,z]}, ...],"truncated":false}` (hottest first).
The per-vertex ratios are `SculptView::heat`.

### Unchanged but relevant

`sculpt.layer_add|layer_remove|layer_rename|layer_set_weight|layer_set_visible|layer_set_mode`,
`sculpt.resize_frame` (box/cylinder/sphere only; answers with stretch numbers),
`sculpt.rebake|retarget` (`{"layer":..,"centre"|"point":..,"radius":..}`, or the whole sculpt),
`sculpt.remesh {"resolution":n}` (works for bodies: the skin is made anew from the body and the
layers, masks included, are carried over by position),
`sculpt.voxel_remesh {"resolution":n}` (body sculpts only; `n` voxels along the longest side,
4 to 192: an even skin over the union of everything inside the sculpted shape, so overlapping
parts melt into one; the new skin is anchored to the body again and the layers are carried
over), `sculpt.mesh`, `sculpt.health`,
`sculpt.delete`, `sculpt.list`. Every write is one undo step.

Errors are `{ok:false, error:{code,message,hint}}`; useful codes: `unknown_body`,
`not_for_a_body`, `not_on_surface`, `invalid_input`, `unknown_layer`, `no_sculpt`.

## 3. New in F14.4a (final polish of the engine)

* **`sculpt.health`** also answers with `thin_triangles` (numbers of triangles with a wall thinner than `min_wall`; `null`
  when the thickness check was skipped for too many triangles) and `overhang_triangles` (triangles that need support).
  The numbers are indices into `triangles` from `sculpt.mesh`, in the same order as `SculptView::triangles`.
  The counts the window uses are unchanged: `wall_thickness.thin_triangles` and `overhang.triangles` are numbers.
* **`sculpt.strokes`** `{"strokes": [ ...up to 5000... ]}`: each element has the fields of `sculpt.stroke` without
  `doc`/`sculpt`. One undo step and one rebuild; the strokes are applied in order. One bad stroke does nothing and
  the error begins with `Stroke <n>: ` (n from 0). Reply: the summary plus `strokes: {count, affected_anchors,
  instances, volume_before, volume_change}`. Measurement (debug build): 240 strokes on a sphere 5.8 s as one command each
  against 0.03 s in one command; 219 shells on the body skin of the figure about 90 s against 0.4 s.
* **`sculpt.mesh`**: `overwrite` (default `false`): a file that exists (also the `.mtl` of an OBJ) gives the error
  `file_exists`. `material` `{name, colour [r,g,b], metallic, roughness}` (all optional, 0..1) is written to OBJ
  (`.mtl`) and GLB; STL and 3MF have no materials (the reply has a warning).
* **`sculpt.resize_frame`** on a body skin gives `not_for_a_body` and the hint mentions `param.set` and
  `feature.update`. Not supported: uniform scaling of body skins (the parameters are the way).
* **The heat map** is now the largest principal stretch (singular value) in each triangle, and a point gets the largest of
  the triangles that meet there (before: the worst edge at the point, which gave stripes on long sides). A face stretched
  to double length in one direction is 2 at all points. Triangles with a corner on a removed face do not count
  (also in the reply from `sculpt.resize_frame`).
* **Inflate** moves the points along the normal blended towards the average normal under the brush (weight =
  fall-off: in the middle of the brush the whole area follows the average normal, at the edge its own normal). Before, the
  points shrank towards the middle of a bowl (concave shape), and the middle became a spike.

## 4. New in F14.5a

* **Points near holes:** when a body skin follows a body that changes size, a point that would end up outside the trimmed face (in a hole, outside a rounded corner) is set to the nearest point of the face. The depth of the layers follows the normal there.
* **The Sculpt tab** sends waiting touches as one `sculpt.strokes` (up to 5000), otherwise `sculpt.stroke`. An error in one stroke gives the error `Stroke <n>: ...` and does nothing for the whole group.
* **Thin walls and overhangs** are painted by the tab from `thin_triangles` and `overhang_triangles` in the reply from `sculpt.health`; the lists apply to the picture (`SculptView::revision`) the check was run for.

## 5. Compound bodies and brushes that stop at surfaces

* **One skin over bodies that touch or overlap.** A wing made as a new body that pokes into the
  body, a beak sunk into the head: the skin is made on the union of the group (the solids of each
  body fused too), so it is one closed surface without inner walls. Any member names it. Every
  reply with the sculpt summary has `covers: [body names]` for a skin on a body (the body itself
  among them) and `not_fused: [...]` when the union of touching bodies failed (each then keeps a
  skin of its own). `SculptView::covers` carries the same list; the window draws the covered
  bodies without faces or edges (their number and name stay, for the tree and the selection), and
  realistic pictures leave them out too (`PartSkinMesh::covers`). An assembly finds the skins of
  its components on the same union. `sculpt.remesh` makes the skin anew over the union, and a
  part moved into a sculpted body later joins its skin (a new skin, the sculpt carried over).
* **Brushes stop at surfaces.** `brush.collide` (default `true`, in `sculpt.stroke` and in each item
  of `sculpt.strokes`): a stroke that would make two triangles of the skin cross, or turn a
  triangle inside out, is made only as far as it can go without that (the share is found from
  1/8 upwards and then halved five times). Crossings that were there before do not stop it. The
  `stroke` reply has `stopped` (bool) and `kept` (the share of the strength, 1 when not held
  back); the `strokes` reply has `stopped` (how many strokes were held back) and `kept` (the
  smallest share). A stored stroke keeps the share it got, so a retarget makes the same shape.
  `false` makes the stroke in full. The Sculpt tab has a **Stop at surfaces** tick box (on).
