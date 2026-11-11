# Print preparation (F16, the "pre-slicer")

Norse ParaCAD gets a part ready for a real slicer. **It is not a slicer**: it makes no layers, no
toolpaths and no machine code. What it owns is where the bodies stand on the build plate, how
they are turned, which filament slot (display colour) each body is printed in, whether a body is
a model or a support, a print check of the bodies as they stand, and a 3MF file with one object
per body that a slicer opens.

Everything lives in the crate `sf-print` (pure logic, no GUI) and is a command (`print.*`) in the
shared registry, so the window, agents and the MCP tools (`print_*`) do the same thing.

## The recipe

The recipe of a part is kept in the document as `extra/print.json` (like the sculpts and the
animations), so undo, redo and save carry it and a file without it opens as before. It holds:

* the **plate**: width (X), depth (Y), height (Z) in mm; default 256 x 256 x 256;
* the **filament slots** 1 to 16, each with a name and a display colour (`#RRGGBB`); four by
  default. Which plastic is in a slot is the slicer's business;
* per body (by its name in the part): `include` (on the plate and in the file), `role`
  (`model` or `support`), `slot`, `rotation` (a 3 x 3 rotation about the model origin) and `at`
  (the middle of its footprint on the plate, or the automatic layout).

Plate coordinates: mm, origin at the front left corner, X right, Y back, Z up. A body is turned,
then **dropped onto the plate** (its lowest point at Z = 0, always: no body is ever below or
floating above the plate), then moved so the middle of its footprint is at `at`. Bodies without a
place are laid out in a row across the middle of the plate with 10 mm gaps.

## Commands

| Command | What it does |
|---|---|
| `print.create` | Start the recipe (optional `plate`). Refused if there is one (`print_exists`). |
| `print.get` | The recipe and where every body stands (footprint, height, translation); `exists: false` and the defaults when there is none; `missing` lists bodies the recipe names that the part no longer has. |
| `print.list` | Bodies with role, slot and colour, and the slots. |
| `print.set_plate` | `width`, `depth`, `height`, `shape` (`rectangle`/`round`), `front` (`south`/`north`/`east`/`west`). |
| `print.bed_list` / `print.bed_save` / `print.bed_delete` / `print.bed_use` | Bed profiles (below). |
| `print.place` | `at` [x, y], `auto: true`, `include`. |
| `print.orient` | One of `rotate` [x, y, z] degrees (on top of the present turn, about the plate's axes, X then Y then Z), `set` [x, y, z] (from the body as modelled), `reset`, `face` (lay flat on that face: `index`, `near` or `where`, as `model.faces`), `down` (a direction of the body that is to point down). |
| `print.set_colour` | `body` + `slot` sets the body's slot; `colour` and `name` change a slot. |
| `print.set_role` | `model` or `support`. |
| `print.clear` | Remove the recipe (undo brings it back). |
| `print.check` | The print check (below). |
| `print.export` | Write the 3MF (below); `plate` or `all: true` with several plates. |
| `print.plate_add` / `print.plate_remove` / `print.plate_list` / `print.plate_set` / `print.assign` | Several plates (below). |

Write commands create the recipe with the defaults when the part has none. A body is named with
`body`; it may be left out when the part has one body. The command that writes the 3MF is called
`print.export` (not `print.export_3mf`): command names may not contain digits.

## Print check (`print.check`)

The check reuses the mesh checks of `sculpt.health` (`sf_sculpt::export`) on each body as it
stands on the plate (turned and dropped):

* mesh health: closed (`watertight`), crossings (`self_intersections`), tiny triangles (no area);
* **overhang**: faces that point down more than `max_overhang_angle` (default 45 degrees from the
  vertical) allows, not counting faces that rest on the plate (Z = 0, within 1e-4 mm). It depends
  on the turn, which is why it is measured after placing. Area, triangle count and the lowest
  place are given;
* **wall thickness** (`min_wall`, default 1.2 mm): one ray inwards from every triangle; skipped
  (with a warning) above **30 000 triangles** per body, the same cap as `sculpt.health`;
* whether the body is inside the plate (footprint and height), and which bodies' footprints
  overlap.

The headline is `status`: `ready` (nothing to warn about), `needs_attention` (the print is possible but overhang no support holds is above 1 mm2, supports in the recipe were not made, or wall thinner than `min_wall` covers more than 1 mm2; listed in `attention`) or `stopped` (outside the plate, overlap, open mesh, crossings, touching supports; listed in `issues`). `ready` (the boolean) is true when nothing stops the print, so it is also true for `needs_attention`; the window uses `status`. The supports, brims and rafts are checked too (outside the plate, touching each other or another body) and the overhang within `support_reach` of a support is counted as held; see [PRINT-SUPPORT.md](PRINT-SUPPORT.md).
Overhang and thin walls are notes: a body with role `support` gets no overhang note.

The check is a read command on the session thread; the window sends it like any other command
and waits for the answer, so it does not block drawing. It is **not** run automatically on every
parameter change yet (the roadmap's "debounce and quiet marker" is not built).

Formula tests (`crates/sf-print/tests/check.rs`): a box a x b x c turned t about X has its
bottom (a b) hanging for t < 45 and its front (a c) for t > 45; at 45 with a 40 degree limit both
(a b + a c), with 50 neither; laid flat on a face, upside down or turned about Z, none. A plate
0.8 mm thick has its thinnest wall 0.8 and 2 x 30 x 20 mm2 of thin area.

## 3MF export (`print.export`)

The file is a 3MF package by the **3MF Core Specification** (`[Content_Types].xml`,
`_rels/.rels`, `3D/3dmodel.model`, unit millimetre):

* one mesh object per included body, in the part's own coordinates, welded so a closed body is a
  closed mesh, with `name` = the body's name;
* a body exported as several pieces (colour regions, interface bands, brim, raft, its supports) is
  one object of components (one mesh object per piece, one build item), so a slicer keeps the
  pieces where they are to each other (Bambu Studio drops a floating object onto the plate);
* a core `basematerials` group with one `base` per filament slot (`name`, `displaycolor`), and
  each object points at its slot (`pid`, `pindex`);
* object metadata in Norse ParaCAD's own namespace (`urn:norseparacad:print:2026`):
  `paracad:role`, `paracad:filament_slot`, `paracad:colour`;
* one build item per object with the recipe's transform (rotation and translation; the 3MF
  matrix is for row vectors, so the rotation is written transposed);
* model metadata `Title` (the document), `paracad:writer` (Norse ParaCAD and its version) and
  `Application`: Norse ParaCAD and its version in a plain file (writer `norse_paracad`), the
  slicer's own `BambuStudio-<version>` with the slicer extras (see below).

It is written inside the project folder only, and an existing file is not replaced unless
`overwrite: true`. The reader in `sf_print::threemf::read` takes such packages back; the tests
check positions and volumes against the box and cylinder formulas, names, slots, colours, roles
and that the meshes are closed and outward.

### Slicer-specific extras (separate module)

`sf_print::slicer_hints` (kept apart from the core writer) adds, when the writer is `bambu_studio`
(the default; see "Who the file says wrote it" below):

* `Application` = `BambuStudio-02.08.02.61` in the model metadata. The slicer reads the project
  files below only when `Application` is exactly `BambuStudio-<version>`; Norse ParaCAD keeps its own
  name in `paracad:writer`. This is a compatibility value, not a claim about who wrote the file;
  writer `norse_paracad` writes Norse ParaCAD there and nothing else of this list;
* `Metadata/project_settings.config`: a small JSON with `from`, `name`, `version`,
  `printer_model`, `printer_settings_id`, `print_settings_id`, `filament_settings_id` (one per
  slot) and `filament_colour` (one per slot, the slots up to the highest one used). The presets
  are named, not copied: the slicer fills in the rest from its own presets. The names come from
  `slicer_profile` on `print.export` (`printer_model`, `printer_preset`, `process_preset`,
  `filament_preset`); the default is the set that was checked: "Bambu Lab A1",
  "Bambu Lab A1 0.4 nozzle", "0.20mm Standard @BBL A1", "Bambu PLA Basic @BBL A1". Another
  printer needs its own preset names as the slicer lists them;
* `Metadata/model_settings.config`: per object `extruder` = the filament slot, and one
  `normal_part` per object (a support body is real geometry and is printed as a part);
* `Metadata/Slic3r_PE_model.config`: per object and volume `extruder` = the slot (for the other
  slicer family said to read it; **not checked**).

None of this is part of the 3MF standard.

### Who the file says wrote it (`writer`)

Tux decided (25 Oct 2026) that the person chooses, with Bambu Studio as the default:

* `bambu_studio` (default): `Application` = `BambuStudio-02.08.02.61` and the slicer project files
  above, so Bambu Studio reads the filament slots and colours without a warning. Norse ParaCAD's own
  name is kept in `paracad:writer`. This is said in the window, the tooltip, the command
  description and the export's warning.
* `norse_paracad`: a plain core 3MF that names Norse ParaCAD; Bambu Studio then loads the shapes only
  (with its "invalid config" note, one filament).

The choice is kept per document in the recipe (`writer` in `extra/print.json`; a recipe from
before reads as the default), set with `print.set_options {"writer": ...}` or the window's
"File written as" list, shown by `print.get`, and can be overridden for one export with
`writer` on `print.export`. `writer` replaced the earlier `slicer_hints` flag (removed, not kept
as an alias: it was a day old). `slicer_profile` stays.

The crash on the command line is a quirk of the slicer, not an error of the file (details under "Why it crashes" below); the window and the status line say so.

**Bambu CLI with both choices (25 Oct 2026, 2.8.2.61):**
* `norse_paracad`: `--info` gives both objects, `manifold = yes`, volumes 6000 and 602.7 mm3;
  `--export-3mf --arrange 0` keeps names and places (centres (100, 100) and (60, 70)), every
  object on extruder 1, one filament in the default colour ("no filament colors found").
* `bambu_studio`: the command line **crashes (exit 139) on `--info`, `--export-3mf` and
  `--slice`**: the CLI does not fill in the slicer's presets for the short project settings.
  The GUI opens the same file without a warning, with both filaments and colours, and slices it
  (see below). So: for the GUI choose Bambu Studio; for scripts on the slicer's command line
  choose Norse ParaCAD.

  **Why it crashes (checked by Claude, 25 Oct 2026, same flatpak 2.8.2.61):** it is the slicer's
  command line, not our file. The slicer's *own* export (the CLI re-exported our plain file as
  `ref.3mf`, 11 files, components in `3D/Objects/`, `slice_info`, `cut_information`,
  `filament_sequence`) crashes the same CLI with exit 139 on `--info` and on `--export-3mf`. So
  does every variant of our file whose `Application` starts with `BambuStudio-`, whatever else it
  holds: with or without `project_settings.config`, with one or two filaments, with only colours,
  without `model_settings.config`, with the `<plate>` block copied from the reference, with
  `BambuStudio:3mfVersion`, with an older version number. The same file with `Application` set to
  `Norse ParaCAD <version>` loads (exit 0). The crash comes right after "Initializing StaticPrintConfigs",
  before any file content is reported. So in this version the command line cannot reload a project
  file that names Bambu Studio as its writer; the GUI can. Nothing in our file triggers it, and
  nothing we write fixes it (not verified in other versions of the slicer).

### What was checked against a slicer (25 Oct 2026)

Only **Bambu Studio 2.8.2.61** (flatpak) is installed on this machine; no other slicer was found
(`which`, `flatpak list`), and none was downloaded. Test plate: a box (slot 1, grey) and a lying
cylinder (slot 2, red, role support).

**How the warning was found.** Bambu Studio made its own reference: the CLI re-exported our file
with two filament presets (`--load-settings`, `--load-filaments`, `--export-3mf`). Its package
has `3D/3dmodel.model` with components in `3D/Objects/object_N.model`,
`Metadata/project_settings.config` (564 keys), `model_settings.config` (per object `extruder`,
`part subtype="normal_part"`), `slice_info.config`, `filament_sequence.json`,
`cut_information.xml`; `Application` = `BambuStudio-02.08.02.61` and
`BambuStudio:3mfVersion` = 1. That file opens in the GUI without the warning. Taking it apart one
piece at a time (each opened in the GUI and looked at in a screenshot):

| Change to the reference | GUI |
|---|---|
| none | opens, no warning |
| without `project_settings.config` | "The 3mf file has invalid config, load geometry data only" |
| `Application` = `Norse ParaCAD <version>` | the same warning |
| `Application` = `Norse ParaCAD <version> (BambuStudio-02.08.02.61 compatible)` | the same warning |
| `Application` = `BambuStudio-02.08.02.61 compatible, written by Norse ParaCAD <version>` | the same warning |
| without `BambuStudio:3mfVersion` | opens, no warning |
| `project_settings` with only `filament_colour` | warning |
| `project_settings` with `filament_colour` and `filament_settings_id` only | warning |
| `project_settings` with `printer_model` and `filament_colour` only (no preset names) | a different dialog: "The 3mf has following customized filament or printer presets ... confirm that the G-codes ... are safe" |
| `project_settings` with the presets by name + `printer_model` + `filament_colour` | opens, no warning, two filaments |

So the components layout, `slice_info`, `filament_sequence`, `cut_information` and
`3mfVersion` are not needed; our own single-file layout (one mesh per object, `basematerials`,
item transforms) with the three things in the list above works.

**Our export as it is now (`print.export`, default), in the GUI:** opens without any dialog;
the project has **two filaments**, 1 "PLA Basic" in grey and 2 in red (named after the file,
"(plate.3mf)", as a project preset); the box is grey and the cylinder red; both stand where
they were placed. **Slice plate** in the GUI works: filament 1 0.96 m and filament 2 0.14 m for
the models, 40 filament changes, a prime tower (the slicer's own; not ours).

**CLI:**
* `--info`: both objects, `manifold = yes`, sizes and volumes as written (box 6000 mm3);
* `--export-3mf` re-export: names kept; placement kept exactly with `--arrange 0` (without it the
  CLI arranges the plate itself); `extruder` per object read from `model_settings.config` (the
  core `basematerials`/`pindex` is not used for that, and `Slic3r_PE_model.config` is ignored);
* `--slice 0` **crashes (exit 139) on our file**, and also on Bambu's own reference once its
  project settings are cut down to the preset names, also with `--load-settings` and
  `--load-filaments` given. The full reference (564 keys) and a plain core file without project
  settings slice. So slicing from the command line needs the full settings, which Norse ParaCAD does
  not write (they are the slicer's presets; copying them is not done). In the GUI it slices.

**Support role.** In this slicer, support blockers and enforcers are **volumes inside an object**:
`<part subtype="support_blocker">` / `"support_enforcer"` next to the `normal_part` in
`model_settings.config` (checked: these, `modifier_part` and `negative_part` survive a CLI
re-export; an unknown subtype becomes `normal_part`). They are not printed: they only tell the
slicer where (not) to make its own support. Norse ParaCAD's role `support` is a printed body (a fin,
a pin), so it is correctly a `normal_part` in its own object, in the slot it is given; the slicer
does not know it is a support (it ends up in Norse ParaCAD's metadata only; on re-export the slicer
keeps `paracad:*` as model metadata, not per object). A blocker or enforcer role would need
an object with several parts in our writer; that is not built.

**Not verified:** other slicers (`Slic3r_PE_model.config`, `basematerials` or anything else),
other printers' preset names, printing the G-code, slicer versions other than 2.8.2.61.

## The Print tab (preview)

Settings > "Show Print (preview)" (off by default, remembered) shows the **Print** tab:

* The tab has **one docked sidebar** at the left of the 3D view (F20 step 3, 28 Oct 2026; the floating windows *Print (preview)*, *Supports (preview)* and the rest are gone): sections *Printer* (plate size with Apply, bed profile, shape, front edge, Show bed, Show on plate, "File written as"), *Filaments* (a colour square and colour drop-down per slot), *Objects* (Plate 1 and its bodies: on the plate, colour square, name, Sculpt/CAD, slot, role; under a body its supports, brim, rafts, colour regions and cavities, each with Remove), *Settings* with the tabs *Placement* (place x, y, turns, Reset, "Use sculpt shape"), *Support* (switches, Suggest, the kinds to place, the selected support's numbers, cavity switches and panels, Show cuts), *Colour* (region mode, slot, brush, Add Region, the zero-gap interface) and *Check* (the result of the print check), then *Plates* and *Layers*; at the bottom the buttons *Check* and *Export 3MF*. The ribbon buttons only bring the matching part into view: **Print Setup** the Printer section, **Filament** Filaments, **Supports** the Support tab, **Print Check** (it also runs the check) the Check tab, **Lay Flat** the Placement tab.
* **Lay Flat** is grey until a face is selected in the 3D view; it lays that face on the plate.
* **Print Check** runs `print.check` and shows "Ready" or the issues, with the overhang and the
  thinnest wall per body.
* **Export 3MF** asks for a file name (the usual dialog) and runs `print.export`.

The Printer section has a **Bed** part: a drop-down (Custom, the beds used last, the beds
you saved, the starter list), the shape and the front edge, a name field with *Save as...* and
*Delete* (saved beds only). See "The bed" below.

The 3D view shows the part as modelled unless "Show on plate" is ticked (see the colour section; no plate drawn, no overhang marking yet). Mouse tests: `crates/sf-gui/tests/print_ui.rs`.

**Sidebar details (step 3).** The panel is 340 points wide to begin with (at most 60 % of a narrow window, 200 at least), can be dragged, and takes the place of the Model panel while the Print tab is in front (the Objects tree is the list of bodies; the Model panel comes back with the other tabs). It scrolls in both directions (rows wrap; in a very narrow window what cannot wrap is reached by scrolling sideways). Which sections are open and which Settings tab is in front are kept in `gui.json` (`print_sidebar`). Clicking an object row selects the body in the 3D view (by name, so it survives the plate being drawn again) and a body clicked in the view is the selected row; a support clicked in the view is the selected support row. A small card at the lower right of the view gives the selected body's name, size, volume and triangles (worked out from its mesh; a body cut into colour regions counts as one). The sections *Plates* and *Layers* are the places for the plate and layer changes. Code: `crates/sf-gui/src/printsidebar.rs`; mouse tests: `crates/sf-gui/tests/print_sidebar.rs` (shown only on the Print tab, sections, every control within reach at 720/900/1000/1440 px and 100/125/150/200 %, the ribbon buttons, rows, Remove, the card with the formula volume 6000 mm3 for 10 x 20 x 30) and the helpers in `tests/print_side/`. Not tried in a real window.

## The toolbar in the 3D view (F20 step 5, 1 Nov 2026)

A slim icon toolbar sits at the top centre of the 3D view in the Print tab only (under the plate strip; in a narrow view the buttons go to a second row, and in a view under 150 points wide nothing is drawn over it). Each tool opens a small card under it with its numbers and a green **Return** button, as in a slicer; Return, a second press of the tool's button and Esc all put the tool away and switch off what it switched on.

| Tool | Key | What it does (all through the commands the sidebar and an agent use) |
|---|---|---|
| Move | M | Card: X, Y of the middle of the footprint and *Place* (`print.place`). In the view: a red X arrow, a green Y arrow and a yellow square (both); drag one and let go, the body moves by the distance dragged on the plate (`print.place`, one undo step). |
| Rotate | R | Card: degrees about X, Y, Z, *Turn* (`print.orient` `rotate`), *Reset turn* (`reset`). In the view: three rings (red X, green Y, blue Z); drag along a ring and let go, the body turns by the angle dragged, rounded to whole degrees, the way the command turns (right-handed). |
| Lay flat | none (F stays Fit) | Waits for a flat face picked in the view, then does what the ribbon's *Lay Flat* does. The card says why it waits and has *Show as modelled* (faces can be picked only then). |
| Scale to fit | S | Card: the size of the body, the plate size and the percentage the body would need to fit. The field *Scale* (0.1 to 10) holds the factor of the body in the recipe (`print.scale`); *Fit* fills in the largest factor, to three decimals rounded down, at which the body is inside the plate; *Apply scale* is enabled when the field differs from the body's present scale and sends `print.scale` (undoable). See "The print scale". |
| Support paint | L | Opens the Support tab; the card chooses the kind a click on the model places (or *Select and move*). |
| Colour paint | N | Switches the brush on (region mode *brush*, Show on plate on); the card has the pen size, Paint and Erase. |
| Cut view | C | The Show cuts section (needs a cavity switched on): the card has Section or X-ray and the section height. |
| Measure | none | Switches the measure tool on; click two points, the distance is in the status bar. |
| Check | none | Runs `print.check`; the card shows the headline and *Check again*. |

The keys work only while the Print tab is in front, no text field has focus and the view is wide enough for the bar; Ctrl combinations are the usual shortcuts. Every tool can also be reached without a key (its button, the ribbon, the sidebar). The selected body gets corner brackets like a slicer's selection. F1 lists every key (Keyboard shortcuts window, made from the key maps).

Code: `crates/sf-gui/src/printtools.rs`; icons `pt_*` in `crates/sf-icons/src/print_icons.rs`; mouse and key tests (real pointer and middle-button events, drag distances, undo and redo, mutation checked): `crates/sf-gui/tests/print_tools.rs`. Not tried in a real window.

## The layer preview (F20, 28 Oct 2026)

User feedback: "where the layers fall; slide up and down through the layers with a ghost of the model, as in the slicer after slicing". Not a slicer and not a toolpath preview: it shows where layers of a chosen height fall on what is printed.

* **Commands.** `print.layers {layer_height?, first_layer_height?, plate?}` (read): layer 1 is `first_layer_height` thick (default: as thick as the others), every other layer `layer_height` (0.05 to 0.6 mm, default 0.2, or the stored setting); the count is `1 + ceil((H - first) / h)` with H the top of everything printed (bodies, supports, brim, raft); answers `count`, `height`, `tops` (the top of each layer) and the printed pieces with kind, role, colour and height range. `print.layer_section {layer}` (read): what layer N cuts, sampled at its middle height like a slicer: per piece (body as printed with its cavities cut, colour region, interface, brim, raft, support) closed contours in plate coordinates (outer counter clockwise, holes clockwise) with areas. `print.layers_set` (write, undoable) keeps the two heights in the recipe (`extra/print.json`, `layers`). `plate` is only 1 until the document holds several plates.
* **Window.** Sidebar section "Layers": the switch *Layer preview*, *Layer height*, *First layer* and *Apply* (sends only `print.layers_set`), *Ghost of the model above*. A vertical slider sits at the right edge of the 3D view (top handle = layer in front, label `Layer N  Z mm`); drag it, or step one layer with the up and down arrow keys (pointer over the view) or the mouse wheel over the slider; Home and End jump to the first and last. The picture: everything under the layer's top solid, the layer's cut face light in each piece's own colour (supports, brim and raft in their slot colours), everything above a faint ghost; the bed stays. Switching the preview on puts Show cuts away. Code: `crates/sf-print/src/layers.rs`, `crates/sf-gui/src/printlayers.rs`.
* **Checked.** Formulas (box 40 x 30 x 20 at 0.2 mm is 100 layers; a 0.3 first layer shifts the table; a box's section is its footprint; a cylinder is pi r^2 less the tessellation; a lying cylinder follows the chord 2 sqrt(r^2 - (z - r)^2); checkerboard slits only in layers whose middle is in the band; brim and raft in their layers) in `crates/sf-print/tests/layers.rs`; MCP in `crates/sf-mcp/tests/print_layers_tools.rs`; pointer, keys, wheel, Apply in `print_layers_ui.rs`; pixels (cut face area by projection, ghost above and not below) in `print_layers_view.rs`; the cut arithmetic in `print_layers_pure.rs` (sf-gui tests). Not tried in a real window.

## The bed (F20, 28 Oct 2026)

**Drawn bed.** While the Print tab is in front, the 3D view draws the bed together with "Show on
plate" (the bed is drawn at the plate coordinates, so it is drawn only when the plate view is on).
Turning the Print tab on switches "Show on plate" on by default (once per visit to the tab; it can
be switched off again and stays off until the tab is left and entered again), and the view is framed
on the bed, its build volume and the bodies. Leaving the tab takes the bed away and frames the
bodies. The bed is made of ordinary viewport bodies (numbers from `0x7C00_0000`, never picked,
never measured, never seen by the print check; `crates/sf-gui/src/printbed.rs`): plate fill (or a
disc for a round bed), grid with 10 mm minor and 50 mm major lines (lines fade in three steps
towards the edge), the axes at the plate corner (0, 0) (X red, Y green, Z blue), the build volume
(plate x height) as thin bars, a strip **Front** outside the front edge, and the plate number
(the number of the plate shown, in a small stroke font that has all ten digits, so `12` is two glyphs; see "Several plates"). There is no plate name. The bed lies
0.3 mm under z = 0 so bodies stand on it. Checked by `crates/sf-gui/tests/print_bed.rs` (geometry)
and `print_bed_view.rs` (readback with the software Vulkan device: corners from the plate size,
grid line spacing in pixels for the orthographic top view, strip on the right edge for front east,
nothing when the tab is left).

**Plate shape and front.** The document's plate (`extra/print.json`) has `shape` (`rectangle`,
`round`: a disc as wide as the narrower side, in the middle of the rectangle) and `front` (`south` is
the edge at y = 0, the default; `north` y = depth; `east` x = width; `west` x = 0). Files from before
read as a rectangle with the front south. `print.check` flags a body, support, brim or raft with any
point outside the circle of a round bed.

**Profiles.** A profile is a name, width (x), depth (y), height (z), shape and front edge. They are
kept with the user settings, not in the document: `print-beds.json` next to `gui.json` (the folder
of `SF_CONFIG_DIR`, else `~/.config/norseparacad`), with the last used (at most 8, newest first) and the
profiles saved under a name. Commands: `print.bed_list`, `print.bed_save` (replaces a profile of the
same name; a starter's name and `Custom` are refused), `print.bed_delete` (saved ones only),
`print.bed_use` (by `name`, or by numbers; sets the plate of the document like `print.set_plate`,
with shape and front, as one undo step, and puts the bed first in the last-used list). The
window's *Apply plate* uses `print.set_plate` and does not touch the list; choosing a profile or
*Save as...* does.

**Starter list.** The Bambu Lab figures are the printable areas read from the slicer's own printer
profiles (0.4 mm nozzle, 28 Oct 2026): A1 256 x 256 x 256, A1 mini 180 x 180 x 180, A2L 330 x 320 x
325, P1S (also P1P) 256 x 256 x 250, X1 Carbon (also X1, X1E) 256 x 256 x 250, P2S 256 x 256 x 256,
X2D 256 x 256 x 261, H2D 350 x 320 x 325, H2S 340 x 320 x 340, H2C 330 x 320 x 325. **Check against the
maker's figures:** Prusa MK4 250 x 210 x 220, Prusa MINI 180 x 180 x 180 and Creality Ender-3
220 x 220 x 250 are approximate (written from memory). The default stays Bambu Lab A1. **Bed exclusion
areas** (the small no-print corner some 256 x 256 printers have near the origin) are **not
modelled**. A test (`crates/sf-print/tests/bed.rs`) pins every number in the list.

**No CAD creation in the Print tab.** While the Print tab is in front, *Start 2D Sketch* and every
command that makes or changes geometry (`actions::creates_cad`) is grey with the reason "Switch to
the 3D Model tab": in the radial quick menu (sketch on face, create sketch, extrude, fillet, hole,
shell, draft, chamfer, move, split, mirror), in "Repeat last", and for anything that calls
`run_command` (keys). A face can still be picked for the print tools. Test:
`crates/sf-gui/tests/print_no_cad.rs`.

## Several plates (F20, 28 Oct 2026)

A document can have several plates, so parts can be split over plates and ordered right before they go
to the slicer. Plate NUMBER yes, plate name no.

**Recipe.** `extra/print.json` gets `plates`: a list of `{number, bed}` (number from 1, unique, at most
99; `bed` is a full bed (width, depth, height, shape, front) or left out for "same as plate 1"). Plate 1
always exists and its bed is the recipe's `plate` (so `print.set_plate` and `print.bed_use` change
plate 1). A recipe with no `plates` means one plate, and a file written before reads exactly so: every
body gets `plate: 1` (`#[serde(default)]`), and a one-plate recipe is written back without `plates` and
without the per-body `plate`. Each body plan has `plate` (default 1); a body not listed is on plate 1.
Supports, brims (chamfer with brim), rafts, colour regions and cavities are keyed by their body, so
they follow it. A body on a plate that does not exist makes the recipe invalid.

**Commands.** `print.plate_add` (`number`, the lowest free one from 2 if left out; `bed` of its own,
else the same as plate 1), `print.plate_remove` (`number`; refused with `plate_not_empty` while bodies
are on it unless `move_to` names a plate; plate 1 cannot be removed; the other numbers stay),
`print.plate_list` (read), `print.plate_set` (`bed`, or `same_as_plate_1`), `print.assign` (`body`, or
`support` by id, and `plate`). `print.get` lists `plates` (number, bed, `own_bed`, bodies) and each
body's `plate`. The MCP tools are `print_plate_add` and so on; the read-only server keeps
`print_plate_list`.

**Per plate.** The automatic layout is a row across the middle of each plate's own bed. A body's `at`
is on its plate; two bodies on different plates never overlap. `print.check` checks every plate
against its own bed and answers with `plates` (number, `status`, `ready`, bodies, issues, attention)
beside the overall `status` (the worst); with several plates an issue is prefixed `Plate 2: `;
`plate: n` checks one plate. `print.export` with several plates needs `plate: n` (one 3MF with only
that plate's bodies, supports, raft and brim, at their plate coordinates, written at `path`) or
`all: true` (one file per plate that has bodies, `path` with `-plate1`, `-plate2` ... on the name; an
existing one is not replaced without `overwrite`); with one plate it is as before. There is no
separate `print.layout`: the automatic layout is `print.place` with `auto: true`.

**One file per plate: why.** Whether the 3MF/slicer project format can carry several plates in one
project file is **not verified**, so nothing is invented: each plate is its own 3MF, and the slicer
opens them one by one. A project 3MF with several plates stays a later step.

**The Print tab.** A strip at the top of the 3D view: tabs `Plate 1`, `Plate 2`, ... and `+` (adds a
plate with plate 1's bed and shows it), a small `x` after an empty plate (not plate 1) removes it, and
a row `Body [..] on [Plate n]`: the drop-down puts the chosen body (the selected one when there is one)
on a plate (`print.assign`). The view shows the **active plate only**: its bed with its number on it
and only its bodies; the bodies of other plates are **hidden** (not drawn as faint ghosts: their places
belong to other beds and would stand in the way). *Export 3MF* in the ribbon writes the plate shown,
*Export all plates* in the strip writes one file per plate. Code: `crates/sf-print/src/plate_cmds.rs`
and `crates/sf-gui/src/printplates.rs`. Tests: `crates/sf-print/tests/plates.rs` (engine, formulas
read back from the files), `crates/sf-mcp/tests/print_plate_tools.rs`,
`crates/sf-gui/tests/print_plates_ui.rs` (pointer events) and `print_plates_view.rs` (the digit 2 read
back from the picture). Not tried in a real window.

## Colour regions and the zero-gap interface (F16.7, F16.10g, F16.10h)

A **colour region** says that part of one body is printed in another filament slot. The slicer is
given that part as a **separate solid and its own 3MF object** (named "Body - Region name") with its
slot and display colour; nothing is painted on triangles. The cut is made on the exact solid (boolean
operations of the geometry kernel), so every part is a closed solid, the parts of a body add up to
its volume, and all of them keep the body's place on the plate (same build transform).

Four ways to say which part (`print.region_add`, `mode`; the fourth, `brush`, has its own section below):

* `body`: the whole body (what `print.set_colour` does for a body, as a region);
* `faces`: the skin `depth` mm thick (default 1.2) under the chosen faces. Faces are given like
  `print.orient` takes them (`index`, `near`, `where`) and kept as sf-naming references; `angle_deg`
  also takes faces next to them whose direction (measured at the middle of each face) differs by at
  most that angle. The skin is the wall the kernel's shell leaves under those faces. Mesh regions
  inside one smooth face are not split: the angle works between B-Rep faces;
* `height`: a band `from` to `to` mm above the plate, measured on the body as it stands (turned and
  dropped), so turning the body moves the band along the body.

A later region takes from the earlier ones. `print.region_set`, `print.region_remove` (`id`, `body`
or `all`) and `print.region_list` (every region worked out: volume, faces found, `unsure`, `problem`,
and the parts each body is cut into) do the rest; `print.region_preview` gives the triangles of the
parts for the 3D view. Regions live in the recipe (`regions` in `extra/print.json`), so undo, redo
and save carry them.

**What survives a rebuild of the part.** A height band and a body region are numbers and a name, so
they always survive. Faces are found again by sf-naming (position, size, kind of surface, direction);
that is a guess, as for fillets: a face that cannot be found is reported (`problem`, the region then
covers nothing) and one found with doubt is counted in `unsure`. A body that is gone is reported.
Numbers of faces are never stored. Not built: regions that follow a sculpted skin. The brush
(below) is built.

### The brush for filament zones (`mode: brush`)

A **brush region** is the skin `depth` mm thick (default 1.2) under a patch painted with a round
brush. It is a colour region like the others: the patch is cut from the body with kernel booleans, so
it is a closed solid and its own 3MF object with its slot, and the volumes of the parts add up to
the body's volume. Nothing is painted on triangles.

* **Commands.** `print.region_add` with `mode: brush`, `stroke` (points `[x, y, z]` on the surface
  of the body, joined by straight steps; one point is a round dab), `radius` (mm, default 3) and
  `depth`; `body` may be left out (the only body, else the body nearest to the first point).
  `print.region_stroke_add` (`id`, `stroke`, `radius`, `erase`) paints more on a region, one call
  being one step for Undo; with `erase: true` the stroke takes its patch away from what the strokes
  before it painted (painting again over the place brings it back: strokes apply in order).
  `print.region_set` can change `slot`, `name` and `depth`. A stroke none of whose points is on the
  body is refused; points off the body (farther than the radius from every face) are left out, and
  the stroke is cut there (`points_lost` in `print.region_list`, and a warning).
* **What is stored.** The strokes as parameters in the recipe (`regions` in `extra/print.json`,
  `strokes: [{radius, points, erase}]`, `depth`), in the body's **own modelled coordinates**. The
  window turns a point it saw on the plate back through the body's placement, so moving or turning
  the body on the plate keeps the strokes. Old files read as before (the mode is a new variant).
* **How the patch is cut (`crates/sf-print/src/brush.rs`).** Each point is snapped to the nearest face
  of the body (kernel projection) and given that face's outward normal there. A step between two
  points becomes an exact stadium prism (two straight sides and two half circles) along the mean
  normal, a lone point a cylinder; a stroke is the fuse of its prisms, and the strokes are combined in
  order (paint adds, erase cuts). The union is limited to the **skin**: the wall that the kernel's
  shell leaves under the faces the stroke reaches (every face within one brush radius of a point on
  the stroke), the same tool as a faces region. If every face of the body is in reach there is
  nothing to open, and the prisms are simply made `depth` deep. A dense drag is thinned first
  (points within 4 % of the radius of the line between their neighbours are dropped), because a
  fuse of hundreds of overlapping capsules is slow.
* **Limits, honestly.** On a **flat face** the patch is exact: a dab is `pi r^2 x depth`, a stroke of
  length L is `(2 r L + pi r^2) x depth` (tests). On a **curved face** the prism axes follow the normal
  at each point and the skin is offset along the normal, so the patch edge is the prism's, not a true
  geodesic circle; the volume of a dab on a cylinder wall matches a numeric integral of that shape to
  1 %. A brush near an **edge wraps** over it onto the neighbouring face, as far as the round prism
  reaches (the neighbour's skin is cut by the same prism, down to `depth + radius` under the surface),
  not a circle on the unfolded surface.
  A face the shell cannot be made under falls back to a plain prism `depth` deep. Points that move
  more than the radius from the surface when the part changes are lost (the region says so); points
  within the radius are snapped to the new surface and follow it. A sculpted body (`Use sculpt shape`)
  takes no regions of any kind, the brush included.
* **The window.** Region mode **Brush**: "Radius (mm)", "Depth (mm)", the slot, **Paint**, **Erase**,
  **New region**. With Paint on (which switches **Show on plate** on, so the cut regions are drawn in
  their slot colours) a left drag on the model paints instead of turning the view: a circle of the
  brush radius follows the pointer on the surface, the stroke so far is drawn in the slot colour, and
  when the button goes up the stroke is sent (the first one makes the region, the next ones go to
  it until **New region** or another slot; **Paint more** on a listed region continues that one). A
  press without a drag is a round dab. Esc drops a stroke going on, or else switches Paint off. Add
  Region is grey in this mode. Orbit with the right button or with Paint off.
* **Tests.** `crates/sf-print/tests/region_brush.rs` (formulas written in the test: disc, capsule, a
  bent stroke by grid count, a cylinder wall by numeric integral, the edge wrap, erase, undo, save and
  reopen, a wider and a taller box, refusals, 150 points in about 1.4 s),
  `crates/sf-mcp/tests/print_region_tools.rs`, and `crates/sf-gui/tests/print_brush_ui.rs` (real
  pointer drags: paint, add, erase, Undo, Esc, Remove, a press as a dab). Checked in the slicer's
  command line (writer `norse_paracad`): a plate with a stroke and an erased dab reads as manifold, two
  parts, volume 3999.997 mm3 against 4000 for the body. **Not tried:** a real window by hand, a
  brush on a very complex body (shell and fuse times grow with the faces and with the dabs kept),
  and the slicer's GUI.

**Zero-gap interface (`print.region_interface`)**: on a body whose role is `support` the top `layers`
(default 2, of `layer_height` 0.2 mm, from the body's highest point) are exported as their own object
in their own slot, and `gap_mm` (default 0.0) is stored as the clearance the support generator
should leave to the model. Only the data and the export are done here: the split is a slab square to
the plate's Z axis, so a sloping top is not followed, and the generator that reads `gap_mm`
belongs to the support engine. On a body that is not a support the option is kept but nothing is
split (with a warning).

**In the file.** Each part is an object with `paracad:piece` (`rest`, `region`, `interface`),
`paracad:parent_body`, `paracad:region` and, for the interface, `paracad:interface_gap_mm` and
`paracad:interface_layers`. The slicer files (`model_settings.config` per object `extruder`,
`project_settings.config` colour per slot up to the highest slot used) are the same as for whole
bodies. Checked in the slicer's window (2.8.2.61, a plate with a height band, a face skin and a
support with an interface; slots 1 to 4): the file opens without a warning and the project has the
four filaments in the right colours, the red band is shown red. Not checked: the per-object filament
in the slicer's object list, and slicing. Moving one object in the slicer does not move its
siblings (they are separate objects, as asked); select them together.

**The Print window.** A "Filament / Colour regions" section: "Show on plate" (draws the bodies placed,
in their slot colours and cut into their regions; faces cannot be picked in that view, switch it off
to pick), "Region mode" (Whole body, Faces, Height, Brush), "Region slot", body, angle, depth, from and to,
"Add Region" (grey, with the reason, until faces are selected in the 3D view), the list of regions
with Remove, and a "Zero gap interface" box on each support body. Mouse tests:
`crates/sf-gui/tests/print_colour_ui.rs`. The cut solids drawn on the plate have no face numbers
of the part, which is why picking is done in the modelled view.

## Use sculpt shape (F16, 26 Oct 2026)

A body that has a **sculpt skin** (`sculpt.create` with `frame: {"kind": "body"}`) is printed as its
**sculpted shape**, not as the CAD body. Tux decided it: sculpting is done in the Sculpt tab, and what
is printed must be what was sculpted. The sculpts on a box, cylinder or sphere frame are not bodies
of the part and are not printed from here.

* **The option.** `use_sculpt` per body in the recipe (`extra/print.json`), set with
  `print.set_sculpt {"body", "use_sculpt"}` (MCP tool `print_set_sculpt`), **true by default** for a
  body that has a sculpt; a recipe written before the option reads as true. Without a sculpt on the
  body the value is kept but has no effect (the command says so). `print.get` and `print.list` show,
  per body: `has_sculpt`, `sculpt` (its name), `use_sculpt` and `shape` (`sculpt` or `cad`: what is
  printed); with the sculpt on, `print.get` also gives its `triangles`. If a body has several
  sculpts the first one is used.
* **One place chooses the shape:** `sf_print::bodies::mesh_of_body` (and `body_mesh` for one body by
  name). `part_bodies` calls it for every body, so everything below takes its triangles from the
  same data as `sculpt.mesh` (closed, outward; welded like the CAD bodies).
* **What uses the sculpted mesh:** `print.check` (mesh health, tiny triangles, wall thickness
  below 30 000 triangles, overhang, volume; each body says `shape: "sculpt"`), the placing (the
  turn, the drop onto Z = 0 and the footprint come from the sculpted bounding box, so a bump that
  makes the body taller or deeper is counted), the supports (`print.support_*` are built against
  the sculpted triangles in the placed orientation), and the 3MF (the object has
  `paracad:shape` = `sculpt` and `paracad:sculpt` = the sculpt's name). The sculpt follows the
  body when its dimensions change (the sculpt tests' rule), so a changed parameter changes the
  print too. `print.orient` with `face` still names a face of the CAD body.
* **What does not apply to a sculpted body.** Colour regions (faces, height), the zero-gap
  interface, the chamfer with brim and the raft are cut and grown on the exact CAD solid, which a
  mesh does not have. `print.region_add` on a sculpted body is **refused** (`sculpt_no_regions`, with
  the way out: switch the option off, or give the whole body another slot with `print.set_colour`).
  Regions, interface, brim and raft that already exist are **left out** with a warning (and each
  region reports a `problem` in `print.region_list`), the raft does not lift the body, and the body
  is exported whole in its own slot. They come back when the option is off. No fallback to height or
  body regions is made: a height band on a mesh would need a mesh cut, which is not built.
* **Supports and the triangle cap.** Supports are refused for a body above **100 000 triangles**
  (`print.check` says so plainly for a sculpted body, with the count). A skin is that fine only at the
  highest resolutions (a 60 x 60 x 30 mm body at `resolution` 96 has 131 072 triangles); the way to
  a coarser skin is `sculpt.remesh` with a lower `resolution` (the layers are carried over by
  position). The sculpt crate has no decimation of the output mesh, so none is offered here.
  The wall-thickness check is skipped above 30 000 triangles, as for `sculpt.health`.
* **The window.** In the *Print (preview)* window the body row has the box **Use sculpt shape**
  (grey when the body has no sculpt; tooltip `print:Use sculpt shape`). "Show on plate" draws the
  sculpted shape when it is ticked, and the CAD body when it is not (the window's own view of such a
  body is the skin, so the plate view takes both from `print.region_preview`, parts of kind `sculpt` or
  `cad`, smooth shaded). Mouse tests: `crates/sf-gui/tests/print_sculpt_ui.rs`.
* **Tests.** `crates/sf-print/tests/sculpt.rs`: a plate 60 x 40 x 10 with a 2 mm brush bump; the
  volume is 24 000 plus the area seen from above times the mean lift of each triangle's corners
  (worked out from the points of `sculpt.mesh`, not by the code under test; it is also within 8 % of
  the continuum depth x pi R^2 / 3), the 3MF read back gives that volume and the box 60 x 40 x the
  skin's height, closed and outward; with the option off 24 000 and 8 points / 12 triangles; the
  sculpt follows the width (36 000 + 1.5 x the bump when 60 becomes 90); turned about X the drop to Z = 0
  and the deeper footprint; a thumbtack stops 0.2 mm under the sculpted underside (18.8, against 19.8
  with the option off); undo, save and reopen; a recipe without the field; the same bytes every time;
  regions refused and left out; MCP parity in `crates/sf-mcp/tests/print_sculpt_tools.rs`. One test (a
  skin over the support cap) takes about 2.5 minutes in a debug build and is `#[ignore]`d; run it with
  `-- --ignored`.
* **Slicer check (Bambu Studio 2.8.2.61 CLI, writer `norse_paracad`, 26 Oct 2026):** `--info` on the
  export of that plate: `manifold = yes`, `volume = 24134.029`, size 60 x 40 x 12 mm (our reader and an
  independent sum over the 3138 vertices and 6272 triangles of the file give 24134.033); the same plate
  with the option off: `manifold = yes`, `volume = 24000`, size 60 x 40 x 10. Not checked: slicing a
  sculpted object, other slicers, the GUI of the slicer.

## The print scale (Wave 3B, 1 Nov 2026)

* **Recipe.** Each body has `scale`, one factor all round (0.1 to 10, default 1), kept in `extra/print.json` only when it is not 1 (a file from before reads as 1). It is applied about the model origin before the turn and the place, in `bodies::part_bodies`, so everything that works on the printed mesh uses the scaled body: footprint, height, the automatic layout, `print.check` against the plate, `print.layers` and `print.layer_section`, supports, and the exported 3MF (volume goes with s^3, every length with s, the section area with s^2; the body still rests on the plate).
* **Commands.** `print.scale {body?, factor}` (write, undoable; a factor outside 0.1 to 10 is refused); `print.get` shows `scale` per body. MCP tool `print_scale`.
* **Window.** The Scale card of the Print toolbar (key S): field *Scale*, *Fit*, *Apply scale*. The 3D plate view draws the body at its scale; the brush and support picks convert back through it.
* **Left out while the scale is not 1.** Colour regions, the interface, the chamfer with brim, the raft and the cavities are made on the CAD solid at the size it was modelled, so the split leaves them out for a scaled body and says so in `warnings` (the body is printed whole); a raft does not lift the body then. Set the scale back to 1 to use them.
* **Checked.** `crates/sf-print/tests/scale.rs` (formulas for size, volume, section area, layer count; the check against the plate; range; undo; save and load; the warning), `crates/sf-mcp/tests/print_tools.rs`, `crates/sf-gui/tests/print_tools.rs` (the card with real clicks, long tips on a middle press). Mutation: scale ignored in `part_bodies` turns three of them red. Not tried in a real window.

## Not built yet

Supports as bodies (F16.4 and on), the toggles from the pre-slicer specification, the check running by itself on parameter changes, colour regions, interface, brim, raft and cavities on a body that has a print scale other than 1 (they are made on the solid as modelled), assemblies on the plate (only
the bodies of one part), colour regions, brim and raft on a sculpted shape (they need the CAD solid), and a recommended orientation.
