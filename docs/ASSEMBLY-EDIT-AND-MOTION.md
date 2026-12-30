# Assemblies: changing constraints, adaptive parts and motion

This page covers three things added in wave 6, in the order you meet them. All buttons are on the
**Assembly** tab. Everything here is alpha: read [`KNOWN-LIMITS.md`](KNOWN-LIMITS.md) too.

## Change, leave out and delete a constraint

Open the **Assembly** panel (the list of components and constraints). Each constraint is one row,
for example `Seat: plate:1 to post:1`.

* **Change it.** Right-click the row and choose **Edit...** (or double-click the row). The
  constraint's own dialog opens, filled with what it holds and titled "(change)". Type a new
  distance, or pick a different face or edge with the "Use the selected face or edge" buttons, and
  look at the preview. **OK** changes the constraint; its name stays, so undo, **Drive** and
  representations still find it. **Ctrl+Z** takes the change back.
* **Quick changes in the row.** The *offset* box takes a number (press Enter), *Flip* turns the
  direction over, and *Left out* leaves the constraint out of the solution without losing it.
* **Leave out and put back.** *Left out* (or right-click, **Suppress** / **Put back**) makes the
  parts behave as if the constraint were not there. Parts nothing else holds can then be moved
  freely; put the constraint back and they return to where it holds them.
* **Delete.** *Remove* in the row (or right-click, **Delete**). **Ctrl+Z** brings it back.

Worked example: a plate 6 mm thick on the ground and a cube of 10 mated to its top face with
offset 2 stands from z = 8 to z = 18. Change the offset to 5 and it stands from 11 to 21.

A floating chain (no grounded part in it) is solved to about 0.015 mm, not to the last digit.

## Adaptive parts

An adaptive part changes one of its own parameters to fit the assembly. Example: a beam whose
length is the parameter `len`, mated to two walls with 90 mm between them.

1. Press **Adaptive** (Assembly > Components).
2. Pick the **Part**, type the **Parameter the assembly may set** (`len`), and optionally the
   *Least* and *Most* values.
3. OK. If the constraints are not met by moving the parts, the size is solved for; the value is kept
   on that one copy. The part's file and other copies keep their size.

If *Most* is too small for the gap, the dialog tells you that constraints cannot be satisfied and
OK does nothing; raise *Most* (or leave it blank). A part that already fits is left at its size: it
does not shrink back by itself. Adaptive changes only parameters you name.

## Flexible sub-assemblies

**Flexible** lets one placed copy of a sub-assembly move on its own joints (a hinge turned to 90
degrees in one copy and not in another). Constraints in the parent on a face of a part inside the
copy then drive those joints. The file and the other copies are not changed.

## Motion

**Motion** (Assembly > Joints) runs a joint through time and shows where a point goes.

1. Press **Motion**. Pick the **Joint to drive**.
2. Pick a **Law**: *Constant rate* (start, rate per second), *Harmonic* (centre, amplitude,
   frequency in Hz, phase in degrees: value = centre + amplitude x sin(360 x f x t + phase)),
   *Ramp* or *Smooth ramp* (from one value to another between two times; smooth has no jerk at the
   ends), or a table of [time, value] points.
3. Set **Duration (s)** and **Steps**. Pick a **Component** and the **Point X/Y/Z (mm)** in that
   part's own frame to follow its path and speed.
4. **Run**. The window shows the table. Drag the **Time** slider, or press **Play**, to see the
   assembly at that time; nothing is changed by looking.
5. **Export CSV** writes the table (file in the project). **OK** keeps the pose at the time shown;
   **Cancel** leaves the pose as it was (the study itself is kept in the document, which is one
   undo step made by Run).

Worked example: a lever turns about a pin, and the point is 50 mm from the axis. With a constant
rate of 60 degrees per second the point is on the circle of radius 50; after 1.5 s it has turned 90
degrees, and its speed is 50 x 60 x pi / 180 = 52.4 mm/s. Closed loops (four-bar, slider-crank) are
closed by the solver at every step. Speeds are differences between rows: use more steps for a
sharper value.

Not included: no collision check while it runs, no forces or masses, and only joints (not
constraint offsets; use **Drive** for those) can be driven.
