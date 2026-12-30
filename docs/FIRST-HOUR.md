# Your first hour with Norse ParaCAD

A guide for the first sixty minutes, for someone who has not used the program before. It is shorter
than [`QUICKSTART.md`](QUICKSTART.md), which walks one part through to a drawing, a print file and
a machining plan: here you learn how to **find out what a button does**, and you open six small
example documents and change them. Norse ParaCAD is an alpha: if a step does not behave as written,
see [`KNOWN-LIMITS.md`](KNOWN-LIMITS.md).

## Minutes 0 to 10: ask the program

You never have to guess what a button does.

1. **Hover** the pointer over any button, tool or field. A short tip shows its name and one line.
2. **Press the middle mouse button (the wheel)** on it. The tip grows into a longer explanation in
   plain words, and stays while the pointer stays on the button. This works on ribbon buttons, menu
   entries, the status bar and the fields of the windows.
3. **What is this?** Press the **What is this?** button (the help icon) at the right end of the status bar (or Shift+F1). The
   pointer becomes a question mark. Click any control and its long tip appears, and the click does
   **not** press the control, so you can look at a whole window without changing anything. A control
   with no help text says so. Press Esc, the same button or Shift+F1 to leave the mode.
4. A grey button says **why** it is grey when you hover it (for example "open a sketch first").
5. The command search (Ctrl+K) finds a command by name, and F1 shows the keyboard shortcuts.

## Minutes 10 to 25: open the examples

The Home page shows five of them as cards: a click opens a copy of your own. You can also press **Open**
and choose a file from the `examples` folder of the program (or of the source tree).
Each file has a one-line description in **Document Properties**.

| Example | Open this | What it teaches |
|---|---|---|
| Angle bracket | `examples/angle_bracket/Angle Bracket.sforge` | a sketch on a plane, **Extrude**, **Hole** from circles |
| Flange | `examples/flange/Flange.sforge` | a bore and a bolt circle: one hole and a **Circular Pattern** of six |
| Sheet-metal tray | `examples/sheet_box/Sheet Box.sforge` | **Sheet Base** and four **Flange** features; the **Unfold** button gives the flat blank |
| Hinge | `examples/hinge/Hinge.sforge` | an assembly of two parts joined by a revolute **Joint**; drive the joint to swing the arm |
| Sculpt pad | `examples/sculpt_pad/Sculpt Pad.sforge` | a block with a sculpt skin and one brush stroke (the **Sculpt** tab) |
| Bracket with rules | `examples/bracket/Bracket.sforge` | a part that keeps its proportions when its length changes |

For each one: click a feature in the **Model** tree and read its numbers; open **Parameters** and
change one; watch the part follow. Undo is Ctrl+Z, so nothing you try is lost.

The sizes are chosen so you can check the program with a pencil. The flange, for instance, is a disc of
radius 40 and 8 thick with a bore of radius 10 and six holes of radius 3. Its volume is
π × 8 × (40² − 10² − 6 × 3²) = 36 341.9 mm³: **Mass Properties** shows the same number.

## Minutes 25 to 40: make a part of your own

Follow section 3 of [`QUICKSTART.md`](QUICKSTART.md) ("A first part: a plate with a hole"): **Start 2D
Sketch**, **Rectangle**, **Circle**, **Dimension**, **Finish Sketch**, **Extrude**, **Fillet**. Then
try these three changes on the part you made:

* Change a dimension of the sketch (or a number in **Parameters**) and watch the part rebuild.
* Add a **Circular Pattern** of the hole.
* Press **Undo** three times and **Redo** three times.

## Minutes 40 to 55: save, share and look around

* **Save** (Ctrl+S) writes a `.sforge` file. Open it again and everything is there: the sketches, the
  features and the parameters, not just the shape.
* **Export STEP** and **Export STL** are in the **File** tab. **New Drawing** makes a sheet with views
  of the part (QUICKSTART section 5).
* The **Print** tab prepares a part for a 3D printer, **Machining** makes toolpaths, **Stress check**
  gives an indicative stress: all three have their own guides in `docs/`.

## Minutes 55 to 60: where to go next

* [`QUICKSTART.md`](QUICKSTART.md) for the long walk to a drawing, a print file and a machining plan.
* [`ASSEMBLY-EDIT-AND-MOTION.md`](ASSEMBLY-EDIT-AND-MOTION.md) for assemblies, joints and motion.
* [`KNOWN-LIMITS.md`](KNOWN-LIMITS.md) before you rely on a result.
* The middle mouse button on anything you do not understand.
