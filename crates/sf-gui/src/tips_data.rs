//! The words of the tooltips: for each button a short line (shown on hover) and a longer one in
//! plain English (shown when the mouse wheel is pressed over the button). A key is the button's
//! English label; the buttons of the sketch have `sketch:` in front, because a few labels
//! (Tangent, Dimension, Diameter, Angle) mean one thing in the sketch and another elsewhere.
//!
//! The longer lines say what the function does for the person, in everyday words, and what to
//! expect when it is used. A test checks that every button has both lines and that no line is
//! here without a button.

/// (key, short line, longer line)
pub const TIPS: &[(&str, &str, &str)] = &[
    // ---- file
    (
        "New",
        "Start a new document.",
        "Opens a fresh, empty document. You choose what kind: a part (one object), an assembly (several parts put together), a drawing, or a cutting sheet. Your current document stays open in its own tab.",
    ),
    (
        "Open",
        "Open a saved file.",
        "Shows a list of your files so you can pick one to work on. The file opens in a new tab, and the program remembers it in the list of recent files.",
    ),
    (
        "Save",
        "Save the document.",
        "Writes your work to its file so you can come back to it later. If the document has never been saved, the program asks for a name and a place first.",
    ),
    (
        "Save As",
        "Save under a new name.",
        "Saves a copy of the document under a name and place you choose. The document you keep working in becomes the new copy.",
    ),
    (
        "Import",
        "Bring in a model from another program.",
        "Reads a 3D file made in another program. STEP, IGES and BREP come in as a solid you can go on working with. STL, 3MF and OBJ come in as a reference mesh: you can look at it, measure it and export it, but not cut or round it.",
    ),
    (
        "Import Mesh",
        "Bring in an STL, 3MF or OBJ as a reference.",
        "Shows the mesh in the part as you set its unit, size and place. It is a reference to look at, measure, cut in the section view and export; fillets, cuts and other features cannot use it. The triangles are kept in the part, so the file may be moved or deleted.",
    ),
    (
        "field:mesh.path",
        "The STL, 3MF or OBJ file to read.",
        "Once the mesh is in the part only the name of the file is kept here. To read the file again, or another one, type its whole path. A file may have up to two million triangles.",
    ),
    (
        "field:mesh.unit",
        "What one in the file stands for.",
        "A 3MF says its unit itself. STL and OBJ do not, and are taken as millimetres. If the mesh comes in 25.4 times too small, the file was made in inches.",
    ),
    (
        "field:mesh.scale",
        "Make the mesh larger or smaller.",
        "1 keeps the size the file and the unit give. 2 makes it twice as large in every direction. A number, or a formula with the parameters of the part.",
    ),
    (
        "field:mesh.place",
        "Where the mesh stands before the shift.",
        "Keep the place the file gives it, move its middle to the origin, or stand its lowest point on the XY plane. The turns are done first, so a mesh that lies on its side can be turned up and then stood on the plane.",
    ),
    (
        "Export STEP",
        "Save the part or assembly as a STEP file.",
        "Writes the solid shapes to a STEP file, which most other design programs read. A part keeps its name and colours; an assembly keeps its parts and where each one sits. It will not overwrite a file unless you say so.",
    ),
    (
        "Export STL",
        "Save the part as an STL or 3MF mesh.",
        "Writes the part as triangles for a 3D printer or another program. You pick binary or text STL or 3MF, and how fine the triangles are. The status line says how many there are and whether the mesh is closed.",
    ),
    (
        "export:Format",
        "Which kind of mesh file to write.",
        "Binary STL is small and read by every slicer. Text STL is the same mesh written as words, for older programs. 3MF also says its unit, millimetres, inside the file.",
    ),
    (
        "export:Quality",
        "How closely the triangles follow the part.",
        "Coarse keeps the file small and shows facets on curves. Fine follows round surfaces closely and makes a much larger file. Normal is right for most prints.",
    ),
    (
        "export:Tolerance",
        "Set how far triangles may stray.",
        "The largest distance in millimetres between the triangles and the true surface, 0.001 to 5. When given it replaces the quality above. Leave blank to use the quality.",
    ),
    (
        "export:3MF unit",
        "Choose the unit the 3MF file names.",
        "The part keeps its size. Only the numbers and the unit word in the file change.",
    ),
    (
        "export:Colour",
        "Give the 3MF object a colour.",
        "A colour as #rrggbb, for example #ff8800. Leave blank to write none. STL files cannot hold a colour.",
    ),
    (
        "export:PNG size by",
        "Choose resolution or width.",
        "Set the size of the sheet picture by its dots per inch or by its width in pixels.",
    ),
    (
        "export:PNG dpi",
        "Set the dots per inch of the picture.",
        "From 25 to 1200. The sheet keeps its true size when printed at this resolution. Blank is 150.",
    ),
    (
        "export:PNG width",
        "Set the width of the picture.",
        "The width in pixels. For a sheet 100 to 10000, with the height following. For a part 1 to 2048.",
    ),
    (
        "export:PNG height",
        "Set the height of the picture.",
        "The height in pixels of the picture of the part, 1 to 2048. Blank is 600.",
    ),
    (
        "export:Choose file",
        "Pick where to save the file.",
        "Opens the file window to choose a folder and a name. The file is written with the choices made here, and nothing is replaced without asking first.",
    ),
    (
        "Export DXF",
        "Save flat outlines as a DXF file.",
        "Writes flat shapes (from a drawing or a cutting sheet) to a DXF file, which laser cutters and many other machines understand.",
    ),
    (
        "Export PNG",
        "Save a picture of the part or the drawing.",
        "Saves a picture of the 3D view of a part, or of the drawing sheet in front, as a PNG file. You choose the size first, in pixels, or in dots per inch for a sheet.",
    ),
    (
        "New Drawing",
        "Start a drawing of a part.",
        "Makes a new drawing sheet where you can place views of your part, add measurements and notes, and print or export it for the workshop.",
    ),
    (
        "Export PDF",
        "Save the drawing as a PDF.",
        "Writes the drawing sheet to a PDF file that anyone can open and print, without needing this program.",
    ),
    (
        "Export SVG",
        "Save the drawing as an SVG picture.",
        "Writes the drawing sheet to an SVG file, a sharp picture format that can be scaled to any size and opened in many programs.",
    ),
    (
        "Exit",
        "Close the program.",
        "Closes the program. If a document has changes you have not saved, you are asked what to do with them first.",
    ),
    // ---- 3D model
    (
        "Start 2D Sketch",
        "Start drawing a flat shape.",
        "Begins a sketch: a flat drawing on a plane, or on a flat face of your part. Sketches are the starting point for most shapes. You draw lines and circles, add measurements, and then turn the drawing into a solid.",
    ),
    (
        "Extrude",
        "Push a sketch out into a solid.",
        "Takes a closed sketch and pushes it straight out to a height you choose, like pressing dough through a cookie cutter. It can add material to the part or cut a pocket into it.",
    ),
    (
        "Revolve",
        "Spin a sketch round an axis.",
        "Takes a sketch and spins it around a line to make a round shape, like a vase, a wheel or a bottle. The line it spins around is the axis.",
    ),
    (
        "Sweep",
        "Pull a sketch along a path.",
        "Moves a sketch along a path to make a long shape, like a pipe following a curve or a handrail following a staircase.",
    ),
    (
        "Loft",
        "Blend between two or more sketches.",
        "Joins two or more sketches with a smooth surface between them, so you can go from a circle at one end to a square at the other. One or two rail curves can guide the skin between them.",
    ),
    (
        "Box",
        "Add a box.",
        "Adds a simple box to your part. A quick way to get a block of material that you can then cut, drill or round off.",
    ),
    (
        "Cylinder",
        "Add a cylinder.",
        "Adds a round rod or disc to your part. You set the width and the height.",
    ),
    (
        "Sphere",
        "Add a ball.",
        "Adds a perfectly round ball to your part. You set how big it is.",
    ),
    (
        "Cone",
        "Add a cone.",
        "Adds a cone, or a cone with the tip cut off, to your part. You set the width at the bottom, the width at the top and the height.",
    ),
    (
        "Torus",
        "Add a ring shape.",
        "Adds a doughnut-shaped ring to your part. You set the size of the whole ring and the thickness of its tube.",
    ),
    (
        "Code",
        "Make a shape from a short program.",
        "Lets you describe a shape with a few lines of code instead of clicking. It is useful for shapes that repeat or follow a rule, and it can use your named numbers (parameters).",
    ),
    (
        "Hole",
        "Drill a hole.",
        "Makes a round hole in a face of your part. You choose where it goes, how deep it is and the kind of hole. Pick a screw size and it takes the right width from the tables: a hole a bolt goes through (with room for its head), or one to cut a thread in.",
    ),
    (
        "Fillet",
        "Round off an edge.",
        "Rounds a sharp edge into a smooth curve. This makes a part safer to handle, easier to make and often stronger. You choose the edges and how big the rounding is.",
    ),
    (
        "Chamfer",
        "Cut a sharp edge at an angle.",
        "Replaces a sharp edge with a small flat slope, like a bevel. You choose the edges and how wide the slope is.",
    ),
    (
        "Draft",
        "Tilt faces so a part can be pulled out of a mould.",
        "Leans the chosen side faces by a small angle, away from a plane that stays where it is, so the part slides out of a mould or die without sticking. You choose the faces, the direction the part is pulled in, the angle, and which plane stays put.",
    ),
    (
        "Split",
        "Cut a body in two at a plane.",
        "Cuts the part at a plane, which you can move along its normal. You can keep both halves as two separate bodies, or throw one side away and keep only the half above or below the plane.",
    ),
    (
        "Thicken",
        "Give a flat face a thickness.",
        "Grows the flat faces you pick into solid slabs, outward, inward or half each way. The slab can be a body of its own, be added to the part, or be cut out of it, like a pocket as deep as the thickness.",
    ),
    (
        "Shell",
        "Hollow out a solid.",
        "Scoops out the inside of a solid so only a thin wall is left, like a box with no lid. You choose the wall thickness and which faces stay open.",
    ),
    (
        "Coil",
        "Make a spring or a spiral.",
        "Winds a wire round an axis, turn after turn, like a spring or a screw thread on its own. You choose the wire, the radius, how far it rises each turn and how many turns, and whether it winds left or right.",
    ),
    (
        "Thread",
        "Put a thread on a round face.",
        "Marks a round face as threaded, on a bolt or inside a hole. You pick the face and the size, such as M8. Tick the box to cut the thread as a real spiral groove; otherwise it is only noted, which is what a drawing needs.",
    ),
    (
        "Move Body",
        "Move or turn a body.",
        "Moves a body to a new place, or turns it, without changing its shape. Use it to line parts up with each other.",
    ),
    (
        "Plane",
        "Add a helper plane.",
        "Adds a flat, invisible sheet in space that you can draw on or use as a mirror. Use it when none of the faces of your part is where you need to draw.",
    ),
    (
        "Rectangular Pattern",
        "Repeat a feature in rows.",
        "Makes copies of a feature in a grid or a row, for example a line of holes. You choose how many copies and how far apart.",
    ),
    (
        "Circular Pattern",
        "Repeat a feature round a circle.",
        "Makes copies of a feature spaced evenly around a centre, for example the bolt holes in a wheel. You choose how many copies.",
    ),
    (
        "Mirror",
        "Make a mirror copy.",
        "Copies a feature to the other side of a plane, as if a mirror were standing there. The two halves always stay matched when you change one.",
    ),
    (
        "Sheet Base",
        "Start a sheet-metal part from a sketch.",
        "Turns a closed sketch of straight lines into a flat metal plate. You choose the thickness and the material, and the bend radius and K-factor come from a table of usual values unless you type your own.",
    ),
    (
        "Flange",
        "Add a bent edge to sheet metal.",
        "First click an edge of the plate in the 3D view. Then choose how high the lip is, the angle, the bend radius, which way it bends and where along the edge it sits. The orange shape shows the result before you press OK. If the lip covers only part of the edge, you can add a bend relief so the plate does not tear beside it.",
    ),
    (
        "More buttons",
        "Every button of this tab in one list.",
        "When the window is too small to show the whole ribbon, the ribbon scrolls sideways. This list shows every button of the tab, one under the other, so you can reach all of them without scrolling. Click a button to use it.",
    ),
    (
        "Hem",
        "Fold a sheet edge back on itself.",
        "First click an edge of the plate in the 3D view. Choose a closed hem, which lies flat against the sheet, or an open hem, which leaves a gap angle between the sheet and the folded-back edge. You also choose how long the folded part is and the bend radius. A hem makes the edge stiffer and safer to touch.",
    ),
    (
        "field:sheet_flange.relief",
        "Cut notches so the bend does not tear.",
        "When the lip does not reach the corners, the metal beside it can tear where the bend stops. A relief cuts a small notch at each end of the bend. Rectangular has square corners; round has a rounded bottom. The notches are cut out of the part and the flat shape.",
    ),
    (
        "field:sheet_flange.relief_width",
        "How wide each notch is along the edge.",
        "The width of the notch measured along the edge of the plate, in mm. Leave it empty to use the thickness of the sheet. If the plate ends before this width, the notch stops at the corner.",
    ),
    (
        "field:sheet_flange.relief_depth",
        "How far each notch goes into the plate.",
        "The depth of the notch measured from the start of the bend into the plate, in mm. Leave it empty to use the thickness of the sheet. A round notch must be at least half as deep as it is wide.",
    ),
    (
        "field:sheet_hem.kind",
        "Closed lies flat; open leaves a gap.",
        "A closed hem is folded all the way, 180 degrees, so the returned edge lies against the sheet. An open hem is folded a little less and keeps a gap angle between the two layers.",
    ),
    (
        "field:sheet_hem.gap_angle",
        "The opening of an open hem, in degrees.",
        "The angle left between the sheet and the folded-back edge. The bend is 180 degrees minus this angle, so a gap of 30 degrees makes a bend of 150 degrees. A closed hem has no gap.",
    ),
    (
        "field:sheet_hem.radius",
        "The inside radius of the fold.",
        "Leave it empty for a closed hem to fold it tight (radius 0) and for an open hem to use the radius of the sheet. A larger radius on a closed hem leaves room between the two layers.",
    ),
    (
        "Bend",
        "Fold a flat sheet about a sketch line.",
        "Draw one line across the plate in a sketch, parallel to an edge. The strip between the line and that edge folds up or down by the angle you choose. The line stays in the middle of the bend, so the flat length does not change, and a flange already on that edge moves with the strip.",
    ),
    (
        "Unfold",
        "Flatten a sheet-metal part.",
        "Opens a window with the flat shape of the part: its size, its weight and a table of every bend. You can show the part flat in the 3D view and save the flat shape as a DXF file for a laser cutter.",
    ),
    (
        "Render",
        "Make a realistic picture of what you see.",
        "Opens a window where you choose the size, the quality, the view and the background. Then it draws the part or assembly with soft shadows, reflections and a ground, and shows the picture. You can save it as a PNG. It takes a few seconds on the processor.",
    ),
    (
        "Animate",
        "Make a timeline with keyframes.",
        "Opens a window where you set keys at moments in time: the camera, a size, a joint, an exploded view or how strong a sculpt layer is. Move the time and press Show this time to see the part as it is then. Draw the frames from the Render window.",
    ),
    (
        "Weld",
        "Lay a fillet weld between two faces.",
        "Pick the joint edges and the two faces they lie between, and give the leg size. The weld is a bead in the corner, as a body of its own with a known volume. It can be in pieces (intermittent) and goes round corners.",
    ),
    // ---- assembly
    (
        "Place",
        "Put a part into the assembly.",
        "Adds a part to the assembly, so you can put several parts together into one machine or product.",
    ),
    (
        "Ground",
        "Fix a part in place.",
        "Locks a part so it cannot move. Do this for one main part, and the other parts are put together relative to it.",
    ),
    (
        "Mate",
        "Make two faces touch.",
        "Joins two faces or edges so they stay together, for example a bolt that sits in a hole. Parts that are mated move together.",
    ),
    (
        "Flush",
        "Line two faces up.",
        "Makes two faces lie in the same flat plane, so they sit level with each other like two boards in a floor.",
    ),
    (
        "Angle",
        "Hold two parts at an angle.",
        "Keeps two parts at a set angle to each other, for example a lid that is open 90 degrees.",
    ),
    (
        "Tangent",
        "Make a round part touch a flat or round one.",
        "Lets a round part touch another part along one line without cutting into it, like a wheel resting on the ground.",
    ),
    (
        "Insert",
        "Slide a part into a hole.",
        "Pick the circle under a screw's head and the circle at the mouth of a hole. The head lands on the face with the shank in the hole; a pin, a bearing or a countersunk screw goes in flush. Turn it over if you want it the other way.",
    ),
    (
        "Parallel",
        "Make two faces or axes parallel.",
        "Turns the second part so a face or an axis of it runs the same way as one of the first part. It can still slide and turn about that direction.",
    ),
    (
        "Perpendicular",
        "Make two faces or axes square.",
        "Turns the second part so a face or an axis of it stands at a right angle to one of the first part, like a post standing on a floor.",
    ),
    (
        "Distance",
        "Hold two parts a distance apart.",
        "Keeps two faces, axes or points a set distance apart. Give a least and a most distance instead, and the part may move freely between them.",
    ),
    (
        "Symmetric",
        "Mirror two parts about a plane.",
        "Places the second part where the first part would be seen in a mirror. Pick a face of each part, then the flat face that is the mirror.",
    ),
    (
        "Gear",
        "Turn one part when another turns.",
        "Links the turning of two round parts by a ratio, like two gears in mesh. With ratio 2 the second part turns twice as far as the first. Tick Reverse for the other way.",
    ),
    (
        "Rack",
        "Slide a part when another turns.",
        "Links a turning part to a sliding one, like a gear wheel driving a toothed bar. Give how far the bar moves for one whole turn of the wheel.",
    ),
    (
        "Drive",
        "Move a constraint or joint step by step.",
        "Steps a distance, an angle or a joint from a start value to an end value and shows the movement. Tick Collision detection to stop where parts first run into each other.",
    ),
    (
        "Motion",
        "Simulate joints driven over time.",
        "Drives a joint by a law of time and solves the whole assembly at every step, closed loops included. Shows where a chosen point is and how fast it goes, plays the motion and writes the results as a table.",
    ),
    (
        "motion:Joint to drive",
        "The joint the law moves.",
        "Choose a revolute joint (turned, in degrees), a slider (moved, in millimetres) or a cylindrical joint (turned). The other parts follow as their joints allow.",
    ),
    (
        "motion:Law",
        "How the driven value changes with time.",
        "Constant rate turns at a steady speed. Harmonic swings back and forth. Ramp goes from one value to another between two times; Smooth ramp does the same and starts and stops gently.",
    ),
    (
        "motion:Start value",
        "The value at time zero.",
        "Where the joint stands when the motion starts, in degrees for a turn or millimetres for a slide, counted from where the joint was made.",
    ),
    (
        "motion:Rate (per second)",
        "How fast the value changes.",
        "Degrees per second for a turn, millimetres per second for a slide. 360 turns the joint once a second; a negative rate goes the other way.",
    ),
    (
        "motion:Centre",
        "The middle of the swing.",
        "The value the joint swings about, in degrees or millimetres.",
    ),
    (
        "motion:Amplitude",
        "How far it swings either way.",
        "The largest distance from the centre, in degrees or millimetres.",
    ),
    (
        "motion:Frequency (Hz)",
        "Swings per second.",
        "How many whole swings back and forth the joint makes in one second.",
    ),
    (
        "motion:Phase (degrees)",
        "Where in the swing it starts.",
        "0 starts at the centre going up; 90 starts at the top of the swing.",
    ),
    (
        "motion:From",
        "The value at the start of the ramp.",
        "Where the joint stands before the ramp begins, in degrees or millimetres.",
    ),
    (
        "motion:To",
        "The value at the end of the ramp.",
        "Where the joint stands when the ramp is over; it stays there after.",
    ),
    (
        "motion:Start time (s)",
        "When the ramp begins.",
        "The time in seconds at which the joint starts to move.",
    ),
    (
        "motion:End time (s)",
        "When the ramp ends.",
        "The time in seconds at which the joint has reached its end value.",
    ),
    (
        "motion:Duration (s)",
        "How long the motion lasts.",
        "How much time the motion covers, in seconds, counted from time zero.",
    ),
    (
        "motion:Steps",
        "How many steps to solve.",
        "The time is cut into this many even steps and the assembly is solved at each. More steps give smoother curves and take longer.",
    ),
    (
        "motion:Component",
        "The part whose point is followed.",
        "Choose the component that carries the point you want to know the path and speed of.",
    ),
    (
        "motion:Point",
        "A point of that part, in its own mm.",
        "The point is given in the part's own coordinates, as it was drawn. Its position, velocity and speed are worked out at every step.",
    ),
    (
        "motion:Run",
        "Keep the study and solve it.",
        "Saves the driver, the time and the point in the assembly, then solves every step. Nothing in the assembly is moved until you press OK.",
    ),
    (
        "motion:Play",
        "Show the motion from here.",
        "Shows each step in the view, one after another, from the time on the slider to the end.",
    ),
    (
        "motion:Stop",
        "Stop playing.",
        "Stops playing and leaves the view at the step that is shown now.",
    ),
    (
        "motion:Time",
        "Move to a time in the result.",
        "Drag to show the assembly at another step; the point's position and speed at that time are shown below.",
    ),
    (
        "motion:CSV file",
        "Where to write the table.",
        "A file name in the project folder. The table has the time, every joint's turn or slide and its rate, and the point's position, velocity and speed.",
    ),
    (
        "motion:Export CSV",
        "Write the results as a table.",
        "Writes the results to the CSV file, which a spreadsheet can open. An existing file of that name is replaced.",
    ),
    (
        "Conflicts",
        "Find constraints that fight each other.",
        "When the parts cannot be placed so that every constraint holds, this lists the constraints that fight. Leave out or change one of them and the rest can be solved.",
    ),
    (
        "drive:Collision detection",
        "Stop when parts run into each other.",
        "Checks every step for parts that overlap. The movement stops at the last step where nothing overlaps and says which two parts met.",
    ),
    (
        "drive:Contact set only",
        "Check only the parts in the contact set.",
        "Only the parts you tick in the contact set are checked against each other, so parts that are meant to overlap, like a pin in its hole, do not stop the movement.",
    ),
    (
        "drive:Play",
        "Show the movement from start to end.",
        "Plays the movement from the start value to the end value, one step at a time, in the 3D view. Nothing is changed until you press OK.",
    ),
    (
        "drive:Reverse",
        "Show the movement from end to start.",
        "Plays the movement backwards, from the end value to the start value, one step at a time. Nothing is changed until you press OK.",
    ),
    (
        "drive:Stop",
        "Stop the movement.",
        "Stops the movement at the step that is shown. Press Play or Reverse to start again from the beginning.",
    ),
    (
        "assembly:Drive constraint",
        "Drive this constraint.",
        "Opens the Drive window for this constraint, so you can step its distance or angle and watch the parts move.",
    ),
    (
        "assembly:Show conflicts",
        "Show which constraints fight.",
        "Finds which constraints stop the others from being satisfied. The list says which one to leave out or change.",
    ),
    (
        "assembly:Leave out",
        "Leave out this constraint.",
        "Suppresses this constraint so the others can be solved. It stays in the list, and you can bring it back with Left out.",
    ),
    (
        "Flexible",
        "Let one copy of a sub-assembly move.",
        "Gives one placed copy of a sub-assembly a pose of its own: move one of its joints, or put a constraint on a part inside it and its joints follow. Only this copy changes; the sub-assembly file and its other copies stay as they are.",
    ),
    (
        "Adaptive",
        "Let the assembly set a size of a placed part.",
        "Names a parameter of one placed part, such as its length, that the assembly may change. When the constraints cannot be met by moving the parts, the size is solved too, so a plate mated between two walls fills the gap. Only this copy changes; the part file stays as it is.",
    ),
    (
        "field:component:adaptive.occurrence",
        "The placed part whose size may change.",
        "Choose a placed part, not a sub-assembly. Only this copy takes the new size; the part file and its other copies keep theirs.",
    ),
    (
        "field:component:adaptive.parameter",
        "The parameter of the part the assembly may set.",
        "Type the name of a parameter of the part, for example len. The feature that makes the size must use that parameter. Open the dialog again to add another.",
    ),
    (
        "field:component:adaptive.least",
        "The smallest value the size may take.",
        "The solve does not go below this value. If the constraints need less, the part stops here and the constraints are marked as not met. Leave it blank for no limit.",
    ),
    (
        "field:component:adaptive.most",
        "The largest value the size may take.",
        "The solve does not go above this value. If the constraints need more, the part stops here and the constraints are marked as not met. Leave it blank for no limit.",
    ),
    (
        "assembly menu Edit constraint",
        "Change this constraint in its dialog.",
        "Opens the dialog of the constraint with its faces, edges and value filled in. Change what you need and press OK; the view shows the result first. A double click on the row does the same.",
    ),
    (
        "assembly menu Suppress constraint",
        "Leave this constraint out, or put it back.",
        "A suppressed constraint stays in the list, grey, but no longer holds the parts, so they can be moved freely. Put it back and the parts go where it puts them again. Undo takes the change back.",
    ),
    (
        "assembly menu Delete constraint",
        "Delete this constraint.",
        "Takes the constraint out of the assembly. The parts stay where they are and can move again. Undo brings the constraint back.",
    ),
    (
        "bom:Structured",
        "Show the parts list level by level.",
        "Lists each sub-assembly with the parts inside it under it, numbered 1, 1.1, 1.1.1, and how many of each its parent holds.",
    ),
    (
        "bom:Parts only",
        "List every part once, with its total.",
        "Leaves the sub-assemblies out and lists each part once, with how many there are in the whole assembly, counted through every level. A purchased sub-assembly counts as one part.",
    ),
    (
        "bom:Columns",
        "Choose which columns the list shows.",
        "Ticks a column on or off: the level, the kind, the masses and every property the parts have. Export CSV writes the columns that are shown.",
    ),
    (
        "bom:Column",
        "Show or leave out this column.",
        "Ticked, the column is in the list and in the CSV file; unticked, it is left out of both.",
    ),
    (
        "bom:Sort",
        "Sort the list by this column.",
        "Click once to sort from smallest to largest, again for the other way. In the structured list the rows of a sub-assembly stay under it and are sorted among themselves.",
    ),
    (
        "bom:Type",
        "How this component counts in the list.",
        "Normal is listed. Phantom is not listed, but what it holds is. Reference is never listed, and purchased is one line whose inside is not opened. The choice is saved in the assembly.",
    ),
    (
        "bom:File",
        "The name of the CSV file to write.",
        "The file is written in the project folder. The ending .csv is added when it is missing, and a file of the same name is replaced.",
    ),
    (
        "bom:Semicolons",
        "Use semicolons and decimal commas.",
        "Separates the fields with semicolons and writes numbers with a decimal comma, which spreadsheets set to such a language read correctly.",
    ),
    (
        "bom:Export CSV",
        "Write the list to a CSV file.",
        "Writes the list as it is shown (view, sort and columns) to the file named beside it, for a spreadsheet or an order system.",
    ),
    (
        "Visual Style",
        "Choose how faces and edges are drawn.",
        "Opens the Visual Style window: shaded, with edges, hidden edges dashed, wireframe, hidden lines removed, x-ray or outline. It only changes how the view looks, not the model.",
    ),
    (
        "section:Plane axis",
        "The axis this cutting plane is square to.",
        "Picks whether this plane cuts across X, Y or Z. It moves to the middle of the model along the new axis.",
    ),
    (
        "section:Remove plane",
        "Take this cutting plane away.",
        "Removes this plane from the section. The first plane stays; turn the cut off above to show the whole model again.",
    ),
    (
        "section:Plane position",
        "Where this plane cuts, along its axis.",
        "Drag to move this cutting plane through the model. The number is the position in millimetres along the axis.",
    ),
    (
        "section:Keep its smaller side",
        "Keep the side with smaller coordinates.",
        "When ticked this plane keeps what is below it along its axis and takes away the rest. Untick it to keep the other side.",
    ),
    (
        "section:Add plane",
        "Cut with one more plane, up to four.",
        "Adds a cutting plane across the next axis, through the middle of the model. Two planes with Cut only where all planes cut give a quarter cut.",
    ),
    (
        "section:Cut only where all planes cut",
        "Take away only what every plane takes.",
        "Ticked, material goes only where all planes cut it: two planes take a quarter out, three an eighth. Unticked, each plane cuts away its own side.",
    ),
    (
        "section:Cut faces",
        "How the faces of the cut are drawn.",
        "Open shows the inside through the cut. Filled paints the cut faces in a darker colour of the body. Hatched adds lines at 45 degrees, as on a drawing.",
    ),
    (
        "section:Leave whole",
        "Leave the selected body or component uncut.",
        "The selected body or component is drawn whole while the rest stays cut, for a shaft in a cut housing. Click again to cut it as well.",
    ),
    (
        "style:Shaded",
        "Lit faces with no edges.",
        "Draws the faces lit and coloured, without the edge lines. The same as turning Show edges off.",
    ),
    (
        "style:Shaded with edges",
        "Lit faces with their edges drawn over.",
        "Draws the faces lit and coloured with the edges as thin lines. This is the usual view.",
    ),
    (
        "style:Shaded, hidden edges dashed",
        "Lit faces, and hidden edges dashed.",
        "Draws the faces and edges, and the edges behind the faces as faint dashed lines, so holes and pockets at the back can be seen.",
    ),
    (
        "style:Wireframe",
        "Only the edges, all of them.",
        "Draws every edge as a solid line and no faces, so the edges at the back show as plainly as the front ones.",
    ),
    (
        "style:Wireframe, hidden dashed",
        "Only the edges; hidden ones dashed.",
        "Draws no faces. Edges in front are solid lines and edges behind the model are faint dashes, as on a drawing.",
    ),
    (
        "style:Hidden lines removed",
        "Only the edges you can see.",
        "Draws the edges in front and leaves out every edge the model hides. The faces are not drawn, but they still hide what is behind them.",
    ),
    (
        "style:X-ray",
        "See through the model.",
        "Draws the faces faint and every edge on top, so the inside of the model can be seen. Set how faint with X-ray faces below.",
    ),
    (
        "style:Outline",
        "Lit faces with only the outline.",
        "Draws the faces lit and only the outline of each body, where its surface turns away from you. The other edges are left out.",
    ),
    (
        "style:Outline over any style",
        "Draw the outline of every body as well.",
        "Adds the outline of each body, where its surface turns away from you, in a dark line over any style.",
    ),
    (
        "style:X-ray faces",
        "How solid the faces look in X-ray.",
        "Moves the faces of the X-ray style from very faint to solid. It only counts while X-ray is chosen.",
    ),
    (
        "section:Keep in the assembly",
        "Save this cut with the assembly.",
        "Keeps the cut in the assembly's file, so it is shown again when the assembly is opened and is used by pictures an agent draws. With nothing cut, the button forgets the kept cut.",
    ),
    (
        "menu:Hide component",
        "Hide the component, or show it again.",
        "Hides the component in the assembly itself, so it stays hidden after saving and Undo brings it back. It is still counted in the bill of materials.",
    ),
    (
        "menu:Isolate (saved)",
        "Show only this component, saved in the file.",
        "Hides every other component in the assembly's file. Choose it again, or Show all components, to give back exactly what was seen before.",
    ),
    (
        "menu:See-through",
        "Make the component see-through, or solid.",
        "Draws the component faint so you can see what is behind and inside it. The choice is saved with the assembly; picking and measuring are not changed.",
    ),
    (
        "menu:Show all components",
        "Show every hidden component again.",
        "Shows every component the assembly keeps hidden and ends an isolation. See-through components stay see-through.",
    ),
    (
        "Patch",
        "Fill a hole with a surface.",
        "Makes a new surface that fills a closed loop of edges you pick, like a lid over an opening. A flat loop gets a flat face; a loop that is not flat gets a smooth surface.",
    ),
    (
        "Stitch",
        "Join surfaces into one, or into a solid.",
        "Sews surfaces together along the edges they share. When they close all round, they become a solid; if a gap is left, it says how many edges are still open.",
    ),
    (
        "Extend Surface",
        "Make a surface bigger past its edges.",
        "Grows a surface by the distance you give past every one of its edges, following its own shape, so it can reach another surface to be trimmed or stitched.",
    ),
    (
        "Trim Surface",
        "Cut a surface with another body.",
        "Cuts a surface where another body or surface crosses it, and keeps the part outside that body or the part inside it.",
    ),
    (
        "Thicken Surface",
        "Turn a surface into a solid with a thickness.",
        "Gives a surface a thickness, so it becomes a solid wall. Choose which side the material goes on.",
    ),
    (
        "Copy Surface",
        "Copy faces as a surface.",
        "Makes a new surface from copies of the faces you pick. The body they came from is not changed.",
    ),
    (
        "Surface Sweep",
        "Sweep an outline along a path as a surface.",
        "Drags the outline of a profile sketch along a path sketch and makes a thin surface, like a tube with no wall thickness and open ends.",
    ),
    (
        "params:Part Family",
        "Make a table of variants of this part.",
        "Opens the table of variants of the part. Each row is a named variant; the columns are sizes, features that are on or off, and the material. Activate a row and the part takes its values; an assembly can place each copy as its own variant.",
    ),
    (
        "params:Assembly Variants",
        "Make variants that leave parts out.",
        "Opens the table of variants of the assembly. Each row is a named variant, each column a component with a tick when it is there. Activate a row to see it; another assembly can place each copy of this one as its own variant.",
    ),
    (
        "Variant",
        "Choose which variant of a part this copy is.",
        "Places this copy of a part or sub-assembly as one variant of its family table, for example the wide one or the one without holes. Only this copy changes; the file stays as it is.",
    ),
    (
        "Bolt",
        "Bolt, washers and nut for a hole, with the right length.",
        "Click a hole in the assembly. The parts it goes through are measured, and a bolt, washers and nut are taken from the catalogue: the size that fits the hole and the shortest standard length. A threaded hole gets a bolt without a nut. The window says later when a plate has changed and the bolt no longer fits.",
    ),
    (
        "bolt:Bolt",
        "The kind of bolt or screw.",
        "Automatic takes a hexagon head bolt with thread to the head, or a socket head cap screw where the head must go down in a counterbore. Choose a kind to use that one. A kind whose head does not fit is refused with the reason.",
    ),
    (
        "bolt:Size",
        "The thread size, M6 for example.",
        "Automatic takes the size whose clearance hole (ISO 273) is nearest to the hole, or the size of the thread in a threaded hole. The list has every size that goes in the hole; one that is small for it is used with a warning.",
    ),
    (
        "bolt:Length",
        "The length of the bolt under its head.",
        "Automatic takes the shortest length that is made and gives enough thread out of the nut, or enough held in a threaded hole. The list has the longer ones that also fit. A length chosen here is kept while it fits.",
    ),
    (
        "bolt:Head washer",
        "The washer under the head.",
        "Automatic puts a plain washer (ISO 7089) under the head where there is room for it, and none in a counterbore that is too narrow. The bolt is made longer by the thickness of the washer.",
    ),
    (
        "bolt:Nut washer",
        "The washer under the nut.",
        "Automatic puts a plain washer (ISO 7089) under the nut where there is room for it. The bolt is made longer by the thickness of the washer.",
    ),
    (
        "bolt:Nut",
        "The kind of nut.",
        "Automatic takes an ordinary hexagon nut (ISO 4032). A thin nut or a locking nut has another height, and the length of the bolt follows it.",
    ),
    (
        "bolt:Thread out of nut",
        "How many pitches of thread stand out of the nut.",
        "The least number of pitches of the thread that must stand out beyond the nut. Left empty it is 2, which is a rule of thumb and not a value from a standard. A larger number can make the bolt one length longer.",
    ),
    (
        "bolt:Thread held",
        "How deep the bolt is held in a threaded hole.",
        "The least length held in the thread, counted in diameters of the bolt. Left empty it goes by the material: 1 in steel, 1.5 in cast iron and brass, 2 in aluminium and plastics. These are rules of thumb, not a strength calculation.",
    ),
    (
        "bolt:Every hole like it",
        "Also bolt the other holes of the same size.",
        "Takes every other hole of the same part that is as wide, as deep and parallel to the one you clicked. Holes that cannot take a bolt are left out, and the window says why. Holes in other places can be added with Ctrl and a click.",
    ),
    (
        "bolt:Head at the other end",
        "Turn the bolt round.",
        "Puts the head where the nut was. Without it the head goes to the end whose edge you clicked, or to the side of the part you clicked. A bolt into a threaded hole has only one way in.",
    ),
    (
        "bolt:Numbers",
        "Every measure used, and how far it is checked.",
        "Lists the hole, the thickness clamped, the washers, the nut and the length, each with where it comes from: the model, or a table of a standard. The word in brackets says how far that table has been checked; unverified means nobody has compared it with the standard yet.",
    ),
    (
        "bolt:Change",
        "Use another bolt, washer or nut here.",
        "Loads this connection in the window, so that you can choose another kind, size, length, washer or nut, or turn it round. The same parts are changed and their constraints are kept. Press OK to keep it.",
    ),
    (
        "bolt:Update",
        "Give it the size and length it needs now.",
        "Measures the hole again and changes the bolt, washers and nut to what the parts need now. The same components stay in the assembly with their constraints. Undo takes it back in one step.",
    ),
    (
        "bolt:Update all",
        "Put every connection that no longer fits right.",
        "Measures the holes again and changes every connection that no longer fits. Those that cannot be put right stay as they are and are named. Undo takes it all back in one step.",
    ),
    (
        "Change Size",
        "Change a bolt, nut or washer to another size.",
        "Swaps a placed standard part from the catalogue for another size of the same kind, for example a bolt M6 for M8, and keeps its constraints. The view shows the new size before you press OK. If a constraint would no longer fit, nothing is changed and the reason is shown.",
    ),
    (
        "Similar Part",
        "Put a similar standard part in its place.",
        "Swaps a placed standard part for another kind of the same family, for example a hex head bolt for a socket head cap screw, keeping its size and its constraints. If a constraint holds a face the new part does not have, nothing is changed and the reason is shown.",
    ),
    (
        "Representations",
        "Design views, positions and levels of detail.",
        "Opens the table of representations of the assembly: design views say which parts are shown and in what colour, positions drive constraints and joints to named values such as Open and Closed, levels of detail draw parts in full, simplified or as a box. The parts list stays the same.",
    ),
    (
        "Simplify",
        "Make one simple body from the assembly.",
        "Fuses the parts into one outer shell with voids and small holes filled, or makes the convex hull or the box around it all. Keep it as a level of detail of this assembly, or save it as a new part file to hand on.",
    ),
    (
        "reps:Design Views",
        "Show the design views.",
        "A design view remembers which components are shown and the colour each is drawn in. Activate one to see the assembly that way.",
    ),
    (
        "reps:Positions",
        "Show the position representations.",
        "A position drives constraints and joints to its own values, for example a lid Open or Closed. Master puts back the values the assembly has.",
    ),
    (
        "reps:Levels of Detail",
        "Show the levels of detail.",
        "A level of detail draws each component in full, simplified with its small holes filled, or as its box, so a large assembly is quicker to look at. Measurements and the parts list use the real parts.",
    ),
    (
        "reps:Choose",
        "Show what this representation holds.",
        "Lists the entries of this representation under the table, where you can change them. Master is the assembly itself and has no entries.",
    ),
    (
        "reps:Activate",
        "Make this one active.",
        "Applies this representation to the assembly now. Only one of each kind is active at a time; Master is the assembly as you edit it.",
    ),
    (
        "reps:Delete",
        "Delete this representation.",
        "Takes it out of the assembly. If it is the active one, Master is made active first, so what it changed is put back.",
    ),
    (
        "reps:Name",
        "The name of a new representation.",
        "Type a name such as Inside, Open or Light, then press New. It is made as a copy of what you see now and made active.",
    ),
    (
        "reps:New",
        "Make a new representation.",
        "Makes a representation of the kind shown, with the name typed, and makes it active. Change its entries under the table.",
    ),
    (
        "reps:Shown",
        "Show this component in the view.",
        "Untick it to hide the component in this design view. A hidden component is still in the parts list and still holds its constraints.",
    ),
    (
        "reps:Colour",
        "The colour of this component.",
        "Type a colour as #rrggbb or a name from the appearance library and press Enter. Leave it empty for the part's own colour.",
    ),
    (
        "reps:Value",
        "The value it is driven to here.",
        "The offset of the constraint, or the turn or slide of the joint, in this position. Type a number or an expression and press Enter.",
    ),
    (
        "reps:Level",
        "How this component is drawn.",
        "Full draws the part as it is. Simplified fills its small round holes. Box draws only the box around it.",
    ),
    (
        "reps:Hole limit",
        "The largest hole a simplified part has filled.",
        "Round holes up to this diameter in millimetres are filled when a component is drawn simplified. Press Enter to use it.",
    ),
    (
        "reps:Close",
        "Close the window.",
        "Closes the Representations window. What you changed has been done already, and Undo takes it back step by step.",
    ),
    (
        "field:assembly:simplify.mode",
        "How the simple body is made.",
        "Outer shell fuses the parts and fills voids and small holes. Convex hull is the smallest convex body round it all. Bounding box is the box around it all.",
    ),
    (
        "field:assembly:simplify.hole_limit",
        "The largest round hole that is filled.",
        "Round holes up to this diameter in millimetres are closed in the outer shell. Type 0 to keep every hole.",
    ),
    (
        "field:assembly:simplify.path",
        "A part file to save it in, or blank.",
        "Type a file name to save the simple body as a new part. Leave it blank to keep it in this assembly as the level of detail Simplified model.",
    ),
    (
        "Path",
        "Make a point follow an edge.",
        "Holds a point of one part (a vertex, the centre of a circle, or an axis) on an edge of another, at a place from 0 at its start to 1 at its end. Drive the place from 0 to 1 with Drive to carry the part along the edge.",
    ),
    (
        "Cam",
        "Make a follower ride on a cam.",
        "Holds a follower (a roller's axis, a circle or a tip) on the edge round a flat cam, the roller's radius away from it. As the cam turns, the follower is pushed along whatever guides it.",
    ),
    (
        "field:constraint:path.a",
        "The edge to follow.",
        "Select an edge of a component in the view, a line, an arc, a circle or any curve, then use it. The point stays on this edge.",
    ),
    (
        "field:constraint:path.b",
        "What follows the edge.",
        "Select a vertex, a circular edge (its centre follows) or a round face or straight edge (its axis passes through the place) of the part that moves, then use it.",
    ),
    (
        "field:constraint:path.offset",
        "How far along the edge, from 0 to 1.",
        "0 is the start of the edge and 1 its end, measured along its length; 0.5 is half way. A number or an expression.",
    ),
    (
        "field:constraint:cam.a",
        "The edge round the cam.",
        "Select the edge round the flat cam, a circle or any closed curve in a plane square to the axis the cam turns about, then use it.",
    ),
    (
        "field:constraint:cam.b",
        "The follower.",
        "Select the round face of the roller (its axis), its circular edge, or the tip of the follower, then use it. Guide the follower with other constraints so it can only slide.",
    ),
    (
        "field:constraint:cam.offset",
        "The radius of the roller in mm.",
        "The follower's axis is held this far from the cam's edge, in the cam's plane. Use 0 for a knife edge or a point follower.",
    ),
    (
        "field:component:resize_standard.component",
        "The standard part to change.",
        "Choose a bolt, screw, nut, washer, pin or other part that was made by the catalogue. Other parts have no sizes to change to.",
    ),
    (
        "field:component:resize_standard.size",
        "The new size.",
        "The sizes this kind of part is made in, from the tables of its standard. The view shows the part in the size you choose.",
    ),
    (
        "field:component:resize_standard.length",
        "The new length, or blank.",
        "For a bolt, screw, pin or key. Leave it blank to keep the length it has, or the nearest length the new size is made in.",
    ),
    (
        "field:component:similar_standard.component",
        "The standard part to replace.",
        "Choose a part that was made by the catalogue, for example a hex head bolt.",
    ),
    (
        "field:component:similar_standard.kind",
        "The kind of part to put in its place.",
        "Only kinds that can take its place are listed: bolts and screws for a bolt or screw, nuts for a nut, washers for a washer.",
    ),
    (
        "field:component:similar_standard.size",
        "The size, or blank to keep it.",
        "The sizes the chosen kind is made in. Leave it blank to keep the size the part has now.",
    ),
    (
        "field:component:similar_standard.length",
        "The length, or blank.",
        "Leave it blank to keep the length it has, or the nearest length the new kind is made in.",
    ),
    (
        "family:Add row",
        "Add a variant.",
        "Adds a row to the table, a new variant that starts with the part's present values. Give it a name and change the numbers.",
    ),
    (
        "family:Remove row",
        "Remove this variant.",
        "Takes this row out of the table. The part itself keeps the values it has until you activate another row.",
    ),
    (
        "family:Remove column",
        "Remove this parameter from the table.",
        "Takes this column out of the table, so the variants no longer set this parameter. The parameter stays in the part.",
    ),
    (
        "family:Remove feature",
        "Stop turning this on and off.",
        "Takes this column of ticks out of the table, so the variants no longer turn it on or off. The feature or component stays as it is now.",
    ),
    (
        "family:Remove material",
        "Let every variant keep the part's material.",
        "Takes the material column out of the table. The part keeps the material it has now, whichever variant is active.",
    ),
    (
        "family:Add column",
        "Add a parameter the variants differ in.",
        "Choose a parameter of the part. It becomes a column where each variant has its own number or expression, and starts with the value the part has now.",
    ),
    (
        "family:Add feature",
        "Let variants turn a feature on and off.",
        "Choose a feature of the part, for example a hole. It becomes a column with a tick for each variant: ticked, the variant has it; not ticked, it is built without it. A feature that is built on it must be off too.",
    ),
    (
        "family:Add component",
        "Let variants leave a component out.",
        "Choose a component of the assembly. It becomes a column with a tick for each variant: ticked, the component is there; not ticked, it is left out of the picture, the parts list and the mass.",
    ),
    (
        "family:Add material",
        "Give each variant its own material.",
        "Adds a column with the material of each variant, starting with the one the part has now. The mass and the parts list follow the material of the variant.",
    ),
    (
        "family:On",
        "Ticked: this variant has it.",
        "Ticked, the feature or component is in this variant. Not ticked, the variant is built without it. Nothing is deleted: activate another variant and it is back.",
    ),
    (
        "family:Material",
        "What this variant is made of.",
        "Choose from the library of materials. The density of the material gives the mass of this variant, and the parts list shows its name.",
    ),
    (
        "family:Activate",
        "Make this variant the active one.",
        "Writes this row into the part or assembly at once: its sizes, what is on and off, and its material. The table is kept as it is shown.",
    ),
    (
        "Pattern",
        "Repeat a part in a row, a grid or a circle.",
        "Makes copies of one part, spaced along a line, across a grid, or round an axis, for example six bolts round a flange. The copies follow the pattern: change the count or the spacing in the Patterns list and they are made or taken away for you.",
    ),
    (
        "Copy",
        "Copy a part and move the copy.",
        "Makes one or more plain copies of a part, each shifted by the distance you give from the one before. Unlike a pattern, plain copies are ordinary parts that you can move and remove one by one.",
    ),
    (
        "Mirror Parts",
        "Make a mirror image of parts.",
        "Tick the parts and choose a flat plane to mirror them in. You get a left-hand and right-hand pair, like two doors. A mirror image is not the same part turned round.",
    ),
    (
        "Replace",
        "Swap a part for another file.",
        "Puts a different part file in the place of one in the assembly. The constraints stay where the new part has the same faces. A constraint that has lost its face is left out and listed in the window, so you can pick the face again.",
    ),
    (
        "Replace All",
        "Swap one file everywhere it is used.",
        "Every part in the assembly that comes from the first file is swapped for the second file. Use it when you have made a better version of a part and want it in all places at once.",
    ),
    (
        "Joint",
        "Let one part turn or slide on another.",
        "Joins two parts so that they can move in one way only: turn like a hinge, slide like a drawer, or turn every way like a ball. Pick the faces or edges that touch, then move the joint with its slider in the list.",
    ),
    (
        "assembly:Edit pattern",
        "Change the count or the spacing.",
        "Shows the numbers of this pattern. Change them and press Apply: copies are added or taken away to match.",
    ),
    (
        "assembly:Apply pattern",
        "Use the new numbers.",
        "Gives the pattern the counts and spacings you typed. The copies are placed again at once.",
    ),
    (
        "assembly:Remove pattern",
        "Take the pattern away.",
        "Removes the pattern and all the copies it made. The part it was made from stays where it is.",
    ),
    (
        "assembly:Add pair",
        "Add another pair of faces.",
        "A slider needs a second pair of flat faces to stop it turning, and a fixed joint needs enough pairs to hold everything. Add the pair here and pick its two faces the same way.",
    ),
    (
        "assembly:New joint",
        "Make a joint between two parts.",
        "Opens the window where you choose the kind of joint and click the two faces or edges that it holds. A hinge is made from the round faces of a pin and its hole.",
    ),
    (
        "assembly:Remove joint",
        "Take the joint away.",
        "Removes the joint and the constraints it made. The parts stay where they are, but nothing holds them together any more.",
    ),
    (
        "Drag",
        "Pull a part with the mouse.",
        "Turn this on, then press on a part that is not grounded and pull it. It stops where it would run into another part. Parts that are held by constraints jump back where the constraints put them. Press Escape to turn it off.",
    ),
    (
        "Interference",
        "Find parts that collide.",
        "Checks whether any parts in the assembly overlap each other. Parts cannot really be in the same place, so an overlap shows a mistake in the design. A screw in its nut or tapped hole is no mistake: it is listed apart, with the thread named.",
    ),
    (
        "Bill of Materials",
        "List the parts you need.",
        "Makes a list of every part in the assembly and how many of each, so you know what to buy or make.",
    ),
    // ---- inspect
    (
        "Measure",
        "Measure corners, edges and faces.",
        "Click a corner, an edge or a face and the Measure window shows its length, radius or area. Click a second one to add the distance and the angle between them, also between two parts. Turn on Add up for a loop of edges or a set of faces. Values are in the document's units; Escape stops.",
    ),
    (
        "measure:Copy",
        "Copy this value.",
        "Puts the value, with its unit, on the clipboard, so you can paste it into a dimension, a parameter or a note.",
    ),
    (
        "measure:Units",
        "The unit lengths are shown in.",
        "Millimetres, centimetres, metres, inches or feet, kept in the document. It changes only how lengths and areas are written in the Measure window and on the label in the view; the model and the sizes of its features stay as they are.",
    ),
    (
        "measure:Angles",
        "The unit angles are shown in.",
        "Degrees, radians or gradians (400 to a full turn), kept in the document. It changes only how angles are written in the Measure window and on the label in the view; the model stays as it is.",
    ),
    (
        "measure:Sum",
        "Add up many picks.",
        "Every click adds a pick instead of starting again after two. Edges give their total length and say whether they join end to end and close into a loop (a gap of 0 means they do). Faces give their total area. Corners give the length of the path through them in the order you clicked.",
    ),
    (
        "measure:CopyAll",
        "Copy every value.",
        "Puts all the values of the window on the clipboard, one per line with its name and unit, so you can paste them into a note or a spreadsheet.",
    ),
    (
        "measure:Default",
        "Use these units for new documents.",
        "Makes the length and angle units chosen above the ones every new document starts with, and keeps them for the next time the program starts. Documents already open and files you open keep their own.",
    ),
    (
        "measure:Clear",
        "Forget the picks and start again.",
        "Takes away what you have picked so far, so the next click starts a new measurement. The tool stays on.",
    ),
    (
        "Section Analysis",
        "Cut the model open to look inside.",
        "Slices the model with a plane so you can see inside it. You choose the direction of the cut and where it goes. Nothing is changed in the part itself; it is only a way of looking.",
    ),
    (
        "Draft Analysis",
        "Colour faces by their draft angle.",
        "Shows which faces lean enough for a moulded or cast part to come out of its mould. Pick the pull direction and the angle you need. Faces below it turn red. Nothing in the part is changed.",
    ),
    (
        "Curvature",
        "Colour faces by how much they curve.",
        "Paints the part by Gaussian or mean curvature or by radius, or with zebra stripes that show how smoothly faces meet. Nothing in the part is changed.",
    ),
    (
        "Min Radius",
        "Find the sharpest rounded place.",
        "Finds the smallest radius on the part, convex or concave, marks where it is and lists the faces below a size you choose. Flat faces have no radius. Nothing in the part is changed.",
    ),
    (
        "Wall Thickness",
        "Measure how thick the walls are.",
        "Shoots rays inward from the surface and paints the part by the distance to the wall across. Thin walls turn red. It is a sampling check, so a very small thin spot can be missed. Nothing in the part is changed.",
    ),
    (
        "inspect:Pull direction",
        "The way the part comes out of the mould.",
        "Choose the direction the mould opens. A wall that runs along it has no draft. Faces that look along the pull have the most draft, and faces that look against it are undercuts.",
    ),
    (
        "inspect:Use selected face",
        "Pull along the selected face's normal.",
        "Uses the direction the selected face looks, straight out of that face, as the pull direction. Select a face in the 3D view first.",
    ),
    (
        "inspect:Pull both ways",
        "The mould opens both ways.",
        "For a mould in two halves. Each face is judged against the nearer of the pull and its opposite, so no face counts as an undercut.",
    ),
    (
        "inspect:Required draft",
        "The least draft a face must have.",
        "Faces with less draft than this turn red and are listed. Moulded plastic usually needs 1 to 3 degrees; textured faces need more.",
    ),
    (
        "inspect:Upper limit",
        "Draft above this turns blue.",
        "The top of the green band. Faces with more draft than this are painted blue. Leave it at 90 to see only red and green.",
    ),
    (
        "inspect:Curvature mode",
        "What the colours show.",
        "Gaussian and mean curvature, the sharpest radius, or zebra stripes. Convex places are red and concave places are blue. Flat places are green.",
    ),
    (
        "inspect:Stripes",
        "How many zebra stripes there are.",
        "More stripes show smaller waves in a surface. The stripes follow the view, so turn the model to see how they flow across the faces.",
    ),
    (
        "inspect:Stripe direction",
        "Which way the zebra stripes run.",
        "Chooses the direction of the stripes in the imagined room that the surface reflects. Try another direction if the stripes hide a flaw.",
    ),
    (
        "inspect:List radii below",
        "List faces with a radius under this.",
        "Faces that have a rounded place sharper than this size are listed in the window. Zero turns the list off.",
    ),
    (
        "inspect:Minimum wall",
        "The thinnest wall you accept.",
        "Faces thinner than this turn red and are listed with their area. Zero turns the list off. Press Run to measure again.",
    ),
    (
        "inspect:Show colours",
        "Show or hide the colours on the part.",
        "Turns the painting over the model on or off. The numbers in the window stay.",
    ),
    (
        "inspect:Run",
        "Measure the walls again.",
        "Casts the rays again with the settings now in the window. Large parts can take a few seconds. The work runs in the background, so the window stays usable.",
    ),
    (
        "Mass Properties",
        "Show mass, centre of mass and inertia.",
        "Opens a window with the weight, volume, area, centre of mass and inertia of the part or assembly, each part weighed by its own material. It says so when a part has no material.",
    ),
    (
        "mass:Copy",
        "Copy all of it as text.",
        "Puts the whole list of figures in the clipboard as plain text, so you can paste it into a mail or a document.",
    ),
    (
        "mass:Close",
        "Close this window.",
        "Closes the Mass Properties window. Nothing in the model changes.",
    ),
    (
        "mass:Selected",
        "Weigh only what is selected.",
        "Shows the figures for the components you have selected in the view or the list, not for the whole assembly.",
    ),
    (
        "Material",
        "Choose what the part is made of.",
        "Pick a material such as steel or aluminium. It decides how heavy the part is and gives it a matching colour.",
    ),
    (
        "Appearance",
        "Choose how the part looks.",
        "Opens a window with finishes such as brushed steel, oak or glass, your own colours and images. Put them on the whole part, one body or one face. This only changes how it looks, not how heavy it is.",
    ),
    (
        "appearance:Apply",
        "Put this finish on.",
        "Gives the whole part, the selected body or the selected face this finish, with its colour, gloss and how see-through it is. Undo takes it off again.",
    ),
    (
        "appearance:Apply texture",
        "Lay this image on the surface.",
        "Puts the image on the chosen place, repeated like tiles. Change the tile size, the turn and the offset below to make it sit right.",
    ),
    (
        "appearance:Import image",
        "Bring in a picture as a texture.",
        "Choose a PNG or JPEG file of at most 8 MB. It is kept inside the part, under the name of the file, so it goes with the part when you share it.",
    ),
    (
        "appearance:Remove look",
        "Take the finish away from here.",
        "Takes the finish, colour or image off the chosen place, so it looks like what is under it again: the body for a face, the part for a body.",
    ),
    (
        "appearance:Use colour",
        "Use the colour typed in the box.",
        "Type a colour as # and six hex digits, like #336699, and press this to give it to the chosen place. The rest of the finish stays.",
    ),
    (
        "appearance:Pick colour",
        "Pick a colour from a palette.",
        "Opens a colour picker. The colour you pick is given to the chosen place as you go, on top of its finish.",
    ),
    // ---- manage
    (
        "Parameters",
        "Named numbers for your design.",
        "A parameter is a number with a name, like width = 40. Use the name in your sketches and features, and when you change the number, the whole part updates.",
    ),
    (
        "Rules",
        "Rules that check or build the design.",
        "Rules are small programs saved with a document. They can check that the design is correct or fill in values for you. They only run if you allow them.",
    ),
    (
        "Scripts",
        "Run a script.",
        "Scripts are short programs that do a job for you, such as building many similar parts from a list of sizes.",
    ),
    (
        "Base View",
        "Place the first view on a drawing.",
        "Puts a view of your part on the drawing sheet, for example from the front. Other views are made from this one.",
    ),
    (
        "Projected",
        "Add a view that lines up with another.",
        "Adds a view that is seen from another side of the part, placed so that it lines up with the view it came from, as in a normal workshop drawing.",
    ),
    (
        "Section View",
        "Show a cut through the part.",
        "Adds a view where the part is cut open along a line you draw, so the inside shows on the drawing.",
    ),
    (
        "Detail View",
        "Zoom in on a small area.",
        "Adds a magnified view of a small part of the drawing, so small details can be read clearly.",
    ),
    (
        "Auxiliary View",
        "Look at a sloped face straight on.",
        "Adds a view from a direction that is square to a sloped face, so you can see its true size and shape.",
    ),
    (
        "Dimension",
        "Add a measurement to the drawing.",
        "Puts a measurement on the drawing, such as the length of an edge, so that the person making the part knows the size.",
    ),
    (
        "Angular",
        "Add an angle measurement.",
        "Puts an angle on the drawing, measured between two lines.",
    ),
    (
        "Radius",
        "Add a radius measurement.",
        "Puts the radius of a round corner or hole on the drawing. The radius is the distance from the centre to the edge.",
    ),
    (
        "Diameter",
        "Add a diameter measurement.",
        "Puts the width of a hole or a round shape on the drawing, measured straight across through the centre.",
    ),
    (
        "Note",
        "Add a text note.",
        "Places a piece of text on the drawing, for example a material, a finish or a warning.",
    ),
    (
        "Balloon",
        "Number a part on the drawing.",
        "Adds a numbered circle with a pointer to a part, matching the number in the parts list.",
    ),
    (
        "Parts List",
        "Add a table of parts.",
        "Adds a table to the drawing that lists each part, its number and how many are needed.",
    ),
    (
        "Centre Mark",
        "Mark the middle of a hole.",
        "Click the edge or the middle of a circle in a view to put a small cross at its centre. The arms reach a little past the edge of the circle.",
    ),
    (
        "Auto Centre Marks",
        "Mark every hole in a view.",
        "Puts a centre mark on every complete circle of the view picked in the list, or the first view. A circle that already has a mark is left alone, so pressing it twice adds nothing.",
    ),
    (
        "Centre Line",
        "Draw the middle line of a slot.",
        "Click one point on each of two parallel lines in a view. A dashed line is drawn midway between them, along the stretch where they overlap, and reaches a little past each end.",
    ),
    (
        "Hole Note",
        "Say what a hole is.",
        "Click the edge of a hole, then click where the note should sit. It reads the diameter and THRU, or the depth, or the thread when the part has a tapped hole there. Choose the style in the panel.",
    ),
    (
        "Chamfer Dimension",
        "Give the size of a chamfer.",
        "Click the two ends of the sloping edge of a chamfer in a view. The note reads the two legs, or one number times 45 degrees when both legs are equal.",
    ),
    (
        "Baseline",
        "Dimension from one starting point.",
        "Click the origin, then each point to measure, then press Enter. Every dimension starts at the origin and the lines are stacked with room between them. Choose the direction and the spacing in the panel.",
    ),
    (
        "Chain",
        "Dimension from point to point.",
        "Click the origin, then each point in turn, then press Enter. Each dimension runs from one point to the next, all on one row. Choose the direction and the distance of the row in the panel.",
    ),
    (
        "Ordinate",
        "Give each point its distance from a start.",
        "Click the origin, then each point, then press Enter. Every point gets a leader out to a row or a column beside the part, with its distance from the origin written on it.",
    ),
    (
        "Hole Table",
        "List the holes in a table.",
        "Click where the table goes on the sheet. It lists every complete circle of the view with a tag, its position from the corner, its diameter and how many there are. The tags are written beside the holes.",
    ),
    (
        "Revision Table",
        "Add a table of changes.",
        "Opens a small window where you write one row for each change: the revision letter, what changed, the date and who made it. The table goes in the corner of the sheet.",
    ),
    (
        "Custom Table",
        "Add a table you write yourself.",
        "Opens a window with a grid of boxes. Write the headings and the cells, and add rows or columns as you need them. The table goes in the corner of the sheet.",
    ),
    (
        "Leader Note",
        "Write a note on a leader with formatted text.",
        "Click the point the leader points at, then any bends, then where the text goes, and press Enter. A window takes the words with bold, italic, underline, sizes, powers, fractions and signs, and how the leader ends.",
    ),
    (
        "Import Table",
        "Make a table from CSV text or a file.",
        "Opens a window where you paste comma-separated text or name a CSV file. Each line becomes a row and the first line can be the headings. The table goes in the corner of the sheet with its columns as wide as their words.",
    ),
    (
        "Edit Table",
        "Change the cells and size of a table.",
        "Opens a window on a table that is on the sheet. Change its words, add or remove rows and columns, set the column widths and heights, or replace it all from CSV text. Each change is one undo step.",
    ),
    (
        "tableedit:Table",
        "Choose which table to change.",
        "The tables of the sheet in front, by kind and number.",
    ),
    (
        "tableedit:Cell",
        "Type the words of this cell.",
        "The words are put on the sheet when you leave the box or press Enter. A heading cell names its column.",
    ),
    (
        "tableedit:Width",
        "Set how wide this column is.",
        "The width of the column in millimetres. It is put on the sheet when you leave the box.",
    ),
    (
        "tableedit:Add row",
        "Add an empty row at the end.",
        "A new row with empty cells goes under the last one.",
    ),
    (
        "tableedit:Remove row",
        "Take this row away.",
        "The row and its words leave the table. Undo brings it back.",
    ),
    (
        "tableedit:Add column",
        "Add an empty column at the right.",
        "A new column with empty cells. Its width fits its heading.",
    ),
    (
        "tableedit:Remove column",
        "Take this column away.",
        "The column and its cells leave the table. A table keeps at least one column.",
    ),
    (
        "tableedit:Heading row",
        "Show the column names as a row.",
        "When off the column names are not drawn, but they are kept.",
    ),
    (
        "tableedit:Row height",
        "Set how tall each row is.",
        "The height of a row in millimetres, the same for all rows.",
    ),
    (
        "tableedit:Text height",
        "Set the height of the letters.",
        "The height of a capital in the cells, in millimetres.",
    ),
    (
        "tableedit:Fit widths",
        "Make each column fit its words.",
        "Sets every column as wide as its longest cell at the present text height.",
    ),
    (
        "tableedit:Title",
        "Change the title row of the table.",
        "A row across the top that holds this text. Leave it blank for no title.",
    ),
    (
        "tableedit:CSV text",
        "Paste CSV text to replace the table.",
        "Each line is a row and commas, semicolons or tabs separate the cells. The first line is the headings when the heading row is on.",
    ),
    (
        "tableedit:File",
        "Or name a CSV file in the project.",
        "A path to a file of comma-separated text, used instead of pasted text.",
    ),
    (
        "tableedit:Replace",
        "Replace headings and rows from CSV.",
        "The table keeps its place, title and heights. Its column widths are fitted to the new words.",
    ),
    (
        "tableedit:Close",
        "Close the window.",
        "Closes the window. The changes made so far stay on the sheet, and each one can be undone one by one.",
    ),
    (
        "notes:Bold",
        "Make the selected words bold.",
        "Puts bold tags round the words you have selected in the box. With nothing selected it puts in a pair of tags and leaves the cursor between them.",
    ),
    (
        "notes:Italic",
        "Lean the selected words.",
        "Puts italic tags round the words you have selected. The letters lean to the right on the sheet and in the files.",
    ),
    (
        "notes:Underline",
        "Underline the selected words.",
        "Puts underline tags round the words you have selected. The line is drawn a little under the letters.",
    ),
    (
        "notes:Larger text",
        "Set the selected words in another size.",
        "Puts a size tag round the selected words. The number in the tag is the height of a capital in millimetres, and you can change it by hand.",
    ),
    (
        "notes:Superscript",
        "Raise the selected words.",
        "Puts raise tags round the selected words, for powers and tolerances. They are set smaller and higher than the line.",
    ),
    (
        "notes:Subscript",
        "Lower the selected words.",
        "Puts lower tags round the selected words, as in the 2 of H2O. They are set smaller and lower than the line.",
    ),
    (
        "notes:Fraction",
        "Stack a fraction.",
        "Puts fraction tags round the selected words. Write the top, a slash and the bottom, as in 1/2, and it is drawn with the top over a bar over the bottom.",
    ),
    (
        "notes:Diameter sign",
        "Write a diameter sign.",
        "Puts the code for the diameter sign into the words, after the selection. It is drawn as the sign on the sheet.",
    ),
    (
        "notes:Degree sign",
        "Write a degree sign.",
        "Puts the code for the degree sign into the words, after the selection. It is drawn as the sign on the sheet.",
    ),
    (
        "notes:Plus-minus sign",
        "Write a plus-minus sign.",
        "Puts the code for the plus-minus sign into the words, after the selection. It is drawn as the sign on the sheet.",
    ),
    (
        "notes:Words",
        "Write the words of the note.",
        "Type the text. Tags in angle brackets give the format, a backslash and n starts a new line, and a name in curly brackets is a field filled in from the properties.",
    ),
    (
        "notes:Field",
        "Put in a value from the properties.",
        "Choose a field such as the title, the scale or the material. It is written in curly brackets and replaced by its value each time the sheet is drawn, so the note follows the drawing.",
    ),
    (
        "notes:Leader end",
        "Choose what the leader ends in.",
        "An arrow, a filled dot or nothing at the tip of the leader. The clicks between the first and the last make bends in the line.",
    ),
    (
        "notes:Text height",
        "Set the height of the letters.",
        "The height of a capital in millimetres. Leave it blank to use the height of the text style of the drawing.",
    ),
    (
        "table:Title",
        "Give the table a title row.",
        "A row across the top of the table that holds this text. Leave it blank for no title.",
    ),
    (
        "table:CSV text",
        "Paste the comma-separated text.",
        "Each line is a row and commas, semicolons or tabs separate the cells. Quote a cell to put a comma or a line break inside it.",
    ),
    (
        "table:File",
        "Read the text from a file.",
        "Give the name of a CSV file in the project folder. Use this or the pasted text, not both.",
    ),
    (
        "table:Header row",
        "Use the first row as the headings.",
        "With it on the first line gives the column names and is drawn as a heading row. With it off the columns are called Column 1, Column 2 and so on and no heading is shown.",
    ),
    (
        "table:Row height",
        "Set the height of each row.",
        "The height of every row in millimetres. Leave it blank for 7 millimetres.",
    ),
    (
        "table:Text height",
        "Set the height of the letters.",
        "The height of a capital in the cells, in millimetres. Leave it blank for 3 millimetres.",
    ),
    (
        "drawing:Finish",
        "Make the dimensions now.",
        "Uses the points you have clicked so far. The first click is the origin and the others are the points to measure. Pressing Enter on the sheet does the same.",
    ),
    (
        "drawing:Apply tolerance",
        "Put the tolerance on the dimension.",
        "Sets the kind of tolerance, the plus and minus numbers and the fit on the dimension picked in the list. Choose None and leave the fit empty to take them off.",
    ),
    (
        "drawing:Tolerance kind",
        "Choose how the tolerance is written.",
        "Symmetric, limits or deviation use the plus and minus boxes. From fit works out the deviations from the fit class (such as H7) and the size, as in ISO 286. From fit (limits) writes the two limit sizes instead.",
    ),
    (
        "drawing:Fit",
        "Write the fit class.",
        "A letter and a grade such as H7 for a hole or g6 for a shaft. It is written after the value. With From fit chosen, the tolerance numbers are worked out from it and from the size of the dimension.",
    ),
    (
        "drawing:Update the views",
        "Draw the views again from the model.",
        "The part or assembly changed after the views were drawn. This draws every view that is out of date again, so the sheet shows the model as it is now.",
    ),
    (
        "drawing:Tie again",
        "Tie this note to the model again.",
        "What the note was made on is gone from the model, or was never known. Press this and click what the note is about on its view: the circle, the chamfer, or the points it measures between. It then reads its value from there and follows the model again.",
    ),
    (
        "drawing:Keep as it stands",
        "Say that it is right as it stands.",
        "Takes the warning off and leaves the note, line or table where it is, with the words it has. It is then not tied to the model, so it is marked again the next time the model changes.",
    ),
    (
        "drawing:Stop the tool",
        "Stop placing with this tool.",
        "Ends the tool you are using on the sheet and forgets the clicks it has so far. Pressing Escape does the same.",
    ),
    (
        "drawing:Add a sheet",
        "Add a new sheet to the drawing.",
        "Adds an empty sheet after the others, with its own frame and title block. Remove it again with the cross beside it in the list.",
    ),
    (
        "drawing:Standard views",
        "Place the main view and the views beside it.",
        "Opens a window where you choose the part or assembly and the side the main view looks from. The views beside it are put on the sheet lined up with it.",
    ),
    (
        "drawing:Move table",
        "Pick a table up to move it.",
        "Press this, then drag anywhere on the sheet to carry the table with the mouse. You can also drag a table directly by pressing on it.",
    ),
    (
        "drawing:Remove table",
        "Take the table off the sheet.",
        "Removes the table from the sheet. The tags a hole table wrote beside the holes go with it. Undo brings it back.",
    ),
    (
        "drawing:Add row",
        "Add a row to the table.",
        "Adds an empty row at the bottom of the table you are writing, ready for its cells.",
    ),
    (
        "drawing:Remove row",
        "Take this row away.",
        "Removes this row and what is written in it from the table you are writing.",
    ),
    (
        "drawing:Add column",
        "Add a column to the table.",
        "Adds a column on the right of the table you are writing, with a heading to rename and an empty cell in each row.",
    ),
    (
        "drawing:Remove column",
        "Take this column away.",
        "Removes this column, its heading and the cells under it from the table you are writing.",
    ),
    (
        "Sheet",
        "Set up a cutting sheet.",
        "Defines the flat sheet of material, such as a metal plate, that your flat parts will be cut from.",
    ),
    (
        "Tool",
        "Choose the cutting tool.",
        "Picks the cutter used on the machine and its size. The size decides how wide the cut is.",
    ),
    (
        "Nest",
        "Fit flat parts onto a sheet.",
        "Arranges flat parts on the sheet so that they use as little material as possible.",
    ),
    (
        "Toolpath",
        "Plan the cutter's route.",
        "Works out the path the cutter follows to cut out each part, and shows it so you can check it.",
    ),
    (
        "G-code",
        "Make the machine's instructions.",
        "Opens a dialog that turns the sheet's cuts into G-code, the instructions a cutting machine follows: the same cuts as the DXF, holes first, down through the sheet. Pick the controller, the material and the file, and check it in a simulator first.",
    ),
    // ---- view
    (
        "Fit",
        "Show everything.",
        "Zooms the view so the whole model fits in the window.",
    ),
    (
        "Front",
        "Look from the front.",
        "Turns the view so you look at the model straight from the front.",
    ),
    (
        "Top",
        "Look from above.",
        "Turns the view so you look at the model straight from above.",
    ),
    (
        "Right",
        "Look from the right.",
        "Turns the view so you look at the model straight from the right-hand side.",
    ),
    (
        "Iso",
        "Look from a corner.",
        "Turns the view to look at the model from a corner, so you can see the front, the top and the side at once.",
    ),
    (
        "Show edges",
        "Show or hide the lines on the edges.",
        "Turns the thin dark lines along the edges of the model on or off. With them on, the shape is easier to read.",
    ),
    (
        "view:Wireframe",
        "Show the triangles: shaded, shaded with wire, wire only (Z).",
        "Each press goes to the next look: the surface as usual, the surface with the triangle edges drawn over it, then only the edges over dark faces. It works while you sculpt and on solid bodies too, and does not change where the brush or a click lands.",
    ),
    (
        "Dark theme",
        "Use dark colours.",
        "Changes the program to dark colours, which can be easier on the eyes in a dim room.",
    ),
    (
        "Light theme",
        "Use light colours.",
        "Changes the program to light colours, which can be easier to read in a bright room.",
    ),
    (
        "Section",
        "Cut the model open to look inside.",
        "Slices the model with a plane so you can see inside it. You choose the direction and the place of the cut. The part itself is not changed.",
    ),
    (
        "Bigger",
        "Make the program bigger.",
        "Makes the buttons and text of the whole program larger, which helps on a large or high-resolution screen.",
    ),
    (
        "Smaller",
        "Make the program smaller.",
        "Makes the buttons and text of the whole program smaller, so more fits on the screen.",
    ),
    (
        "Reset size",
        "Back to the normal size.",
        "Puts the size of the buttons and text back to normal.",
    ),
    (
        "Properties panel",
        "Show or hide the properties.",
        "Shows or hides the panel on the side that lists the details of what you have selected, such as its size and material.",
    ),
    (
        "Agent panel",
        "Show or hide the agent panel.",
        "Shows or hides the panel that shows what an AI assistant connected to this program is doing, and lets you allow or stop its work.",
    ),
    (
        "SpaceMouse",
        "Settings for the 3D mouse.",
        "Opens a window where you can see what a 3D mouse (a SpaceMouse) is doing and adjust how it moves the view.",
    ),
    (
        "Edition",
        "Choose basic or full tools.",
        "Switches between the basic edition, with the everyday tools, and the full edition, which also shows the specialist tools.",
    ),
    (
        "Undo",
        "Take back the last change.",
        "Reverses the last thing that was done, whether you or an AI assistant did it. You can press it again to go further back.",
    ),
    (
        "Redo",
        "Do the change again.",
        "Brings back the change you just undid. Use it if you went back one step too far.",
    ),
    (
        "Orthographic",
        "Switch between flat and perspective view.",
        "Switches the view between perspective, where far things look smaller as in a photo, and orthographic, where parallel lines stay parallel as in a technical drawing.",
    ),
    (
        "Grid",
        "Turn grid snapping on or off.",
        "While you draw a sketch, points jump to the nearest grid line when snapping is on, which makes it easy to draw neat sizes.",
    ),
    (
        "Bigger interface",
        "Make the program bigger.",
        "Makes the buttons and text of the whole program larger.",
    ),
    (
        "Smaller interface",
        "Make the program smaller.",
        "Makes the buttons and text of the whole program smaller.",
    ),
    (
        "What is this?",
        "Click a control to learn what it does.",
        "Turns on the help mode: the pointer becomes a question mark, and a click on any button or field shows its long explanation instead of pressing it. Press Esc, this button or Shift+F1 to leave the mode.",
    ),
    // ---- the sketch
    (
        "sketch:Driving dimension",
        "Ticked: the number moves the drawing.",
        "Ticked, the dimension drives: its number or formula decides the size. Unticked, it is a reference dimension: shown in brackets, it only reports what is drawn. A formula is kept and comes back when you tick it again.",
    ),
    (
        "sketch:Select",
        "Pick and move things.",
        "Click a point or a line to pick it. Drag a point to move it. Hold Shift to pick several, then use a constraint button to relate them.",
    ),
    (
        "sketch:Line",
        "Draw a straight line.",
        "Click where the line starts and click where it ends. If you click on a point that is already there, the new line is joined to it.",
    ),
    (
        "sketch:Polyline",
        "Draw connected lines.",
        "Click a series of points to draw lines joined end to end. Press Enter to finish, or click the first point again to close the shape.",
    ),
    (
        "sketch:Rectangle",
        "Draw a rectangle.",
        "Click one corner and then the opposite corner. The sides are kept straight and square to each other.",
    ),
    (
        "sketch:Centre rectangle",
        "Draw a rectangle from its middle.",
        "Click the centre and then a corner. The rectangle grows equally on all sides from the centre.",
    ),
    (
        "sketch:Circle",
        "Draw a circle.",
        "Click the centre and then a point on the circle. The distance between the two clicks is the radius.",
    ),
    (
        "sketch:Arc",
        "Draw part of a circle.",
        "Click the centre, then the start of the arc, then the end. The arc is drawn counter-clockwise from the start to the end.",
    ),
    (
        "sketch:Arc through 3 points",
        "Draw an arc through three places.",
        "Click where the arc starts, click where it ends, then click a place the arc passes through. The arc bends to fit all three. Use it when you know three points on the curve but not the centre.",
    ),
    (
        "sketch:Tangent arc",
        "Draw an arc that continues a line smoothly.",
        "Click the end of a line or an arc, then click where the new arc ends. It leaves the first shape in the same direction, with no corner, and stays tangent to it. The end cannot be straight ahead of the line.",
    ),
    (
        "sketch:Point",
        "Place a point in the sketch.",
        "Click to put a point. Click on a line or circle to hold the point on it, on the middle of a line to hold it at the middle, or on the centre of a circle to mark the centre. Other measurements and patterns can use it.",
    ),
    (
        "sketch:Text",
        "Put text in the sketch.",
        "Click where the text starts, then type it in the window. The letters become closed shapes you can extrude, cut, emboss or engrave. Double click a text to change it. Letters are set by the font widths, with no kerning, on a straight line.",
    ),
    (
        "sketch:Image",
        "Put a picture under the sketch to trace.",
        "Choose a PNG or JPG file, click two opposite corners, and trace over it. The picture stays behind the grid and is never part of the shape. Set its scale from a known distance, and how see-through it is, in its window.",
    ),
    (
        "sketch:Image scale",
        "Set the picture's scale from a distance you know.",
        "Press this, click two places on the picture, then type the real distance between them in millimetres. The picture is scaled about the first place.",
    ),
    (
        "sketch:Image remove",
        "Take the picture out of the sketch.",
        "The picture and the copy of its file kept in the sketch are removed. Undo brings it back.",
    ),
    (
        "sketch:Text bold",
        "Set the text in bold letters.",
        "Bold needs the Liberation Sans font. Noto Sans has no bold face here.",
    ),
    (
        "sketch:Text italic",
        "Slant the text.",
        "The upright letters are leaned over by 12 degrees. This works with both fonts.",
    ),
    (
        "sketch:Slot",
        "Draw a slot with round ends.",
        "Click the centre of one end, then the centre of the other end, then click to the side to set how wide the slot is. The sides stay tangent to the round ends, so the slot keeps its shape when a size changes. The other ways to draw a slot are under the arrow.",
    ),
    (
        "sketch:Overall slot",
        "Draw a slot from one outer end to the other.",
        "Click the outermost point of one end, then the outermost point of the other end, then click to the side to set the width. A dashed line runs from tip to tip, so its length is the overall length of the slot and can be given a size.",
    ),
    (
        "sketch:Centre-point slot",
        "Draw a slot from its middle.",
        "Click the middle of the slot, then the centre of one round end, then click to the side to set the width. The other end is drawn the same distance away on the other side, and the slot stays centred on the point you clicked first.",
    ),
    (
        "sketch:Three-point arc slot",
        "Draw a slot bent round an arc through three places.",
        "Click the start of the middle line, then its end, then a place on it between them, then click to set the width. A dashed arc along the middle can be given a radius and a length. The round ends are tangent to both sides.",
    ),
    (
        "sketch:Centre-point arc slot",
        "Draw a slot bent round a centre point.",
        "Click the centre of the bend, then where the middle line of the slot starts, then where it ends (counter-clockwise), then click to set the width. A dashed arc along the middle can be given a radius and a length.",
    ),
    (
        "sketch:Polygon",
        "Draw an even many-sided shape.",
        "Click the centre and then a corner. You can set how many sides it has in the box next to the buttons.",
    ),
    (
        "sketch:Spline",
        "Draw a smooth curve.",
        "Click points for a smooth curve to pass through. Press Enter to finish.",
    ),
    (
        "sketch:Project edges",
        "Copy an edge of the part into the sketch.",
        "Click one of the faint edges of the part shown behind the sketch to draw its shadow in the sketch. This is the easy way to draw a shape around something that already exists.",
    ),
    (
        "sketch:Ellipse",
        "Draw an oval.",
        "Click the centre, then click the end of the long axis, then click a place as far from that axis as the short radius should be. An ellipse is a closed shape, so you can turn it into a solid.",
    ),
    (
        "sketch:Elliptic arc",
        "Draw part of an oval.",
        "Click the centre, the end of the long axis and a place for the short radius, as for an ellipse. Then click where the arc starts and where it ends. It runs counter-clockwise from the first to the second.",
    ),
    (
        "sketch:Trim curve",
        "Cut away a piece of a line.",
        "Click the piece of a line, arc or circle that you want to remove. It is cut away between the nearest places where other lines cross it. If nothing crosses it, nothing happens.",
    ),
    (
        "sketch:Extend curve",
        "Make a line longer.",
        "Click a line or arc close to the end you want to make longer. It grows until it reaches the next line or curve in its way. If nothing is in the way, nothing happens.",
    ),
    (
        "sketch:Split curve",
        "Cut a line in two.",
        "Click a place on a line or arc. It is cut into two pieces that meet at that place. You can then move, trim or constrain each piece on its own.",
    ),
    (
        "sketch:Offset curves",
        "Copy lines to one side.",
        "Click the lines or curves to copy (Shift adds more). Then move the pointer: the copy follows it, as far away as the pointer is, and a click places it. For an exact distance, type it in the box and click the side, or press Enter. Joined lines are copied as one chain.",
    ),
    (
        "sketch:Fillet corner",
        "Round a corner.",
        "Type the radius in the box, then click the corner where two lines meet. The corner is replaced by a smooth arc that touches both lines, and the lines are made shorter to fit.",
    ),
    (
        "sketch:Chamfer corner",
        "Cut a corner flat.",
        "Type the distance in the box, then click the corner where two lines meet. The corner is replaced by a straight line, that far along each of the two lines.",
    ),
    (
        "sketch:Mirror curves",
        "Make a mirror image.",
        "Click the lines or curves to mirror, holding Shift to add more. Then click a line of the sketch as the mirror, or use the buttons for the X axis or the Y axis. The originals stay.",
    ),
    (
        "sketch:Repeat linear",
        "Repeat in a row.",
        "Click the shapes to repeat, type how many in all, then click a base point and click where the next copy should go. The rest follow in the same steps.",
    ),
    (
        "sketch:Repeat circular",
        "Repeat round a centre.",
        "Click the shapes to repeat, type how many in all and the angle they cover, then click the centre. With 360 degrees the copies are spread evenly round the whole circle.",
    ),
    (
        "sketch:Move curves",
        "Move shapes.",
        "Click the lines or curves to move, holding Shift to add more. Click a base point, then click where that point should go. Rules you have set still hold, so the result may stop short.",
    ),
    (
        "sketch:Copy curves",
        "Copy shapes.",
        "Click the lines or curves to copy, holding Shift to add more. Click a base point, then click where that point should go in the copy. The originals stay where they are.",
    ),
    (
        "sketch:Rotate curves",
        "Turn shapes round a point.",
        "Click the lines or curves to turn, holding Shift to add more. Type the angle in degrees, then click the point to turn about. Tick Keep originals to make turned copies instead.",
    ),
    (
        "sketch:Scale curves",
        "Make shapes bigger or smaller.",
        "Click the lines or curves to scale, holding Shift to add more. Type the factor, where 2 doubles and 0.5 halves, then click the point to scale about. Tick Keep originals to make copies.",
    ),
    (
        "sketch:Apply offset",
        "Offset to the chosen side.",
        "Makes the offset with the distance typed in the row and the side you picked, without a click on the canvas. Choose Inside or Outside for a closed shape, or Left or Right for a line.",
    ),
    (
        "sketch:Offset inside",
        "Offset into a closed shape.",
        "Chooses to put the copy inside a closed shape, such as a rectangle or a circle. Then press Apply offset, or click inside the shape on the canvas.",
    ),
    (
        "sketch:Offset outside",
        "Offset out of a closed shape.",
        "Chooses to put the copy outside a closed shape, such as a rectangle or a circle. Then press Apply offset, or click outside the shape on the canvas.",
    ),
    (
        "sketch:Offset left",
        "Offset to the left.",
        "Chooses the left side of a line or chain, seen walking along it from its end with the lowest point number. Then press Apply offset.",
    ),
    (
        "sketch:Offset right",
        "Offset to the right.",
        "Chooses the right side of a line or chain, seen walking along it from its end with the lowest point number. Then press Apply offset.",
    ),
    (
        "sketch:Mirror about X axis",
        "Mirror across the X axis.",
        "Makes a mirror image of the picked shapes on the other side of the sketch's own X axis, the red line. The originals stay where they are.",
    ),
    (
        "sketch:Mirror about Y axis",
        "Mirror across the Y axis.",
        "Makes a mirror image of the picked shapes on the other side of the sketch's own Y axis, the green line. The originals stay where they are.",
    ),
    (
        "sketch:Keep originals",
        "Make copies, not a change.",
        "When this is ticked, Rotate and Scale leave the shapes where they are and make a turned or resized copy beside them. When it is off, the shapes themselves change.",
    ),
    (
        "sketch:Major radius",
        "Measure the long radius.",
        "Sets the size of the ellipse from its centre to the end of the long axis. Type the number you want and the ellipse changes to match.",
    ),
    (
        "sketch:Minor radius",
        "Measure the short radius.",
        "Sets the size of the ellipse from its centre to the end of the short axis. Type the number you want, up to the long radius, and the ellipse changes to match.",
    ),
    (
        "sketch:Coincident",
        "Put two points in the same place.",
        "Select two points, then press this button to join them so they always stay together. Or press the button first and click the two points. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Horizontal",
        "Make a line level.",
        "Select a line, then press this button to keep it perfectly level (left to right). Or press the button first and click the line. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Vertical",
        "Make a line upright.",
        "Select a line, then press this button to keep it perfectly upright (up and down). Or press the button first and click the line. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Parallel",
        "Make two lines run side by side.",
        "Select two lines, then press this button to keep them pointing in exactly the same direction. Or press the button first and click the two lines. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Perpendicular",
        "Make two lines meet at a right angle.",
        "Select two lines, then press this button to keep them at exactly 90 degrees to each other. Or press the button first and click the two lines. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Equal",
        "Make two things the same size.",
        "Select two lines, or two circles, then press this button so they always have the same length or the same radius. Or press the button first and click the two of them. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Tangent",
        "Make a line or curve touch a circle smoothly.",
        "Select a line and a circle (or two circles), then press this button so they touch along a smooth join without a corner. Or press the button first and click the two of them. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Concentric",
        "Give two circles the same centre.",
        "Select two circles or arcs, then press this button so they share one centre point. Or press the button first and click the two circles or arcs. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Collinear",
        "Put two lines on one straight line.",
        "Select two lines, then press this button so they lie along the same straight line. Or press the button first and click the two lines. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Point on curve",
        "Keep a point on a line or circle.",
        "Select a point and a line or circle, then press this button so the point always stays on it. Or press the button first and click the point and the line or circle. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Midpoint",
        "Put a point in the middle of a line.",
        "Select a point and a line, then press this button so the point sits exactly halfway along the line. Or press the button first and click the point and the line. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Symmetric",
        "Mirror two points across a line.",
        "Select two points and a line, then press this button so the two points are mirror images of each other across the line. Or press the button first and click the two points and the line. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Fix",
        "Lock something in place.",
        "Select points or lines, then press this button so they cannot move. Use it to anchor the sketch. Or press the button first and click what to lock. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Dimension",
        "Set a size with a number.",
        "Click a line, a circle, or two points or lines, move the mouse to place the size, and click. A box opens with the size now: type a number, a parameter name or an expression, and press Enter. Double-click a number on the drawing to change it later.",
    ),
    (
        "sketch:Diameter",
        "Set the width of a circle.",
        "Select a circle or an arc, then press this button and type how wide it should be, measured straight across. Or press the button first and click the circle or arc. The button stays pressed in for the next ones; Esc leaves it.",
    ),
    (
        "sketch:Angle",
        "Set the angle between two lines.",
        "Click the first line, then the second, then move to place the angle. The pointer picks the corner of the two lines: for lines 71 degrees apart, 71 or 109. Type the angle in degrees and press Enter.",
    ),
    (
        "sketch:Radius",
        "Set the radius of a circle or arc.",
        "Press this button and click a circle or an arc, then place the number and click. Type the radius in millimetres. The radius is the distance from the centre to the curve.",
    ),
    (
        "sketch:Arc length",
        "Set the length along an arc.",
        "Press this button and click an arc, then place the number and click. Type the length measured along the curve, not the straight distance between its ends. It changes the angle the arc covers.",
    ),
    (
        "sketch:Symmetric dimension",
        "Set the width across a centre line.",
        "Press this button, click a point and then the centre line, then place the number. The number is twice the distance from the point to the line, so the shape is the same on both sides. Good for the width of a part that is turned.",
    ),
    (
        "sketch:Reference dimension",
        "Show a size without setting it.",
        "When this is ticked the new dimension only reports. It is drawn in brackets, it never moves the drawing, and it changes by itself when the shape changes. You can make it a driving dimension later with the tick box in the list.",
    ),
    (
        "sketch:Delete conflicting constraint",
        "Delete this constraint to solve the conflict.",
        "The listed constraints cannot all be true at once, so the sketch cannot be solved. Delete one of them. It is a good idea to delete the one you added last. Undo brings it back.",
    ),
    (
        "sketch:Finish Sketch",
        "Leave the sketch.",
        "Closes the sketch and goes back to the 3D view. The sketch stays in the part, and you can use it to make a solid. Double-click it in the tree to edit it again.",
    ),
    (
        "sketch:Construction",
        "Draw guide lines only.",
        "When this is switched on (the button looks pressed in), new lines and circles are guides: they help you to draw but do not become part of the shape that is made into a solid.",
    ),
    (
        "sketch:Show formulas",
        "Show dimensions as number, or number and formula.",
        "When this is on, a dimension that follows a formula reads like 30 = outer_radius*0.6. Switch it off to see only the numbers in a crowded sketch; the formulas are kept.",
    ),
    (
        "sketch:Auto-constrain",
        "Make nearly level lines level.",
        "When this is switched on, a line you draw that is almost level or almost upright is made exactly level or upright for you.",
    ),
    (
        "sketch:Snap to grid",
        "Jump to the grid.",
        "When this is switched on, the points you click jump to the nearest grid line, so it is easy to draw neat sizes. It is off in a new sketch, as in common parametric CAD: clicks still land on points and curves. The next sketch opens the way you left it, also after a restart.",
    ),
    (
        "sketch:Free colour",
        "Colour what can still move.",
        "When this is on, curves and points that can still move are violet and held ones are in the normal colour; a key beside the badge says which is which. Switch it off to draw everything in one colour, except what conflicting or repeated constraints hold: that stays red. The choice is kept for the next sketch, also after a restart.",
    ),
    (
        "sketch:Show grid",
        "Show or hide the grid.",
        "Shows or hides the grid lines on the sketch. Hiding them does not change snapping: use Snap to Grid for that. The next sketch opens the way you left it, also after a restart.",
    ),
    (
        "sketch:Delete",
        "Delete the picked curves.",
        "Removes the lines, arcs and circles you have picked on the sketch, with the constraints that held them. You can also press the Delete key. Undo brings them back.",
    ),
    (
        "sketch:Import DXF",
        "Bring a DXF drawing into the sketch.",
        "Opens a window where you choose a DXF file and the unit it was drawn in. Its lines, circles, arcs and polylines become sketch curves, and lines that meet are joined, so a closed outline can be made into a solid. Splines and text are left out. Undo removes it all at once.",
    ),
    (
        "sketch:Export DXF",
        "Save the sketch as a DXF file.",
        "Will write the curves of the sketch to a DXF file for a laser cutter or another program. It cannot be used yet.",
    ),
    // ---- the film part of the Render window
    (
        "video:Make film",
        "Make a video of the frames.",
        "Puts the numbered pictures in the frames folder together into a video file, with the format, encoder and quality chosen above, and the sound if you chose one. The graphics card encodes much faster when it can; if it cannot start, the processor takes over and a note says so.",
    ),
    (
        "video:Browse sound",
        "Choose a sound file for the film.",
        "Any common sound file works: wav, flac, mp3, aac, ogg or opus. It is cut to the length of the film. Leave the box empty for a film without sound.",
    ),
    (
        "video:Choose file",
        "Choose where the film is saved.",
        "Asks for a file name. The ending (mp4, webm, mkv, mov or gif) chooses the format.",
    ),
    (
        "video:Replace film",
        "Replace the film if it is there.",
        "When this is off, nothing is written if a file with the same name exists, so a film is not lost by mistake.",
    ),
    (
        "video:Cancel film",
        "Stop making the film.",
        "Stops the encoder and throws away the half-made film. Nothing is left on disk, and you can press Make film again at once.",
    ),
    (
        "video:Film size",
        "Choose the size of the film.",
        "Same as the pictures keeps the size of the frames. Another size keeps the shape of the pictures and fills the rest with black bars, so nothing is stretched. Pick 1080 x 1920 for a film held upright, like a phone.",
    ),
    (
        "video:Film preset",
        "Fill in the film choices from a preset.",
        "Sets the format, encoder kind, quality, size and frames a second in one go: ready ones for the web, a phone, a GIF or an archive, and the ones you saved. A preset that asks for the graphics card uses it when it works here, and the processor otherwise. Sound and file name stay as they are.",
    ),
    (
        "video:Preset name",
        "The name to save the film choices under.",
        "Type a name, set the choices below as you want them, and press Save preset. The same name again replaces the saved preset. Names of the ready-made presets cannot be used.",
    ),
    (
        "video:Save preset",
        "Save the film choices as a preset.",
        "Keeps the format, encoder kind, quality, size and frames a second under the name you typed, in a file beside your settings. It is there the next time you open the program.",
    ),
    (
        "video:Delete preset",
        "Delete the saved preset in use.",
        "Takes away the preset you saved and have chosen. The ready-made presets cannot be deleted, so this is grey for them.",
    ),
    (
        "video:Publish",
        "Open the publishing window.",
        "Opens a window to make a thumbnail with a title, choose a publishing preset and write a description with chapters, all as files beside the film. Nothing is uploaded.",
    ),
    (
        "video:Edit film",
        "Open the film editor.",
        "Opens a window to cut and join films, add a logo, text or subtitles, mix in sound and correct the colour, and make one new film of it. The film you made here can be put in at once.",
    ),
    // ---- the film editor
    (
        "edit:Tab",
        "Show this part of the film editor.",
        "The editor has four parts: Clips (what is in the film and in what order), Overlays (logo, text, subtitles, watermark), Sound and colour, and Make (check and render). Nothing is lost when you change part.",
    ),
    (
        "edit:Track row",
        "Choose this track.",
        "The main track holds the clips one after the other. Each layer is laid on top of the tracks under it, at the times you give, for a picture in a corner or a second view.",
    ),
    (
        "edit:Add track",
        "Add a layer on top.",
        "Makes a new track that lies over the main track. Put clips on it and say in which corner it sits, how big it is and how solid.",
    ),
    (
        "edit:Remove track",
        "Remove the chosen layer.",
        "Takes the layer and its clips out of the film. The main track cannot be removed. The files themselves are not touched.",
    ),
    (
        "edit:Clip row",
        "Choose this clip.",
        "The clip is shown below, where you can change its trim, volume, colour and how it joins the clip before. After Check film each row says where in the film it lies.",
    ),
    (
        "edit:Clip file",
        "The video or picture to add.",
        "Type the full path of a video (mp4, mkv, webm, mov) or a picture (png, jpg). A picture is shown for as long as its trim end says. Then press Add clip.",
    ),
    (
        "edit:Add clip",
        "Put this file on the chosen track.",
        "Adds the file after the last clip of the chosen track. Nothing is read until you press Check film or Render film.",
    ),
    (
        "edit:Use last film",
        "Add the film just made in the Render window.",
        "Puts the film you made last in the Render window on the chosen track, so you can cut it, add a logo or a title, or join it to another.",
    ),
    (
        "edit:Clip earlier",
        "Move the clip one place earlier.",
        "Swaps the clip with the one before it on the track. Transitions follow their place, so check them afterwards.",
    ),
    (
        "edit:Clip later",
        "Move the clip one place later.",
        "Swaps the clip with the one after it on the track. Transitions follow their place, so check them afterwards.",
    ),
    (
        "edit:Remove clip",
        "Take the clip out of the film.",
        "Removes the chosen clip from the track. The file on disk stays where it is.",
    ),
    (
        "edit:Clip path",
        "The file of this clip.",
        "You can change the path here. The new file is read when you press Check film.",
    ),
    (
        "edit:Clip volume",
        "How loud the clip's own sound is.",
        "1 is as recorded, 0.5 half as loud, 0 silent, and up to 10 louder. The track volume and the sound files are mixed with it.",
    ),
    (
        "edit:Trim start",
        "Seconds into the file where the clip starts.",
        "Leave empty to start at the beginning. The part before this time is not used.",
    ),
    (
        "edit:Trim end",
        "Seconds into the file where the clip ends.",
        "Leave empty to use the file to its end. For a picture this is how long it is shown.",
    ),
    (
        "edit:Transition",
        "How this clip joins the one before it.",
        "Cut goes straight over. Crossfade blends the two. Fade through black goes dark and comes up on the new clip. The clips overlap for the length you give, so the film gets shorter.",
    ),
    (
        "edit:Transition length",
        "Seconds the two clips overlap.",
        "Not used by Cut. A length longer than either clip is refused when you press Check film.",
    ),
    (
        "edit:Clip start",
        "Seconds of the film where a layer clip starts.",
        "Layers are placed in time by this number. Leave empty to start right after the clip before it on the layer.",
    ),
    (
        "edit:Clip brightness",
        "Lighter or darker, -1 to 1.",
        "0 changes nothing. This is for this clip only. The whole film has its own under Sound and colour.",
    ),
    (
        "edit:Clip contrast",
        "Spread between light and dark, 0 to 3.",
        "1 changes nothing, higher is harder, lower is flatter. This is for this clip only.",
    ),
    (
        "edit:Clip saturation",
        "Strength of the colours, 0 to 3.",
        "1 changes nothing, 0 is grey, higher is stronger. This is for this clip only.",
    ),
    (
        "edit:Split time",
        "Seconds of the film where to cut.",
        "Type the time and press Split: the clip that is playing then becomes two clips with a cut between them. It falls on a picture of the film.",
    ),
    (
        "edit:Split",
        "Cut the clip at this time.",
        "Cuts the clip of the chosen track that runs at the time you typed into two. Both halves keep the same file. It is refused inside a transition.",
    ),
    (
        "edit:Track corner",
        "Where a layer sits on the picture.",
        "A corner or the centre. Together with the size and opacity this makes a picture in picture.",
    ),
    (
        "edit:Track size",
        "Width of the layer as a share of the film.",
        "From 0.05 to 1: 0.3 is a third of the width, 1 fills the whole picture.",
    ),
    (
        "edit:Track opacity",
        "How solid the layer is, 0 to 1.",
        "1 is solid, 0.5 lets half of what is under it show through.",
    ),
    (
        "edit:Track volume",
        "How loud the whole track is.",
        "1 is as it is, from 0 to 10. It multiplies the volume of each clip.",
    ),
    (
        "edit:Mute track",
        "Leave out the sound of this track.",
        "The pictures stay and the sound of its clips is not used. Sound files from the Sound part are not changed.",
    ),
    (
        "edit:Overlay kind",
        "What to draw on the film.",
        "A logo (a picture in a corner), a text band, subtitle lines, or a faint watermark over everything. Pick one and press Add overlay.",
    ),
    (
        "edit:Add overlay",
        "Add this kind of overlay.",
        "Adds the overlay to the list below, drawn last, in the order of the list. Fill in its fields afterwards.",
    ),
    (
        "edit:Remove overlay",
        "Remove the chosen overlay.",
        "Takes it off the film. The picture file stays on disk.",
    ),
    (
        "edit:Overlay row",
        "Choose this overlay.",
        "The fields of the chosen overlay show below, where you can change what it says, where it sits and when it is shown.",
    ),
    (
        "edit:Overlay file",
        "The picture file of the overlay.",
        "A png (with see-through parts) or jpg. Type the full path.",
    ),
    (
        "edit:Overlay text",
        "The words of the overlay.",
        "For a text band the line shown in the band, for a watermark the word drawn faintly over the film.",
    ),
    (
        "edit:Overlay corner",
        "Where the picture sits.",
        "One of the four corners or the centre of the picture. The margin from the edges is the usual small one.",
    ),
    (
        "edit:Overlay band",
        "Put the band at the bottom.",
        "Ticked: the band is at the bottom of the film. Unticked: at the top.",
    ),
    (
        "edit:Overlay size",
        "Size as a share of the film, left empty for the usual.",
        "For a logo the width (0.01 to 1, usually 0.15), for a text band the height (0.02 to 0.5, usually 0.12).",
    ),
    (
        "edit:Overlay opacity",
        "How solid it is, 0 to 1.",
        "Left empty it uses the usual: solid for a logo, a faint 0.3 for a watermark, 0.6 for the band.",
    ),
    (
        "edit:Overlay from",
        "Seconds of the film when it appears.",
        "Leave it empty to show the overlay from the very start of the film. Type seconds to let it appear later.",
    ),
    (
        "edit:Overlay to",
        "Seconds of the film when it goes.",
        "Leave it empty to show the overlay to the very end of the film. Type seconds to let it go earlier.",
    ),
    (
        "edit:Subtitle lines",
        "Words and when they show.",
        "One line each: the start second, the end second and then the words, for example 1 3.5 Hello there. They are drawn near the bottom of the film.",
    ),
    (
        "edit:Sound file",
        "A sound file to mix in.",
        "Music or speech: wav, flac, mp3, aac, ogg or opus. Type the full path and press Add sound. It is cut to the length of the film.",
    ),
    (
        "edit:Add sound",
        "Add the sound file.",
        "Adds it to the mix. Set its volume, where it starts and the fades below.",
    ),
    (
        "edit:Remove sound",
        "Remove the chosen sound.",
        "Takes the chosen sound out of the mix of the film. The sound file itself stays on the disk where it was.",
    ),
    (
        "edit:Sound row",
        "Choose this sound.",
        "The volume, the start time and the fades of the chosen sound show below, where you can change them.",
    ),
    (
        "edit:Sound volume",
        "How loud the sound is.",
        "1 is as it is, 0.5 half as loud, up to 10. It is mixed with the sound of the clips.",
    ),
    (
        "edit:Sound offset",
        "Seconds of the film where the sound starts.",
        "Zero starts the sound together with the film. A larger number lets it come in later, for example after a title.",
    ),
    (
        "edit:Sound fade in",
        "Seconds of fade in at the start of the sound.",
        "Zero means no fade. A number of seconds lets the sound rise slowly from silence at its start.",
    ),
    (
        "edit:Sound fade out",
        "Seconds of fade out that end at the end of the film.",
        "Zero means no fade. A number of seconds lets the sound fall away to silence, ending at the end of the film.",
    ),
    (
        "edit:Film brightness",
        "Lighter or darker, -1 to 1, for the whole film.",
        "0 changes nothing. It is done after the clips are put together and before the overlays, so a logo keeps its colours.",
    ),
    (
        "edit:Film contrast",
        "Light and dark spread, 0 to 3, for the whole film.",
        "One changes nothing. Higher makes light and dark stronger, lower makes the film flatter. It is for the whole film.",
    ),
    (
        "edit:Film saturation",
        "Colour strength, 0 to 3, for the whole film.",
        "One changes nothing, zero makes the whole film grey, and higher makes the colours stronger. It is for the whole film.",
    ),
    (
        "edit:Film file",
        "Where the edited film is saved.",
        "A name inside the project folder. The ending (mp4, mkv, webm or mov) decides the container. Left empty it is called edited, next to the document.",
    ),
    (
        "edit:Replace film",
        "Replace the film if it is there.",
        "When off, nothing is written if a file of that name exists, so a film is not lost by mistake.",
    ),
    (
        "edit:Check film",
        "See how long the film becomes, without making it.",
        "Reads the files, works out where each clip lies and how long the film is, and shows it in the strip above. Nothing is written.",
    ),
    (
        "edit:Render film",
        "Make the edited film.",
        "Joins the clips, draws the overlays, mixes the sound and writes the film, with the format, quality and size chosen in the Render window. The graphics card is used when it works.",
    ),
    (
        "edit:Cancel film",
        "Stop making the film.",
        "Stops the encoder and throws away the half-made film.",
    ),
    (
        "edit:Close",
        "Close the film editor.",
        "Your choices stay in the window until you close the program.",
    ),
    (
        "pub:Film file",
        "The film the thumbnail and description belong to.",
        "Left empty it is the film you made last in the Render window. The files made here are put next to it: a thumbnail, a description and a small file that remembers the choices.",
    ),
    (
        "pub:Preset",
        "Choose what a video site asks for.",
        "Each preset gives a size, frames a second, an encoder and the bitrates the large sites recommend, for example 1080p at 30, a tall phone film, a square post or an archive copy.",
    ),
    (
        "pub:Keep preset",
        "Remember this preset for the film.",
        "Writes the preset into the small file beside the film. It does not change the Render window until you press Use in Render window.",
    ),
    (
        "pub:Use preset",
        "Put the preset in the Render window.",
        "Sets the size, frames a second, format and encoder of the film part of the Render window to those of the preset. Then press Make film there.",
    ),
    (
        "pub:Source",
        "Where the thumbnail picture comes from.",
        "A folder of rendered frames (the busiest one is picked), a picture file, or one moment of a film. Frames are the best choice for a film made from an animation.",
    ),
    (
        "pub:Source path",
        "The folder, picture or film to use.",
        "Left empty it is the frames folder of the Render window, or the film itself. Type the path of a picture file when you chose Picture file.",
    ),
    (
        "pub:Source time",
        "Seconds into the film to take the picture from.",
        "Used when the picture comes from a film. Pick a moment where the part is seen well.",
    ),
    (
        "pub:Title",
        "The large words on the thumbnail.",
        "Short words read best. The text is placed inside a safe margin and gets a dark or light plate behind it when the picture is too busy to read it.",
    ),
    (
        "pub:Subtitle",
        "A smaller line under the title.",
        "Optional. Leave empty for a thumbnail with only a title.",
    ),
    (
        "pub:Text place",
        "Where the words sit on the picture.",
        "At the bottom, in the centre or at the top. The words stay clear of the edges.",
    ),
    (
        "pub:Fit",
        "How the picture fills the thumbnail.",
        "Fill cuts the edges evenly so the whole thumbnail is covered. Whole picture keeps everything and adds black bars.",
    ),
    (
        "pub:Width",
        "Width of the thumbnail in pixels.",
        "16 to 7680. The usual size for a video site is 1280.",
    ),
    (
        "pub:Height",
        "Height of the thumbnail in pixels.",
        "16 to 7680. The usual size for a video site is 720.",
    ),
    (
        "pub:Thumbnail file",
        "Where the thumbnail is saved.",
        "A name ending in png, jpg or jpeg. Left empty it is the film name with thumbnail.png after it.",
    ),
    (
        "pub:Replace",
        "Replace the thumbnail if it is there.",
        "When off, nothing is written if a file of that name exists, so an earlier thumbnail is not lost.",
    ),
    (
        "pub:Make thumbnail",
        "Make the thumbnail picture.",
        "Picks the picture, cuts it to size and writes the title on it with enough contrast to read. The result is shown below, with a warning if the text could not be made clear.",
    ),
    (
        "pub:Summary",
        "A few lines about the film.",
        "Goes at the top of the description under the title.",
    ),
    (
        "pub:Chapters",
        "Time and title, one line each.",
        "For example 0:00 Introduction, then 1:15 The motor. The large sites want the first at 0:00, at least three chapters and each at least ten seconds long; you get a note if the list falls short.",
    ),
    (
        "pub:Parts",
        "List the parts of the assembly.",
        "Adds a Parts block with how many of each part is in the assembly, taken from the bill of materials.",
    ),
    (
        "pub:Parameters",
        "List the parameters of the part.",
        "Adds a block with each parameter and its value, so viewers can see the sizes the model is built from.",
    ),
    (
        "pub:Make description",
        "Write the description text.",
        "Makes the text for the video page from the title, summary, chapters, parts and parameters, shows it below and saves it beside the film. Nothing is uploaded.",
    ),
    (
        "pub:Description text",
        "The description, ready to copy.",
        "Select the text and copy it into the video page. A file with the same text is saved beside the film.",
    ),
    (
        "pub:Close",
        "Close the Publish window.",
        "Your choices stay in the window until you close the program.",
    ),
    (
        "tl:Key",
        "Choose this key to work on it.",
        "A diamond is a key. Click it to choose it: the panel below then shows its easing, time and options, and the time of the Animate window goes to the key. The chosen key is drawn in the accent colour.",
    ),
    (
        "tl:Easing",
        "How the value moves to the next key.",
        "Linear, slow start, slow end, both, or a jump. The choice of this key shapes the time between it and the next key. A camera path set to constant speed uses the easing of the first key for the whole run.",
    ),
    (
        "tl:Remove key",
        "Take this key away.",
        "Removes the chosen key. When it is the last key of a row the row goes too, and so do the cuts to a camera that has no keys any more.",
    ),
    (
        "tl:Key time",
        "The time the key should have, in seconds.",
        "Type a time from 0 to the length of the animation, then press Move key or Copy key. A key already at that time stops the move.",
    ),
    (
        "tl:Move key",
        "Move the key to the typed time.",
        "Changes the time of the chosen key. No other key of the row may be at the new time; the number of the picture it falls near is shown after the move.",
    ),
    (
        "tl:Copy key",
        "Copy the key to the typed time.",
        "Puts a copy of the chosen key, with its value and easing, at the typed time on the same row. A key already there is not replaced.",
    ),
    (
        "tl:Copy here",
        "Copy the key to the time of the Animate window.",
        "Handy for holding a position: the key is copied to the time you are at in the Animate window, which you can set by clicking a lane.",
    ),
    (
        "tl:Shift by",
        "Seconds to move all keys of the row.",
        "Type a number of seconds, with a minus for earlier. All keys of the row move together, and nothing happens if one would fall outside the animation or on another key.",
    ),
    (
        "tl:Shift row",
        "Move every key of this row by the typed time.",
        "Moves all the keys of the chosen key's row in one step, so a whole movement can be started earlier or later without losing its shape.",
    ),
    (
        "tl:Smooth",
        "Round the path through the keys.",
        "Off, the value moves in straight lines between keys. On, it follows a smooth curve through them, so a camera or a part glides through its keys without a sharp turn at each one.",
    ),
    (
        "tl:Constant speed",
        "Move at one speed along the whole path.",
        "For cameras, lamps and part places: the eye or position travels the whole path at the same speed, whatever the key times between. It only starts at the first key and ends at the last.",
    ),
    (
        "tl:Cut camera",
        "Which camera the film cuts to.",
        "The main camera is the one keyed in the Animate window. The others are named cameras. Choose one, then press Cut here.",
    ),
    (
        "tl:Cut here",
        "Cut to this camera at the time now.",
        "Makes the film change to the chosen camera at the time of the Animate window. A cut at the same time is replaced. Before the first cut the main camera is seen.",
    ),
    (
        "tl:Remove cut",
        "Take this cut away.",
        "The film then keeps the camera it had before the cut, until the next cut if there is one.",
    ),
    (
        "tl:Rename to",
        "The new name of the camera.",
        "The camera named beside Rename gets this name, and the cuts that point at it follow.",
    ),
    (
        "tl:Rename",
        "Rename the camera.",
        "Gives the camera its new name. Its keys and its cuts keep working, so nothing has to be keyed again.",
    ),
    (
        "tl:New kind",
        "What the new key points at.",
        "A named camera taken from the 3D view, whether a part is shown, how opaque it is, or where it is placed. The part keys are for assemblies.",
    ),
    (
        "tl:New name",
        "The name of the camera or the part.",
        "A name for a camera (new or one you have keyed before), or the name or number of the part in the assembly, for example b:1.",
    ),
    (
        "tl:New value",
        "The value of the key.",
        "For shown or hidden type 1 or 0, for opacity a number from 0.05 to 1. A shown or hidden key jumps at the next key, whatever the easing.",
    ),
    (
        "tl:New position",
        "Where the part is put, in millimetres.",
        "The three numbers are the place of the part in the assembly at this key. Between two keys the part moves in a straight line, or along the smooth curve if that is on.",
    ),
    (
        "tl:New turn",
        "How far the part is turned, in degrees.",
        "Turn about the vertical axis. Between two keys the part turns the short way round.",
    ),
    (
        "tl:Put key",
        "Put the key in at the time now.",
        "Adds the key at the time of the Animate window. A named camera takes the 3D view as it is now. A key at the same time on the same row is replaced.",
    ),
    (
        "tl:Close",
        "Close the timeline window.",
        "The animation and its keys are kept, and you can open the window again from the Animate window.",
    ),
    (
        "anim:Timeline window",
        "Open the timeline window.",
        "Opens a window with every track in a row, grouped as cameras, lights, parts, parameters and sculpt, where you choose a key to change its easing and time, set smooth paths and cuts between cameras, and key parts of an assembly.",
    ),
    // ---- the Animate window
    (
        "anim:New",
        "Make a new animation.",
        "Makes an empty animation with the name you typed, 30 frames a second and 5 seconds long. You can change both afterwards.",
    ),
    (
        "anim:Delete",
        "Delete this animation.",
        "Takes the animation away with all its keys. The part itself is not changed.",
    ),
    (
        "anim:Set timing",
        "Change the frame rate and the length.",
        "The length cannot be shorter than the last key: take that key away first.",
    ),
    (
        "anim:Show",
        "Show the part at this time.",
        "Sets the sizes, joints, exploded view and sculpt layers to what the keys say at this time, and moves the 3D view to the camera of the animation. Undo takes the part back.",
    ),
    (
        "explode:Draw a trail",
        "New steps get a dashed trail.",
        "Ticked, the next step you add (or the automatic steps) will have a trail: a dashed line from where the part was to where the step takes it, marked with the number of the step. A step keeps its own setting; this box only sets it for new ones.",
    ),
    (
        "explode:Show trails",
        "Show or hide the dashed trails.",
        "The trails of the steps that have one are drawn over the 3D view: bright dashes up to where the slider has taken the part, faint dashes for the rest of the path, and the step number at the end. This only changes the picture, not the steps.",
    ),
    (
        "anim:Add key",
        "Put a key at this time.",
        "A key says what a size, a joint, an exploded view or a layer is at one moment. Between two keys the value moves as the choice beside it says. For the camera, the key is the view you have now. A key at the same time as another one replaces it.",
    ),
    (
        "anim:Orbit path",
        "The camera swings round the target.",
        "Ticked, the camera key you add next moves the eye along a curve round the target to the next key, so it does not cut through the model on the way. Unticked, it goes in a straight line. The setting belongs to the key it leaves; the distance changes steadily.",
    ),
    (
        "anim:Key sun",
        "Key the sun at this time.",
        "Puts a key for the sun on the light track at this time, with the direction, height and strength typed beside it. Between two keys the sun moves in a straight line in all three numbers, shaped by the choice of movement. The frames of Render frames are lit by it. A key at the same time replaces the old one.",
    ),
    (
        "anim:Key exposure",
        "Key the exposure at this time.",
        "Puts a key for the exposure (in stops, from -4 to 4; one stop doubles the light) at this time. Between two keys the exposure moves as the choice of movement says. The frames of Render frames are lit by it.",
    ),
    (
        "anim:Remove key",
        "Take this key away.",
        "Takes the key away from the track. The value then moves between the keys that are left.",
    ),
    (
        "anim:Remove track",
        "Take the whole track away.",
        "Takes away every key of this track, so the thing it moved stays as it is.",
    ),
    (
        "anim:Timeline",
        "Click to move along the animation.",
        "The bar shows the animation with a ruler and one row for each track. The red line is the time now. Click or drag to move it; the left and right arrow keys move one frame while the bar is selected. Ctrl and the wheel zoom about the pointer (up to 20 times), Shift and the wheel or the middle button move along, Fit shows it all.",
    ),
    (
        "anim:Key marker",
        "Go to this key.",
        "A diamond is a key on a track. Click it to put the time exactly on the key; the diamond is filled when the time is on it. Drag it to change the time of the key: it snaps to a frame and stays between the keys on both sides. Press Esc during the drag to cancel.",
    ),
    (
        "anim:Play",
        "Play the animation from this time.",
        "The time moves at the frame rate of the animation and the part is shown at each frame, with the 3D view following the camera. It stops at the end, or starts again when Loop is ticked. Press the button again (it says Pause) to stop. Frames are skipped when the part is slow to rebuild.",
    ),
    (
        "anim:Loop",
        "Play again from the start at the end.",
        "When this is ticked, Play does not stop at the end of the animation but goes on from the start.",
    ),
    (
        "anim:Fit",
        "Show the whole animation in the bar.",
        "Puts the zoom of the timeline back to the whole length. Zoom with Ctrl and the mouse wheel over the bar (or pinch) and move with Shift and the wheel or the middle button.",
    ),
    (
        "anim:Close",
        "Close the animation window.",
        "Closes the window. The animation is kept in the document.",
    ),
    // ---- the Render window
    (
        "render:Quick look",
        "Draw only every fifth frame.",
        "Draws frames 1, 6, 11 and so on, to see the movement fast before the whole run.",
    ),
    (
        "render:Replace frames",
        "Draw over pictures that are there.",
        "When this is off, the frames are not drawn if one of the files is there already, so nothing is written over by mistake.",
    ),
    (
        "render:Render frames",
        "Draw all the frames of the animation.",
        "Draws one picture for each frame of the animation, with the size and the choices above, into the folder. They are numbered frame_0001.png and so on. It can take a while, and the button says Tracing frames while it works.",
    ),
    (
        "render:Render",
        "Draw the picture now.",
        "Traces the picture with the choices above. A bigger size and a better quality take longer. The button reads Tracing while it works.",
    ),
    (
        "render:Save PNG",
        "Save the picture as a PNG file.",
        "Asks where to save, then writes the picture you see in the window.",
    ),
    (
        "render:Close",
        "Close the render window.",
        "Closes the window. The picture is kept until you make another.",
    ),
    (
        "Stress check",
        "See where the part is weak (indicative).",
        "Opens a window where you choose the material, hold the part on a face and put loads on it. It works out the stress as for a beam and paints the part from green (strong) to red (weak). It is an indicative result, not a certification.",
    ),
    (
        "stress:Material",
        "What the part is made of for the check.",
        "Chooses the material the check uses for its stiffness and strength. Printed plastics use careful values, because a printed part is weaker across its layers.",
    ),
    (
        "stress:Support kind",
        "How the support holds the face.",
        "Fixed holds the face so it cannot move or turn, like a part clamped in a wall. Pinned holds it in place but lets it turn, like a beam resting on a support.",
    ),
    (
        "stress:Add support",
        "Hold the selected face.",
        "Adds the face you selected in the 3D view as a support of the kind chosen beside it. One support makes the part stick out like a shelf; two make a bridge.",
    ),
    (
        "stress:Load kind",
        "What kind of load to add.",
        "A force pushes or pulls on a face, a pressure presses evenly into a face, a moment twists, and gravity is the weight of the part itself.",
    ),
    (
        "stress:Load size",
        "How big the load is.",
        "Type the size of the load as a number, in the unit shown beside the box: newtons for a force, MPa for a pressure, newton millimetres for a moment.",
    ),
    (
        "stress:Direction",
        "Which way the load acts.",
        "Chooses the direction the force, the moment or gravity acts in, along the axes of the part. Down is minus Z.",
    ),
    (
        "stress:Add load",
        "Put the load on the selected face.",
        "Adds the load with its size and direction on the face you selected in the 3D view. Gravity needs no face, since it pulls on the whole part.",
    ),
    (
        "stress:Remove",
        "Take this support or load away.",
        "Removes this support or load from the check. Undo brings it back if you change your mind.",
    ),
    (
        "stress:Run",
        "Work out the stresses (indicative).",
        "Runs the check and shows the smallest safety factor, where the part is weakest, how far it bends and a colour map on the part. It is an indicative result, not a certification.",
    ),
    (
        "stress:Show colour map",
        "Paint the safety factor on the part.",
        "Shows or hides the colours on the part: red where the safety factor is 1 or less, yellow near 2 and green from 3 up. The scale is at the bottom of the window.",
    ),
    (
        "stress:Body",
        "Which body of the part to check, or all together.",
        "Chooses the body the check works on when the part has more than one. Only the supports and loads on that body count, as if the others were not there. All bodies together checks them as one assembly with finite elements, joined where they touch as the Contact list says.",
    ),
    (
        "stress:Contact",
        "How touching bodies are joined, with or without friction.",
        "Used when all bodies are checked together. Bonded glues the bodies where they touch. Frictionless lets them slide along each other and come apart, but not go into each other. Friction also holds them along the faces until the force there passes the coefficient times the force pressing them, then they slip.",
    ),
    (
        "stress:Body material",
        "The material this body is made of in the check.",
        "Gives one body its own material, so each body bends and is judged with its own stiffness, weight and strength. Same as the part goes back to the material chosen at the top. The results then say which body is weakest.",
    ),
    (
        "stress:Contact gap",
        "Bodies this many mm apart may come together.",
        "For a frictionless or friction contact. Faces up to this far apart count as a contact that starts open and presses only once the load has closed the gap. Leave it empty when only touching faces count. Small movements are assumed.",
    ),
    (
        "stress:Hold sideways",
        "Weak springs hold a body that could slide away.",
        "For a frictionless or friction contact. A body held only by pressing on another could slide or turn freely, and the check would stop. Very weak springs along the faces hold it; the result says how much they carry and warns when it is not small.",
    ),
    (
        "stress:Friction coefficient",
        "How strongly the touching faces grip each other.",
        "For a friction contact. A place holds along the faces while the force there is at most this number times the force pressing the faces together, and slips beyond that. Dry steel on steel is about 0.15 to 0.6; empty uses 0.3. Small sliding and one load step are assumed.",
    ),
    (
        "stress:Beam axis",
        "The line the part is treated as a beam along.",
        "Auto takes the long direction of the part. Choose X, Y or Z when the part is held and loaded along another direction, for example a short wide plate that sticks out from a wall.",
    ),
    (
        "stress:Buckling K",
        "How the ends of a pushed part are held.",
        "Sets the factor K for buckling of a part that is pushed along its length. Pinned at both ends is 1.0, one end clamped and one free is 2.0, both clamped is 0.5, one clamped and one pinned is 0.7. Auto follows the supports. A larger K means it buckles sooner.",
    ),
    (
        "stress:Two supports",
        "Whether two supports let the part turn.",
        "Simply supported lets the part turn at both supports, which is the careful choice. Clamped-clamped holds both ends so they cannot turn, which halves the largest bending moment; use it only when both supports are fixed and really stiff.",
    ),
    (
        "stress:Method",
        "How the check is worked out: beam, finite elements or auto.",
        "Beam treats the part as a beam and is quick. Finite elements cuts the part into many small pieces and works out the stress in each; it suits short or oddly shaped parts and needs the mesher. Auto takes the beam for a long, slender part and finite elements for any other.",
    ),
    (
        "stress:Element size",
        "Size of the finite element pieces; empty is automatic.",
        "Smaller pieces give a more exact stress but take longer, and the mesh may have at most the node limit. Leave it empty and the program chooses, finer around holes, supports and loads and coarser for a large part. Type mm from 0.1 to 1000 and press Enter to set it yourself. Finite elements only.",
    ),
    (
        "stress:Node limit",
        "Most mesh nodes the finite element check may use.",
        "A larger limit lets thin walls and small rounds get finer pieces, but takes more memory and time: about 3 GB and 7 s of solving at 96000 nodes, 8 GB and 35 s at 190000, 15 GB and 2 minutes at 285000 (development machine). The window warns above the default. Finite elements only.",
    ),
    (
        "stress:Save report",
        "Save the result as a text file and a picture.",
        "Runs the check again and saves two files with the name you choose: a text report with the material, the supports and loads, the formulas with the numbers and the results, and a PNG picture with the colours. Both say that this is an indicative result, not a certification.",
    ),
    (
        "stress:Cancel",
        "Stop the check that is running.",
        "Stops the stress check or report within about a second, at the next safe point. Nothing in the part is changed and no file is written. A very large mesh finishes its factorising step first.",
    ),
    (
        "stress:Progress",
        "How far the running check has got.",
        "Shows the step under way (meshing, assembling, factorising, solving, stresses), how far the whole check has got and the seconds so far. A striped bar means the step cannot say how far it is.",
    ),
    (
        "stress:Close",
        "Close the stress check window.",
        "Closes the window and takes the colours off the part. The supports and loads stay in the part for next time.",
    ),
    (
        "Frequencies",
        "See how the part shakes (indicative).",
        "Works out the natural frequencies of the part as a beam held by the stress check's supports. Choose a mode to see its shape over the part, swinging to and fro. It is an indicative result, not a certification.",
    ),
    (
        "freq:Material",
        "What the part is made of for the frequencies.",
        "Chooses the material whose stiffness and weight set the frequencies. It is the same choice as in the Stress check window, so changing it here changes it there too.",
    ),
    (
        "freq:Fix selected face",
        "Clamp the selected face: no movement.",
        "Adds a fixed support on the face selected in the 3D view: it neither moves nor turns. The support is shared with the Stress check window.",
    ),
    (
        "freq:Pin selected face",
        "Hold the selected face but let it turn.",
        "Adds a pinned support on the face selected in the 3D view: it stays in place but may turn. The support is shared with the Stress check window.",
    ),
    (
        "freq:Modes",
        "How many of the lowest modes to find.",
        "The number of natural frequencies worked out, from the lowest up. More modes take a little longer; the lowest ones matter most.",
    ),
    (
        "freq:Pieces",
        "How many pieces the part is cut into.",
        "The part is cut into this many pieces along its axis, each with its own section. More pieces follow the shape better and give more exact higher modes.",
    ),
    (
        "freq:Mode",
        "Show this mode's shape over the part.",
        "Chooses the mode drawn over the 3D view. The line gives its frequency, what kind of movement it mostly is and how much of the mass moves along one axis.",
    ),
    (
        "freq:Show mode shape",
        "Draw the chosen mode over the part.",
        "Draws the edges of the part moved as in the chosen mode, blue where it keeps still and red where it moves most. Untick it to see the part alone.",
    ),
    (
        "freq:Animate",
        "Let the drawn shape swing to and fro.",
        "Swings the drawn mode shape slowly back and forth so the movement is easy to follow. The speed on screen is not the real frequency.",
    ),
    (
        "freq:Amplitude",
        "How far the drawn shape swings.",
        "The largest swing of the drawn shape, in per cent of the part's length. It only changes the picture: a mode shape has no real size.",
    ),
    (
        "freq:Run",
        "Work out the natural frequencies.",
        "Sends the part, its supports and these settings to the analysis and lists the modes found. The result is indicative, not a certification.",
    ),
    (
        "freq:Close",
        "Close the frequencies window.",
        "Closes the window and takes the mode shape off the view. The supports stay in the part's stress check setup.",
    ),
    (
        "freq:Save report",
        "Save the frequencies as a text file.",
        "Asks where to save, then writes every mode with its frequency, period, kind and mass share, the warnings and the disclaimer to a text file.",
    ),
    (
        "Tolerance Stack",
        "Add up the tolerances of a chain of sizes.",
        "Opens a window where you type a chain of dimensions with their tolerances. It works out the closing dimension by worst case, root sum of squares and a Monte Carlo run with a histogram. It is an indicative result, not a certification.",
    ),
    (
        "stack:Name",
        "The name of this dimension.",
        "A short name for the dimension, shown in the shares and the report. Left empty it is called D and its number.",
    ),
    (
        "stack:Nominal",
        "The nominal size of this dimension, mm.",
        "The size the drawing gives for this dimension, in millimetres, before any tolerance. Type a number; a comma works as the decimal mark too.",
    ),
    (
        "stack:Upper",
        "The upper deviation, mm (+0.1).",
        "How much larger than nominal this dimension may be, in millimetres, with its sign: type 0.1 for +0.1. Left empty it is 0.",
    ),
    (
        "stack:Lower",
        "The lower deviation, mm (-0.1).",
        "How much smaller than nominal this dimension may be, in millimetres, with its sign: type -0.1 for -0.1. Left empty it is 0.",
    ),
    (
        "stack:Direction",
        "Whether it adds to or takes from the gap.",
        "Adds means this dimension makes the closing dimension larger as it grows; takes away means it makes it smaller. Go round the chain from one side of the gap to the other.",
    ),
    (
        "stack:Distribution",
        "How the sizes spread within the band.",
        "Normal: most parts are near the middle and the band is three standard deviations each way. Uniform: any size in the band is as likely as any other.",
    ),
    (
        "stack:Remove",
        "Take this dimension out of the chain.",
        "Removes the dimension from the chain. The last one cannot be removed: a chain needs one at least.",
    ),
    (
        "stack:Add dimension",
        "Add a dimension to the chain.",
        "Adds an empty row at the end of the chain. Type its nominal size and deviations, and choose whether it adds or takes away.",
    ),
    (
        "stack:Lower limit",
        "The smallest closing size allowed, mm.",
        "The smallest the closing dimension may be, for instance 0 for a gap that must not close. Left empty there is no lower limit.",
    ),
    (
        "stack:Upper limit",
        "The largest closing size allowed, mm.",
        "The largest the closing dimension may be. Left empty there is no upper limit. The limits are drawn on the histogram.",
    ),
    (
        "stack:Monte Carlo",
        "How many random builds to try.",
        "Builds the chain this many times with random sizes from each spread and counts the results in a histogram. The seed is fixed, so the same chain gives the same numbers.",
    ),
    (
        "stack:Histogram",
        "How the closing sizes of the samples spread.",
        "Each bar counts the random builds whose closing dimension fell in its range. Bars outside the limits are red; the limits are the upright lines.",
    ),
    (
        "stack:Run",
        "Work out the stack-up.",
        "Sends the chain to the analysis: worst case, root sum of squares, the statistics and, when chosen, the Monte Carlo run. The result is indicative, not a certification.",
    ),
    (
        "stack:Close",
        "Close the tolerance stack window.",
        "Closes the window. The chain you typed is kept for when you open it again in this session.",
    ),
    (
        "stack:Save report",
        "Save the stack-up as a text file.",
        "Asks where to save, then writes the chain, the results, each dimension's share, the histogram counts, the warnings and the disclaimer to a text file.",
    ),
    (
        "render:Ground",
        "A floor under the model.",
        "Adds a floor under the model that catches its shadow, so the model does not seem to float.",
    ),
    (
        "render:Shadows",
        "Soft shadows from the sky.",
        "Lets parts shade each other and the ground. Turn it off for a flat look.",
    ),
    (
        "render:Reflections",
        "Mirror reflections on glossy metal.",
        "Shiny parts show the sky and the parts around them. Turn it off to draw faster.",
    ),
    (
        "render:Dark corners",
        "Darken corners and creases a little.",
        "Makes the places where surfaces meet a little darker, as in real light, so shapes look more solid.",
    ),
    (
        "render:Lighting",
        "Choose how the picture is lit.",
        "Daylight is the usual look; Studio gives soft light from three sides on a grey floor. Overcast is even light with no hard shadows, and Night is dark with one warm lamp. Custom lets you set the sun, the sky and the lamps yourself.",
    ),
    (
        "render:Sun direction",
        "Turn the sun round the model.",
        "The compass direction the sun shines from, seen from above: 0 is towards the back (+Y) and 90 towards the right (+X). Shadows fall the other way. Shown when Lighting is Custom.",
    ),
    (
        "render:Sun height",
        "Raise or lower the sun.",
        "How high the sun stands over the horizon. At 90 degrees it is straight above and shadows lie under things; low down, shadows get long.",
    ),
    (
        "render:Sun strength",
        "Make the sun stronger or weaker.",
        "0 turns the sun and the fill lights off, so only the sky lights the model; 1 is the usual strength and 10 is very bright. The picture is cut at white, so very strong light can burn out.",
    ),
    (
        "render:Sun softness",
        "Make the shadows sharp or soft.",
        "A small sun gives sharp shadows and a big one gives soft shadows with blurred edges. Soft shadows take a little longer to draw.",
    ),
    (
        "render:Sky strength",
        "Make the sky brighter or darker.",
        "Changes the sky you see and the soft light it gives from all sides. 0 is a black sky with no light from it; 1 is the usual sky, and 4 is very bright.",
    ),
    (
        "render:Exposure",
        "Brighten or darken the whole picture.",
        "Type a number of stops from -4 to 4. Each stop doubles the light (+1) or halves it (-1), like the exposure of a camera. 0 leaves the picture as it is.",
    ),
    (
        "render:Add light",
        "Add a lamp to the picture.",
        "Adds a lamp above and in front of the model. Change its place with x, y and z in millimetres and its strength next to them. You can have up to 4 lamps.",
    ),
    (
        "render:Remove light",
        "Take this lamp away.",
        "Removes the lamp on this row from the picture. The other lamps stay, and the list closes up.",
    ),
    (
        "render:Light position",
        "Where the lamp is, in millimetres.",
        "x, y and z are the place of the lamp in the coordinates of the model, in millimetres. Z is up. A lamp casts shadows and lights more the closer it is.",
    ),
    (
        "render:Light strength",
        "How bright the lamp is.",
        "1 lights a surface facing the lamp, one model size away, as much as a white light of strength 1. A lamp twice as far gives a quarter of the light. Use a number from 0 to 100.",
    ),
    // ---- the flat pattern window
    (
        "sheet:Show unfolded",
        "Show the flat blank in the 3D view.",
        "Replaces the folded part in the 3D view with the flat shape it is cut from. Press the same button again, now called Show folded, to see the bent part again.",
    ),
    (
        "sheet:Show folded",
        "Show the bent part again.",
        "Takes the flat blank out of the 3D view and shows the folded part, as it is built.",
    ),
    (
        "sheet:Save DXF",
        "Write the flat shape as a DXF file.",
        "Asks where to save, then writes the outline and the holes on a layer called CUT and each bend line on a layer called BEND. A laser or a punch can cut from this file. A cut that cannot be laid flat is not in it: the window lists it under Check before cutting.",
    ),
    (
        "sheet:Deduction radius",
        "Inner bend radius of the row, in mm.",
        "The inner radius the row is for. Leave it blank to use the radius of the sheet. A bend gets the row only when its radius is the same.",
    ),
    (
        "sheet:Deduction angle",
        "Bend angle of the row, in degrees.",
        "The angle the row is for, above 0 and below 180. A bend gets the row only when its angle is the same.",
    ),
    (
        "sheet:Deduction value",
        "Bend deduction from the press brake table, in mm.",
        "How much shorter the flat blank is than the two legs measured to the sharp corner. The bend allowance is twice the outside setback minus this number. It must stay below that setback.",
    ),
    (
        "sheet:Set deduction",
        "Add the row, or replace the one that matches.",
        "Stores the row for the material and thickness of this sheet. Bends of that angle and radius then take their flat length from the row in the flat pattern, the DXF and the bend table.",
    ),
    (
        "sheet:Clear deductions",
        "Remove every row of the table.",
        "Takes all rows out. The bends go back to the K-factor, and the flat pattern is made again.",
    ),
    (
        "sheet:Close",
        "Close the flat pattern window.",
        "Closes the window. If the part was shown flat in the 3D view, it is shown folded again.",
    ),
    // ---- the Sculpt tab (F14.2)
    (
        "Create Sculpt",
        "Make a sculpt on the part in front.",
        "Lays one fine skin over a frame so you can push, pull and smooth it like clay. The frame is the solid underneath: the bodies of the part (bodies that touch share the skin) or a box, cylinder or sphere. The frame itself does not change, and when its sizes change the sculpt follows.",
    ),
    (
        "Draw",
        "Push the surface out or in with a brush.",
        "Drag over the model to build up the surface under the brush. Tick Cut in to dig into it instead. The depth and the radius are set in the brush panel. One drag is one step for Undo.",
    ),
    (
        "Smooth",
        "Even out bumps and rough spots.",
        "Drag over the model to make the surface under the brush smoother. Each pass takes the sharp bumps down a little more. Use it to clean up after drawing.",
    ),
    (
        "Pinch",
        "Pull the surface together to make a crease.",
        "Drag over the model to draw the surface towards the middle of the brush, which makes sharp ridges and creases. Good for edges, folds and engraved lines.",
    ),
    (
        "Inflate",
        "Swell the surface outwards.",
        "Drag over the model to move the surface under the brush straight out along its own direction, like blowing up a balloon. Tick Cut in to shrink it instead.",
    ),
    (
        "Flatten",
        "Press the surface down to a flat level.",
        "Drag over the model to bring the surface under the brush to one flat level. Use it to make a smooth plateau, or to cut a bump level again.",
    ),
    (
        "Grab",
        "Pull an area of the surface along with the mouse.",
        "Press on the model and drag. The area under the brush follows the mouse sideways and out, like pulling modelling clay. The size of the area is the brush radius.",
    ),
    (
        "Mask",
        "Protect an area from the brushes.",
        "Drag over the model to paint a protected area. The other brushes do not change it until you remove the mask. Handy when you want to work close to a shape you like.",
    ),
    (
        "Layers",
        "Show the layers of the sculpt.",
        "Opens the list of layers. Each layer holds its own strokes, and can be hidden, given a weight, and set to what happens when you change the sizes of the part.",
    ),
    (
        "Heat map",
        "Colour the stretch in the 3D view.",
        "Colours the sculpt from cold blue (not stretched) to hot red (stretched a lot) after you changed a size of the part. Hot areas are where the shape may look wrong and need a re-bake or retarget.",
    ),
    (
        "Stretched areas",
        "List the areas that were stretched.",
        "Opens a list of the places where changing the sizes stretched the sculpt past a limit you set. Pick one and re-bake it, or retarget it, or do it for the whole sculpt.",
    ),
    (
        "Re-bake",
        "Keep the stretched shape as it is.",
        "Makes the shape you see now the new truth for the picked area, or for everything. The shape does not change. Later resizing leaves that area alone instead of playing the brush strokes again.",
    ),
    (
        "Retarget",
        "Play the brush strokes again on the new size.",
        "Throws the stretched result away and plays the saved strokes again on the part as it is now. A brush of 8 millimetres is 8 millimetres again. Works on the picked area, or on everything.",
    ),
    (
        "Loose anchors",
        "Fix bumps that lost their place.",
        "Opens the list of bumps and dents whose place on the part is gone, for example when a face was removed. You can move them onto the nearest place that is left, or delete them.",
    ),
    (
        "Voxel Remesh",
        "Rebuild an even skin over the whole volume (Ctrl+R).",
        "Makes a new, even skin from a grid of small cubes over the whole sculpt as it looks now. Parts that overlap or were pushed into each other melt into one volume with no walls inside, and every layer is kept. Works on a sculpt on a body; the part still drives it.",
    ),
    (
        "Resize frame",
        "Change the sizes of a simple frame.",
        "For a sculpt on a box, a cylinder or a sphere: type new sizes and the sculpt stretches with them. For a sculpt on a real part, change the sizes in Parameters instead.",
    ),
    (
        "Health & Export",
        "Check the shape for printing and save it.",
        "Checks that the shape is closed, how thin its walls are and where it overhangs, and shows the result in a table. Then saves it as STL, 3MF, OBJ or GLB for a printer or another program.",
    ),
    (
        "sculpt:Create",
        "Make the sculpt with these settings.",
        "Makes the sculpt with the name and resolution you typed. A finer skin takes smaller strokes but is slower. You can make it coarser or finer later.",
    ),
    (
        "sculpt:Cancel",
        "Close this window without making anything.",
        "Closes the window and changes nothing in your part.",
    ),
    (
        "sculpt:Skin frame",
        "What the skin hangs on.",
        "The frame is the solid the skin lies on. The bodies of the part are the usual choice: bodies that touch share one skin, and it follows when you change their sizes. A box, a cylinder or a sphere gives a simple frame whose sizes you type here and change later with Resize frame.",
    ),
    (
        "sculpt:Resolution",
        "How fine the skin is.",
        "The number of small cells along one edge. A higher number shows finer detail but takes more time to work with. 24 is a good start.",
    ),
    (
        "sculpt:Radius",
        "The size of the brush.",
        "How far from the middle of the brush the surface is changed, in millimetres. The circle drawn on the model shows the size.",
    ),
    (
        "sculpt:Depth",
        "How deep one touch of the brush is.",
        "The depth in millimetres at the middle of the brush, for each touch. A drag lays touches a little apart and they add up, so a long drag builds more than one click. Tick Cut in to dig instead.",
    ),
    (
        "sculpt:Strength",
        "How much of the effect is applied.",
        "A number from 0.05 to 1. At 1 the brush does all of its work in each touch. At one half it does half, which is gentler. Smooth, Pinch and Flatten use only this number.",
    ),
    (
        "sculpt:Falloff",
        "How the brush fades towards its edge.",
        "Smooth fades softly. Linear fades evenly. Sharp keeps the middle strong and drops fast. Constant works the same everywhere inside the circle.",
    ),
    (
        "sculpt:Cut in",
        "Dig in instead of building up.",
        "When ticked, the brush cuts into the surface (a negative depth) instead of pushing it out. Use it for engraving and dents.",
    ),
    (
        "sculpt:Stop at surfaces",
        "The brush stops before the surface goes through itself.",
        "When ticked (the normal setting), a stroke that would push the skin through itself, such as a dent through the far side of a thin wall, stops where the surfaces would cross. Untick it to let strokes go through; the model can then have crossing faces that a printer cannot use.",
    ),
    (
        "sculpt:Symmetry X",
        "Mirror each stroke across the X plane.",
        "Every stroke is repeated on the other side of the middle plane that cuts the X axis, so both sides of the part get the same shape.",
    ),
    (
        "sculpt:Symmetry Y",
        "Mirror each stroke across the Y plane.",
        "Every stroke is repeated on the other side of the middle plane that cuts the Y axis, so both sides of the part get the same shape.",
    ),
    (
        "sculpt:Symmetry Z",
        "Mirror each stroke across the Z plane.",
        "Every stroke is repeated on the other side of the middle plane that cuts the Z axis, so the top and the bottom get the same shape.",
    ),
    (
        "sculpt:Radial count",
        "Repeat each stroke round the Z axis.",
        "Repeats every stroke this many times evenly round the vertical axis, like the petals of a flower. 1 means no repeat.",
    ),
    (
        "sculpt:Stop sculpting",
        "Put the brush down.",
        "Turns the brush off, so the left mouse button turns the 3D view again. Pressing Esc does the same.",
    ),
    (
        "sculpt:Invert mask",
        "Swap the protected and the free places.",
        "Every place that was protected becomes free to sculpt, and every free place becomes protected. A quick way to protect everything except one spot: paint the spot, then invert.",
    ),
    (
        "sculpt:Clear mask",
        "Remove all protection from the layer.",
        "Takes the mask off the layer, so every brush works everywhere again. The shape does not change.",
    ),
    (
        "sculpt:Show layer",
        "Show or hide this layer.",
        "A hidden layer keeps all its strokes but is not part of the shape. Use it to compare the part with and without the layer.",
    ),
    (
        "sculpt:Stretch mode",
        "What this layer does when the sizes change.",
        "Pick how the layer follows when you change the sizes of the part: it keeps its depth, it keeps its proportions, or it is left free. The shape does not jump when you change the mode.",
    ),
    (
        "sculpt:Keep depth",
        "Bumps keep their depth in millimetres.",
        "When the part grows or shrinks, a 2 millimetre emboss stays 2 millimetres deep, only moved to the new place. Pick this for text, logos and engravings.",
    ),
    (
        "sculpt:Keep proportions",
        "Bumps grow and shrink with the part.",
        "When the part gets twice as high, a bump a fifth of the height stays a fifth of the height, so it gets twice as high too. Pick this for organic shapes like a rounded belly.",
    ),
    (
        "sculpt:Free",
        "The layer is left as it is.",
        "The layer does not follow size changes by itself. You steer it with Re-bake and Retarget. Pick this when you want full control.",
    ),
    (
        "sculpt:Layer weight",
        "How much of the layer is applied.",
        "From 0 (nothing) to 1 (all). Half a weight gives half of every bump and dent of the layer.",
    ),
    (
        "sculpt:Add layer",
        "Add an empty layer.",
        "Adds a new layer on top, with the name you typed. Strokes go on the layer you have picked. Keep separate things on separate layers.",
    ),
    (
        "sculpt:Rename layer",
        "Give the picked layer a new name.",
        "Changes the name of the picked layer to the one you typed. Names must be different from each other.",
    ),
    (
        "sculpt:Delete layer",
        "Delete the picked layer.",
        "Removes the picked layer with all its strokes. You can take this back with Undo.",
    ),
    (
        "sculpt:Stretch limit",
        "The stretch above which an area is listed.",
        "A number above 1. At 1.2 a place is listed when its surface was stretched by more than a fifth. Lower it to see small changes too.",
    ),
    (
        "sculpt:Re-bake area",
        "Keep the picked area as it is now.",
        "Makes the picked stretched area the new truth. The shape does not change, and later resizing leaves the area alone.",
    ),
    (
        "sculpt:Re-bake all",
        "Keep the whole sculpt as it is now.",
        "Makes the whole shape the new truth. The shape does not change, and later resizing leaves it alone.",
    ),
    (
        "sculpt:Retarget area",
        "Play the strokes again on the picked area.",
        "Throws the stretched result of the picked area away and plays its saved strokes again on the part as it is now.",
    ),
    (
        "sculpt:Retarget all",
        "Play all the strokes again.",
        "Throws the stretched result of the whole sculpt away and plays all the saved strokes again on the part as it is now.",
    ),
    (
        "sculpt:Remesh",
        "Make the skin finer or coarser.",
        "Builds the skin again with the number of cells you typed. A finer skin shows smaller detail and takes more time to work with. Your strokes are carried over by position, and loose anchors are dropped.",
    ),
    (
        "sculpt:Reattach",
        "Move the picked anchor onto the part.",
        "Moves the picked bump or dent onto the nearest place of the part that still exists, adding to what is there.",
    ),
    (
        "sculpt:Reattach all",
        "Move all loose anchors onto the part.",
        "Moves every loose bump and dent onto the nearest place of the part that still exists.",
    ),
    (
        "sculpt:Delete anchors",
        "Delete all loose anchors.",
        "Deletes every bump and dent that lost its place. The rest of the sculpt does not change. You can take this back with Undo.",
    ),
    (
        "sculpt:Frame size",
        "A size of the frame in millimetres.",
        "Type a number above zero. The frame and the sculpt on it get this size when you press Apply sizes.",
    ),
    (
        "sculpt:Apply sizes",
        "Change the frame to these sizes.",
        "Changes the frame and stretches the sculpt with it. The window then tells how much the sculpt was stretched at most.",
    ),
    (
        "sculpt:Run check",
        "Check the shape for printing.",
        "Looks at the shape for holes, flipped faces, crossings, thin walls and overhangs, and lists what it found.",
    ),
    (
        "sculpt:Show overhangs",
        "Colour the overhangs purple in the 3D view.",
        "Paints purple the places that lean out more than the limit, which need support when printed upright. They are the triangles the last check listed, so press Run check again after you change the shape.",
    ),
    (
        "sculpt:Show thin walls",
        "Colour the thin walls orange in the 3D view.",
        "Paints orange the places where the wall is thinner than the wall limit. They are the triangles the last check listed, so press Run check again after you change the shape or the limit.",
    ),
    (
        "sculpt:Export STL",
        "Save the shape as an STL file.",
        "Writes the shape as an STL file, the usual file for 3D printers. Check the shape first: a printer needs a closed shape.",
    ),
    (
        "sculpt:Export 3MF",
        "Save the shape as a 3MF file.",
        "Writes the shape as a 3MF file, a newer file for 3D printers that many slicers read.",
    ),
    (
        "sculpt:Export OBJ",
        "Save the shape as an OBJ file.",
        "Writes the shape as an OBJ file, with a small material file next to it, for other 3D programs.",
    ),
    (
        "sculpt:Export GLB",
        "Save the shape as a GLB file.",
        "Writes the shape as a GLB file, a compact file for viewers, games and the web.",
    ),
    // ---- the feature windows
    (
        "dialog:OK",
        "Make the feature.",
        "Gives the command for real and closes the window. The part changes and the step can be undone with Undo. The orange shape you saw is what you get.",
    ),
    (
        "dialog:Cancel",
        "Close without making anything.",
        "Closes the window and takes the orange preview away. The part stays exactly as it was. Pressing Escape does the same.",
    ),
    (
        "dialog:Add selected edge",
        "Use the edges you selected.",
        "First click an edge in the 3D view, so that it lights up. Hold Ctrl and click more edges to round several at once. Then press this button to add all of them to the list. Remove one with the small x beside it.",
    ),
    (
        "dialog:Add selected face",
        "Use the faces you selected.",
        "First click a face in the 3D view, so that it lights up. Hold Ctrl and click more faces to take several. Then press this button to use them here. The small x beside one takes it away again.",
    ),
    (
        "dialog:Use selected",
        "Use the face or edge you selected.",
        "First click a face or an edge of one of the parts in the 3D view, so that it lights up. Then press this button to hold it to the constraint. Do the same for the second part.",
    ),
    (
        "dialog:Browse",
        "Choose the file from your folders.",
        "Opens a list of your files so you can pick the part or assembly, instead of typing where it is.",
    ),
    (
        "dialog:Remove",
        "Take this one out of the list.",
        "Removes the sheet, view, note or other row this cross stands beside. Undo brings it back.",
    ),
    (
        "spacemouse:Reset",
        "Put every SpaceMouse setting back.",
        "Sets the speeds, the dead zone, the one-motion choice and the reversed axes back to how they were when the program was new, and turns the SpaceMouse on.",
    ),
    (
        "spacemouse:Done",
        "Close the SpaceMouse window.",
        "Closes the window. Every change you made in it is already in use and is kept for the next time. Pressing Escape does the same.",
    ),
    (
        "messages:Status line",
        "Show the earlier messages.",
        "The line shows the latest thing the program said, with a mark for how serious it is: a round i for information, a tick for done, a triangle for a warning and a cross for an error. Click it to open the list of earlier messages, newest first, with the time each was said.",
    ),
    (
        "messages:Close",
        "Close this message.",
        "Takes the message card away, or closes the list of messages. The message stays in the list until you clear it. An error card stays until you close it; a warning goes away by itself after a few seconds.",
    ),
    (
        "messages:Clear",
        "Empty the list of messages.",
        "Removes every message from the list. It does not change your document. The status line keeps showing the latest line until the program says something new.",
    ),
    (
        "messages:Problem count",
        "Show what is wrong now.",
        "How many errors (a cross in a ring) and warnings (a triangle) the open documents have now: features that do not build and a sketch that does not solve. Click it to open the Problems list. The count goes down by itself when a problem is put right.",
    ),
    (
        "messages:Problems",
        "What is wrong now.",
        "Lists every problem the open documents have now, errors first, then in the order of the feature tree, with the active document first. A problem leaves the list by itself when it is put right; closing its card does not take it away.",
    ),
    (
        "messages:History",
        "Everything the program said.",
        "Lists every message of this session, newest first, with the time (UTC). A message about problems says when they were solved. Copy puts the whole list on the clipboard; Clear empties it.",
    ),
    (
        "messages:Show",
        "Show what this is about.",
        "Chooses the feature in the tree (in its own document), or opens the sketch's own list of problems with the first one selected. When the card is about several problems, it opens the Problems list.",
    ),
    (
        "messages:Fix",
        "Put the problem right.",
        "Does the most likely fix: opens the feature's dialog, opens the sketch, or undoes the last change. It is only offered when it can work (Undo only while there is something to undo).",
    ),
    (
        "messages:Copy",
        "Copy the words to the clipboard.",
        "Puts the problem's words (or, under History, every message with its time) on the clipboard, for a report or a note. Nothing in the document changes.",
    ),
    (
        "messages:Suppress",
        "Leave this feature out of the part.",
        "Suppresses the feature: the part is built without it, so the problem is hidden rather than fixed. Undo, or Unsuppress in the tree's menu, brings it back.",
    ),
    (
        "messages:Roll back here",
        "Build the part only up to just before this feature.",
        "Moves the end mark of the tree to just before the feature, so you see the part as it was before it and can change what comes earlier. Roll forward in the tree brings the rest back.",
    ),
    (
        "messages:Ignore",
        "Stop counting this kind of warning here.",
        "Ignores this kind of warning in this document for the rest of the session: it no longer counts in the status bar and no longer pops up. It is still listed under Problems, in the Ignored part, where Stop ignoring brings it back. Errors cannot be ignored.",
    ),
    (
        "messages:Stop ignoring",
        "Count this kind of warning again.",
        "Takes back Ignore: this kind of warning counts in the status bar again, is listed with the other problems and may pop up as a card.",
    ),
    (
        "messages:Dismiss",
        "Take this problem away.",
        "Removes the report of a command that crashed from the list, once you have read or copied it. Nothing in the document changes: it was put back as it was before the command.",
    ),
    (
        "messages:Copy details",
        "Copy a report of the crash.",
        "Puts what is needed to report the bug on the clipboard: the version of the program, the command, what it was given and what it said. Paste it into a bug report or a mail.",
    ),
    (
        "settings:Pop up",
        "Choose which problems pop up as a card.",
        "Errors and warnings: both come up as a card at the bottom right of the view. Errors only: warnings are counted and listed but do not pop up. None: nothing pops up by itself. The status bar, its count and the Problems list are always there.",
    ),
    (
        "settings:Over-constraining dimension",
        "What a dimension that repeats or fights the others becomes.",
        "Ask opens a small window each time. Make it a reference keeps the new dimension as a reference: it shows the size in brackets and does not drive it. Keep it driving takes out the constraints it repeats or fights, so the new one drives; Undo brings them back.",
    ),
    (
        "overconstrain:Make it a reference",
        "Add it as a reference dimension.",
        "The new dimension is added in brackets: it shows the size and follows the geometry, but does not drive it, so the sketch stays as it is.",
    ),
    (
        "overconstrain:Keep it driving",
        "Let the new dimension drive.",
        "The new dimension drives the sketch, and the constraints it repeats or fights are taken out. The status line names them; Undo brings them back.",
    ),
    (
        "overconstrain:Cancel",
        "Do not add the dimension.",
        "Closes the window without adding the dimension. The sketch stays as it was.",
    ),
    (
        "sketch:Problems",
        "List what keeps the sketch from solving or closing.",
        "Opens the sketch's problems: constraints that conflict, constraints that repeat what the others already hold, and loose ends of the outline with the gap to the nearest other end. Click a row to select it; Previous and Next step through them.",
    ),
    (
        "sketch:Previous problem",
        "Go to the problem before this one.",
        "Selects the problem above in the list and brings it to the middle of the canvas. From the first one it goes round to the last.",
    ),
    (
        "sketch:Next problem",
        "Go to the next problem.",
        "Selects the next problem in the list and brings it to the middle of the canvas. From the last one it goes round to the first.",
    ),
    (
        "sketch:Problem row",
        "Select it in the sketch.",
        "Selects the curves and points this problem is about and brings them to the middle of the canvas, so you can delete a constraint or join the loose ends.",
    ),
    (
        "dialog:Close window",
        "Close this window.",
        "Closes the window. Pressing Escape does the same. What you changed in it is kept; a window that makes something closes without making it.",
    ),
    (
        "cam:Add a part",
        "Put a part on the sheet.",
        "Choose a part file with a flat face. It is laid on the sheet in the first free place, and the tool's path round it is worked out at once.",
    ),
    (
        "cam:Lay out again",
        "Place all the parts anew.",
        "Arranges every part on the sheet so that they fit close together. Parts you have moved by hand are put somewhere new too.",
    ),
    (
        "Save a Copy",
        "Write a copy of this document to another file.",
        "Makes a new file with everything in the document as it is now. The document you work in stays the same file. It also works on a read-only document, and the copy can be edited.",
    ),
    (
        "Pack and Go",
        "Gather the document and all its files in one folder.",
        "Copies this document and every file it needs (parts, imported bodies, parameter files) into a folder you choose and changes the paths inside, so the folder can be sent or moved. The open document stays as it is.",
    ),
    (
        "References",
        "List the files this document uses.",
        "Shows every file the document refers to, with when it was changed and whether it is missing or has changed since it was read. From here you can swap a file for another or read them all again.",
    ),
    (
        "Document History",
        "Show state, revisions and who changed what.",
        "Opens a window where you set the state (Draft, In review, Released), make the document read-only, keep numbered revisions and see the list of changes with who made them and when.",
    ),
    (
        "Project",
        "Open a working folder with shared libraries.",
        "A project is a file in a folder that names the folders of shared parts, catalogues and templates. Open one here, make a new one, or just open a document inside a project folder and the project follows.",
    ),
    (
        "project:Name",
        "The name of the new project.",
        "The project file is called after this name, with the ending .npcproject. Use a short name without slashes.",
    ),
    (
        "project:Folder",
        "The folder the new project lives in.",
        "Type the path of the folder. It is made if it is not there, and the project file is put in it. Paths named in the project later are counted from this folder.",
    ),
    (
        "project:Make",
        "Make the project in that folder and open it.",
        "Writes the project file and opens the project. Nothing else is made or moved; add the library and catalogue folders afterwards.",
    ),
    (
        "project:Path",
        "The project file, or a folder that has one.",
        "Type the path of a .npcproject file, or of a folder with one in it or above it. Documents opened from a project folder bring their project along by themselves.",
    ),
    (
        "project:Open",
        "Open this project.",
        "Opens the project named in the field. The project that was open is closed, but your documents stay as they are.",
    ),
    (
        "project:Recent",
        "Open this recent project.",
        "Opens a project you used before. A project whose file is gone cannot be opened; use Forget to take it off the list.",
    ),
    (
        "project:Forget",
        "Take it off the list of recent projects.",
        "Only the entry in the list goes. The project file and its folders are not touched.",
    ),
    (
        "project:Close",
        "Close the project.",
        "Leaves the project. Its files and your open documents stay as they are, and you can open the project again from the list of recent projects.",
    ),
    (
        "project:Remove",
        "Take this folder out of the project.",
        "Writes the project file without this folder. The folder and the files in it are not touched.",
    ),
    (
        "project:Open part",
        "Open this part from the library.",
        "Opens the part as a document, as Open does. Changes you save go into the library file itself.",
    ),
    (
        "project:Add folder",
        "A folder to add to this list.",
        "Type a path from the project folder (for example parts/bolts) or an absolute path. It may be missing for now; it is then shown as Missing.",
    ),
    (
        "project:Add",
        "Add the folder to the project.",
        "Writes the folder into the project file. The folder is not made if it is not there.",
    ),
    (
        "project:Material",
        "The material new parts start with.",
        "Written in the project file for the people and tools that work in the project. Leave it empty for no default.",
    ),
    (
        "project:Set material",
        "Save the default material in the project.",
        "Writes the material into the project file. An empty field clears it.",
    ),
    (
        "Record Macro",
        "Start recording what you do.",
        "From now on the commands you run that change something are written down. Stop with Stop Recording and give the macro a name. Looking around, zooming and file commands are not recorded.",
    ),
    (
        "Stop Recording",
        "Stop recording and keep it as a macro.",
        "Ends the recording and asks for a name. The steps are saved in a file, and you can play them again on any document with Play Macro.",
    ),
    (
        "Play Macro",
        "Run a saved macro again.",
        "Opens the list of macros. Choose one and press Play: its steps run one after another and the whole run can be undone with one Undo. If a step fails, the run stops and says which step it was.",
    ),
    (
        "Macros",
        "Show, rename and delete saved macros.",
        "Lists your macros with their steps. You can mark a number in a step to be asked for it each time the macro is played, rename a macro or delete it.",
    ),
    (
        "files:Replace",
        "Use another file in place of this one.",
        "Pick a file to use wherever the document uses this one. It must be the same kind of file. Undo brings the old file back. This is also how you repair a missing file.",
    ),
    (
        "files:Update",
        "Read the files again.",
        "Looks at every file the document uses and makes the document rebuild from the ones that changed on the disk. Nothing in the document is edited.",
    ),
    (
        "files:Pack",
        "Copy everything into the folder.",
        "Copies the document and all its files into the folder named above and rewrites the paths. It stops with a message if a file is missing or the folder is not empty, unless you allowed that.",
    ),
    (
        "files:Read-only",
        "Refuse edits to this document.",
        "A read-only document cannot be changed: edits are refused with a message. You can still look at it and save a copy. The setting is kept in the file, so it stays when the file is opened again.",
    ),
    (
        "files:Set name",
        "Use this name in the list of changes.",
        "The list of changes records who made each change. By default it is the name of the computer user. Type another name here if you want that one used instead.",
    ),
    (
        "files:Save revision",
        "Keep the document as it is as a numbered revision.",
        "Saves a complete copy of the document, with your note, in a folder beside the file. Revisions are only added, never overwritten, so you can always come back to them.",
    ),
    (
        "files:Open revision",
        "Open this revision to look at it.",
        "Opens the revision as a separate read-only document, so you can look at it without changing your work. Use Save a Copy if you want to keep it as a file.",
    ),
    (
        "files:Restore revision",
        "Make the document equal to this revision.",
        "Replaces the content of the document with this revision. It is one step, so Undo brings your latest work back. The other revisions and the list of changes are kept.",
    ),
    (
        "macros:Ask",
        "Ask for this value each time.",
        "Marks this value as a variable. When the macro is played you can type a different value, such as another length. The recorded value is the one suggested. Press again to take the mark away.",
    ),
    (
        "macros:Play",
        "Run the macro on the open document.",
        "Runs every step in order. The values you typed above are used for the marked numbers. All steps count as one change, so one Undo takes them all back. A failing step stops the run and is named.",
    ),
    (
        "macros:Rename",
        "Give the macro another name.",
        "Changes the name the macro is saved under. A name that is already used is refused.",
    ),
    (
        "macros:Delete",
        "Delete this macro.",
        "Removes the macro file. Press twice to be sure: the first press only asks. A deleted macro cannot be brought back with Undo.",
    ),
    (
        "quit:Save",
        "Save this document, then go on closing.",
        "Saves the document to its file. A document with no file yet opens the Save as window first. When it is saved, the next document with changes is asked about, and then the program closes.",
    ),
    (
        "quit:Dont save",
        "Close without saving this document.",
        "Throws away the changes made to this document since it was last saved. The next document with changes is asked about, and then the program closes.",
    ),
    (
        "quit:Dont save any",
        "Close without saving any document.",
        "Throws away the changes of every open document that has any, and closes the program at once. Use Cancel if you are not sure.",
    ),
    (
        "quit:Cancel",
        "Keep the program open.",
        "Stops closing the program. Nothing is saved or thrown away, and every document stays open as it was. Esc does the same.",
    ),
    (
        "about:Copy diagnostics",
        "Copy facts about this program for a report.",
        "Puts the version, the build, the system, the graphics card, the display scale, the settings that matter, the last 200 lines of the log and the state of autosave on the clipboard. Your home folder and user name are left out, and so is every document.",
    ),
    (
        "about:Save diagnostics",
        "Write the same facts into a text file.",
        "Writes the diagnostics into a text file in your Documents folder, or by the document in front if it has a file. The status line says where. Attach the file to a report.",
    ),
    (
        "crash:Copy diagnostics",
        "Copy facts about the crash for a report.",
        "Puts the crash note, the version, the system, the graphics card, the settings that matter and the last lines of the log on the clipboard, without your home folder or user name, for a report.",
    ),
    (
        "crash:OK",
        "Close this note.",
        "Closes the note about the crash in the last run. It is not shown again. The note stays in the logs folder in the settings folder.",
    ),
    (
        "gpumem:Try again",
        "Draw the 3D views again now.",
        "The graphics card had no free memory, so the 3D views were let go. This builds them again right away. If another program still holds the memory, the note stays and the program tries again every few seconds.",
    ),
    (
        "gpumem:OK",
        "Close this note.",
        "Closes the note about the full graphics memory. Your documents are not changed and a recovery copy was written. If the memory runs out again, the note comes back.",
    ),
    (
        "recover:Pick",
        "Recover this document.",
        "Ticked documents are opened by Recover selected. A document that is not ticked is thrown away when you press Recover selected.",
    ),
    (
        "recover:Recover all",
        "Open every copy that autosave kept.",
        "Opens each document as it was at its last autosave, with unsaved changes. It belongs to its own file again, so Save writes there. Save it soon: the copy is all there is.",
    ),
    (
        "recover:Recover selected",
        "Open the ticked copies, throw away the rest.",
        "Opens the ticked documents as they were at their last autosave, with unsaved changes. The copies that are not ticked are deleted for good.",
    ),
    (
        "recover:Discard",
        "Throw away every copy autosave kept.",
        "Deletes the copies of the documents the program had not saved when it stopped. Your own files are not touched. This cannot be undone.",
    ),
    (
        "settings:Autosave",
        "Keep copies of unsaved work for a crash.",
        "Every few minutes, each document with unsaved changes is copied to the recovery folder in the settings folder. Your own files are never written. If the program stops without saving, the copies are offered at the next start.",
    ),
    (
        "settings:Autosave minutes",
        "How often the copies are made.",
        "The minutes between two autosaves. A copy is only made of a document that changed since the last one. A shorter time loses less work in a crash.",
    ),
    (
        "macros:Save",
        "Keep the recording as a macro.",
        "Saves the recorded steps under this name. Macros are kept in the macros folder of the project, or in the settings folder when there is no project.",
    ),
    (
        "macros:Discard",
        "Throw the recording away.",
        "Closes this window without saving. The recorded steps are forgotten once you record again.",
    ),
    (
        "rules:New rule",
        "Make a new rule.",
        "Adds a small program to the document. Rules can set parameters, hide features, write properties or ask you a question with sliders. A new rule starts with a line that writes a greeting, to show where to begin.",
    ),
    (
        "rules:Save",
        "Keep the changes to the rule.",
        "Writes the rule with its new name, script and switches into the document. Until you save, the rule runs as it was.",
    ),
    (
        "rules:Check",
        "Look for mistakes in the script.",
        "Reads the script without running it, and tells you the line where something is wrong and what.",
    ),
    (
        "rules:Run",
        "Run the rule now.",
        "Runs the rule on this document. What it did is shown below. If the rule asks a question, a window with sliders and choices opens, and the part follows your answers before you say OK.",
    ),
    (
        "rules:Remove",
        "Take the rule away.",
        "Deletes the rule from the document. Undo brings it back.",
    ),
    (
        "settings:Copy MCP json",
        "Copy the settings to paste into an AI program.",
        "Copies the MCP settings as text. Paste it into the settings file of Claude Desktop, Antigravity or another AI program that reads an mcpServers list, then restart that program. Keep this window open: the AI program connects to it.",
    ),
    (
        "settings:Copy Claude Code command",
        "Copy the line that adds this to Claude Code.",
        "Copies one command line. Paste it into a terminal and press Enter: Claude Code then knows how to reach this window. Keep this window open while you work.",
    ),
    (
        "settings:Copy MCP command",
        "Copy only the program and its argument.",
        "Copies the command an AI program starts to reach this window (the program and --mcp-stdio), for AI programs that ask for a command and arguments in separate boxes.",
    ),
    (
        "settings:Agent panel",
        "Show or hide the agent panel.",
        "Turns the panel on the right side on or off. It shows what an AI assistant connected to this program is doing. You can also close it with the cross on its tab, and open it again from View. The choice is kept for the next time.",
    ),
    (
        "settings:Navigation cube",
        "Choose how the navigation cube looks.",
        "Changes the colours and shapes of the cube in the corner of the view and of the buttons round it. It does not change what they do. The choice is kept for the next time.",
    ),
    (
        "settings:Look",
        "Choose the colours of the window.",
        "Frost has slate surfaces and Navy has navy surfaces in the dark mode and cream ones in the light mode, both with the orange accent. Rose has soft plum surfaces in the dark mode and blush ones in the light mode, with a pink accent. The 3D view follows, at once and kept for the next time; a selection is orange in every look.",
    ),
    (
        "settings:Mode",
        "Choose dark or light surfaces.",
        "Dark has light text on dark surfaces and Light has dark text on light ones, in the look chosen above. The key for Light or dark theme switches it too. The choice is kept for the next time.",
    ),
    (
        "settings:Layout",
        "Choose how the panels are laid out.",
        "Classic puts the ribbon on top and the panels beside the 3D view. Floating lets the 3D view fill the window, with the panels as cards over it and one top bar with the tabs and a command search. The choice is kept for the next time.",
    ),
    (
        "topbar:Search commands",
        "Find a command by its name or tip (Ctrl+K).",
        "Type a few letters of a button, its tip or its command name. The list shows where each one is and its key. Up and Down choose, Enter runs it as its button would, Escape closes the list. Grey entries say why they cannot run now.",
    ),
    (
        "topbar:Search result",
        "Run this command.",
        "Runs what the button of this name does, in the tab and group shown beside it. A grey entry cannot run now and says why. Enter runs the chosen entry; Up and Down choose another.",
    ),
    (
        "floating:Collapse card",
        "Fold this card to its title.",
        "Folds the card down to a small pill with its name, so more of the model is seen. Press the pill to open the card again where it was. The window keeps this for the next time.",
    ),
    (
        "floating:Open card",
        "Open this card again.",
        "Opens the folded card at the place and size it had. Its tab can be dragged into the side of the 3D view to dock it there, and back out to float it again.",
    ),
    (
        "settings:Radial menu",
        "Right-drag on a figure for a ring of commands.",
        "With this on, a right drag that starts on a face, edge or sketch object opens a ring of commands for it. Hold Shift for the ring of its body, Ctrl for the ring of empty space or the open sketch. Let go in a sector to run it, or press Esc. A right drag on empty space still moves the view.",
    ),
    (
        "settings:Infer constraints",
        "Hold lines level, on middles and on curves as you draw.",
        "The pointer is drawn to level, upright, parallel, square and tangent lines, to middles, crossings and curves, and lines up with points you have pointed at; the click adds that constraint with the shape. Hold Shift to draw without it. Type a number for a length (Tab: the angle), Enter places it.",
    ),
    (
        "plane:Distance slider",
        "Drag to move the plane; the number follows.",
        "Drag the knob to set the distance of the plane from the one it is measured from, in steps of half a millimetre, and watch it move in the view. The number field next to it is the same value: type there for other distances or a formula. The slider is grey while the field holds a formula.",
    ),
    (
        "tree:Origin eye",
        "Show or hide the origin planes in the view.",
        "The eye on Origin shows or hides the XY, XZ and YZ planes and the axes together; the eye on one plane shows or hides just that plane. A part with no body yet starts with them shown, and once it has a body they start hidden.",
    ),
    (
        "tree:Mesh eye",
        "Show or hide this mesh in the view.",
        "Hiding is only for looking: the mesh stays in the part, is still measured, and still goes out when the part is exported as a mesh. Suppress it from the menu of the row to leave it out of the part.",
    ),
    (
        "tree:Sculpt eye",
        "Show or hide this sculpt in the view.",
        "The eye on a sculpt shows or hides its skin; the eye on Sculpts does it for every sculpt at once. Hiding is only for looking: the sculpt is not changed or deleted. A sculpt that took the place of a body hides that body's picture too.",
    ),
    (
        "tree:Sketch eye",
        "Show or hide this sketch in the view.",
        "A sketch is drawn dashed in the view until a feature uses it, then hidden; the eye shows or hides it. One sketch can feed several features: click it in the tree (it is drawn in the selection colour) and choose Extrude, Revolve or another feature, which starts with it.",
    ),
    (
        "sketch:Infer constraints",
        "Add constraints while you draw.",
        "When ticked, what a click lands on or lines up with is held by a constraint: a point, a middle, a crossing, a curve, a level or square line, or a point you pointed at (a dashed guide shows it). The line under the canvas says what the click adds. Hold Shift to draw one shape without. Same switch as in Settings.",
    ),
    (
        "settings:Tools",
        "Show the everyday tools or all of them.",
        "Everyday tools keeps the ribbon to what most people use. Everything shows every tool, including the rarely used ones. Nothing is deleted either way, and you can switch back at any time.",
    ),
    (
        "settings:Change key",
        "Choose another key for this.",
        "Click, then press the new key, with Ctrl, Shift or Alt if you like. Escape leaves the key as it was. A key another action uses is refused, and the window tells you which one.",
    ),
    (
        "settings:Reset keys",
        "Put all the keys back.",
        "Gives every action the key the program came with. Your own choices are forgotten, so use it when the keys have become a muddle.",
    ),
    (
        "Customize",
        "Change the keys and the ribbon.",
        "Opens a window where you give any action a key of your own and choose which buttons the ribbon shows. You can also build a Quick access group at the left of every tab. Everything can be put back as it was.",
    ),
    (
        "customize:Page Keys",
        "The keys of the actions.",
        "Shows every action with its key. Click a key, press the new one, and the action has it. A key another action uses is refused and the window says which.",
    ),
    (
        "customize:Page Ribbon",
        "Buttons of the ribbon.",
        "Shows every button of the ribbon. Untick one to take it off its tab, or add it to Quick access to have it at the left of every tab.",
    ),
    (
        "customize:Find",
        "Find a command by name.",
        "Type part of a name to list the matching commands. The command search (Ctrl+K) still finds a command you have taken off the ribbon.",
    ),
    (
        "customize:Tab",
        "Choose the tab to list.",
        "Lists only the commands of one tab, or all of them.",
    ),
    (
        "customize:Show",
        "Show or hide this button.",
        "A ticked button is in the ribbon. Untick it to take it off its tab; tick it again to bring it back. Restore the ribbon puts everything back at once.",
    ),
    (
        "customize:Quick add",
        "Put it in Quick access.",
        "Adds this command to the Quick access group at the left of every tab (not the Sketch tab). The group holds twelve commands.",
    ),
    (
        "customize:Quick remove",
        "Take it out of Quick access.",
        "Removes this command from the Quick access group. It stays in its own tab.",
    ),
    (
        "customize:Quick earlier",
        "Move it one place left.",
        "Moves this command one place earlier in the Quick access group.",
    ),
    (
        "customize:Quick later",
        "Move it one place right.",
        "Moves this command one place later in the Quick access group.",
    ),
    (
        "customize:Restore",
        "Put the ribbon back.",
        "Shows every hidden button again and empties Quick access. The keys are not changed: Reset all keys does that.",
    ),
    (
        "Settings",
        "Look, keys and SpaceMouse.",
        "Opens one window for how the program looks, which key does what, and the SpaceMouse. What you choose is kept for the next time.",
    ),
    (
        "home:Quick start",
        "A short guide, from a part to a print.",
        "Opens a short guide on the Home page: start a part, sketch, extrude, save, print, and where the help is. The full guide, docs/QUICKSTART.md, is in the source tree.",
    ),
    (
        "Keyboard shortcuts",
        "List every keyboard shortcut.",
        "Opens a window with every key the program uses, by area: file, edit, view, the 3D view, sketching and the Print tab. The list is made from the key map itself. F1 opens it too.",
    ),
    (
        "About",
        "Who made Norse ParaCAD.",
        "Shows the name, the version and who made the program, and where the first ideas came from, with the licence line that goes with them.",
    ),
    (
        "explode:New view",
        "Make a new exploded view.",
        "Starts an empty exploded view of this assembly. Add steps to it, each one pulling some parts away, and the slider shows the parts moving apart. You can keep several views.",
    ),
    (
        "explode:Remove view",
        "Delete this exploded view.",
        "Takes the chosen exploded view away, with all its steps. The assembly itself does not change.",
    ),
    (
        "explode:Add step",
        "Add a step to the view.",
        "Adds a step that pulls the ticked parts away in the direction and distance you give. Steps play one after the other as the slider moves from the assembled state to the pulled-apart one.",
    ),
    (
        "explode:Automatic",
        "Pull every part apart for me.",
        "Makes one step for each loose part, moving it away from the held part, nearest first, so that the parts do not run into each other. It replaces the steps the view had.",
    ),
    (
        "explode:Play",
        "Play the view as a movie.",
        "Moves the slider from assembled to pulled apart by itself, so you can watch the parts come away step by step. Press it again to stop.",
    ),
    (
        "explode:Remove step",
        "Take this step away.",
        "Removes this step from the view. The steps after it move up and play in its place.",
    ),
    // ---- the own catalogue (owncatalogueui.rs)
    (
        "Own Catalogue",
        "Your own parts with sizes and supplier data.",
        "Opens your own catalogue: parts you keep for use again, each with a table of sizes (variants) and the supplier's data such as vendor, article number, cost and mass. Add the open part, fill in the table, and place a variant in the assembly with its data as properties.",
    ),
    (
        "owncat:Shared",
        "Show this catalogue folder of the project.",
        "A folder of catalogues that the project file names, shared by everyone who uses the project. Entries you add here are written into that folder.",
    ),
    (
        "owncat:Project",
        "The catalogue kept in this project.",
        "Shows the catalogue in the catalogue folder of the open project. Everyone who works in the project folder sees the same entries.",
    ),
    (
        "owncat:User",
        "Your own catalogue, for every project.",
        "Shows your personal catalogue, kept in the settings folder, so the same parts are at hand whatever project you work in.",
    ),
    (
        "owncat:Entry",
        "Show this entry's table.",
        "Shows the table of this entry below: one row per variant, a column per size from the part and a column per supplier property.",
    ),
    (
        "owncat:Cell",
        "A size of this variant.",
        "The value this variant gives the part's parameter: a number or a formula over the other parameters. Leave it empty to keep the value the part has. It is saved when you leave the box.",
    ),
    (
        "owncat:Property",
        "Supplier data for this variant.",
        "A property this variant brings into the part when it is placed, such as vendor, article number, cost or mass. Cost is in the entry's currency and mass in kilograms. It is saved when you leave the box.",
    ),
    (
        "owncat:Insert",
        "Place this variant in the assembly.",
        "Makes the part in this variant's sizes, with its supplier data as properties, saves it next to the assembly and places it there. Placing the same variant again uses the same file.",
    ),
    (
        "owncat:Delete variant",
        "Take this variant out of the table.",
        "Removes the row from the entry. Parts already placed from it stay as they are in your assemblies.",
    ),
    (
        "owncat:Variant name",
        "The name of a new variant.",
        "Type the name of a new row, such as the supplier's size or article name, then press Add variant. Fill in its sizes and data in the table afterwards.",
    ),
    (
        "owncat:Add variant",
        "Add a row to the table.",
        "Adds a variant with the name typed beside it. Its sizes start as the part has them until you type new ones in the table.",
    ),
    (
        "owncat:Property name",
        "The name of a new property column.",
        "Type the name of a new column of supplier data, such as Colour or Url: letters, digits and underscores, starting with a letter.",
    ),
    (
        "owncat:Add property",
        "Add a property column.",
        "Adds a column of supplier data to the entry. Each variant can then have its own value, which goes into the part's properties when it is placed.",
    ),
    (
        "owncat:Entry name",
        "The name of a new entry.",
        "Type the name the open part gets in the catalogue, then press Add open part.",
    ),
    (
        "owncat:Add open part",
        "Put the open part in the catalogue.",
        "Copies the open part into the catalogue as a new entry. Its plain number parameters, or the columns of its family table, become the table's columns, and the supplier columns vendor, article number, cost and mass are added.",
    ),
    (
        "owncat:CSV file",
        "The CSV file to write or read.",
        "The file the table is written to or read from, inside the project folder unless you give a full path. Spreadsheet programs open it.",
    ),
    (
        "owncat:Export CSV",
        "Write the table to a CSV file.",
        "Writes the variants with their sizes and supplier data to the CSV file, one row per variant, so you can work on it in a spreadsheet.",
    ),
    (
        "owncat:Import CSV",
        "Read rows from a CSV file.",
        "Reads variants from the CSV file: rows with a name already in the table are updated and new ones added. Commas, semicolons and decimal commas are understood, and nothing changes if a line is wrong.",
    ),
    (
        "owncat:Delete entry",
        "Delete this entry from the catalogue.",
        "Deletes the entry's table and its copy of the part from the catalogue. Parts already placed from it stay as they are in your assemblies.",
    ),
    (
        "owncat:Close",
        "Close the Own Catalogue window.",
        "Closes the window. Everything you changed is saved already, so nothing is lost.",
    ),
    // ---- the parts catalogue
    (
        "Catalogue",
        "Standard parts: bolts, nuts, gears, springs.",
        "Opens the parts catalogue: bolts, screws, nuts and washers made to their standards, and gears, springs and sprockets made from the numbers you type. Look one up by words, pick the size or type the parameters, and make it as a part of its own or add it straight to the assembly in front.",
    ),
    (
        "catalogue:Group",
        "Show only this group of parts.",
        "Narrows the list to one group, for example nuts, gears or springs. All shows every kind again. The words in the search box still apply.",
    ),
    (
        "catalogue:Kind",
        "Show this kind of part on the right.",
        "Chooses this kind: the right side of the window shows its size and length, or the parameters to type for a gear or a spring, with its main sizes read out and where they come from. Make a part then makes it.",
    ),
    (
        "catalogue:Make a part",
        "Make this standard part.",
        "Makes the part in the size, length and thread chosen, or from the parameters typed, as a new part in a tab of its own. Its sizes are parameters, so it can be changed afterwards like any other part.",
    ),
    (
        "catalogue:Add to assembly",
        "Put this part in the assembly.",
        "Makes the part, saves it as a file beside the assembly, and places it in the assembly in front, ready to be constrained. The assembly must have a folder: save it first if it has none.",
    ),
    (
        "catalogue:Source",
        "Where the sizes of this part come from.",
        "Names the source the numbers of this size were taken from and how far they were checked. Unverified means nobody has yet compared them with the standard itself, so check the sizes that matter before you rely on them. The made part keeps this in its properties.",
    ),
    (
        "catalogue:param:module",
        "The size of the teeth, in millimetres.",
        "The module is the pitch diameter divided by the number of teeth: twice the module gives teeth twice as big. Gears that mesh must have the same module. With the ISO 54 series chosen, only the modules of that series are taken.",
    ),
    (
        "catalogue:param:module_series",
        "Keep to the ISO 54 modules, or not.",
        "ISO 54 series takes only the preferred modules, such as 1, 1.25, 1.5 and 2, and names the nearest one when another is typed. Any module takes whatever module you write, for a gear that must match one already made.",
    ),
    (
        "catalogue:param:teeth",
        "The number of teeth.",
        "How many teeth the gear or sprocket has. With the module or the chain pitch it sets the pitch diameter, and with the teeth of the other gear it sets the ratio of a pair. Very few teeth give an undercut; the read-out gives the smallest shift that avoids it.",
    ),
    (
        "catalogue:param:pressure_angle",
        "Angle of the tooth flank, in degrees.",
        "The angle of the flanks of the basic rack the teeth are cut by. Twenty degrees is the usual one and the one ISO 53 gives. Gears that mesh must have the same pressure angle.",
    ),
    (
        "catalogue:param:shift",
        "Profile shift, in modules.",
        "Moves the teeth out from the centre (positive) or in (negative) by this many modules, without changing the pitch diameter. A shift avoids undercut on a gear with few teeth, or sets a centre distance. Zero is no shift.",
    ),
    (
        "catalogue:param:face_width",
        "How thick the gear is along its axis.",
        "The width of the teeth along the axis of the gear, or the thickness of the rack. A wider face carries more load. The read-out of a helical gear uses it for the overlap of its teeth.",
    ),
    (
        "catalogue:param:bore",
        "Diameter of the hole for the shaft.",
        "The diameter of the hole through the middle, for the shaft. Write 0 for a gear with no hole. A keyway, if chosen, is sized by this diameter.",
    ),
    (
        "catalogue:param:bore_chamfer",
        "Chamfer on the edges of the bore.",
        "Cuts a 45 degree chamfer of this size on both edges of the bore, so the gear slides onto its shaft easily. Write 0 for sharp edges.",
    ),
    (
        "catalogue:param:hub_diameter",
        "Diameter of a hub on one side.",
        "Adds a round hub on one face of the gear, around the bore, of this diameter. Write 0 for no hub. It must be wider than the bore and inside the roots of the teeth.",
    ),
    (
        "catalogue:param:hub_length",
        "How far the hub stands out.",
        "How far the hub reaches out from the face of the gear along the axis. It is used only when a hub diameter is given.",
    ),
    (
        "catalogue:param:keyway",
        "A slot in the bore for a key.",
        "Cuts a keyway in the bore for a parallel key of DIN 6885, with its width taken from the row for the bore diameter. None leaves the bore round. The depth drawn is still to be checked against the standard.",
    ),
    (
        "catalogue:param:helix_angle",
        "Slope of the teeth, in degrees.",
        "The angle the teeth slope at on the pitch cylinder of a helical gear. A larger angle runs more quietly but pushes harder along the shaft. Two helical gears that mesh have the same angle.",
    ),
    (
        "catalogue:param:hand",
        "Which way the teeth twist.",
        "Right or left: which way the teeth turn along the axis, as a screw thread does. Two helical gears on parallel shafts that mesh have opposite hands.",
    ),
    (
        "catalogue:param:rim_diameter",
        "Outside diameter of the ring gear.",
        "The diameter of the outside of the ring that holds the teeth of an internal gear. Write 0 to take the root diameter plus six modules.",
    ),
    (
        "catalogue:param:back",
        "Height of the rack bar below its teeth.",
        "How far the bar of the rack reaches down from the roots of the teeth to its back. A taller back makes a stiffer rack.",
    ),
    (
        "catalogue:param:wire_diameter",
        "Thickness of the spring wire.",
        "The diameter of the round wire the spring is wound from. With the mean coil diameter it sets the spring index, and a thicker wire makes a much stiffer spring.",
    ),
    (
        "catalogue:param:mean_diameter",
        "Coil diameter through the middle of the wire.",
        "The diameter of the coil measured to the middle of the wire: the outside diameter minus one wire. The read-out also gives the inside and outside diameters.",
    ),
    (
        "catalogue:param:active_coils",
        "The coils that spring.",
        "The number of coils that take the load, not counting the closed coils at the ends. More active coils make a softer spring. Halves and other parts of a coil can be written.",
    ),
    (
        "catalogue:param:free_length",
        "Length with no load on it.",
        "The length of the compression spring from end to end when nothing presses on it. The read-out gives the solid length, where the coils touch.",
    ),
    (
        "catalogue:param:ends",
        "How the ends of the spring are made.",
        "Closed and ground has a closed coil at each end, cut flat so the spring stands square. Closed has the closed coils without grinding, and open has none.",
    ),
    (
        "catalogue:param:shear_modulus",
        "Stiffness of the wire material, in MPa.",
        "The shear modulus of the wire, used only for the rate in the read-out. About 81500 MPa is usual for spring steel wire; stainless wire is lower.",
    ),
    (
        "catalogue:param:initial_tension",
        "Force held in the coils before they part.",
        "The force an extension spring must be pulled with before its coils come apart. It is kept with the part and does not change its shape.",
    ),
    (
        "catalogue:param:body_coils",
        "Coils in the body of the spring.",
        "The number of coils of a torsion spring between its legs. More coils make a softer spring that turns further for the same moment.",
    ),
    (
        "catalogue:param:leg1",
        "Length of the leg at the bottom.",
        "The length of the straight leg at the bottom end of the torsion spring, along the coil's tangent. Write 0 for no leg.",
    ),
    (
        "catalogue:param:leg2",
        "Length of the leg at the top.",
        "The length of the straight leg at the top end of the torsion spring, along the coil's tangent. Write 0 for no leg.",
    ),
    (
        "catalogue:param:youngs_modulus",
        "Stiffness of the wire material, in MPa.",
        "Young's modulus of the wire, used only for the rate of the torsion spring in the read-out. About 206000 MPa is usual for spring steel wire.",
    ),
    (
        "catalogue:param:chain_pitch",
        "Distance between the chain's rollers.",
        "The pitch of the roller chain the sprocket is for: 12.7 mm for a chain of half an inch. Take it from the data of the chain.",
    ),
    (
        "catalogue:param:roller_diameter",
        "Diameter of the chain's rollers.",
        "The diameter of the rollers of the chain, which sets the seats the teeth are cut with. Take it from the data of the chain.",
    ),
    (
        "catalogue:param:tooth_width",
        "Width of the sprocket teeth.",
        "How thick the teeth of the sprocket are along its axis. Make it a little less than the inner width of the chain so the chain runs freely.",
    ),
    (
        "catalogue:param:tip_diameter",
        "Outside diameter of the sprocket.",
        "The diameter over the tips of the teeth. ISO 606 gives a range; write 0 for the middle of it. A value outside the range is refused, with the range named.",
    ),
    (
        "catalogue:Search",
        "Find a part by its standard, name or size.",
        "Narrows the list as you type: a standard such as ISO 4032, a name such as hex nut or spring, or a size such as M8. The group buttons under the box still apply, and an empty box shows every kind again.",
    ),
    (
        "catalogue:Size",
        "The size of the part, as the standard names it.",
        "Chooses the size the part is made in, for example M8 for a bolt or a nut. Only the sizes the standard lists are offered, and the main sizes read out below follow the one chosen.",
    ),
    (
        "catalogue:Length",
        "The length of the bolt or screw.",
        "Chooses the length under the head, in millimetres, from the lengths the standard lists for the size chosen. When the size is changed, a length that size is not made in is replaced by the nearest one it is made in.",
    ),
    (
        "catalogue:Thread",
        "How the thread is drawn on the part.",
        "None leaves a plain shank. Marked only (cosmetic) keeps the plain shank and marks the thread on it, so drawings show it. Cut as shape (modelled) cuts the real thread into the part, which is the slowest to build and the heaviest to show.",
    ),
    (
        "catalogue:Results",
        "A number that follows from the parameters.",
        "Worked out from the parameters above by the formulas of the standard, and read again as you type. The made part keeps these as parameters too. Check the ones that matter before you rely on them, since the formulas are not yet checked by a person.",
    ),
    (
        "agent:Always allow",
        "Allow this, now and next time.",
        "Lets this command through, and lets the same agent run it again without asking. A change that takes something away always asks, so it cannot be allowed for good. The list below shows what you have allowed, and you can take each back.",
    ),
    // ---- the start screen
    (
        "home:Open...",
        "Open a file you saved earlier.",
        "Shows your files so you can pick one to work on. It opens in a new tab and goes to the top of the list of recent files.",
    ),
    (
        "home:New Part",
        "Start a new part.",
        "Opens an empty part in a new tab, ready for a first sketch. A part is one solid object, saved as a .sforge file.",
    ),
    (
        "home:New Assembly",
        "Start a new assembly.",
        "Opens an empty assembly in a new tab. In it you place parts you have made and fix how they sit against each other.",
    ),
    (
        "home:New CAM Sheet",
        "Start a new cutting sheet.",
        "Opens an empty sheet in a new tab. You add flat parts to it, the program lays them out on the plate, and you get the paths to cut them.",
    ),
    (
        "home:Part",
        "Make a part: one solid body.",
        "Opens an empty part in a new tab. You sketch a shape and push, turn or cut it into a solid.",
    ),
    (
        "home:Assembly",
        "Make an assembly of parts.",
        "Opens an empty assembly in a new tab. You bring in parts and say how they sit together, and the program can list them and look for overlaps.",
    ),
    (
        "home:CAM Sheet",
        "Make a sheet of flat parts to cut.",
        "Opens an empty cutting sheet in a new tab. Flat parts are laid out on the plate so little is wasted, ready for the cutting machine.",
    ),
    (
        "home:Drawing",
        "Make a drawing with views.",
        "Opens an empty drawing in a new tab. You put views of a part or an assembly on the sheet and add sizes and notes for the workshop.",
    ),
    (
        "home:Project",
        "The folder your work is kept in.",
        "Shows the files of the folder this session works in, so you can open one. Default means no folder was chosen and you save wherever you like.",
    ),
    (
        "home:Recent file",
        "Open this file again.",
        "Opens the file in a new tab, as it was when you last saved it. The list keeps the ten files you opened or saved last, newest at the top.",
    ),
    (
        "home:Example angle_bracket",
        "Open a copy: an L-shaped bracket with two holes.",
        "Opens a copy of your own, with no file yet. Click each feature in the Model tree: a sketch of the L, Extrude, and Hole from two circles. Change a number and watch it follow. See the first hour guide (FIRST-HOUR), the part about the examples.",
    ),
    (
        "home:Example flange",
        "Open a copy: a round flange with bolt holes.",
        "Opens a copy of your own, with no file yet. A disc with a bore and one bolt hole repeated six times by Circular Pattern. Its volume in Mass Properties is one you can work out by hand. See the first hour guide (FIRST-HOUR).",
    ),
    (
        "home:Example sheet_box",
        "Open a copy: a tray bent from sheet metal.",
        "Opens a copy of your own, with no file yet. A floor with four bent walls. Press Unfold to see the flat blank you would cut. See the first hour guide (FIRST-HOUR), the part about the examples.",
    ),
    (
        "home:Example hinge",
        "Save a copy of a two-part hinge and open it.",
        "Asks where to put your copy, then writes the assembly and its two parts there and opens it. Drive the joint to swing the arm round the pin. A file that is already there with other contents is not replaced.",
    ),
    (
        "home:Example bracket",
        "Open a copy: a bracket that keeps its shape.",
        "Opens a copy of your own, with no file yet. A rule keeps the height and hole size in step with the length. Press the rule button to run it; the program asks first whether its rules may run.",
    ),
    // ---- choosing several things in the 3D view
    (
        "view:Select tangent edges",
        "Select the edges that run on smoothly.",
        "Selects the edge you right-clicked and every edge joined to it that goes on in the same direction, like the straight sides and the rounded corners of a rim. Fillet or Chamfer can then take them all at once.",
    ),
    (
        "view:Select all edges of this face",
        "Select every edge round this face.",
        "Selects all the edges that bound the face you right-clicked, the outer ones and those round any holes in it. Handy for rounding the whole top of a part in one go.",
    ),
    (
        "view:Select all faces of this body",
        "Select every face of this body.",
        "Selects all the faces of the body you right-clicked. Hold Ctrl and click a face afterwards to take it out of the selection again.",
    ),
    (
        "view:Selection filter",
        "Choose what a click or a selection box may pick.",
        "Anything picks a face or an edge, and in an assembly the whole component. Faces and Edges pick only those, also inside a component; Bodies and Components pick whole ones. Ctrl and a click picks several. A selection box takes faces under Anything in a part, components in an assembly.",
    ),
    (
        "view:Box select",
        "Drag in the 3D view to select with a box.",
        "While on (in the Select list), a left drag in the 3D view draws a box instead of turning the view. Left to right is a window (only what lies wholly inside), right to left a crossing (also what the sides cut). The filter says faces, edges or bodies; hidden ones count too. Ctrl adds, and Ctrl and a drag works with this off.",
    ),
    (
        "view:Select other",
        "List what is under the pointer, to pick a hidden one.",
        "Lists every face and edge under the place you right-clicked, front to back, hidden ones too, as the filter allows. Point at a row to light it in the view, click it to select it, or hold Ctrl and click to add it.",
    ),
    (
        "view:Select other item",
        "Select this face, edge or body.",
        "The first row is what a plain click picks; each next one lies behind it. A click selects it and closes the list; Ctrl and a click adds it to the selection or takes it out and keeps the list open.",
    ),
    (
        "view:Select other close",
        "Close the list.",
        "Closes the Select other list and leaves the selection as it is.",
    ),
    // ---- print (F16, preview)
    (
        "settings:Show Print",
        "Show the Print tab (preview).",
        "Turns on the Print tab, where a part is made ready for a 3D printer: where each body stands on the build plate, how it is turned, which filament it is printed in, a print check, and a 3MF file for your slicer. It is a preview: still being built.",
    ),
    (
        "print:Print Setup",
        "Open the Print window.",
        "Opens the Print window for the part in front: the size of the build plate, every body with its filament slot, its role and its place on the plate, buttons to turn it, and the colours of the slots. The program is not a slicer: it gets the part ready and writes a file your slicer opens.",
    ),
    (
        "print:Lay Flat",
        "Lay the body flat on the selected face.",
        "Turns the body so that the face you selected in the 3D view lies down on the build plate. The body always rests on the plate, so nothing hangs in the air or goes below it. Select a flat face first.",
    ),
    (
        "print:Filament",
        "Choose the filament of each body.",
        "Opens the Print window, where each body gets a filament slot (slot 1, slot 2 and so on) and each slot a display colour. The colour is only what you see: which plastic is loaded in that slot is set in your slicer.",
    ),
    (
        "print:Print Check",
        "Check the bodies as they stand on the plate.",
        "Looks at every body as it is turned and placed: steep overhangs that need support, walls that are too thin, holes in the surface, bodies outside the plate or on top of each other. Overhangs and thin walls are notes; the rest must be fixed before you print.",
    ),
    (
        "print:Export 3MF",
        "Write a 3MF file for your slicer.",
        "Saves the plate as a 3MF file: one object for each body, with its name, its filament slot and colour, placed and turned as on the plate. Open it in your slicer to make the layers. How each slicer reads the filament slots is only partly checked.",
    ),
    (
        "print:Send to Slicer",
        "Open the plate in your slicer.",
        "Writes the plate shown as a 3MF file and opens it in a slicer: one found on this computer, or any program you pick. The choice is remembered. The layers are made in the slicer.",
    ),
    (
        "slicer:Choose",
        "Send the file to this program.",
        "An installed program that says it opens 3MF or STL files. It is started with the file, as a double click on the file would start it.",
    ),
    (
        "slicer:Other",
        "Use a program of your own.",
        "For a slicer that is not in the list, such as one you downloaded as a single file. Give the path of the program; it gets the 3MF file as its only argument.",
    ),
    (
        "slicer:Program",
        "The path of the program.",
        "The full path of the program file that is started. It must be allowed to run (executable). A ~ at the start means your home folder.",
    ),
    (
        "slicer:Browse",
        "Choose the program file.",
        "Opens a file dialog at your home folder. It lists AppImage files; choose All files in the filter to see other programs.",
    ),
    (
        "Print File",
        "Write an STL, 3MF or STEP file at each save.",
        "Keeps one choice in this part or assembly: when it is saved, the solids are also written next to it with the same name. Off unless you choose. A file this program did not write is left alone. If the file is not written the document is still saved and you are told.",
    ),
    (
        "printfile:Replace",
        "Let the next save write over this file.",
        "For a file this program did not write, or that was changed since, such as one from a supplier. Its content is lost at the next save. Without the tick it stays as it is.",
    ),
    (
        "printfile:Off",
        "Write no extra file.",
        "A save writes the document alone, as it does in every document until you choose otherwise.",
    ),
    (
        "printfile:STL",
        "Write an STL mesh.",
        "Triangles only, in millimetres. Most slicers and printers read it.",
    ),
    (
        "printfile:3MF",
        "Write a 3MF mesh.",
        "The solids as triangles with the unit stated. This is the shape as modelled, not the plate of the Print tab.",
    ),
    (
        "printfile:STEP",
        "Write a STEP model.",
        "Exact faces for another CAD program, with names and colours.",
    ),
    (
        "print:Plate tab",
        "Show this plate.",
        "A document can have several plates, for parts that do not fit on one or that print apart. The 3D view shows one plate at a time: its bed with its number on it and only the bodies on it. Export 3MF writes the plate shown.",
    ),
    (
        "print:Add plate",
        "Add another plate.",
        "Adds a plate with the same bed as plate 1 and shows it. Then choose a body and put it on the new plate with the Body plate list. Each plate is exported as its own 3MF file, so you can stack and order them for the slicer.",
    ),
    (
        "print:Remove plate",
        "Remove this empty plate.",
        "Only an empty plate has this button. Plate 1 always stays. To remove a plate that has bodies on it, move them to another plate first with the Body plate list.",
    ),
    (
        "print:Body plate",
        "Put the body on a plate.",
        "Moves the chosen body to this plate, with its supports, brim, raft and colour regions. It keeps its place (x, y) on the plate; bodies on different plates never overlap. The choice follows the body you select in the 3D view.",
    ),
    (
        "print:Export all plates",
        "Write one 3MF file for each plate.",
        "Asks for a name, then writes the name with -plate1, -plate2 and so on added, one file for each plate that has bodies. Each file holds only the bodies of its plate, at their places. One project file with several plates is not written.",
    ),
    (
        "print:Plates menu",
        "The plates: show one, add one, put a body on one.",
        "The 3D view is small, so the plate tabs and the Body plate list are in this menu instead of across the top of the view, and the model keeps the room. It holds the same controls: the plate tabs, + to add a plate, the body and its plate, and Export all plates. A bigger window or a smaller interface puts them back.",
    ),
    (
        "print:Print tools menu",
        "The tools of the Print tab: move, turn, lay flat and more.",
        "The 3D view is small, so the tool bar is in this menu instead of across the top of the view. Choose a tool here: its card opens under the button, and the button shows the tool in hand. The tools and their keys are the same as on the bar.",
    ),
    (
        "print:Apply plate",
        "Use this build plate size.",
        "Sets the width, depth and height of your printer's build plate, in millimetres. The print check uses it to tell whether every body fits.",
    ),
    (
        "print:Show bed",
        "Draw the print bed in the 3D view.",
        "The bed (grid, front strip, plate number, build volume) is drawn while the Print tab is in front and Show on plate is on. Switch it off to see only the bodies on the plate.",
    ),
    (
        "print:Bed profile",
        "Choose a printer bed.",
        "Sets the plate to a printer you used lately, a bed you saved, or a common printer from the starter list. Choose Custom to type your own size. The size, shape and front edge change at once.",
    ),
    (
        "print:Bed shape",
        "Rectangle or round bed.",
        "A round bed is a disc as wide as the narrower side of the plate. The print check stops a body that sticks out past the circle. Press Apply plate to use the choice.",
    ),
    (
        "print:Bed front edge",
        "The edge that faces you at the printer.",
        "Marks which edge of the plate is the front: south is the edge at y = 0, north is y = depth, east is x = width, west is x = 0. The bed in the 3D view shows a Front strip there. Press Apply plate to use the choice.",
    ),
    (
        "print:Bed name",
        "A name for this bed.",
        "Type a name, then press Save as... to keep the plate size, shape and front edge under that name. The saved bed is kept with your settings, not in the document, so it is there in every file.",
    ),
    (
        "print:Save bed",
        "Save this bed under the name.",
        "Keeps the typed size, shape and front edge under the name in your settings and uses it for this plate. A name that is already saved is replaced. The built-in starter names and Custom cannot be used.",
    ),
    (
        "print:Delete bed",
        "Delete this saved bed.",
        "Removes the bed you saved from your list. The plate of this document keeps its size. The built-in starter beds cannot be deleted. It is grey unless the plate is one of your saved beds.",
    ),
    (
        "print:On plate",
        "Put this body on the plate, or leave it off.",
        "When ticked, the body is on the build plate, in the print check and in the exported file. Untick it to leave the body out, for example a helper body you do not want to print.",
    ),
    (
        "print:Slot",
        "The filament slot this body is printed in.",
        "Chooses which filament slot (1 to 8) the body is printed in. In a printer with several filaments, each slot is one spool; the slicer decides which plastic that is.",
    ),
    (
        "print:Role",
        "Model or support.",
        "Says whether the body is part of what you make (Model) or a support that is printed with it and broken off afterwards (Support). A support body is not warned about its own overhangs.",
    ),
    (
        "print:Place",
        "Move the body to this place on the plate.",
        "Moves the body so that the middle of its footprint is at the x and y you typed, in millimetres from the front left corner of the plate. It stays resting on the plate.",
    ),
    (
        "print:Turn X",
        "Turn the body a quarter about X.",
        "Turns the body 90 degrees about the plate's X axis (left to right). It is dropped onto the plate again afterwards.",
    ),
    (
        "print:Turn Y",
        "Turn the body a quarter about Y.",
        "Turns the body 90 degrees about the plate's Y axis (front to back). It is dropped onto the plate again afterwards.",
    ),
    (
        "print:Turn Z",
        "Turn the body a quarter about Z.",
        "Turns the body 90 degrees about the upright Z axis, so it lies the same way up but faces another way.",
    ),
    (
        "print:Reset turn",
        "Undo every turn of this body.",
        "Puts the body back the way it was modelled, still resting on the plate.",
    ),
    (
        "print:Slot colour",
        "The colour this slot is shown in.",
        "Chooses the colour a filament slot is shown in and written with in the 3MF file. It does not change what is loaded in your printer.",
    ),
    (
        "print:File written as",
        "Who the exported 3MF says wrote it.",
        "Bambu Studio (the default): the slicer reads the filament slots and colours. Open the file IN the slicer (double-click or File > Open); its command line crashes on it. Norse ParaCAD: for scripts on the command line; the slicer asks once about an invalid config (press OK) and shows shapes only.",
    ),
    (
        "print:Region mode",
        "How the colour region is chosen.",
        "Body: the whole body. Faces: the skin under the faces you selected in the 3D view (Ctrl+click for more), as thick as Depth; Angle also takes the faces next to them that look nearly the same way. Height: a band of heights above the plate. Each colour area is cut off as its own solid and exported as its own object.",
    ),
    (
        "print:Region slot",
        "The filament slot of the new region.",
        "Chooses which filament slot the new colour region is printed in. The slot's display colour is set in the list of slots below.",
    ),
    (
        "print:Region body",
        "The body the region is cut from.",
        "Chooses the body that a Body or Height region is cut from. A Faces region takes the body of the selected faces.",
    ),
    (
        "print:Region from",
        "Where the band starts, mm above the plate.",
        "Height regions are measured on the body as it stands on the plate (turned and dropped). 0 is the plate.",
    ),
    (
        "print:Region to",
        "Where the band ends, mm above the plate.",
        "The top of the band. A band that reaches the top of the body takes everything above its start.",
    ),
    (
        "print:Region angle",
        "Also take faces next to the selected ones.",
        "Faces that touch the selected ones and look the same way within this many degrees (compared at the middle of each face) are taken too. 0 takes only the faces you selected.",
    ),
    (
        "print:Region depth",
        "How thick the coloured skin under a face is, mm.",
        "The coloured part reaches this far into the body under the selected faces. The rest of the body stays in its own slot.",
    ),
    (
        "print:Brush radius",
        "Radius of the round brush, mm.",
        "The painted patch is a round dab this wide, and a stroke is a band twice this wide. The circle that follows the pointer on the model shows it. Turn Paint on, then drag over the model.",
    ),
    (
        "print:Brush paint",
        "Paint a colour region on the model.",
        "While on, a drag with the left button paints on the model instead of turning the view. The skin under the painted patch becomes a region in the chosen slot. Esc or switching it off stops. Show on plate is switched on to draw the regions.",
    ),
    (
        "print:Brush erase",
        "Drag to take paint away instead.",
        "With this on, a drag removes the part it passes over from the region being painted. Painting again over the place brings it back. Strokes are applied in the order they were made.",
    ),
    (
        "print:Brush new region",
        "The next drag starts a new region.",
        "Drags go to the same region until you press this. Then the next drag makes a new colour region in the slot chosen now, which can be another colour.",
    ),
    (
        "print:Paint more",
        "Keep painting on this region.",
        "Turns Paint on and sends the next drags to this brush region, in its own slot, instead of making a new one.",
    ),
    (
        "print:Add Region",
        "Cut a colour region out of the body.",
        "Makes a colour region with the chosen mode and slot. The body is cut into separate solids and the 3MF file gets one object for each colour area. Faces mode needs faces selected in the 3D view (switch Show on plate off to select).",
    ),
    (
        "print:Remove Region",
        "Remove this colour region.",
        "Removes the region. The body is whole again in its own slot. Undo brings it back.",
    ),
    (
        "print:Show on plate",
        "Draw the bodies where they stand on the plate.",
        "Shows the bodies turned, placed and in the colour of their filament slot, and a body with colour regions as the solids it is cut into. Only while the Print tab is in front: in every other tab the bodies are drawn where they are modelled. Faces cannot be selected in this view: switch it off to select faces.",
    ),
    (
        "print:Use sculpt shape",
        "Print the sculpted shape, not the CAD body.",
        "On (the default) when the body has a sculpt: the check, the placing, the supports and the 3MF use the sculpted mesh, and Show on plate draws it. Off prints the CAD body. Colour regions, brim and raft need the CAD body and are left out while this is on.",
    ),
    (
        "print:Zero gap",
        "Give the top layers of this support their own filament.",
        "AMS zero-gap interface: the top contact layers of a support body are exported as their own object in their own filament, with no gap to the model. Needs a body whose role is Support.",
    ),
    (
        "print:Interface slot",
        "The filament slot of the contact layers.",
        "Chooses the filament slot the top contact layers of this support are printed in.",
    ),
    (
        "print:Supports",
        "Open the Supports window.",
        "Opens the Supports window: suggest supports under the overhangs, or choose a kind and click on the model in the 3D view. The supports are separate bodies kept as settings, made again whenever the model changes, and exported as their own objects.",
    ),
    (
        "print:Show supports",
        "Draw the supports in the 3D view.",
        "Draws the supports in the 3D view: in their slot colours on the plate, and as a lighter ghost with the part as modelled. Off hides them; they are still printed.",
    ),
    (
        "print:Show overhang",
        "Draw the overhang that needs support.",
        "Colours the faces that hang over too steeply to print without support (steeper than the overhang angle from the vertical), the same faces the print check counts.",
    ),
    (
        "print:Print supports",
        "Print the supports or leave them all out.",
        "On: every support is printed and exported. Off: all of them are kept as they are but left out of the print and the 3MF file.",
    ),
    (
        "print:Mouse ears",
        "Let Suggest put mouse ears on sharp corners.",
        "When on, Suggest supports also puts a thin round mouse ear on every corner resting on the plate sharper than 100 degrees, so it does not lift.",
    ),
    (
        "print:Ear chamfer",
        "Chamfer the corner under each mouse ear.",
        "Works with Mouse ears. The two bottom edges of the corner under each ear get a 0.5 mm chamfer at 45 degrees, and the ear fills it, so it breaks off inside the outline of the part. Greyed while Mouse ears is off. Not for sprue ears, sculpted bodies or a body with Chamfer with brim.",
    ),
    (
        "print:Brim switch",
        "Put a brim round the bodies, or take it away.",
        "On: a flat brim goes round every body on the plate, touching its wall (the shape is chosen with Brim mode). Off: the brims are removed. For a brim with a chamfer under it, use the switch Chamfer with brim.",
    ),
    (
        "print:Brim mode",
        "Choose the shape of the brim.",
        "Ring: a flat ring round the whole footprint. Mouse ears: a round ear on each sharp corner on the plate. Single pad: one flat pad 0.2 mm high round the footprint with the word Remove pressed into it. A brim that is already there changes at once.",
    ),
    (
        "print:Chamfer with brim",
        "Chamfer the bottom edges and add a brim.",
        "On: every outer edge where a body stands on the plate gets a 0.5 mm chamfer, and a 0.2 mm brim goes round it. The brim meets the part 0.3 mm inside its wall, so what is left after tearing it off stays inside. Off: the body is whole again.",
    ),
    (
        "print:Zero-gap supports",
        "Supports meet the model in their own filament.",
        "On: every support touches the model (no air gap) and the top two layers of every tine and tip are printed in a filament slot of their own, for example PETG under PLA, so they let go cleanly. They use slot 2, or slot 1 when the body is in slot 2. It ticks every support's Zero gap box.",
    ),
    (
        "print:Anti-warp raft",
        "Put the bodies on a raft that does not warp.",
        "On: a raft with round corners goes under every body, 0.2 mm of air between them and small struts under the corners. A circle and an X are cut out of its first layer, so the raft lies flat and comes off in one piece.",
    ),
    (
        "print:Velcro raft",
        "Put the bodies on a thick raft with thin ribs.",
        "On: a stiff raft 4 mm thick goes under every body, with thin ribs on top (one line of plastic wide) that hold the part flat while it prints. Afterwards the part snaps off the ribs. For plastics that warp badly.",
    ),
    (
        "print:Checkerboard relief",
        "Slits just over the first layers (experimental).",
        "On: a grid of thin slits (0.6 mm wide, 0.5 mm high, squares of at most 25 mm) is cut inside the printed part, from 0.5 mm over the bottom, so the slicer prints separate squares and the bottom pulls up less. The model stays as modelled. Experimental: not printed yet.",
    ),
    (
        "print:Stress breakers",
        "Hidden cylinders in thick parts (experimental).",
        "On: four thin closed cylinders (1.5 mm across) are cut inside the printed part, 1.5 mm from the bottom and the top, so they cannot be seen from outside. They break long infill lines. The model stays as modelled. Experimental: not printed yet.",
    ),
    (
        "print:Corrugated walls",
        "Grooves in long walls (experimental).",
        "On: small upright grooves (0.6 mm deep, 0.8 mm wide, every 10 mm) are cut into long straight outer walls of the printed part, so the wall takes up the shrinking like a bellows. The model stays as modelled. Experimental: not printed yet.",
    ),
    (
        "print:Overhang angle",
        "Faces steeper than this need support.",
        "The overhang rule for Suggest supports and Show overhang, in degrees from the vertical: a wall is 0, a flat ceiling 90. The default is 45.",
    ),
    (
        "print:Suggest gap",
        "The air between support and model.",
        "The air Suggest supports leaves between each support and the model, in millimetres. The default 0.2 is one layer; the support stops this far under the face.",
    ),
    (
        "print:Support types",
        "What Suggest supports makes.",
        "Fins and thumbtacks: shark fins under long overhangs, thumbtacks under small or round ones. Pillars: plain round posts on a grid instead.",
    ),
    (
        "print:Suggest supports",
        "Propose supports for the overhangs.",
        "Finds the overhangs of the bodies as they stand on the plate and proposes supports under them, keeping the gap. Earlier suggestions you did not change are replaced. Move, change or remove them afterwards.",
    ),
    (
        "print:Remove all supports",
        "Remove every support.",
        "Removes all supports of the part. Undo brings them back.",
    ),
    (
        "print:Shark Fin",
        "Place a shark fin by click or drag.",
        "Click it, then click under a long overhang in the 3D view: a thin wall with level tines snaps under the face with the gap. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Thumbtack",
        "Place a thumbtack by click or drag.",
        "Click it, then click on a point that hangs down: a foot, a stem and a cone tip that stops the gap under the face. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Mouse Ear",
        "Place a mouse ear by click or drag.",
        "Click it, then click near a corner where the body stands on the plate: a thin disc snaps to the nearest corner to hold it down. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Pillar",
        "Place a pillar by click or drag.",
        "Click it, then click on the overhang: a plain round post stands under it, from the plate or from the model below. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Brim",
        "Place a brim by click or drag.",
        "Click it, then click on a body: a flat ring goes round all of what rests on the plate. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Support Comb",
        "Place a support comb by click or drag.",
        "Click it, then click under a dome, an arch or a round underside: a block whose top follows the model with 0.2 mm of air, its top 4 mm split into thin lamellae that break off one by one, with grip holes across them. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Tunnel Block",
        "Place a tunnel or bridge block by click or drag.",
        "Click it, then click under a level bridge or in a tunnel: a block fills the opening, 0.2 mm under the model and 0.3 mm from the walls. Choose how it comes out (plain, labeled, crushable, twistable) when it is selected. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Sprue Ear",
        "Place a sprue ear by click or drag.",
        "Click it, then click near a sharp tip where the body stands on the plate: a thin disc goes outside the tip, joined to it only by a narrow channel, so only that small joint is cut off afterwards. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Tree",
        "Place a tree support by click or drag.",
        "Click it, then click under an overhang: branches go up to it and to the overhang round it, and meet on one trunk standing on a foot. Each tip stops 0.2 mm under the model. Or drag it onto the model and let go: a ghost shows where. Esc stops.",
    ),
    (
        "print:Comb switch",
        "Let Suggest put combs under domes and arches.",
        "When on, Suggest supports puts a support comb under every dome, arch or round underside wider than 12 mm, instead of shark fins.",
    ),
    (
        "print:Tunnel switch",
        "Let Suggest fill bridges and tunnels with a block.",
        "When on, Suggest supports fills every level bridge or tunnel that has walls on both sides with a block, 0.2 mm under the model and 0.3 mm from the walls, instead of shark fins.",
    ),
    (
        "print:Sprue switch",
        "Let Suggest use sprue ears on sharp corners.",
        "When on, the sharp corners resting on the plate get a sprue ear (a disc outside the tip, joined by a thin channel) instead of a mouse ear. Mouse ears must be on too.",
    ),
    (
        "print:Tree switch",
        "Let Suggest make tree supports instead.",
        "When on, Suggest supports puts tree supports under every overhang instead of fins, thumbtacks, combs and blocks: branches from the overhang meeting on trunks. Quick, and good enough for many prints.",
    ),
    (
        "print:Support removal",
        "How this block comes out after printing.",
        "Plain: a block. Labeled: the word Support engraved in its side and a small screwdriver slot. Crushable: thin walls round a diamond channel, squeezed flat with pliers. Twistable: a hexagonal column turned off with pliers.",
    ),
    (
        "print:Fin angle",
        "The fin's direction on the plate.",
        "The direction the next shark fin runs on the plate, in degrees from the X axis. It turns with the body afterwards.",
    ),
    (
        "print:Include support",
        "Print this support or leave it out.",
        "Ticked: this support is printed and exported. Unticked: it is kept but left out of the print and the 3MF file.",
    ),
    (
        "print:Zero-gap support",
        "This support meets the model in its own filament.",
        "Ticked: this support alone touches the model (no air gap) and its top two layers are printed in the zero-gap filament slot. The other supports keep their air gap. Greyed for a mouse ear, brim or sprue ear: they have no contact layers.",
    ),
    (
        "print:Support row",
        "Select this support.",
        "Selects the support (accent colour); change its gap, slot and sizes below. Drag it in the 3D view to move it (a ghost shows where), or use its handles: the round one turns a fin (Shift: 15 degree steps), the square one resizes it. Delete removes it.",
    ),
    (
        "print:Remove support",
        "Remove this support.",
        "Removes this support from the part. Undo brings it back.",
    ),
    (
        "print:Support gap",
        "The air between this support and the model.",
        "The air between this support and the model, in millimetres. The support is made again at once and keeps this gap everywhere, measured in space.",
    ),
    (
        "print:Support size",
        "A size of this support.",
        "A size of this support in millimetres (count is a number of thumbtacks). The support is made again against the model as soon as you let go.",
    ),
    (
        "print:Support slot",
        "The filament slot of this support.",
        "The filament slot this support is printed in. The body's means the same slot as the body it holds up.",
    ),
    (
        "print:Slit width",
        "How wide each slit is.",
        "The width of each slit, in millimetres. Recommended: 0.4 to 0.8 mm. Below 0.4 mm the slicer may close the slit; a number outside that range is allowed but marked. The hard limits are 0.2 to 3 mm.",
    ),
    (
        "print:Slit height",
        "How high each slit is.",
        "The height of each slit, in millimetres (recommended: 0.5). Two to three layers at 0.2 mm. A taller slit leaves less material over it and needs a thicker part.",
    ),
    (
        "print:Slit start height",
        "Where the slits begin over the bottom.",
        "How far over the bottom of the part the slits start, in millimetres (recommended: 0.5), so the first layers stay whole against the plate. The part must be at least start + height + wall high.",
    ),
    (
        "print:Square size",
        "The most a square between slits measures.",
        "The largest side of the squares the slits divide the footprint into, in millimetres (recommended: 20 to 25). The footprint is divided evenly, so the squares are never wider than this.",
    ),
    (
        "print:Checkerboard wall",
        "Material kept at the outer wall and over the slits.",
        "The material left between a slit and the outer wall (or a hole), and over the slits, in millimetres. The slits cannot be seen from outside. Default 1.2 mm, two lines of plastic.",
    ),
    (
        "print:Breaker diameter",
        "How wide each cylinder is.",
        "The diameter of each hidden cylinder, in millimetres. Recommended: 1 to 2 mm. Under 1 mm the cylinders are too thin to print as a hole.",
    ),
    (
        "print:Breaker count",
        "How many cylinders there are.",
        "How many cylinders are cut, a whole number (recommended: 4). They stand in an even pattern over the footprint. A place without room is left out and said.",
    ),
    (
        "print:Breaker bottom margin",
        "How far over the bottom they start.",
        "How far over the bottom of the part the cylinders start, in millimetres (recommended: 1.5), so they cannot be seen from outside.",
    ),
    (
        "print:Breaker top margin",
        "How far under the top they end.",
        "How far under the top of the part the cylinders end, in millimetres (recommended: 1.5). The top is read from the model where each cylinder stands.",
    ),
    (
        "print:Breaker wall",
        "Material kept round each cylinder.",
        "The material left between a cylinder and the outer wall, in millimetres. A cylinder without this much room is left out. Default 1.2 mm.",
    ),
    (
        "print:Breaker positions",
        "Where the cylinders stand (optional).",
        "Where the cylinders stand: x y pairs separated by semicolons, in millimetres from the middle of the footprint on the plate. Left empty, they stand in an even pattern.",
    ),
    (
        "print:Groove depth",
        "How deep a groove goes into the wall.",
        "The depth of each groove into the wall, in millimetres (recommended: 0.5 to 1.0). A groove that would leave less than the wall behind it is left out.",
    ),
    (
        "print:Groove width",
        "How wide each groove is.",
        "The width of each groove along the wall, in millimetres (recommended: 1.0 or less). The pitch must be at least twice this.",
    ),
    (
        "print:Groove pitch",
        "Distance from one groove to the next.",
        "The distance from the middle of one groove to the next, in millimetres. Default 10 mm. It must leave at least a groove's width of wall between two grooves.",
    ),
    (
        "print:Groove shortest wall",
        "The shortest wall that gets grooves.",
        "A flat upright wall gets grooves only if it is at least this long, in millimetres. Default 30 mm. Shorter walls are left alone and said.",
    ),
    (
        "print:Groove end margin",
        "Space kept free at each end of a wall.",
        "The first and last groove stand at least this far from the ends of the wall, in millimetres. Default 5 mm.",
    ),
    (
        "print:Groove start height",
        "Where the grooves begin over the plate.",
        "How far over the plate the grooves start, in millimetres. Default 0: from the plate.",
    ),
    (
        "print:Groove top margin",
        "Where the grooves end under the top.",
        "How far under the top of the wall the grooves end, in millimetres. Default 0: to the top.",
    ),
    (
        "print:Groove wall",
        "Material kept behind each groove.",
        "The material that must be left behind a groove, in millimetres. A groove that would leave less is left out and said. Default 1.2 mm.",
    ),
    (
        "print:Groove side",
        "Which walls get grooves.",
        "Outside: the outer walls. Inside: the walls of pockets and holes. Both: all of them. Only flat upright rectangular walls are grooved.",
    ),
    (
        "print:Reset cavity",
        "Put this cavity back to the recommended numbers.",
        "Sets every number of this cavity, the side and the positions back to defaults, for every body that has it. The cavity stays on or off as it was.",
    ),
    (
        "print:Preview slice",
        "Show where the layers lie.",
        "Turns on the layer preview at the layer height set below (0.2 mm to begin with): the model is cut at a layer, with a slider at the right edge of the 3D view to move up and down. It is a mock slice, not a slicer: no G-code and no toolpaths.",
    ),
    (
        "print:Layer preview",
        "Show where the layers fall.",
        "Cuts the plate at a layer, as a slicer shows it after slicing: what is below is solid, the layer itself is the light cut face, what is above is a faint ghost. Move the slider at the right edge of the 3D view. It is not a slicer: no toolpaths.",
    ),
    (
        "print:Layer slider",
        "Choose the layer to look at.",
        "Drag the handle, or point at the slider and use the mouse wheel or the up and down arrow keys to step one layer. Home goes to the first layer, End to the last. The label shows the layer number and its top height over the plate.",
    ),
    (
        "print:Layer height",
        "Thickness of each layer, in mm.",
        "How thick every layer is, from 0.05 to 0.6 mm. Press Apply layers to use it. It is kept in the document and does not change the model. Your slicer makes the real layers; this only shows where they fall.",
    ),
    (
        "print:First layer height",
        "Thickness of the first layer, in mm.",
        "The first layer on the plate can be thicker than the rest, from 0.05 to 0.6 mm. Press Apply layers to use it. All the layers above it move up by the same amount.",
    ),
    (
        "print:Apply layers",
        "Use these layer heights.",
        "Keeps the layer height and the first layer height in the document and works out the layers again. The layer in front stays at the same height over the plate when it can.",
    ),
    (
        "print:Layer ghost",
        "Draw the model above the layer faintly.",
        "Switch it off to see only what is printed up to the layer. With it on, the part of the model above the layer is drawn as a see-through ghost, as in a slicer.",
    ),
    (
        "print:Show cuts",
        "Show the printed object cut open.",
        "Draws the printed object, with the cavities cut into it, and cuts it open so the slits and grooves can be seen: a section at a chosen height, or an x-ray. The model itself is not changed. Switching it on shows the plate.",
    ),
    (
        "print:Cuts mode",
        "Section or x-ray.",
        "Section: the part above the chosen height is cut away; the cut face is light and the cavities are dark gaps in it. X-ray: the body is see-through and the cavities are solid cyan shapes.",
    ),
    (
        "print:Section height",
        "Height of the cut over the plate.",
        "The height over the plate where the part is cut open, in millimetres. It starts in the middle of the checkerboard slits. Move it to look at stress breakers or grooves at their heights.",
    ),
    (
        "print:Tab Placement",
        "Place and turn the bodies.",
        "Shows, for each body, where it stands on the plate, the buttons that turn it a quarter, and the choice of the sculpted shape. Lay Flat on the Print tab puts a selected face down.",
    ),
    (
        "print:Tab Support",
        "Supports, brim and raft.",
        "Shows the switches for supports, brim, rafts and cavities, the button that suggests supports, and the kinds you can place with a click or a drag on the model. The list of supports is under each body in Objects.",
    ),
    (
        "print:Tab Colour",
        "Colour regions and the brush.",
        "Shows how a colour region is made (faces, height, whole body or brush), the slot it gets, and the Add Region button. The regions are listed under their bodies in Objects.",
    ),
    (
        "print:Tab Check",
        "The result of the print check.",
        "Shows the result of the last check: ready, needs attention or stopped, with the notes for each body. Press Check at the bottom of the sidebar to run it again.",
    ),
    (
        "print:Object row",
        "Select this body in the 3D view.",
        "Selects the body here and in the 3D view, where its size, volume and triangles show in the small card at the lower right. Click it again to let go.",
    ),
    (
        "print:Remove raft",
        "Take this raft away.",
        "Switches the raft off for this body. The body stands on the plate again. Undo brings it back.",
    ),
    (
        "print:Remove cavity",
        "Take this cavity out of the recipe.",
        "Removes the cavity (an experimental option cut only in the printed object). The model was never changed. Undo brings it back.",
    ),
    (
        "Combine",
        "Join, cut or intersect whole bodies.",
        "Choose the body to change and the tool bodies. Join adds the tools to it, Cut takes them away and Intersect keeps only what they share. The tool bodies are used up unless you tick Keep the tool bodies.",
    ),
    (
        "field:extrude.extent",
        "How far the shape goes.",
        "A distance goes one way from the sketch. Half each way shares the distance on both sides. Two distances gives each side its own length. The other choices stop at a face, at the next face, or go through everything.",
    ),
    (
        "field:extrude.distance2",
        "The length on the other side.",
        "Used with Two distances. The first distance goes along the sketch normal, this one goes the opposite way. Reverse the direction swaps the two sides.",
    ),
    (
        "field:extrude.taper2",
        "Lean of the second side, in degrees.",
        "Used with Two distances. Leave it empty to lean the second side by the same angle as the first. A positive angle opens the walls outward as they go away from the sketch, a negative one closes them in.",
    ),
    (
        "field:hole.drill_point",
        "End a blind hole in the cone of a drill.",
        "A twist drill leaves a cone at the bottom of a hole that does not go through. Tick this to model it. The depth stays the depth of the full diameter; the point goes on past it.",
    ),
    (
        "field:hole.point_angle",
        "The angle of the drill point, in degrees.",
        "The included angle of the cone at the bottom of the hole. 118 degrees is the usual twist drill; 90 and 135 are also common. It must be between 0 and 180.",
    ),
    (
        "field:hole.left_hand",
        "Make the thread of the hole left-hand.",
        "A left-hand thread winds the other way: a screw goes in when it is turned counter-clockwise. Drawings and the thread list say LH.",
    ),
    (
        "field:hole.starts",
        "How many threads wind side by side.",
        "A thread with several starts has that many grooves side by side. Each groove climbs the pitch times the number of starts in one turn, so a screw goes in faster. Use 1 for a normal thread, up to 8.",
    ),
    (
        "field:hole.placement",
        "Where the hole goes.",
        "A sketch's circles or points: one hole at each circle's centre or at each point. From two edges: pick a flat face and two straight edges, then type how far the centre is from each. At a work point: pick a flat face and a work point, such as one made at a corner.",
    ),
    (
        "field:hole.face",
        "The flat face the hole starts on.",
        "Click a flat face in the 3D view, then press Add selected face. The hole is drilled square to this face, into the part. Tick Drill the other way to drill outwards instead.",
    ),
    (
        "field:hole.edge1",
        "The first edge to measure from.",
        "Click a straight edge in the 3D view, then press Add selected edge. The distance is measured square to the edge, across the face. When the edge moves, the hole moves with it.",
    ),
    (
        "field:hole.distance1",
        "How far the centre is from the first edge.",
        "In millimetres, square to the first edge and into the face. You can type a parameter or a formula, such as width / 2.",
    ),
    (
        "field:hole.edge2",
        "The second edge to measure from.",
        "A straight edge that runs a different way from the first one, often the edge at the corner next to it. Click it in the 3D view, then press Add selected edge.",
    ),
    (
        "field:hole.distance2",
        "How far the centre is from the second edge.",
        "In millimetres, square to the second edge and into the face. If the two distances put the centre off the face, the hole says so.",
    ),
    (
        "field:hole.point",
        "The work point the hole is centred on.",
        "Choose a work point from the list. Make one first with Work Point, for example at a corner of the part. If the point is not on the face, it is moved straight onto it.",
    ),
    (
        "field:hole.depth_to",
        "What the depth is measured to.",
        "The end of the full diameter: the drill point goes on past the depth. The tip of the drill point: the whole hole, point and all, is as deep as you typed, as many drawings give it.",
    ),
    (
        "field:hole.taper",
        "Make a conical hole, in degrees.",
        "The angle between the wall of the hole and its axis. The hole is the diameter you typed where it starts and gets narrower as it goes in. 0 is a straight hole. It must be under 45 degrees, and a tapped hole cannot be tapered.",
    ),
    (
        "field:thread.left_hand",
        "Make the thread left-hand.",
        "A left-hand thread winds the other way: a nut goes on when it is turned counter-clockwise. Drawings and the thread list say LH.",
    ),
    (
        "field:thread.starts",
        "How many threads wind side by side.",
        "A thread with several starts has that many grooves side by side. Each groove climbs the pitch times the number of starts in one turn. Use 1 for a normal thread, up to 8.",
    ),
    (
        "field:shell.direction",
        "Which side of the surface the wall is on.",
        "Inside keeps the outer size of the part and cuts the hollow into it. Outside keeps the inside size and builds the wall around it. Both sides puts half the wall thickness on each side of the original surface.",
    ),
    (
        "field:shell.thick_faces",
        "Faces whose wall is thicker or thinner.",
        "Pick faces that get a wall of their own thickness, set in the next field. The other faces keep the normal wall thickness. A face cannot be both open and in this list. Not available with Both sides.",
    ),
    (
        "field:shell.thick_thickness",
        "The wall thickness of those faces.",
        "The thickness, in mm, of the wall behind the faces picked above. It is used only when at least one such face is picked.",
    ),
    (
        "field:fillet.kind",
        "What the fillet rounds.",
        "Edges rounds the edges you pick. Full round turns the face between two opposite faces into a half round across the whole gap. Between two faces rounds the edges those two faces share.",
    ),
    (
        "field:fillet.side_face1",
        "One of the two opposite faces.",
        "The first of two flat faces that are parallel and look away from each other (a wall) or towards each other (a slot). The round gets a radius of half the gap between them.",
    ),
    (
        "field:fillet.middle_face",
        "The face that is rounded away.",
        "The flat face that lies between the two side faces and stands square to them. It is replaced by a half round. The face must be flat.",
    ),
    (
        "field:fillet.side_face2",
        "The other of the two opposite faces.",
        "The second side face. It must be parallel to the first one and look the opposite way. The fillet is as wide as the gap between the two faces.",
    ),
    (
        "field:fillet.face1",
        "The first face to round between.",
        "Pick a face. The edges it shares with the second face are rounded with the radius above. If one face (a chamfer, a land) lies between the two, it is taken away and the round runs across it.",
    ),
    (
        "field:fillet.face2",
        "The second face to round between.",
        "Pick the face that meets the first face. All the edges the two faces share are rounded. Faces apart with one face between them are rounded across it; faces further apart are refused with the reason.",
    ),
    (
        "field:combine.target",
        "The body that is changed.",
        "The body that stays and takes the result. Its name stays the same. The list shows the bodies of the part.",
    ),
    (
        "field:combine.tools",
        "The bodies that act on it.",
        "Tick one or more bodies. Join adds them to the target, Cut removes their volume from it, and Intersect keeps only the volume they share with it.",
    ),
    (
        "field:combine.operation",
        "How the tools meet the target.",
        "Join makes one body of the target and the tools. Cut takes the tools out of the target. Intersect keeps only the volume that the target and the tools have in common.",
    ),
    (
        "field:combine.keep_tools",
        "Keep the tools as bodies.",
        "Normally the tool bodies are used up by the combine. Tick this to leave them in the part as bodies of their own, after they have been used.",
    ),
    (
        "Rib",
        "Add a web from an open line.",
        "Pick a sketch with an open line or curve. The line is given a thickness at right angles to the sketch plane, its ends are carried on until they meet the part, and the web joins the part. It stays up to date when the part changes.",
    ),
    (
        "Emboss",
        "Raise or sink shapes on a face.",
        "Pick a sketch with closed shapes and a face. The shapes are projected onto the face and raised from it (emboss) or sunk into it (engrave) by the depth. It works on flat and round faces and stops at the edges of the face.",
    ),
    (
        "Scale",
        "Make the part bigger or smaller.",
        "Scale all round, give each axis its own factor, or stretch along one axis. Choose the point that stays where it is: the origin, the middle of the bodies or a point you type. The factors must be above zero.",
    ),
    (
        "Delete Face",
        "Remove a face and close the gap.",
        "Pick the faces to remove. The faces around them are grown until they meet, so a rounded corner goes back to a sharp one. It is refused when nothing can close the gap, for example the top of a plain box.",
    ),
    (
        "Move Face",
        "Push a face in or out.",
        "Pick faces and type a distance. A positive distance moves the face out of the part, a negative one into it. Sloping faces around it run on to meet it, and a round face such as a hole or a boss gets a larger or smaller radius.",
    ),
    (
        "Replace Face",
        "Put a face onto another face.",
        "Pick flat faces to replace and the face they should lie on: flat, round or free-form, of any body. Seen straight along the face, the target must cover all of it. Use it to bring a step level with another or to give an end a curve.",
    ),
    (
        "Split Face",
        "Cut a face into pieces.",
        "Pick faces, flat or round, and cut them with a line from a sketch or with a plane. The part stays the same, but the face becomes two or more faces that you can pick one by one. The line must cross the face from edge to edge.",
    ),
    (
        "Rotate Face",
        "Tilt a flat face about one of its edges.",
        "Pick a flat face and a straight edge in its plane, then type an angle. A positive angle lifts the far side of the face out of the part, a negative one sinks it. The faces around it are extended or trimmed to meet it.",
    ),
    (
        "Bend Part",
        "Bend a bar or plate about a line.",
        "Pick a sketch with one line across the part. The part past the line is bent round by the angle, with the radius measured at the sketch plane, which keeps its length. Where it bends, the part may taper or change smoothly, but holes or steps there are refused.",
    ),
    (
        "field:rib.thickness",
        "How thick the web is.",
        "The thickness of the web in millimetres, at right angles to the sketch plane. You can type a number or a name from the parameters.",
    ),
    (
        "field:rib.placement",
        "Where the thickness lies.",
        "Centred puts half the thickness on each side of the sketch plane. The other two put all of it on one side, flush with the sketch plane. The web must not stand out past the edge of the part.",
    ),
    (
        "field:rib.direction",
        "Which way the ends are carried.",
        "Towards the body tries both ways along the sketch plane and takes the one where the web meets the part. Choose a way yourself if the part has openings on both sides.",
    ),
    (
        "field:rib.extent",
        "How far the ends go.",
        "Up to the body carries the ends on until the web meets the part. A distance carries them on by a length you type, which also works when there is nothing to stop at.",
    ),
    (
        "field:emboss.face",
        "The face the shapes go on.",
        "Click a face in the 3D view, then press Add selected face. The shapes are projected onto this face only, along the direction the sketch plane faces.",
    ),
    (
        "field:emboss.depth",
        "How far the relief goes.",
        "The height of the raised shape or the depth of the groove, in millimetres. It is measured along the face, so on a round face it follows the curve.",
    ),
    (
        "field:emboss.mode",
        "Raised or sunk.",
        "Raised adds material on the outside of the face. Sunk takes material away from the inside, like an engraving. The feature is named Emboss or Engrave to match.",
    ),
    (
        "field:emboss.wrap",
        "Roll the shapes round a cylinder.",
        "Instead of projecting the shapes straight onto a round face, roll them round it, like a label on a can. A width in the sketch becomes the same length around the cylinder, so letters keep their size. The sketch must be on a plane parallel to the cylinder's axis, and the shapes must be less than one turn wide.",
    ),
    (
        "field:scale.mode",
        "How the part is scaled.",
        "The same all round keeps the shape. A factor on each axis changes it. Stretch changes one direction only. Flat faces stay flat; round faces of a part with unequal factors become free-form surfaces.",
    ),
    (
        "field:scale.about",
        "The point that stays.",
        "The point does not move when the part grows or shrinks. The origin is the corner of the drawing, the middle is the centre of the bodies, and a point is one you type.",
    ),
    (
        "field:scale.limit",
        "Stretch only beyond this level.",
        "A coordinate along the stretch axis. The part is cut there, only the material beyond it is stretched, and the cut face keeps its size and place, so a boss can grow longer without getting fatter. Blank: the whole part. A parameter name works too.",
    ),
    (
        "field:scale.limit_side",
        "Which side of the level is stretched.",
        "Above stretches the material at larger coordinates than the level, below the material at smaller ones. The other part stays exactly as it is.",
    ),
    (
        "field:sweep.turn",
        "Whether the profile turns along the path.",
        "Not turned: the profile keeps its angle to the path. Twisted: it turns a set number of degrees about the path from start to end, evenly. Turned by a guide curve: it keeps pointing at a second curve beside the path.",
    ),
    (
        "field:sweep.twist",
        "Degrees the profile turns about the path.",
        "The profile turns this far from the start to the end of the path, evenly along its length. A positive number turns counter-clockwise looking along the path. The path must be smooth. Up to 3600 degrees either way.",
    ),
    (
        "field:sweep.guide_id",
        "The curve the profile follows.",
        "Pick a sketch or a 3D sketch with one curve beside the path. The profile turns so that it keeps pointing at it. A twist and a guide cannot be used together.",
    ),
    (
        "field:sweep.guide_mode",
        "What the guide curve does to the profile.",
        "Turn the profile towards it: the size stays. Turn and size the profile to touch it: the profile also grows or shrinks so its rim stays on the guide, which must start on the rim. The profile may then have no holes.",
    ),
    (
        "field:thread.tolerance_class",
        "Tolerance class of a metric thread, such as 6g.",
        "ISO 965 class: a grade and a position, lower case for a shaft (6g, 4h) and upper case for a hole (6H, 7H). The thread is cut in the middle of the class's limits. Blank is the basic size, and tapered pipe threads have no class.",
    ),
    (
        "field:face_edit:move.distance",
        "How far the face moves.",
        "In millimetres. A positive number moves the face out of the part, a negative number moves it into the part. The part must be deep enough for the face to move.",
    ),
    (
        "field:face_edit:split.by",
        "What cuts the face.",
        "A sketch line is carried onto the face straight along the sketch direction; for a flat face draw it on a plane parallel to the face. A plane cuts the face, flat or round, where the two meet.",
    ),
    (
        "field:face_edit:rotate.axis_edge",
        "The edge the face turns about.",
        "Click a straight edge of the face in the 3D view, then press Add selected edge. The edge stays where it is and the rest of the face tilts about it. It must lie in the plane of the face.",
    ),
    (
        "field:face_edit:rotate.angle",
        "How far the face tilts.",
        "In degrees, less than 89 either way. A positive angle lifts the far side of the face out of the part and adds material; a negative angle sinks it and takes material away.",
    ),
    (
        "field:bend_body.radius",
        "The radius of the bend.",
        "In millimetres, measured at the sketch plane, which keeps its length through the bend. It must be larger than the part is thick on the inside of the bend.",
    ),
    (
        "field:bend_body.angle",
        "How far the part is bent.",
        "In degrees, above 0 and below 360. The bent stretch is the radius times the angle long, so the part must reach that far past the line.",
    ),
    (
        "field:bend_body.other_side",
        "Bend the part on the other side.",
        "Normally the part on one side of the line is bent and the other stays. Tick this to bend the other side instead and keep the first one where it is.",
    ),
    (
        "field:bend_body.flip",
        "Bend away from the sketch side.",
        "Normally the part bends towards the side the sketch plane faces. Tick this to bend it the other way, behind the sketch plane.",
    ),
    (
        "Save Template",
        "Keep features to use in other parts.",
        "Pick the features to keep, with the sketches they are made from, and give the set a name. The values they use become parameters you set when you insert it. Each sketch becomes a place you pick, a plane or a face.",
    ),
    (
        "Insert Template",
        "Add a saved set of features.",
        "Choose a template, type its parameters and say where each sketch goes, a plane or a face. The features appear in the Model tree as a group. Insert the same template again with other values for a second copy.",
    ),
    (
        "Derive Part",
        "Make a part from another part file.",
        "Choose a saved part. Its bodies are brought in, scaled and mirrored if you like, and stay tied to the file. When the file changes, the derived part follows it. If the file is gone, the last result stays.",
    ),
    (
        "dialog:Refresh derived",
        "Read the source file again.",
        "Reads the part file once more and keeps the new result. Use it when the file has changed and the box to follow the file is off, or to be sure the part is up to date.",
    ),
    (
        "dialog:Use selected face",
        "Put the sketch on the selected face.",
        "Click a flat face in the 3D view first, then press this. The sketch of the template is drawn on that face and follows it if the part changes. Choose a plane in the list instead to use a plane.",
    ),
    (
        "field:template_save.features",
        "The features to keep.",
        "Tick the features of the template. Tick the sketches they are made from too, or the template cannot be saved. They keep their order from the Model tree.",
    ),
    (
        "field:template_save.name",
        "What the template is called.",
        "The name shown in the list when you insert it. A second template cannot have the same name.",
    ),
    (
        "field:template_save.description",
        "A line about the template.",
        "Shown under the name when the template is chosen. It can be left empty.",
    ),
    (
        "field:template_save.lift",
        "Make a typed value a parameter.",
        "For a number typed straight into a field, write Feature.field=name, for example Extrude1.distance=depth. The value becomes a parameter called depth. Separate several with commas.",
    ),
    (
        "field:template.template",
        "The saved set to insert.",
        "Pick a template from your library. Its parameters and the places for its sketches then appear. A parameter left empty has the value shown in grey.",
    ),
    (
        "field:template.name",
        "What this copy is called.",
        "The name of the group in the Model tree. It also starts the names of the parameters, so Boss gives Boss_width. It can be left empty.",
    ),
    (
        "field:derived.source",
        "The part file to derive from.",
        "Type the path of a saved part or press Browse. The path is kept, so the part can be read again when the file changes. Sketches and parameters of the source are not brought in.",
    ),
    (
        "field:derived.scale",
        "How much bigger or smaller.",
        "One factor for all directions. 0.5 makes it half the size, so its volume is an eighth. It must be above zero. You can type a name from the parameters.",
    ),
    (
        "field:derived.scale_x",
        "A factor along one axis only.",
        "Fill in X, Y or Z to scale that direction differently from the box above. Left empty, the factor above is used. Round faces become free-form when the factors differ.",
    ),
    (
        "field:derived.mirror",
        "Flip the part across a plane.",
        "The scaled part is mirrored across a plane through the origin. A box next to the origin on the plus side ends up on the minus side. Not mirrored leaves it where it is.",
    ),
    (
        "field:derived.auto_refresh",
        "Follow the file when it changes.",
        "On: the part reads the source again whenever it is rebuilt and the file is different. Off: it keeps the result it has until you press Refresh from the file.",
    ),
    (
        "field:shell.walls",
        "Same wall all round, or some thicker.",
        "Choose the second option to give some faces a wall of their own thickness. Two more fields then appear: pick those faces in the 3D view, and type their wall thickness. The other faces keep the thickness above.",
    ),
    (
        "Work Axis",
        "Add a helper axis.",
        "Adds a line in space with a direction, for example through two points, along an edge or along the middle of a round hole. Planes can be turned about it, copies can be placed round it and points can be found where it meets a plane.",
    ),
    (
        "Work Point",
        "Add a helper point.",
        "Adds a point in space, for example at the end or the middle of an edge, a distance along an edge, or where an axis meets a plane. Other helpers use it: three points make a plane, two make an axis.",
    ),
    (
        "UCS",
        "Add a coordinate system.",
        "Adds your own set of X, Y and Z directions from a point of your choice. It brings three planes you can draw on, and a pattern can be placed in it so its rows follow your directions.",
    ),
    (
        "field:workplane.kind",
        "How the plane is made.",
        "Offset moves a plane or a face. Three points puts the plane through them. At an angle turns a plane about an axis or an edge. Tangent touches a round face; halfway goes between two planes or faces.",
    ),
    (
        "field:workplane.p1",
        "A point the plane goes through.",
        "Type the three numbers, or choose a work point you made before. Use three points that are not in one line, or no plane can be made.",
    ),
    (
        "field:workplane.about_axis",
        "The axis to turn the plane about.",
        "Choose X, Y or Z, or a work axis you made. The plane is turned by the angle above. To turn about an edge of the part instead, pick the edge in the 3D view.",
    ),
    (
        "field:workplane.at",
        "Where on the round face to touch.",
        "Type a place on the side where the plane should touch the round face. The plane touches along the line of the face nearest to that place. A place on the axis of the face is refused.",
    ),
    (
        "field:workplane.plane1",
        "The first of the two planes.",
        "Choose a plane. If the two planes are parallel the new plane lies halfway between them. If they meet, the new plane splits the angle between them in two equal parts.",
    ),
    (
        "field:work_axis.mode",
        "How the axis is made.",
        "Two points makes a line through them. An edge uses a straight edge, or the middle of a circular one. A round face uses its axis. Two planes make the line where they meet; a face at a point is square to it.",
    ),
    (
        "field:work_axis.edge",
        "The edge the axis follows.",
        "Select an edge in the 3D view, then add it. A straight edge gives a line along it. A circular edge gives a line through its centre, square to it. Other edges have no axis.",
    ),
    (
        "field:work_axis.at",
        "The place on the face.",
        "Type a point on or near the face. The axis starts at the nearest place of the face and points straight out of it. The middle of the face is used when you type nothing else.",
    ),
    (
        "field:work_point.mode",
        "How the point is made.",
        "At the end of an edge uses its start or end. Halfway uses the middle of an edge. On an edge goes a distance from its start. An axis and a plane give where they meet; typed coordinates put it anywhere.",
    ),
    (
        "field:work_point.distance",
        "How far along the edge.",
        "Type a number or a formula such as width / 4. The point is measured from the start of the edge, or from the end if you tick the box below. A distance longer than the edge is refused.",
    ),
    (
        "field:work_point.from_end",
        "Measure from the other end.",
        "Normally the distance is measured from the start of the edge. Tick this to measure it from the end instead. Use it to place a point a fixed distance in from the far corner.",
    ),
    (
        "field:ucs.origin",
        "Where the coordinate system starts.",
        "Type the three numbers, or choose a work point. The new X, Y and Z directions start from this place. Patterns placed in the system turn about it.",
    ),
    (
        "field:ucs.x_dir",
        "The direction of the X axis.",
        "Type three numbers. Only the direction counts, not the length, so 0 1 0 is the same as 0 5 0. It must not be all zeros.",
    ),
    (
        "field:ucs.y_dir",
        "A direction in the XY plane.",
        "Type three numbers. The Y axis is this direction made square to X, and Z follows from X and Y. It must not point along the X axis.",
    ),
    (
        "field:pattern.mode",
        "What kind of pattern.",
        "Rectangular makes a grid. Circular turns copies round an axis. Along a path spaces them along a sketch curve or an edge. At the points of a sketch puts one copy at each point drawn there.",
    ),
    (
        "field:pattern.path_id",
        "The sketch whose curve is the path.",
        "Choose a sketch with a line, an arc or a chain of them. The copies follow it from its start. To use an edge of the part instead, pick the edge in the 3D view.",
    ),
    (
        "field:pattern.spread",
        "Share the copies over the whole path.",
        "Normally the copies are the distance apart you type. Tick this to spread them evenly from the start to the end of the path instead. On a closed path the last copy stops before the start.",
    ),
    (
        "field:pattern.orientation",
        "Whether the copies turn with the path.",
        "Keep the direction moves each copy without turning it. Turn with the path rotates each copy as the path bends, as a train follows a track. On a straight path both give the same result.",
    ),
    (
        "field:pattern.points_id",
        "The sketch that holds the points.",
        "Choose a sketch with points drawn in it. One copy is put at each of them. Circles and lines in the sketch are not used, only points.",
    ),
    (
        "field:pattern.reference",
        "Where the original is.",
        "The first point means the feature you copy already sits at the first point, so you get one copy for each point. The sketch origin means it sits at the origin, so each point gets a copy besides it.",
    ),
    (
        "field:pattern.placement",
        "Place the pattern in a coordinate system.",
        "Choose a coordinate system you made. The directions of the rows are then its X, Y and Z, and a circular pattern turns about its origin. Leave it empty to use the directions of the world.",
    ),
    (
        "field:pattern.about",
        "Turn about a work axis.",
        "Choose an axis you made. The copies turn round that line instead of an axis through the origin. Leave it empty to use the axis chosen above.",
    ),
    (
        "field:pattern.source",
        "Copy listed features, or pick faces.",
        "Normally you tick the features to copy in the list. Pick faces instead lets you click faces in the 3D view: each face is copied with the whole feature that made it, such as the boss or hole it belongs to. Pick features instead goes back to the list.",
    ),
    (
        "field:pattern.faces",
        "Faces whose features are copied.",
        "Click a face in the 3D view, then press Add selected face. The feature that made it is copied. A face made by a fillet, shell or move has no feature of its own to copy and is refused.",
    ),
    (
        "field:pattern.count1",
        "How many copies, counting the first.",
        "Type a number or a formula over your parameters, for example floor(width / pitch) to fit as many copies as the width allows. A formula that comes out below 1 gives one copy.",
    ),
    (
        "Plane from 3 Points",
        "Add a plane through three points.",
        "Adds a helper plane through three points. Type their numbers or choose work points you made before. The three points must not lie in one line.",
    ),
    (
        "Angle Plane",
        "Add a plane turned to an angle.",
        "Adds a helper plane by turning a plane or a face about an axis or an edge by the angle you type. Use it for a sloping face, such as a ramp or a hinge.",
    ),
    (
        "Tangent Plane",
        "Add a plane that touches a round face.",
        "Adds a helper plane that touches a round face, such as a pin or a hole, along one line. Choose the face and type roughly where on its side the plane should touch.",
    ),
    (
        "Mid-plane",
        "Add a plane halfway between two planes.",
        "Adds a helper plane halfway between two planes or two flat faces. If they meet at an angle, the new plane splits the angle in two. Use it to centre something between two faces.",
    ),
    (
        "Work features menu",
        "Open the other work features.",
        "Opens a list: a plane through three points, at an angle, tangent to a round face or halfway between two planes, and a work axis, a work point or a coordinate system.",
    ),
    (
        "Contour Flange",
        "Fold a flange along a drawn profile.",
        "First click an edge of the plate, then pick a sketch of the profile: an open chain of straight lines in a plane square to the edge, starting at the edge. Each line becomes a straight leg and each corner a bend, so one flange can have several folds.",
    ),
    (
        "Corner",
        "Join, open or overlap the seam of two flanges.",
        "Pick two flanges on neighbouring edges of a square corner. Closed lets them meet, open cuts each back by half the seam width, and overlap runs the first flange's leg past the corner over the end of the second. Each shows in the part and in the flat shape.",
    ),
    (
        "Cut-out",
        "Cut a rectangular hole, also across a bend.",
        "Pick a flange and give the rectangle as it looks in the flat shape: where it starts along the flange, where it starts across the bend, and its size. A hole that covers the bend is cut through the folded metal as well.",
    ),
    (
        "Sheet Cut",
        "Cut holes from a sketch, also over bends.",
        "Pick a sketch of closed outlines: each one becomes a hole square to the metal, cut as if in the flat shape, so it follows a bend. Draw it flat (on the plate's plane, read as the flat shape) or on the face of a flange. Over a bend an outline must be convex.",
    ),
    (
        "field:sheet_cut.sketch_id",
        "The sketch whose closed outlines are cut.",
        "Lines, arcs, circles and curves that close make the holes. On a plane parallel to the plate the sketch is the flat shape; on a flange's face it is carried into that flange's flat shape. Each hole must lie wholly in the metal and not meet another cut.",
    ),
    (
        "Form",
        "Stamp a dimple, a bead or a louvre.",
        "Choose a form from the small library and say where on the plate it stands. A dimple is a round bump, a bead is a raised ridge, a louvre is a tab bent up from a slot. The flat shape shows each form as marks.",
    ),
    (
        "Convert to Sheet Metal",
        "Turn a box, prism or bent profile into sheet metal.",
        "A plain box or a straight-sided convex prism becomes a tray: a floor and a wall on each side, with the same outer size. A strip of one thickness bent at sharp corners (an L, U or Z) becomes a base and flanges, its longest flat wall the base. Curved shapes are not converted.",
    ),
    (
        "Sheet Styles",
        "Set what each material gives new features.",
        "Opens a table with one style for each material: the smallest bend radius, the K-factor for small, middle and large radii, and the relief a new flange gets. The numbers belong to this part. Reset puts the factory numbers back.",
    ),
    (
        "Sheet metal menu",
        "Open the other sheet-metal tools.",
        "Opens a list. Under Flange: a contour flange from a profile, a corner between two flanges, a cut-out and a stamped form. Under Sheet Base: converting a box to sheet metal and the styles of the materials.",
    ),
    (
        "field:sheet_flange.parent",
        "Put this flange on the end of another one.",
        "Leave it as the edge of the plate to fold a plate edge. Choose a flange to build on its free end instead. The new flange then bends from where the first one stops, and no edge needs to be picked.",
    ),
    (
        "field:sheet_contour.sketch_id",
        "The open profile that is swept along the edge.",
        "Choose a sketch of straight lines joined in one chain, drawn in a plane square to the edge, with one end on the edge. The lines are the straight legs; each corner between them is a bend with the radius you set.",
    ),
    (
        "field:sheet_contour.relief",
        "Cut notches at the first bend.",
        "The notches work as for a flange: they stop the metal beside the flange from tearing. Choose none, a rectangular notch, a round-ended slot, or the relief that the style of the material gives.",
    ),
    (
        "field:sheet_corner.kind",
        "Closed meets, open leaves a seam, overlap laps.",
        "Closed lets the flanges meet; open cuts both back by half the seam width; overlap lengthens the first flange's leg past the corner and the second's up to the seam. Both flanges must reach the corner, bend the same way and have no flange on them. Overlap needs both bent 90 degrees.",
    ),
    (
        "field:sheet_corner.gap",
        "How wide the seam is, in mm.",
        "For an open corner, the width of the seam: each flange is cut back by half of it, and it must be above 0. For an overlap, the space left between the two legs, 0 or more. Both show in the part and in the flat shape.",
    ),
    (
        "field:sheet_corner.relief",
        "Cut a relief at the corner point.",
        "Two bends that meet at a corner can tear the sheet there. A relief cuts a hole at the corner: square, or round where it is in the plate. It takes the size out of the plate and the same across each flange's flat shape, through the bend.",
    ),
    (
        "field:sheet_corner.relief_size",
        "How big the corner relief is, in mm.",
        "The relief reaches this far from the corner point along both edges and across both flanges' flat shapes. It must be more than half the seam and less than each flange's flat length. Leave it empty to use the sheet thickness.",
    ),
    (
        "field:sheet_corner.flange1",
        "The first flange of the corner.",
        "Choose a flange, hem or contour flange that sits on the plate. It must run all the way to the corner it shares with the second flange.",
    ),
    (
        "field:sheet_cutout.flange",
        "The flange the rectangle is measured on.",
        "The rectangle is drawn on the flat shape of this flange. Along the flange it counts from the flange's start side. Across, it counts from where the bend begins; negative numbers go into the plate.",
    ),
    (
        "field:sheet_cutout.y_start",
        "Where the hole starts across the bend, in mm.",
        "Zero is where the bend zone begins in the flat shape. A negative number reaches into the plate beside the bend. The bend zone and then the straight leg follow, so a long hole runs across the fold.",
    ),
    (
        "field:sheet_cutout.length",
        "How long the hole is across the flat shape.",
        "Measured in the flat shape, across the bend, in mm. The hole must lie inside the blank: it may not run past the end of the flange or out of the plate.",
    ),
    (
        "field:sheet_form.kind",
        "Dimple, bead or louvre.",
        "A dimple is a round bump with sloping sides. A bead is a raised ridge with flat ends. A louvre is a tab cut out on three sides and bent up. Dimples and beads keep the volume of the part; they are pressed into the underside as well.",
    ),
    (
        "field:sheet_form.height",
        "How far the form rises above the plate, in mm.",
        "The rise above the top face. The sides slope at 45 degrees, so the size across must be larger than twice the height. The wall keeps the thickness of the sheet.",
    ),
    (
        "field:sheet_form.angle",
        "How far the louvre tab is bent up, in degrees.",
        "The tab is bent about the edge nearest the position you give, at the underside of the plate. It is above 0 and at most 90 degrees. The flat shape marks the cut sides and the bend line.",
    ),
    (
        "field:sheet_convert.open_face",
        "Which face of the tray is left open.",
        "With the top open, the bottom face becomes the floor and the walls rise. With the bottom open, the top face becomes the roof and the walls hang down. The outer size stays the same; a bent profile ignores this.",
    ),
    (
        "field:sheet_convert.corner_gap",
        "The seam at the square corners, in mm.",
        "Zero closes the corners so the walls meet. A number above zero rips the square corners open: each wall is cut back by half of it there, as an open corner does. Corners that are not square, and bent profiles, get no seam.",
    ),
    (
        "styles:Smallest radius",
        "The smallest bend radius, in thicknesses.",
        "A bend with a smaller inside radius than this many thicknesses may crack the sheet. New sheets of this material use at least this radius, and a bend below it gets a warning.",
    ),
    (
        "styles:K small",
        "K-factor when the radius is below the thickness.",
        "The K-factor says where the neutral line lies in the thickness, from 0 to 0.5. It decides how long the flat blank of a bend is. A sharp bend uses a smaller value than a wide one.",
    ),
    (
        "styles:K middle",
        "K-factor for a radius up to 3 thicknesses.",
        "Used when the inside radius is from one thickness up to three. It is from 0 to 0.5 and decides the bend allowance, the length of the neutral line in the bend.",
    ),
    (
        "styles:K large",
        "K-factor for a radius of 3 thicknesses or more.",
        "Used for wide bends. It is from 0 to 0.5. A wide bend keeps the neutral line near the middle of the sheet, so the value is close to 0.5.",
    ),
    (
        "styles:Relief width",
        "How wide a new relief is, in thicknesses.",
        "A new flange that asks for the style's relief gets notches this many thicknesses wide, measured along the edge. The part keeps the size in mm when the flange is made.",
    ),
    (
        "styles:Relief depth",
        "How deep a new relief is, in thicknesses.",
        "The notch goes this many thicknesses into the plate from the start of the bend. A round-ended slot must be at least half as deep as it is wide.",
    ),
    (
        "styles:Apply",
        "Keep these numbers for this material.",
        "Checks the numbers and stores them in the part. Features made afterwards use them. Features that exist already keep the numbers they were made with.",
    ),
    (
        "styles:Reset to factory",
        "Put the factory numbers of the material back.",
        "Removes the changes this part has for the chosen material, so it uses the table that comes with the program again.",
    ),
    (
        "styles:Close",
        "Close the window of the styles.",
        "Closes the window. Numbers you have not applied are dropped.",
    ),
    (
        "params:Multi-value",
        "Give a parameter a list of values to choose from.",
        "Opens a window where you name a parameter and list its values, for example the sheet thicknesses 1, 1.5 and 2. One value is in use at a time. Choose another in the table and the part is rebuilt with it.",
    ),
    (
        "params:Link",
        "Read parameters from a shared parameter file.",
        "Several parts can read the same file, so a size is kept in one place. The part remembers the file and its path, reads it again whenever it is rebuilt, and cannot change the linked values itself.",
    ),
    (
        "params:Import CSV",
        "Read parameters from a spreadsheet saved as CSV.",
        "The file needs a header row with name and value, and may have unit and comment. The values can be formulas. The parameters are read-only in the part and can be read again after the spreadsheet changes.",
    ),
    (
        "params:Refresh links",
        "Read the linked files again now.",
        "Reads every shared parameter file and CSV the part uses and rebuilds the part with what changed. A file that is missing keeps the last values and the program says so.",
    ),
    (
        "params:Properties",
        "Edit the custom properties of this document.",
        "Properties are a name and a text, for example Supplier. A drawing can show one in its title block as Model followed by a dot and the name, and the parts list of an assembly shows the properties of each part.",
    ),
    (
        "Document Properties",
        "Title, part number, mass, cost and your own properties.",
        "Lists the standard properties of the part or assembly and the ones you add. Each has a type (text, number, date, yes/no), a value and, for numbers, a unit. A drawing's title block and the parts list show them.",
    ),
    // ---- the Drawing Standards window
    (
        "Drawing Standards",
        "Standard, styles, templates and title blocks.",
        "Puts ISO, ANSI or DIN line widths, line types, text heights and arrowheads on the drawing, or a style set of your own. Save the sheet as a template to start other sheets from, and build a title block whose fields show the model's properties.",
    ),
    (
        "dwgstd:Page",
        "Show this page of the window.",
        "Standard and styles sets the pens and text of the drawing, Templates keeps sheets to start from, and Title block lets you change the boxes and fields in the corner of the sheet.",
    ),
    (
        "dwgstd:Standard",
        "Put this standard on the drawing.",
        "Sets every style of the drawing to what the standard asks for: thick and thin line widths, dashed and chain lines, text heights, the arrowhead and the decimal sign. ANSI also turns projected views to third angle.",
    ),
    (
        "dwgstd:Style set",
        "Put this style set of yours on the drawing.",
        "A style set is a standard with your own changes, saved under a name. Choosing it gives the drawing its widths, line types, text heights and arrowheads, and the projection angle of the standard it was made from.",
    ),
    (
        "dwgstd:Delete style set",
        "Delete this style set of yours.",
        "Removes the saved style set from your settings folder. Drawings that used it keep their styles; only the name for choosing it again goes away.",
    ),
    (
        "dwgstd:Width",
        "Pen width in millimetres.",
        "How wide the lines of this kind are printed, in millimetres. ISO keeps thick lines twice as wide as thin ones: 0.5 and 0.25 in the usual line group. Press Apply to use it.",
    ),
    (
        "dwgstd:Line type",
        "Solid, dashed, chain, double chain or dotted.",
        "The pattern of the lines of this kind. The lengths of the dashes and gaps follow the standard: under ISO they grow with the line width, under ANSI they are fixed millimetres. Press Apply to use it.",
    ),
    (
        "dwgstd:Text height",
        "Height of capital letters, in millimetres.",
        "How tall the text of this kind is printed. ISO heights go 2.5, 3.5, 5, 7 and on; ANSI uses 3 for notes and 6 for titles. Press Apply to use it.",
    ),
    (
        "dwgstd:Arrow length",
        "Length of an arrowhead, in millimetres.",
        "How long the arrowheads at the ends of dimension lines are drawn. ANSI asks for 3 mm, three times as long as wide. Press Apply to use it.",
    ),
    (
        "dwgstd:Arrowhead",
        "How dimension lines end.",
        "A filled or open triangle, two open strokes, an oblique stroke as on building drawings, or a dot. Every dimension of the drawing uses it.",
    ),
    (
        "dwgstd:Opening",
        "Angle of the arrowhead, in degrees.",
        "How wide the arrowhead opens: DIN uses 15 degrees, many ISO drawings 30. A wider opening gives a blunter arrow.",
    ),
    (
        "dwgstd:Decimal sign",
        "Point or comma before the decimals.",
        "Choose a comma to write 12,5 instead of 12.5 in the dimensions, as DIN drawings do. The values themselves do not change.",
    ),
    (
        "dwgstd:Apply",
        "Use the changed styles on the drawing.",
        "Sends every width, line type, text height and arrow you have changed to the drawing, which is drawn again. Undo takes the change back.",
    ),
    (
        "dwgstd:Style set name",
        "Name of the style set to save.",
        "Type a name for the drawing's present standard and styles. Saved style sets are listed beside the standards and can be put on any drawing.",
    ),
    (
        "dwgstd:Save style set",
        "Save these styles under the name.",
        "Writes the drawing's standard and styles to your settings folder under the name typed beside it, replacing one of the same name.",
    ),
    (
        "dwgstd:Use template",
        "Put this template on the sheet.",
        "Gives the sheet the template's paper size, frame and title block, and the drawing its standard and styles. Properties such as Company are filled in where the drawing has none.",
    ),
    (
        "dwgstd:New drawing",
        "Start a new drawing from this template.",
        "Makes a new drawing with one sheet set up as the template says: size, frame, title block, standard and styles. It opens in its own tab.",
    ),
    (
        "dwgstd:Delete template",
        "Delete this template.",
        "Removes the template file from your settings folder. Sheets made from it keep their frame and title block.",
    ),
    (
        "dwgstd:Template name",
        "Name of the template to save.",
        "Type a name for a template made from the sheet in front: its paper, frame, title block and the drawing's standard and styles.",
    ),
    (
        "dwgstd:Save template",
        "Save this sheet as a template.",
        "Writes the sheet's size, frame and title block with its fields, and the drawing's standard, styles, Company and Author, to a template file you can start sheets and drawings from.",
    ),
    (
        "dwgstd:Block",
        "Show the fields of this title block.",
        "Lists the fields of the title block so you can change them. The one marked on sheet is the block the sheet in front uses.",
    ),
    (
        "dwgstd:Use block",
        "Use this title block on the sheet.",
        "The sheet in front gets the chosen title block in its corner, with its fields filled from the drawing and the model.",
    ),
    (
        "dwgstd:Field",
        "Pick a field to change it, or type a name.",
        "Clicking a field puts its kind, text and place in the row below, where you can change them. A new name adds a field to the block.",
    ),
    (
        "dwgstd:Field kind",
        "Property, fixed text, or asked for per sheet.",
        "A property field shows a value from the drawing or model each time, such as the part number or mass. Static text is printed as typed, and a prompted field is filled in for each sheet.",
    ),
    (
        "dwgstd:Field text",
        "The property to show, or the text.",
        "For a property field choose what it shows: the drawing's title, the sheet's scale, or Model and the name of any property of the part, including your own. For other kinds type the text.",
    ),
    (
        "dwgstd:Field place",
        "Place and height of the field, in millimetres.",
        "X and Y are measured from the bottom left corner of the title block to the start of the text. Height is the height of its capital letters.",
    ),
    (
        "dwgstd:Add field",
        "Add the field to the block, or change it.",
        "Puts the field in the row into the title block, or changes the field of the same name. The cross on a row takes that field out.",
    ),
    (
        "dwgstd:Make block",
        "Make a new title block on this sheet.",
        "Makes a title block under the typed name, as a copy of the one shown or empty with only its outline, and puts it on the sheet in front. Add fields to it afterwards.",
    ),
    (
        "props:Value",
        "The value: a text, a number, a date or yes/no.",
        "Type the value. A number is in the unit beside it; 500 g in a kg field becomes 0.5. A date is written 2026-12-20. Leave it empty when the expression gives the value.",
    ),
    (
        "props:Unit",
        "The unit of the number: mm, kg, l, EUR ...",
        "Lengths (mm, cm, m, in, ft), masses (g, kg, t, lb), areas and volumes are converted when an expression gives the value. Any other word, such as EUR, is shown after the number as it is.",
    ),
    (
        "props:Expression",
        "Work the value out from parameters and properties.",
        "For a number, write a formula with parameters, other number properties and Mass, Volume or Area of the model, for example Mass * 4. For a text, put names in braces: {PartNumber}-{Revision}. Leave it empty to type the value.",
    ),
    (
        "props:Remove",
        "Remove this property from the document.",
        "Takes the property out of the document. A standard one stays in the list, empty, and Material and Mass go back to what the model says.",
    ),
    (
        "props:New name",
        "The name of a new property.",
        "Letters, digits and underscores, starting with a letter, for example Supplier or Weld_class. Expressions and title blocks use this name.",
    ),
    (
        "props:New type",
        "What kind of value the new property holds.",
        "Text for words, Number for amounts with a unit, Date for a day, Yes/No for a check. The type decides how the value is checked and shown.",
    ),
    (
        "props:Add",
        "Add the new property to the document.",
        "Adds the property with its type, value, unit and expression. It is saved with the document and shown at once in the list above.",
    ),
    (
        "props:Apply",
        "Save the changed values now.",
        "Saves every row you changed and keeps the window open, so you can see what the expressions give. OK does the same and closes the window.",
    ),
    (
        "paramwin:Name",
        "The name of the parameter.",
        "Letters, digits and underscores, not starting with a digit. If the name is already a parameter, it gets the list of values.",
    ),
    (
        "paramwin:Value",
        "One value the parameter can take.",
        "A number or a formula over other parameters. At least two values are needed. Choose which one is in use with Value in use.",
    ),
    (
        "paramwin:Add value",
        "Add another value to the list.",
        "Adds an empty line for one more value. The x beside a line takes that value out of the list.",
    ),
    (
        "paramwin:File",
        "The shared parameter file to read.",
        "The path of a file written with param.save_shared or by another part. A path inside the project folder is kept relative to the document, so the folder can be moved.",
    ),
    (
        "paramwin:CSV file",
        "The spreadsheet file to read.",
        "A CSV file saved from a spreadsheet, with commas, semicolons or tabs between the cells. The first row names the columns: name, value, and optionally unit and comment.",
    ),
    (
        "paramwin:Names",
        "Take only some of the parameters.",
        "Type the names, separated by commas. Leave it empty to take every parameter in the file. A parameter that uses another one needs that one too.",
    ),
    (
        "paramwin:Property name",
        "The name of the property.",
        "Letters, digits and underscores, starting with a letter. Title, PartNumber and Designer are the ones the title block already uses.",
    ),
    (
        "paramwin:Property value",
        "The text of the property.",
        "Any text up to 500 characters. Setting a name that exists replaces its text.",
    ),
    (
        "paramwin:OK",
        "Make the parameters.",
        "Sends what you typed as a command and closes the window when it works. If it does not, the reason is shown here and nothing is changed.",
    ),
    (
        "paramwin:Cancel",
        "Close without changing anything.",
        "Closes the window. The parameters stay as they were.",
    ),
    (
        "paramwin:Set",
        "Set the property.",
        "Adds the property or replaces its text. It is stored in the document and can be undone.",
    ),
    (
        "paramwin:Close",
        "Close the properties.",
        "Closes the window. The properties are kept in the document.",
    ),
    (
        "sketch:Parabola",
        "Draw a piece of a parabola.",
        "Click the vertex (where it turns), then the focus, then where the curve starts and where it ends. You can also press on the vertex and drag to the focus. The ends stay on the curve, and a line can be made tangent to it.",
    ),
    (
        "sketch:Hyperbola",
        "Draw a piece of a hyperbola branch.",
        "Click the centre, then the vertex on the branch, then where the branch starts (this sets how wide it opens), then where it ends. Every point of it is the same amount further from one focus than from the other.",
    ),
    (
        "Start 3D Sketch",
        "Start drawing lines in space.",
        "Begins a 3D sketch: points, lines, arcs and splines with x, y and z, drawn in the model view. Use it as the path of a sweep, a surface sweep or a pattern along a path.",
    ),
    (
        "Conics menu",
        "Open the other conic curves.",
        "Opens a list under Circle: Ellipse, Elliptic Arc, Parabola and Hyperbola. Like the circle they are conic sections, the curves a plane cuts from a cone.",
    ),
    (
        "Dimension menu",
        "Open the tools that set one kind of size.",
        "Opens a list under Dimension: Diameter, Angle, Radius, Arc Length and Symmetric Dim. The Dimension button picks the kind of size from what you click; each tool in the list sets that one kind only.",
    ),
    (
        "Rectangle menu",
        "Open the other ways to draw a rectangle.",
        "Opens a list under Rectangle. The button draws a rectangle from two opposite corners; Centre Rectangle draws one from its middle and a corner, so it stays centred on the point you click first.",
    ),
    (
        "Slot menu",
        "Open the other ways to draw a slot.",
        "Opens a list under Slot. The button joins the centres of the two round ends; Overall Slot is given by its outer ends and Centre-Point Slot by its middle. The two arc slots are bent round a circle, one by three places and one by a centre point.",
    ),
    (
        "Arc menu",
        "Open the other ways to draw an arc.",
        "Opens a list under Arc. The button draws an arc from its centre and two ends; 3-Point Arc draws one through three places, and Tangent Arc carries on smoothly from the end of a line or arc.",
    ),
    (
        "Sketch menu",
        "Open the other kinds of sketch.",
        "Opens a list under Start 2D Sketch. Start 3D Sketch is there: a sketch whose points are in space, for paths that do not lie in one plane.",
    ),
    (
        "space:Line",
        "Draw lines in space.",
        "Click points in the model view: each click ends a line and starts the next. A click lands on a sketch point, a corner or face of the part, or else on the working plane. Press and drag draws one line.",
    ),
    (
        "space:Arc",
        "Draw an arc in space.",
        "Click the start, the end, then a place the arc passes through. The arc lies on the circle through the three points, so it can tilt in any direction.",
    ),
    (
        "space:Spline",
        "Draw a smooth curve in space.",
        "Click the points it passes through, then press Enter or End Spline. The curve bends smoothly through every point.",
    ),
    (
        "space:Point",
        "Put a point in space.",
        "Click where the point goes. It can be fixed, put on a plane, or tied to other points with constraints.",
    ),
    (
        "space:Select",
        "Pick points and curves.",
        "Click a point or a curve to select it; hold Shift to add more. Drag a grip to move its point; the constraints still hold.",
    ),
    (
        "space:XY",
        "Clicks land on the XY plane.",
        "Clicks in open space land on the XY plane, moved up by the offset. Clicks on the part or on a sketch point still land there.",
    ),
    (
        "space:XZ",
        "Clicks land on the XZ plane.",
        "Clicks in open space land on the XZ plane, moved along Y by the offset. Clicks on the part or on a sketch point still land there.",
    ),
    (
        "space:YZ",
        "Clicks land on the YZ plane.",
        "Clicks in open space land on the YZ plane, moved along X by the offset. Clicks on the part or on a sketch point still land there.",
    ),
    (
        "space:Plane offset",
        "How far the working plane is moved.",
        "The working plane is moved this many millimetres along its own normal. Change it to draw at another height, then draw the next points.",
    ),
    (
        "space:Coincident",
        "Join two points.",
        "Select two points: they are held at one place, so curves that end there join.",
    ),
    (
        "space:Dimension",
        "Set the distance of two points.",
        "Select two points or one line. The distance is held at the number in the Distance box, or at what it measures now when the box is 0.",
    ),
    (
        "space:Fix",
        "Hold points where they are.",
        "Select points or curves: their points stay where they are while the rest of the sketch moves.",
    ),
    (
        "space:On Plane",
        "Hold a point on the working plane.",
        "Select one point: it is held on the working plane as it is set now (XY, XZ or YZ at its offset).",
    ),
    (
        "space:Equal",
        "Give two lines the same length.",
        "Select two lines: they keep the same length, whichever way they point.",
    ),
    (
        "space:Parallel",
        "Keep two lines pointing the same way.",
        "Select two lines: they keep the same direction in space.",
    ),
    (
        "space:Perpendicular",
        "Keep two lines square.",
        "Select two lines: they stay at a right angle to each other in space.",
    ),
    (
        "space:Parallel to X",
        "Make a line run along X.",
        "Select one line: it is held parallel to the X axis of the part.",
    ),
    (
        "space:Parallel to Y",
        "Make a line run along Y.",
        "Select one line: it is held parallel to the Y axis of the part.",
    ),
    (
        "space:Parallel to Z",
        "Make a line run along Z.",
        "Select one line: it is held parallel to the Z axis of the part, straight up or down.",
    ),
    (
        "space:Perpendicular to X",
        "Make a line square to X.",
        "Select one line: it is held at a right angle to the X axis, so it stays in a plane like YZ.",
    ),
    (
        "space:Perpendicular to Y",
        "Make a line square to Y.",
        "Select one line: it is held at a right angle to the Y axis, so it stays in a plane like XZ.",
    ),
    (
        "space:Perpendicular to Z",
        "Make a line square to Z.",
        "Select one line: it is held at a right angle to the Z axis, so it stays level.",
    ),
    (
        "space:Distance value",
        "The number a Dimension sets.",
        "Type the distance in millimetres before you press Dimension. Leave it at 0 to keep the distance the points have now.",
    ),
    (
        "space:End Spline",
        "Finish the spline being drawn.",
        "Draws the spline through the points clicked so far. Pressing Enter does the same.",
    ),
    (
        "space:Delete",
        "Remove the selected curves.",
        "Removes the selected lines, arcs and splines, with the constraints that used them.",
    ),
    (
        "space:Finish 3D Sketch",
        "Leave the 3D sketch.",
        "Closes the 3D sketch. It stays in the part, and a sweep or a pattern can use it as its path.",
    ),
    (
        "Surface Texture",
        "Mark how smooth a surface must be.",
        "Click an edge of a view, then fill in the window: roughness, lay, allowance and how it is made. The symbol (ISO 1302) stands on the edge, pointing away from the part.",
    ),
    (
        "Weld Symbol",
        "Show how two parts are welded.",
        "Click the joint, then choose the weld on each side of the line: fillet, butt, V, U and more, with size, length and pitch. The arrow points at the joint. All round and on site are tick boxes.",
    ),
    (
        "Edge Symbol",
        "Say how sharp an edge may be.",
        "Click an edge, then choose whether a burr is allowed or the edge must be broken, and by how much. The corner symbol follows ISO 13715 and can be put on an inside edge too.",
    ),
    (
        "Feature Frame",
        "Add a geometric tolerance frame.",
        "Click an edge, then choose one of the 14 tolerance symbols, the zone, a diameter sign, a material condition and up to three datums. The frame can also hang under a dimension or a note.",
    ),
    (
        "Datum Feature",
        "Mark a datum with a letter.",
        "Click an edge to put a box with a letter on it, joined to a filled triangle on the edge. Each letter is used once on the sheet. The letters I, O and Q are never used.",
    ),
    (
        "Datum Target",
        "Mark a datum target point.",
        "Click the target point. A circle with the target size over the datum letter and number is joined to it by a line, and a cross marks the point.",
    ),
    (
        "Broken View",
        "Cut the middle out of a long part.",
        "Pick a view and say where the cut starts and ends. The middle is taken out and the two edges are closed up with break lines. Dimensions across the break still show the true length.",
    ),
    (
        "Crop View",
        "Show only part of a view.",
        "Pick a view and give a rectangle or a circle round the part to keep. Everything outside it is cut away. Choose No crop to draw the whole view again.",
    ),
    (
        "Broken-out Section",
        "Cut a window into a view.",
        "Give a rectangle or a circle on a view. Inside it the part is cut by a plane at the depth you say and drawn with the cut faces hatched. The lines under it are hidden.",
    ),
    (
        "Shading",
        "Paint the faces of a view in grey.",
        "Pick a view and tick the box to shade its faces under the edges. You can also turn it to an isometric view and choose whether hidden lines are drawn dashed.",
    ),
    (
        "Exploded View",
        "Draw an assembly pulled apart.",
        "Pick an assembly and one of its exploded views. The parts are drawn where the steps put them. A parts list and a balloon on every part are added unless you turn that off.",
    ),
    (
        "Hatching",
        "Choose the hatch pattern, angle and spacing of a section.",
        "Pick a section or broken-out section. Choose lines, cross-hatch, dots or solid, turn the lines to any angle and spread them with a scale. A region number changes only that cut piece, so each part cut through can have its own.",
    ),
    (
        "Section Parts",
        "Choose which parts a section cuts and which stay whole.",
        "For a section of an assembly. Bolts, nuts, washers and pins from the catalogue are drawn whole when the cut runs along them. You can name more parts to leave whole, such as a shaft, or cut the bolts after all.",
    ),
    (
        "Edge Display",
        "Show or hide hidden edges, tangent edges and threads.",
        "Pick a view. Hidden edges can be left out or drawn dashed; tangent edges, where faces meet smoothly, can be left out, drawn thin, drawn like seen edges or dashed. Untick the box to leave the cosmetic threads out.",
    ),
    (
        "Symbols menu",
        "More symbols for a drawing.",
        "Opens a list with the weld symbol and the edge symbol. They work like the Surface Texture button: click a place on a view and fill in the window.",
    ),
    (
        "Tolerance menu",
        "More tolerance marks.",
        "Opens a list with the datum feature and the datum target. A datum letter used in a feature control frame should be marked on the sheet with one of them.",
    ),
    (
        "View options menu",
        "More ways to draw a view.",
        "Opens a list with crop view, broken-out section, shading and exploded view. Each one opens a window where you pick the view and give the numbers.",
    ),
    (
        "symbol:Surface symbol",
        "Choose the kind of surface symbol.",
        "A plain check mark means any way of making the surface. A triangle means material must be removed. A circle in the triangle means it must be left as it is.",
    ),
    (
        "symbol:Roughness Ra (um)",
        "Write the roughness value.",
        "The average roughness in micrometres, for example 1.6. It is written as Ra 1.6 over the line of the symbol. Leave it blank to show no value.",
    ),
    (
        "symbol:Lay",
        "Choose the direction of the lay.",
        "The lay is the direction of the tool marks: parallel, perpendicular, crossed, many directions, circular or radial. It is drawn under the line of the symbol.",
    ),
    (
        "symbol:Machining allowance (mm)",
        "Write the machining allowance.",
        "The extra material to be machined away, in millimetres. It is written in brackets under the line of the symbol. It cannot be used with a surface that must not be machined.",
    ),
    (
        "symbol:Production method",
        "Write how the surface is made.",
        "Words such as ground or milled. They are written over the line of the symbol, above the roughness.",
    ),
    (
        "symbol:Same all round the outline",
        "Use the same surface all round.",
        "Draws a small circle on the corner of the symbol. It means every surface round the outline of the view has this texture.",
    ),
    (
        "symbol:All other surfaces",
        "Use it for every other surface.",
        "Draws the symbol followed by a plain check mark in brackets. It says that every surface not marked on the drawing has this texture. It stands free on the sheet: click near the title block. There is one per sheet.",
    ),
    (
        "symbol:Other side of the edge",
        "Put the symbol on the other side.",
        "Tick it to turn the symbol round so that it stands on the other side of the edge. Use it when the symbol would be on the inside of the part.",
    ),
    (
        "symbol:Put it exactly where I clicked",
        "Do not move it onto an edge.",
        "Normally the symbol is moved onto the nearest edge. Tick this to put it exactly where you clicked, even if no edge is near.",
    ),
    (
        "symbol:Arrow side weld",
        "Choose the weld on the arrow side.",
        "The kind of weld on the side the arrow points at. It is drawn below the line. Choose No weld if there is none on this side.",
    ),
    (
        "symbol:Arrow side size",
        "Write the size of the weld.",
        "The size with its letter, for example a5 for a throat of 5 or z6 for a leg of 6. It is written before the weld symbol.",
    ),
    (
        "symbol:Arrow side length",
        "Write the length of each weld.",
        "The length of each weld in millimetres. It is written after the weld symbol. Leave it blank for a weld along the whole joint.",
    ),
    (
        "symbol:Arrow side pitch",
        "Write the distance between welds.",
        "The distance from one weld to the next when the weld is in short pieces. It is written in brackets after the length. It needs a length.",
    ),
    (
        "symbol:Arrow side number",
        "Write how many welds there are.",
        "The number of welds in the row. It is written before the length, for example 3x50. Leave it blank for one weld.",
    ),
    (
        "symbol:Arrow side contour",
        "Shape of the finished weld.",
        "Flat, convex or concave. A short line or arc is drawn outside the weld symbol on the arrow side. Convex bulges away from the weld, concave bulges into it. Leave it empty to show no contour.",
    ),
    (
        "symbol:Arrow side finish",
        "Letter of the finishing method.",
        "The method used to finish the weld: chipping C, grinding G, hammering H, machining M, planishing P, rolling R or U if it is not specified. The letter is drawn outside the contour symbol.",
    ),
    (
        "symbol:Other side weld",
        "Choose the weld on the other side.",
        "The kind of weld on the side away from the arrow. It is drawn above the line. Choose No weld if there is none on this side.",
    ),
    (
        "symbol:Other side size",
        "Write the size of the weld.",
        "The size with its letter, for example a5 for a throat of 5 or z6 for a leg of 6. It is written before the weld symbol.",
    ),
    (
        "symbol:Other side length",
        "Write the length of each weld.",
        "The length of each weld in millimetres. It is written after the weld symbol. Leave it blank for a weld along the whole joint.",
    ),
    (
        "symbol:Other side pitch",
        "Write the distance between welds.",
        "The distance from one weld to the next when the weld is in short pieces. It is written in brackets after the length. It needs a length.",
    ),
    (
        "symbol:Other side number",
        "Write how many welds there are.",
        "The number of welds in the row. It is written before the length, for example 3x50. Leave it blank for one weld.",
    ),
    (
        "symbol:Other side contour",
        "Shape of the finished weld.",
        "Flat, convex or concave. A short line or arc is drawn outside the weld symbol on the other side, above the line. Convex bulges away from the weld, concave bulges into it. Leave it empty to show no contour.",
    ),
    (
        "symbol:Other side finish",
        "Letter of the finishing method.",
        "The method used to finish the weld: chipping C, grinding G, hammering H, machining M, planishing P, rolling R or U if it is not specified. The letter is drawn outside the contour symbol, above the line.",
    ),
    (
        "symbol:All around",
        "Weld all the way round.",
        "Draws a circle where the arrow meets the line. It means the weld goes all the way round the joint.",
    ),
    (
        "symbol:Made on site (field weld)",
        "Mark a weld made on site.",
        "Draws a small flag on the line. It means the weld is made on site and not in the workshop.",
    ),
    (
        "symbol:Words in the tail",
        "Write the process in the tail.",
        "Text such as a process number. It is written in a fork at the far end of the line.",
    ),
    (
        "symbol:Edge condition",
        "Choose the edge condition.",
        "Edge broken means the edge must be broken or deburred by at least the size. Burr allowed means a burr up to the size is fine. The third means either.",
    ),
    (
        "symbol:Edge size (mm)",
        "Write the size of the edge.",
        "The size in millimetres. It is written with its sign beside the corner symbol. Leave it blank to show only the corner.",
    ),
    (
        "symbol:Inside edge",
        "The edge is on the inside.",
        "Tick it for the rim of a hole or a pocket. The corner symbol is then drawn the other way round.",
    ),
    (
        "symbol:Tolerance symbol",
        "Choose the tolerance symbol.",
        "One of the 14 symbols of ISO 1101. Form tolerances such as flatness take no datum. Orientation, position and run-out ones need at least one datum.",
    ),
    (
        "symbol:Tolerance zone (mm)",
        "Write the width of the zone.",
        "The width of the tolerance zone in millimetres, above zero. It is written in the second cell of the frame.",
    ),
    (
        "symbol:Diameter zone",
        "The zone is a cylinder.",
        "Puts a diameter sign before the figure. Only some symbols allow it, such as position, straightness and perpendicularity.",
    ),
    (
        "symbol:Material condition",
        "Choose M or L for the feature.",
        "Maximum or least material condition of the toleranced feature. It is drawn as a letter in a circle after the figure.",
    ),
    (
        "symbol:Other zone modifiers",
        "Add P, F or T to the zone.",
        "P is a projected zone, F the free state and T a tangent plane. Each is drawn as a letter in a circle after the figure. P is for position and the orientation tolerances, T for flatness and the orientation ones.",
    ),
    (
        "symbol:Projected zone height (mm)",
        "Write the height of the projected zone.",
        "The height in millimetres of the projected tolerance zone. It is written after the circled P, so P must be chosen as well. Leave it empty to show only the P.",
    ),
    (
        "symbol:Show it in the title block",
        "Copy the Ra into the title block.",
        "Adds a label and a field to the title block that show the Ra of this all-other-surfaces symbol. When you change the symbol later, the title block follows. Only used when All other surfaces is ticked.",
    ),
    (
        "symbol:Zone form",
        "Add ST, CZ or UZ after the figure.",
        "ST is statistical tolerancing. CZ is a combined zone for several features. UZ is an unequally disposed zone and needs an offset; it is for the profile tolerances. It is written in the tolerance cell after the figure and the circled letters.",
    ),
    (
        "symbol:Zone offset for UZ (mm, signed)",
        "The offset of the UZ zone.",
        "How far the zone is moved, signed: +0.2 or -0.1. Only used with the zone form UZ, where it is needed. It is written after the letters UZ.",
    ),
    (
        "symbol:Lower row zone (mm)",
        "Make a composite frame.",
        "Writes a second row under the frame that shares its symbol cell. Its zone must be smaller than the first row. Only position and the profile tolerances can be composite. Leave it empty for a plain frame.",
    ),
    (
        "symbol:Lower row diameter zone",
        "The lower zone is a cylinder.",
        "Puts a diameter sign before the figure of the lower row. Only position allows it among the composite tolerances. It is used only when a lower row zone is written.",
    ),
    (
        "symbol:Lower row datums",
        "Datums of the lower row.",
        "Up to three datum letters of the second row, split by commas or spaces, such as A B. A letter can carry circled modifiers in brackets, such as B(M). Used only when a lower row zone is written.",
    ),
    (
        "symbol:Primary datum",
        "Write the first datum.",
        "The letter of the datum the feature is measured from first. Add modifiers in brackets: (M), (L), (P), (F) or two such as (MP). Use A-B for a common datum.",
    ),
    (
        "symbol:Secondary datum",
        "Write the second datum.",
        "The letter of the second datum, if there is one. Add modifiers in brackets, such as (M), (L), (P) or (F).",
    ),
    (
        "symbol:Tertiary datum",
        "Write the third datum.",
        "The letter of the third datum, if there is one. Add modifiers in brackets, such as (M), (L), (P) or (F).",
    ),
    (
        "symbol:Words over the frame",
        "Write a note over the frame.",
        "Text such as 4x for four features. It is written just over the frame.",
    ),
    (
        "symbol:Attach to",
        "Hang the frame under something.",
        "Choose a dimension, note or leader on this view and the frame is put under it. Choose A leader from the edge to give the frame an arrow of its own.",
    ),
    (
        "symbol:Datum feature letter",
        "Write the datum letter.",
        "One capital letter other than I, O and Q. The next free letter is filled in for you.",
    ),
    (
        "symbol:Target number",
        "Write the number of the target.",
        "The number of this target of the datum, from 1. A3 is the third target of datum A.",
    ),
    (
        "symbol:Target area",
        "Write the size of the target area.",
        "The size of the area, for example 10 for a circle. Leave it blank for a target that is a point.",
    ),
    (
        "field:view:break.view",
        "Pick the view to break.",
        "The view that is cut. A view with a broken-out section on it must have the section taken off first.",
    ),
    (
        "field:view:break.axis",
        "Choose which way to cut.",
        "Across its width shortens the view along its width. Across its height shortens it along its height.",
    ),
    (
        "field:view:break.from",
        "Where the cut starts.",
        "Millimetres on the sheet from the middle of the view, along the cut. Measure as if the view were not broken.",
    ),
    (
        "field:view:break.to",
        "Where the cut ends.",
        "Millimetres on the sheet from the middle of the view, along the cut. It must be more than where the cut starts, and inside the part.",
    ),
    (
        "field:view:break.gap",
        "Room between the two edges.",
        "The space left on the sheet between the edges after the cut. It must be less than the piece cut out. Blank means 3 mm.",
    ),
    (
        "field:view:break.remove",
        "Take the break off.",
        "Tick it to draw the view whole again. The dimensions on it are put back to their places.",
    ),
    (
        "field:view:crop.view",
        "Pick the view to crop.",
        "The view whose lines are cut to a shape. Anything outside the shape is not drawn.",
    ),
    (
        "field:view:crop.shape",
        "Choose the shape to keep.",
        "A rectangle or a circle round what you want to show. No crop draws the whole view again.",
    ),
    (
        "field:view:crop.box",
        "Corners of the rectangle.",
        "Four numbers: x0, y0, x1 and y1, in millimetres on the sheet from the middle of the view.",
    ),
    (
        "field:view:crop.centre",
        "Middle of the circle.",
        "Two numbers: x and y, in millimetres on the sheet from the middle of the view.",
    ),
    (
        "field:view:crop.radius",
        "Radius of the circle.",
        "The radius in millimetres on the sheet. It must be more than zero.",
    ),
    (
        "field:view:brokenout.parent",
        "Pick the view to cut into.",
        "The view the section goes on. It cannot be broken or cropped. The section is drawn over it.",
    ),
    (
        "field:view:brokenout.shape",
        "Choose the outline.",
        "The closed outline of the cut-away: a rectangle or a circle. The cut is shown inside it.",
    ),
    (
        "field:view:brokenout.box",
        "Corners of the rectangle.",
        "Four numbers: x0, y0, x1 and y1, in millimetres on the sheet from the middle of the view.",
    ),
    (
        "field:view:brokenout.centre",
        "Middle of the circle.",
        "Two numbers: x and y, in millimetres on the sheet from the middle of the view.",
    ),
    (
        "field:view:brokenout.radius",
        "Radius of the circle.",
        "The radius in millimetres on the sheet. It must be more than zero.",
    ),
    (
        "field:view:brokenout.depth",
        "How deep to cut.",
        "The distance in millimetres from the front of the part to the cutting plane. Blank means half way through.",
    ),
    (
        "field:view:brokenout.hatch",
        "Fill what is cut.",
        "Draws hatching on the faces the cut makes, in the pattern of the material.",
    ),
    (
        "field:view:shading.view",
        "Pick the view to shade.",
        "A base, projected or auxiliary view. The faces are painted in grey under the edges.",
    ),
    (
        "field:view:shading.orientation",
        "Turn the view round.",
        "Choose a corner to make it an isometric view. Keep the direction leaves it as it is. Only a base view can be turned.",
    ),
    (
        "field:view:shading.display",
        "Show or hide hidden lines.",
        "Only what is seen removes the hidden lines. Hidden lines dashed draws them dashed over the shading.",
    ),
    (
        "field:view:shading.shaded",
        "Paint the faces in greys.",
        "Tick it to shade the faces. Untick it to take the shading off.",
    ),
    (
        "field:view:hatch.view",
        "Pick the section to hatch.",
        "A section view or a broken-out section. Other views cut nothing, so they have nothing to hatch.",
    ),
    (
        "field:view:hatch.pattern",
        "The hatch pattern.",
        "Lines at 45 degrees is the usual one for metal. From the material goes back to what the part is made of. Keep the pattern leaves it as it is.",
    ),
    (
        "field:view:hatch.angle",
        "Turn the lines to this angle.",
        "Degrees anticlockwise from the horizontal of the paper. A cross-hatch keeps its two runs crossed. Leave it blank to keep the angle.",
    ),
    (
        "field:view:hatch.scale",
        "Spread the lines further apart.",
        "The spacing of the pattern is multiplied by this number, from 0.1 to 20. 2 doubles the gap between the lines. Leave it blank to keep it.",
    ),
    (
        "field:view:hatch.region",
        "Change only one cut piece.",
        "The cut pieces are numbered 1, 2, 3 from the left of the view. With a number only that piece gets the pattern, angle and spacing. Leave it blank to change the whole view.",
    ),
    (
        "field:view:hatch.component",
        "Change only one component of an assembly.",
        "Type the name it has in the assembly, such as housing:1. It gets the pattern, angle and spacing wherever it is cut in this view. Leave it blank to change the whole view.",
    ),
    (
        "field:view:hatch.components",
        "Tell components apart by their hatching.",
        "Each its own way turns or spaces the lines so that components that touch differ, and a component keeps its lines when the drawing is updated. A hatch you chose yourself is left alone.",
    ),
    (
        "field:view:parts.view",
        "Pick the section to change.",
        "A section view or a broken-out section of an assembly. A section of a single part is always cut.",
    ),
    (
        "field:view:parts.fasteners",
        "Cut the bolts and nuts, or draw them whole.",
        "Drawn whole is the usual way: bolts, screws, nuts, washers and pins from the catalogue are not cut when the cut runs along them. A cut straight across one shows it cut and hatched.",
    ),
    (
        "field:view:parts.whole",
        "Name more components to leave whole.",
        "Type the names they have in the assembly with commas between them, such as shaft:1, key:1. The name of a sub-assembly stands for everything in it.",
    ),
    (
        "field:view:parts.cut",
        "Name components to cut after all.",
        "Type the names they have in the assembly with commas between them. They are cut and hatched even if they are bolts or stood in the other list.",
    ),
    (
        "field:view:parts.reset",
        "Start again with empty lists.",
        "Tick it to forget every name given before. The names typed in this window are used after that.",
    ),
    (
        "field:view:hatch.alternate",
        "Hatch neighbouring pieces differently.",
        "Every second cut piece is turned a quarter and every third and fourth drawn closer, so parts that touch can be told apart.",
    ),
    (
        "field:view:hatch.reset",
        "Forget the angle, spacing and pieces.",
        "Tick it to start again from the plain pattern before the rest of the window is applied.",
    ),
    (
        "field:view:edges.view",
        "Pick the view to change.",
        "Any view of the sheet. The choices apply to this view only.",
    ),
    (
        "field:view:edges.hidden",
        "How hidden edges are drawn.",
        "Not drawn leaves them out. Dashed draws them in thin dashes. As the sheet or parent follows the view it comes from.",
    ),
    (
        "field:view:edges.tangent",
        "How tangent edges are drawn.",
        "Tangent edges are where two faces meet smoothly, like the edge of a rounded corner. They can be left out, drawn thin, drawn like seen edges or drawn dashed.",
    ),
    (
        "field:view:edges.threads",
        "Draw the cosmetic threads.",
        "The thin lines and three-quarter circles that show a thread in a hole or on a shaft. Untick it to leave them out of this view.",
    ),
    (
        "field:view:exploded.file",
        "Pick the assembly.",
        "The assembly file that has the exploded view. Type its path or use Browse.",
    ),
    (
        "field:view:exploded.explosion",
        "Name of the exploded view.",
        "The name given to the exploded view in the assembly. The error says which names there are if it is not found.",
    ),
    (
        "field:view:exploded.t",
        "How far apart.",
        "From 0, assembled, to 1, fully pulled apart. Blank means 1.",
    ),
    (
        "field:view:exploded.orientation",
        "Choose the direction to look from.",
        "A corner (isometric) is the usual choice for an exploded view.",
    ),
    (
        "field:view:exploded.scale",
        "Choose the scale.",
        "One is full size and 0.5 is half. Blank fits the view to the sheet.",
    ),
    (
        "field:view:exploded.display",
        "Show or hide hidden lines.",
        "Only what is seen removes the hidden lines. Hidden lines dashed draws them dashed.",
    ),
    (
        "field:view:exploded.shaded",
        "Paint the faces in greys.",
        "Tick it to shade the faces under the edges. Untick it to leave the view as lines only.",
    ),
    (
        "field:view:exploded.balloons",
        "Add the parts list and balloons.",
        "Puts a parts list on the sheet, if there is none, and a numbered balloon on every part. Untick it to leave them out.",
    ),
    (
        "Flat Pattern View",
        "Draw a sheet-metal part flat.",
        "Pick a sheet-metal part file. Its flat blank, the plate before it is bent, is drawn on the sheet seen from above, with its cut-outs. Add a bend table to it with Bend Table.",
    ),
    (
        "Bend Table",
        "List the bends of a flat view in a table.",
        "Pick a flat-pattern view. A table lists each bend: tag, up or down, angle, inside radius, K-factor, bend allowance and length. The tags B1, B2 and the bend lines are drawn on the view.",
    ),
    (
        "Assembly Steps",
        "Put assembly instructions on the sheet.",
        "Pick an assembly and one of its exploded views. Each step gets a picture, last part off first on, with only its own trail. The step's text and note are written under it.",
    ),
    (
        "field:view:flat.file",
        "Choose the sheet-metal part.",
        "A part with a sheet base and its flanges or bends. Other parts have no flat pattern and are refused.",
    ),
    (
        "field:view:flat.scale",
        "Choose the scale.",
        "One is full size and 0.5 is half. Blank picks a standard scale at which the blank fills at most half the frame.",
    ),
    (
        "field:view:flat.display",
        "Show or hide hidden lines.",
        "Only what is seen draws the outline and cut-outs. Hidden lines dashed adds the edges under the plate.",
    ),
    (
        "field:view:bendtable.view",
        "Choose the flat-pattern view.",
        "The view made with Flat Pattern View. A view of the folded part has no bend lines to list.",
    ),
    (
        "field:view:bendtable.tags",
        "Write the tags at the bends.",
        "Writes B1, B2 and so on beside the middle of each bend line, the same tag as the table row.",
    ),
    (
        "field:view:bendtable.bend_lines",
        "Draw the bend lines.",
        "Draws each bend line as a thin chain line across the blank. Taking the table off takes them too.",
    ),
    (
        "field:view:steps.file",
        "Choose the assembly.",
        "The assembly file whose exploded view gives the steps.",
    ),
    (
        "field:view:steps.explosion",
        "Type the name of the exploded view.",
        "The name it has in the assembly panel. A wrong name is refused and the names it has are listed.",
    ),
    (
        "field:view:steps.orientation",
        "Choose the direction to look from.",
        "A corner (isometric) is the usual choice for assembly pictures.",
    ),
    (
        "field:view:steps.scale",
        "Choose the scale.",
        "One is full size. Blank picks the largest standard scale at which every picture fits its cell.",
    ),
    (
        "field:view:steps.columns",
        "Choose how many pictures in a row.",
        "A whole number. Blank makes the grid about square: two for four steps, three for nine.",
    ),
    (
        "field:view:steps.notes",
        "Write the text of each step.",
        "Writes the step number, the parts it fits and its note under each picture. Untick it for pictures only.",
    ),
    (
        "present:Step note",
        "Type a note for this assembly step.",
        "The note goes under the step's picture on a drawing made with Assembly Steps. It is kept in the assembly file.",
    ),
    (
        "present:Save note",
        "Keep the note on the step.",
        "Writes the note into the assembly, where undo can take it back. An empty note takes it off.",
    ),
    (
        "field:view:exploded.trails",
        "Draw the path of every step.",
        "Draws a dashed line for each step of the exploded view, from where the part starts to where the step puts it, with the step number past its end. Untick it to leave the lines off. drawing.set_exploded_trails changes it later.",
    ),
    (
        "Weld Prep",
        "Prepare plate edges for welding.",
        "Cuts a V or bevel groove on the joint edges of a plate. Give the bevel angle, the root face left square at the bottom and the root gap between the plates. The cut-away wedge can be kept as the body that fills the groove.",
    ),
    (
        "Weld Report",
        "List the welds, their volume and mass.",
        "Reads out the welds of this part: how many, the volume of weld metal and its mass in steel. The full list with throat, length and symbol data is in the weld.report command, and the result is shown on the status bar.",
    ),
    (
        "Frame",
        "Put structural profiles on lines.",
        "Puts a member of a standard profile on every straight line of a sketch (flat or 3D) or on straight edges you pick. Choose a hollow section, tube, angle, flat bar, I-beam or channel and its size. Corners are mitred and joints coped.",
    ),
    (
        "Cut List",
        "Count the frame members to cut.",
        "Lists the pieces of the frames in this part: profile, cut length from long point to long point, how many of each and the mass in steel. Pieces that are the same are counted together. The totals are shown on the status bar.",
    ),
    (
        "Boss",
        "Add screw bosses at points.",
        "Adds a round boss with a screw hole at each point or circle of a sketch. Give the outside diameter, hole, height and draft. Gussets are ribs round the boss that support it. The hole can go on down into the part below.",
    ),
    (
        "Rest",
        "Add small standoffs at points.",
        "Adds a small round or square pad at each point or circle of a sketch, to hold a circuit board or another part off the wall. Give the size, the height and the draft angle so the part can leave the mould.",
    ),
    (
        "Snap Hook",
        "Add a cantilever snap hook.",
        "Adds a beam with a hook on its end at each point of a sketch. Give the beam length, thickness and width, the height of the hook and the angle of its lead-in ramp. The strain at the root of the beam is worked out for you.",
    ),
    (
        "Lip",
        "Add a lip along the edge of a face.",
        "Adds a thin wall that follows the outline of a flat face, set in from its edge. It fits into the groove of the other half of a housing. Give the distance from the edge, the width and the height.",
    ),
    (
        "Groove",
        "Cut the groove that takes a lip.",
        "Cuts a groove along the outline of a flat face for the lip of the other half. Give the same distance, width and height as the lip, and the clearance. The groove is wider by the clearance on each side and deeper by the clearance.",
    ),
    (
        "Vent",
        "Cut a grille of slots through a wall.",
        "Cuts a grid of slots through the wall at each point of a sketch. Give the slot length and width, how many side by side and how far apart, and the number of rows. The slots can have round ends and be turned.",
    ),
    (
        "Mould Split",
        "Make the core and cavity of a mould.",
        "Builds a block round the part and cuts it at the parting plane into a cavity half and a core half with the part cut out. Add the shrink of the plastic and a sprue if you need them. Faces without draft are reported.",
    ),
    (
        "Mould Report",
        "Show the draft check of a mould.",
        "Reads out the draft check of the last mould split: how many faces have too little draft or are undercuts, and the worst draft. The full list of faces with their angle and area is in the mould.report command.",
    ),
    (
        "field:weld:fillet.edges",
        "The joint edges to weld.",
        "Select the edges where the two parts meet, then press the button to add them. They can be straight or round, such as the foot of a tube on a plate or where two pipes meet. The weld follows them in the corner. Straight edges that join end to end get mitred corners.",
    ),
    (
        "field:weld:fillet.face1",
        "The first face of the joint.",
        "Select a face of one part and press the button. The bead lies against this face. For a straight edge it must be flat; along a round edge it can be curved too. Every edge must lie on this face or on one of the further faces.",
    ),
    (
        "field:weld:fillet.face2",
        "The second face of the joint.",
        "Select the face of the other part and press the button, for example the outside of a tube. The bead lies against it too, so the weld fills the corner between the two faces. It must be flat for a straight edge.",
    ),
    (
        "field:weld:fillet.more_faces",
        "Other faces for a weld all round.",
        "When the weld goes round a plate, the edges lie on different faces of it. Add those faces here. Each edge uses the face it lies on.",
    ),
    (
        "field:weld:fillet.leg",
        "The size of the weld leg.",
        "The length of each leg of the triangle on its face, in millimetres. At a right angle the volume is the leg squared over two, times the length. The throat is the leg times 0.707.",
    ),
    (
        "field:weld:fillet.length",
        "The length of each weld piece.",
        "Zero welds the whole edge. A length with a pitch makes an intermittent weld of pieces this long. A length shorter than the edge makes one piece from the start of each edge.",
    ),
    (
        "field:weld:fillet.pitch",
        "The distance between piece starts.",
        "Zero is a continuous weld. Otherwise it is the distance from the start of one piece to the start of the next. It cannot be less than the piece length.",
    ),
    (
        "field:weld:fillet.operation",
        "A body of its own, or joined.",
        "A body of its own keeps the weld apart so it can be counted and weighed. Joined makes it part of the plate it touches.",
    ),
    (
        "field:weld:fillet.symbol_side",
        "The side of the symbol.",
        "Kept with the weld for the drawing: the symbol goes on the arrow side of the joint, the other side, or both.",
    ),
    (
        "field:weld:fillet.all_around",
        "Weld all round.",
        "Kept with the weld for the drawing: the symbol gets the circle that says the weld goes all the way round the joint.",
    ),
    (
        "field:weld:fillet.field_weld",
        "Weld in the field.",
        "Kept with the weld for the drawing: the symbol gets the flag that says the weld is made on site, not in the workshop.",
    ),
    (
        "field:weld:fillet.tail",
        "Text for the tail of the symbol.",
        "Kept with the weld for the drawing, for example the process number or a specification. It goes in the tail of the weld symbol.",
    ),
    (
        "field:weld:groove.edges",
        "The plate edges to prepare.",
        "Select the straight edges where the groove is cut, one for each plate. Each edge is where the groove face meets the end face of the plate.",
    ),
    (
        "field:weld:groove.face",
        "The face the groove opens in.",
        "Select the flat face of the plate that the groove is cut into, and press the button. It must be square to the end face.",
    ),
    (
        "field:weld:groove.bevel_angle",
        "The bevel angle in degrees.",
        "Measured from the end face of the plate. 30 on each of two plates makes a V of 60 degrees. It must be between 0 and 80.",
    ),
    (
        "field:weld:groove.root_face",
        "The square face left at the root.",
        "The land at the bottom of the groove that is not bevelled, in millimetres. It must be less than the thickness of the plate.",
    ),
    (
        "field:weld:groove.root_gap",
        "The gap between the plates.",
        "Each prepared edge is set back by half of this, so two plates are the whole gap apart. Zero leaves the end where it was.",
    ),
    (
        "field:weld:groove.bead",
        "Keep the wedge as the weld body.",
        "Keeps the cut-away wedge as a body, which is the weld metal that fills the groove. Its volume is the cut volume.",
    ),
    (
        "field:weld:groove.symbol_side",
        "The side of the symbol.",
        "Kept with the preparation for the drawing: the arrow side of the joint, the other side, or both.",
    ),
    (
        "field:weld:groove.all_around",
        "Weld all round.",
        "Kept with the preparation for the drawing: the symbol gets the circle for a weld all round.",
    ),
    (
        "field:weld:groove.field_weld",
        "Weld in the field.",
        "Kept with the preparation for the drawing: the symbol gets the flag for a weld made on site.",
    ),
    (
        "field:weld:groove.tail",
        "Text for the tail of the symbol.",
        "Kept for the drawing, for example the process number or a specification. It goes in the tail of the weld symbol.",
    ),
    (
        "field:frame.sketch_id",
        "The sketch that has the lines.",
        "Every straight line of the sketch gets a member. It can be a flat sketch or a 3D sketch. Construction lines are left out.",
    ),
    (
        "field:frame.edges",
        "Straight edges to put members on.",
        "Select straight edges of the model, then press the button to add them. They get members too, besides the lines of the sketch.",
    ),
    (
        "field:frame.profile",
        "The kind of profile.",
        "Hollow section, round tube, equal angle, flat bar, I-beam or channel. The sizes come from the tables of the standards.",
    ),
    (
        "field:frame.size_rhs",
        "The size of the profile.",
        "The size as the table writes it. The height of the section stands up (towards Z) unless you turn it with the roll.",
    ),
    (
        "field:frame.size_chs",
        "The size of the profile.",
        "The size as the table writes it. The height of the section stands up (towards Z) unless you turn it with the roll.",
    ),
    (
        "field:frame.size_en10056",
        "The size of the profile.",
        "The size as the table writes it. The height of the section stands up (towards Z) unless you turn it with the roll.",
    ),
    (
        "field:frame.size_en10058",
        "The size of the profile.",
        "The size as the table writes it. The height of the section stands up (towards Z) unless you turn it with the roll.",
    ),
    (
        "field:frame.size_ipe",
        "The size of the profile.",
        "The size as the table writes it. The height of the section stands up (towards Z) unless you turn it with the roll.",
    ),
    (
        "field:frame.size_upn",
        "The size of the profile.",
        "The size as the table writes it. The height of the section stands up (towards Z) unless you turn it with the roll.",
    ),
    (
        "field:frame.ends",
        "How the ends meet.",
        "Mitre corners and cope joints is the usual choice. Square cuts every end square. Mitre does corners only, and cope does joints only.",
    ),
    (
        "field:frame.roll",
        "Turn the members about their axis.",
        "The angle in degrees that every member is turned about its own axis. It changes which way an angle or a channel faces.",
    ),
    (
        "field:frame.member_name",
        "The name of the members.",
        "The members are called this with their number, for example Member 1. Each member is a body of its own.",
    ),
    (
        "field:plastic:boss.sketch_id",
        "The sketch that marks the places.",
        "A boss is made at every point and every circle of the sketch. The sketch plane is the foot of the boss, and it grows along the normal.",
    ),
    (
        "field:plastic:boss.outer_diameter",
        "The outside diameter at the foot.",
        "In millimetres. With draft the boss gets narrower going up, so this is the widest part.",
    ),
    (
        "field:plastic:boss.hole_diameter",
        "The diameter of the screw hole.",
        "In millimetres at the top. Zero makes a solid boss. It must be smaller than the outside diameter.",
    ),
    (
        "field:plastic:boss.height",
        "The height of the boss.",
        "In millimetres from the sketch plane to the top of the boss.",
    ),
    (
        "field:plastic:boss.hole_depth",
        "How deep the hole goes.",
        "Zero is the height of the boss. A bigger number carries the hole on down into the part under the boss.",
    ),
    (
        "field:plastic:boss.draft",
        "The draft angle in degrees.",
        "The walls lean in going up, and the hole narrows going down, so the part leaves the mould. Up to 10 degrees.",
    ),
    (
        "field:plastic:boss.gussets",
        "The number of gussets.",
        "Ribs round the boss that carry it, evenly spread, from 0 to 12.",
    ),
    (
        "field:plastic:boss.gusset_thickness",
        "The thickness of a gusset.",
        "In millimetres. Plastic ribs are usually about half the wall they stand on.",
    ),
    (
        "field:plastic:boss.gusset_height",
        "The height of a gusset.",
        "In millimetres at the boss wall. Zero is the height of the boss. It cannot be taller than the boss.",
    ),
    (
        "field:plastic:boss.gusset_length",
        "How far a gusset reaches out.",
        "In millimetres from the boss wall at the foot. Zero is the height of the gusset.",
    ),
    (
        "field:plastic:boss.angle",
        "Turn about the sketch normal.",
        "Turns the boss and its gussets by this angle in degrees.",
    ),
    (
        "field:plastic:boss.flip",
        "Grow against the sketch normal.",
        "Makes the boss grow the other way from the sketch plane.",
    ),
    (
        "field:plastic:rest.sketch_id",
        "The sketch that marks the places.",
        "A rest is made at every point and every circle of the sketch. The sketch plane is its foot.",
    ),
    (
        "field:plastic:rest.shape",
        "Round or square.",
        "A round rest is a cylinder or cone. A square one is a block or a pyramid with a flat top.",
    ),
    (
        "field:plastic:rest.size",
        "The diameter or the side.",
        "In millimetres at the foot of the rest. With draft the rest gets smaller going up, so this is its widest size.",
    ),
    (
        "field:plastic:rest.height",
        "The height of the rest.",
        "In millimetres from the sketch plane to the flat top, which is where the other part sits.",
    ),
    (
        "field:plastic:rest.draft",
        "The draft angle in degrees.",
        "The sides lean in going up, so the part leaves the mould. Up to 10 degrees. Zero keeps the sides straight.",
    ),
    (
        "field:plastic:rest.angle",
        "Turn about the sketch normal.",
        "Turns a square rest by this angle in degrees about the normal of the sketch. A round rest does not change.",
    ),
    (
        "field:plastic:rest.flip",
        "Grow against the sketch normal.",
        "Makes the rest grow the other way from the sketch plane.",
    ),
    (
        "field:plastic:snap_hook.sketch_id",
        "The sketch that marks the places.",
        "A snap hook is made at every point of the sketch. The sketch plane is the foot of its beam.",
    ),
    (
        "field:plastic:snap_hook.length",
        "The length of the beam.",
        "In millimetres from the foot to the tip. A longer beam bends further without breaking.",
    ),
    (
        "field:plastic:snap_hook.thickness",
        "The thickness of the beam.",
        "In millimetres, the way the beam bends. A thinner beam is easier to bend.",
    ),
    (
        "field:plastic:snap_hook.width",
        "The width of the beam.",
        "In millimetres across the beam, at right angles to the way it bends. A wider hook holds more.",
    ),
    (
        "field:plastic:snap_hook.hook_height",
        "How far the hook stands out.",
        "In millimetres. The beam must bend back by this much to let the other part pass.",
    ),
    (
        "field:plastic:snap_hook.hook_angle",
        "The lead-in angle of the ramp.",
        "In degrees from the beam axis. A small angle makes a long gentle ramp. The ramp must be shorter than the beam.",
    ),
    (
        "field:plastic:snap_hook.angle",
        "Turn about the sketch normal.",
        "Turns the hook by this angle in degrees. Zero has the hook pointing along the sketch X axis.",
    ),
    (
        "field:plastic:snap_hook.flip",
        "Grow against the sketch normal.",
        "Makes the hook grow the other way from the sketch plane.",
    ),
    (
        "field:plastic:lip.face",
        "The face the lip follows.",
        "Select the flat face and press the button. The lip follows the outer outline of this face and grows out of it.",
    ),
    (
        "field:plastic:lip.inset",
        "The distance from the edge.",
        "In millimetres from the edge of the face to the outside of the lip.",
    ),
    (
        "field:plastic:lip.width",
        "The width of the lip.",
        "In millimetres across the wall of the lip. The lip must fit inside the face with the distance from the edge.",
    ),
    (
        "field:plastic:lip.height",
        "The height of the lip.",
        "In millimetres out of the face. The groove of the other half is a little deeper than this.",
    ),
    (
        "field:plastic:groove.face",
        "The face the groove follows.",
        "Select the flat face and press the button. The groove follows the outer outline of this face and goes into it.",
    ),
    (
        "field:plastic:groove.inset",
        "The distance from the edge.",
        "In millimetres from the edge of the face to the outside of the lip it takes. The groove starts the clearance nearer the edge.",
    ),
    (
        "field:plastic:groove.width",
        "The width of the lip it takes.",
        "In millimetres. The groove is wider by the clearance on each side.",
    ),
    (
        "field:plastic:groove.height",
        "The height of the lip it takes.",
        "In millimetres. The groove is deeper by the clearance.",
    ),
    (
        "field:plastic:groove.clearance",
        "The clearance round the lip.",
        "In millimetres on each side and at the bottom, so the lip goes in without force.",
    ),
    (
        "field:plastic:vent.sketch_id",
        "The sketch that marks the places.",
        "A grille is made at every point of the sketch, centred on it. The slots are cut into the material from the sketch plane.",
    ),
    (
        "field:plastic:vent.slot_length",
        "The length of a slot.",
        "In millimetres, overall, including the round ends. A slot with round ends cannot be shorter than it is wide.",
    ),
    (
        "field:plastic:vent.slot_width",
        "The width of a slot.",
        "In millimetres across the slot. The open area of the grille is the area of a slot times the number of slots.",
    ),
    (
        "field:plastic:vent.count",
        "Slots side by side.",
        "The number of slots in a row, standing side by side across their width.",
    ),
    (
        "field:plastic:vent.pitch",
        "The distance between slots.",
        "In millimetres from the middle of one slot to the middle of the next. It must be more than the slot width.",
    ),
    (
        "field:plastic:vent.rows",
        "The number of rows.",
        "Rows follow each other along the length of the slots.",
    ),
    (
        "field:plastic:vent.row_pitch",
        "The distance between rows.",
        "In millimetres from the middle of one row to the next. It must be more than the slot length.",
    ),
    (
        "field:plastic:vent.round_ends",
        "Slots with round ends.",
        "On gives slots with half-round ends, which are easier on the tool. Off gives slots with square ends.",
    ),
    (
        "field:plastic:vent.depth",
        "How deep the slots cut.",
        "In millimetres from the sketch plane into the material. Zero cuts right through the wall.",
    ),
    (
        "field:plastic:vent.angle",
        "Turn about the sketch normal.",
        "Turns the whole grille by this angle in degrees about the normal of the sketch, round its middle.",
    ),
    (
        "field:plastic:vent.flip",
        "Cut the other way.",
        "Cuts to the other side of the sketch plane. The grille normally cuts into the material it finds.",
    ),
    (
        "field:mould_split.plane",
        "The parting plane.",
        "The plane where the two halves of the mould meet. The side its normal points to is the cavity half, pulled along the normal. The other side is the core.",
    ),
    (
        "field:mould_split.offset",
        "Move the plane along its normal.",
        "In millimetres. Put the plane at the widest part of the part.",
    ),
    (
        "field:mould_split.body_name",
        "The body to make a mould for.",
        "Leave it empty to use the first body of the part. Choose a name when the part has several bodies.",
    ),
    (
        "field:mould_split.margin",
        "The wall round the part.",
        "In millimetres: how much bigger than the part the mould block is on every side.",
    ),
    (
        "field:mould_split.shrink",
        "The shrink of the plastic.",
        "A fraction: 0.005 is half a percent. The impression is made this much larger than the part.",
    ),
    (
        "field:mould_split.min_draft",
        "The least draft that is enough.",
        "In degrees. A face with less draft than this is reported as low draft, and one that faces against its pull is an undercut.",
    ),
    (
        "field:mould_split.sprue_diameter",
        "The diameter of the sprue.",
        "In millimetres. The sprue is a round channel cut from the top of the cavity half down to the parting plane. Zero makes none.",
    ),
    (
        "field:mould_split.sprue_at",
        "Where the sprue stands.",
        "Three numbers x, y and z in millimetres. Leave them empty to put it above the middle of the part.",
    ),
    (
        "field:mould_split.keep_part",
        "Keep the part.",
        "Keeps the part body beside the two halves. Off removes it, which leaves the two tools.",
    ),
    (
        "field:loft.rails",
        "Guide the loft with rail curves.",
        "The sketches only: the skin is blended between them. One rail: the skin follows a curve that touches every sketch, from the first to the last. Two rails: it follows both, and the section grows or shrinks to reach the second.",
    ),
    (
        "field:loft.rail1",
        "The rail the loft follows.",
        "Pick a sketch or a 3D sketch with one curve. It must touch the outline of every sketch of the loft and run from the first to the last one.",
    ),
    (
        "field:loft.rail2",
        "The second rail.",
        "Pick a second curve that touches every sketch too, on the other side. The sections turn and stretch so they keep touching it.",
    ),
    (
        "field:loft.continuity",
        "How smooth the skin is.",
        "Used when Smooth out the skin is ticked. Curvature continuous is the smoothest and the usual choice. Tangent continuous lets the bending change at the sketches. Joined only lets the skin kink there.",
    ),
    (
        "field:loft.smoothing",
        "Lets the skin bend evenly between the sketches.",
        "Off: the skin passes exactly through every sketch and may crease where they change shape fast. On: it is made as one even surface, as smooth as the Smoothness choice that then shows, and may pass a little off the middle sketches. Use it when the loft ripples or creases at the middle sketches.",
    ),
    (
        "field:loft.start",
        "How the skin leaves the first sketch.",
        "Free: the blend takes it where it goes. Square to the sketch: the skin leaves the first sketch straight out of it, so the loft starts like a straight extrusion and then bends. Along a direction: the skin leaves the sketch running the way you choose below. Not for a straight loft or one along rails.",
    ),
    (
        "field:loft.start_direction",
        "The way the skin runs at the first sketch.",
        "An axis of the part. It may not lie in the plane of the sketch, as the skin could not leave the sketch then. The loft turns it to point towards the next sketch.",
    ),
    (
        "field:loft.start_weight",
        "How strongly the start direction pulls.",
        "1 is the usual pull. A bigger number (up to 4) keeps the skin running in the start direction for longer before it bends towards the next sketch; a smaller one bends it sooner.",
    ),
    (
        "field:loft.end",
        "How the skin reaches the last sketch.",
        "Free: the blend takes it where it goes. Square to the sketch: the skin arrives straight into the last sketch. Along a direction: it arrives running the way you choose below. Not for a straight loft or one along rails.",
    ),
    (
        "field:loft.end_direction",
        "The way the skin runs at the last sketch.",
        "An axis of the part. It may not lie in the plane of the sketch. The loft turns it to point from the sketch before towards the last one.",
    ),
    (
        "field:loft.end_weight",
        "How strongly the end direction pulls.",
        "1 is the usual pull. A bigger number (up to 4) has the skin run in the end direction for longer before it reaches the last sketch.",
    ),
    (
        "field:mould_split.parting",
        "Where the mould is split.",
        "A plane splits it flat. A surface uses a surface body or a face of the model, grown to cover the block. A line drawn in a sketch gives a stepped or curved split. The mould still opens along the normal of the plane.",
    ),
    (
        "field:mould_split.surface_body",
        "The surface body to split at.",
        "Pick a surface body, for example one made in the Surface tab. Its faces split the block. It must cover the whole block seen along the pull, and every line along the pull must cross it once.",
    ),
    (
        "field:mould_split.parting_face",
        "A face to split at.",
        "Select one face of the model and press the button. It is grown past its edges until it covers the block, then splits it. Use this or a surface body.",
    ),
    (
        "field:mould_split.parting_sketch",
        "The sketch with the split line.",
        "Draw an open line across the part in a sketch whose plane holds the pull, such as XZ for a mould that opens along Z. Steps and arcs are fine. Its ends are carried on straight, and the line is pulled across the block.",
    ),
    (
        "field:mould_split.runner",
        "Cut a runner from the sprue to the part.",
        "Tick it to cut a channel along a path in a sketch, from the sprue to the gate at the part. The plastic flows along it into the cavity. The fields for its path and section come up below.",
    ),
    (
        "field:mould_split.runner_sketch",
        "The path of the runner.",
        "Pick a sketch with the path the plastic takes from the sprue to the gate at the part, drawn on the parting face. A channel is cut along it in the halves of the mould, never in the part.",
    ),
    (
        "field:mould_split.runner_shape",
        "The shape of the runner.",
        "Round is a full circle centred on the path, so on a flat split half of it is in each half. Trapezoid is wide at the path and narrower at the bottom, cut into one half only.",
    ),
    (
        "field:mould_split.runner_size",
        "The width of the runner.",
        "The diameter of a round runner, or the width of a trapezoid runner at the parting face, in millimetres.",
    ),
    (
        "field:mould_split.runner_depth",
        "How deep the runner is.",
        "The depth of a trapezoid runner below the parting face, in millimetres. The walls must not meet before the bottom.",
    ),
    (
        "field:mould_split.runner_angle",
        "How much the runner walls lean.",
        "How far each wall of a trapezoid runner leans in from the pull direction, in degrees. Ten is common: the plastic comes out easily.",
    ),
    (
        "field:mould_split.runner_side",
        "The half the runner is cut in.",
        "A trapezoid runner is cut into one half: the core or the cavity. A round runner is always cut into both.",
    ),
    (
        "field:mould_split.runner_branches",
        "Split the runner into branches.",
        "Tick the sketches whose paths are the branches. Each one must start on the main runner or on an earlier branch, and end at a gate. A channel is cut along every path. Without branches the runner ends at one gate.",
    ),
    (
        "field:mould_split.branch_size",
        "The width of the branches.",
        "The diameter of a round branch, or the width of a trapezoid branch at the parting face, in millimetres. Leave it empty to use the size of the main runner. Branches are usually a little smaller than the runner they leave.",
    ),
    (
        "field:mould_split.gate_style",
        "The kind of gate at the cavity.",
        "A gate is the small cut where the plastic enters the part. Edge is a flat slot along the parting face, pin a round hole along the pull, submarine a round tunnel that leans from the parting face. One gate is cut at each branch end.",
    ),
    (
        "field:mould_split.gate_width",
        "How wide the gate is.",
        "The width of an edge gate across the way it points, or the diameter of a pin or submarine gate, in millimetres. Gates are small: often 1 to 3 millimetres, so the plastic freezes there and the part can be broken off.",
    ),
    (
        "field:mould_split.gate_depth",
        "How thick the edge gate is.",
        "The thickness of an edge gate, measured from the parting face into the half it is cut in, in millimetres. It is usually thin: about half the wall thickness of the part, or less.",
    ),
    (
        "field:mould_split.gate_length",
        "How long the gate is; 0 runs it to the part.",
        "How far the gate reaches from the end of the runner, in millimetres, along its axis. Leave 0 and each gate runs until its whole end reaches the part, so it just breaks into the cavity; the report gives the length used. A number above 0 is used as it is.",
    ),
    (
        "field:mould_split.gate_angle",
        "How far the tunnel leans.",
        "The angle between a submarine gate and the parting face, in degrees, above 0 and below 90. The tunnel starts at the end of the runner and leans into the half it is cut in. Thirty to forty-five degrees is common.",
    ),
    (
        "field:mould_split.gate_side",
        "The half the gate is cut in.",
        "The gate is cut from the parting face into the cavity or into the core. Pick the half that is not holding the runner, so the two cuts do not run into each other.",
    ),
    (
        "field:mould_split.cooling_diameter",
        "The diameter of cooling channels.",
        "Water flows in drilled channels to cool the mould. Give their diameter in millimetres, often 6 to 12. Zero makes none. The channels are drilled straight through the block, in both halves unless you choose one.",
    ),
    (
        "field:mould_split.cooling_count",
        "How many channels in each half.",
        "The number of cooling channels in each half, spread evenly over the width of the part. They must fit side by side with a wall of at least one diameter between them. A channel in the way of the sprue, the runner or a gate moves aside to keep one diameter of steel, and the report lists it.",
    ),
    (
        "field:mould_split.cooling_offset",
        "How far the channels are from the cavity.",
        "The distance from the wall of a channel to the highest or lowest point of the cavity, along the pull, in millimetres. Closer cools faster but makes the steel wall thinner. The channel must fit inside the block. The report warns when a channel is closer to the cavity than one channel diameter.",
    ),
    (
        "field:mould_split.cooling_axis",
        "The direction the channels are drilled.",
        "The world axis the channels run along. The first axis across the pull is the default. Channels run right through the block, so they can be connected to the water supply at both faces.",
    ),
    (
        "field:mould_split.cooling_sides",
        "Which halves get channels.",
        "Both halves, or only the cavity or only the core. Channels in the core are often harder to place because of ejector pins, so you may want the cavity only.",
    ),
    (
        "field:mould_split.cooling_link",
        "Join the channels in a serpentine.",
        "Tick it to link neighbouring channels with a cross drill at alternate ends, so the water makes one long path. Only the first and last channel stay open to the faces. Each link sits one and a half diameters from the face.",
    ),
    // ---- machining a part (docs/CAM.md)
    (
        "Machining",
        "Machine this part on a milling machine.",
        "Opens the Machining window: the setup, the tools and the operations in the order they are cut, with the time each takes. The arrow under the button holds the dialogs for each kind of cut, the simulation and the G-code.",
    ),
    (
        "Machining menu",
        "More machining tools.",
        "Shows the machining dialogs: the setup, the tool library, facing, pocket, adaptive clearing, contour, drilling, trace, parallel and waterline finishing, trochoidal slots, the simulation and the post processor that writes G-code.",
    ),
    (
        "Machine Setup",
        "Set the stock, the zero and safe heights.",
        "Says where the zero of the machine is (G54 to G59), how much stock is round the part, how high the tool rises between cuts and what the part is made of, which sets the speeds.",
    ),
    (
        "Tool Library",
        "Pick or describe the cutting tools.",
        "Puts a tool in the part's tool table: one from the library or a new one with its kind, diameter, flutes and lengths. Save to library keeps a new tool for other parts.",
    ),
    (
        "Facing",
        "Mill the top of the stock flat.",
        "Cuts the top of the stock down to the top of the part in rows across it, so the part starts from a clean, flat face. Give a depth to go deeper.",
    ),
    (
        "Pocket",
        "Clear the inside of a closed sketch.",
        "Removes all the material inside the closed loops of a sketch, in rings from the middle out, keeping the tool's radius from the walls. Loops inside the outline stay standing as islands.",
    ),
    (
        "Adaptive Clearing",
        "Clear a pocket with an even load on the tool.",
        "Clears the inside of a closed sketch along a spiral path that keeps the sideways cut at or below the most engagement you set, so the tool is never buried in the full width. It takes deeper cuts than a pocket and wears the tool less. Check the path in a simulator.",
    ),
    (
        "Contour",
        "Cut round the outline of a sketch.",
        "Runs the tool round each closed loop of a sketch, outside or inside it, offset by the tool's radius. Tabs can keep the part joined to the stock until the end.",
    ),
    (
        "Drilling",
        "Drill a hole at each circle of a sketch.",
        "Drills straight down at the centre of every circle and point of a sketch, in one stroke or in pecks that pull back to clear the chips.",
    ),
    (
        "Trace",
        "Follow the lines of a sketch.",
        "Runs the centre of the tool exactly along the curves of a sketch, open or closed, with no offset: for engraving, grooves and slots as wide as the tool.",
    ),
    (
        "Parallel Finish",
        "Finish the top of the part in rows.",
        "Runs a ball or flat end mill in parallel rows over the top surface of the part, following its shape so it never cuts into it. Only what is seen from above is followed.",
    ),
    (
        "Waterline Finish",
        "Finish steep walls in level rings.",
        "Runs a ball or flat end mill round the whole part at one height after another, just touching it, so steep walls are finished evenly. Give a stepdown, or for a ball end mill the scallop height you want. Flat faces are better done with Parallel Finish.",
    ),
    (
        "Trochoidal Slot",
        "Cut a wide slot in small loops.",
        "Cuts a slot wider than the tool along the lines of a sketch in small overlapping loops, so only a set part of the tool's edge is ever in the material and it never cuts the full width. Easier on the tool and the machine in hard material.",
    ),
    (
        "Simulate",
        "Cut the stock on screen and check it.",
        "Runs the program over a block of stock made of small columns and shows what is left. It reports the volume removed, the time, and any place where the tool cuts the part or the holder hits.",
    ),
    (
        "Post Process",
        "Write the G-code for your machine.",
        "Turns the operations into G-code for the controller you pick, with the units, line numbers and comments you want, and saves it as a file. Check it in a simulator before running it.",
    ),
    (
        "field:mill.sketch",
        "The sketch the shape comes from.",
        "Pick a sketch of this part. Closed loops are cut, loops inside an outline are islands, and the centres of circles are where holes go. It must lie flat under the tool. Or use Faces below instead.",
    ),
    (
        "field:mill.faces",
        "Faces of the part as the shape.",
        "Select flat faces in the 3D view and press Add selected faces: their outlines are used as a sketch would be, holes as islands. Faces at several heights are cut one height after the other, and faces that touch are one region. A tilted face needs the work zero turned to it in Machine Setup.",
    ),
    (
        "field:mill.down_to_face",
        "Cut from the stock top down to the faces.",
        "Pick the floor of a pocket and it is cut out by itself: each face is cut down to from the top of the stock above it, so the start height and the depth are not used. A face at the top of the stock has nothing above it to cut.",
    ),
    (
        "mill:Clear faces",
        "Forget the picked faces.",
        "Takes the faces away from this operation, so that a sketch or other faces can be given. Nothing in the part changes.",
    ),
    (
        "field:mill.tool",
        "The tool that makes this cut.",
        "Pick a tool of the part's tool table by its number. Add tools with Tool Library. The tool's size sets how far the path keeps from the walls.",
    ),
    (
        "field:mill.depth",
        "How deep the cut goes.",
        "In millimetres below the top of the cut, which is the plane of the sketch. For facing, leave it empty to cut down to the top of the part.",
    ),
    (
        "field:mill.top",
        "The height where the cut starts.",
        "In millimetres in the work coordinates. New operations start at the top of the part, so a sketch on the base plane still cuts the top. Empty uses the plane of the sketch, and the depth is then measured from there.",
    ),
    (
        "field:mill.stepdown",
        "The most cut in one pass down.",
        "In millimetres. A deep cut is made in levels no thicker than this, the last one at the full depth. Zero cuts the whole depth in one pass.",
    ),
    (
        "field:mill.stepover",
        "The step sideways between passes.",
        "In millimetres. Smaller steps leave a finer floor but take longer. Zero uses 40 percent of the tool for a pocket and 70 percent for facing. In an adaptive clearing it is the most the tool may take sideways.",
    ),
    (
        "field:mill.leave",
        "Material left on the walls.",
        "In millimetres. The rough passes stop this far from the walls, so a finishing pass can take the last thin layer and leave a clean wall.",
    ),
    (
        "field:mill.finish",
        "A last pass along the wall.",
        "When material is left on the walls, a final pass at the wall takes it off. Turn it off to leave the walls for another operation.",
    ),
    (
        "field:mill.lead_in",
        "The arc the tool comes in on.",
        "In millimetres: the radius of a quarter arc that brings the tool onto the wall and takes it off again, so it leaves no mark. Zero comes straight down.",
    ),
    (
        "field:mill.direction",
        "Climb or conventional milling.",
        "Climb milling keeps the material on the right of the tool and gives a better finish on most machines. Conventional goes the other way round, for old machines with play.",
    ),
    (
        "field:mill.side",
        "Cut outside or inside the loop.",
        "Outside keeps the inside of the loop, like cutting out a part. Inside keeps the outside, like cutting a hole. The tool's radius is added on the side that is cut.",
    ),
    (
        "field:mill.tabs",
        "Bridges that hold the part.",
        "The number of small bridges left standing round each loop, so a part cut out of a sheet does not come loose. Zero leaves none.",
    ),
    (
        "field:mill.tab_width",
        "How wide each bridge is.",
        "In millimetres, measured along the edge of the part. The tool rises over the bridge for this width plus its own diameter.",
    ),
    (
        "field:mill.tab_height",
        "How tall each bridge is.",
        "In millimetres above the bottom of the cut. Passes deeper than the top of a bridge rise over it, higher passes run through as usual.",
    ),
    (
        "field:mill.cycle",
        "One stroke or in pecks.",
        "Drill goes down in one stroke (G81). Peck goes down a little at a time and pulls back between pecks to clear the chips (G83), for deep holes.",
    ),
    (
        "field:mill.peck",
        "How deep each peck goes.",
        "In millimetres, counted from the safe height above the hole. Zero uses the diameter of the tool.",
    ),
    (
        "field:mill.resolution",
        "The step along each row.",
        "In millimetres. The tool's height is worked out this often along each row; smaller steps follow curves more closely but give a longer program.",
    ),
    (
        "field:mill.entry",
        "How the tool gets down into the material.",
        "Plunge goes straight down and needs a tool that cuts at its centre. Helix goes down round a small circle and Ramp along the first pass of a pocket or the end of a contour or trace, both at the entry angle. A helix that does not fit becomes a ramp, and you are told.",
    ),
    (
        "field:mill.entry_angle",
        "How steeply the tool goes down.",
        "In degrees from flat, more than 0 and at most 45. A helix or ramp goes down this steeply, starting half a millimetre above the material. Two to five degrees is common; smaller is gentler but takes longer.",
    ),
    (
        "field:mill.helix_diameter",
        "How wide the helix is.",
        "In millimetres: the circle the middle of the tool follows going down. At most the tool's diameter, so no core is left standing. Zero uses half the tool. It must fit beside the walls with the tool's radius to spare.",
    ),
    (
        "field:mill.scallop",
        "The ridge left between rings.",
        "In millimetres: the highest ridge you accept between two rings of a ball end mill on an upright wall. With a stepdown of zero it sets the stepdown. Flatter faces get taller ridges, and you are told from which angle.",
    ),
    (
        "field:mill.slot_width",
        "How wide the slot is.",
        "In millimetres, at least a little wider than the tool and at most twice as wide. The middle of the slot follows the lines of the sketch, and the loops reach exactly to its walls.",
    ),
    (
        "field:mill.turn_radius",
        "How tight the path may turn.",
        "In millimetres, for an adaptive clearing: the smallest radius of the curves the path makes, which sets how smoothly it turns at corners. Zero uses half the tool. A bigger radius is gentler on the machine but leaves more for the finishing pass.",
    ),
    (
        "field:mill.engagement",
        "How much of the tool may cut at once.",
        "In degrees: the most of the tool's edge that may be in the material at any moment. 180 would be a full-width cut. Smaller angles take smaller steps and are easier on the tool but slower; 60 to 90 is common.",
    ),
    (
        "field:mill_sheet.dialect",
        "The controller the program is for.",
        "Pick the kind of machine controller. They differ in small ways: how the program starts and ends, comments, tool changes. Generic suits most controllers that read standard G-code.",
    ),
    (
        "field:mill_sheet.units",
        "Millimetres or inches.",
        "The units the numbers in the program are written in. Millimetres writes G21, inches writes G20; the cuts are the same.",
    ),
    (
        "field:mill_sheet.material",
        "What the sheet is made of.",
        "Sets the spindle speed and the feed from the cutter's size and starting values for this material. They are starting values only: check them against your cutter's data.",
    ),
    (
        "field:mill_sheet.stepdown",
        "The most cut in one pass down.",
        "In millimetres. Each cut goes round again at each level until it is through. Zero cuts through the whole sheet in one pass.",
    ),
    (
        "field:mill_sheet.breakthrough",
        "How far below the sheet the cut goes.",
        "In millimetres. Each cut goes this far below the bottom of the sheet, into the board under it, so the parts come free cleanly.",
    ),
    (
        "field:mill_sheet.entry_angle",
        "How steeply a cutter that cannot plunge goes down.",
        "In degrees from flat. A cutter set as not able to plunge goes down along the cut at this angle. A cutter that can plunge goes straight down at the start of each cut.",
    ),
    (
        "field:mill_sheet.tabs",
        "Tabs that keep each part in the sheet.",
        "How many holding tabs are left on the outline of each part; 0 leaves none, and the part comes loose when its outline is finished. Holes get no tabs. The tabs are spread evenly round the outline; a small part gets fewer if they do not fit.",
    ),
    (
        "field:mill_sheet.tab_width",
        "How long each tab is along the outline.",
        "In millimetres, along the edge of the part. Only used when the number of tabs is above 0. A tab is never longer than half of what the outline allows for all tabs, so a small part gets fewer tabs, not shorter ones.",
    ),
    (
        "field:mill_sheet.tab_height",
        "How much of the sheet a tab keeps.",
        "In millimetres, measured up from the bottom of the sheet. Over a tab the cutter stays this far above the bottom, so a thin web holds the part. It must be less than the thickness of the sheet. Only used when tabs are asked for.",
    ),
    (
        "field:mill_sheet.line_numbers",
        "Number every line of the program.",
        "Puts N10, N20 and so on in front of each line. Some controllers need them; most do not.",
    ),
    (
        "field:mill_sheet.path",
        "The file the program is written to.",
        "A name without a folder is put beside the sheet's file. The full place is shown below. Files end in .nc unless you give another ending.",
    ),
    (
        "field:mill_sheet.overwrite",
        "Write over a file already there.",
        "When ticked, a file of the same name is replaced. When not, you are told it is there and nothing is written.",
    ),
    (
        "field:mill_setup.wcs",
        "The work offset the program uses.",
        "G54 to G59: which of the machine's stored zero points the program runs from. Set that zero on the machine at the place the work zero below describes.",
    ),
    (
        "field:mill_setup.origin",
        "Where zero is on the part.",
        "The corner or middle of the top of the stock, a plane of the part, or the plane of a sketch. The tool's X, Y and Z are measured from here.",
    ),
    (
        "field:mill_setup.stock_side",
        "Stock beyond the part at the sides.",
        "In millimetres, on every side of the part. The block of stock is the part's size plus this much all round.",
    ),
    (
        "field:mill_setup.stock_top",
        "Stock above the top of the part.",
        "In millimetres. Facing takes this layer off. Zero means the stock starts at the top of the part.",
    ),
    (
        "field:mill_setup.stock_bottom",
        "Stock below the part.",
        "In millimetres. Material under the part that the cuts do not reach, for example what is held in the vice.",
    ),
    (
        "field:mill_setup.clearance",
        "Height for moves between cuts.",
        "In millimetres above the top of the stock. The tool moves at full speed at this height between operations and before a tool change.",
    ),
    (
        "field:mill_setup.retract",
        "Height between passes.",
        "In millimetres above the top of the cut. The tool rises this far between passes of one operation before it moves across.",
    ),
    (
        "field:mill_setup.rapid_rate",
        "How fast rapid moves go.",
        "In millimetres per minute. Only used to work out how long the program takes: the machine moves at its own rapid speed.",
    ),
    (
        "field:mill_setup.material",
        "What the part is made of.",
        "Picks the cutting speed and the feed per tooth of every tool, which set the spindle speed and the feed of each cut.",
    ),
    (
        "field:mill_tool.source",
        "A library tool or a new one.",
        "From the library copies a known tool into the part. A new tool lets you give its kind and sizes yourself.",
    ),
    (
        "field:mill_tool.from_library",
        "The tool to copy.",
        "Pick a tool from the library: the starter tools and the ones you have saved. Its sizes and cutting data come with it.",
    ),
    (
        "field:mill_tool.number",
        "The tool's number in the machine.",
        "The pocket of the tool changer, written as T1, T2 and so on. A tool already at that number is replaced.",
    ),
    (
        "field:mill_tool.name",
        "The name of the tool.",
        "A name you will recognise, such as 6 mm flat end mill. The library finds saved tools by this name.",
    ),
    (
        "field:mill_tool.kind",
        "Flat, ball, drill or chamfer.",
        "The shape of the tool's end: flat end mill, ball end mill, drill or chamfer mill. The simulation cuts with this shape.",
    ),
    (
        "field:mill_tool.diameter",
        "How wide the tool is.",
        "In millimetres. Cuts keep half of this from the walls, and the spindle speed comes from it.",
    ),
    (
        "field:mill_tool.flutes",
        "How many cutting edges it has.",
        "The number of flutes. The feed is the spindle speed times the flutes times the feed per tooth.",
    ),
    (
        "field:mill_tool.flute_length",
        "How long the cutting part is.",
        "In millimetres. A cut deeper than this below the top of the stock gives a warning.",
    ),
    (
        "field:mill_tool.stickout",
        "How far it stands out of the holder.",
        "In millimetres from the tip to the holder. The simulation reports where the holder would hit the stock.",
    ),
    (
        "field:mill_tool.holder_diameter",
        "How wide the holder is.",
        "In millimetres. The simulation checks that the holder does not run into the stock when the tool goes deep.",
    ),
    (
        "field:mill_post.dialect",
        "The controller the code is for.",
        "Generic RS-274, GRBL, Mach3, LinuxCNC or Marlin. They differ in drilling cycles, tool changes, comments and how the program ends.",
    ),
    (
        "field:mill_post.units",
        "Millimetres or inches.",
        "Millimetres write G21 and inches G20, with every number in that unit. The machine must expect the same.",
    ),
    (
        "field:mill_post.line_numbers",
        "Number the lines N10, N20.",
        "Puts a line number in front of every line. Some controllers need them; most do not.",
    ),
    (
        "field:mill_post.comments",
        "Notes in the code.",
        "Writes the operation names, the tools and the time as comments in brackets, or after a semicolon for Marlin.",
    ),
    (
        "field:mill_post.arcs",
        "Arcs as G2 and G3.",
        "Writes arcs as G2 or G3 with the centre given by I and J. Turn it off to write them as short lines for a controller without arcs.",
    ),
    (
        "field:mill_post.path",
        "The file to write.",
        "The name of the G-code file in the project folder. The ending .nc is added when the name has none.",
    ),
    (
        "field:mill_post.overwrite",
        "Replace a file of that name.",
        "Allows the file to replace one that is already there. Without it, a file that exists is not touched.",
    ),
    (
        "field:mill_sim.cell",
        "The size of a column of stock.",
        "In millimetres. The stock is made of square columns this wide; smaller ones are more exact but slower. The default is a quarter of a millimetre.",
    ),
    (
        "mill:Edit",
        "Change this operation.",
        "Opens the operation's dialog with its fields filled in. OK keeps the changes and the toolpath is planned again.",
    ),
    (
        "mill:Leave out",
        "Skip this operation.",
        "Keeps the operation but leaves it out of the toolpath, the simulation and the G-code until you tick it again.",
    ),
    (
        "mill:Remove",
        "Delete this operation.",
        "Takes the operation out of the part. Undo brings it back.",
    ),
    (
        "mill:Show the toolpath",
        "Draw the toolpath in the view.",
        "Draws where the tool goes in the 3D view: rapid moves as dashed red lines and cutting moves in blue.",
    ),
    (
        "mill:Run",
        "Run the simulation.",
        "Cuts the stock with the whole program and shows the result from above, with any gouges marked in red.",
    ),
    (
        "mill:Save to library",
        "Keep this tool for other parts.",
        "Saves the part's tool with this number in your own tool library, so other parts can pick it by name.",
    ),
    (
        "mill:Setup",
        "Open the machine setup.",
        "Opens Machine Setup: the work offset, the zero, the stock round the part, the safe heights and the material.",
    ),
    (
        "mill:Simulate",
        "Open the simulation.",
        "Opens the Simulate window, which cuts the stock with the program and checks for gouges and collisions.",
    ),
    (
        "mill:Post",
        "Open the post processor.",
        "Opens Post Process, which writes the program as G-code for your controller and saves it as a file.",
    ),
    // ---- the tabs of the ribbon and the sectors of the radial menu
    (
        "tab:File",
        "Open, save and export documents.",
        "Holds the commands for the whole document: new, open, save, import and export, drawing and sharing options, macros and Exit.",
    ),
    (
        "tab:3D Model",
        "Build and change solid parts.",
        "Holds the tools for making a part: sketches, features such as Extrude and Hole, work planes, patterns and sheet metal.",
    ),
    (
        "tab:Assembly",
        "Put parts together.",
        "Holds the tools for placing components in an assembly, joining them with constraints and joints, and checking how they fit.",
    ),
    (
        "tab:Inspect",
        "Measure and check the model.",
        "Holds the tools for looking at a model: measuring, properties such as mass, and analysis. Use it to check a design without changing it.",
    ),
    (
        "tab:Manage",
        "Parameters, drawings and tables.",
        "Holds the tools that look after the document: named values, drawing views and notes, symbols, tables, appearance and interface options.",
    ),
    (
        "tab:View",
        "Change how the model is shown.",
        "Holds the choices for how the model looks on the screen: view direction, display style, sections, zoom and the windows to show.",
    ),
    (
        "tab:Sculpt",
        "Shape a model like clay.",
        "Sculpts a free-form shape: one skin is laid over a frame (the bodies of the part, or a simple shape) and the brushes shape the skin. Has layers, a heat map, the frame sizes and a health check for export. Leaving the tab puts the brush down.",
    ),
    (
        "tab:Look",
        "Materials, lights, sky and camera for pictures.",
        "Holds the choices for how realistic pictures of this document look: the materials, the lights, the sky and floor round the model, and the camera. They are kept in the file and used by Render and by animations.",
    ),
    (
        "Lights",
        "Choose how the pictures are lit.",
        "Opens the Look window at its Lights page: a lighting preset, or your own sun, sky strength, exposure and up to four lamps. Apply keeps it in the document, and every realistic picture of it uses it.",
    ),
    (
        "Environment",
        "Choose the sky and floor round the model.",
        "Opens the Look window at its Environment page: a sky made by the program or a .hdr picture that lights the model, how strong it is and how it is turned, the background and the floor. Apply keeps it in the document.",
    ),
    (
        "Camera",
        "Choose where the picture is taken from.",
        "Opens the Look window at its Camera page: take the camera of a saved view or the view on the screen. Pictures and animations of this document are then taken from there when no other view is chosen.",
    ),
    (
        "look:Materials page",
        "Materials and appearances.",
        "Shows the material and the appearance of the part in front, which the pictures show, and opens their windows to change them.",
    ),
    (
        "look:Lights page",
        "The lights of the pictures.",
        "Shows the lighting of the pictures: a preset or your own sun, sky, exposure and lamps. Apply light keeps it in the document.",
    ),
    (
        "look:Environment page",
        "The sky, background and floor.",
        "Shows the sky that surrounds and lights the model, the background and the floor. Apply environment keeps them in the document.",
    ),
    (
        "look:Camera page",
        "Where the pictures are taken from.",
        "Shows the camera of the Look and lets you take it from a saved view or from the view on the screen, or take it away.",
    ),
    (
        "look:Close",
        "Close the window.",
        "Closes the Look window. What you applied stays in the document; boxes you changed without applying are kept in the window for next time.",
    ),
    (
        "look:Clear Look",
        "Take the whole Look away.",
        "Takes the lights, sky, background, floor and camera of the Look out of the document, so pictures look as standard again. Undo brings it back.",
    ),
    (
        "look:Render",
        "Open the Render window.",
        "Opens the Render window to make a realistic picture with this Look. When the Look has a camera, the picture is taken from it.",
    ),
    (
        "look:Material",
        "Change what the part is made of.",
        "Opens the Material window. The material gives the part its colour and shine in pictures, and its weight.",
    ),
    (
        "look:Appearance",
        "Change the colour and finish.",
        "Opens the Appearance window to give the part, a body or a face a colour, gloss, metal or a picture. Realistic pictures show it.",
    ),
    (
        "look:Apply light",
        "Keep this light in the document.",
        "Keeps the lighting shown here in the document. Render, animations and an agent's pictures then use it when they are not told another light.",
    ),
    (
        "look:Sky",
        "The sky round the model.",
        "None keeps the plain sky. Studio, Day and Dusk are skies the program makes; a picture file is a .hdr photo of a real place. The sky lights the model and fills the background.",
    ),
    (
        "look:Sky picture",
        "The .hdr file of the sky.",
        "Type the path of a Radiance .hdr picture, in the project folder or a full path. Other picture formats are not read.",
    ),
    (
        "look:Sky strength",
        "How bright the sky is.",
        "Makes the sky and the light it gives brighter or darker. 1 is the sky's own brightness.",
    ),
    (
        "look:Sky turn",
        "Turn the sky round the model.",
        "Turns the sky about the up direction, so the bright part of it lights the model from another side.",
    ),
    (
        "look:Background",
        "What is behind the model.",
        "Sky shows the sky, White a white page, and Transparent leaves the background empty so the picture can go on top of something else.",
    ),
    (
        "look:Floor",
        "A floor under the model.",
        "Puts a floor under the model that catches its shadow. Take it away for a model that floats.",
    ),
    (
        "look:Apply environment",
        "Keep the sky, background and floor.",
        "Keeps the sky, its strength and turn, the background and the floor in the document. Pictures and animations use them when not told otherwise.",
    ),
    (
        "look:Saved view",
        "Choose a saved view.",
        "Chooses one of the views saved in this document. Use saved view then copies its camera into the Look.",
    ),
    (
        "look:Use saved view",
        "Take the camera of this saved view.",
        "Copies the camera of the chosen saved view into the Look: where the eye is, what it looks at and the field of view. Pictures are then taken from there.",
    ),
    (
        "look:Use screen",
        "Take the camera of the view on the screen.",
        "Copies the camera of the 3D view as it is now into the Look, so pictures are taken from exactly what you see.",
    ),
    (
        "look:No camera",
        "Take the camera out of the Look.",
        "Takes the camera away from the Look, so pictures use the standard iso view again or the view chosen in the Render window.",
    ),
    (
        "look:Saved Views",
        "Open the Saved Views window.",
        "Opens the window where views of this document are saved, renamed and deleted. A saved view can then be the camera of the Look.",
    ),
    (
        "tab:Surface",
        "Work with surfaces.",
        "Holds the tools for making and changing surfaces, trimming and joining them, and turning a closed set of surfaces into a solid.",
    ),
    (
        "tab:Design",
        "Frames, welds, plastic and moulds.",
        "Holds the tools for special design work: welded frames, plastic parts with ribs and bosses, and moulds for casting or moulding a part.",
    ),
    (
        "tab:Sketch",
        "Draw and constrain a 2D sketch.",
        "Holds the tools for the open sketch: draw lines and curves, change and copy them, fix sizes and positions, and finish the sketch. It shows only while a sketch is open.",
    ),
    (
        "tab:Print",
        "Prepare a part for 3D printing.",
        "Holds the tools for the print plate: placing and arranging parts, supports, filament, checks and export to a print file.",
    ),
    (
        "radial:Open sketch:Finish Sketch",
        "Close the sketch.",
        "Leaves the sketch and returns to the 3D view. What you drew stays in the sketch, ready for features such as Extrude.",
    ),
    (
        "radial:Open sketch:Line",
        "Draw straight lines.",
        "Starts the Line tool. Click to place the start, then click again for each next point. Press Esc to stop drawing.",
    ),
    (
        "radial:Open sketch:Rectangle",
        "Draw a rectangle.",
        "Starts the Rectangle tool. Click one corner and then the opposite corner, and four joined lines are made.",
    ),
    (
        "radial:Open sketch:Circle",
        "Draw a circle.",
        "Starts the Circle tool. Click the centre, then click a point on the edge to set the size.",
    ),
    (
        "radial:Open sketch:Trim",
        "Cut a line back to a crossing.",
        "Starts the Trim tool. Click the part of a line you want to remove and it is cut away up to the nearest line that crosses it.",
    ),
    (
        "radial:Open sketch:Dimension",
        "Fix a size or distance.",
        "Starts the Dimension tool. Pick a line, a circle or two points and type the size you want. The sketch then keeps that size.",
    ),
    (
        "radial:Open sketch:Undo",
        "Take back the last change.",
        "Undoes the last thing you did. This sector is greyed out when there is nothing to undo.",
    ),
    (
        "radial:Open sketch:Repeat last",
        "Do the last command again.",
        "Runs the command you gave last once more, without a trip to the ribbon. This sector is greyed out until you have given a command.",
    ),
    (
        "radial:Sketch object:Delete",
        "Remove the picked object.",
        "Deletes the line, circle, arc or point you started on, together with the dimensions and rules that depend on it.",
    ),
    (
        "radial:Sketch object:Construction",
        "Make it a guide line.",
        "Switches the picked object between a real line and a construction line. A construction line helps you draw but is not used to make a solid.",
    ),
    (
        "radial:Sketch object:Fix",
        "Lock it in place.",
        "Fixes the picked object where it is, so it cannot move when other parts of the sketch change.",
    ),
    (
        "radial:Sketch object:Dimension",
        "Give it a size.",
        "Starts the Dimension tool on the picked object, so you can type a length, a radius or a distance.",
    ),
    (
        "radial:Sketch object:Trim",
        "Cut it back to a crossing.",
        "Starts the Trim tool. Click the part of a line you want to remove and it is cut away up to the nearest line that crosses it.",
    ),
    (
        "radial:Sketch object:Offset",
        "Copy it at a distance.",
        "Makes a parallel copy of the picked object at a distance you type, like a wall round a shape.",
    ),
    (
        "radial:Sketch object:Mirror",
        "Make a mirrored copy.",
        "Copies the picked object to the other side of a line you choose, as a mirror would show it.",
    ),
    (
        "radial:Sketch object:Properties",
        "Show its details.",
        "Opens the Properties panel with the details of the picked object, such as its size and position.",
    ),
    (
        "radial:Face:Sketch on face",
        "Start a sketch on this face.",
        "Opens a new sketch lying on the picked face, so you can draw on it and then add material or cut it away.",
    ),
    (
        "radial:Face:Extrude",
        "Add or cut material.",
        "Starts Extrude. Pick a sketch and a height to push it out into material, or to cut material away from the body.",
    ),
    (
        "radial:Face:Fillet",
        "Round off edges.",
        "Starts Fillet. Pick edges and a radius, and the sharp corners are replaced by smooth curves.",
    ),
    (
        "radial:Face:Hole",
        "Drill a hole.",
        "Starts Hole. Pick a spot on the face and a size, and the hole is cut into the body.",
    ),
    (
        "radial:Face:Shell",
        "Hollow out the body.",
        "Starts Shell. It hollows the body and leaves walls of the thickness you type. Faces you pick are left open.",
    ),
    (
        "radial:Face:Draft",
        "Tilt the face for moulding.",
        "Starts Draft. It leans the picked face by an angle, so a moulded or cast part can be pulled out of its mould.",
    ),
    (
        "radial:Face:Offset face",
        "Not made yet: move a face.",
        "Would move the picked face in or out by a distance you type. It is not made yet, so this sector is greyed out.",
    ),
    (
        "radial:Face:Appearance",
        "Change colour and finish.",
        "Opens Appearance, where you choose the colour and finish of the picked body or face.",
    ),
    (
        "radial:Edge:Fillet",
        "Round off this edge.",
        "Starts Fillet. Pick edges and a radius, and the sharp corners are replaced by smooth curves.",
    ),
    (
        "radial:Edge:Chamfer",
        "Cut this edge at an angle.",
        "Starts Chamfer. It replaces a sharp edge with a flat, sloping face of the size you give.",
    ),
    (
        "radial:Edge:Select chain",
        "Pick all smoothly joined edges.",
        "Adds every edge that continues smoothly from the picked edge, so you can round a whole outline in one go. Greyed out unless an edge is picked.",
    ),
    (
        "radial:Edge:Hide",
        "Hide the picked body.",
        "Hides the picked body from the view. Show/Hide in the menu for empty space brings it back. Greyed out when nothing is picked.",
    ),
    (
        "radial:Edge:Measure",
        "Measure lengths and distances.",
        "Starts the Measure tool, so you can read lengths, distances and angles from the model.",
    ),
    (
        "radial:Body:Move",
        "Move the body.",
        "Starts Move Body. Drag or type a distance to shift the whole body to a new place.",
    ),
    (
        "radial:Body:Hide",
        "Hide the picked body.",
        "Hides the picked body from the view. Show/Hide in the menu for empty space brings it back. Greyed out when nothing is picked.",
    ),
    (
        "radial:Body:Delete",
        "Not made yet: delete a body.",
        "Would remove the picked body from the part. It is not made yet, so this sector is greyed out.",
    ),
    (
        "radial:Body:Appearance",
        "Change colour and finish.",
        "Opens Appearance, where you choose the colour and finish of the picked body or face.",
    ),
    (
        "radial:Body:Properties",
        "Show its details.",
        "Opens the Properties panel with the details of the picked body, such as its name and size.",
    ),
    (
        "radial:Body:Mass properties",
        "Show volume and weight.",
        "Opens Mass Properties, which tells you the volume, the weight and the centre of mass of the body.",
    ),
    (
        "radial:Body:Split",
        "Cut the body in pieces.",
        "Starts Split. It cuts the body along a plane or a face you pick, so it falls into separate pieces.",
    ),
    (
        "radial:Body:Mirror",
        "Make a mirrored copy.",
        "Starts Mirror. It copies the body to the other side of a plane you pick, as a mirror would show it.",
    ),
    (
        "radial:Empty space:Repeat last",
        "Do the last command again.",
        "Runs the command you gave last once more, without a trip to the ribbon. This sector is greyed out until you have given a command.",
    ),
    (
        "radial:Empty space:Undo",
        "Take back the last change.",
        "Undoes the last thing you did. This sector is greyed out when there is nothing to undo.",
    ),
    (
        "radial:Empty space:Redo",
        "Do the undone change again.",
        "Brings back the change you just took back with Undo. This sector is greyed out when there is nothing to redo.",
    ),
    (
        "radial:Empty space:Fit",
        "Show the whole model.",
        "Moves and zooms the view so that the whole model fits in the window.",
    ),
    (
        "radial:Empty space:Home view",
        "Go to the standard view.",
        "Turns the view to the standard corner view, so you see the top, the front and one side together.",
    ),
    (
        "radial:Empty space:Create sketch",
        "Start a new sketch.",
        "Starts a 2D sketch. Pick a plane or a flat face to draw on.",
    ),
    (
        "radial:Empty space:Show/Hide",
        "Show hidden things, or hide one.",
        "When something is hidden, shows everything again. When nothing is hidden, it hides the picked body. Greyed out if neither applies.",
    ),
    (
        "radial:Empty space:Settings",
        "Open the settings.",
        "Opens Settings, where you choose the look of the program and switches such as this radial menu.",
    ),
    (
        "radial:centre",
        "Let go here to cancel.",
        "Letting go of the button in the small circle in the middle, or pressing Esc, closes the menu and does nothing.",
    ),
    (
        "print:Tool Move",
        "Move the body on the plate.",
        "Opens the Move card and shows arrows in the view. Drag the red arrow for X, the green one for Y, the square for both, or type the numbers and press Place. Key: M. Needs Show on plate.",
    ),
    (
        "print:Tool Rotate",
        "Turn the body about an axis.",
        "Opens the Rotate card and shows three rings in the view. Drag a ring to turn the body about that axis, or type degrees and press Turn. The model itself is not changed, only how it stands on the plate. Key: R.",
    ),
    (
        "print:Tool Lay flat",
        "Lay a flat face down on the plate.",
        "Waits for you to pick a flat face of the body in the 3D view, then turns the body so that face lies on the plate. The face can only be picked while the part is shown as modelled; the card has a button for that.",
    ),
    (
        "print:Tool Scale to fit",
        "Check the body against the plate size.",
        "Shows the size of the body as printed, the size of the plate and the percentage the body would need to fit. Type a scale or press Fit, then Apply scale. The model itself is not changed. Key: S.",
    ),
    (
        "print:Tool Support paint",
        "Place and move supports with clicks.",
        "Opens the Support tab and a card where you choose the kind of support. Click on the model to place it, or drag a placed support to move it. Select and move stops placing, and Esc leaves the tool. Key: L.",
    ),
    (
        "print:Tool Colour paint",
        "Paint filament zones on the model.",
        "Switches the brush on: drag over the model to paint a colour region in the chosen slot, which becomes a region of the body. The card has the pen size, Paint and Erase, and Esc stops. Key: N.",
    ),
    (
        "print:Tool Cut view",
        "Show the printed object cut open.",
        "Cuts the object open at a height you choose, or shows an x-ray, so cavities can be seen. Needs a cavity switched on in the Support tab. The model is not changed. Key: C.",
    ),
    (
        "print:Tool Measure",
        "Measure distances on the model.",
        "Switches on the measure tool: click corners, edges or faces of the model and the Measure window shows the distance, lengths, radii, areas and angles in the unit of the document. Press it again, or Return, to leave the tool.",
    ),
    (
        "print:Tool Check",
        "Check the bodies for printing.",
        "Runs the print check and shows its headline in the card: Ready, Needs attention or Stopped. The full list of issues is in the Check tab of the sidebar. Press Check again after a change.",
    ),
    (
        "print:Tool return",
        "Close this tool and go back.",
        "The green button every tool card ends with, as in a slicer. It puts the tool away and switches off what it switched on, such as the brush or the cut view. Esc does the same.",
    ),
    (
        "print:Tool place x",
        "Where the body stands along X, mm.",
        "The middle of the body's footprint along the plate's X, in millimetres from the plate's front left corner. Type a number or drag the field, then press Place.",
    ),
    (
        "print:Tool place y",
        "Where the body stands along Y, mm.",
        "The middle of the body's footprint along the plate's Y, in millimetres from the plate's front left corner. Type a number or drag the field, then press Place.",
    ),
    (
        "print:Tool place apply",
        "Move the body to X and Y.",
        "Sends the place command with the two numbers. The body is moved on the plate and the move can be undone. Dragging an arrow in the view does the same.",
    ),
    (
        "print:Tool turn field",
        "Degrees to turn further about this axis.",
        "Type how many degrees to turn the body about the plate's X, Y or Z axis, then press Turn. A positive number turns the right-handed way. The numbers are added to the turn the body already has.",
    ),
    (
        "print:Tool turn apply",
        "Turn the body by these degrees.",
        "Sends the orient command with the three numbers: the body turns about X, then Y, then Z. The fields go back to zero afterwards. Dragging a ring in the view does the same.",
    ),
    (
        "print:Tool turn reset",
        "Back to the body as modelled.",
        "Takes away every turn made in the Print tab, so the body stands as it was modelled. The model itself was never changed.",
    ),
    (
        "print:Tool lay flat pick",
        "Show the part as modelled to pick a face.",
        "Faces can only be picked while the part is shown as modelled, not on the plate. This switches Show on plate off. Pick a flat face and the body is laid down on it.",
    ),
    (
        "print:Tool scale field",
        "How large the body is printed.",
        "One factor all round, from 0.1 to 10: 1 is the size as modelled, 0.5 is half as large in every direction. Type it or drag the number, then press Apply scale. The model itself is not changed.",
    ),
    (
        "print:Tool scale fit",
        "Fill in the largest scale that fits the plate.",
        "Works out the largest factor at which the body is inside the plate in all three directions and puts it in the field. Nothing is changed until you press Apply scale.",
    ),
    (
        "print:Tool scale apply",
        "Print the body at this scale.",
        "Sends the scale command with the factor. The footprint, the height, the layers, the supports, the check and the exported file are of the scaled body, and it still rests on the plate. The change can be undone.",
    ),
    (
        "print:Tool support kind",
        "Which support a click places.",
        "Choose the kind of support a click on the model places: shark fin, thumbtack, mouse ear, pillar and so on. Select and move places nothing and lets you pick or drag the supports already there.",
    ),
    (
        "print:Tool pen size",
        "Radius of the colour pen, mm.",
        "How wide the brush is on the model, as a radius in millimetres. A bigger pen paints a bigger patch with each touch. The same number is in the Filaments section.",
    ),
    (
        "print:Tool check again",
        "Run the print check again.",
        "Runs the check on the bodies as they stand now and updates the headline. Use it after moving, turning or adding supports.",
    ),
    (
        "print:Tool paint",
        "Turn the brush on or off.",
        "While on, the left mouse button paints on the model instead of turning the view. Turn it off to turn the view again. Esc switches it off too.",
    ),
    (
        "print:Tool erase",
        "Take paint away instead of adding.",
        "While on, drags take paint away from the region instead of adding to it. Switch it off to paint again.",
    ),
    // ---- Check for updates (the card on Home and in About)
    (
        "update:Check for updates",
        "Ask GitHub once whether a newer version exists.",
        "Sends one request to GitHub Releases and compares the newest release with this version. Nothing about you, this computer or your documents is sent, and nothing is ever checked unless you press this button. Nothing is downloaded yet.",
    ),
    (
        "update:Check again",
        "Ask GitHub again for the newest version.",
        "Sends one more request to GitHub Releases, in case a release came out since the last check. Nothing is downloaded, and nothing about you or your documents is sent.",
    ),
    (
        "update:Try again",
        "Ask GitHub for the newest version again.",
        "Sends the request to GitHub Releases once more. Use it after fixing the internet connection, or a while after GitHub answered with an error. This button installs nothing.",
    ),
    (
        "update:Cancel",
        "Stop the check or the download.",
        "Stops what is running now. A half-finished download is deleted, and the program you have stays exactly as it was.",
    ),
    (
        "update:Update now",
        "Download, check and install the new version.",
        "Downloads the new AppImage and installs it only when its signature and checksum are right. The version you have now is kept next to it as a .old file. Your documents are not touched, and the new version starts after a restart.",
    ),
    (
        "update:Not now",
        "Close this without installing anything.",
        "Puts the card back as it was. Nothing is downloaded or changed, and you can check again whenever you like.",
    ),
    (
        "update:Open release page",
        "Open the release page in your web browser.",
        "Opens the GitHub page of the newest release, where you can read about it and download the AppImage yourself. Use it when this copy cannot update itself, for example when it was not started from an AppImage.",
    ),
    (
        "update:Restart now",
        "Close the program and start the new version.",
        "Closes the program the usual way: documents with unsaved changes are asked about first. Then the new version starts. If you cancel the question about saving, nothing closes.",
    ),
    (
        "update:Later",
        "Keep working; the new version starts next time.",
        "Leaves the program running as it is. The new version is already in place, so the next time you start the program it is the new one.",
    ),
    // ---- the small file windows (P2 design gaps)
    (
        "file:Replace",
        "Write over the file that is there.",
        "Saves into the file of that name, and what was in it before is gone. Choose this only when the old file is not needed any more.",
    ),
    (
        "file:Keep",
        "Keep the file that is there.",
        "Nothing is written and the old file stays as it is. You can save again under another name. Esc does the same.",
    ),
    (
        "close:Save",
        "Save the document, then close it.",
        "Writes the changes to the document's file and closes its tab. A document with no file yet opens the Save as window first.",
    ),
    (
        "close:Discard",
        "Close it and lose the changes.",
        "Closes the document's tab without saving. What was changed since the last save is lost, and the file stays as it was then.",
    ),
    (
        "close:Cancel",
        "Keep the document open.",
        "Nothing is saved or thrown away. The document stays open with its changes, so you can go on working. Esc does the same.",
    ),
    (
        "trust:Allow the rules",
        "Let the rules of this file run.",
        "Rules are small programs that came with the file. They can set sizes, hide features and write properties. Allow them only for files you trust.",
    ),
    (
        "trust:Not now",
        "Keep the rules switched off.",
        "The file stays open and works, but its rules do not run. You can allow them later in the Rules or Scripts window.",
    ),
    // ---- crosses that take one row out (P2 design gaps)
    (
        "paramwin:Remove value",
        "Take this value out of the list.",
        "Removes this one value from the parameter's list. Nothing changes in the part until you press OK.",
    ),
    (
        "paramwin:Remove property",
        "Take this property away.",
        "Deletes the property from the document straight away. A title block or parts list that showed it shows nothing there. Undo brings it back.",
    ),
    (
        "assembly:Remove component",
        "Take this part out of the assembly.",
        "Removes the component and every constraint that held it. The part's own file is not touched. Undo brings it back.",
    ),
    (
        "assembly:Remove constraint",
        "Take this constraint away.",
        "Deletes the constraint, so the parts it held can move again in the ways it stopped. Undo brings it back.",
    ),
    (
        "assembly:Pick thread",
        "Select the screw of this thread.",
        "Selects the screw in the view and the tree. A thread is drawn as a plain rod in a plain hole, so the two always share the ring between its two diameters. This is how it should be, not a collision.",
    ),
    (
        "dialog:Held by whose",
        "Whose plane, axis or point.",
        "Use this instead of clicking a face. Choose the assembly itself or one of its parts here, and then which of its planes or axes in the list beside it. That way you can lock a part to the origin.",
    ),
    (
        "dialog:Held by which",
        "Which plane, axis or point.",
        "Every part and the assembly have three planes, three axes and a point at their origin. The work planes, axes and points made in a part come after them, by name, and are followed when the part changes.",
    ),
    (
        "field:constraint:insert.a",
        "The circle at the mouth of the hole.",
        "Click the round edge where the hole meets the face the head should rest on, then use it. The face with material round that edge decides which way the part goes in. The part with this edge stays where it is.",
    ),
    (
        "field:constraint:insert.b",
        "The circle under the head.",
        "Click the round edge where the shank meets the underside of the head, or the end of a pin, then use it. This is the part that moves.",
    ),
    (
        "field:constraint:insert.offset",
        "How far apart the two circles are.",
        "0 puts the head on the face. A positive number lifts the part out of the hole by that many millimetres. A number or an expression.",
    ),
    (
        "field:constraint:insert.flip",
        "Turn the part the other way round.",
        "The way round is read from the parts, so that the shank goes into the hole. Tick this when you want the opposite.",
    ),
    (
        "assembly:Pick overlap",
        "Select the first part of this pair.",
        "Selects the part in the view and the tree, so you can see where the two parts run into each other and move one of them.",
    ),
    (
        "assembly:Remove pair",
        "Take this pair of faces out.",
        "Removes this extra pair of faces or edges from the constraint you are making. The first pair always stays.",
    ),
    (
        "cam:Remove part",
        "Take this part off the sheet.",
        "Removes the part from the cutting sheet and its cuts. The part's own file is not touched. Undo brings it back.",
    ),
    // ---- the agent card (P2 design gaps)
    (
        "agent:Stop agent",
        "Stop the AI assistant now.",
        "Stops what the assistant is doing at once and refuses whatever it asks next. What it already changed stays, and Undo can take it back.",
    ),
    (
        "agent:Allow",
        "Let this command run, this once.",
        "Lets the assistant run this one command. The next time it asks for the same, you are asked again.",
    ),
    (
        "agent:Refuse",
        "Do not let this command run.",
        "The command is not run and the assistant is told you said no. Nothing in your documents changes.",
    ),
    (
        "agent:Stop allowing",
        "Ask again next time.",
        "Takes this command off the list of things the assistant may do without asking. The next time it wants to run it, you are asked first.",
    ),
    (
        "agent:level:Nothing",
        "The assistant may change nothing.",
        "The assistant can look at your documents but every command that would change one is refused. Pick this while you only want it to answer questions.",
    ),
    (
        "agent:level:Ask every time",
        "Ask before every change.",
        "Each command that would change a document waits for your Allow or Refuse. Nothing is changed behind your back.",
    ),
    (
        "agent:level:Ask for removals",
        "Ask only before deleting.",
        "Changes that add or edit run at once. Commands that remove things (a feature, a part, a file) wait for your Allow or Refuse.",
    ),
    (
        "agent:level:The same",
        "This document follows the general level.",
        "The document in front uses the level chosen above for all documents. Pick another level here to give just this document its own.",
    ),
    (
        "agent:level:This document: nothing",
        "The assistant may change nothing here.",
        "Only this document is locked against the assistant. Other documents keep the general level.",
    ),
    (
        "agent:level:This document: ask every time",
        "Ask before every change here.",
        "Only this document asks for your Allow before each change. Other documents keep the general level.",
    ),
    (
        "agent:level:This document: ask for removals",
        "Ask only before deleting here.",
        "Only this document lets the assistant add and edit freely, and asks before it removes anything. Other documents keep the general level.",
    ),
    // ---- the menus of the model tree and the view (P2 design gaps)
    (
        "tree:Show problem",
        "Show what is wrong with this feature.",
        "Opens the Messages window at this feature's problem, with what went wrong and what you can do about it.",
    ),
    (
        "tree:Edit sketch",
        "Open this sketch to change it.",
        "Opens the sketch in the Sketch tab. The part is rebuilt with the new shape when you finish the sketch.",
    ),
    (
        "tree:Redefine Sketch Plane",
        "Move this sketch to another plane or face.",
        "Opens the plane window: the plane or face you pick there carries the sketch from now on. The drawing keeps its shape, and the features made from it move with it. Only planes made before the sketch can carry it.",
    ),
    (
        "tree:Edit",
        "Change this feature's settings.",
        "Opens the feature's window with the values it has now. Change them and press OK, and the part is rebuilt with them.",
    ),
    (
        "tree:Suppress",
        "Leave this feature out for now.",
        "The part is rebuilt as if the feature were not there, but it stays in the tree, greyed out, so you can bring it back.",
    ),
    (
        "tree:Unsuppress",
        "Bring this feature back.",
        "The feature that was left out is used again and the part is rebuilt with it.",
    ),
    (
        "tree:Rename",
        "Give this feature another name (F2).",
        "Lets you type a new name for the feature in the tree. You can also select it and press F2. The name is only a label, so the part does not change.",
    ),
    (
        "tree:Roll back",
        "Show the part as it was at this step.",
        "Moves the end mark under this feature. The features after it are left out, and a new feature goes in here.",
    ),
    (
        "tree:Move up",
        "Move this feature one step earlier.",
        "Puts the feature before the one above it, and the part is rebuilt in the new order. Undo puts it back.",
    ),
    (
        "tree:Move down",
        "Move this feature one step later.",
        "Puts the feature after the one below it, and the part is rebuilt in the new order. Undo puts it back.",
    ),
    (
        "tree:Delete",
        "Delete this feature.",
        "Takes the feature out of the part, and the part is rebuilt without it. Undo brings it back.",
    ),
    (
        "tree:Roll forward",
        "Show the whole part again.",
        "Moves the end mark back to the bottom, so every feature is used again.",
    ),
    (
        "tree:Hide",
        "Hide this body in the view.",
        "The body is not drawn, but it is still part of the model. Show brings it back.",
    ),
    (
        "tree:Show",
        "Show this body in the view again.",
        "The hidden body is drawn again, as before it was hidden.",
    ),
    (
        "tree:Select",
        "Select this body.",
        "Selects the body, as a click on it in the view does, so a tool can use it.",
    ),
    (
        "view:Hide selected",
        "Hide the selected body.",
        "The selected body is not drawn, so you can see what is behind it. Show all brings it back.",
    ),
    (
        "view:Show all",
        "Show every hidden body again.",
        "Draws every body that was hidden again, as it was before.",
    ),
    (
        "view:Clear selection",
        "Select nothing.",
        "Takes away the selection, so nothing is picked. The model does not change.",
    ),
    (
        "view:Fit Selection",
        "Zoom in on what is selected.",
        "Zooms and moves the view so the selected faces, edges or bodies fill it. With nothing selected the whole model is shown.",
    ),
    (
        "Saved Views",
        "Keep views and cameras in the document.",
        "Opens a window where you save the view on the screen under a name, make a user camera from numbers, go back to any of them, rename or delete them, and choose what Home goes to. They are saved in the file.",
    ),
    (
        "views:Home",
        "Go to the home view.",
        "Moves the view to the home view: the one you set here, or the standard isometric view from the front, right and above. The same as the round Home button on the view cube.",
    ),
    (
        "views:Fit",
        "Show the whole model.",
        "Zooms and moves the view so everything that is shown fills it, keeping the direction you look from.",
    ),
    (
        "views:Set home",
        "Make the view on the screen the home view.",
        "The Home button on the view cube will go to what you see now, in this document. It is saved in the file, and Reset home puts back the standard isometric view.",
    ),
    (
        "views:Reset home",
        "Go back to the standard home view.",
        "Takes away the home view you set, so Home goes to the standard isometric view again. The saved views are not touched.",
    ),
    (
        "views:Choose",
        "Choose this view.",
        "Chooses the view in the list. Then you can restore it, make it the home view, delete it, or type a new name for it.",
    ),
    (
        "views:Restore",
        "Go to this view.",
        "Moves the 3D view to the saved camera: where it looked, from which side, how far away, and perspective or orthographic. The model is not changed.",
    ),
    (
        "views:Make home",
        "Let Home go to this view.",
        "Sets the chosen view as the home view of this document. The saved view itself stays in the list.",
    ),
    (
        "views:Delete",
        "Delete this view.",
        "Takes the chosen view out of the document. If it was also set as the home view, Home keeps going there until you reset it. Undo brings it back.",
    ),
    (
        "views:Rename field",
        "The new name of the view.",
        "Type the new name and press Rename. Another view cannot have the same name.",
    ),
    (
        "views:Rename",
        "Give the view the new name.",
        "Changes the name of the chosen view. The camera it holds stays as it was. A name that another view already has is refused.",
    ),
    (
        "views:Name",
        "The name of the view to save.",
        "Type a name such as Back or Detail and press Save view. A view with the same name is replaced.",
    ),
    (
        "views:Save",
        "Save the view on the screen.",
        "Keeps the camera as it is now under this name: where it looks, from which side, how far away, and the projection. The view is saved in the document's file and can be restored later.",
    ),
    (
        "views:Camera name",
        "The name of the camera.",
        "Type a name such as Inspector. A camera or a view with the same name is replaced.",
    ),
    (
        "views:Eye",
        "Where the camera is, in mm.",
        "The three numbers X, Y and Z of the place the camera looks from. It must be somewhere other than the target.",
    ),
    (
        "views:Target",
        "What the camera looks at, in mm.",
        "The three numbers X, Y and Z of the point in the middle of the picture. The camera turns round this point when you drag the view.",
    ),
    (
        "views:Field of view",
        "How wide the camera sees, in degrees.",
        "From 5 to 120 degrees. A small number is like a long lens and a big one like a wide lens. It only matters for a perspective camera.",
    ),
    (
        "views:Perspective",
        "Perspective or orthographic.",
        "Ticked, things far away look smaller. Unticked, the camera is orthographic and parallel lines stay parallel.",
    ),
    (
        "views:Use screen",
        "Fill the boxes from the view on the screen.",
        "Copies the place of the eye, the target, the field of view and the projection of the 3D view into the boxes, so you can change a few numbers and make a camera from it.",
    ),
    (
        "views:Make camera",
        "Make a user camera from these numbers.",
        "Keeps a camera made from the eye, the target and the field of view in the document, and lists it with the saved views as a camera. Restore it like any view.",
    ),
    (
        "views:Close",
        "Close this window.",
        "Closes the Saved Views window. Nothing is lost: the views stay in the document.",
    ),
    // ---- small buttons in panels and windows (P2 design gaps)
    (
        "params:Rename",
        "Give this parameter another name.",
        "Lets you type a new name. Fields of features that use the old name are not changed, and a warning says which ones still use it.",
    ),
    (
        "params:Unlink",
        "Keep the value, drop the link.",
        "The parameter keeps the value it has now but is no longer read from the shared file, so you can change it here.",
    ),
    (
        "params:Remove",
        "Delete this parameter.",
        "Takes the parameter away. A formula that still uses it shows a problem until it is changed. Undo brings it back.",
    ),
    // ---- the file dialog (filebrowser.rs)
    (
        "files:Parent folder",
        "Go up one folder.",
        "Shows the folder that holds this one. Backspace or Alt+Up does the same when no text box has the cursor.",
    ),
    (
        "files:Folder path",
        "The folder shown now.",
        "Type a folder here and press Enter to go there. ~ is your home folder, so ~/Documents is the Documents folder in it.",
    ),
    (
        "files:Grid",
        "Show the files as tiles.",
        "Shows each file and folder as a tile with a picture: a preview for PNG and JPEG pictures, the file type for the rest. The dialog remembers the view for next time.",
    ),
    (
        "files:List",
        "Show the files as a list.",
        "Shows each file and folder on a row of its own, with its size and the date it was last changed. The dialog remembers the view for next time.",
    ),
    (
        "files:Show hidden",
        "Show hidden files and folders.",
        "Also lists the files and folders whose names start with a dot, which are hidden at first. Settings of other programs are often kept in them.",
    ),
    (
        "files:New folder",
        "Make a new folder here.",
        "Opens a box under the files: type the name of the new folder and press Enter or Create. The folder is made in the folder shown now and picked.",
    ),
    (
        "files:File type",
        "Which files are listed.",
        "Lists only the files of the kind that can be used here. When opening, All files lists every file instead. Folders are always listed.",
    ),
    (
        "files:Create folder",
        "Make the folder.",
        "Makes the folder with the name typed beside it, in the folder shown now. A name that is there already, or one with a / in it, is refused with the reason.",
    ),
    (
        "files:OK",
        "Use the file named below.",
        "Opens or saves the file named in the box at the bottom. Saving over a file that is there asks first: the button becomes Replace, and a second press writes over it.",
    ),
    (
        "files:Cancel",
        "Close the dialog without a file.",
        "Closes the dialog and nothing is opened or written. The dialog remembers the folder it stood in for the next time. Escape does the same.",
    ),
    (
        "files:Cancel folder",
        "Do not make the folder.",
        "Closes the box for the name of a new folder without making anything. Escape does the same.",
    ),
    (
        "extrude:Join",
        "Add the new shape to the part.",
        "The shape you extrude becomes part of the body it touches.",
    ),
    (
        "extrude:Cut",
        "Take the new shape away from the part.",
        "The shape you extrude is removed from the part: a pocket or a hole.",
    ),
    (
        "extrude:Intersect",
        "Keep only where both are.",
        "Only the volume that the part and the new shape share is kept.",
    ),
    (
        "extrude:New body",
        "Make a separate body.",
        "The shape you extrude stays a body of its own beside the part.",
    ),
    (
        "extrude:One way",
        "Extrude from the sketch one way.",
        "The shape grows from the sketch plane along its normal by the distance.",
    ),
    (
        "extrude:Flipped",
        "Extrude the other way.",
        "The shape grows from the sketch plane against its normal by the distance.",
    ),
    (
        "extrude:Both ways",
        "Half of the distance each way.",
        "The shape is centred on the sketch plane: half of the distance on each side.",
    ),
    (
        "extrude:Two distances",
        "A distance of its own on each side.",
        "The shape grows both ways from the sketch plane, with a second distance for the other side.",
    ),
    (
        "params:Name",
        "Click to put this name into the number field.",
        "Click a number field first, for example the value of a dimension or the Distance of an Extrude, then click this name: it is written into the field. Right-click to rename or remove the parameter.",
    ),
    (
        "params:Insert",
        "Put a parameter into the field.",
        "Opens the list of the parameters of this part. Choose one and its name is written into the field beside, at the cursor.",
    ),
    (
        "params:Add",
        "Add the new parameter.",
        "Adds a parameter with the name and expression typed beside it. Use the name in any field or formula of the part.",
    ),
    (
        "sketch:Pick plane",
        "Sketch on this plane.",
        "Starts a new sketch on this plane and turns the view to look straight at it.",
    ),
    (
        "scripts:Allow document",
        "Let this document's scripts run.",
        "Allows the rules and code features of this document only. Other files with scripts still ask first.",
    ),
    (
        "scripts:Allow folder",
        "Let scripts in this folder run.",
        "Allows the scripts of every document in the same folder as this one. Use it only for a folder of your own.",
    ),
    (
        "Materials",
        "Open the library of materials.",
        "Lists the materials with density, stiffness, strength and look, and keeps your own. Make the part of one, or paint only its look on the part, a body or a face.",
    ),
    (
        "materials:Search",
        "Find a material by name or kind.",
        "Type part of a name such as steel or oak, or a kind such as wood. The list below narrows as you type.",
    ),
    (
        "materials:Make",
        "Make the part of this material.",
        "Sets the material of the part. Its density gives the mass, and the part takes the colour and pattern of the material.",
    ),
    (
        "materials:Aim",
        "Choose where the look goes.",
        "The whole part, the body or the face you selected in the 3D view. A body or a face needs a selection first.",
    ),
    (
        "materials:Paint",
        "Paint only the look of this material.",
        "Puts the colour, gloss and pattern of the material on the chosen place as an override. It does not change what the part is made of, so the mass stays.",
    ),
    (
        "materials:Copy",
        "Start your own material from this one.",
        "Fills the form below with the values of the chosen material, so you only change what differs. Nothing is kept until you press Keep.",
    ),
    (
        "materials:Name",
        "The name of your own material.",
        "Pick a name that no library material has. Keeping a material with the same name of one of yours replaces it.",
    ),
    (
        "materials:Density",
        "How heavy it is per volume.",
        "In kilograms per cubic metre; steel is about 7850. The mass of a part is its volume times this.",
    ),
    (
        "materials:Youngs",
        "How stiff it is.",
        "Young's modulus in gigapascals; steel is about 200. Leave empty if you do not know it.",
    ),
    (
        "materials:Poisson",
        "How much it narrows when stretched.",
        "Poisson's ratio, from 0 to under 0.5; steel is about 0.3. Leave empty if you do not know it.",
    ),
    (
        "materials:Yield",
        "The stress where it starts to bend for good.",
        "Yield strength in megapascals. Leave empty if you do not know it.",
    ),
    (
        "materials:Tensile",
        "The stress where it breaks.",
        "Tensile strength in megapascals. Leave empty if you do not know it.",
    ),
    (
        "materials:Expansion",
        "How much it grows when warmed.",
        "Linear thermal expansion in millionths per kelvin; steel is about 12. Leave empty if you do not know it.",
    ),
    (
        "materials:Conductivity",
        "How well it carries heat.",
        "Thermal conductivity in watts per metre and kelvin; steel is about 50. Leave empty if you do not know it.",
    ),
    (
        "materials:Heat",
        "How much heat it stores.",
        "Specific heat in joules per kilogram and kelvin; steel is about 490. Leave empty if you do not know it.",
    ),
    (
        "materials:Colour",
        "The colour of the material.",
        "Written as # and six hexadecimal digits, for example #9aa7b6.",
    ),
    (
        "materials:Roughness",
        "From mirror to dead matte.",
        "0 is a polished mirror and 1 is a flat matte surface. It only changes how the part is drawn.",
    ),
    (
        "materials:Metal",
        "Draw it like a bare metal.",
        "Marks the material as metal so the highlights take its colour. It only changes how the part is drawn.",
    ),
    (
        "materials:Pattern",
        "A pattern drawn over the colour.",
        "None, brushed lines, wood grain, a checker or noise. The pattern is made in code, no image is needed.",
    ),
    (
        "materials:Pattern size",
        "The size of one repeat, in millimetres.",
        "Brushed uses a few millimetres and wood about forty. Leave empty for the default size.",
    ),
    (
        "materials:Keep",
        "Keep this as your own material.",
        "Saves the material in your library file so every part can use it. It is checked first, and a problem is told in words.",
    ),
    (
        "materials:Delete",
        "Remove your own material.",
        "Takes the chosen material out of your library file. Parts made of it keep the name and density.",
    ),
    (
        "material:Use own",
        "Use the material typed here.",
        "Gives the part a material of your own, with the name and density you typed. The mass is worked out from the density.",
    ),
    (
        "tree:Expand",
        "Show what is inside this row.",
        "Opens the row so the features, sketches or bodies under it are listed. Click the arrow again to fold them away.",
    ),
    (
        "tree:Collapse",
        "Fold the rows under this one away.",
        "Hides the features, sketches or bodies under this row, so the tree is shorter. Nothing in the model changes.",
    ),
    (
        "settings:Reset key",
        "Give this action its first key again.",
        "Puts back the key the program came with for this action. The other keys stay as you set them.",
    ),
    // ---- right-click menus and the component set of the radial menu (contextmenu.rs)
    (
        "menu:Sketch on face",
        "Start a sketch on this face.",
        "Opens a new 2D sketch that lies on the face you right-clicked. Draw on it, then use Extrude or Cut to add or take away material.",
    ),
    (
        "menu:Extrude",
        "Push a sketch out into a solid.",
        "Opens the Extrude window for the selected face or sketch. Set the distance and whether it adds or cuts material, then press OK.",
    ),
    (
        "menu:Fillet",
        "Round the selected edges.",
        "Opens the Fillet window with the selected edges or the edges of the selected face. Set the radius and press OK to round them.",
    ),
    (
        "menu:Hole",
        "Make a hole in this face.",
        "Opens the Hole window to drill a plain, counterbored or threaded hole into the selected face.",
    ),
    (
        "menu:Shell",
        "Hollow the body out.",
        "Opens the Shell window. The selected face is taken away and the rest of the body keeps a wall of the thickness you set.",
    ),
    (
        "menu:Draft",
        "Tilt faces for moulding.",
        "Opens the Draft window, which tilts the selected faces by a small angle so a moulded part comes out of its mould.",
    ),
    (
        "menu:Edit feature",
        "Change the feature that made this face.",
        "Finds the feature that made the face you right-clicked and opens its window, so you can change its sizes. A sketch opens for drawing.",
    ),
    (
        "menu:Suppress feature",
        "Turn off the feature that made this face.",
        "Finds the feature that made the face and suppresses it: the part is built as if it were not there. Unsuppress it in the Model tree.",
    ),
    (
        "menu:Rename feature",
        "Rename the feature that made this face.",
        "Finds the feature that made the face and opens its name for typing in the Model tree. Press Enter to keep the new name.",
    ),
    (
        "menu:Show feature in tree",
        "Find the feature that made this face.",
        "Finds the feature that made the face and marks its row in the Model tree. The status line says its name.",
    ),
    (
        "menu:Measure",
        "Measure what is selected.",
        "Opens the Measure tool with the selection, to read lengths, distances, angles and areas.",
    ),
    (
        "menu:Appearance",
        "Change how this looks.",
        "Opens the Appearance window to give the selected body or face a colour or a look such as metal or plastic.",
    ),
    (
        "menu:Isolate",
        "Show only what is selected.",
        "Hides every other body or component so only the selection is seen. Choose Isolate again, or Show all, to bring everything back.",
    ),
    (
        "menu:Chamfer",
        "Bevel the selected edges.",
        "Opens the Chamfer window with the selected edges. Set the distance and press OK to cut them at an angle.",
    ),
    (
        "menu:Select chain",
        "Select the edges that run on smoothly.",
        "Adds the edges that continue this edge without a sharp corner to the selection, so a fillet can go round in one step.",
    ),
    (
        "menu:Move",
        "Move or turn the body.",
        "Opens the Move Body window to shift or rotate the selected body by the distances and angles you type.",
    ),
    (
        "menu:Properties",
        "Show the properties of the selection.",
        "Opens the Properties panel with the name, size and other facts of what is selected.",
    ),
    (
        "menu:Mass properties",
        "Volume, mass and centre of gravity.",
        "Works out the volume, area, mass and centre of gravity of the part and shows them in a window.",
    ),
    (
        "menu:Ground",
        "Hold the component in place.",
        "Fixes the component where it is so the constraints move the other parts and not this one. Choose it again to let it go.",
    ),
    (
        "menu:Suppress",
        "Leave the component out for now.",
        "Takes the component out of the assembly without deleting it. Choose it again to bring it back.",
    ),
    (
        "menu:Open part",
        "Open the part file of this component.",
        "Opens the part the component is a copy of in a tab of its own, where you can change it. The assembly follows the change.",
    ),
    (
        "menu:Mate",
        "Put two faces together.",
        "Starts a Mate constraint with the selected component, to hold a face of it against a face of another part.",
    ),
    (
        "menu:Replace",
        "Put another part in its place.",
        "Opens the Replace window to swap this component for another part file, keeping its position.",
    ),
    (
        "menu:Remove component",
        "Take the component out of the assembly.",
        "Removes this component and the constraints that hold it. Undo brings it back.",
    ),
    (
        "menu:Create sketch",
        "Start a new sketch.",
        "Starts a new 2D sketch. Pick a plane or a flat face to draw on.",
    ),
    (
        "menu:Repeat last",
        "Give the last command again.",
        "Runs the command you gave last once more, for example the last fillet or hole.",
    ),
    (
        "settings:Radial opening",
        "What opens the radial menu.",
        "A right drag that starts on a body, face or edge always opens the ring. Choose whether holding the right button still, or holding the Space key over the view, opens it too.",
    ),
    (
        "radial:Component:Isolate",
        "Show only this component.",
        "Hides every other component so only this one is seen. Choose Isolate again, or Show all, to bring everything back.",
    ),
    (
        "radial:Component:Ground",
        "Hold the component in place.",
        "Fixes the component where it is so the constraints move the other parts and not this one. Choose it again to let it go.",
    ),
    (
        "radial:Component:Hide",
        "Hide this component.",
        "Hides the component in the view. Show all in the right-click menu, or the Model tree, shows it again.",
    ),
    (
        "radial:Component:Mate",
        "Put two faces together.",
        "Starts a Mate constraint with this component, to hold a face of it against a face of another part.",
    ),
    (
        "radial:Component:Suppress",
        "Leave the component out for now.",
        "Takes the component out of the assembly without deleting it. Choose it again to bring it back.",
    ),
    (
        "radial:Component:Open part",
        "Open the part file of this component.",
        "Opens the part the component is a copy of in a tab of its own, where you can change it.",
    ),
    (
        "radial:Component:Measure",
        "Measure this component.",
        "Opens the Measure tool, to read lengths, distances, angles and areas on this component and others.",
    ),
    (
        "radial:Component:Properties",
        "Show the properties of this component.",
        "Opens the Properties panel with the name, place and other facts of the component.",
    ),
    (
        "Print Drawing",
        "Print the drawing sheets to a PDF.",
        "Opens a window where you choose the sheets, the paper, the direction, the margin and the scale, and see how big the drawing comes out. The result is a PDF to send to any printer. A real printer is not driven from here.",
    ),
    (
        "printdrawing:All sheets",
        "Print every sheet of the drawing.",
        "Each sheet gets a page of its own, in the order of the sheets. Use Range to pick only some of them.",
    ),
    (
        "printdrawing:Current sheet",
        "Print only the sheet that is open.",
        "Gives one page with the sheet you are looking at. The other sheets are left out.",
    ),
    (
        "printdrawing:Range",
        "Print the sheets you name.",
        "Type the sheet numbers in the field next to it, like 1-3,5. The first sheet is number 1, and each sheet is printed once.",
    ),
    (
        "printdrawing:Range text",
        "The sheet numbers to print, like 1-3,5.",
        "Numbers are counted from 1. A dash means from and to, a comma starts the next one. A number the drawing does not have gives a message and nothing is printed.",
    ),
    (
        "printdrawing:Paper",
        "Choose the size of the paper.",
        "A4 to A0 are the ISO sizes; Letter, Legal, Tabloid and the ANSI sizes are the American ones. The long side is the one given in the list; Direction turns it.",
    ),
    (
        "printdrawing:Orientation",
        "Choose how the paper is turned.",
        "Auto turns the paper to suit each sheet: wide sheets on landscape paper, tall ones on portrait. Portrait and Landscape force every page the same way.",
    ),
    (
        "printdrawing:Fit",
        "Scale each sheet to fill the page.",
        "Makes the sheet as large as the paper allows inside the margins, without cutting anything off. Lengths are then not true size: the list below says what 100 mm becomes.",
    ),
    (
        "printdrawing:True size",
        "Print at 1:1, so lengths are true.",
        "A length of 100 mm on the sheet is 100 mm on the paper. If the sheet is larger than the paper inside the margins, the edges are cut off and the list below says so.",
    ),
    (
        "printdrawing:Custom scale",
        "Print at a scale you type.",
        "Choose it and type the scale next to it, like 1:2, 2:1, 50% or 0.5. The sheet is centred on the page and cut off at the margins if it does not fit.",
    ),
    (
        "printdrawing:Scale text",
        "The print scale, like 1:2 or 50%.",
        "1:2 prints half size, 2:1 double size. A percentage or a plain number works too: 50% and 0.5 mean the same. The scale must be between 1 % and 10000 %.",
    ),
    (
        "printdrawing:Margin",
        "Room kept free round the page.",
        "Nothing is printed inside the margin, and Fit uses what is left. Set it to what your printer cannot reach, usually 5 to 10 mm.",
    ),
    (
        "printdrawing:Check bar",
        "Add a 100 mm bar to hold a ruler against.",
        "Draws a bar at the bottom of every page that is 100 mm long whatever the scale. Measure it on the paper: if it is not 100 mm, the printer or the print dialog is scaling the page.",
    ),
    (
        "printdrawing:Path",
        "The PDF file to write.",
        "Type a name inside the project folder; .pdf is added if it is missing. The file is not replaced unless you tick the box under it.",
    ),
    (
        "printdrawing:Replace",
        "Replace a PDF of the same name.",
        "Off by default so a printout is not lost by accident. With it on, a file of the same name in the project folder is written over.",
    ),
    (
        "printdrawing:Print",
        "Write the PDF with these choices.",
        "Writes one page for each sheet chosen, with the paper, scale and margin shown above. Lines, text and fills are vector, so the file prints sharp at any size.",
    ),
    (
        "Display",
        "Floor, shadow, reflection, sky and lens.",
        "Opens a window where you put a floor under the model, give it a shadow and a reflection, choose the sky behind it, and set the camera's field of view. Nothing here changes the model.",
    ),
    (
        "display:Perspective",
        "Far things look smaller, as in a photo.",
        "Shows the model as a camera would, so parts farther away look smaller. Use the field of view to choose how strong the effect is.",
    ),
    (
        "display:Orthographic",
        "Parallel lines stay parallel, as in a drawing.",
        "Shows the model without perspective, so equal sizes look equal wherever they are. This is the view for judging shapes and measuring by eye.",
    ),
    (
        "display:Field of view",
        "How wide the camera sees, 10 to 120 degrees.",
        "A small angle is like a zoom lens: flat, with little perspective. A large angle is like a wide lens: it shows more and makes near things look much bigger. Only used in the perspective view.",
    ),
    (
        "display:Floor",
        "Put a floor under the model.",
        "Draws a flat floor at the lowest point of the model. It is only for looking: it is not part of the model and cannot be picked. It is left out when you look from below.",
    ),
    (
        "display:Shadow",
        "Show the shadow of the model on the floor.",
        "Throws the outline of the model onto the floor from the light's direction. This is drawn with a floor, so turning it on shows the floor too.",
    ),
    (
        "display:Shadow strength",
        "How dark the shadow is.",
        "From 0, where the shadow is as light as the floor, to 100 percent, where it is black.",
    ),
    (
        "display:Light direction",
        "Which way the light comes from, seen from above.",
        "The compass direction the light comes from: 0 is from the back (+Y) and 90 from the right (+X). The shadow falls the other way.",
    ),
    (
        "display:Light height",
        "How high the light stands.",
        "The angle of the light above the floor, from 5 to 90 degrees. A low light gives long shadows, a light straight above gives short ones.",
    ),
    (
        "display:Reflection",
        "How much of the model shows in the floor.",
        "From 0, a plain floor, to 100 percent, a mirror. The floor is drawn when this is above zero. The mirror image is the model turned over about the floor.",
    ),
    (
        "display:Sky",
        "The colours behind the model.",
        "Window colours keeps the colours of the look you chose. The others give a studio grey, a clear day or dusk, and also colour the light when you make a realistic picture.",
    ),
    (
        "display:Sky light",
        "How strong the light of the sky is.",
        "Used for realistic pictures made with a generated sky: 1 is the sky's own strength, 0 gives no light from it and 4 gives four times as much.",
    ),
    (
        "display:Close",
        "Close this window.",
        "Closes the Display window. The settings stay as they are.",
    ),
];

/// The tip for a key, if there is one: (short line, longer line).
pub fn tip(key: &str) -> Option<(&'static str, &'static str)> {
    TIPS.iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, s, l)| (*s, *l))
}
