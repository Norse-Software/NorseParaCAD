# Quick start: ten minutes with Norse ParaCAD

Norse ParaCAD is an **alpha** (26.11.1 alpha). This page walks you through one small part, from the first
sketch to a drawing, a print file and a machining plan. The button names are the ones on the
ribbon. If a step does not behave as written, that is a bug or an out-of-date page: see
[Reporting a problem](#reporting-a-problem). Before you rely on anything, read
[`KNOWN-LIMITS.md`](KNOWN-LIMITS.md).

<img src="images/shot-part.png" alt="A bearing housing with its feature tree: flange, hub, fillet, counterbored bearing seat, ribs in a circular pattern" width="100%">

## 1. Run it

Norse ParaCAD comes as one file, `NorseParaCAD-<version>-x86_64.AppImage`, for 64-bit Linux
(for this release `NorseParaCAD-26.11.1-alpha-x86_64.AppImage`).

```bash
chmod +x NorseParaCAD-26.11.1-alpha-x86_64.AppImage
./NorseParaCAD-26.11.1-alpha-x86_64.AppImage
```

* Start it from a terminal the first time: if something goes wrong, the messages show there.
* If the AppImage will not start because your system lacks FUSE, the standard AppImage options help:
  `--appimage-extract-and-run`, or `--appimage-extract` and then run `squashfs-root/AppRun`.
* `./NorseParaCAD-26.11.1-alpha-x86_64.AppImage --selftest` runs a quick check of the program without opening a
  window and prints what it found.
* The window needs a Vulkan graphics driver on your system. The AppImage does not carry one: it uses
  the driver your computer already has (almost every Linux desktop does). If there is none, the
  program says so in one message and stops. Install your distribution's Vulkan driver package: for
  example `mesa-vulkan-drivers` on Ubuntu and Debian, `vulkan-radeon` or `vulkan-intel` (or
  `nvidia-utils`) on Arch. `vulkaninfo --summary` shows what you have. A software driver also works,
  slowly: if the GPU driver fails, the program tries once with the system's lavapipe ("llvmpipe")
  driver when it is installed (`mesa-vulkan-drivers` includes it on Ubuntu and Debian; the Arch
  package is `vulkan-swrast`). The AppImage does not carry that driver either.
* To let a 3D mouse (SpaceMouse) work, see `AppRun --print-udev-rule` inside the AppImage.
* **Updates:** the program never checks by itself. To look for a newer version, press **Check for
  updates** at the bottom of the Home page (or in the About window). That sends one request to
  GitHub and nothing about you. **Update now** downloads the new AppImage, checks its signature and
  checksum, and puts it in place of the old one (kept as `.old` next to it); **Restart now** starts
  it. From a terminal: `./NorseParaCAD-26.11.1-alpha-x86_64.AppImage update check`. See *Updates* in
  the README for the details.

## 2. The screen

On the first start you see the home screen with the buttons **Open...**, **New Part**,
**New Assembly** and **New CAM Sheet**. Press **New Part**.

* **Ribbon** (the tabs along the top). In a part: **File**, **3D Model**, **Sketch** (it appears
  while a sketch is open), **Sculpt**, **Surface**, **Design**, **Inspect**, **Manage** and **View**. An
  assembly has **File**, **Assembly**, **Inspect**, **Manage** and **View**. Each tab has groups of
  buttons. When the window is narrow, groups that do not fit go into a **More buttons** menu.
* **Model tree** (the **Model** panel, on the left). It lists the planes, the sketches and the
  features in the order they are built. Right-click menus on the tree are not built yet (see the
  known limits).
* **The 3D view** (the **View** panel, in the middle). Turn, move and zoom the view with the mouse;
  the navigation cube in the corner snaps the view to the front, top and so on. If a mouse button
  does something else while a tool is active, press Esc to leave the tool.
* **The ring of commands** (the radial quick menu): press the right mouse button on a face or an
  edge, drag a little in a direction and let go, and the command in that direction runs (hold still
  a moment to see the ring). Hold **Shift** for the ring of the whole body, **Ctrl** for the ring
  of empty space (or of the open sketch). Esc cancels. A right drag on empty space turns the view
  as before; **Settings**, **Radial quick menu** turns the ring off. The table is in
  [`QUICKMENU.md`](QUICKMENU.md).
* **Properties** and an optional **Agent** panel, which lets an AI agent drive the program through
  the same commands as the buttons. You do not need it.
* **Status bar** at the bottom: hints for the tool you are using and error messages.

Two settings matter here. In the **View** tab, group **Interface**, the **Settings** button opens
the settings, and **Edition** switches between "Everyday tools" and "Everything" (the default is
"Everything"). The Machining and Sheet Metal groups are only there in "Everything".
In **Settings**, **How it looks**, **Look** chooses the colours (Frost, the default, Navy or Rose) and
**Mode** chooses dark or light; both apply at once.

### Tip: every button has a long tooltip

Hold the pointer over any button for a short tip. **Press the middle mouse button (the wheel) on the
button** to open a longer explanation in plain words. This works on ribbon buttons, menu entries
and the fields of the windows.

Or press the **What is this?** button (the help icon) at the right end of the status bar (Shift+F1): the pointer becomes a
question mark and a click on any control shows its long tip without pressing it. Esc leaves the
mode. [`FIRST-HOUR.md`](FIRST-HOUR.md) is a shorter guide for the first sixty minutes.

## 3. A first part: a plate with a hole

1. **3D Model** tab, group **Sketch**: press **Start 2D Sketch**. Choose a plane (the status bar
   tells you what to click). The **Sketch** tab opens.
2. Group **Create**: press **Rectangle**. Click one corner, then the opposite corner.
3. Press **Circle**. Click the centre inside the rectangle, then a point on the circle.
4. Group **Constrain**: press **Dimension**. Click one side of the rectangle, move the pointer to
   place the number, click, type the size (for example `60`) and press Enter. Do the same for the
   other side (`40`) and for the circle (for example `20`; **Diameter**, **Radius**, **Angle** and the
   other tools that set one kind of size are under the arrow of **Dimension**). The sketch shows how
   much is still free; a fully fixed sketch is the goal but not required for an extrusion.
5. Group **Exit**: press **Finish Sketch**. You are back on the **3D Model** tab.
6. Group **Create**: press **Extrude**. In the window, **Sketch** is the sketch you made, **Distance
   (mm)** is `10`, leave **Operation** as it is. Press OK. The rectangle becomes a block. If the
   circle is inside the rectangle, it becomes a hole.
7. Click one of the edges of the block in the 3D view (Ctrl or Shift adds more edges). Group
   **Modify**: press **Fillet**, type a **Radius (mm)** of `2`, press OK. The edge is rounded.

The **Sketch** tab has the groups **Create**, **Modify**, **Pattern**, **Constrain**, **Insert**,
**Format** and **Exit**. Shape variants sit under the arrow of their button: **Centre Rectangle**
under **Rectangle**, **3-Point Arc** and **Tangent Arc** under **Arc**, **Ellipse** under **Circle**,
and five kinds of **Slot** (straight: centre to centre, overall, centre point; bent: three-point
arc, centre-point arc) under **Slot**. A shape you draw is joined to the points it starts on, so
a rectangle drawn from the origin stays there when you dimension it. A dimension that would
over-constrain the sketch becomes a reference dimension, with a message. **Snap to Grid** is off
in a new sketch. The status line says how many degrees of freedom are left and where the loose
points are, and **Free Colour** (group **Format**) draws everything that can still move in its
own colour.

The model tree now shows the sketch, the extrusion and the fillet. Change the sketch's dimensions or
a feature's numbers and the model rebuilds. Undo is Ctrl+Z.

<img src="images/shot-sketch.png" alt="The Sketch tab with a fully constrained flange sketch and the constraint list" width="100%">

## 4. Save and open

* **File** tab, group **Document**: **Save** (or Ctrl+S). The first time you choose a folder and a
  name. Norse ParaCAD saves **`.sforge`** files, which are ZIP archives with JSON inside.
* **Open** loads one again (or choose it on the home screen).
* **Save a Copy** and **Pack and Go** (group **Share**) are for sending a file with the files it
  refers to.
* **File** tab, group **Exchange**: **Export STEP**, **Export DXF**, **Export PNG** and **Import**.
* Closing the window, **File** > **Exit** or the quit key with unsaved changes asks, for each
  document, **Save**, **Don't save** or **Cancel** (Cancel keeps the program open).

### If the program stops

If another program has filled the graphics memory, Norse ParaCAD does not stop: it writes a
recovery copy at once, shows the note "The graphics memory is full" and builds the 3D views again
every few seconds, or when you press **Try again**. Close the other program that uses the card.

While you work, a copy of every document with unsaved changes is written every 2 minutes to a
recovery folder in the settings folder (`norseparacad/recovery`). Saving or closing a document
removes its copy, and a normal exit removes them all. If the program stops (a crash, a power cut,
a killed process), the next start shows **Recover documents**: tick the ones you want and press
**Recover selected**, or **Recover all**, or **Discard**. A recovered document opens with its
changes marked unsaved, called **Untitled (recovered)** (**Untitled (recovered 2)** for the next
one), with no file: **Save** asks for a file name, so your original file is never overwritten by
accident. The window shows where the original was (**Recovered from:** and the path); pick that
file in Save As only if you want to replace it. Closing a recovered document without saving asks
first, like any other. A copy
that cannot be read is named in the window with the reason. **Settings**, section **Saving**,
turns autosave off or changes the minutes. The copy is for a crash, not a backup: it is gone
after a save.

## 5. A drawing sheet

A drawing refers to the part's file, so **save the part first**.

1. **File** tab, group **Drawing**: press **New Drawing**. A drawing document opens. Its
   **Manage** tab has the drawing tools.
2. Group **Drawing**: press **Base View**. In the window, choose **Part or assembly** (your
   `.sforge` file), **Seen from** (for example the front), and press OK. The view appears on the sheet.
3. Press **Projected**, choose the base view in **From the view**, and put the new view at the side
   or above it. Repeat for the third view.
4. Group **Annotate**: press **Dimension**. Click the first point on a view (it jumps to a corner
   of the part), click the second point, then click where the number should go. Use **Diameter** or
   **Radius** on a circle.
5. **File** tab, group **Drawing**: **Export PDF** or **Export SVG**.

If you later change the part, the sheet shows "Out of date": press **Update the views** in the
panel.

<img src="images/shot-drawing.png" alt="An A3 drawing sheet with three views, dimensions, a hole note, datum A and GD&amp;T frames" width="100%">

## 6. Preparing the part for 3D printing

Norse ParaCAD is **not a slicer**. It places and checks bodies and writes a **3MF** file that a slicer
opens.

1. In the **View** tab, group **Interface**, press **Settings** and check that **Show Print
   (preview)** is on (it is by default). The **Print** tab is shown (it needs a part open, not an assembly).
2. Open the **Print** tab. The 3D view shows the bed and the part, and a side panel opens at the
   left. Group **Plate**: **Print Setup** brings up the **Printer** section: set the plate size or
   pick a bed profile and press **Apply**.
3. Group **Arrange**: **Lay Flat** lays the part flat on the bed. In the side panel's **Placement**
   tab you can type where the part stands (**Place**). The toolbar at the top of the 3D view does
   the same by hand: **Move** (key **M**) shows arrows to drag, **Rotate** (**R**) shows rings,
   and there are **Support paint** (**L**), **Colour paint** (**N**) and **Cut view** (**C**).
   Each tool opens a small card with its numbers and a green **Return** button. **F** stays *Fit*.
   Press **F1** for the list of all keyboard shortcuts.
4. **Check** (the **Print Check** button, or **Check** at the bottom of the side panel) gives a
   headline (Ready / Needs attention / Stopped) and lists the issues: overhang, thin walls and
   mesh health.
5. **Export 3MF** (ribbon or the green button at the bottom) writes the file; type a full path
   such as `/home/you/plate.3mf` in the file field. Open it in your slicer.
6. Optional: in the side panel's **Layers** section, switch on **Layer preview**. A slider appears at
   the right edge of the 3D view; drag it to see the part layer by layer (it is not a slicer and
   shows no toolpaths).

The check is a help, not a promise. Nothing produced here has been printed. See
[`PRINT.md`](PRINT.md) for what it does and what was verified.

<img src="images/shot-print.png" alt="The Print tab with a part on the build plate, filament slots and supports" width="100%">

## 7. Machining a pocket

This is the part to be most careful with. **The G-code has never been run on a machine.**

1. In a **part**, make a rectangle sketch on the **top face** of the block (**Start 2D Sketch**, then
   click the top face). **Depth is measured from the sketch plane**, so the plane matters. Finish
   the sketch.
2. **Manage** tab, group **Cutting**: press the arrow under **Machining**. The list is **Machine
   Setup**, **Tool Library**, **Facing**, **Pocket**, **Adaptive Clearing**, **Contour**,
   **Drilling**, **Trace**, **Parallel Finish**, **Waterline Finish**, **Trochoidal Slot**,
   **Simulate** and **Post Process**.
3. **Tool Library**: pick a tool (for example the 6 mm flat end mill) and press OK.
4. **Pocket**: choose the sketch, a **Depth (mm)**, **Stepdown (mm)** and press OK. (Facing,
   Contour, Trace, Parallel Finish and Drilling work the same way: fill in the window, press OK, and the
   operation is added to the list. Drilling needs a sketch with circles or points.) The tool path
   shows in the 3D view (cutting moves blue, rapid moves dashed red). The **Machining** window lists
   the operation and its time.
   * **Adaptive Clearing** clears a pocket along a spiral that keeps the tool's sideways cut at or
     below the **Most engagement** you set, so the tool is never buried in the full width. Use it
     instead of **Pocket** for deep cuts in hard material, and check the path in a simulator.
   * Pocket, Contour and Trace can go in on a **helix** or a **ramp** instead of plunging (the
     entry setting in the window).
   * Instead of a sketch you can take the **faces** of the model: click a flat top face in the 3D
     view and press **Add selected face** in the window. The depth is measured from that face.
5. **Simulate**: runs the program over a block of stock on screen and reports the volume removed,
   the time, and any place where the tool would cut the part or the holder would collide. A pocket
   that is not in the part's model is reported as a "gouge": that is expected until the part has the
   pocket too.
6. **Post Process**: choose the dialect (Generic RS-274, GRBL, Marlin and others), type a file name
   and write the G-code. The window shows **Writes to** with the full path before you press OK: a
   bare name such as `Part2.nc` goes into the folder of the part's file (for a part that has
   never been saved, your Documents folder, else your home folder); `~/` and full paths are kept.
   A path in a folder that does not exist gives a red message in the window and the window stays
   open.

The machining sketch must lie **parallel to the XY plane** (the top face or the XY plane). A sketch
on a side face gives a red message in the Pocket window that says how many degrees it is tilted. A
pocket whose sketch is on the XY plane at the bottom of the block cuts below the part, so use the
top face: the operation then warns how far below the top it starts, and **Simulate** repeats the
warning and says "Nothing was removed" when the tool never meets the stock.

<img src="images/shot-machining.png" alt="A cover plate with its toolpath, the Machining window and the Simulate window" width="100%">

Every G-code file begins with the line **"Made by Norse ParaCAD. Not tried on a machine: check it in a
simulator first."** Believe that line. Check the file in a G-code simulator, and with the spindle
off and the tool far above the material, before you cut anything. There is no turning (lathe)
support. More limits are in [`KNOWN-LIMITS.md`](KNOWN-LIMITS.md).

<img src="images/shot-simulate.png" alt="The Simulate window after a run" width="100%">

## 8. Moulds and the stress check

* **Mould Split** (**Design** tab) builds a block round the part and cuts it into a cavity half and
  a core half at a parting plane, a surface, a picked face or a stepped line in a sketch. The
  same window adds the tooling: a **runner** (with branches), **gates** (edge, pin or submarine)
  and **cooling channels** (straight, or linked in a serpentine). **Mould Report** lists the
  draft check and the volumes. Nothing here has been tried in a real mould.
* **Stress check** (**Inspect** tab, group **Analysis**) is indicative, not a certification. For
  a part with several bodies, pick **All bodies together** in the **Body** list: the bodies are
  checked as one assembly and joined where they touch. The **Contact** list chooses **Bonded**
  (glued), **Frictionless** (they slide and can come apart; **Gap (mm)** lets faces that start
  apart close under load) or **Friction** (they also grip along the faces until the force passes
  `mu` times the pressure; type `mu` on the same row). Each body can have its own material in the
  folded list **Materials of the bodies**, and the answer says which body is weakest. Contact is
  for small sliding, in one load step. Details: [`ANALYSIS.md`](ANALYSIS.md).

## 9. Where files go

* Your parts and drawings: wherever you save them in the file dialog (`.sforge`). The program does
  not choose a folder for you. A drawing needs the part's file to stay where it was, or to be
  re-pointed with **References**.
* Exports (STEP, DXF, PDF, SVG, PNG, 3MF, G-code): where you choose in the dialog or type in the
  file field. A name without a folder goes beside the document's file (Documents, else home, for
  a document that has no file yet), and the status line says where it was written.
* Recovery copies and a small log (`norseparacad/recovery` and `norseparacad/logs`, in the
  settings folder below). The log keeps what the status line said and refused commands, at most
  about 2 MB.
* Settings, bed profiles, the keyboard shortcuts and similar things: a folder `norseparacad` in your
  configuration folder (`$XDG_CONFIG_HOME/norseparacad`, usually `~/.config/norseparacad`). Delete the
  folder to reset the program. Set `SF_CONFIG_DIR` to use another folder.

## 10. Reporting a problem

Reports and questions go to the GitHub Issues of the project:
<https://github.com/Norse-Software/NorseParaCAD/issues>. (A security problem does not: see
[`../SECURITY.md`](../SECURITY.md).) A report that helps:

1. The version and the system: **View** tab, group **Interface**, **About**, then **Copy
   diagnostics** (or **Save as a file**) and paste the text into the report. It holds the version,
   the build, the system, the graphics card, the scale, the settings that matter and the last lines
   of the log; your home folder is written `~` and your login name `<user>`. Read it before you
   send it: a log line can name a file. After a crash the next start shows the error and the same
   **Copy diagnostics** button.
2. What you did, step by step, and what you expected to see.
3. What you saw instead, with a screenshot. The screenshot of the whole window is best.
4. The `.sforge` file, if it is not private.
5. The text the program printed in the terminal if you started it from one.
6. Your system: distribution, GPU and driver, screen size and scale, and whether you used Wayland
   or X11.

## 11. Sculpting: the frame and the skin

The **Sculpt** tab shapes a part like clay without losing its sizes. A sculpt has two parts:

* The **frame** is the solid underneath: the bodies of your part (made in **3D Model**), or a
  simple box, cylinder or sphere. You never sculpt the frame itself.
* The **skin** is one fine mesh laid over the whole frame. The brushes push, pull and smooth the
  skin. Bodies that touch or overlap share **one** skin, so a stroke runs across the joins as if
  they were one piece.

Change the frame later (a size in **Parameters**, or **Resize frame** for a simple shape) and the
skin follows. **Create Sculpt** makes the skin; then pick a brush (**Draw**, **Smooth** ...), add a
layer in **Layers** if asked, and drag over the model. Leaving the tab (another tab or another
document) puts the brush down, so the left mouse button turns the view again.

## More reading

* [`KNOWN-LIMITS.md`](KNOWN-LIMITS.md): what does not work, and what to do instead.
* [`PRINT.md`](PRINT.md) and [`CAM.md`](CAM.md): print preparation and machining in detail.
* [`ANALYSIS.md`](ANALYSIS.md): the stress check in detail.
* [`../THIRD-PARTY-NOTICES.md`](../THIRD-PARTY-NOTICES.md): licences of the libraries and fonts.
