#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tester feedback of 21 Dec 2026 on the sketch, with the mouse: a sketch started with a work
//! plane selected lands on that plane; a parameter changed while a sketch is open redraws the
//! sketch at once; a dimension changed in the list of the sketch takes effect (Enter, Tab or a
//! click elsewhere); a right click ends the drawing tool; and a sketch can be moved to another
//! plane from the Model tree. What was done is read from the session and checked against numbers
//! worked out by hand, not with the code under test.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{SketchView, Tool, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketch-w8-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = false;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

/// A command as an agent would send it (it does not go through the window's answers).
fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

/// A command as the window itself sends it (its answer comes back to the window).
fn gui_command(h: &Harness<'static, App>, name: &str, args: Value) {
    h.state().shell.live.as_ref().unwrap().command(name, args);
}

fn press_ribbon(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

/// Start a sketch on the XY plane through the ribbon and the plane window.
fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    press_ribbon(h, "Start 2D Sketch");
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

fn edit<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| {
            !s.busy
                && !s.dirty
                && s.queue.is_empty()
                && s.pending_move.is_none()
                && s.pending_shift.is_none()
        })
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

/// A right click (press and let go without moving) on the canvas.
fn right_click_at(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
}

fn tool(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(2);
}

fn dims(h: &Harness<'static, App>) -> Vec<sf_gui::sketchedit::SCons> {
    view(h)
        .constraints
        .into_iter()
        .filter(|c| c.is_dimension())
        .collect()
}

fn lines(h: &Harness<'static, App>) -> Vec<(V2, V2)> {
    let v = view(h);
    v.entities
        .iter()
        .filter(|e| e.kind == "line")
        .map(|e| v.line_ends(e).unwrap())
        .collect()
}

fn length((a, b): (V2, V2)) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn draw_line(h: &mut Harness<'static, App>, a: V2, b: V2) {
    tool(h, "Line");
    click_at(h, a);
    click_at(h, b);
    idle(h);
    tool(h, "Select");
}

/// A line from (0, 0) to (30, 0) with a length dimension driven by the parameter `a` (24): the
/// line is 24 long. Returns the dimension's name.
fn line_driven_by_a(h: &mut Harness<'static, App>) -> String {
    let f = edit(h).feature;
    for (n, x) in [("a", "24"), ("b", "40")] {
        assert_eq!(
            call(h, "param.set", json!({"name": n, "expression": x}))["ok"],
            json!(true)
        );
    }
    settle(h, "the parameters", |a| {
        a.shell.docs[0].params.iter().any(|p| p.name == "b")
    });
    draw_line(h, [0.0, 0.0], [30.0, 0.0]);
    let v = view(h);
    let ends = v
        .entities
        .iter()
        .find(|e| e.kind == "line")
        .unwrap()
        .points
        .clone();
    let r = call(
        h,
        "sketch.constrain",
        json!({"sketch": f, "kind": "distance", "points": ends, "expression": "a"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(h);
    assert!(near(length(lines(h)[0]), 24.0), "{:?}", lines(h));
    dims(h)[0].name.clone()
}

/// The sketch's plane as the session has it: (origin, normal).
fn plane_of(h: &Harness<'static, App>, sketch: i64) -> ([f64; 3], [f64; 3]) {
    let i = call(h, "sketch.info", json!({"sketch": sketch}));
    let p = &i["result"]["plane"];
    let v = |k: &str| -> [f64; 3] {
        let a = p[k].as_array().unwrap();
        [0, 1, 2].map(|j| a[j].as_f64().unwrap())
    };
    (v("origin"), v("normal"))
}

/// The row of the Model tree with this label (the lowest on the left).
fn row<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap_or_else(|| panic!("no row {label} in the tree"))
}

/// A part with a block and a work plane 80 above XY.
fn part_with_work_plane(h: &mut Harness<'static, App>) {
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let w = call(
        h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 80}),
    );
    assert_eq!(w["ok"], json!(true), "{w}");
    settle(h, "two features", |a| a.shell.docs[0].features.len() == 2);
    h.run_steps(3);
}

// ------------------------------------------------------------------------------------ BUG-56

#[test]
fn start_2d_sketch_with_a_work_plane_selected_in_the_tree_draws_on_that_plane() {
    let mut h = window();
    part_with_work_plane(&mut h);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    row(&h, "Work Plane").click();
    h.run_steps(3);
    press_ribbon(&mut h, "Start 2D Sketch");
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    assert!(
        !h.state().shell.plane_open,
        "no plane is asked for: the selected one is used"
    );
    let (o, n) = plane_of(&h, edit(&h).feature);
    // the work plane is XY moved 80 along Z
    assert!(near(o[2], 80.0) && near(n[2].abs(), 1.0), "{o:?} {n:?}");
}

// ------------------------------------------------------------------------------------ BUG-55

#[test]
fn a_parameter_changed_while_the_sketch_is_open_redraws_the_sketch_at_once() {
    let mut h = window();
    start(&mut h);
    line_driven_by_a(&mut h);
    // the Parameters panel sends this when a = 50 is typed
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    gui_command(
        &h,
        "param.set",
        json!({"doc": doc, "name": "a", "expression": "50"}),
    );
    settle(&mut h, "the sketch redrawn with a = 50", |a| {
        a.shell
            .sketch
            .as_ref()
            .and_then(|s| s.view.as_ref())
            .and_then(|v| {
                let e = v.entities.iter().find(|e| e.kind == "line")?;
                Some(length(v.line_ends(e)?))
            })
            .is_some_and(|l| near(l, 50.0))
    });
    // an agent changes it too: the open sketch follows as well
    call(&h, "param.set", json!({"name": "a", "expression": "12"}));
    settle(&mut h, "the sketch redrawn with a = 12", |a| {
        a.shell
            .sketch
            .as_ref()
            .and_then(|s| s.view.as_ref())
            .and_then(|v| {
                let e = v.entities.iter().find(|e| e.kind == "line")?;
                Some(length(v.line_ends(e)?))
            })
            .is_some_and(|l| near(l, 12.0))
    });
}

// ------------------------------------------------------------------------------------ BUG-59

#[test]
fn another_parameter_typed_over_a_dimension_in_the_list_takes_effect_with_enter() {
    let mut h = window();
    start(&mut h);
    let name = line_driven_by_a(&mut h);
    let label = format!("{name} value");
    h.get_by_label(&name).click();
    h.run_steps(3);
    h.get_by_label(&label).type_text("b");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(dims(&h)[0].expression, "b");
    assert!(near(length(lines(&h)[0]), 40.0), "{:?}", lines(&h));
}

#[test]
fn a_dimension_typed_over_in_the_list_takes_effect_when_the_canvas_is_clicked() {
    let mut h = window();
    start(&mut h);
    let name = line_driven_by_a(&mut h);
    let label = format!("{name} value");
    h.get_by_label(&name).click();
    h.run_steps(3);
    h.get_by_label(&label).type_text("b / 2");
    h.run_steps(2);
    // no Enter: the person clicks the drawing to see what it did
    click_at(&mut h, [100.0, 80.0]);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(dims(&h)[0].expression, "b / 2");
    assert!(near(length(lines(&h)[0]), 20.0), "{:?}", lines(&h));
}

#[test]
fn escape_in_the_list_field_gives_up_what_was_typed() {
    let mut h = window();
    start(&mut h);
    let name = line_driven_by_a(&mut h);
    let label = format!("{name} value");
    h.get_by_label(&name).click();
    h.run_steps(3);
    h.get_by_label(&label).type_text("33");
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(dims(&h)[0].expression, "a");
    assert!(near(length(lines(&h)[0]), 24.0), "{:?}", lines(&h));
}

// ------------------------------------------------------------------------------------ 6.17

#[test]
fn a_right_click_ends_the_rectangle_tool_and_the_select_arrow_is_back() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Rectangle");
    click_at(&mut h, [0.0, 0.0]);
    assert_eq!(edit(&h).clicks.len(), 1);
    right_click_at(&mut h, [40.0, 30.0]);
    assert_eq!(edit(&h).tool, Tool::Select);
    assert!(
        edit(&h).clicks.is_empty(),
        "the half-made rectangle is let go"
    );
    idle(&mut h);
    assert!(lines(&h).is_empty(), "nothing was drawn");
}

#[test]
fn a_right_click_ends_a_polyline_keeping_what_was_drawn() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Polyline");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [30.0, 0.0]);
    click_at(&mut h, [30.0, 20.0]);
    right_click_at(&mut h, [60.0, 60.0]);
    idle(&mut h);
    assert_eq!(edit(&h).tool, Tool::Select);
    // two sides: 30 and 20
    let mut l: Vec<f64> = lines(&h).into_iter().map(length).collect();
    l.sort_by(f64::total_cmp);
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(near(l[0], 20.0) && near(l[1], 30.0), "{l:?}");
}

#[test]
fn a_right_click_ends_the_dimension_tool() {
    let mut h = window();
    start(&mut h);
    press_ribbon(&mut h, "Dimension");
    assert!(edit(&h).dim.armed);
    right_click_at(&mut h, [40.0, 30.0]);
    assert!(!edit(&h).dim.armed);
    assert_eq!(edit(&h).tool, Tool::Select);
}

// ------------------------------------------------------------------------------------ 6.16

#[test]
fn redefine_sketch_plane_in_the_tree_moves_the_sketch_to_the_work_plane() {
    let mut h = window();
    part_with_work_plane(&mut h);
    let r = call(&h, "sketch.new", json!({"plane": "XY"}));
    let sk = r["result"]["sketch"].as_i64().unwrap();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [5, 5], "radius": 4}),
    );
    settle(&mut h, "three features", |a| {
        a.shell.docs[0].features.len() == 3
    });
    h.run_steps(3);
    let name = h.state().shell.docs[0].features[2].name.clone();
    row(&h, &name).click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Redefine Sketch Plane")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.plane_open);
    // the button in the plane window (the tree has a row of the same name on the left)
    h.get_all_by_label("Work Plane")
        .find(|n| n.rect().left() > 300.0)
        .expect("the plane window lists the work plane")
        .click();
    settle(&mut h, "the plane window to close", |a| !a.shell.plane_open);
    let t = Instant::now();
    loop {
        let (o, _) = plane_of(&h, sk);
        if near(o[2], 80.0) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "origin {o:?}");
        h.step();
    }
    // the circle came along: its centre is still (5, 5) on the sketch
    let i = call(&h, "sketch.info", json!({"sketch": sk}));
    let c = i["result"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "circle")
        .cloned()
        .unwrap();
    assert!(near(c["radius"].as_f64().unwrap(), 4.0), "{c}");
    // and it is still the third feature, not a new sketch
    assert_eq!(h.state().shell.docs[0].features.len(), 3);
}

// ------------------------------------------------------------------------------------ BUG-35

#[test]
fn tangent_pressed_first_waits_for_a_line_and_a_circle_and_makes_them_touch() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [-30.0, -40.0], [30.0, -40.0]);
    tool(&mut h, "Circle");
    click_at(&mut h, [0.0, 20.0]);
    click_at(&mut h, [10.0, 20.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    assert!(edit(&h).selection.is_empty());
    press_ribbon(&mut h, "Tangent");
    assert_eq!(edit(&h).constrain, Some("tangent"));
    click_at(&mut h, [15.0, -40.0]);
    click_at(&mut h, [0.0, 30.0]);
    idle(&mut h);
    let v = view(&h);
    assert!(
        v.constraints.iter().any(|c| c.kind == "tangent"),
        "{:?}",
        v.constraints
    );
    // the distance from the centre to the line is the radius: |cross(b - a, c - a)| / |b - a|
    let (a, b) = lines(&h)[0];
    let circle = v.entities.iter().find(|e| e.kind == "circle").unwrap();
    let c = v.point(circle.points[0]).unwrap().at;
    let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let d = cross.abs() / length((a, b));
    assert!(near(d, circle.radius), "{d} {}", circle.radius);
}
