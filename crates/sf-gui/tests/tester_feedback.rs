#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tester feedback of 3 Nov 2026, done with the mouse (real pointer events):
//!
//! * a centre rectangle is under the arrow of Rectangle; drawn on the origin it has 2 degrees of
//!   freedom (width and height) and none once both are dimensioned; a third dimension that would
//!   over-constrain the sketch becomes a reference dimension instead of a conflict;
//! * a new sketch has the grid shown and Snap to Grid off, and the next sketch opens as the
//!   person left the last one;
//! * the new arrows have short tips and long ones that a middle press opens;
//! * the Sketch tab is grouped as in common parametric CAD (Create, Modify, Pattern, Constrain,
//!   Insert, Format, Exit): the tools that set one kind of size are
//!   under the arrow of Dimension and do what their buttons did, and every moved button keeps
//!   its short tip and its long one on a middle press;
//! * leaving the Sculpt tab (another ribbon tab, or Home) puts the brush down and closes the
//!   windows of the tab, and the tab explains frame and skin.
//!
//! The expected numbers are worked out here from the shapes, not read from the program.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{SketchView, Tool, V2};
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window_with(plate: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-tester-feedback-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let name = if plate {
        "Plate.sforge"
    } else {
        "Part1.sforge"
    };
    let mut d = Doc::new(name, Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        plate,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    if plate {
        settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    }
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the button {label}"))
        .click();
    h.run_steps(3);
}

/// A heading of the ribbon's tabs or of the documents, by a real click.
fn heading(h: &mut Harness<'static, App>, label: &str) {
    h.get_all_by_label(label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the heading {label}"))
        .click();
    h.run_steps(4);
}

// ------------------------------------------------------------------------------- the sketch

fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    press(h, "Start 2D Sketch");
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

fn view(h: &Harness<'static, App>) -> SketchView {
    h.state()
        .shell
        .sketch
        .as_ref()
        .unwrap()
        .view
        .clone()
        .unwrap()
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
    });
    h.run_steps(3);
}

fn screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_at(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn box_text(h: &Harness<'static, App>) -> Option<String> {
    h.query_by_label("Dimension value")
        .map(|n| n.value().unwrap_or_default())
}

fn type_and_enter(h: &mut Harness<'static, App>, text: &str) {
    h.get_by_label("Dimension value").type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The corners of the rectangle (every end of every boundary line), as the solver has them.
fn corners(h: &Harness<'static, App>) -> Vec<V2> {
    let v = view(h);
    let mut out: Vec<V2> = Vec::new();
    for e in v
        .entities
        .iter()
        .filter(|e| e.kind == "line" && !e.construction)
    {
        let (a, b) = v.line_ends(e).unwrap();
        for p in [a, b] {
            if !out.iter().any(|q| near(q[0], p[0]) && near(q[1], p[1])) {
                out.push(p);
            }
        }
    }
    out
}

fn dims(h: &Harness<'static, App>) -> Vec<sf_gui::sketchedit::SCons> {
    view(h)
        .constraints
        .into_iter()
        .filter(|c| c.is_dimension())
        .collect()
}

#[test]
fn a_centre_rectangle_on_the_origin_has_two_freedoms_then_none_and_a_third_dimension_reports() {
    let mut h = window_with(false);
    start(&mut h);
    // the centre rectangle is under the arrow of Rectangle, not a button of its own
    assert!(
        h.query_by_label("Centre Rectangle").is_none(),
        "not on the strip"
    );
    press(&mut h, "Rectangle menu");
    press(&mut h, "Centre Rectangle");
    assert_eq!(
        h.state().shell.sketch.as_ref().unwrap().tool,
        Tool::RectangleCentre
    );
    // the Rectangle button is pressed in while the tool under it is in use
    assert!(h.state().shell.sketch_look("Rectangle").selected);
    // the centre on the origin (the click lands on the origin point), a corner at (30, 20)
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [30.0, 20.0]);
    idle(&mut h);
    // 4 corners (8) - 4 (level and upright sides) - 2 (centre held at the middle of a
    // diagonal, the centre being the fixed origin) = 2: the width and the height
    let v = view(&h);
    assert_eq!(v.dof, 2, "{:?}", v.constraints);
    h.get_by_label("2 degrees of freedom");
    // the width: the top edge, the number above it
    press(&mut h, "Dimension");
    click_at(&mut h, [0.0, 20.0]);
    click_at(&mut h, [0.0, 32.0]);
    assert_eq!(box_text(&h).as_deref(), Some("60"));
    type_and_enter(&mut h, "50");
    idle(&mut h);
    assert_eq!(view(&h).dof, 1);
    // the height: the right edge (now at x = 25), the number to its right
    click_at(&mut h, [25.0, 0.0]);
    click_at(&mut h, [37.0, 0.0]);
    assert_eq!(box_text(&h).as_deref(), Some("40"));
    type_and_enter(&mut h, "30");
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.dof, 0);
    assert!(v.fully);
    h.get_by_label("Fully constrained");
    // still centred on the origin: corners at (+-25, +-15)
    let c = corners(&h);
    assert_eq!(c.len(), 4, "{c:?}");
    for p in &c {
        assert!(near(p[0].abs(), 25.0) && near(p[1].abs(), 15.0), "{c:?}");
    }
    // a third dimension on the bottom edge would fight the width: it is made a reference
    // dimension (it reports 50), the status says so, and nothing conflicts
    click_at(&mut h, [0.0, -15.0]);
    click_at(&mut h, [0.0, -27.0]);
    assert_eq!(box_text(&h).as_deref(), Some("50"));
    type_and_enter(&mut h, "70");
    idle(&mut h);
    assert_eq!(h.state().shell.status, sf_gui::sketchui::OVER_TO_REFERENCE);
    let d = dims(&h);
    assert_eq!(d.len(), 3);
    let third = d
        .iter()
        .find(|c| !c.driving)
        .expect("a reference dimension");
    assert!(near(third.value, 50.0), "{}", third.value);
    let v = view(&h);
    assert!(v.solved && v.conflicting.is_empty() && v.dof == 0);
    for p in corners(&h) {
        assert!(near(p[0].abs(), 25.0) && near(p[1].abs(), 15.0));
    }
}

#[test]
fn the_grid_is_shown_and_snap_is_off_in_a_new_sketch_and_the_next_sketch_opens_as_it_was_left() {
    let mut h = window_with(false);
    start(&mut h);
    let e = h.state().shell.sketch.as_ref().unwrap();
    assert!(!e.snap_grid && e.show_grid);
    assert!(!h.state().shell.sketch_look("Snap to Grid").selected);
    assert!(h.state().shell.sketch_look("Show Grid").selected);
    // a click between grid lines lands where it was put (the step is coarser than 0.37)
    let step = sf_gui::sketchedit::grid_step(h.state().shell.sketch.as_ref().unwrap().cam.scale);
    assert!(step >= 1.0, "{step}");
    press(&mut h, "Point");
    click_at(&mut h, [10.37, 5.0]);
    idle(&mut h);
    let x = view(&h)
        .points
        .iter()
        .filter(|p| !p.origin)
        .map(|p| p.at[0])
        .next()
        .unwrap();
    assert!(
        (x - 10.37).abs() < 0.05,
        "the point is where it was clicked: {x}"
    );
    // switched on with the button, and the status says so
    press(&mut h, "Snap to Grid");
    assert!(h.state().shell.sketch.as_ref().unwrap().snap_grid);
    assert_eq!(h.state().shell.status, "Snap to Grid is on");
    press(&mut h, "Show Grid");
    assert!(!h.state().shell.sketch.as_ref().unwrap().show_grid);
    // the next sketch opens the way this one was left
    press(&mut h, "Finish Sketch");
    settle(&mut h, "the sketch to end", |a| a.shell.sketch.is_none());
    h.run_steps(3);
    start(&mut h);
    let e = h.state().shell.sketch.as_ref().unwrap();
    assert!(e.snap_grid && !e.show_grid);
}

/// The middle of the button with this name; the top one when there are two (Select is a button
/// of the ribbon and of the sketch panel).
fn centre_of(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the button {label}"))
        .rect()
        .center()
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

/// Hover a button: its short tip shows; a middle press shows the long one.
fn short_then_long(h: &mut Harness<'static, App>, label: &str, key: &str) {
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    let at = centre_of(h, label);
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    assert!(h.query_by_label(long).is_none(), "{label}: long waits");
    middle(h, at);
    h.run_steps(4);
    h.get_by_label(long);
}

#[test]
fn the_new_arrows_and_the_tools_under_them_have_a_short_tip_and_a_long_one_on_a_middle_press() {
    let mut h = window_with(false);
    start(&mut h);
    short_then_long(&mut h, "Rectangle menu", sf_gui::ribbon::RECT_DROP_KEY);
    short_then_long(&mut h, "Arc menu", sf_gui::ribbon::ARC_DROP_KEY);
    short_then_long(&mut h, "Circle menu", sf_gui::ribbon::CONIC_DROP_KEY);
    // the tools under them keep their own tips
    for (button, entry, key) in [
        ("Rectangle", "Centre Rectangle", "sketch:Centre rectangle"),
        ("Arc", "3-Point Arc", "sketch:Arc through 3 points"),
        ("Arc", "Tangent Arc", "sketch:Tangent arc"),
        ("Circle", "Ellipse", "sketch:Ellipse"),
        ("Circle", "Elliptic Arc", "sketch:Elliptic arc"),
    ] {
        press(&mut h, &format!("{button} menu"));
        short_then_long(&mut h, entry, key);
        // the middle press did not choose the tool
        assert_eq!(h.state().shell.sketch.as_ref().unwrap().tool, Tool::Select);
        h.key_press(egui::Key::Escape);
        let c = h.get_by_label("Sketch canvas").rect();
        let away = egui::pos2(c.right() - 30.0, c.bottom() - 30.0);
        h.hover_at(away);
        h.step();
        h.drag_at(away);
        h.step();
        h.drop_at(away);
        h.run_steps(3);
        assert!(
            h.query_by_label(entry).is_none(),
            "{entry}: the list closed"
        );
    }
    // the grid buttons say how a new sketch starts
    assert!(
        tip("sketch:Snap to grid")
            .unwrap()
            .1
            .contains("off in a new sketch")
    );
}

/// Close a drop-down list of the ribbon: Escape and a click on an empty place of the canvas.
fn close_list(h: &mut Harness<'static, App>) {
    h.key_press(egui::Key::Escape);
    let c = h.get_by_label("Sketch canvas").rect();
    let away = egui::pos2(c.right() - 30.0, c.bottom() - 30.0);
    h.hover_at(away);
    h.step();
    h.drag_at(away);
    h.step();
    h.drop_at(away);
    h.run_steps(3);
}

#[test]
fn the_regrouped_sketch_tab_has_the_dimension_tools_under_dimension_and_every_moved_button_keeps_its_tips()
 {
    let mut h = window_with(false);
    start(&mut h);
    let groups = sf_gui::ribbon::groups("Sketch");
    let names: Vec<&str> = groups.iter().map(|g| g.name).collect();
    assert_eq!(
        names,
        [
            "Create",
            "Modify",
            "Pattern",
            "Constrain",
            "Insert",
            "Format",
            "Exit"
        ]
    );
    let labels = |g: &str| -> Vec<&str> {
        groups
            .iter()
            .find(|x| x.name == g)
            .unwrap()
            .items
            .iter()
            .map(|i| i.label)
            .collect()
    };
    assert_eq!(
        labels("Create"),
        [
            "Line",
            "Rectangle",
            "Circle",
            "Arc",
            "Slot",
            "Project Geometry",
            "Select",
            "Spline",
            "Point",
            "Polyline",
            "Polygon",
            "Text"
        ]
    );
    assert_eq!(
        labels("Modify"),
        [
            "Trim", "Extend", "Split", "Offset", "Fillet", "Chamfer", "Move", "Copy", "Rotate",
            "Scale", "Delete"
        ]
    );
    assert_eq!(
        labels("Pattern"),
        ["Linear Pattern", "Circular Pattern", "Mirror"]
    );
    // one dimension tool on the strip, the constraint icons in the common order
    assert_eq!(
        labels("Constrain"),
        [
            "Dimension",
            "Coincident",
            "Collinear",
            "Concentric",
            "Grounded",
            "Parallel",
            "Perpendicular",
            "Horizontal",
            "Vertical",
            "Tangent",
            "Equal",
            "Symmetric",
            "Midpoint",
            "Point On"
        ]
    );
    assert_eq!(labels("Insert"), ["Image", "Import DXF", "Export DXF"]);
    assert_eq!(
        labels("Format"),
        [
            "Construction",
            "Show Grid",
            "Snap to Grid",
            "Free Colour",
            "Auto-constrain",
            "Show Formulas"
        ]
    );
    // the large buttons: Project Geometry is one, as in common parametric CAD
    let project = groups[0]
        .items
        .iter()
        .find(|i| i.label == "Project Geometry")
        .unwrap();
    assert!(project.large);
    // the arrow of Dimension and the tools under it, with their own tips
    short_then_long(&mut h, "Dimension menu", sf_gui::ribbon::DIMENSION_DROP_KEY);
    for (entry, key) in [
        ("Diameter", "sketch:Diameter"),
        ("Angle", "sketch:Angle"),
        ("Radius", "sketch:Radius"),
        ("Arc Length", "sketch:Arc length"),
        ("Symmetric Dim", "sketch:Symmetric dimension"),
    ] {
        assert!(
            h.query_by_label(entry).is_none(),
            "{entry} is not on the strip any more"
        );
        press(&mut h, "Dimension menu");
        short_then_long(&mut h, entry, key);
        // the middle press did not arm the tool
        assert!(
            !h.state().shell.sketch.as_ref().unwrap().dim.armed,
            "{entry}"
        );
        close_list(&mut h);
        assert!(
            h.query_by_label(entry).is_none(),
            "{entry}: the list closed"
        );
    }
    // Diameter can be pressed without a circle: since BUG-35 it then waits for the circle to be
    // clicked (it was grey before)
    press(&mut h, "Dimension menu");
    assert!(
        !h.get_by_role_and_label(egui::accesskit::Role::Button, "Diameter")
            .accesskit_node()
            .is_disabled()
    );
    // a click on Radius in the list arms the radius tool, and Dimension is pressed in meanwhile
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Radius")
        .click();
    h.run_steps(4);
    let e = h.state().shell.sketch.as_ref().unwrap();
    assert!(e.dim.armed && e.dim.only == Some("radius"));
    assert!(h.state().shell.sketch_look("Dimension").selected);
    assert!(h.query_by_label("Arc Length").is_none(), "the list closed");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    // the moved buttons keep their tips
    for (label, key) in [
        ("Project Geometry", "sketch:Project edges"),
        ("Select", "sketch:Select"),
        ("Move", "sketch:Move curves"),
        ("Copy", "sketch:Copy curves"),
        ("Rotate", "sketch:Rotate curves"),
        ("Scale", "sketch:Scale curves"),
        ("Delete", "sketch:Delete"),
        ("Mirror", "sketch:Mirror curves"),
        ("Image", "sketch:Image"),
        ("Import DXF", "sketch:Import DXF"),
        ("Show Grid", "sketch:Show grid"),
        ("Coincident", "sketch:Coincident"),
        ("Point On", "sketch:Point on curve"),
    ] {
        short_then_long(&mut h, label, key);
        let c = h.get_by_label("Sketch canvas").rect();
        h.hover_at(egui::pos2(c.right() - 30.0, c.bottom() - 30.0));
        h.run_steps(3);
    }
    // the tools of the model say the same groups
    assert_eq!(Tool::Move.group(), "Edit");
    assert_eq!(Tool::Project.group(), "Create");
}

// ------------------------------------------------------------------------------- the sculpt

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn quiet(h: &mut Harness<'static, App>) {
    h.run_steps(4);
    settle(h, "the sculpt commands", |a| a.shell.sculpt.idle());
    h.run_steps(4);
}

/// Open the Sculpt tab by its heading, make a sculpt with the window and pick up the Draw brush.
fn sculpting(h: &mut Harness<'static, App>) {
    heading(h, "Sculpt");
    press(h, "Create Sculpt");
    press(h, "Create");
    settle(h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
    });
    quiet(h);
    press(h, "Draw");
    press(h, "Layers");
    assert!(h.state().shell.sculpt.brush.is_some());
    assert!(h.state().shell.sculpt.layers_open);
    assert!(h.state().shell.sculpt_active(0), "the left button sculpts");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Stop sculpting");
}

#[test]
fn leaving_the_sculpt_tab_or_the_document_puts_the_brush_down_and_closes_its_windows() {
    let mut h = window_with(true);
    // the tab explains frame and skin before there is a sculpt
    heading(&mut h, "Sculpt");
    assert_eq!(h.state().shell.status, sf_gui::sculptui::FIRST_HINT);
    press(&mut h, "Create Sculpt");
    for line in sf_gui::sculptui::CREATE_EXPLAINED {
        h.get_by_label(line);
    }
    press(&mut h, "Cancel");
    // another ribbon tab
    sculpting(&mut h);
    heading(&mut h, "3D Model");
    let s = &h.state().shell;
    assert!(s.sculpt.brush.is_none(), "the brush is down");
    assert!(!s.sculpt.layers_open, "the windows of the tab are closed");
    assert!(!s.sculpt_active(0), "the left button turns the view again");
    assert!(s.status.starts_with("Sculpting ended"), "{}", s.status);
    assert!(h.query_by_label("Stop sculpting").is_none());
    // the sculpt itself stays
    assert_eq!(
        call(&h, "sculpt.list", json!({}))["result"]["sculpts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // back on the tab nothing is picked up by itself, and there is no first hint now
    heading(&mut h, "Sculpt");
    assert!(h.state().shell.sculpt.brush.is_none());
    assert_ne!(h.state().shell.status, sf_gui::sculptui::FIRST_HINT);
    // another document (Home is one) ends it too
    press(&mut h, "Draw");
    press(&mut h, "Layers");
    assert!(h.state().shell.sculpt.brush.is_some());
    heading(&mut h, "Home");
    assert!(h.state().shell.home);
    assert!(h.state().shell.sculpt.brush.is_none());
    assert!(!h.state().shell.sculpt.layers_open);
}
