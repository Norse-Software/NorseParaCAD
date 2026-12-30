//! The ribbon: tabs, and under them groups of large and small buttons with a caption each. A button
//! is one thing: the icon and its text together, and the highlight round it takes in both.

use eframe::egui::{
    self, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2,
    vec2,
};

use crate::icons::{Icons, Place, size, state_of};

pub use sf_core::command::{Edition, Tier};

pub struct Item {
    pub label: &'static str,
    pub icon: &'static str,
    pub large: bool,
    /// The key of its tooltip: the label, except in the Sketch tab, where a few names are the
    /// same as those of other tabs (Fillet, Mirror ...) and the tips are the sketch's own.
    pub key: &'static str,
}

/// How one button is to be drawn now: usable or grey (and why not), and pressed in (a tool in
/// use, an option that is on).
#[derive(Clone, Debug)]
pub struct Look {
    pub enabled: bool,
    pub selected: bool,
    pub why_not: Option<String>,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            enabled: true,
            selected: false,
            why_not: None,
        }
    }
}

/// What the ribbon asks of its owner for each button, by label.
pub type Looks<'a> = &'a dyn Fn(&str) -> Look;

pub struct Group {
    pub name: &'static str,
    pub tier: Tier,
    pub items: Vec<Item>,
}

fn big(label: &'static str, icon: &'static str) -> Item {
    Item {
        label,
        icon,
        large: true,
        key: label,
    }
}

/// The Wireframe button: the same in the Sculpt tab and the View tab, with one tip.
fn wire_button() -> Item {
    Item {
        key: "view:Wireframe",
        ..big("Wireframe", "wireframe")
    }
}

/// A button of the Sketch tab, with the key of its tooltip.
fn sk_big(label: &'static str, icon: &'static str, key: &'static str) -> Item {
    Item {
        key,
        ..big(label, icon)
    }
}

fn sk_small(label: &'static str, icon: &'static str, key: &'static str) -> Item {
    Item {
        key,
        ..small(label, icon)
    }
}

fn small(label: &'static str, icon: &'static str) -> Item {
    Item {
        label,
        icon,
        large: false,
        key: label,
    }
}

fn group(name: &'static str, items: Vec<Item>) -> Group {
    Group {
        name,
        tier: Tier::Basic,
        items,
    }
}

fn industrial(name: &'static str, items: Vec<Item>) -> Group {
    Group {
        name,
        tier: Tier::Industrial,
        items,
    }
}

/// The tabs of a kind of document. A part has the old program's five.
pub fn tabs_for(assembly: bool) -> Vec<&'static str> {
    if assembly {
        vec!["File", "Assembly", "Inspect", "Manage", "View"]
    } else {
        vec![
            "File", "3D Model", "Inspect", "Manage", "View", "Sculpt", "Surface", "Design", "Look",
        ]
    }
}

/// The tabs while a sketch is open: those of a part and, at the end of the list (so the numbers
/// of the others stay as they were), the Sketch tab.
pub fn tabs_now(assembly: bool, sketching: bool) -> Vec<&'static str> {
    let mut tabs = tabs_for(assembly);
    if sketching && !assembly {
        tabs.push("Sketch");
    }
    tabs
}

/// The order the tabs are drawn in: the indices of `tabs_for`. The Sculpt, Surface, Design and Sketch
/// tabs are the last ones in the list (so the numbers of the other tabs stay as they were) but are
/// drawn next to 3D Model: Sketch right after it, then Sculpt, Surface and Design.
pub fn tab_order(tabs: &[&str]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..tabs.len()).collect();
    for name in ["Design", "Surface", "Look", "Sculpt", "Sketch"] {
        if let (Some(s), Some(m)) = (
            tabs.iter().position(|t| *t == name),
            tabs.iter().position(|t| *t == "3D Model"),
        ) {
            order.retain(|i| *i != s);
            order.insert(m + 1, s);
        }
    }
    order
}

/// The space each side of a tab's name in the classic tab strip when there is room for it.
pub const TAB_PAD: f32 = crate::theme::space::LG;

/// The least space each side of a tab's name: less and the names would run together.
pub const TAB_PAD_LEAST: f32 = crate::theme::space::SM;

/// The space each side of a tab's name in the classic tab strip, so that the tabs end before the
/// "More buttons" fold and the edge of the window (run 3: at 200 % in 1280x720 the Print tab lay
/// half under "More buttons"). `widths` are the widths of the names, `gap` the space between two
/// tabs and `room` the width the tabs may take. [`TAB_PAD`] when that fits, else as much as fits,
/// never less than [`TAB_PAD_LEAST`]. The second value says whether the tabs fit on one row with
/// it; when they do not, the strip goes on to a second row.
pub fn tab_padding(widths: &[f32], gap: f32, room: f32) -> (f32, bool) {
    let n = widths.len() as f32;
    if widths.is_empty() {
        return (TAB_PAD, true);
    }
    let text: f32 = widths.iter().sum();
    let pad = (room - text - gap * (n - 1.0)) / (2.0 * n);
    (pad.clamp(TAB_PAD_LEAST, TAB_PAD), pad >= TAB_PAD_LEAST)
}

/// The width the "More buttons" button takes in a row (its text and the padding of a button),
/// so the tab strip can keep its room free before it is drawn.
pub fn more_button_width(ui: &Ui) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter()
        .layout_no_wrap("More buttons".to_owned(), font, Color32::WHITE)
        .size()
        .x
        + 2.0 * ui.spacing().button_padding.x
        + 2.0
}

pub fn groups(tab: &str) -> Vec<Group> {
    match tab {
        "File" => vec![
            group(
                "Document",
                vec![
                    big("New", "new"),
                    big("Open", "open"),
                    big("Save", "save"),
                    small("Save As", "save"),
                    small("Save a Copy", "save"),
                    // (here, not in Manage > Parameters: that group has room for two columns of
                    // small buttons, and a third pushed the cutting buttons out of the strip)
                    small("Document Properties", "properties"),
                ],
            ),
            group(
                "Exchange",
                vec![
                    big("Import", "import"),
                    small("Export STEP", "export"),
                    small("Export STL", "export"),
                    small("Export DXF", "export_dxf"),
                    small("Export PNG", "export_png"),
                    small("Print File", "export"),
                ],
            ),
            group(
                "Drawing",
                vec![
                    big("New Drawing", "drawing"),
                    small("Export PDF", "export_pdf"),
                    small("Export SVG", "export_svg"),
                    small("Print Drawing", "export_pdf"),
                ],
            ),
            group(
                "Share",
                vec![
                    big("Pack and Go", "export"),
                    small("References", "place"),
                    small("Document History", "history"),
                    small("Project", "open"),
                ],
            ),
            group(
                "Macros",
                vec![
                    big("Record Macro", "animate"),
                    small("Stop Recording", "stop"),
                    small("Play Macro", "animate"),
                    small("Macros", "code"),
                ],
            ),
            group(
                "Program",
                vec![
                    big("Exit", "exit"),
                    small("Settings", "settings"),
                    small("SpaceMouse", "spacemouse"),
                ],
            ),
        ],
        "3D Model" => vec![
            group("Sketch", vec![big("Start 2D Sketch", "sketch")]),
            group(
                "Create",
                vec![
                    big("Extrude", "extrude"),
                    big("Revolve", "revolve"),
                    small("Sweep", "sweep"),
                    small("Loft", "loft"),
                    small("Import", "import"),
                    small("Box", "box"),
                    small("Cylinder", "cylinder"),
                    small("Sphere", "sphere"),
                    small("Cone", "cone"),
                    small("Coil", "coil"),
                    small("Torus", "torus"),
                    small("Code", "code"),
                    small("Combine", "combine"),
                    small("Catalogue", "catalogue"),
                ],
            ),
            group(
                "Modify",
                vec![
                    big("Hole", "hole"),
                    big("Fillet", "fillet"),
                    small("Chamfer", "chamfer"),
                    small("Shell", "shell"),
                    small("Draft", "draft"),
                    small("Split", "split"),
                    small("Thicken", "thicken"),
                    small("Thread", "thread"),
                    small("Move Body", "move"),
                    small("Rib", "rib"),
                    small("Emboss", "emboss"),
                ],
            ),
            group("Work Features", vec![big("Plane", "plane")]),
            group(
                "Pattern",
                vec![
                    small("Rectangular Pattern", "pattern"),
                    small("Circular Pattern", "pattern_circ"),
                    small("Mirror", "mirror"),
                ],
            ),
            industrial(
                "Sheet Metal",
                vec![
                    big("Sheet Base", "sheet_base"),
                    big("Flange", "flange"),
                    big("Hem", "hem"),
                    big("Bend", "bend"),
                    big("Unfold", "unfold"),
                ],
            ),
            industrial("Joining", vec![big("Weld", "weld")]),
        ],
        // the Sketch tab, grouped as a sketch tab of common parametric CAD: Create, Modify,
        // Pattern, Constrain, Insert, Format and Exit
        "Sketch" => vec![
            group(
                "Create",
                vec![
                    sk_big("Line", "line", "sketch:Line"),
                    sk_big("Rectangle", "rect", "sketch:Rectangle"),
                    sk_big("Circle", "circle", "sketch:Circle"),
                    sk_big("Arc", "arc", "sketch:Arc"),
                    sk_big("Slot", "slot", "sketch:Slot"),
                    sk_big("Project Geometry", "project", "sketch:Project edges"),
                    // the other ways to draw a rectangle, an arc and a circle (and the other
                    // conics) are under the arrows of those buttons, as in common parametric CAD;
                    // Select comes first, where the eye starts
                    sk_small("Select", "select", "sketch:Select"),
                    sk_small("Spline", "spline", "sketch:Spline"),
                    sk_small("Point", "sk_point", "sketch:Point"),
                    sk_small("Polyline", "line", "sketch:Polyline"),
                    sk_small("Polygon", "polygon", "sketch:Polygon"),
                    sk_small("Text", "sk_text", "sketch:Text"),
                ],
            ),
            group(
                "Modify",
                vec![
                    sk_small("Trim", "sk_trim", "sketch:Trim curve"),
                    sk_small("Extend", "sk_extend", "sketch:Extend curve"),
                    sk_small("Split", "sk_split", "sketch:Split curve"),
                    sk_small("Offset", "sk_offset", "sketch:Offset curves"),
                    sk_small("Fillet", "fillet2d", "sketch:Fillet corner"),
                    sk_small("Chamfer", "chamfer", "sketch:Chamfer corner"),
                    sk_small("Move", "move", "sketch:Move curves"),
                    sk_small("Copy", "copy", "sketch:Copy curves"),
                    sk_small("Rotate", "sk_rotate", "sketch:Rotate curves"),
                    sk_small("Scale", "sk_scale", "sketch:Scale curves"),
                    sk_small("Delete", "delete", "sketch:Delete"),
                ],
            ),
            group(
                "Pattern",
                vec![
                    sk_big("Linear Pattern", "pattern", "sketch:Repeat linear"),
                    sk_big("Circular Pattern", "pattern_circ", "sketch:Repeat circular"),
                    sk_small("Mirror", "mirror", "sketch:Mirror curves"),
                ],
            ),
            group(
                "Constrain",
                vec![
                    // one dimension tool on the strip (it picks the kind from what is clicked);
                    // the tools that place one kind are under its arrow
                    sk_big("Dimension", "dimension", "sketch:Dimension"),
                    sk_small("Coincident", "c_coincident", "sketch:Coincident"),
                    sk_small("Collinear", "c_collinear", "sketch:Collinear"),
                    sk_small("Concentric", "c_concentric", "sketch:Concentric"),
                    sk_small("Grounded", "c_fix", "sketch:Fix"),
                    sk_small("Parallel", "c_parallel", "sketch:Parallel"),
                    sk_small("Perpendicular", "c_perpendicular", "sketch:Perpendicular"),
                    sk_small("Horizontal", "c_horizontal", "sketch:Horizontal"),
                    sk_small("Vertical", "c_vertical", "sketch:Vertical"),
                    sk_small("Tangent", "c_tangent", "sketch:Tangent"),
                    sk_small("Equal", "c_equal", "sketch:Equal"),
                    sk_small("Symmetric", "c_symmetric", "sketch:Symmetric"),
                    sk_small("Midpoint", "c_midpoint", "sketch:Midpoint"),
                    sk_small("Point On", "c_pointon", "sketch:Point on curve"),
                ],
            ),
            group(
                "Insert",
                vec![
                    sk_small("Image", "sk_image", "sketch:Image"),
                    sk_small("Import DXF", "import_dxf", "sketch:Import DXF"),
                    sk_small("Export DXF", "export_dxf", "sketch:Export DXF"),
                ],
            ),
            group(
                "Format",
                vec![
                    sk_small("Construction", "construction", "sketch:Construction"),
                    sk_small("Show Grid", "grid", "sketch:Show grid"),
                    sk_small("Snap to Grid", "grid", "sketch:Snap to grid"),
                    sk_small("Free Colour", "free_colour", "sketch:Free colour"),
                    sk_small("Auto-constrain", "auto", "sketch:Auto-constrain"),
                    sk_small("Show Formulas", "dimension", "sketch:Show formulas"),
                ],
            ),
            group(
                "Exit",
                vec![sk_big("Finish Sketch", "finish", "sketch:Finish Sketch")],
            ),
        ],
        "Sculpt" => vec![
            group("Create", vec![big("Create Sculpt", "sculpt_create")]),
            group(
                "Brushes",
                vec![
                    small("Draw", "brush_draw"),
                    small("Smooth", "brush_smooth"),
                    small("Pinch", "brush_pinch"),
                    small("Inflate", "brush_inflate"),
                    small("Flatten", "brush_flatten"),
                    small("Grab", "brush_grab"),
                    small("Mask", "brush_mask"),
                ],
            ),
            group("Layers", vec![big("Layers", "sculpt_layers")]),
            group("Display", vec![wire_button()]),
            group(
                "Stretch",
                vec![
                    big("Heat map", "heat_map"),
                    small("Stretched areas", "stretch_list"),
                    small("Re-bake", "rebake"),
                    small("Retarget", "retarget"),
                    small("Loose anchors", "loose_anchor"),
                    small("Voxel Remesh", "grid"),
                ],
            ),
            group("Frame", vec![big("Resize frame", "resize_frame")]),
            group("Output", vec![big("Health & Export", "health_export")]),
        ],
        // the Look of the document (F14.3): materials, lights, environment and camera, kept in
        // the document and used by the realistic pictures (`lookui.rs`)
        "Look" => vec![
            group(
                "Materials",
                vec![
                    small("Material", "material"),
                    small("Appearance", "appearance"),
                ],
            ),
            group(
                "Scene",
                vec![
                    big("Lights", "render"),
                    big("Environment", "shaded"),
                    big("Camera", "orbit"),
                ],
            ),
            group(
                "Output",
                vec![big("Render", "render"), small("Saved Views", "orbit")],
            ),
        ],
        // surface modelling (F13.6): a tab of its own next to 3D Model, as the 3D Model tab is full
        "Surface" => vec![
            group(
                "Create",
                vec![
                    big("Patch", "loft"),
                    small("Surface Sweep", "sweep"),
                    small("Copy Surface", "mirror"),
                ],
            ),
            group(
                "Modify",
                vec![
                    big("Extend Surface", "thicken"),
                    big("Trim Surface", "split"),
                ],
            ),
            group(
                "Make Solid",
                vec![big("Stitch", "shell"), big("Thicken Surface", "thicken")],
            ),
            // face functions and scaling: the 3D Model tab has no room left for them
            group(
                "Faces",
                vec![
                    small("Delete Face", "face_delete"),
                    small("Move Face", "face_move"),
                    small("Replace Face", "face_replace"),
                    small("Split Face", "face_split"),
                    small("Rotate Face", "face_move"),
                ],
            ),
            group(
                "Transform",
                vec![big("Scale", "scale"), big("Bend Part", "bend")],
            ),
        ],
        // frames, welds, plastic parts and moulds (F13.9, F13.12): a tab of its own, as the 3D Model tab is full
        "Design" => vec![
            industrial(
                "Weld",
                vec![big("Weld Prep", "weld"), small("Weld Report", "bom")],
            ),
            industrial(
                "Frame",
                vec![big("Frame", "sweep"), small("Cut List", "bom")],
            ),
            group(
                "Plastic",
                vec![
                    big("Boss", "cylinder"),
                    big("Rest", "cone"),
                    small("Snap Hook", "bend"),
                    small("Lip", "shell"),
                    small("Groove", "extrude_cut"),
                    small("Vent", "pattern"),
                ],
            ),
            industrial(
                "Mould",
                vec![big("Mould Split", "split"), small("Mould Report", "draft")],
            ),
        ],
        "Assembly" => vec![
            group(
                "Components",
                vec![
                    big("Place", "place"),
                    big("Catalogue", "catalogue"),
                    // (Own Catalogue is in Manage > Parameters, for parts and assemblies: its
                    // wide name here made a column wider and pushed the Joints group out at 100 %)
                    small("Ground", "ground"),
                    small("Move Body", "move"),
                    small("Drag", "move"),
                    small("Flexible", "move"),
                    small("Variant", "params"),
                    small("Adaptive", "scale"),
                ],
            ),
            group(
                "Constrain",
                vec![
                    big("Mate", "c3d_mate"),
                    big("Flush", "c3d_flush"),
                    small("Angle", "c3d_angle"),
                    small("Tangent", "c3d_tangent"),
                    small("Insert", "c3d_insert"),
                    small("Bolt", "catalogue"),
                    small("Parallel", "c3d_flush"),
                    small("Perpendicular", "c3d_angle"),
                    small("Distance", "c3d_mate"),
                    small("Symmetric", "mirror"),
                ],
            ),
            group(
                "Check",
                vec![
                    big("Interference", "interference"),
                    big("Bill of Materials", "bom"),
                    small("Conflicts", "interference"),
                    small("Representations", "orbit"),
                    small("Simplify", "ground"),
                ],
            ),
            group(
                "Arrange",
                vec![
                    small("Pattern", "pattern"),
                    small("Copy", "copy"),
                    small("Mirror Parts", "mirror"),
                ],
            ),
            group(
                "Replace",
                vec![
                    big("Replace", "place"),
                    small("Replace All", "place"),
                    small("Change Size", "params"),
                    small("Similar Part", "place"),
                ],
            ),
            group(
                "Joints",
                vec![
                    big("Joint", "c3d_insert"),
                    small("Gear", "c3d_tangent"),
                    small("Rack", "c3d_insert"),
                    small("Drive", "move"),
                    small("Path", "c3d_tangent"),
                    small("Cam", "c3d_angle"),
                    small("Motion", "animate"),
                ],
            ),
        ],
        "Print" => vec![
            group(
                "Plate",
                vec![sk_big("Print Setup", "place", "print:Print Setup")],
            ),
            group(
                "Arrange",
                vec![sk_big("Lay Flat", "move", "print:Lay Flat")],
            ),
            group(
                "Supports",
                vec![sk_big("Supports", "pattern", "print:Supports")],
            ),
            group(
                "Filament",
                vec![sk_big("Filament", "appearance", "print:Filament")],
            ),
            group(
                "Check",
                vec![sk_big("Print Check", "measure", "print:Print Check")],
            ),
            group(
                "Export",
                vec![
                    sk_big("Export 3MF", "health_export", "print:Export 3MF"),
                    sk_big("Send to Slicer", "export", "print:Send to Slicer"),
                ],
            ),
        ],
        "Inspect" => vec![
            group(
                "Measure",
                vec![
                    big("Measure", "measure"),
                    small("Section Analysis", "section"),
                    small("Interference", "interference"),
                ],
            ),
            group(
                "Properties",
                vec![
                    big("Mass Properties", "mass"),
                    small("Material", "material"),
                    small("Appearance", "appearance"),
                ],
            ),
            group(
                "Analysis",
                vec![
                    big("Stress check", "stress"),
                    small("Draft Analysis", "draft_check"),
                    small("Curvature", "curvature"),
                    small("Min Radius", "min_radius"),
                    small("Wall Thickness", "wall_thickness"),
                    small("Frequencies", "spring"),
                    small("Tolerance Stack", "dim_baseline"),
                ],
            ),
        ],
        "Manage" => vec![
            group(
                "Parameters",
                vec![
                    big("Parameters", "params"),
                    small("Rules", "rule"),
                    small("Scripts", "code"),
                    small("Save Template", "save"),
                    small("Insert Template", "copy"),
                    small("Own Catalogue", "catalogue"),
                    small("Derive Part", "import"),
                ],
            ),
            group(
                "Drawing",
                vec![
                    big("Base View", "view_base"),
                    big("Projected", "view_projected"),
                    small("Section View", "view_section"),
                    small("Detail View", "view_detail"),
                    small("Auxiliary View", "view_aux"),
                ],
            ),
            group(
                "Annotate",
                vec![
                    big("Dimension", "dimension"),
                    small("Angular", "dim_angular"),
                    small("Radius", "dim_radius"),
                    small("Diameter", "dim_diameter"),
                    small("Note", "note"),
                    small("Balloon", "balloon"),
                    small("Parts List", "parts_list"),
                ],
            ),
            group(
                "Marks",
                vec![
                    small("Centre Mark", "centre_mark"),
                    small("Auto Centre Marks", "centre_marks_auto"),
                    small("Centre Line", "centre_line"),
                    small("Hole Note", "hole_note"),
                    small("Chamfer Dimension", "dim_chamfer"),
                    small("Leader Note", "note"),
                ],
            ),
            // Cutting comes before the drawing extras: when the window is too narrow the extras (symbols,
            // tolerances, view options, stacks, tables) are the groups that go into "More buttons", not the
            // cutting buttons, which the CAM work needs in the strip
            industrial(
                "Cutting",
                vec![
                    // machining a part: the operations are under its arrow
                    big("Machining", "toolpath"),
                    small("Sheet", "sheet"),
                    small("Tool", "tool"),
                    small("Nest", "nest"),
                    small("Toolpath", "toolpath"),
                    small("G-code", "gcode"),
                ],
            ),
            // (one large button each, with the others under its arrow: the tab has no room for
            // eleven buttons more)
            group("Symbols", vec![big("Surface Texture", "surface_texture")]),
            group("GD&T", vec![big("Feature Frame", "gdt_frame")]),
            group("View Options", vec![big("Broken View", "view_break")]),
            group(
                "Stacks",
                vec![
                    small("Baseline", "dim_baseline"),
                    small("Chain", "dim_chain"),
                    small("Ordinate", "dim_ordinate"),
                ],
            ),
            group(
                "Tables",
                vec![
                    small("Hole Table", "table_holes"),
                    small("Revision Table", "table_revisions"),
                    small("Custom Table", "table_custom"),
                    small("Import Table", "table_custom"),
                    small("Edit Table", "table_custom"),
                ],
            ),
        ],
        _ => vec![
            group(
                "Orientation",
                vec![
                    big("Fit", "fit"),
                    small("Front", "front"),
                    small("Top", "top"),
                    small("Right", "right"),
                    small("Iso", "iso"),
                    small("Saved Views", "orbit"),
                ],
            ),
            group(
                "Appearance",
                vec![
                    big("Show edges", "shaded_edges"),
                    wire_button(),
                    small("Dark theme", "eye_off"),
                    small("Light theme", "eye"),
                    small("Section", "section"),
                    small("Visual Style", "shaded"),
                ],
            ),
            group(
                "Picture",
                vec![big("Render", "render"), big("Animate", "animate")],
            ),
            group(
                "Interface",
                vec![
                    big("Bigger", "zoom"),
                    big("Smaller", "search"),
                    big("Reset size", "fit"),
                    small("Properties panel", "properties"),
                    small("Agent panel", "agent"),
                    small("SpaceMouse", "spacemouse"),
                    small("Edition", "settings"),
                    small("Settings", "settings"),
                    small("Keyboard shortcuts", "help"),
                    small("About", "help"),
                ],
            ),
        ],
    }
}

// ------------------------------------------------------------------ drawing a button

fn flat(label: &str) -> String {
    label.replace('\n', " ")
}

/// What the ribbon knows about the pointer since its content last changed.
#[derive(Clone, Copy, Default)]
struct HoverQuiet {
    key: (usize, bool),
    at: Option<egui::Pos2>,
    quiet: bool,
}

/// Called once a frame with what the ribbon shows (the number of the tab, and whether a sketch is
/// open). When that changes under a pointer that is not moving (the click on Start 2D Sketch left
/// it over the first button of the new tab), the buttons are not drawn in the hover colour until
/// the pointer moves, so the only button lit is the one that is on.
pub fn note_content(ctx: &egui::Context, key: (usize, bool)) {
    let id = egui::Id::new("ribbon-hover-quiet");
    let now = ctx.input(|i| i.pointer.latest_pos());
    let mut st: HoverQuiet = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if st.key != key {
        st = HoverQuiet {
            key,
            at: now,
            quiet: true,
        };
    } else if st.quiet && now != st.at {
        st.quiet = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

/// Whether the ribbon is waiting for the pointer to move before it lights buttons by hover.
pub fn hover_quiet(ctx: &egui::Context) -> bool {
    let st: HoverQuiet = ctx
        .data(|d| d.get_temp(egui::Id::new("ribbon-hover-quiet")))
        .unwrap_or_default();
    st.quiet
}

/// The ground of a ribbon button: (fill, edge), or `None` for none. The buttons are ghosts: no
/// ground at rest; under the pointer (or with the keyboard focus) they rise (the raised fill with
/// the pearl edge); pressed, the pressed fill; a button whose dialog is open or whose tool is in
/// use keeps the soft accent (`theme` `accent_soft`).
pub fn button_ground(
    t: &crate::theme::Tokens,
    pressed: bool,
    hovered: bool,
    selected: bool,
) -> Option<(Color32, Stroke)> {
    use crate::theme::stroke::HAIRLINE;
    if pressed {
        Some((t.pressed, Stroke::new(HAIRLINE, t.border_strong)))
    } else if hovered {
        Some((t.raised, Stroke::new(HAIRLINE, t.pearl)))
    } else if selected {
        Some((t.accent_soft, Stroke::NONE))
    } else {
        None
    }
}

/// How a button is to look: highlighted, pressed, or as it lies.
fn back(ui: &Ui, r: &egui::Response, selected: bool, rect: Rect) {
    let t = crate::theme::tokens_of(ui);
    // pressed only while the mouse button is down (a press whose release went elsewhere, to a
    // window that opened, must not leave the button drawn pressed)
    let pressed = r.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_down());
    let hovered = (r.hovered() && !hover_quiet(ui.ctx())) || r.has_focus();
    let Some((fill, stroke)) = button_ground(&t, pressed, hovered, selected) else {
        return;
    };
    ui.painter().rect(
        rect,
        crate::theme::radius::MD,
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
}

fn text_colour(ui: &Ui, enabled: bool) -> Color32 {
    if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    }
}

/// Room for a button, with an id of its own made from its name: keyboard focus and the like stay
/// with the button, not with the place in the row (the same place in another tab is another
/// button, and must not be lit because the one before it had the focus).
fn button_space(ui: &mut Ui, size: Vec2, key: &str, sense: Sense) -> (Rect, egui::Response) {
    let (_, rect) = ui.allocate_space(size);
    let id = ui.id().with(("ribbon-button", key));
    (rect, ui.interact(rect, id, sense))
}

/// A large button: the icon, and the text under it, in one highlighted box. Two lines of text are
/// allowed (`Start\n2D Sketch`). A button with a drop-down has its arrow right after its last
/// line, the two centred together ([`arrow_centre`]).
pub fn large_button(ui: &mut Ui, icons: &mut Icons, item: &Item, look: &Look) -> egui::Response {
    let (icon, label, enabled, selected) = (item.icon, item.label, look.enabled, look.selected);
    let font = FontId::proportional(size::CAPTION);
    let text = LargeText::of(ui, item);
    let height = size::LARGE_BUTTON_HEIGHT;
    let (rect, r) = button_space(
        ui,
        vec2(text.width, height),
        item.key,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    r.widget_info(|| {
        if selected {
            WidgetInfo::selected(WidgetType::Button, enabled, true, flat(label))
        } else {
            WidgetInfo::labeled(WidgetType::Button, enabled, flat(label))
        }
    });
    if ui.is_rect_visible(rect) {
        if enabled {
            back(ui, &r, selected, rect);
        }
        let ir = Rect::from_min_size(
            pos2(rect.center().x - size::BIG / 2.0, rect.top() + ICON_TOP),
            Vec2::splat(size::BIG),
        );
        icons.paint(
            ui,
            icon,
            ir,
            Place::Large,
            state_of(enabled, selected, r.hovered()),
        );
        let last = text.lines.len().saturating_sub(1);
        let mut y = ir.bottom() + TEXT_GAP;
        for (i, (l, _)) in text.lines.iter().enumerate() {
            // the last line of a button with an arrow moves left by half the arrow's room
            let x = if i == last && text.arrow {
                rect.center().x - ARROW_ROOM / 2.0
            } else {
                rect.center().x
            };
            ui.painter().text(
                pos2(x, y),
                Align2::CENTER_TOP,
                l,
                font.clone(),
                text_colour(ui, enabled),
            );
            y += text.line_h;
        }
    }
    crate::tips::on(r, item.key, label, look.why_not.as_deref())
}

/// The least room a large button gives beside its icon, both sides together: 20 (it was 26; a
/// short name such as Hole or Weld had a wide empty box, and the 6 points went to the small-button
/// columns, whose names touched the next column).
const LARGE_SIDE: f32 = 20.0;

/// The room of a drop-down's arrow after the last line of a large button: a gap and the arrow.
const ARROW_ROOM: f32 = 11.0;

/// The space above the icon of a large button, and between the icon and its text.
const ICON_TOP: f32 = 6.0;
const TEXT_GAP: f32 = 3.0;

/// The text of a large button laid out: its lines with their widths, the height of a line,
/// whether an arrow follows the last line, and the width of the button.
struct LargeText {
    lines: Vec<(String, f32)>,
    line_h: f32,
    arrow: bool,
    width: f32,
}

impl LargeText {
    fn of(ui: &Ui, item: &Item) -> LargeText {
        let font = FontId::proportional(size::CAPTION);
        let measure = |l: &str| {
            ui.painter()
                .layout_no_wrap(l.to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        };
        let arrow = !drops(item).is_empty();
        // the widest line, the arrow counted after the last one
        let widest_of = |lines: &[(String, f32)]| {
            let last = lines.len().saturating_sub(1);
            lines
                .iter()
                .enumerate()
                .map(|(i, (_, w))| {
                    if i == last && arrow {
                        w + ARROW_ROOM
                    } else {
                        *w
                    }
                })
                .fold(0.0, f32::max)
        };
        let split = |text: &str| -> Vec<(String, f32)> {
            text.lines().map(|l| (l.to_owned(), measure(l))).collect()
        };
        let mut lines = split(&wrap_two(item.label));
        // a button with an arrow breaks its label where the button is narrowest with the arrow
        // after the last line ("Start 2D / Sketch" rather than "Start / 2D Sketch"), so the
        // arrow costs the ribbon no width
        if arrow && lines.len() == 2 && !item.label.contains('\n') {
            for (i, _) in item.label.char_indices().filter(|(_, c)| *c == ' ') {
                let other = split(&format!("{}\n{}", &item.label[..i], &item.label[i + 1..]));
                if widest_of(&other) < widest_of(&lines) {
                    lines = other;
                }
            }
        }
        let line_h = ui
            .painter()
            .layout_no_wrap("Ag\nAg".to_owned(), font.clone(), Color32::WHITE)
            .size()
            .y
            / 2.0;
        // the arrow may take the button's own padding: a line with its arrow needs no more than
        // the room it fills, so the arrow costs the ribbon no width where the padding holds it
        let plain = lines.iter().map(|l| l.1).fold(0.0, f32::max);
        let width = (plain + BUTTON_PAD)
            .max(widest_of(&lines))
            .max(size::BIG + LARGE_SIDE);
        LargeText {
            lines,
            line_h,
            arrow,
            width,
        }
    }
}

/// Where the arrow of a large button's drop-down is drawn: right after its last line, on the
/// line's middle (it was in the corner of the button, under or over the end of a second line).
fn arrow_centre(ui: &Ui, item: &Item, rect: Rect) -> egui::Pos2 {
    let text = LargeText::of(ui, item);
    let n = text.lines.len().max(1) as f32;
    let last_w = text.lines.last().map_or(0.0, |l| l.1);
    let y = rect.top() + ICON_TOP + size::BIG + TEXT_GAP + (n - 0.5) * text.line_h;
    let x = rect.center().x - ARROW_ROOM / 2.0 + last_w / 2.0 + ARROW_ROOM - 3.5;
    pos2(x, y)
}

/// Break a long label over two lines at the space nearest the middle, if it has no break yet.
fn wrap_two(label: &str) -> String {
    if label.contains('\n') || label.chars().count() <= 8 {
        return label.to_owned();
    }
    let mid = label.chars().count() / 2;
    let split = label
        .char_indices()
        .filter(|(_, c)| *c == ' ')
        .min_by_key(|(i, _)| i.abs_diff(mid));
    match split {
        Some((i, _)) => format!("{}\n{}", &label[..i], &label[i + 1..]),
        None => label.to_owned(),
    }
}

/// A small button: a small icon and the text beside it, in one highlighted box.
pub fn small_button(
    ui: &mut Ui,
    icons: &mut Icons,
    item: &Item,
    width: f32,
    look: &Look,
) -> egui::Response {
    let (icon, label, enabled, selected) = (item.icon, item.label, look.enabled, look.selected);
    let font = FontId::proportional(size::CAPTION);
    let h = size::SMALL_BUTTON_HEIGHT;
    let (rect, r) = button_space(
        ui,
        vec2(width, h),
        item.key,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    r.widget_info(|| {
        if selected {
            WidgetInfo::selected(WidgetType::Button, enabled, true, flat(label))
        } else {
            WidgetInfo::labeled(WidgetType::Button, enabled, flat(label))
        }
    });
    if ui.is_rect_visible(rect) {
        if enabled {
            back(ui, &r, selected, rect);
        }
        let ir = Rect::from_min_size(
            pos2(
                rect.left() + SMALL_INSET,
                rect.center().y - size::SMALL / 2.0,
            ),
            Vec2::splat(size::SMALL),
        );
        icons.paint(
            ui,
            icon,
            ir,
            Place::Small,
            state_of(enabled, selected, r.hovered()),
        );
        ui.painter().text(
            pos2(ir.right() + SMALL_TEXT_GAP, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            text_colour(ui, enabled),
        );
    }
    crate::tips::on(r, item.key, label, look.why_not.as_deref())
}

/// An icon with no text, for the quick-access bar. It still has a name and a tooltip.
pub fn icon_button(
    ui: &mut Ui,
    icons: &mut Icons,
    icon: &str,
    name: &str,
    enabled: bool,
) -> egui::Response {
    icon_button_why(ui, icons, icon, name, enabled, None)
}

/// An icon button that says why it is grey.
pub fn icon_button_why(
    ui: &mut Ui,
    icons: &mut Icons,
    icon: &str,
    name: &str,
    enabled: bool,
    why_not: Option<&str>,
) -> egui::Response {
    let side = 24.0;
    let (rect, r) = ui.allocate_exact_size(
        Vec2::splat(side),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    if ui.is_rect_visible(rect) {
        if enabled {
            back(ui, &r, false, rect);
        }
        let ir = Rect::from_center_size(rect.center(), Vec2::splat(size::QUICK));
        icons.paint(
            ui,
            icon,
            ir,
            Place::Quick,
            state_of(enabled, false, r.hovered()),
        );
    }
    crate::tips::on(r, name, name, why_not)
}

/// The room a button gives its text beyond the text itself, across: 14 points at the old 11-point
/// captions, 6 at the 12-point ones, so the tabs keep fitting a 1400-point window at 100 %.
const BUTTON_PAD: f32 = 6.0;

/// A small button's room before its icon, between the icon and the text, and after the text. The
/// column was 2 points narrower than what was drawn in it (3 + 17 + 5 + text in text + 17 + 6), so
/// the widest name ran past its own hover ground and touched the next column's icon (run 3:
/// "the small-button columns nearly touch"); now the parts add up to the column's width.
const SMALL_INSET: f32 = 2.0;
const SMALL_TEXT_GAP: f32 = 4.0;
const SMALL_END: f32 = 3.0;

fn column_width(ui: &Ui, labels: &[&str]) -> f32 {
    let font = FontId::proportional(size::CAPTION);
    labels
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap((*l).to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0, f32::max)
        + SMALL_INSET
        + size::SMALL
        + SMALL_TEXT_GAP
        + SMALL_END
}

/// The width a large button takes (the same as `large_button` allocates).
fn large_width(ui: &Ui, item: &Item) -> f32 {
    LargeText::of(ui, item).width
}

/// The drop-down under a large button, as (label, icon): the other work features. They are not in
/// the strip (the 3D Model tab has no room for them), and they are buttons like the others: the
/// same names, tips and windows.
pub fn drop_down(label: &str) -> &'static [(&'static str, &'static str)] {
    match label {
        "Plane" => &[
            ("Plane from 3 Points", "plane"),
            ("Angle Plane", "plane"),
            ("Tangent Plane", "plane"),
            ("Mid-plane", "plane"),
            ("Work Axis", "work_axis"),
            ("Work Point", "work_point"),
            ("UCS", "ucs"),
        ],
        // the rest of the sheet-metal tools: the group has no room for more buttons
        "Flange" => &[
            ("Contour Flange", "flange"),
            ("Corner", "flange"),
            ("Cut-out", "bend"),
            ("Sheet Cut", "bend"),
            ("Form", "unfold"),
        ],
        "Sheet Base" => &[
            ("Convert to Sheet Metal", "sheet_base"),
            ("Sheet Styles", "sheet_base"),
        ],
        // the Sketch tab: the other ways to draw each shape are under its button, as in common
        // parametric CAD (two-point rectangle on the button, the centre rectangle under it; the
        // centre-and-ends arc on the button, the three-point and tangent arcs under it; the
        // circle on the button, the ellipse and the other conic sections under it)
        "Rectangle" => &[("Centre Rectangle", "rect_centre")],
        "Arc" => &[
            ("3-Point Arc", "sk_arc3"),
            ("Tangent Arc", "sk_arc_tangent"),
        ],
        // the slot on the button joins the centres of its two ends; the others are given by their
        // outermost points or their middle, or are bent round an arc
        "Slot" => &[
            ("Overall Slot", "sk_slot_overall"),
            ("Centre-Point Slot", "sk_slot_centre"),
            ("3-Point Arc Slot", "sk_slot_arc3"),
            ("Centre-Point Arc Slot", "sk_slot_arc_centre"),
        ],
        "Circle" => &[
            ("Ellipse", "ellipse"),
            ("Elliptic Arc", "sk_elliptic_arc"),
            ("Parabola", "sk_parabola"),
            ("Hyperbola", "sk_hyperbola"),
        ],
        // a sketch in space starts where a flat one does
        "Start 2D Sketch" => &[("Start 3D Sketch", "sketch")],
        // the rest of the symbols, the datums and the view options of a drawing
        "Surface Texture" => &[
            ("Weld Symbol", "weld_symbol"),
            ("Edge Symbol", "edge_symbol"),
        ],
        "Feature Frame" => &[
            ("Datum Feature", "datum_feature"),
            ("Datum Target", "datum_target"),
        ],
        // machining a part: setup, tools, the operations, simulation and the post-processor
        "Machining" => &crate::machineui::ENTRIES,
        "Broken View" => &[
            ("Crop View", "view_crop"),
            ("Broken-out Section", "view_brokenout"),
            ("Shading", "view_shading"),
            ("Exploded View", "view_exploded"),
            ("Hatching", "view_brokenout"),
            ("Section Parts", "view_brokenout"),
            ("Edge Display", "view_shading"),
            // the flat pattern with its bend table, and the assembly steps (`presentspecs`)
            ("Flat Pattern View", "unfold"),
            ("Bend Table", "table_holes"),
            ("Assembly Steps", "view_exploded"),
        ],
        _ => &[],
    }
}

/// The tools under the arrow of the Sketch tab's Dimension button: each places one kind of
/// dimension (the button itself picks the kind from what is clicked). The Dimension button of a
/// drawing has no arrow, so these go by the button's tip key, not its label.
pub const DIMENSION_ENTRIES: &[(&str, &str)] = &[
    ("Diameter", "dimension"),
    ("Angle", "sk_dim_angle"),
    ("Radius", "sk_dim_radius"),
    ("Arc Length", "sk_dim_arclen"),
    ("Symmetric Dim", "sk_dim_sym"),
];

/// The entries under the arrow of a button: those of `drop_down` by its label, and the
/// dimension tools under the Sketch tab's Dimension button.
pub fn drops(item: &Item) -> &'static [(&'static str, &'static str)] {
    if item.key == "sketch:Dimension" {
        DIMENSION_ENTRIES
    } else {
        drop_down(item.label)
    }
}

/// The entries under the arrow of a button of the Sketch tab (none for the other tabs), for the
/// menu "More buttons".
fn sketch_drops(tab: &str, item: &Item) -> &'static [(&'static str, &'static str)] {
    if tab == "Sketch" { drops(item) } else { &[] }
}

/// The tip key of the little arrow that opens a drop-down.
pub const DROP_KEY: &str = "Work features menu";

/// The tip key of the arrow under the Flange and Sheet Base buttons.
pub const SHEET_DROP_KEY: &str = "Sheet metal menu";

/// The tip key of the arrow under Start 2D Sketch.
pub const SKETCH_DROP_KEY: &str = "Sketch menu";

/// The tip key of the arrow under Circle in the Sketch tab (the ellipse and the other conic
/// sections).
pub const CONIC_DROP_KEY: &str = "Conics menu";

/// The tip key of the arrow under Rectangle in the Sketch tab (the centre rectangle).
pub const RECT_DROP_KEY: &str = "Rectangle menu";

/// The tip key of the arrow under Slot in the Sketch tab (the other kinds of slot).
pub const SLOT_DROP_KEY: &str = "Slot menu";

/// The tip key of the arrow under Arc in the Sketch tab (the three-point and tangent arcs).
pub const ARC_DROP_KEY: &str = "Arc menu";

/// The tip key of the arrow under Dimension in the Sketch tab (the tools that place one kind of
/// dimension).
pub const DIMENSION_DROP_KEY: &str = "Dimension menu";

/// The tip keys of the arrows under Surface Texture, Feature Frame and Broken View.
pub const SYMBOLS_DROP_KEY: &str = "Symbols menu";
pub const TOLERANCE_DROP_KEY: &str = "Tolerance menu";
pub const VIEW_OPTIONS_DROP_KEY: &str = "View options menu";

/// The tip key of an entry of a drop-down: its label, or the key of the sketch tool it is.
pub fn drop_entry_key(label: &'static str) -> &'static str {
    match label {
        "Parabola" => "sketch:Parabola",
        "Hyperbola" => "sketch:Hyperbola",
        "Ellipse" => "sketch:Ellipse",
        "Elliptic Arc" => "sketch:Elliptic arc",
        "Centre Rectangle" => "sketch:Centre rectangle",
        "3-Point Arc" => "sketch:Arc through 3 points",
        "Tangent Arc" => "sketch:Tangent arc",
        "Overall Slot" => "sketch:Overall slot",
        "Centre-Point Slot" => "sketch:Centre-point slot",
        "3-Point Arc Slot" => "sketch:Three-point arc slot",
        "Centre-Point Arc Slot" => "sketch:Centre-point arc slot",
        "Diameter" => "sketch:Diameter",
        "Angle" => "sketch:Angle",
        "Radius" => "sketch:Radius",
        "Arc Length" => "sketch:Arc length",
        "Symmetric Dim" => "sketch:Symmetric dimension",
        l => l,
    }
}

/// The tip key of the arrow of a button's drop-down.
pub fn drop_key(label: &str) -> &'static str {
    match label {
        "Flange" | "Sheet Base" => SHEET_DROP_KEY,
        "Start 2D Sketch" => SKETCH_DROP_KEY,
        "Circle" => CONIC_DROP_KEY,
        "Rectangle" => RECT_DROP_KEY,
        "Arc" => ARC_DROP_KEY,
        "Slot" => SLOT_DROP_KEY,
        "Dimension" => DIMENSION_DROP_KEY,
        "Surface Texture" => SYMBOLS_DROP_KEY,
        "Feature Frame" => TOLERANCE_DROP_KEY,
        "Broken View" => VIEW_OPTIONS_DROP_KEY,
        "Machining" => crate::machineui::DROP_KEY,
        _ => DROP_KEY,
    }
}

/// The arrow at the foot of a large button that opens its drop-down, and the drop-down. Returns the
/// label of the entry that was pressed.
fn drop_arrow(
    ui: &mut Ui,
    icons: &mut Icons,
    main: &egui::Response,
    item: &Item,
    looks: Looks,
) -> Option<&'static str> {
    let entries = drops(item);
    // a small target round the arrow, inside the button
    let rect = Rect::from_center_size(arrow_centre(ui, item, main.rect), vec2(13.0, 13.0))
        .intersect(main.rect);
    let r = ui.interact(rect, main.id.with("drop"), Sense::click());
    let name = format!("{} menu", item.label);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
    let ink = text_colour(ui, true);
    let c = rect.center();
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos2(c.x - 3.5, c.y - 2.0),
            pos2(c.x + 3.5, c.y - 2.0),
            pos2(c.x, c.y + 2.5),
        ],
        ink,
        Stroke::NONE,
    ));
    let mut pressed = None;
    let labels: Vec<&str> = entries.iter().map(|e| e.0).collect();
    let w = column_width(ui, &labels);
    // a press of the mouse wheel on an entry opens its long tip: only a click outside (or the
    // click that chooses an entry) closes the list
    egui::Popup::menu(&r)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            for (label, icon) in entries {
                let it = Item {
                    label,
                    icon,
                    large: false,
                    key: drop_entry_key(label),
                };
                if small_button(ui, icons, &it, w, &looks(label)).clicked() {
                    pressed = Some(*label);
                    ui.close();
                }
            }
        });
    crate::tips::on(r, drop_key(item.label), name.as_str(), None);
    pressed
}

/// The width a group takes when it is drawn in full: its large buttons, its columns of three small
/// ones, the spaces between them and the gap after the group.
fn group_width(ui: &Ui, g: &Group) -> f32 {
    // a caption wider than the buttons gives the group its width: it is never drawn into the next one
    content_width(ui, g).max(caption_span(ui, g.name)) + GROUP_GAP
}

/// The width of a group's buttons side by side: its large buttons, its columns of three small
/// ones and the spaces between them.
fn content_width(ui: &Ui, g: &Group) -> f32 {
    let mut w = 0.0;
    let mut parts = 0;
    for it in g.items.iter().filter(|i| i.large) {
        w += large_width(ui, it);
        parts += 1;
    }
    let smalls: Vec<&Item> = g.items.iter().filter(|i| !i.large).collect();
    for col in smalls.chunks(3) {
        w += column_width(ui, &col.iter().map(|i| i.label).collect::<Vec<_>>());
        parts += 1;
    }
    w + ITEM_GAP * (parts as f32 - 1.0).max(0.0)
}

/// The space between the buttons (and columns) of a group.
const ITEM_GAP: f32 = crate::theme::space::XS;

/// The width of a group's caption.
fn caption_width(ui: &Ui, name: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(
            name.to_owned(),
            FontId::proportional(size::GROUP),
            Color32::WHITE,
        )
        .size()
        .x
}

/// The width a group's caption needs: its text, and on a card of its own (the floating layout)
/// [`crate::floating::CAPTION_SIDE_ROOM`] at each side, so a card as narrow as its caption does not
/// put the text against the card's edges.
fn caption_span(ui: &Ui, name: &str) -> f32 {
    let room = if cards_this_pass(ui.ctx()) {
        2.0 * crate::floating::CAPTION_SIDE_ROOM
    } else {
        0.0
    };
    caption_width(ui, name) + room
}

/// The space between the buttons of a group and its caption.
const CAPTION_GAP: f32 = crate::theme::space::SM;

/// The height of a group caption's text.
fn caption_height(ui: &Ui) -> f32 {
    ui.painter()
        .layout_no_wrap(
            "Ag".to_owned(),
            FontId::proportional(size::GROUP),
            Color32::WHITE,
        )
        .size()
        .y
}

/// Draw one group: its large buttons, its columns of small ones, the caption under it and the thin
/// line after it. The label of a button that was pressed goes to `pressed`.
fn draw_group(
    ui: &mut Ui,
    icons: &mut Icons,
    g: &Group,
    looks: Looks,
    pressed: &mut Option<&'static str>,
    extra: f32,
    line: bool,
) {
    let resp = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(ITEM_GAP, 0.0);
        let caption_w = caption_span(ui, g.name);
        ui.set_min_width(caption_w);
        // a caption wider than the buttons: the buttons are centred over it, as the caption is
        // centred under the group (they were at the group's left edge, the caption not under them)
        let pad = ((caption_w - content_width(ui, g)) / 2.0).max(0.0);
        ui.horizontal_top(|ui| {
            // as high as a large button whatever is in the group, so every caption is on one
            // line (a group of small buttons only had its caption 6 points higher)
            ui.set_min_height(size::LARGE_BUTTON_HEIGHT);
            if pad > 0.0 {
                ui.add_space(pad);
            }
            let (large, smalls): (Vec<&Item>, Vec<&Item>) = g.items.iter().partition(|i| i.large);
            for it in large {
                let main = large_button(ui, icons, it, &looks(it.label));
                if main.clicked() {
                    *pressed = Some(it.label);
                }
                if !drops(it).is_empty()
                    && let Some(l) = drop_arrow(ui, icons, &main, it, looks)
                {
                    *pressed = Some(l);
                }
            }
            for col in smalls.chunks(3) {
                let w = column_width(ui, &col.iter().map(|i| i.label).collect::<Vec<_>>());
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
                    for it in col {
                        if small_button(ui, icons, it, w, &looks(it.label)).clicked() {
                            *pressed = Some(it.label);
                        }
                    }
                });
            }
        });
        // room for the caption under the buttons, so the group (and with it the ribbon panel)
        // is as high as the caption's bottom edge: a caption drawn below the layout is cut off
        ui.add_space(CAPTION_GAP + caption_height(ui));
    });
    let r = resp.response.rect;
    let carded = note_group(ui.ctx(), r);
    // the caption under the group, centred, in the weak colour
    let name = g.name;
    let galley = ui.painter().layout_no_wrap(
        name.to_owned(),
        FontId::proportional(size::GROUP),
        ui.visuals().weak_text_color(),
    );
    let caption = Rect::from_center_size(
        pos2(r.center().x, r.bottom() - galley.size().y / 2.0),
        galley.size(),
    );
    ui.painter()
        .galley(caption.min, galley, Color32::PLACEHOLDER);
    // the caption is a name in the accessibility tree too, so a screen reader can say which group a button is in
    let named = ui.interact(caption, ui.id().with(("group", g.name)), Sense::hover());
    named.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, name));
    // a thin line between groups, in the middle of the gap after the group (on cards the edges
    // of the cards part the groups: no line; the place of everything is the same). The last group
    // of the row has none (it parted nothing: a stray line at the end of the ribbon)
    if !carded && line {
        let x = r.right() + crate::theme::space::SM + extra / 2.0;
        ui.painter().line_segment(
            [
                pos2(x, r.top() + crate::theme::space::XS),
                pos2(x, r.bottom()),
            ],
            Stroke::new(
                crate::theme::stroke::HAIRLINE,
                crate::theme::tokens_of(ui).border,
            ),
        );
    }
    ui.add_space(GROUP_AIR + extra);
}

/// The groups drawn in one pass while the floating layout puts each on a card of its own (the C
/// design): the pass they belong to (counted from 1: 0 is none) and the rectangle of each group (its buttons and caption,
/// without the gap after it), in the order they were drawn.
#[derive(Clone, Default)]
struct GroupCards {
    pass: u64,
    rects: Vec<Rect>,
}

fn group_cards_id() -> egui::Id {
    egui::Id::new("ribbon-group-cards")
}

/// Ask for the groups drawn in this pass to be put on cards (the floating layout calls it before
/// it draws the groups): they are drawn in the same places, without the thin lines between them,
/// and [`group_rects`] gives their rectangles. Only for the pass it is called in, so the classic
/// ribbon, which never calls it, is drawn as it always was.
pub(crate) fn cards_round_groups(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr() + 1;
    ctx.data_mut(|d| {
        d.insert_temp(
            group_cards_id(),
            GroupCards {
                pass,
                rects: Vec::new(),
            },
        )
    });
}

/// Whether this pass puts the groups on cards (the floating layout asked for it).
fn cards_this_pass(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr() + 1;
    ctx.data(|d| {
        d.get_temp::<GroupCards>(group_cards_id())
            .is_some_and(|c| c.pass == pass)
    })
}

/// Note a drawn group's rectangle when this pass puts the groups on cards; whether it does.
fn note_group(ctx: &egui::Context, r: Rect) -> bool {
    let pass = ctx.cumulative_pass_nr() + 1;
    ctx.data_mut(
        |d| match d.get_temp_mut_or_default::<GroupCards>(group_cards_id()) {
            c if c.pass == pass => {
                c.rects.push(r);
                true
            }
            _ => false,
        },
    )
}

/// The rectangles of the groups put on cards in this pass (or, between passes, in the pass just
/// ended): the buttons and the caption of each group, in the order drawn. Empty when the groups
/// were not put on cards (the classic ribbon).
pub fn group_rects(ctx: &egui::Context) -> Vec<Rect> {
    let pass = ctx.cumulative_pass_nr() + 1;
    ctx.data(|d| d.get_temp::<GroupCards>(group_cards_id()))
        .filter(|c| c.pass > 0 && c.pass + 1 >= pass && c.pass <= pass)
        .map(|c| c.rects)
        .unwrap_or_default()
}

/// The most air that is added between groups when the window is wider than the groups need.
pub const MOST_EXTRA_AIR: f32 = 14.0;

/// The air added after each group but the last: what is left of `room` shared out between the
/// gaps, never more than [`MOST_EXTRA_AIR`]. A window that is only just wide enough adds none.
pub fn spare_air(used: f32, room: f32, groups: usize) -> f32 {
    if groups < 2 {
        return 0.0;
    }
    ((room - used) / (groups as f32 - 1.0)).clamp(0.0, MOST_EXTRA_AIR)
}

/// The group of a tab that stays at the right edge whatever the width of the window (the Sketch
/// tab's Exit group: Finish Sketch is never out of reach).
pub fn pinned(tab: &str) -> Option<&'static str> {
    (tab == "Sketch").then_some("Exit")
}

/// Buttons of the 3D Model tab that only industry or specialists use. The "Everyday tools"
/// edition leaves them out; "Everything" shows them. (Whole groups are marked with
/// `industrial`; these are single buttons inside groups that ordinary people also use.)
pub const ADVANCED_3D: &[&str] = &[
    "Coil",
    "Torus",
    "Code",
    "Catalogue",
    "Draft",
    "Split",
    "Thread",
];

/// Whether the tab is left out of the "Everyday tools" edition.
pub fn tab_is_advanced(tab: &str) -> bool {
    tab == "Sculpt" || tab == "Look"
}

/// The groups of a tab as the edition shows them: industrial groups and advanced buttons are
/// left out of the Basic edition.
pub fn edition_groups(tab: &str, edition: Edition) -> Vec<Group> {
    crate::ribboncustom::apply(
        tab,
        edition_groups_plain(tab, edition),
        &crate::ribboncustom::current(),
    )
}

/// The same as [`edition_groups`] before the person's own changes (hidden commands, Quick
/// access): what the command search lists.
pub fn edition_groups_plain(tab: &str, edition: Edition) -> Vec<Group> {
    groups(tab)
        .into_iter()
        .filter(|g| edition.shows(g.tier))
        .map(|mut g| {
            if tab == "3D Model" && edition == Edition::Basic {
                g.items.retain(|i| !ADVANCED_3D.contains(&i.label));
            }
            g
        })
        .collect()
}

/// The groups of a tab that are drawn in the ribbon, and those that do not fit and go to the
/// menu "More buttons": a group is drawn whole or not at all, in the order of the tab, and the
/// first one that does not fit starts the menu's list. The pinned group is in neither.
pub fn split_groups(ui: &Ui, tab: &str, edition: Edition, room: f32) -> (Vec<Group>, Vec<Group>) {
    let mut shown = Vec::new();
    let mut hidden = Vec::new();
    let mut used = 0.0;
    for g in edition_groups(tab, edition)
        .into_iter()
        .filter(|g| Some(g.name) != pinned(tab))
    {
        let w = group_width(ui, &g);
        // (the gap after the last group needs no room)
        if hidden.is_empty() && used + w - GROUP_GAP <= room {
            used += w;
            shown.push(g);
        } else {
            hidden.push(g);
        }
    }
    (shown, hidden)
}

/// The space after the thin line between two groups: 8 (it was 10 for a while; the 2 points went
/// to the small-button columns, whose names touched the next column, and more would push the 3D
/// Model tab past a 1400 point window).
const GROUP_AIR: f32 = crate::theme::space::MD + crate::theme::space::XS;

/// The space after a group (the thin line and the gap) that `group_width` counts.
const GROUP_GAP: f32 = GROUP_AIR + ITEM_GAP;

/// Draw the groups of a tab that fit in `room` and return the label of a button that was
/// pressed. The pinned group is left out (`show_pinned` draws it).
pub fn show_groups(
    ui: &mut Ui,
    icons: &mut Icons,
    tab: &str,
    edition: Edition,
    looks: Looks,
    room: f32,
) -> Option<&'static str> {
    let mut pressed = None;
    let (shown, _) = split_groups(ui, tab, edition, room);
    // a wide window gives the groups more air, a narrow one none
    let used: f32 = shown.iter().map(|g| group_width(ui, g)).sum::<f32>() - GROUP_GAP;
    let extra = spare_air(used, room, shown.len());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        // (the last group keeps its line when the pinned group follows it at the right edge)
        let parted = pinned(tab).is_some();
        for (i, g) in shown.iter().enumerate() {
            let line = i + 1 < shown.len() || parted;
            draw_group(ui, icons, g, looks, &mut pressed, extra, line);
        }
    });
    pressed
}

/// The ribbon while the start screen is in front: only the groups with a button that works
/// without a document ([`crate::home::group_works_on_home`]); in place of the others one line in
/// plain words says where their tools are (run 4: a whole tab of greyed buttons on Home looked
/// broken). Returns the label of a button that was pressed.
pub fn show_home_groups(
    ui: &mut Ui,
    icons: &mut Icons,
    tab: &str,
    edition: Edition,
    looks: Looks,
) -> Option<&'static str> {
    let mut pressed = None;
    let all = edition_groups(tab, edition);
    let total = all.len();
    let kept: Vec<Group> = all
        .into_iter()
        .filter(crate::home::group_works_on_home)
        .collect();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(ITEM_GAP, 0.0);
        // as high as a ribbon with groups, so the window does not jump from tab to tab
        ui.set_min_height(size::LARGE_BUTTON_HEIGHT + CAPTION_GAP + caption_height(ui));
        let note = kept.len() < total;
        for (i, g) in kept.iter().enumerate() {
            draw_group(
                ui,
                icons,
                g,
                looks,
                &mut pressed,
                0.0,
                i + 1 < kept.len() || note,
            );
        }
        if note {
            let words = crate::home::ribbon_note(tab, !kept.is_empty());
            // level with the middle of the large buttons, in the muted text colour
            let t = crate::theme::tokens_of(ui);
            ui.vertical(|ui| {
                ui.add_space(size::LARGE_BUTTON_HEIGHT / 2.0 - size::CAPTION / 2.0);
                ui.horizontal(|ui| {
                    ui.add_space(crate::theme::space::MD);
                    ui.label(
                        egui::RichText::new(words)
                            .size(size::CAPTION)
                            .color(t.text_muted),
                    );
                });
            });
        }
    });
    pressed
}

/// The width the pinned group takes (nothing when the tab has none).
pub fn pinned_width(ui: &Ui, tab: &str, edition: Edition) -> f32 {
    edition_groups(tab, edition)
        .iter()
        .filter(|g| Some(g.name) == pinned(tab))
        .map(|g| group_width(ui, g))
        .sum()
}

/// Draw the pinned group of a tab, if it has one.
pub fn show_pinned(
    ui: &mut Ui,
    icons: &mut Icons,
    tab: &str,
    edition: Edition,
    looks: Looks,
) -> Option<&'static str> {
    let mut pressed = None;
    for g in edition_groups(tab, edition)
        .into_iter()
        .filter(|g| Some(g.name) == pinned(tab))
    {
        draw_group(ui, icons, &g, looks, &mut pressed, 0.0, false);
    }
    pressed
}

/// Whether some group of a tab does not fit in `room` (what is left of the window after the
/// pinned group), so that the menu "More buttons" is wanted.
pub fn tab_overflows(ui: &Ui, tab: &str, edition: Edition, room: f32) -> bool {
    !split_groups(ui, tab, edition, room).1.is_empty()
}

/// The menu "More buttons": every button of the groups that did not fit in the ribbon, in a column
/// under its group's name, inside the window. Returns the label of the button that was pressed.
/// Its buttons are the same as the ribbon's (same names, same tooltips); they are in the tree
/// only while the menu is open.
pub fn more_menu(
    ui: &mut Ui,
    icons: &mut Icons,
    tab: &str,
    edition: Edition,
    looks: Looks,
    window_height: f32,
    room: f32,
) -> Option<&'static str> {
    let mut pressed = None;
    let (_, hidden) = split_groups(ui, tab, edition, room);
    // a press of the mouse wheel on an entry opens its long tip: only a click outside (or the
    // click that chooses an entry) closes the menu
    let (r, _) = egui::containers::menu::MenuButton::new("More buttons")
        .config(
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
        )
        .ui(ui, |ui| {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                ui.close();
            }
            ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
            // (a menu opens 400 points high at most unless it is told it needs more: the list is
            // as tall as its buttons, up to what the window allows, so nothing is hidden below)
            let want: f32 = hidden
                .iter()
                .map(|g| {
                    let n: usize = g.items.iter().map(|i| 1 + sketch_drops(tab, i).len()).sum();
                    size::GROUP * 1.5 + n as f32 * (size::SMALL_BUTTON_HEIGHT + 1.0) + 6.0
                })
                .sum();
            let tall = crate::ribbonmore::menu_height(window_height);
            egui::ScrollArea::vertical()
                .id_salt("more-buttons")
                .min_scrolled_height(want.min(tall))
                .max_height(tall)
                .show(ui, |ui| {
                    for g in &hidden {
                        ui.label(egui::RichText::new(g.name).weak().size(size::GROUP));
                        // in the Sketch tab the tools under a button's arrow follow the button,
                        // so no way of drawing a shape is out of reach
                        let mut items: Vec<Item> = Vec::new();
                        for it in &g.items {
                            items.push(Item { ..*it });
                            for (label, icon) in sketch_drops(tab, it) {
                                items.push(Item {
                                    label,
                                    icon,
                                    large: false,
                                    key: drop_entry_key(label),
                                });
                            }
                        }
                        let labels: Vec<&str> = items.iter().map(|i| i.label).collect();
                        let w = column_width(ui, &labels);
                        for it in &items {
                            if small_button(ui, icons, it, w, &looks(it.label)).clicked() {
                                pressed = Some(it.label);
                                ui.close();
                            }
                        }
                        ui.add_space(4.0);
                    }
                });
        });
    crate::tips::on(r, "More buttons", "More buttons", None);
    pressed
}

/// The height the ribbon needs under its tabs, in points.
pub const HEIGHT: f32 = 4.0 + size::BIG + 3.0 + (size::CAPTION) * 2.7 + 3.0 + 16.0;

pub fn _anchor(_: Align2) {}
