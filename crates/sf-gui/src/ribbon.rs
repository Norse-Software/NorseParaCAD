//! The ribbon: tabs, and under them groups of large and small buttons with a caption each. A button
//! is one thing: the icon and its text together, and the highlight round it takes in both.

use eframe::egui::{
    self, Align2, Color32, FontId, Rect, Sense, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2,
    vec2,
};

use crate::icons::{Icons, size};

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
            "File", "3D Model", "Inspect", "Manage", "View", "Sculpt", "Surface", "Design",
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
    for name in ["Design", "Surface", "Sculpt", "Sketch"] {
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
                ],
            ),
            group(
                "Exchange",
                vec![
                    big("Import", "import"),
                    small("Export STEP", "export"),
                    small("Export DXF", "export_dxf"),
                    small("Export PNG", "export_png"),
                ],
            ),
            group(
                "Drawing",
                vec![
                    big("New Drawing", "drawing"),
                    small("Export PDF", "export_pdf"),
                    small("Export SVG", "export_svg"),
                ],
            ),
            group(
                "Share",
                vec![
                    big("Pack and Go", "export"),
                    small("References", "place"),
                    small("Document History", "history"),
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
            group("Program", vec![big("Exit", "exit")]),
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
                ],
            ),
            group("Frame", vec![big("Resize frame", "resize_frame")]),
            group("Output", vec![big("Health & Export", "health_export")]),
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
                    small("Ground", "ground"),
                    small("Move Body", "move"),
                    small("Drag", "move"),
                    small("Flexible", "move"),
                    small("Variant", "params"),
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
                vec![sk_big("Export 3MF", "health_export", "print:Export 3MF")],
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

/// How a button is to look: highlighted, pressed, or as it lies.
fn back(ui: &Ui, r: &egui::Response, selected: bool, rect: Rect) {
    let v = ui.visuals();
    // pressed only while the mouse button is down (a press whose release went elsewhere, to a
    // window that opened, must not leave the button drawn pressed)
    let (fill, stroke) = if r.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_down()) {
        (v.widgets.active.bg_fill, v.widgets.active.bg_stroke)
    } else if (r.hovered() && !hover_quiet(ui.ctx())) || r.has_focus() {
        (v.widgets.hovered.bg_fill, v.widgets.hovered.bg_stroke)
    } else if selected {
        (v.selection.bg_fill, Stroke::NONE)
    } else {
        return;
    };
    ui.painter()
        .rect(rect, 3.0, fill, stroke, egui::StrokeKind::Inside);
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
/// allowed (`Start\n2D Sketch`).
pub fn large_button(ui: &mut Ui, icons: &mut Icons, item: &Item, look: &Look) -> egui::Response {
    let (icon, label, enabled, selected) = (item.icon, item.label, look.enabled, look.selected);
    let font = FontId::proportional(size::CAPTION);
    let galley =
        ui.painter()
            .layout_no_wrap(wrap_two(label), font.clone(), text_colour(ui, enabled));
    // lay out each line, to know the widest
    let lines: Vec<String> = wrap_two(label).lines().map(str::to_owned).collect();
    let widest = lines
        .iter()
        .map(|l| {
            ui.painter()
                .layout_no_wrap(l.clone(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    let line_h = galley.size().y / lines.len().max(1) as f32;
    let width = (widest + BUTTON_PAD).max(size::BIG + 26.0);
    let height = size::LARGE_BUTTON_HEIGHT;
    let (rect, r) = button_space(
        ui,
        vec2(width, height),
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
            pos2(rect.center().x - size::BIG / 2.0, rect.top() + 6.0),
            Vec2::splat(size::BIG),
        );
        icons.paint(ui, icon, ir, !enabled);
        let mut y = ir.bottom() + 3.0;
        for l in &lines {
            ui.painter().text(
                pos2(rect.center().x, y),
                Align2::CENTER_TOP,
                l,
                font.clone(),
                text_colour(ui, enabled),
            );
            y += line_h;
        }
    }
    crate::tips::on(r, item.key, label, look.why_not.as_deref())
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
            pos2(rect.left() + 3.0, rect.center().y - size::SMALL / 2.0),
            Vec2::splat(size::SMALL),
        );
        icons.paint(ui, icon, ir, !enabled);
        ui.painter().text(
            pos2(ir.right() + 5.0, rect.center().y),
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
        icons.paint(ui, icon, ir, !enabled);
    }
    crate::tips::on(r, name, name, why_not)
}

/// The room a button gives its text beyond the text itself, across: 14 points at the old 11-point
/// captions, 6 at the 12-point ones, so the tabs keep fitting a 1400-point window at 100 %.
const BUTTON_PAD: f32 = 6.0;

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
        + size::SMALL
        + BUTTON_PAD
}

/// The width a large button takes (the same as `large_button` allocates).
fn large_width(ui: &Ui, label: &str) -> f32 {
    let font = FontId::proportional(size::CAPTION);
    let widest = wrap_two(label)
        .lines()
        .map(|l| {
            ui.painter()
                .layout_no_wrap(l.to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    (widest + BUTTON_PAD).max(size::BIG + 26.0)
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
    let rect = Rect::from_min_size(
        pos2(main.rect.right() - 15.0, main.rect.bottom() - 15.0),
        vec2(13.0, 13.0),
    );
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
    let mut w = 0.0;
    let mut parts = 0;
    for it in g.items.iter().filter(|i| i.large) {
        w += large_width(ui, it.label);
        parts += 1;
    }
    let smalls: Vec<&Item> = g.items.iter().filter(|i| !i.large).collect();
    for col in smalls.chunks(3) {
        w += column_width(ui, &col.iter().map(|i| i.label).collect::<Vec<_>>());
        parts += 1;
    }
    // a caption wider than the buttons gives the group its width: it is never drawn into the next one
    (w + 2.0 * (parts as f32 - 1.0).max(0.0)).max(caption_width(ui, g.name)) + GROUP_GAP
}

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

/// The space between the buttons of a group and its caption.
const CAPTION_GAP: f32 = 3.0;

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
) {
    let resp = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        ui.set_min_width(caption_width(ui, g.name));
        ui.horizontal_top(|ui| {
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
    // a thin line between groups
    let x = r.right() + 4.0 + extra / 2.0;
    ui.painter().line_segment(
        [pos2(x, r.top() + 2.0), pos2(x, r.bottom())],
        Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
    );
    ui.add_space(GROUP_AIR + extra);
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
    tab == "Sculpt"
}

/// The groups of a tab as the edition shows them: industrial groups and advanced buttons are
/// left out of the Basic edition.
pub fn edition_groups(tab: &str, edition: Edition) -> Vec<Group> {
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

/// The space after the thin line between two groups (it was 8; more would push the 3D Model tab past a 1400 point window).
const GROUP_AIR: f32 = 10.0;

/// The space after a group (the thin line and the gap) that `group_width` counts.
const GROUP_GAP: f32 = GROUP_AIR + 2.0;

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
        for g in &shown {
            draw_group(ui, icons, g, looks, &mut pressed, extra);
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
        draw_group(ui, icons, &g, looks, &mut pressed, 0.0);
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
