<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/norseparacad-wordmark-dark.svg">
    <img src="assets/brand/norseparacad-wordmark.svg" alt="Norse ParaCAD" width="520">
  </picture>
</p>

<p align="center"><strong>A parametric CAD program for mechanical design, written in Rust: sketch, model, assemble, draw, then 3D print or machine.</strong></p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-blue" alt="Licence: MIT"></a>
  <img src="https://img.shields.io/badge/platform-Linux-informational" alt="Platform: Linux">
  <img src="https://img.shields.io/badge/status-public%20alpha-orange" alt="Status: public alpha">
</p>

<p align="center">
  <img src="docs/images/norseparacad-tour.gif" alt="A bearing housing built in Norse ParaCAD: a fully constrained flange sketch, extrude, hub, fillet, counterbored bearing seat, ribs in a circular pattern, then the housing assembly opened and exploded" width="100%">
</p>

<p align="center"><em>A bearing housing from a fully constrained sketch to finished part (recorded in the program at 1600 x 900, shown sped up), then its assembly exploded.</em></p>

> [!WARNING]
> **Alpha: what to expect.** Norse ParaCAD is usable for trying out and for hobby work, not yet for
> work where a wrong number costs money.
>
> - It runs on **Linux only**, and has been tested by hand on one machine.
> - Some functions are finished, some are partial and some are missing. Each gap is written down
>   in [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md).
> - Standard tables, the stress check and the machining output have tests, but no person has checked them against the published standards or used them on a machine. Check the G-code in a simulator before you run it.
> - The file format may still change. Files from a newer version are refused with a message
>   instead of being guessed at.
> - Save often. Autosave and crash recovery exist, but they are new.

## Contents

- [What it is](#what-it-is)
- [3D print preparation (the pre-slicer)](#3d-print-preparation-the-pre-slicer)
- [Presentation: realistic pictures, animation and film](#presentation-realistic-pictures-animation-and-film)
- [Feature tour](#feature-tour)
- [Install and run](#install-and-run)
- [Updates](#updates)
- [Quick start in 60 seconds](#quick-start-in-60-seconds)
- [Build from source](#build-from-source)
- [Testing](#testing)
- [Project layout](#project-layout)
- [Documentation](#documentation)
- [Contributing and reporting problems](#contributing-and-reporting-problems)
- [Licence and credits](#licence-and-credits)

## What it is

Norse ParaCAD works the way common parametric CAD programs do. A part is a history of features
built on sketches. Dimensions and parameters drive the history, and you can go back and change
any step. Parts go into assemblies held by mates and joints. Drawings are made from the model and
stay in step with it. The same model then goes on to print preparation, machining, mould tooling or
a stress check without leaving the program.

Under the hood:

- **Geometry by OpenCASCADE 7.9.3.** It is reached through one crate (`sf-kernel`) with a safe Rust
  interface, and no other code calls it.
- **One command set for everything.** Every operation is a typed command with a JSON schema and a
  single undo step. The ribbon, scripts and AI agents all call the same commands.
- **An open file format.** A `.sforge` file is a ZIP archive with JSON inside
  ([details](#file-format)).

## 3D print preparation (the pre-slicer)

<p align="center">
  <img src="docs/images/norseparacad-print.gif" alt="The Print tab: a camera mount arm on the build plate, the print check reporting overhang, tree supports suggested under the arm, the foot given a second filament, and the layer slider moved from the plate to the top with a ghost of the model above the layer" width="100%">
</p>

<p align="center"><em>A camera mount arm made ready for printing in the Print tab (recorded in the program, shown sped up).</em></p>

Many CAD programs stop at exporting a mesh. Norse ParaCAD has a **Print** tab that takes the part the
rest of the way to the slicer, on the parametric model itself, so every print setting stays with
the part and follows it when a dimension changes. It is a pre-slicer, **not a slicer**: it makes
no layers for a printer, no toolpaths and no G-code. What it writes is a 3MF file that your slicer
opens with the bodies placed, coloured and supported.

- **Build plate.** Plate size, rectangular or round bed, which edge is the front, and saved bed
  profiles with a starter list of common printers. A document can have several plates. The 3D view
  draws the bed with its grid, the build volume and the front edge.
- **Placing and turning.** Move and rotate handles in the view, **Lay Flat** on a picked face,
  turning by degrees or by a direction that is to point down, scale to fit the plate, and an
  automatic layout. A body always rests on the plate: it is dropped to Z = 0 after every turn.
- **Print check.** Faces steeper than the overhang angle you set (45° by default), thin walls
  (1.2 mm by default), open or self-intersecting meshes, bodies outside the plate and bodies that
  overlap. The answer is **Ready**, **Needs attention** or **Stopped**, with the area of overhang
  that no support holds. **Show overhang** marks those faces in the view.
- **Supports that are real bodies.** Shark fins with level tines, thumbtacks (single or in
  clusters), tree supports, pillars, combs under domes, tunnel blocks under bridges, mouse ears,
  sprue ears and brims. **Suggest supports** proposes them from the overhang and you move, resize or
  remove them afterwards. Every support keeps its gap to the model (0.2 mm by default) measured in
  space, not only straight up. Supports are stored as parameters, so they grow, shrink or report
  that they are no longer needed when the model changes. They go into the 3MF as objects of their
  own, so the slicer's own supports can stay off.
- **Against warping.** A chamfer with brim on the edges that stand on the plate, an anti-warp raft
  with zipper struts, and a ribbed raft. Cavity patterns inside walls are there as experimental
  switches.
- **Filaments and colour.** Up to 16 filament slots with a display colour each. A body, a set of
  faces, a band of heights or a patch painted with a brush can go to another slot. The part is
  cut along the region into closed solids on the exact geometry, so the slicer gets each colour as
  its own object and the volumes still add up.
- **Layer preview.** A slider at the side of the view steps through the layers at the layer height
  you choose (and a separate first-layer height). Below the layer the print is solid, the layer's
  cut is drawn in each piece's colour, and the rest of the model is a faint ghost above. It shows
  where the layers fall, not the paths a printer will take.
- **3MF export.** A 3MF package by the core specification: one object per body (pieces of a body
  stay together), a material per filament slot with its colour, and the placement on the plate.
  Optionally it also writes the project settings one widely used slicer reads, so that it opens the
  file with the filament slots and colours set ([details](docs/PRINT.md)). With several plates,
  each plate is written as its own file.
- Sculpted bodies are printed as their sculpted shape, and every step is a command (`print.*`), so
  an agent can prepare a plate too.

<table>
  <tr>
    <td width="50%"><img src="docs/images/shot-print-supports.png" alt="The Print tab with seven tree supports under the arm and pad, the foot in a second filament, and the Check tab of the sidebar listing the overhang held by the supports and what is left" width="100%"></td>
    <td width="50%"><img src="docs/images/shot-print-layers.png" alt="The layer preview at layer 71 of 350: the foot and the lower post solid, the cut of the post in orange, the supports in blue, the rest of the arm as a faint ghost" width="100%"></td>
  </tr>
  <tr>
    <td><em>Tree supports suggested under the arm and the pad. The check tells you how much of the overhang they hold and how much is left.</em></td>
    <td><em>The layer preview at 14.2 mm, layer 71 of 350.</em></td>
  </tr>
</table>

The Print tab is still marked as a preview: switch it on in **Settings > Show Print (preview)**.
Nothing made with it has been printed yet. The files were checked by opening them in one slicer
(one version), not on a printer. The full list of limits is in
[`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md#print-preparation), and how it all works is in
[`docs/PRINT.md`](docs/PRINT.md) and [`docs/PRINT-SUPPORT.md`](docs/PRINT-SUPPORT.md).

## Presentation: realistic pictures, animation and film

<p align="center">
  <img src="docs/images/norseparacad-presentation.gif" alt="The Render window traces a picture of the housing assembly, followed by a turntable and the exploded view played as realistic frames that the program traced" width="100%">
</p>

<p align="center"><em>A picture traced in the Render window, then an animation made in the Animate window and traced by the program, frame by frame (the window part is sped up).</em></p>

The model you design is also the model you show. There is no export to a separate rendering
program: pictures, turntables and exploded films are made from the same parts and assemblies, in
the program.

- **Appearances.** A library of finishes (polished, brushed and mill-finish steel, anodised and cast
  aluminium, brass, copper, galvanised, paints and powder coats, plastics, woods, glass, rubber and
  concrete), each with colour, gloss, metal and see-through values. A body or a single face can get
  its own finish, a procedural pattern (brushed, wood grain, noise) or your own PNG or JPEG texture
  with a planar, box or cylindrical projection.
- **Realistic renderer.** A ray tracer on the processor with soft shadows, mirror reflections of
  glossy metal, see-through surfaces, darkened corners (ambient occlusion) and a ground that catches
  the shadow. Backgrounds: sky, white, transparent or a colour. Lighting presets (daylight, studio,
  overcast, night) or your own sun, sky, exposure and up to four extra lamps (point or spot), and an
  HDR sky picture (`.hdr`) for light and background. Pictures up to 4096 pixels on a side and 1 to
  1024 rays per pixel. The same settings give the same picture every time.
- **Render window.** Size, quality (1, 4 or 16 rays per pixel), the view you are looking at or a
  standard one, background, lighting, and **Save PNG**.
- **Exploded views.** Steps that move parts along a direction and turn them, an automatic explode,
  dashed trails, and a slider that plays it in the 3D view. The same exploded view can go on a
  drawing and into a rendered picture at any point between assembled and exploded.
- **Animation.** A timeline in the **Animate** window with tracks for the camera (a straight move or
  an orbit round the target), any parameter of the model, a joint of an assembly, an exploded view
  and the weight of a sculpt layer, with five kinds of easing. A turntable or an exploded view
  becomes a sequence of traced frames with one command.
- **Film.** The frames become MP4, WebM, MKV, MOV or GIF, with the graphics card's encoder when it
  works on your machine and the processor's when it does not, a choice of size (including square
  and vertical) and an optional sound track. This step uses ffmpeg, which you install yourself.

<table>
  <tr>
    <td width="50%"><img src="docs/images/shot-render.png" alt="A realistic picture of the housing assembly half exploded: a red powder-coated housing, a brushed steel base plate, a polished shaft, a stainless bearing, black cap screws and galvanised washers, with soft shadows on a white floor" width="100%"></td>
    <td width="50%"><img src="docs/images/render-window.png" alt="The Render window over the assembly, set to 1280 x 720, a white background and studio light, with the traced picture shown in the window" width="100%"></td>
  </tr>
  <tr>
    <td><em>Traced by the program at 1600 x 900 with 16 rays a pixel, studio light and the exploded view half way.</em></td>
    <td><em>The Render window. The live 3D view behind it shows each component in a colour of its own.</em></td>
  </tr>
</table>

Pictures are traced on the processor and take a while: seconds for a small preview, minutes for a
large picture with many rays. The live 3D view does not show the lights and the sky, there is no
global illumination, and a film has no titles or editing. See
[`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md#appearance-render-animation-and-video).

## Feature tour

All pictures were taken in the program, on a clean user profile, in the dark theme at
1600 x 900. The models were built for these pictures, and
[`tools/readme-scenes/`](tools/readme-scenes/) has the scripts that build them.

### Sketching with constraints and dimensions

<img src="docs/images/shot-sketch.png" alt="Sketch of a flange: a 150 mm outline, a 120 mm construction pitch circle and six 11 mm holes, fully constrained, with the constraint list on the right" width="100%">

A flange sketch: a Ø150 outline, a Ø120 pitch circle drawn as construction geometry, and one Ø11
hole placed at 30° and repeated six times with a circular sketch pattern. The solver reports
**Fully constrained**. Fifteen constraint types are available, including tangent, symmetric and
point-on. Dimensions can be driving or reference and can be written as expressions. When
constraints conflict, the solver names the smallest set of constraints that conflict.

### 3D modelling

<img src="docs/images/shot-part.png" alt="The finished bearing housing with its feature tree: flange, hub, spigot, fillet, counterbored bearing seat, rib, rib pattern, chamfer and rounded rim" width="100%">

The tree on the left shows each step that made the part: extrudes, a fillet, a counterbored hole
for the bearing seat, a rib from an open profile, a circular pattern of the rib, a chamfer and a
rounded rim. The full set of features:

- Extrude, revolve, sweep, loft and coil, plus box, cylinder, sphere, cone and torus.
- Fillet (constant and variable radius), chamfer, shell, draft, split, combine, mirror and patterns
  (rectangular, circular, along a path).
- Holes (simple, counterbore, countersink) and threads from standard tables (metric, UNC/UNF,
  pipe, trapezoidal).
- Work planes, axes and points, a parameter table with units and expressions, part families,
  materials with mass properties, and appearances.
- Surfaces (patch, extend, trim, stitch, thicken), welds, frames, and plastic-part features
  (bosses, snap fits, lips).

### Assemblies, mates and exploded views

<img src="docs/images/shot-assembly.png" alt="The housing assembly exploded: base plate, housing, 6206 bearing, shaft, six M10 socket head cap screws and washers, with trails showing how each part moves" width="100%">

A base plate, the housing, a 6206 bearing, a shaft and six M10 cap screws with washers, held by
insert mates. The exploded view moves the parts out in steps and draws trails. The model panel
shows the degrees of freedom that are left for each component. Joints (revolute, slider,
cylindrical, ball, planar) take limits and can be driven over time. There are also interference
checks, patterns, replace, and a bill of materials.

### Standard-parts catalogue

<img src="docs/images/shot-catalogue.png" alt="The Parts catalogue window over the assembly, listing ISO bolts, screws, nuts, washers and dowel pins" width="100%">

The catalogue holds parametric standard parts: ISO bolts, screws, nuts, washers, pins, bearings,
rings, keys, seals and profiles. You can search it by standard, size and material, and the size of
a placed part can be changed later. The screws, washers and bearing in the assembly above come from
it.

### Sheet metal

<img src="docs/images/shot-sheet-metal.png" alt="A folded 1.5 mm steel bracket with flanges, a lip, louvres and a cut-out, and the Flat pattern window with the blank size and a bend table" width="100%">

A 1.5 mm steel bracket made from a base, three flanges with bend relief, a lip, four louvres and a
cable cut-out. **Unfold** gives the blank size, its area and weight, and a bend table (position,
angle, radius, allowance), and can save the flat pattern as DXF. Hems, corners, contour flanges and
forms are also available.

### Sculpt

<img src="docs/images/shot-sculpt.png" alt="A sculpted tool handle with finger grooves and dimples, with the Sculpt layers window showing a Form layer and a Grip layer" width="100%">

Free-form shapes on top of a parametric body. The brushes are draw, inflate, smooth, flatten,
pinch, grab and mask. Changes go into layers, which keep their depth when the base shape changes
size. The handle here has a Form layer for the shape and a Grip layer for the grooves and dimples.

### Print preparation, pictures and films

These have their own sections above:
[3D print preparation](#3d-print-preparation-the-pre-slicer) and
[presentation](#presentation-realistic-pictures-animation-and-film).

### Machining (CAM)

<img src="docs/images/shot-machining.png" alt="A cover plate with its toolpath: face, adaptive pocket, outside contour and drilling, the Machining window with tools and times, and the Simulate window reporting no gouges" width="100%">

2.5D milling from sketches or from faces picked on the model: facing, pockets with islands,
adaptive clearing, contours with tabs, drilling with pecking, and trochoidal slots. Tools carry
cutting data for each material. **Simulate** removes material from a block of stock and reports
gouges, here none. Post-processors are included for RS-274, GRBL, Mach3, LinuxCNC and Marlin. The
G-code has never been run on a real machine.

### Mould tooling

<img src="docs/images/shot-mould.png" alt="A section through a mould for a shelled lid: the cavity half in blue, the core half in green, with the sprue, runner, edge gate and cooling channels" width="100%">

**Mould Split** splits a block into core and cavity around a part, with shrinkage allowance and a
draft check. It adds a sprue, runners, gates (edge, pin, submarine) and cooling channels, straight
or linked in a serpentine. Here a section view cuts through a mould for a shelled instrument lid.

### Stress check (FEM)

<img src="docs/images/shot-stress.png" alt="A cantilever bracket under a 4 kN load with a von Mises colour map; the Stress check panel reports a safety factor of 0.77 at the gusset tip" width="100%">

A linear static finite-element check on tetrahedral meshes. You set the supports, loads and
material per body, and bodies that touch can have contact between them (bonded, frictionless or
with friction). The result is a colour map, the largest stress and deflection, and a safety factor.
The bracket here fails under 4 kN, with a safety factor of 0.77 at the gusset tip. The program
labels every result as an **indicative result, not a certification**.

### Drawings with dimensions and GD&T

<img src="docs/images/shot-drawing.png" alt="An A3 drawing of the bearing housing: front view with hidden lines, plan view with centre marks, an isometric view, dimensions with fits, a hole note, datum A, position and perpendicularity frames, a surface texture symbol and a filled title block" width="100%">

An A3 sheet with a front view, a plan view and an isometric view. It has dimensions with fits
(Ø62 H7), a hole note (6x Ø11 THRU), datum A, position and perpendicularity frames, a surface
texture symbol, centre marks and a title block that fills itself from the model (material, mass,
scale). Section, detail, auxiliary and broken views, balloons and parts lists are also available.
Export to PDF, SVG, DXF or PNG.

### Scripting and AI agents

<img src="docs/images/shot-agent.png" alt="A cover plate built by an AI agent, with the Agent panel listing each command it ran" width="100%">

Every command (over 550 of them) can be used over MCP, so an AI agent can build models in a running
window. The agent starts with a short tool list that finds, explains and runs the rest. The **Agent** panel shows each step it took, and you choose what it may change. Rules
(Rhai scripts stored in a document) and recorded macros use the same commands.

## Install and run

Norse ParaCAD comes as a single AppImage for 64-bit Linux. Download
`NorseParaCAD-<version>-x86_64.AppImage` from the
[Releases page](https://github.com/Norse-Software/NorseParaCAD/releases), then run:

```bash
chmod +x NorseParaCAD-*-x86_64.AppImage
./NorseParaCAD-*-x86_64.AppImage
```

Releases are numbered year.month.number, with the word "alpha" while the program is in alpha: the
current one is **26.11.1 alpha** (`NorseParaCAD-26.11.1-alpha-x86_64.AppImage`), the first release
of November 2026. The About window and `--version` show the number.

- **The program needs Vulkan.** It uses the Vulkan driver your system already has. If no GPU driver
  works, it tries once with the system's lavapipe software driver, if one is installed (slow, but it
  works; the AppImage does not carry one). If that fails too, it shows one message and stops. On Ubuntu
  and Debian, install `mesa-vulkan-drivers` (it includes lavapipe). On Arch, install `vulkan-radeon`,
  `vulkan-intel` or `nvidia-utils`, and `vulkan-swrast` for lavapipe.
  `vulkaninfo --summary` shows what you have.
- `--selftest` checks the program without opening a window.
- If FUSE is missing, run it with `--appimage-extract-and-run`.

## Updates

The program never looks for updates by itself: there is no check at start-up, none in the
background and no setting for it. It asks only when you press **Check for updates** (at the bottom
of the Home page, and in the About window), run `norseparacad update check`, or let an agent call
`update_check`.

- **What is sent:** one HTTPS `GET` to
  `https://api.github.com/repos/Norse-Software/NorseParaCAD/releases?per_page=30` (the list, so
  that an alpha also sees the next alpha; a final release would ask `.../releases/latest`) with the User-Agent
  `norse-update` and an `Accept` header, nothing else: no version, no machine data, no cookies or
  tokens. GitHub sees your IP address, as with any web request. Before the first release is
  published, GitHub answers "not found" and the card says there is no published release yet.
- **What is downloaded:** only after you press **Update now** (or run
  `norseparacad update install --yes`): `SHA256SUMS`, its signature `SHA256SUMS.sig` and the new
  `NorseParaCAD-<version>-x86_64.AppImage`, all from that GitHub release.
- **Checks before anything changes:** the signature on `SHA256SUMS` must be a valid Ed25519
  signature by a release key built into the program (`crates/norse-update/release-keys.txt`), and
  the SHA-256 of the download must match its line in `SHA256SUMS`. Only then is the file swapped in
  (atomically, in the same folder); the version you had stays next to it as `<file>.old`. If
  anything fails, your AppImage is left exactly as it was. Restart to use the new version: **Restart
  now** asks about unsaved documents first.
- **Only from an AppImage** in a folder you can write to. A build from source, or an AppImage in a
  read-only place, offers the release page in your browser instead.
- **Check a download yourself:** put the AppImage, `SHA256SUMS` and `SHA256SUMS.sig` from the
  release in one folder and run `sha256sum -c --ignore-missing SHA256SUMS`. The signature line in
  `SHA256SUMS.sig` is `sig <key id> <base64 Ed25519 signature>` over the exact bytes of `SHA256SUMS`;
  the public key with the same id is in `crates/norse-update/release-keys.txt`
  (`cargo run -p norse-update --features sign --bin norse-release -- verify --files SHA256SUMS` checks
  both).

All network code of the program is in one file, `crates/norse-update/src/net.rs`, and a test
(`crates/sf-guards/tests/network.rs`) keeps it that way.

## Quick start in 60 seconds

1. Click **New Part** on the Home screen.
2. Click **Start 2D Sketch** and pick a plane. Draw a **Rectangle** and a **Circle** inside it.
3. Click **Dimension** and give the two sides and the circle a size. The status line shows how many
   degrees of freedom are left.
4. Click **Finish Sketch**, then **Extrude** with a distance of 10 mm. The circle becomes a hole.
5. Select an edge, click **Fillet** and enter a radius of 2 mm.
6. Change a dimension of the sketch or a value of a feature, and the part rebuilds. Save with
   **File > Save**. To make a drawing, use **File > New Drawing** and then **Base View**.

Press the middle mouse button on any button to read a longer explanation of what it does. The
full walk-through, including a drawing, a print file and a machining plan, is in
[`docs/QUICKSTART.md`](docs/QUICKSTART.md).

## Build from source

You need a recent stable Rust (edition 2024), a C++ toolchain for OpenCASCADE, and Vulkan, Wayland
or X11 libraries.

```bash
bash tools/occt.sh               # builds the pinned OpenCASCADE 7.9.3 into third_party/ (slow, once)
unset LD_LIBRARY_PATH            # another program's library path can hide the bundled libraries
cargo build --release -p sf-gui  # the program: target/release/norseparacad
./target/release/norseparacad
```

To connect an AI agent to the open window, go to Settings > Agent and menus > Connect an AI program
and press a copy button: the MCP settings as JSON (Claude Desktop, Antigravity and others), the one
line for Claude Code, or just the command. They start `norseparacad --mcp-stdio`, which talks to
the window that is already open (every change still asks first). For a session without a window,
build `sf-mcp` with `cargo build --release -p sf-mcp` and run `sf-mcp --project <folder>`. A client
that wants every command as a tool of its own starts `sf-mcp --all-tools`, or sets
`NORSE_PARACAD_MCP_ALL_TOOLS=1` for `norseparacad --mcp-stdio`.
Release AppImages are built in a container, as described in
[`docs/BUILDING-RELEASES.md`](docs/BUILDING-RELEASES.md).

## Testing

There are over 4,000 tests. They check formulas against results worked out by hand, compare output
with frozen reference data, and run every command through the MCP tools. The GUI tests use
`egui_kittest` to click, drag and type with real pointer events. `tools/mutate.sh` changes a line of
the source to check that a test catches the change. `bash tools/check.sh` runs format, clippy
(warnings are errors) and the whole suite.

## Project layout

The project is a Cargo workspace of 34 crates in `crates/` that builds one program. The main ones:

| Crate | What it does |
|---|---|
| `sf-core` | Document model, parameters, units, the command bus and undo |
| `sf-kernel` | Safe Rust interface to OpenCASCADE (the only crate that touches it) |
| `sf-sketch` | 2D sketches, constraints and the solver |
| `sf-part` | Parts: the feature history that builds solids |
| `sf-assembly` | Assemblies, mates, joints and exploded views |
| `sf-drawing` | Drawing sheets, views, dimensions and symbols |
| `sf-sheet`, `sf-sculpt` | Sheet metal and flat patterns; sculpt layers |
| `sf-cam`, `sf-print` | Machining and G-code; print preparation and 3MF |
| `sf-fem`, `sf-analysis` | Finite-element and beam stress checks |
| `sf-standards`, `sf-catalog` | Standard data and the parts catalogue |
| `sf-mcp` | The MCP server: every command, behind a short tool list |
| `sf-gui` | The window program (`norseparacad`) |
| `norse-update`, `sf-update` | Check for updates on request: the shared Norse updater (signed releases, the only network code) and this program's settings |
| `sf-guards` | Project rules checked as tests (licence, naming, no `unsafe`, version pins) |

Other folders: `docs/` (documentation), `tools/` (build and check scripts), `assets/` (logo, icons,
fonts), `examples/` (example documents) and `oracle/` (reference data for tests).

### File format

A `.sforge` file is a ZIP archive. Inside are `manifest.json` (format, schema version, document
type, units), the model in `model/document.json`, extra documents in `extra/` and a thumbnail in
`preview/`. Content the program does not understand is kept unchanged when the file is saved again.

## Documentation

| Document | Contents |
|---|---|
| [`docs/QUICKSTART.md`](docs/QUICKSTART.md) | Ten minutes from a first sketch to a drawing, a print file and a machining plan |
| [`docs/KNOWN-LIMITS.md`](docs/KNOWN-LIMITS.md) | What does not work, what is partial and what has never been tried |
| [`docs/ANALYSIS.md`](docs/ANALYSIS.md) | The stress check: methods, contact, checks against hand calculations |
| [`docs/PRINT.md`](docs/PRINT.md) | Print preparation and the 3MF export |
| [`docs/CAM.md`](docs/CAM.md) | Machining operations and their limits |
| [`docs/BRAND.md`](docs/BRAND.md) | The name, the logo and the program's earlier names |

## Contributing and reporting problems

Bug reports and questions go to
[GitHub Issues](https://github.com/Norse-Software/NorseParaCAD/issues). A report is most useful
with the version, the steps to reproduce the problem and a small file that shows it. To get the
version, go to **View > About** and press **Copy diagnostics**. Report security problems privately as described in
[`SECURITY.md`](SECURITY.md), not in a public issue. Before you open a pull request, read
[`CONTRIBUTING.md`](CONTRIBUTING.md).

## Licence and credits

Norse ParaCAD is released under the [MIT licence](LICENSE). Copyright (c) 2026 Tux of Valhalla.
Published by Norse Software.

Based on Datum (now InventCraft, MIT licence), Copyright (c) 2026 SIA IITEG.

The original licence text is kept unchanged in [`LICENSES/`](LICENSES/). The libraries and fonts
that Norse ParaCAD uses keep their own licences, which are listed in
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md). The main one is OpenCASCADE Technology 7.9.3
(LGPL-2.1 with the Open CASCADE exception), which ships as a separate shared library.
