# Quick Model: pen-first "idea to printed part" (design and feasibility study, 1 Nov 2026)

Status: **proposal, nothing built** (apart from a measuring spike, `spikes/pen-input/`). Written for
Tux of Valhalla to decide on. The technical pen findings, with code references, are in
[`TABLET-FEASIBILITY.md`](TABLET-FEASIBILITY.md).

## Summary

* **What:** a *Quick Model* tab, a mode like *Sculpt*, in which a pen (or a mouse) sketches on a
  face, pulls closed shapes into solids, rounds edges by dragging and sends the part to the Print
  tab with one button. Every gesture ends in **ordinary commands of the existing command bus**
  (`sketch.*`, `feature.add_*`, `print.*`), so the result is a normal history-based part that stays
  editable in *3D Model*, can be undone step by step and is reachable by agents through MCP.
* **Why it can be fast:** tablet-first direct-modelling apps get their speed from about eight
  interactions (section 2.3): tap a face to sketch on it, shapes that snap and clean up, automatic
  filled regions, one push/pull arrow whose direction picks join or cut, typed numbers during a
  drag, drag-to-fillet on edges, one move/rotate gizmo, and undo that is always in reach. Norse
  ParaCAD already has the engines behind all eight; what it lacks is the pen-shaped front end.
* **The pen:** today a pen on Linux reaches egui as a mouse at best; on the development machine's
  compositor it probably gives hover but no click (read in the compositor's source; no tablet was
  attached to verify). Pressure, tilt, eraser and pad buttons need the Wayland tablet protocol,
  which the GUI stack does not bind. Recommended: a pen layer in the program now (works with mouse
  and with a pen through Xwayland), then a small Wayland tablet side channel, then winit's own pen
  events once egui adopts winit 0.31.
* **MVP:** "idea to a 3MF ready for the slicer in under 5 minutes", with a mouse and with a pen:
  tap a face, draw, pull, fillet, shell, Print now. Phases Q0 to Q3 plus a small Q5 (section 5).
* **Biggest risks:** pen clicks on native Wayland (needs the side channel), rebuild time of the
  geometry kernel during drags (mesh previews instead), and gesture misrecognition (keep the set to
  eight gestures, all with ribbon and keyboard equivalents).

## 1. Decisions needed from the owner

1. **Approve Quick Model as a ribbon tab** next to *Sculpt*, behind a Settings switch
   "Show Quick Model (preview)" while it is built (as the Print tab was).
2. **Approve the deliberate differences** from the CAD workflow (section 4.1): in Quick Model a left
   drag that starts on a face draws instead of orbiting; sketches are started and finished
   implicitly; the boolean of a pull is chosen by its direction (badge visible and changeable);
   values are set with handles in the view, with the normal dialog one double tap away.
3. **The pen route on Linux** (feasibility file, section 5): (a) document Xwayland / pen-as-mouse
   now, (b) build a Wayland tablet side channel in a new small crate `sf-pen` that needs **two
   `unsafe` calls** (an exception like `sf-kernel`'s, with a guard naming it), (d) move to winit's
   pen events when egui does. Recommended: a then b then d. Alternative: skip b and live with
   "pen as mouse, no pressure" on Linux until egui moves.
4. **The eight gestures** of section 4.3, and the pen button defaults (barrel 1 = radial menu,
   barrel 2 = orbit while held, eraser = erase).
5. **New engine work that Print now needs:** an automatic orientation (`print.orient` with
   `auto`), a rough time and material estimate (`print.estimate`, labelled as rough; Norse
   ParaCAD is not a slicer), and moving one body (today `feature.add_move` moves the whole part).
6. **Hardware:** answers to the questions in section 5.6 (tablet model, driver, hand, workflow), and
   one session with the tablet to run the spike and record strokes.

## 2. What makes the tablet-first workflow fast (research)

Facts first, from the vendor's public help centre and community forum of the best-known
tablet-first direct-modelling app, two trade-press reviews (2020 and 2021) and review sites; the
sources are listed by kind at the end (their addresses carry the product name, which this repository
does not print). Opinions follow in 2.3 and are marked as such.

### 2.1 The interaction loop (facts)

* **Pen and finger have separate jobs.** The pen creates and edits (draws profiles, places spline
  points, drags handles); fingers move the view (one finger orbits, two fingers pan, pinch zooms, a
  double tap with a finger on a face turns the view square to it). A pen tap selects a face or edge;
  a double tap selects the body; more taps add to the selection; a tap on empty space clears it.
* **The selection decides the tools.** The tool panel changes with what is selected, so menus stay
  shallow.
* **Sketching on a plane or a face** with line, arc, circle, ellipse, polygon, offset, trim and
  splines. Constraints such as tangent and symmetric are inferred while drawing; guide lines and
  guide points (end points, mid points, horizontal and vertical) appear while drawing; dimensions
  depend on what is selected (one line: length; two lines: distance or angle).
* **Closed loops become shaded regions** that can be tapped; nested loops make separate regions.
  When a region does not fill, there is a gap somewhere: forum threads show this is a common
  confusion.
* **Push/pull:** a selected face or region shows an arrow; dragging into a body cuts, dragging
  outward adds, a profile touching nothing makes a new body. A badge shows the boolean (union, new
  body, subtract, intersect) and can be overridden. Draft is an option of extrude. Revolve has no
  automatic boolean.
* **Edges:** select edges and drag the arrows; one direction gives a fillet, the other a chamfer.
  A typed value works too (positive fillet, negative chamfer). Tangent chains are taken in
  automatically. Variable-radius fillets are missing (a standing feature request).
* **Typed numbers while drawing or dragging** (a field next to the cursor). Keyboard input had bugs
  that were fixed in 2024 releases.
* **One move/rotate gizmo** for sketch items and bodies: axis arrows and rotation handles with
  dimension labels, a copy toggle, a pivot that snaps to faces, edges and axes.
* **Undo:** originally a two-finger tap was undo and a three-finger tap redo; in 2020 these became
  the operating system's three-finger swipe. Users still ask for the taps back, and an early
  complaint was that there was no undo button at all.
* **History:** the app started as direct modelling; a parametric history (a sidebar with the
  features) arrived in beta at the end of 2023 and in general release in 2024, designed so that a
  user who keeps the sidebar closed may not notice it. There is no switch to turn history off;
  "merge history" flattens it. Deleting a sketch can delete the bodies made from it, which forum
  users found surprising.
* **Export and printing:** STL, 3MF and many CAD formats; 3MF carries units, STL does not (a slicer
  reading an STL 10 times too large is a reported problem). In 2026 the app added a direct hand-off
  to several slicers (with a mesh-resolution setting and multicolour).

### 2.2 What users praise and criticise (facts, from reviews and forum threads)

* **Praised:** fast to learn, intuitive gestures, the pen/finger split "makes sense", good built-in
  help, robust geometry, good for concept work; high scores on review sites; hobby users who found
  general parametric CAD too complicated.
* **Criticised:** the subscription price (the most common complaint); weak assemblies; no variable
  fillet; the history mode broke the old direct habits and slowed some users down; big models (many
  bodies) are slow; mouse navigation on the desktop versions feels clumsy ("best on a tablet");
  double tap to select a body is unreliable and can clear the selection; pausing at the start of a
  stroke can start a selection instead of a sketch; undo gestures changed under the users.

### 2.3 The minimum core that gives most of the speed (opinion)

1. **Tap a face to sketch on it**: the plane comes from the tap, no plane dialog, no "start sketch".
2. **Few stroke shapes with live snapping** (line, rectangle, circle, arc) and inferred constraints
   instead of a constraint toolbar.
3. **Automatic region fill** for every closed loop, overlapping and nested, with clear feedback when
   a loop is not closed (show the gap).
4. **One push/pull arrow** for regions and faces; the direction picks join, cut or new body; a badge
   overrides it.
5. **Type a number at any moment** of a drag.
6. **Drag on edges** to fillet (and chamfer with the sign), with tangent chains.
7. **One move/rotate gizmo** with a snapping pivot and a copy toggle.
8. **Undo and redo always visible**, as buttons and keys, not only as gestures; and a straight
   path to a 3MF with units.

Also worth having: shell for printed enclosures, mirror, a linear/circular pattern handle. Leave out
of a first version: assemblies, drawings, variable fillets, freeform surfaces. The lessons from the
criticism: keep the history (Norse ParaCAD's strength) but never make the user manage it in this
mode; never make an essential action depend on a timed or multi-finger gesture alone; make the mouse
path as good as the pen path.

## 3. The pen in our stack (short; details in the feasibility file)

| Platform and route | Position, clicks | Hover | Pressure | Tilt, eraser, barrel | Pad keys |
|---|---|---|---|---|---|
| Linux, native Wayland (Hyprland), winit 0.30, today | **no clicks or drags** (read in source) | yes (cursor) | no | no | no |
| Linux under Xwayland (`env -u WAYLAND_DISPLAY`), today | yes | yes | no (dropped by egui-winit) | no | only if mapped to keys |
| Linux, OpenTabletDriver absolute mode, today | yes | yes | no | no | as its bindings |
| Linux, Wayland side channel `sf-pen` (proposed) | yes | yes (+distance) | yes | yes | yes |
| Windows, winit 0.30, today | yes (as touch) | yes | **yes** (touch force) | no | driver mapping |
| macOS, winit 0.30, today | yes (as mouse) | yes | no | no | driver mapping |
| Any, winit 0.31 once egui moves | yes | yes | yes | yes (Wayland, Windows) | not in winit |

The spike `spikes/pen-input/` logs what egui receives (`egui-events`) and what the compositor
announces (`tablet-probe`); run on this machine, the compositor advertises the tablet protocol
(version 1) and no tablet.

## 4. The design

### 4.1 A mode that produces ordinary features (and where it differs on purpose)

The owner's rule for the program is *same style, layout and workflow as the CAD part, never a new
interaction model*. Quick Model keeps to it in everything that is structure:

* It is **a ribbon tab** drawn with the same ribbon code, groups, icons, tooltips (short and
  extended, middle click) and accessible names as every other tab. The model tree, the parameter
  table, the view cube, the status line and the radial quick menu stay where they are.
* It **creates the same objects**: a sketch (with real constraints and dimensions) on the tapped
  face, an extrude, a revolve, a fillet, a shell, a combine, a mirror, a pattern. They appear in the
  tree with their normal names and icons; double tap (or double click) on one opens its normal
  dialog; *3D Model* and the Sketch tab edit them as if they had been made there.
* It **sends only existing commands** through `Live::command`, inside `session.begin_group` /
  `session.end_group`, so one gesture is one undo step, and an agent can make the same part with the
  same commands over MCP. New commands (section 4.17) are added to the registry like any other.
* It **never hides the history.** It just does not ask the user to manage it.

It differs, deliberately, where the pen needs it:

* **Left drag on a face draws** (in *3D Model* it orbits). A left drag on empty space still orbits,
  as everywhere; the middle button, the wheel, the view cube, the SpaceMouse and touch navigate as
  today. This is the same exception *Sculpt* already makes for its brushes.
* **No ceremony for sketches:** the first stroke on a face starts the sketch; pulling a region or
  leaving the face finishes it. The sketch stays an ordinary sketch in the tree.
* **Strokes are cleaned up** into exact lines, rectangles, circles and arcs with constraints.
* **The boolean follows the drag direction** (out of a body joins, into it cuts, in free space a new
  body), always shown as a badge that can be changed before letting go.
* **Values are set by handles in the view** (arrows, rings, a radius handle) with live labels and
  typed numbers, instead of a dialog first.

### 4.2 Screen layout

```text
+------------------------------------------------------------------------------------------+
| [Undo][Redo]  File  3D Model  Quick Model  Sculpt  Surface  Design  Inspect  Manage  View |
| Create: [Draw][Line][Rect][Circle][Arc] | Shape: [Pull][Fillet][Shell][Combine]          |
| Repeat: [Mirror][Pattern] | Move: [Move][Rotate] | Output: [Print now]                    |
+--------+-------------------------------------------------------------------+-------------+
| Model  |  +--+                                                             | Parameters  |
| tree   |  |Dr|   pen strip (optional, opposite the drawing hand)           | (as today)  |
|        |  |Pu|                                                             |             |
| Sketch1|  |Fi|          .-----------.        hovered face: light outline   |             |
| Extr.1 |  |Mv|         /  #######  /|       ### region fill: tap to pull   |             |
| Fillet1|  |Mi|        /  #######  / |            ^                         |             |
|        |  |Un|       '-----------'  |            |  12.0 mm   [Join v]     |             |
|        |  |Re|       |            | /   pull arrow, live label, badge       |             |
|        |  |##|       |            |/                                        |  view cube  |
|        |  |Pr|       '------------'                                        |             |
+--------+--+--+-------------------------------------------------------------+-------------+
| Tap a face to sketch on it. Pen: in range, pressure 0.42.        Part ready: Print now >  |
+------------------------------------------------------------------------------------------+
```

* **Ribbon groups** (same style as other tabs): *Create* (Draw = automatic shape, Line, Rectangle,
  Circle, Arc), *Shape* (Pull, Fillet, Shell, Combine), *Repeat* (Mirror, Pattern), *Move* (Move,
  Rotate), *Output* (Print now). Each button arms the tool; the pen's automatic tool (*Draw* plus tap
  rules) is the default.
* **Pen strip** (Settings, on by default when a pen has been seen): a slim column of 48-point buttons
  at the view's edge opposite the drawing hand: Draw, Pull, Fillet, Move, Mirror, Undo, Redo, a
  keypad button (`##`, for typing numbers without a keyboard) and Print now. Same handlers as the
  ribbon buttons, same tooltips. It exists because a pen user's hand is in the view, far from the
  ribbon.
* **Radial menu at the pen:** the existing quick menu (`docs/QUICKMENU.md`, one table), opened by
  barrel button 1 or a long press; its rows for face, edge, body, sketch object and empty space
  already hold the right commands.
* **Status line** says what a tap would do here, and shows the pen state (in range, pressure).

### 4.3 The gesture vocabulary (eight core gestures)

| # | Pen | On screen | Commands it calls | Mouse / keyboard equivalent |
|---|---|---|---|---|
| 1 | **Tap** (tip down and up within 250 ms, under 6 points of movement) | selects the face, edge, region or body under the tip (hover showed it first); on a closed region: the pull arrow appears; on empty space: clears | none (selection), `part.regions` to name the region | left click; Esc clears |
| 2 | **Stroke on a face or the ground plane** (with *Draw* armed, or starting on a face) | ink follows the tip (width from pressure, as feedback only); on lift it snaps to an exact line, rectangle, circle, arc or polyline with dimension hints; closed loops fill | first stroke: `sketch.new` with `face` (or the plane); then the new `sketch.add_stroke` (recognises and calls `sketch.add_line` / `add_rectangle` / `add_circle` / `add_arc` / `add_polyline` / `add_spline` and `sketch.constrain`) | left drag from a face; L, R, C, A force the shape; Shift while drawing keeps the raw polyline |
| 3 | **Drag the pull arrow** of a region or a face | ghost of the swept volume, live distance label, badge Join / Cut / New (by direction, changeable with a tap or Tab), typed number at any time | region: `feature.add_extrude` (`regions`, `distance`, `operation`); a body's face with no sketch: `feature.add_face_edit` (`kind: move`) | left drag on the arrow; type `12` Enter; Tab cycles the badge |
| 4 | **Drag on an edge** (or a tangent chain) | radius handle and a ghost of the rounded strip; past zero the other way it becomes a chamfer | `feature.add_fillet` (`edges`, `radius`) or `feature.add_chamfer` (`edges`, `distance`) | same with the mouse; type `3` (fillet) or `-1` (chamfer) |
| 5 | **Scratch out** (a zig-zag with at least three reversals over an object) **or touch with the eraser end** | the object flashes, then is removed; a feature that others depend on is refused with the normal message | `sketch.remove_entity`; `feature.remove` | select, then Delete |
| 6 | **Long press** (500 ms still) **or barrel button 1** | the radial quick menu round the tip, for what is under it | the sector's command (quick menu table) | right drag, as today |
| 7 | **Drag a body's gizmo** (tap a body, then *Move*; or press on the body with barrel 2 held) | arrows and rings with labels, copy toggle; dropping a body into another opens a small ring Join / Cut / Intersect / Keep apart | the new `feature.add_move` with `bodies` (section 4.17), then `feature.add_combine` | same gizmo with the mouse; G then X/Y/Z and a number |
| 8 | **Navigate**: barrel button 2 held + drag orbits (+ Shift pans); fingers on a touch tablet: one orbits, two pan and pinch | the view moves; nothing is selected | camera only | as today: left drag on empty space orbits, middle pans, wheel zooms, view cube, SpaceMouse |

Not gestures, on purpose: **undo and redo** are buttons (strip and quick bar), keys (Ctrl+Z,
Ctrl+Y) and, if mapped, pad express keys; an optional two-finger tap for undo can be switched on for
touch tablets. Research shows users rely on undo and suffer when its gesture changes.

### 4.4 Pen buttons, eraser and pad (defaults, all changeable in Settings)

| Control | Default | Choices |
|---|---|---|
| Tip | gestures 1 to 5, 7 | (fixed) |
| Barrel 1 (lower) | radial quick menu | right click, middle click (extended tooltip), undo, none |
| Barrel 2 (upper) | orbit while held (Shift: pan) | pan, radial menu, none |
| Eraser end | erase (gesture 5) | undo, none |
| Pad express keys | not handled by the program until the side channel exists; map them in the compositor or driver to the program's shortcuts (Ctrl+Z, Ctrl+Y, Esc, Enter, F for fit, Space for the radial menu) | with `sf-pen`: a list in Settings |
| Touch ring or strip | zoom (with `sf-pen`) | brush size in Sculpt, scroll |

The extended tooltip rule (middle click) gets a pen equivalent: barrel 1 held over a button for
300 ms shows the extended text, so pen-only users can read it.

### 4.5 Hover feedback

While the pen is in range (pointer motion before contact), the view highlights what a tap would act
on: a face (light outline), an edge (thick line), a closed region (fill), a handle (grows). Near the
tip a small icon says what will happen (pencil: draw here; arrow: pull; arc: fillet). Hover works
today through the cursor on Hyprland and X11; with the side channel the hover distance can fade the
highlight in as the pen comes closer.

### 4.6 Smart snapping and shape cleanup

* **During a stroke:** snap the tip to end points, mid points, centres, crossings, the sketch origin,
  edges of the face, and horizontal/vertical alignment with existing points (dashed guide lines, as
  the sketch tools do; this partly exists and is listed as partial in `docs/KNOWN-LIMITS.md`).
  Snap radius in screen points (default 8), so it works at every zoom.
* **On lift, the stroke is classified** (pure Rust, in `sf-sketch`):
  * resample to equal spacing, smooth with a small window, find corners by turning angle and speed
    (the pen is slower at corners);
  * fit candidates: one line (residual under 2 % of length), circle (algebraic fit, roundness and
    closure), arc (three-point fit on an open curve), rectangle (closed, four corners, near-right
    angles, sides near axis-aligned in the sketch), polygon / polyline (corners), spline (smooth,
    open, none of the above);
  * pick the simplest candidate within its tolerance; a closed stroke whose end is within the snap
    radius of its start is closed exactly;
  * **constraints from the fit:** horizontal and vertical for sides within 5 degrees, perpendicular
    corners for a rectangle, equal sides when within 5 %, tangent where a stroke leaves an arc
    smoothly, coincident at snapped points; all as ordinary `sketch.constrain` calls, so the solver
    (`sf-sketch`) keeps them;
  * **dimension hints:** the rectangle's width and height, the circle's diameter, rounded to the grid
    step of the zoom level (1 mm, 0.5 mm, 5 mm), shown as editable labels; tap one (or type) to fix
    it as a driving dimension (`sketch.set_dimension`).
* **Escape hatches:** Shift (or barrel 2 while drawing) keeps the raw polyline; a forced shape key
  (L, R, C, A) skips classification; undo takes the whole stroke back.

### 4.7 Typed numbers and on-canvas entry

During any drag (pull, fillet, gizmo, a dimension hint), typing digits opens a small field at the
label: `12`, `12.5`, `=width/2` (expressions as the parameter table takes them), Enter applies,
Esc cancels the typing but keeps the drag. Tab moves between the two numbers of a rectangle or
between the badge choices. For pen-only use the keypad button opens an on-screen keypad (digits,
point, minus, Enter, Esc) next to the label, placed away from the drawing hand.

### 4.8 Handles: push/pull, fillet, gizmo

* **Push/pull arrow:** drawn at the region's centroid (or the face's), along the normal, 60 points
  long; drag maps to distance by projecting the pointer onto the arrow's line in screen space
  (stable when the arrow points at the eye: then the vertical screen motion is used). Snaps: whole
  millimetres at normal zoom, the height of other faces of the part (dashed line when level), zero.
  The badge decides `operation`: drag away from material = `join` when the profile lies on a body's
  face, `new` when it lies on a free plane and the sweep meets no body; drag into material = `cut`.
* **Fillet handle:** a small ball at the middle of the edge, dragged along the bisector of the two
  faces; distance from the edge is the radius; the other way past zero gives a chamfer distance. The
  tangent chain of the picked edge is taken by default (one tap on the chain hint removes it).
* **Gizmo** (move/rotate; scale for sketch items only): three arrows, three rings, a centre square
  for free moves in the view plane; labels with typed numbers; snapping to 1 mm and 15 degrees; a
  copy toggle; the pivot snaps to faces, edges and axes under the pen. The same gizmo is wanted by
  the Print tab's toolbar, so it is built once as a shared
  handles layer.

### 4.9 Sketch plane, regions, symmetry, booleans, patterns

* **Sketch plane by touching a face:** tap (or start a stroke on) a flat face: `sketch.new` with that
  `face`; on empty space the ground plane (XY) or the plane most facing the view. A curved face is
  refused with a hint ("sketch on a flat face or a work plane").
* **Auto closed-profile fill:** after each stroke the GUI asks `part.regions` (backed by
  `sf_profile::sketch_regions`) and fills each region; three overlapping circles give seven
  regions, as the engine already counts them. An open loop shows its two loose ends with a red ring
  and a "close" tap target that adds the missing line.
* **Symmetry:** a *Mirror* toggle while sketching mirrors each stroke about the sketch's vertical or
  horizontal axis (`sketch.mirror` plus a `symmetric` constraint); on bodies, *Mirror* then tap a
  plane or flat face runs `feature.add_mirror`.
* **Quick boolean:** by the pull direction (4.8) and by dropping a moved body into another (gesture
  7, `feature.add_combine`).
* **Repeat/pattern handles:** select a feature, tap *Pattern*: an arrow for the spacing and a `+`/`-`
  pair for the count (rectangular), or a ring for the angle and count (circular round the nearest
  axis); `feature.add_pattern`.

### 4.10 Print now

One button (ribbon *Output*, pen strip, quick bar) that runs, in one undo group:

1. `print.create` if the part has no print recipe (default bed or the last used bed profile);
2. `print.orient` with the **new `auto`** choice (section 4.17): try each large flat face down and the
   six axis directions, score each by overhang area beyond the overhang angle, height and contact
   area, keep the best; the user can tap another face to lay it flat (`print.orient` with `face`);
3. `print.support_suggest` when the check finds overhang that needs support (the user decides);
4. `print.check`, shown as the three-level headline the Print tab already uses (Ready / Needs
   attention / Stopped);
5. a card with a **rough time and material estimate** (the **new `print.estimate`**: wall and infill
   volume over a volumetric flow, plus a per-layer allowance; labelled "rough, the slicer decides");
6. *Export 3MF* (`print.export`) with a name from the part; and a link "Open in Print tab" for the
   full workspace.

### 4.11 Pressure: where it helps

* **Ink width** while drawing a stroke (feedback only: the cleaned shape does not depend on it).
* **Sculpt strength** in the *Sculpt* tab (a quick win once pressure arrives: the brush's depth and
  strength times the pressure curve), and tilt for the flatten plane.
* **Pull damping** (off by default): light pressure moves in fine steps (0.1 mm), firm pressure in
  coarse steps (1 mm).
* **A reliable tap:** a tip threshold from Settings decides contact, so a light touch is not a click.

### 4.12 Settings page "Pen and touch"

* Pressure curve (dead zone, gamma, maximum) with a live test area and a bar; tip threshold.
* Barrel buttons and eraser mapping (4.4); pad keys (with `sf-pen`).
* Left-handed (moves the pen strip, the keypad and the labels to the other side).
* Touch: navigate only (default) / off; ignore touch while the pen is in range (default on).
* Tap time and distance, long-press time, double-tap time.
* "Show pen strip", "Clean up strokes", snap radius.
* "Record strokes for bug reports" (off; writes stroke files to the settings folder only when on).
* A read-only line: which input route is active (mouse emulation, Xwayland, side channel) and the
  last pen seen (name, tool type, capabilities).
* No position calibration: mapping the tablet to a screen is the compositor's or driver's job.

### 4.13 Left hand, mouse only, touch and pen, accessibility

* **Left-handed:** mirrors the strip and keypad side, puts handle labels up-right instead of
  up-left of the tip so the hand does not cover them, and turns the radial menu's "Repeat last"
  sector to the free side.
* **Mouse only:** every gesture has a mouse form (table 4.3); the strip and keypad are optional; the
  MVP is accepted only when the 5-minute demo works with a mouse alone.
* **Touch and pen together:** fingers navigate (one orbits, two pan and pinch), the pen draws and
  picks; touches are ignored while the pen is in range and for 300 ms after.
* **Accessibility:** all buttons have accessible names and tooltips; no action needs a timed or
  multi-finger gesture alone; handle colours are also told apart by shape (arrow, ball, ring) for
  colour-blind users; hit targets at least 32 points (48 on the strip); keyboard: Tab cycles handles,
  arrow keys nudge, Enter applies.

### 4.14 What is reused

| Need | Existing piece |
|---|---|
| Constraints and dimensions from cleaned strokes | `sf-sketch` solver and `sketch.constrain`, `sketch.set_dimension` (26 constraint kinds, including horizontal, vertical, equal, tangent, symmetric, midpoint) |
| Closed regions, numbered | `sf-profile` (`sketch_regions`, `sketch_profile`), `part.regions` (area and a point per region) |
| Features | `feature.add_extrude` (join, cut, intersect, new body), `add_revolve`, `add_fillet`, `add_chamfer`, `add_shell`, `add_face_edit` (move, delete, rotate), `add_mirror`, `add_pattern`, `add_combine` |
| Sketch on a face | `sketch.new` with `face` |
| Picking faces and edges under the pen | `sf-viewport` GPU id buffer and `pick_cpu` |
| Radial menu | `crates/sf-gui/src/quickmenu.rs` (`TABLE`) |
| One gesture, one undo step | `session.begin_group` / `session.end_group` (as Sculpt strokes do) |
| Tooltips, shortcuts, settings | `tips_data.rs`, `shortcuts.rs`, `settingsui.rs` |
| Print path | `print.create`, `print.orient`, `print.support_suggest`, `print.check`, `print.export`, the bed drawing |
| Pressure in a brush | `sculptview.rs` (brush strength) |

### 4.15 What must be built new

1. **Pen event layer** (`crates/sf-gui/src/pen.rs`, pure logic plus sources): one stream of
   `PenSample { time, pos, pressure, tilt, twist, distance, tool, buttons, in_contact, source }` per
   frame (all samples, not only the last), from egui's pointer and touch events today and from the
   side channel later; tip threshold and pressure curve; palm rejection.
2. **Wayland tablet side channel** (`crates/sf-pen`, Linux, optional): feasibility file 5b.
3. **Gesture recogniser** (`crates/sf-gui/src/quick/gesture.rs`, pure): tap, double tap, long press,
   stroke, scratch-out, drag on handle, barrel-held drag; with the timing and distance settings.
4. **Stroke classifier and shape cleaner** (`crates/sf-sketch/src/stroke.rs`, pure, no GUI) and the
   commands `sketch.recognise_stroke` (read only: what would this stroke become) and
   `sketch.add_stroke` (write).
5. **Handles and gizmo layer** (`crates/sf-gui/src/handles.rs`): arrow, ball, ring, gizmo; screen
   projection through the view camera; hit tests; drag to value with snapping; shared with the Print
   tab toolbar.
6. **On-canvas numeric entry** and the keypad.
7. **Mesh previews** (prism of a region, offset face, rounded strip) drawn with the egui painter over
   the 3D image, as Sculpt's heat map is.
8. **The Quick Model tab** (`crates/sf-gui/src/quickui.rs`): ribbon groups, strip, status texts,
   pointer routing next to `sculpt_pointer` in `shell.rs`.
9. **Engine additions:** `feature.add_move` for chosen `bodies`; `print.orient` `auto`;
   `print.estimate`; optionally `part.preview` (build a feature without keeping it and return its
   mesh, for exact previews where the kernel is fast enough).

### 4.16 Performance budget

| Step | Budget | How |
|---|---|---|
| Frame while drawing or dragging | 16.7 ms (60 fps); our UI is about 0.3 to 0.5 ms today (GUI spike measurement) | everything below runs off the session thread or is tiny |
| Pen layer per frame | < 0.2 ms | plain arithmetic |
| Stroke classification on lift | < 5 ms for 2 000 samples | O(n) resampling and fits |
| Ink and snapping during a stroke | < 1 ms | nearest-point search over the sketch's points (grid hash past a few thousand) |
| Push/pull preview | < 5 ms, **always** | a mesh prism from the region's triangles (tessellated once when the region fills), not the kernel |
| Fillet preview | < 5 ms | quarter-cylinder strip along the edge polyline |
| Committed feature (on release) | target < 150 ms for a typical printable part (< 50 features, < 2 000 faces), shown as "building" over the ghost until the session answers | the existing rebuild on the session thread; measure in phase Q0 |
| Exact preview where cheap | when the last rebuild took < 50 ms, ask `part.preview` with a 100 ms debounce | falls back to the mesh ghost when slower |

The kernel is too slow for live previews of booleans and fillets on bigger parts: the mesh ghosts
are therefore the design, and the exact shape arrives on release.

### 4.17 Data model and commands

* **Document (`.sforge`): no change.** Quick Model makes ordinary sketches and features. No stroke
  data is stored in the document.
* **Settings (`gui.json`):** a `pen` section (curve, thresholds, button mappings, left-handed,
  touch mode, strip, cleanup, snap radius, recording).
* **New commands (all in the registry, all on MCP):** `sketch.recognise_stroke`, `sketch.add_stroke`
  (points in sketch coordinates or in 3D with a face; returns the shapes and constraints made),
  `feature.add_move` gains `bodies`, `print.orient` gains `auto: true`, `print.estimate`, and
  optionally `part.preview`. An agent can therefore "draw" a stroke and get the same cleaned shape a
  pen would.

### 4.18 Testing (and how to verify without a tablet)

* **Pure tests with formulas** (repository rule: expectations computed in the test):
  * shape cleaner: a 40 x 20 rectangle drawn as a noisy polyline (noise 1.5 mm, rounded corners,
    a small overshoot) becomes a rectangle 40 x 20 within 0.5 mm, sides horizontal and vertical; a
    noisy circle of 64 points gives the fitted radius within 2 %; an L-shaped polyline is not
    mistaken for a rectangle; a slow wobbly line stays a line; a closed stroke 3 points short closes;
  * gesture recogniser: tap with 3 points of jitter, long press, scratch-out with three reversals,
    a drag that starts on a handle, a barrel-held drag;
  * pen layer: a sample stream with pressure crossing the tip threshold gives exactly one press and
    one release; samples between frames are all kept; touches during pen proximity are ignored.
* **Mouse tests with egui_kittest** (`walkthrough.rs` pattern): synthetic `PointerMoved`,
  `PointerButton` and `Touch { force }` events through `Harness::event`. Scenario: Quick Model tab,
  tap the ground, stroke a rectangle, type 40 Tab 20, pull and type 10: volume 8 000 mm^3; drag an
  edge of length 40 to radius 2: the volume drops by (1 - pi/4) * r^2 * L (computed in the test);
  shell 1.5 with the top open; Print now: `print.check` Ready and a 3MF on disk, read back. The same
  scenario with pressure values checks that pressure changes only the ink, not the shape.
* **Recorded stroke replays:** the spike will record strokes on the owner's tablet to JSON (time,
  position, pressure, tilt, buttons); a corpus under `crates/sf-gui/tests/strokes/` is replayed
  through the harness at the recorded times, so real hand jitter and real report rates are tested
  forever after one session with the tablet.
* **Mutation checks** for every new piece (`tools/mutate.sh`), as the rules require.
* **Side channel without hardware:** the translation from protocol events to `PenSample` is a pure
  function tested with event lists; `tablet-probe` checks the compositor side. A virtual tablet
  through uinput could test the whole path, but it moves the real cursor, so it may only run in a
  session the owner sets aside.
* **Real-window and hardware checks** are for a person to do by hand:
  native Wayland, Xwayland, pressure curve feel, left hand, touch and pen together, a 5-minute timed
  demo with mouse and with pen.

## 5. Roadmap

Effort: **S** = up to 2 agent days, **M** = up to a week, **L** = more.

| Phase | Content | Effort | Depends on | Agent |
|---|---|---|---|---|
| **Q0** | Owner runs the spike with the tablet (both programs, 10 minutes), answers 5.6; measure rebuild times of extrude, fillet and shell on three printable parts | S | a tablet session | Sonnet (timing test), owner |
| **Q1** | Pen layer from egui events; Settings "Pen and touch"; pressure in Sculpt brushes; kittest helpers for pen events; Xwayland note | M | Q0 | Opus (layer), Sonnet (settings, tooltips) |
| **Q2** | Stroke classifier and shape cleaner in `sf-sketch`; `sketch.recognise_stroke`, `sketch.add_stroke`; formula tests; first stroke corpus | M | Q0 corpus helps, not required | Opus |
| **Q3** | Quick Model tab: ribbon, strip, tap face to sketch, draw with snapping, region fill and gap marks, pull arrow with mesh preview and auto boolean, typed numbers and keypad, undo groups, mouse parity | L | Q1, Q2 | Opus (handles, pointer routing), Sonnet (ribbon, tips, tests) |
| **Q4** | Fillet/chamfer handle, shell, mirror, move/rotate gizmo (shared handles layer), quick combine by drop, pattern handle; `feature.add_move` for bodies | M | Q3 | Opus (gizmo math), Sonnet (dialog links, tests) |
| **Q5** | Print now: `print.orient` `auto`, `print.estimate`, one-button flow, card | M | Q3 (button), independent engine work | Sonnet (estimate formulas, card), Opus (orientation scoring) |
| **Q6** | Wayland tablet side channel `sf-pen` (pressure, tilt, eraser, barrel, pad, ring); guard exception; switch on in Settings | M to L | decision 3, Q1 | Opus |
| **Q7** | Touch and pen together, left hand, accessibility pass, exact previews (`part.preview`), real-window round with the owner | M | Q3 to Q6 | Sonnet, owner |
| later | Move the pen layer's source to winit's pen events when egui adopts winit 0.31; Windows (pen as touch with pressure works on day one) and macOS | S to M | upstream | Sonnet |

**MVP = Q1 + Q2 + Q3 + the Print now button of Q5 (with lay-flat by tapping a face if `auto` is not
done yet).** It is "demonstrably idea to printed part in under 5 minutes" when this script is timed
by the owner, once with a mouse and once with the pen (under Xwayland until Q6), and also runs as a
kittest scenario:

1. Quick Model tab; tap the ground; draw a rectangle; type 80 Tab 50 (a phone stand base).
2. Pull it up 6 mm (the first body: the badge says New).
3. Tap the back third of the top face; draw a rectangle across it; pull 60 mm.
4. Draw a circle on the front face of the upright; pull it into the part (Cut, automatic): a cable
   hole.
5. Drag the long edges to a 3 mm fillet; shell is not needed here.
6. Print now: auto orientation (or tap the bottom face), check Ready, Export 3MF.

### 5.1 Risks

1. **Pen clicks on native Wayland:** without the side channel the pen does not click on Hyprland
   (read in source). Mitigation: Xwayland or pen-as-mouse drivers until Q6; Q6 is the fix.
2. **Kernel latency during drags:** booleans and fillets on bigger parts take longer than a frame.
   Mitigation: mesh ghosts always, exact result on release, `part.preview` only when cheap; fillets
   that fail in the kernel show the reason on the ghost.
3. **Gesture ambiguity and conflicts:** stroke versus tap versus drag, rectangle versus polyline,
   pen jitter, and the left drag that orbits in other tabs. Mitigation: eight gestures only, strict
   thresholds from Settings, a visible badge for every guess, Shift and forced-shape keys, and the
   same undo step for every gesture.
4. **The `unsafe` exception** for the side channel, and Wayland threading (a reader thread on
   winit's connection). Mitigation: a tiny crate, reviewed, behind a switch, with a guard.
5. **Compositor differences:** Hyprland sends no pressure 0 before lift; other compositors differ in
   emulation. Mitigation: the pen layer never trusts the last pressure at lift; tests per compositor
   on the checklist.

### 5.2 Questions for the owner (before Q0)

1. Which tablet exactly (model and year)? A pen display (screen under the pen) or an opaque tablet
   on the desk? Size?
2. Does it have touch? Express keys, a touch ring or strip, a dial? How many barrel buttons, and does
   the pen have an eraser end?
3. Connected by USB or Bluetooth? Which machine and system will you use it on (this Arch machine with
   Hyprland, the Slackware machine, both)?
4. Driver stack today: the kernel driver with libinput (default), xf86-input-wacom under X11, or
   OpenTabletDriver? Any Hyprland `input:tablet` settings (output, region)?
5. Right- or left-handed? Is a keyboard beside the tablet (for numbers and Shift), or should pen-only
   work be possible?
6. Is running under Xwayland acceptable as a temporary way (until the side channel), even if text is
   less sharp at 150 % scaling?
7. Do you accept a small crate with two `unsafe` calls for the Wayland side channel (decision 3)?
8. Which first parts do you want to make in under 5 minutes (these become the demo scripts and the
   test corpus)?
9. Do you want pressure to do anything in Quick Model beyond ink and Sculpt (for example pull
   damping), or keep it simple?
10. Should the Print now button export straight away when the check is Ready, or always stop at the
    card?

## 6. Not verified

No tablet was attached to the development machine, so nothing in this file has been tried with a
pen. The compositor behaviour is read in its source, the tablet-first app's workflow is summarised
from its public documentation, forum threads and reviews (several help pages were read as search
excerpts because the help centre refused direct fetches), and the effort estimates are judgement.

## Sources (looked up 1 Nov 2026)

* **Tablet-first direct-modelling app (facts of section 2):** the vendor's help centre articles on
  gestures and the cheat sheet, sketch and grid settings, extrude and automatic boolean, chamfer and
  fillet, the move/rotate gizmo, navigation presets and slicer export (2024-2026, read as search
  excerpts); the vendor's community forum threads on undo gestures (2020-2025), pen selection
  (2025), closed-profile detection (2025-2026), numeric input (2024), history mode and direct
  modelling (2024, 2026), export units (2024), performance (2024) and the slicer integration
  release (8 Jul 2026); the vendor's blog post on history-based modelling (20 Dec 2023); two
  trade-press reviews (June 2020; September 2020, updated February 2021); review aggregator pages.
  Their addresses carry the product's name and are therefore not printed in this repository.
* Gesture recognisers of the "$" family (single stroke, multistroke, point cloud; BSD licence):
  <https://depts.washington.edu/acelab/proj/dollar/index.html>.
* "Interactive beautification: a technique for rapid geometric design" (UIST 1997): inferring
  constraints from rough strokes and offering candidate results.
* "PaleoSketch: accurate primitive sketch recognition and beautification" (IUI 2008): recognising
  lines, polylines, circles, ellipses and arcs.
* "Sketch-based modeling: a survey", Computers & Graphics 33(1), 2009:
  <https://doi.org/10.1016/j.cag.2008.09.013>.
* Pen-stack sources: see the list at the end of [`TABLET-FEASIBILITY.md`](TABLET-FEASIBILITY.md).
