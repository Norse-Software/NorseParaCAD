# Print preparation: gap check against the pre-slicer specification

*Written 26 Oct 2026 by reading the pre-slicer specification (`preslicer.md`) (all of it) and
`funksjoner_og_ui.md` points 2.1 to 2.3 (and 1.3, which sends a sculpt to the pre-slicer) line by
line against what is built: [PRINT.md](PRINT.md), [PRINT-SUPPORT.md](PRINT-SUPPORT.md), the
`print.*` commands in `crates/sf-print`, and the Print tab and its windows in `crates/sf-gui`
(`printui.rs`, `printsupport.rs`, `printcolour.rs`, `printview.rs`). The code was read, not run in
a real window; "built" means a command, a window control and a test exist, and the entry says
which. Nothing here was printed.*

Status: **built** (as asked), **partly** (works, something asked for is missing), **not built**,
**differs** (built another way; the reason is given).

Short names: *Supports window* = Print tab > Supports; *Print window* = Print tab > Print Setup
or Filament; "slot" = filament slot (a display colour and an index, never a plastic type).

## preslicer.md 1 and 2: vision and filament slots

| Req. | What the specification asks for | Status | Where |
|---|---|---|---|
| 1 | Own smart supports, anti-warp parts and multi-material zones before the slicer | built | whole `sf-print` crate, `print.*` and `print_*` MCP tools |
| 2 | Filament 1..N with clear display colours, no plastic type | partly | model: 16 slots, named, `#RRGGBB` (`print.set_colour`); the Print window offers slots 1 to 8 (`SLOTS`) and eight named colours, as combos per body, not a panel of "Filament 1 .. 8" buttons |
| 2 | 3MF with `pid`/`pindex` or sub-meshes per slot so the slicer puts each part on the right filament | built | `print.export`: core `basematerials`, `pid`/`pindex`, plus the slicer's `extruder` per object (writer `bambu_studio`, default) |
| 2 | Per-triangle `paint_color` as an alternative | differs | not written. Tux decided (F16.7) that a colour zone is a separate solid and its own object; the cut is exact (kernel booleans), no triangle painting |
| 2 | "or send directly to Bambu Studio" | not built | only the file is written (`print.export`, Export 3MF); no launch of the slicer |
| 2 | Tool panel with Filament 1..8 and three modes | partly | Print window, section "Filament / Colour regions" (`print.region_add`): see the next three rows |
| 2.1 | Body / feature fill: click a body to set its slot | built | slot combo per body (`print.set_colour` `body`+`slot`); mode *Whole body* |
| 2.2 | Face fill: B-Rep face or connected mesh region within an angle | partly | mode *Faces*: B-Rep faces picked in the 3D view with `angle_deg` to neighbouring faces and a skin `depth`. A region inside one smooth face and mesh (sculpt) regions are not split. Faces can only be picked with "Show on plate" off |
| 2.3 | Brush, or a height range (Z layers) | partly | height range built (mode *Height*, `from`/`to` mm above the plate, follows the turn). Brush built 26 Oct 2026 (mode *Brush*, `print.region_stroke_add`, Paint/Erase in the window; exact on flat faces, approximate on curved, see PRINT.md) |
| 2.3 (sic, "AMS Zero-Gap") | Toggle on all supports and rafts: top 2 contact layers in their own slot, Z clearance 0.2 to 0.0 | partly | `print.region_interface` with `target` `supports`/`raft`; switch *Zero-gap interface on the supports* (Supports window) and the *Zero gap* box in the Print window; `layers` default 2, `layer_height` 0.2, own slot (*Interface slot*). It works **per support** (a *Zero gap* box in each row of the list, `print.support_set` `interface`, 26 Oct 2026) with the body switch as the "all" shortcut; bands are cut where the tops are level, others only at the highest point (not tested) |

## preslicer.md 3: supports and orientation

| Req. | What the specification asks for | Status | Where |
|---|---|---|---|
| 3 rule | No blind "45 degree auto-tilt"; the user orients (gizmo or Lay on Face); drop-to-bed keeps Z_min = 0 | partly | drop-to-bed always (`place.rs`: lowest point at Z = 0); *Lay Flat* button / `print.orient face`; turns by typed `print.orient` and the buttons Turn X/Y/Z +90 and Reset. **No rotation gizmo** in the 3D view. Auto-tilt deliberately not built |
| 3.1 | Shark fin dragged from the toolbar onto the plate, then placed under the overhang | built | a type button pressed and **dragged onto the model** shows a live ghost snapped under the pointer and places it on release (`print.support_add` `near`); a click on the button and then on the model works too; Esc stops; the suggestion places them too. Not tried in a real window |
| 3.1 | Auto-snap to the underside with 0.2 mm clearance by rays up and along the fin plane | built | the anchor is found against the model; `gap` default 0.2, measured in space (triangle to triangle), see "The gap rule" in PRINT-SUPPORT.md |
| 3.1 | Move in XY and scale height, length, width with gizmo handles; contour follows live | built | dragging the support in the 3D view moves it with a live ghost (the engine remakes it against the model at most every 100 ms); handles on the selected one: round = direction (Shift: 15 degree steps), square = fin length, with the value shown; also fields. Not tried in a real window |
| 3.1 | Ridge 0.8 to 1.2 mm; elliptical foot 0.4 to 0.6 mm | built | `thickness` default 1.0, `foot_height` 0.5, elliptical foot (`foot_width` 6, `foot_margin` 1.5) |
| 3.1 | Tines horizontal, 0.5 mm high, 0.5 to 1.0 wide, air between; never upright posts on sloping faces | built | `tine_height` 0.5, `tine_width` 0.8, `tine_gap` 0.6; each tine level, stepping down under a slope (tested at 15 degrees) |
| 3.2 | Thumbtack: drag under a tip, snaps to the lowest local point or the chosen face, scalable | partly | drag or click snaps to the face under the pointer (live ghost); the suggestion uses the lowest point; square handle sets the foot diameter; no snap to the lowest local point |
| 3.2 | Single or Cluster / Multi | built | `count` (1 to 9, `spacing` apart) on one foot; the suggestion chooses by area |
| 3.2 | Foot dia 8 to 15, height 0.4 to 0.6, stem dia 2.0 to 3.0, cone tip dia 0.5 to 0.8, stopping 0.15 to 0.20 under the point | built | `foot_diameter` 10, `foot_height` 0.5, `stem_diameter` 2.5, `tip_diameter` 0.6; default `gap` 0.2 (0.15 to 0.18 by setting it) |
| 3.3 | Tunnel / bridge: contoured block, Z clearance 0.2, XY clearance 0.3 | built | `tunnel` (fitted to the walls on the plate; `gap` 0.2, `side_gap` 0.3); the suggestion makes one under a level bridge with walls on both sides |
| 3.3 | Removal: Labeled ("Support" + screwdriver slot), Crushable (thin walls, diamond hole), Twistable (hex column) | built | `removal` `labeled`/`crushable`/`twistable` (and `plain`); *Removal* combo in the Supports window; checked in the slicer's layer view |
| 3.3 | Click an interior cavity or a bridge to fill it | partly | click under a bridge underside (any face with model over it); there is no special "cavity" picking |
| 3.4 | Support comb for arches, domes, spheres: contoured block, top 3 to 5 mm split into lamellae 0.8 to 1.0 thick with 0.6 to 1.0 air, cross grip holes | built | `comb` (`depth` 4, `lamella` 0.9, `lamella_gap` 0.8, grip holes every 10 mm); the suggestion puts one under a dome/arch whose faces spread 20 degrees or more; scaled by `length`/`width` fields |
| 3.5.1 | Standard mouse ear: dia 10 to 15, 0.20 to 0.32 high, ideally with a 0.5 mm chamfer so it breaks 0.3 mm inside | built (26 Oct 2026) | disc `diameter` 12, `height` 0.24 round a corner (click a corner, or auto-detect corners under `corner_angle` 100 degrees); `chamfer: true` (box *with chamfer*, enabled with Mouse ears) chamfers the model's two corner edges 0.5 x 45 degrees and the ear fills it. *Chamfer with brim* stays a separate switch |
| 3.5.2 | Sprue ear: disc dia 10 to 12, 0.2 high, outside the tip, channel 1.5 to 2.0 wide | built | `sprue_ear` (`diameter` 11, `height` 0.2, `sprue_width` 1.8, `sprue_length` 3); switch *Sprue mouse ear* makes Suggest use it |
| 3.6 | Auto tree support above a chosen angle (45 degrees), organic branches | partly | `tree` (switch *Tree support*, angle = *Overhang (deg)*). First version: one hub per tree, straight leaning branches, no merging in levels, no bending round the model |

## preslicer.md 4: auto toggles (On / Off)

| Req. | What the specification asks for | Status | Where |
|---|---|---|---|
| 4 | A switch panel; one click on/off; result visible on the model | partly | the Supports window has the switches; *Show on plate* draws the result (brim, raft, supports in slot colours). The three cavity toggles are live On/Off switches marked "experimental" (`CAVITY_SWITCHES` in `printsupport.rs`, 26 Oct 2026), each with a parameter panel, and *Show cuts* (section or x-ray) makes the slits and grooves visible (`printcavity.rs`) |
| 1 | Chamfer 0.5 x 45 degrees on every edge on the plate | built | `print.chamfer_brim` `chamfer` 0.5 (exact solid, outer wires only); switch *Chamfer with brim* |
| 1 | Brim 0.2 high, meeting the model 0.3 inside the outer wall; breaks off as a zipper | built | `brim_height` 0.2, `brim_width` 5; volume and 0.3 mm line tested by formula; seen in the slicer |
| 1 | Brim as round mouse ears or a "Single Shape Pad" carrying the text "Remove" | built (26 Oct 2026) | *Brim mode* Ring / Mouse ears / Single pad (`mode`); the pad has "Remove" pressed 0.1 mm in, left out where it does not fit; whether the word survives a 0.2 mm first layer is not verified |
| 2 | **Sub-Surface Checkerboard Relief**: layers 1 to 2 whole, then a grid of slits 0.4 to 0.8 wide, 0.5 high, 20 to 25 mm apart inside the model | built (experimental, 26 Oct 2026) | `print.cavity_add` `checkerboard`; slices open in Bambu Studio (2 layers), not printed; PRINT-SUPPORT.md |
| 3 | Anti-warp raft: rounded raft, 0.2 air gap, dia 1.0 x 0.2 zipper struts under the outer corners, circle + X cut-out 0.2 deep in the first layer | built | `print.raft` `anti_warp` (`margin` 3, `gap` 0.2, struts dia 1.0 as high as the gap, cut-out circle + four arms 0.2 deep); G-code read layer by layer in the slicer. The program lifts the body onto the raft |
| 4 | Velcro raft: rigid 3 to 5 mm raft, ribs 0.4 to 0.5 wide meeting the model (or 0.1 clearance) | built | `print.raft` `velcro` (`thickness` 4, `rib_width` 0.45, `rib_height` 1.0, `gap` 0, settable to 0.1) |
| 5 | **Infill Stress Breakers**: four hidden vertical cylinders dia 1 to 2 inside thick parts | built (experimental, 26 Oct 2026) | `stress_breakers`; hole perimeters in all layers in Bambu Studio, not printed |
| 6 | **Corrugated / indented sidewalls**: relief grooves 0.5 to 1.0 deep, 1.0 wide or less, in long straight walls | built (experimental, 26 Oct 2026) | `corrugated`; grooves in the outer wall in all layers in Bambu Studio, not printed |

## funksjoner_og_ui.md 2.x (and 1.3)

| Req. | What the specification asks for | Status | Where |
|---|---|---|---|
| 2.1 | A visual library of support components dragged onto the plate | differs | a *Place* toolbar (Shark Fin, Thumbtack, Mouse Ear, Pillar, Brim, Support Comb, Tunnel Block, Sprue Ear, Tree) with drag-from-the-toolbar (live ghost), click-to-place and drag-to-move |
| 2.1 | Fin and thumbtack scaled with a gizmo while staying snapped | built | see 3.1 and 3.2 above (handles on the selected support; ghost while dragging; fin length, foot diameter, ear and pillar diameter, comb and tunnel width) |
| 2.1 | Thumbtack quick choice Single / Cluster | partly | `count` field; no one-click Single / Cluster choice |
| 2.1 | Mouse ears: click sharp bottom corners or auto-detect; sprue variant | built | click snaps to the nearest corner; *Mouse ears* switch for Suggest |
| 2.1 | Auto tree button | built | *Tree* tool and *Tree support* switch |
| 2.2 | Side panel with all seven On/Off switches | partly | four built (chamfer with brim, anti-warp raft, velcro raft, zero-gap), the three cavity switches (checkerboard, stress breakers, corrugated walls) built and marked experimental (26 Oct 2026). The raft and chamfer switches act on every body on the plate at once (no per-body switch in the panel; the commands are per body) |
| 2.3 | Panel Filament 1..5.. : click bodies, faces, or paint zones | partly | see preslicer 2 above (bodies, faces, height and brush built) |
| 1.3 | A sculpted model (the artist) is exported to the pre-slicer | built (26 Oct 2026) | per body "Use sculpt shape" (default on when the body has a sculpt): the check, placing, supports and the 3MF use the sculpted mesh; colour regions, interface, chamfer with brim and raft stay on the CAD solid and are left out for a sculpted body (PRINT.md, "Use sculpt shape") |

## Further gaps found while reading (not in the specification's text, but they decide how well it works)

* The print check **does not run by itself** after a parameter change (F16.2 says so; the window
  needs "Print Check" pressed). It now gives a three-level headline (Ready / Needs attention /
  Stopped).
* Only the bodies of **one part** go on the plate; assemblies are not on it yet.
* **Slicers:** only Bambu Studio 2.8.2.61 was ever checked (GUI, and the command line with
  writer `norse_paracad`). Orca and Prusa were never opened; `Slic3r_PE_model.config` is written but
  unchecked. Nothing has been printed.
* Supports are **separate printed parts** to the slicer, so it still warns "floating cantilever"
  for the model; that cannot be silenced from our side with a core 3MF.
* The suggestion for a body whose overhang starts at the plate (a cylinder on its side) now
  puts fins along the contact line (26 Oct 2026); a strip lower than 1.5 mm over the plate is
  left and counted as not held by `print.check`.

## What I would build next, in this order

1. **Greyed switches for the three missing toggles** (checkerboard, stress breakers, corrugated
   walls) in the Supports window, with a tip saying "not built yet, experimental". Tiny, and
   The user sees the whole list from the specification instead of four of seven.
2. **Rotation gizmo and scale handles with a live contour** (3.1, 2.1): the two interaction
   gaps she mentions most ("scale while it stays snapped", "orient with a gizmo"). The engine
   already remakes against the model; the work is in the 3D view (handles, remake while
   dragging within the time budget, final remake on release).
3. **Brush for filament zones** (2.3): built 26 Oct 2026 as a region mode (separate solids, strokes kept as parameters); see PRINT.md.
4. **F16.10k, the three hidden cavity toggles**, as "experimental". A slicer test bed now exists
   (Bambu Studio CLI with writer `norse_paracad` slices and the G-code can be read layer by layer, as
   done for the rafts), so the slits can be checked for surviving before they are offered.
5. **Zero-gap per support** (not per body) and bands on non-level tops (comb, tunnel block,
   tree tips).
6. **"Remove" pad / ears-as-brim** for toggle 1, and the optional 0.5 mm chamfer on a mouse ear.
7. **The check by itself** on parameter changes (debounce, quiet marker), then **assemblies** and
   **sculpt skins** on the plate (1.3).
8. **Direct send to Bambu Studio** and checks in Orca and Prusa once installed.

## What needs an answer

1. **Brush:** is a free brush on the surface needed, or are height ranges and face fills enough?
   A brush on a mesh gives ragged zone edges; as separate solids it needs a cut along triangle
   edges. Does she want that, or smoothed zones?
2. **Direct send:** should "Send to Bambu Studio" open the slicer with the file, or is saving the
   `.3mf` enough? And which other slicers first (Orca, Prusa)? This question has been open since
   F16 started.
3. **Toggle 1:** what exactly is the "Single Shape Pad" with "Remove": engraved or raised text,
   which size, and is it instead of the ring brim or an option next to it?
4. **Zero-gap:** per support or per body? Which slot should the contact layers get by default
   (the next free slot)? Should the number of layers (2) and the gap (0.0) be shown in the panel?
5. **Mouse ear:** should it get the 0.5 mm chamfer automatically ("helst kombinert")?
6. **Cavity toggles (2, 5, 6):** OK to ship them as "experimental" with a note on the slicer's
   gap-closing, and can she send one sample that warps today (a photo and the model) to test
   against?
7. **Drag from the toolbar:** is click-to-place acceptable, or must it be a true drag of the
   component onto the plate?
8. **Sculpts on the plate (1.3):** should the sculpted skin be printed as the body, or should the
   CAD body stay the print body with the sculpt as a visual layer?
