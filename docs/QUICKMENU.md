# The radial quick menu (a user wish, 25 Oct 2026)

Press the right mouse button on a body, a face, an edge or a sketch object, drag in a direction and
let go: the command in that direction runs. Checked by `crates/sf-gui/tests/quickmenu.rs`. A real
window has **not** been looked at (see the end).

## How the mouse works

| Gesture | What it does |
|---|---|
| Right press and drag **starting on** a body, face, edge or sketch object | opens the ring round the press point (the object is selected, as a click would) |
| Right press and drag starting on nothing | moves the view, as before (3D: turns it like a trackball; sketch: pans) |
| Middle button drag | moves the view, as before |
| Right click, no drag (egui's limit is 6 px) | the list menu, as before |
| Ctrl + right drag, anywhere | the ring for empty space (3D view) or for the open sketch (sketch view) |
| Shift + right drag on a face or an edge | the ring of its body (a part's picks are faces and edges, so this is how a part reaches the Body set; an assembly, or the "Bodies" pick filter, gives it without Shift) |
| Settings, "Radial quick menu" off | a right drag always moves the view (saved in `gui.json` as `radial_menu`; default on) |

The direction picks the sector: the angle from the press point, clockwise from straight up, 45
degrees per sector, each centred on its direction (`quickmenu::sector_at`). Inside 24 points of the
press point (`DEAD_ZONE`) nothing is chosen. Letting go in a sector runs it; letting go in the dead
zone, or pressing Esc, cancels. A grey sector (the command cannot be given now, or does not exist
yet) is not selectable: letting go on it does nothing and the status line says why.

The ring is drawn once the button has been held 150 ms (`SHOW_AFTER`), wherever the pointer is. A
stroke that is let go before that, outside the dead zone, is a flick: its command runs and the ring
is never shown. The ring is moved in so that it stays inside the window; the direction is still
measured from where the button went down.

## The table

ONE table, `TABLE` in `crates/sf-gui/src/quickmenu.rs`. Each row is a context with eight sectors,
clockwise from straight up: up, up-right, right, down-right, down, down-left, left, up-left.
Empty sectors (`None`) are not drawn.

| Context | up | up-right | right | down-right | down | down-left | left | up-left |
|---|---|---|---|---|---|---|---|---|
| Open sketch (Ctrl) | Finish Sketch | Line | Rectangle | Circle | Trim | Dimension | Undo | Repeat last |
| Sketch object | Delete | Construction | Fix | Dimension | Trim | Offset | Mirror | Properties |
| Face | Sketch on face | Extrude | Fillet | Hole | Shell | Draft | Offset face (not made yet) | Appearance |
| Edge | Fillet | Chamfer | Select chain | Hide | Measure | | | |
| Body (Shift) | Move | Hide | Delete (not made yet) | Appearance | Properties | Mass properties | Split | Mirror |
| Empty space (Ctrl) | Repeat last | Undo | Redo | Fit | Home view | Create sketch | Show/Hide | Settings |

This is the starting point Tux approved on 26 Oct 2026; it is adjusted as user feedback comes
in. The order is the order of the proposal, not yet tuned so that one direction means one command
everywhere (Hide is up-right in a body and down-right in an edge; Fillet is up in an edge and
right in a face).

## How to edit it

A sector is `slot(label, act)` or one of the short forms:

* `rb("Extrude")`: the ribbon (or quick bar) button of that name, run by `Shell::run_command`;
* `rb_as("Sketch on face", "Start 2D Sketch")`: other words on the sector than on the button;
* `sk("Line")`, `sk_as("Fix", "Grounded")`: a button of the Sketch tab, run by `Shell::sketch_press`;
* `slot("Repeat last", Act::Repeat)`, `Act::HideSelected`, `Act::ShowHide`, `Act::SelectChain`:
  the few things that are not a ribbon button (Hide is the list menu's "Hide selected", and so on);
* `later("Offset face", "what is missing")`: a grey sector that says "not made yet".

To move a command to another direction, move it in the array. To add a command, give the name of
an existing button; there is no logic to write. Whether a sector is grey comes from the same rules
as the button (`Shell::why_grey`, the Sketch tab's `look_of`; Undo and Redo also need something to
undo or redo). The test `the_table_has_the_agreed_sets_and_every_sector_is_a_button_that_exists`
holds the agreed words: change it on purpose when the table changes.

"Repeat last" gives the last command once more: every ribbon, quick bar, list-menu and ring
command is remembered by `run_command`, `sketch_press` and the ring's own commands
(`Shell::last_command`); giving it again does not change what is remembered.

## Seen by a screen reader

Each sector is a button named `Quick menu sector <label>` (grey ones are disabled); the ring itself
is `Quick menu: <context>`. The ring is painted with the egui painter from the theme's colours
(window fill, text, weak text, selection colours), in the UI font.

## Not done / not seen

* Not tried in a real window (the colours, the feel of the 150 ms, a flick at real speed).
* No keyboard fallback yet (arrow keys and Enter); the ring is for the mouse.
* Body "Delete" and "Offset face" are grey: the program has no command for deleting a body (only
  for removing the feature that made it) nor for moving a face.
* Cutting sheets (CAM) and drawings keep their old right drag (pan); only the 3D view and the
  sketch canvas have the ring.
* A right drag on a dashed 3D sketch outline is not a figure for the ring yet.
