# Known limits

Norse ParaCAD is an **alpha** (version 26.11.1 alpha). This page lists what does not work, what works only in
part, and what has never been tried. It is written from the project's own records (the function
checklist, the notes on CAM and print preparation, and the logs of the test sessions in a real
window), not from a full test of every button. If something is not mentioned
here, that does **not** mean it works: it only means nobody wrote down a problem.

How to read the words used below:

* **Not built** means there is no code for it.
* **Partial** means it works inside the limits given, and refuses or does the wrong thing outside them.
* **Not tried** means the code and its automatic tests exist, but nobody has used it by hand in a
  real window, on a real machine or with real hardware.

The project's function checklist counts 225 rows: 136 done, 68 partial, 20 missing
and 1 left out on purpose. A few of the "missing" rows are out of
date (for example, the radial quick menu and a selection filter exist). "Done" there means a
command, a window, a tooltip, a test written independently of the code, and a mutation check. It does
**not** mean that a person has tried it in a real window.

## Read this first

* **Linux only.** The AppImage is the only build. A Windows build and a macOS build have not been
  made, and nothing in the program has been run on either.
* **Tested on one machine.** The real-window sessions were all on one Arch Linux computer (Wayland,
  one GPU, one screen size). Other distributions, other drivers, X11 and other screen scales are
  untested. The AppImage does not carry a graphics driver of any kind. When the system's GPU driver
  does not work, the program tries once with the lavapipe software driver if the system has one
  installed (Arch: `vulkan-swrast`; Ubuntu and Debian: `mesa-vulkan-drivers`); it is slow and has had
  far less testing. With no working driver at all it shows one message and stops.
* **Do not trust the numbers for real work yet.** The standard tables (threads, holes, fasteners,
  bearings, profiles) were typed in and are checked against formulas in tests, but a person has not
  compared them with the standards. The stress check is indicative (see Analysis).
* **Do not run generated G-code on a machine without checking it.** See Machining.
* **Save often.** Undo and redo exist. Autosave for crash recovery exists (a copy of each changed
  document every 2 minutes, offered at the next start after a crash; see the quick start), but it is
  new and has only been tried in tests, not after a real power cut. A recovered document is never
  written over your file by itself: it has no file until you pick one in Save As.
* **The file format may still change.** Files saved by one version may need a newer version to
  open; a file with a newer schema is refused with a message rather than guessed at.

## Sketch

* Partial: automatic constraints and snapping (grid, end points, mid points, crossings) are only
  partly there. The status line says how many degrees of freedom are left and where the loose points
  are, and Free Colour marks geometry that can still move, but there is no per-curve readout of what
  is free. The panel that lists conflicting constraints exists. A dimension that would over-constrain
  the sketch is turned into a reference dimension instead of being refused.
* Partial: several sketches, sharing a sketch between features, and sketch visibility are listed as
  partial.
* Partial: text in a sketch has no kerning, the baseline is straight, and letters are not cut by
  other curves.
* Partial: a reference image can be placed and scaled but not rotated.
* Partial: **trim, extend, split and offset of parabolas and hyperbolas.** Crossings are found
  numerically (2000 steps along the curve, then halving), so a curve that only touches another one
  without crossing it is not found. The offset is a chain of tangent arcs within 0.01 mm of the true
  offset curve (measured); a conic is offset on its own, not joined in a chain with other curves, and
  the live preview of the Offset tool does not show the copy of a conic. Tangency between two conics
  is not a constraint.
* Not tried in a real window: the parabola and hyperbola tools (a hyperbola was started in a test
  session but never finished), trimming and offsetting them, the 3D sketch window, and DXF import with real files from other
  programs.
* **What to do instead:** for text that must follow a curve or be cut, draw the outline with the
  normal tools. For a rotated image, rotate the image file before you place it.

## Part modelling

* **Corner fillets with a set-back are not possible.** The geometry kernel (OpenCASCADE 7.9.3) has
  no set-back in its fillet code, so a rounded corner where three fillets meet always gets the
  kernel's own corner patch. *Instead:* use a smaller radius at the corner, or model the corner
  patch by hand with a surface.
* Partial: **Bend Part** needs one plain outline all through the bend zone: the same section, or one
  that changes smoothly (a taper, a loft), which is followed round through sections at most 5
  degrees apart and checked against Pappus within 0.1 %. Holes, steps and shapes inside the zone
  cannot be bent (the kernel cannot deform exact solids); it refuses with a reason. *Instead:* bend
  the plain blank first, then add holes and shapes afterwards.
* Partial: **Loft** has no end conditions (tangent or normal to the first or last sketch): the
  kernel's loft through sections cannot take them. Its smoothness choice (C0, C1, C2) only changes
  the skin when "Smooth out the skin" is ticked; without it the skin passes exactly through the
  sketches and comes out the same for every choice. With two rails the kernel pairs the rails by
  their share of length, so a strongly bowed second rail is followed within a few hundredths of a
  millimetre, not exactly.
* Partial: **Rotate Face** and **Replace Face** work on flat faces only, and Rotate Face only about an
  edge that lies in the face.
* Not done: a **Rib** placed right on the outer edge with a centre plane, and stricter checks for a
  slanted profile (considered and left out).
* Partial: threads are modelled as a groove along a cylinder. Left-hand, multi-start and tolerance
  classes are not built, the tapered pipe thread is modelled as straight, and threads are not drawn in
  the standard way on drawings.
* Partial: holes cannot have a drill-point bottom, a conical shape, or be placed from two edges.
* Partial: **Between two faces** extents fail if a face does not lie over or under the profile (a limit
  of the kernel calls used).
* Partial: the feature history can be edited, suppressed, rolled back and deleted, but you cannot yet
  drag a feature to a new place in the list.
* Not built: custom document properties for drawings and parts lists, and a user's own catalogue
  of parts and tables.
* Not built: pipes, hoses and cables (routing, bend radius, couplings).

## Sheet metal

* Partial: the **bend** command only handles a straight line parallel to an edge. Skewed lines,
  lines where the part behind them is not a strip with straight sides, and bends after flanges on the
  same edge are not handled.
* Partial: **Corner** works for right-angle corners between two flanges, with a corner relief
  (wave 3A): `square` takes a square of the relief size out of the plate at the corner point and the
  same size across each flange's flat blank, through the bend; `round` is the same, but its part in
  the plate is a quarter circle. The part of a round relief that lies in the flanges is straight-sided,
  not a circle: a circle that runs across a bend is a curved surface the kernel can only approximate
  (the flat circle wrapped round the bend), so it is not built. A tear-drop relief, corners that are
  not right angles, overlaps and flanges that carry flanges are not built. In the flat pattern the
  quarter circle is drawn with 24 straight pieces and its area counted from them (0.07 % less than the
  true quarter); the folded solid has the true circle.
* Partial: **Cut-out** takes a rectangle given in the flat pattern; round slots and other shapes
  across a bend are not built, for the same reason (a round outline wrapped round a bend is not a
  surface the kernel makes exactly).
* Partial: **Convert to Sheet Metal** only converts a body that is a plain box, and refuses other
  shapes with the reason. Any prismatic body would need its walls found and unfolded as a general
  sheet (wall, bend, wall), which the model of the sheet (a flat base and flanges on its edges) does
  not hold.
* Partial: the forming marks (dimple, bead, louvre) are not shown in the 3D flat pattern.
* *Instead:* build a sheet-metal part from a Sheet Base and flanges, and cut odd shapes in the flat
  pattern or export the flat pattern as DXF and cut them there.

## Welds, frames and moulds (Design tab)

* Partial: **fillet welds on curved edges** (a tube on a plate, pipe to pipe, an elliptical boss)
  are built: arcs on faces round about the arc's axis exactly, other curves as a loft through
  sections along the edge, checked against the swept-section volume. A bead that comes out more
  than 1 % off that volume is refused rather than kept (very tight curves with a large leg). Drawing
  the weld symbol from the weld's data is not done.
* Partial: **weld preparation (groove) on curved edges** (wave 3A): the rim of a hole, a pipe end, a
  rounded plate corner, an elliptical or spline edge. The groove face and the end face may be curved,
  but must be square to each other along the edge, and the end face must run straight from the edge
  into the plate (the end of a plate, the wall of a hole, the end ring of a pipe): the thickness is
  measured along that line. Arcs whose faces are round about the arc's axis are made exactly (the
  section turned about the axis); other curves as a loft through a section every 2 mm or so (24 to
  120), refused if more than 1 % off the swept-section volume; the report's nominal volume is then
  that integral (an ellipse came out 0.02 % from the exact value). An open arc's groove ends flush with
  the arc's ends; where it meets a straight edge of the same groove the straight part reaches 1 mm
  past its end as before, which on an inward (concave) round corner can take out a sliver more than
  the section (at most about 1 / (2 x radius) mm deep).
* Partial: **mould parting surfaces and tooling.** The split can follow a plane, a surface body, a
  picked face of the part (grown to cross the block) or a stepped line drawn in a sketch. A round
  or trapezoid runner can be cut along a sketch path, with branches; gates (edge, pin, submarine)
  and cooling channels (straight, or linked in a serpentine) can be added. The surface must reach
  across the whole mould block (it is refused otherwise). A gate length of 0 (the default since
  9 Nov) runs each gate straight along its axis until its whole end has reached the part; a gate
  that meets no part along its axis is refused by name. It does not bend round anything or follow
  a curve, and rays that meet the part more than ten gate widths beyond the middle one are left
  out (the opening is then partial). Files saved before 9 Nov that left the gate length at 3 now
  get the length found to the part. Cooling channels keep one channel diameter of steel to the
  sprue, the runner and the gates by moving sideways only (never up or down, never past a
  neighbour); a cross drill of linked channels is not moved and is refused if it runs into a cut.
  The wall rule (one diameter to the cavity, the cuts and the other channels) is a rule of thumb,
  not a stress or heat check, and ejector pins are not known to the mould at all. Not built:
  conformal cooling, inlet and outlet marks on the circuit. None of it has been tried in a real
  mould. The draft check classifies faces by points just outside them,
  so a face that is mostly hidden inside the split can be reported on the wrong side.
* Not tried in a real window: the Design tab dialogs (Weld, Weld Prep, Frame, Boss, Rest, Snap
  Hook, Lip, Groove, Vent, Mould Split) were only run in automatic tests without a graphics card.
  Welds on two straight plates without a rounded edge, Rest, Lip, Groove, Vent, Cut List and Weld
  Report have not been used by hand.

## Assembly

* Partial: the **bolted connection** wizard (pick a hole, then screw, nut and washer, placed and
  constrained in one step) is missing. *Instead:* place the standard parts
  from the catalogue and join them with the mate and joint commands.
* Partial: adaptive parts are not built. Flexible sub-assemblies work for joints.
* Partial: a few joint placements picked by mouse in a real session put a plate at the wrong angle
  (it was not settled whether the picking or the insert rule was at fault).
* Partial: cam and path constraints cover the common cases (a round follower on a plane cam, a path
  given as a fraction of an edge); flat followers and cylindrical cams are not built.
* Partial: hide, isolate and per-component transparency, and cut views of an assembly, are basic.
* Not tried in a real window: the whole assembly area with real components (Change Size, Similar Part,
  Representations, Simplify, Path, Cam, flexible solving, Pack and Go of an assembly).
* Not built: a motion study with forces (driven motion over time exists), tolerance stack-up.

## Standard parts and catalogue

* Partial: the catalogue has 21 kinds, but rolling and plain bearings are mostly missing (a simplified
  ball bearing exists), profiles have no corner radii, and inch parts have tapped holes but not clearance
  holes. The tables must be compared with the standards by a person: every row is marked
  `unverified` (shown in the catalogue window and in the made part's properties; see
  `docs/CATALOGUE-DATA.md`).
* Not built: supplier data (article number, weight, price) as properties that flow into the parts list.
* Partial: gears (spur, helical, internal, rack), springs (compression, extension, torsion) and the
  roller chain sprocket are made from parameters. The root of a gear tooth is a radial line, not the
  trochoid a cutter leaves; a helical gear is a loft through turned sections (the kernel has no
  twisted extrude), close to but not a true helicoid; the depth of a keyway is drawn as h/2 + 0.1, not
  the standard's hub depth t2; the sprocket uses the middle of each ISO 606 range. Every formula is
  `unverified` (see `docs/GEAR-SPRING-FORMULAS.md`).
* Partial: a part made from parameters is made once. Changing the module or the teeth afterwards
  means making it again from the catalogue: the parameters are kept in the part, but the sketch of
  the teeth holds fixed numbers.
* Not built: bevel gears, worms and worm wheels (refused with a message), belt pulleys, strength of
  gears (ISO 6336), spring fatigue. Building a gear or a spring takes a few seconds (a helical gear
  longer), because every step of it is an ordinary feature.

## Drawings

* Partial: hidden lines show, but threads are not drawn in the standard way.
* Partial: drawing standards and styles (ISO, ANSI, DIN: line types, text, arrows) and sheet
  templates and title blocks are partial; do not expect a full set.
* Partial: a **bend table** on a drawing is not built. Hole, revision and custom tables exist.
* Partial: notes with a leader and with text formatting are listed as partial.
* Partial: symbol placement is rough: a surface texture symbol can land on top of a dimension line
  when you click near the dimension.
* Sections and dimensions (fixed 9 November 2026, tests in `crates/sf-drawing/tests/drawing_fixes.rs`):
  a section reads right way up (Z up) whatever view it is cut from (a section of a plan used to be
  upside down), a model point or a snap on a section or auxiliary view is read with that view's own
  directions (they used the parent's, so heights came out as 0), and the arrows of the cut line point
  across it, towards the half that is kept. Still so: a dimension point snaps to a model corner within
  its reach (3 mm on the sheet, `reach` to change), but never to the place where a round (a fillet)
  starts or ends, because that is no corner: click where the sharp corner would be and the point stays
  there, which measures to the corner the round replaced. A round that has no straight neighbour
  (an arc running into a spline) is not recognised and still snaps.
* Title block text is kept inside its cell: letters are made smaller (down to 55 %) and then the words
  are cut short with an ellipsis. The cell is the room to the next vertical line of the block, so a
  block of your own needs vertical lines where its cells end. The "all other surfaces" Ra in the
  standard block is lettered smaller for that reason.
* Surface texture on an upright edge (or on a face that faces down): the words keep upright letters (no
  lettering is turned), so the symbol has no line running on from its long leg there; the words stand
  beside the closing line (left or right edge) or under the line (face down).
* Partial: datum symbols and tolerance frames cannot be moved by dragging; dimension lines made of text
  only count as obstacles.
* Known rough spot: in one real session a height dimension on a rectangle could not be started by
  picking the edge first (picking two points worked). It was reported, partly fixed and not
  confirmed.
* Tolerances from a fit class (ISO 286): a dimension with the fit `H7` or `g6` and the tolerance kind
  *From fit* (or *From fit (limits)*) gets its deviations worked out from the table in
  `sf-standards/src/iso286.rs`. The table covers sizes above 0 and up to 500 mm, grades IT4 to IT12 and
  the letters D E F G H JS K M N P (holes) and d e f g h js k m n p (shafts). Not built: a to c, r to zc,
  cd/ef/fg, IT01 to IT3 and IT13 to IT18, the holes K, M and N above IT8 and P above IT7 (refused, not
  guessed). Wave 3C tried to add IT13 and the letters c, r and s: no table could be fetched in full
  (the pages tried gave no numbers, or an error), and a value that is not checked against a source is
  not put in, so they stay refused. A fit of two classes is built (wave 3C): `H7/g6` (hole first,
  capital letter, then shaft, small letter) gives the hole's limits over the shaft's, each line with its class
  (`H7 +0.021/0` over `g6 -0.007/-0.02`; with *From fit (limits)* the two pairs of sizes). A size outside
  the table leaves the plain value and fit. The numbers were typed from the standard and checked against known examples
  (25 H7, g6, f7, k6, p6, K7 ...); a person must compare the whole table with the standard
  (the release checklist). A fit class with the old kinds (symmetric, limits, deviation) is still
  just text beside plus/minus numbers you type.
* Surface texture: any number of symbols per drawing; the "all other surfaces" form (symbol followed by a
  basic symbol in brackets) is one per sheet and stands free. Wave 3C: `drawing.link_rest_roughness` (or
  *Show it in the title block* in the window) adds a label and a field with the property
  `Drawing.RestRoughness` to the sheet's title block; the field reads the Ra of that symbol each time
  the sheet is drawn, so it follows a changed symbol (it is empty when the sheet has none). The place
  `[62, 31.5]` in the standard block is a guess at free room under a short title: a long title can run
  into it, and a title block of your own needs `at`. The block is shared by every sheet that uses
  it, but each sheet shows its own symbol's Ra. Not built: the older ISO 1302
  number-in-a-box forms, and a table of the surfaces on the sheet (the list is `drawing.list_surface_textures`).
* Weld finish: contour (flat, convex, concave) and a finishing letter (C G H M P R U) go on each side of the
  weld symbol, outside the weld glyph. The contour symbol is placed at a fixed distance and is not moved
  clear of other words. Not built: contour for the glyphs on both sides of a double weld at once, and
  the standard's rule that a contour is drawn on the surface side of a groove weld (it is drawn at the
  outside for every kind).
* Feature frames: the circled modifiers M L P F T go after the figure of the zone (P with a height), as far
  as the frame has room. Wave 3C: the zone form `ST`, `CZ` or `UZ +0.2` is written after the figure and
  the circled letters (one of them; CZ on straightness, flatness, the profiles, the orientation tolerances
  and position; UZ on the two profiles only, with a signed offset: these allowed lists are this program's
  own reading of the standard, a person must compare them with it); a datum cell takes M, L, P and F (not
  T), in the standard order, `B(MP)`; and a **composite frame** (`lower`: a second row under the first
  with a finer zone, its own modifiers and up to three datums, sharing the symbol cell; position and
  the two profiles only). Not built: a composite frame of more than two rows, a zone form or a
  height of a projected zone on the lower row, aligning the cells of the two rows under each other
  (each row is as wide as its words), and a modifier that changes the meaning of the zone as a rule (only the allowed combinations are
  checked: M and L not together, P on parallelism, perpendicularity, angularity and position, T on
  flatness and the orientation ones).
* Not tried in a real window: most drawing annotation tools (GD&T frames, welding symbols, broken
  views, exploded view on a drawing) beyond the first look.
* A drawing file refers to the part file by name. Move the part and the views go out of date: use
  **Update the views**, or **References** in the File tab to point them at the new place.

## Appearance, render, animation and video

* **Environment maps (HDRI) and lights are missing in the 3D view.** The realistic render (shadows,
  reflections, textures) is made on the CPU in a separate step and takes a while (1.7 s for a small
  800 x 600 test picture; a real model takes longer).
* Partial: the **Render** and **Animate** windows exist. Lighting presets, sun and custom lights
  are in the realistic renderer, not in the live view.
* Partial: video export goes through an outside program (ffmpeg), which is **not** in the AppImage:
  install it yourself. Image sequences are a format of their own. Hardware encoders have only been
  tried on the development machine, if at all.
* Built (wave 2D): exploded-view trails are dashed in the 3D view (bright up to the slider, faint for the
  rest of the path, the step number at the end; "Show trails in the view" switches them), and a camera
  key can use an **orbit path** (the eye swings round the target to the next key instead of a straight
  line). An exploded view already plays as an animation track (0 to 1, with easing).
* Built (wave 3C): trails on the exploded view of a **drawing**: the path of every step of the exploded view
  (from where the component's centre is when the step starts to where the step ends, whether or not the
  step asked for a trail in the 3D view) is projected into the view as a dashed line with the step number
  just past its end; the projected views of it have them too. `drawing.set_exploded_trails` or the
  *Dashed trails* tick in the Exploded View window switches them. They show the whole path, not only up to
  `t`; they are not carried through a broken view or a crop (drawn where the lines would be without it),
  and the number can land on a line of the part. A section or detail view made from the exploded view has
  none. An orbit between two
  eyes exactly opposite each other falls back to a straight line. A camera path through several points
  (a spline) and named saved views as camera keys do not exist: key the view by hand.
* Not built: several cameras, titles, logos, subtitles and watermarks, clip editing, automatic thumbnails, and upload to a video site.
* Not built: global illumination on the GPU.
* Known rough spot (9 Nov 2026): a camera key with an orbit path (`"path": "orbit"`) makes
  `anim.render` refuse the camera ("data did not match any variant of untagged enum ViewSpec").
  Straight camera keys close together work.
* Known rough spot: the live 3D view of an assembly draws each component in a colour of its own,
  not in its part's appearance. The realistic renderer uses the appearances.
* Known rough spot: in a 900 pixel tall window the Render window's picture is cut off at the
  bottom, and the window moves when its contents change height.

## Sculpt

* Partial: the seven brushes and the layers work, but the link between the Sculpt tab and CAD faces
  is not complete: picking CAD faces as a frame, drawings and parts lists from the exact sculpted
  shape, and an on/ghost/off switch are not built. Carrying a sculpt across a changed or removed
  feature (the second step of a known bug) is not finished.
* Partial: automatic even resolution when a region is stretched (remesh by itself) is not built;
  there is a **Remesh** button.
* Not built: a free-deformation cage.
* Bodies that touch or overlap (a wing that pokes into the body) share one skin over their union;
  the union is made on the exact bodies. When the union fails, each body keeps a skin of its own,
  and the reply of the sculpt commands lists the bodies it could not join as `not_fused`. A body
  that lies entirely inside another one is taken in by the union and disappears.
* Not built: a volumetric (voxel) remesh of the sculpted shape itself, which would weld parts that
  were sculpted into each other and change the shape's topology (join two fingers, close a
  hole). The skin stays tied to the faces of the CAD bodies, so that a change in 3D Model still
  carries the sculpt; a voxel mesh would cut that link. Instead brushes stop at surfaces (next
  point), so sculpted parts do not pass through each other.
* Brushes stop at surfaces (**Stop at surfaces**, on by default): a stroke is held back where it
  would make triangles cross or turn inside out, so two parts pressed together stop just before
  they touch; they are not welded together. The check covers the triangles under the brush and
  their neighbourhood; crossings made earlier with the setting off are not removed (Health counts
  them as self-intersections). A stroke that is held back is stored with the share of its
  strength it kept, so a replay (retarget) makes the same shape. Each dab costs more on a fine
  skin; most of the time is spent only when a dab is held back.
* Known rough spot: the Print tab still treats every body on its own: a body that a skin covers
  with another one (the wing under the body's skin) is drawn and printed as its CAD shape next to
  the skin, where the sculpt has not pushed the skin out over it. The 3D view and the realistic
  pictures hide such bodies.

## Analysis

* The **stress check** has two methods. The beam check is only an indication. The finite-element
  method uses a tetrahedral mesher (Netgen) that is an optional library: without it the program
  says "mesher not available".
* Limits: one body at a time, or all bodies together by finite elements with a bonded,
  frictionless or friction (Coulomb) penalty contact where they touch (small sliding). Friction
  takes the load in one step from the unloaded state (no load history: a load taken off again or
  loads one after another are not followed); each slave face sticks or slips as a whole; a body
  held only by friction against a load above `mu N` is "not held" (drive such a slip with a
  support that moves it); the sticking and slipping may not settle in 30 passes (a warning says
  so). No bolt preload. A frictionless or friction
  contact can close a gap up to a given size (`contact_gap`, small displacements, the places of
  the start), and weak springs can hold a body held only through it (`contact_stabilise`; the
  force they carry is reported). Each body may have its own material. The contact pressure at
  one point is rough (tens of per cent); a curved contact (cylinder on a block) was checked against
  Hertz only on purpose-made fine meshes, not on the mesh of a real part. A long run shows its stage and can be
  cancelled, but a factorisation that has started finishes first (seconds on large parts); the
  factorisation runs on one thread and is most of the time on solid parts.
* **Meshing.** The mesh is capped at 100 000 nodes (corners and midside nodes) by default; the
  setup's `node_limit` (the Stress check window's "Node limit") raises it to at most 300 000,
  with a warning: a large part then takes several times the memory and time. The wall thickness
  is measured by rays from the whole surface (about 40 000, by area, whatever the number of
  triangles); the thinnest wall is the thinnest one that holds over an area of at least its
  thickness squared. The global element size is the smaller of the box diagonal / 20 and that
  wall; every wall thinner than 3.25 times the global size is meshed at its thickness / 3.25
  on its faces and in its middle (aiming at 2.5 elements across: the mesher's elements come out
  1.2 to 1.6 times the size asked for), and the sizes in between follow the grading. When that
  would not fit under the node cap even at the coarsest sizes, the part is meshed without the
  wall rule and the answer says so. Fewer than 2 elements across the thinnest wall (its
  thickness over the mean edge of the elements a line across it passes through) is a warning
  in the quality message, with where. Curved faces and the faces with supports and loads are
  refined on the faces themselves. A hollow curved face (a hole, a fillet in a corner) gets a
  fifth of its radius, a rounded one (a round on an outer edge, the outside of a cylinder)
  half of it, never less than a tenth of the global element size, so the stress in a small
  round is rough. With the automatic sizes the walls come first: when the mesh would not fit
  under the cap, the holes and fillets are tried at a third and then half of their radius
  (with a warning) before the wall rule is given up. The bearing housing (150 mm across, ribs
  of 8 mm, rounds of 2 and 4 mm) meshes automatically at 8 mm with about 96 000 nodes, its
  holes and fillets at half their radius, 2.1 to 2.4 elements across its ribs, and quality Warn
  (a few flat elements, none very flat); the two tries that were too large take about as long
  again as the mesh itself (about 16 s against 5 s in a debug build). A size of 3 mm or less
  given by the person is refused for the node cap.
* **Ribs** whose profile ends on a curved face (a rib against a hub, drawn to the hub's surface
  in the sketch plane) are carried on into the body by their thickness, so they meet the face
  along a clean curve. Before, the web's end left a sliver face of zero width where the line
  touched the cylinder; no mesh can fill such a point with well-shaped elements (it gave the
  housing's very flat elements). An end on an edge (the profile leaving the body over it) is
  not carried on.
* **The node estimate** made before meshing counts the refinements, falls whenever a size is
  made larger, and was measured at 0.6 to 1.3 times the mesher's count; lowest on parts with
  many small features, where the mesher refines on its own. A request above three times the
  cap by the estimate is refused before meshing ("about N nodes"); otherwise the count after
  meshing decides ("N nodes"). The estimate for the refinement points added near very flat
  elements is high (several times what they cost).
* **Inverted elements.** Where a curved element is large next to a tight curve, the mesher's
  midside nodes on the surface fold it (inverted, or nearly so). Such elements are made
  straight-sided (the midside nodes put back on their straight edges) before the quality check,
  and the result says how many; the surface follows the chords there (on the housing the mesh's
  volume stays within 0.1 % of the solid's). Only a mesh still inverted after that is made again finer, and
  refused if that fails. Very flat elements can remain where the model itself has a sliver
  face (two edges meeting at zero angle): the result says where.
* Not built: natural frequencies, frame analysis, dynamics, thermal analysis.
* Not tried in a real window: the stress windows with a real-world part, compared with a hand
  calculation made by someone else.

## Machining (CAM)

Details are in [`CAM.md`](CAM.md).

* **The G-code has never been run on a machine, or in an outside simulator.** Every file starts with
  the comment "Made by Norse ParaCAD. Not tried on a machine: check it in a simulator first." Believe it.
  The built-in simulation (a height map of the stock) is a check of the tool path, not a guarantee.
* **No turning (lathe).** Milling and drilling only.
* Not built: tools with a corner radius, rest machining after
  a bigger tool, holder collision during rapid moves, picked faces that are curved, and more than
  one setup (work zero) in one part's program.
* **Picked faces as geometry (pocket, adaptive, contour, trace, trochoidal):** `faces` takes flat
  faces that look straight along the work Z axis. A pocket uses each face's outline with its holes
  as islands, a contour the outline only, a trace every outline and hole. The depth is measured
  from the face, like a sketch on it. The operation keeps references that find the faces again
  when the part changes; one that cannot be found is an error that says to pick it again.
  * **Several heights** in one operation are cut one height after the other, highest first, each
    from its own height with the same depth (a start height that is not one of the faces' heights
    is not used, and a warning says so). Between heights the tool rises to the retract height
    above the top of the stock, which is always clear of the material but slower than needed. A
    helix or ramp comes down from just above the top of the stock, since the planner does not know
    whether earlier operations have cleared the stock above a lower face.
  * **Faces that touch** at one height are one region: the edges they share are not cut and leave
    no wall. Edges must coincide (the same line or arc), or one line must lie along another; two
    arcs that only partly overlap, or faces that touch at a single corner, are not merged.
  * **Tilted faces** are refused with the way to machine them: set the work zero in Machine Setup
    to a work plane or sketch lying on the face (the message names the ones that do); the whole
    program then uses that orientation. A face that looks down (away from the tool) is refused.
    There is only one setup per part, so a part with a top and a tilted face needs two files or
    two runs with the work zero changed in between.
  * **Cut down to the face** (`down_to_face`, the box in the dialogs) cuts from the top of the stock
    down to each picked face, so `top` and `depth` are not used: pick the floor of a pocket and the
    pocket is cut. For a pocket or an adaptive clearing, a lower face whose region lies inside a
    higher picked face starts at that face's floor, and a hole in the higher face that the lower
    faces fill is no island (a stepped pocket comes out in one operation). Contours and traces
    always start at the top of the stock. Stock on the floor (a floor allowance) is not built.
  * Not tried in a real window.
* Pockets can go in on a **helix** or a **ramp** along the first pass instead of plunging. A helix
  that does not fit falls back to a ramp, and a pass too short to ramp along (shorter than the tool
  is wide) falls back to a plunge, each with a message. Between the rings of a level the tool moves
  across at depth when the straight line keeps clear of the walls, else it lifts and comes down
  again. **Contours and traces** have the same `entry`: a contour helix is tangent to the path at
  its start on the waste side (the start moves round the loop to where it fits, except with tabs);
  a contour or trace ramp runs along the end of the path and arrives on its start (an open trace
  line is gone over back and forth, an even number of legs). With tabs a ramp must fit in the free
  stretch beside the start, else the tool plunges and says so. A helix on a trace widens the groove
  at its start by the helix radius (a warning says so). Facing still plunges.
* **Adaptive clearing** (`adaptive`, Adaptive Clearing in the window) clears the area of a sketch or
  of picked faces along a spiral about the way in, then along the walls, and keeps the tool's
  sideways cut (the engagement: area removed per millimetre of travel) at or below `stepover`. The
  planner works on a grid (cell about a twentieth of the tool, at least 0.02 mm) and checks a step
  by the mean of three samples along it, so the cut area of a single short move may reach about 1.3
  times the stepover for an instant; the figure `max_engagement` in the plan is the mean over a
  move. The **last bite into a sharp inside corner takes more than the stepover** (up to three times
  it, the `corner_engagement` fact and the `corner` runs) because a round tool cannot reach a sharp
  corner otherwise; with `finish` off or stock left (`leave` above zero) there are no such bites and
  the corners are left to the finishing pass or a smaller tool. Stock the planner could not take
  within the limit is counted (`uncut_area`) and warned about. The cutting path is the same at every
  depth (the slab under the floor of the level above is uncut, so it cannot be shortened); the
  non-cutting travel is not: a deeper level goes up only to 0.5 mm over the floor above where the
  straight way is through ground that level cleared, comes down by rapid to 0.5 mm over its floor,
  and links through ground cleared by more than 0.15 mm beyond the tool's edge are rapid moves at
  depth (so a wrongly cleared patch would be hit at rapid speed: check in a simulator). The way in
  (helix, ramp or plunge) is exempt from the limit, as for a pocket. **Pockets with an island off to
  one side** get a second spiral with its own way in in each dead end behind the island (up to
  12 openings), 467 -> 133 runs on a 40 x 30 pocket with a 6 mm radius island; a narrow dead end can
  still give a few dozen short runs, the mean engagement is about 0.7 of the stepover (it was 0.66),
  and about 5 mm2 of stock is left for the finishing pass. A second way in is a helix in stock that
  is still there (or a ramp or plunge as chosen). Links between runs go straight at depth only when
  the tool passes through cleared ground, else the tool lifts. Not run in an outside G-code
  simulator and not tried on a machine.
* Partial: **trochoidal slots** follow the lines of a sketch with a slot 1.05 to 2 times the tool's
  width, keeping the tool's engagement under an angle. The engagement is worked out for a straight
  slot and is only lower round bends; it is not held while going down the helix at the start of the
  slot. There is no trochoidal clearing of pockets (use Adaptive Clearing).
* Partial: 3D finishing works as parallel rows or as **waterline** rings, both from a height map
  that sees the part only from above (no undercuts). Waterline goes round the whole part (no area
  limit from a sketch); flat areas between the rings are left for a parallel pass, and the program
  says from which slope the scallops are taller than asked. Rings may cut the corner of a curved
  wall by up to (resolution squared) / (4 x tool radius), 0.005 mm at the defaults, and the part is a
  mesh within 0.02 mm of the true surface.
* **Depth is measured from the sketch plane.** A pocket on the bottom plane of a plate cuts below
  the plate. The planner warns when the plane is not the top of the part or the stock, but check the
  numbers.
* The simulation reports "gouges" when the part in the model does not contain the pocket, because it
  compares against the part as modelled. That is correct but confusing when you mean to cut a pocket
  that is not in the model.
* The **G-code** button on a cutting sheet writes the same cuts as its DXF, through the sheet and a
  little more, holes first. It has **no tabs by default**: parts come loose when their outline is
  finished, so hold them down (vacuum, screws) or leave the outlines for last by hand. *Holding
  tabs per outline* (`tabs`, `tab_width`, `tab_height`) leaves rectangular webs on the outlines
  (not on holes), spread evenly from where the cut starts; a small part gets fewer tabs than asked
  for (each tab at most half of what is free). The tab length is measured along the cutter's
  centre, which is the web's length at the part's edge. The web is cut away by hand; tabs are not
  tried on a machine. A cutter that
  cannot plunge ramps down along the cut and skips the straight run in at those levels; with tabs
  the ramp must end before the first tab or the program is refused (use a larger entry angle).
* Posts for five dialects exist (generic, GRBL, Mach3, LinuxCNC, Marlin) and have been checked by
  reading the output back with a test reader.
  Canned drilling cycles are written as plain moves for GRBL and Marlin. The windows were used by
  hand for the generic dialect only.
* Not tried in a real window: adding Facing, Contour, Trace, Parallel Finish and Drilling with OK
  (only the previews were seen), editing and removing operations beyond one removal, and switching dialect;
  none of the helix and ramp entry (pockets, contours, traces), picked faces, Waterline Finish, Trochoidal Slot, Adaptive Clearing or the sheet's G-code dialog
  (tested with simulated mouse presses only).
* *Instead of an untested post:* post to the generic dialect, open the result in your own
  simulator, and edit the header for your controller.

## Print preparation

Norse ParaCAD is **not a slicer**. It places, turns and colours bodies, checks them and writes a 3MF.
The Print tab is a preview feature, shown by default; **Show Print (preview)** in Settings turns it off. See
[`PRINT.md`](PRINT.md).

* Nothing has been printed. Supports, brims, rafts and colour regions were checked by opening the
  exported file in one slicer's command line, not by printing it.
* Only one slicer's file flavour was checked (one version). Other slicers, other printers' presets and
  other versions are not verified. The slicer's own graphical program was not used on the output in
  most of the test sessions.
* Several plates are exported as one 3MF file each; a single project file with several plates is not
  built, because it is not known whether the format can carry them.
* The experimental cavity switches (checkerboard relief, stress breakers, corrugated walls) cut
  hollows in the exported object. They are marked experimental: they have not been printed.
* The tree support is a first version (one hub per tree, straight branches). Comb and tunnel block
  tops follow the model in 1 mm steps and are not tested on tops that are not level. Supports on a raft
  are not built.
* A sculpted body takes no colour regions, no interface layer, no brim chamfer and no raft. Supports
  are refused above 100 000 triangles.
* Not built: assemblies on the plate (one part's bodies only), a recommended orientation, and
  sending the file straight to a slicer.
* Known rough spot: a thumbtack support can be made shorter than you set, and the window shows
  the value you typed, not the value that was made. The list text says so, the picture does not.
* Known rough spot: the file dialog in one session did not accept typed text at first.

## Files and interoperability

* Partial: exchange in STEP, STL, 3MF, DXF, PDF, SVG and PNG exists, but the
  export is partial. glTF export of the normal 3D view is not built (OBJ and GLB come from the sculpt
  export window).
* STEP export (File > Export STEP): a part keeps its name and each body's name and colour (a part
  of several bodies is written as an assembly of one product per body). **Colours painted on
  single faces are not written**: the body's colour is. An assembly is written as a product
  structure (each distinct part once, every visible component an instance with its placement);
  a sub-assembly is written as one part holding its solids, not as a nested assembly, and a
  mirrored component as a mirrored copy of its part. Hidden and suppressed components are left
  out. The file is in the document's unit (mm or inch).
* STL and 3MF export (File > Export STL): the solids of a part, at Coarse (0.1 mm), Normal
  (0.025 mm) or Fine (0.005 mm) from the surface; at every quality the facets also
  differ by no more than 8 degrees, so a small round detail meshes the same in all three. STL has no unit: the numbers are millimetres
  whatever the document shows. Sculpt skins are not used here (Sculpt > Health & Export writes
  those); an assembly as a mesh is `assembly.export_mesh` for agents, not yet a window.
* Partial: several documents in tabs, a window layout that can be saved, and a project (a working
  folder with shared libraries) are listed as partial.
* Autosave: the copies live in the settings folder of this machine (not beside the document), only
  the last copy of each document is kept, and they are removed on save, close and a normal exit. A
  recovered document opens as "Untitled (recovered)" (or "Untitled (recovered 2)") with no file, so
  Save asks for a file name and never overwrites the original by accident; the Recover documents
  window says where the original was ("Recovered from: ..."), and you can choose that file in Save
  As if you mean to replace it. A copy of a very large document is made on the session's thread, so the program can
  pause for a moment every 2 minutes. A settings folder on a network disk that does not support
  file locks may offer the copies of a program that is still running.
* Not built: a shared archive with check-in and several users. The change log keeps the name you set;
  there is no sign-in.
* Not tried: opening files in other programs from Norse ParaCAD's export beyond the checks in the notes.

## Interface

* Partial: context menus (right click) exist in the 3D view and on the **model tree**: a feature row
  has Edit sketch / Edit, Suppress or Unsuppress, Rename, Roll back to here and Delete; a body row
  has Show or Hide and Select; the "roll back" marker row has Roll forward (`shell.rs`, model
  panel). There is none on faces or edges in the 3D view itself.
* Partial: the ribbon cannot be changed by the user. Keyboard shortcuts can.
* Partial: **accessibility** (screen reader, keyboard only) uses the AccessKit library but no person
  has tried it with a screen reader. The input-method (IME) editor, SpaceMouse and multiple
  screens with different scales have not been tried either.
* Partial: some texts do not fit in some menus at some sizes (radial menu, long lists, the file
  dialog); at 200 % scaling some dialogs may reserve too little height.
* The "More buttons" menu in narrow windows was seen working; scrolling in a long one was not tried.
* The button with a square and arrow at the top left of the window, next to Undo and Redo, was not
  identified in a test session (it did nothing visible). Use **Fit** in the View tab to fit the
  model to the window.
* Partial: **the new look** (Settings, Look Frost, Navy or Rose, Mode dark or light) is in place for the
  panels, buttons, fields, menus, text, the accent mark and line tabs, the keyboard focus ring, the
  tooltips and the dialog frame (title row, purpose line, footer with one primary button) of the
  windows that use the shared dialog shell. About 40 second-tier windows (Rules, Scripts, Render,
  Animate, Video, Surface, Inspect, Sculpt tools, Files windows, shortcut sheet) still have the
  theme's colours on egui's plain window frame, and the file prompts (Close without saving?,
  Replace the file?), Recover documents, the assembly operations and Part Family are not yet in the
  shell. Parts that paint their own colours still use them and do not all follow Navy: the sketch
  canvas and grid, the drawing and cutting-sheet surrounds and the Measure overlay. Selection in
  lists is still the older filled row, not the raised row with an accent mark. The new icon set is
  in for the ribbon's main buttons; about 150 older drawings remain, and the Navy icons are weak at
  ribbon size.
* The **Rose** look (soft plum and blush surfaces with a pink accent, added on 21 Nov 2026) is
  held by the same contrast tests as Frost and Navy but has not been seen in a real window yet.
  Under red-green colour blindness its pink accent reads as a quiet grey-blue (every accent use
  also has a shape: a mark, an underline, a ring or a switch position).
* **Floating layout** (Settings, Layout: Floating) exists and is remembered between runs: the 3D
  view fills the window and the Model, Properties and Agent panels float over it as cards that move,
  resize, fold to a pill and dock back, with the document tabs and the command search in the top
  bar. It has been looked at in a real window (run 5) but a few placements are still being fixed:
  a window can open over a card, and a model framed after a feature is kept clear of the cards only
  through the test harness's measure. Classic stays the default.
* **Messages**: the status line has a severity mark (information, done, warning, error). Warnings
  and errors also appear as a card at the bottom right of the view (a warning goes by itself after
  six seconds, an error stays until you close it, three at most). Click the status line to see the
  list of earlier messages with the time (UTC). Not every message in the program has its severity
  set by hand: those written as plain text are read for words such as "failed" and "could not", so a
  mistaken guess is possible (an error shown as information, or the reverse).
  What is wrong now is also listed: the status bar counts the errors and warnings (a mark and a
  number), and a click opens the **Problems** view (the Messages window's other view is
  **History**). Only two kinds of problem are listed so far: a feature that does not build and the
  sketch being edited when it does not solve; parameters, assemblies, drawings and imports still
  say theirs only as messages. The sketch's **Problems (n)** button lists conflicting and repeated
  constraints and loose ends. Cards and the status line are AccessKit live regions (errors
  assertive, the rest polite), but no one has tried that with a screen reader yet. Not yet: a
  setting for which problems pop up as a card, "ignore this warning", and a choice when a new
  dimension would over-constrain the sketch.
* **View framing and the navigation cube** (changed 21 Nov 2026; checked with the test harness,
  not yet in a real window). The view frames the model again after Finish Sketch and after a feature
  that changes the model a lot, with a margin of 1.15 (Fit uses 1.1). The rule: a camera nobody has
  moved is framed again; a camera the person has moved is left alone unless the model runs out of the
  view or under the navigation cube. The frame keeps the model clear of the cube's corner, and a
  sketch in an empty part is framed with the origin planes. The cube has four styles; the default,
  **Match the look**, takes its colours from the theme (light cube in the light modes, raised grey in
  the dark ones). The older three (such as Obsidian Ice) keep their own fixed colours and can still
  look heavy in light mode.
* Units: millimetres and inches work, but a full user unit system is basic.
* No translations: the program is in English only.
* **Full graphics memory** (`crates/sf-gui/src/gpumem.rs`, tests in `crates/sf-gui/tests/gpumem.rs`).
  When another program holds nearly all of the graphics memory, wgpu reports "out of memory" and,
  without a handler, panics. The window's graphics device now has an uncaptured-error handler:
  an out-of-memory error writes the recovery copy at once, shows the note "The graphics memory
  is full. Close other programs that use the graphics card and try again.", lets go of the 3D
  views and builds them again every few seconds (and on the *Try again* button) until an attempt
  passes without a new error. Errors that follow within 10 seconds of a memory error (a texture
  that was never made is used a moment later) are only logged. Any other graphics error panics
  as before. Covered by tests: the classification, the message, an out-of-memory error made by
  hand sent through the handler, the note, the buttons and the recovery copy. **Not covered:**
  a real out-of-memory on a real card (never provoked here; the handler is installed on the
  device eframe creates, not on a second device made by a test); memory that runs out inside
  egui's own drawing (the frame is lost and the next one tries again, but this was not seen);
  out-of-memory while the surface is acquired (wgpu reports that as a surface status, which
  eframe handles by skipping the frame); the system-memory (RAM) running out; and a driver that
  loses the device (device lost) instead, which is not an out-of-memory error. The autosave
  copy is only written when autosave is on and a document has changes. Not tried in a real window.

## Flaky or unconfirmed spots

These were seen once and not tracked down. Treat them as "might happen":

* A dialog that changes height while you use it can make the next click miss (this was reduced by
  reserving the height, but 200 % windows may still jump).
* A diameter dimension on a circle in a scaled drawing view once showed the wrong number in an early
  test; a later run gave the right number.
* Flicker or stripes where two faces lie in the same plane (z-fighting): seen on the see-through
  Extrude preview where it starts on a face of the part, and where two plates of an assembly
  overlap. The preview case is probably that the see-through faces get the same depth offset as the
  solid ones; not changed yet, as it needs a check in a real window. Overlapping bodies flicker by
  nature: move one of them.
* A long file operation with the software Vulkan driver is slow, and several tests that use that driver
  at the same time can crash it. This affects tests, not normal use.

## Where the work is going

This is the first public alpha; work goes on. Things that need a person and real hardware (a
screen reader, a real machine for the G-code, a printer, a comparison of the standard tables with
the standards) are kept on an internal release checklist; none of them is claimed as checked.
