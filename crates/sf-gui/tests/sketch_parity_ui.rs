#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sketch parity tools of the window: the Point tool (free, on a curve, at a midpoint, at a
//! centre), the arc through three points and the tangent arc, the own dimension tools (Angle,
//! Radius, Arc Length, Symmetric Dim), reference dimensions, and the list of conflicts with a
//! delete button for each. The clicks are real pointer events on the canvas; the expected numbers
//! are worked out here from formulas.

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
    let project = std::env::temp_dir().join(format!("sf-skparity-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2100.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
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

fn click_all(h: &mut Harness<'static, App>, pts: &[V2]) {
    for p in pts {
        click_at(h, *p);
    }
}

/// Press a tool's button. A tool under the arrow of a larger button (Centre Rectangle under
/// Rectangle, the ellipse under Circle, the other arcs under Arc) is chosen from that button's
/// menu, as a person does.
fn tool(h: &mut Harness<'static, App>, name: &str) {
    let parent = sf_gui::ribbon::groups("Sketch")
        .iter()
        .flat_map(|g| g.items.iter())
        .find(|i| {
            sf_gui::ribbon::drop_down(i.label)
                .iter()
                .any(|e| e.0 == name)
        })
        .map(|i| i.label);
    if let Some(parent) = parent {
        h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("{parent} menu"))
            .click();
        h.run_steps(4);
        h.get_by_role_and_label(egui::accesskit::Role::Button, name)
            .click();
    } else {
        h.get_by_label(name).click();
    }
    h.run_steps(2);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

/// Press a button. One under the arrow of a larger button (Angle, Radius, Diameter, Arc Length
/// and Symmetric Dim under Dimension) is chosen from that button's menu, as a person does.
fn press(h: &mut Harness<'static, App>, label: &str) {
    let parent = sf_gui::ribbon::groups("Sketch")
        .iter()
        .flat_map(|g| g.items.iter())
        .find(|i| sf_gui::ribbon::drops(i).iter().any(|e| e.0 == label))
        .map(|i| i.label);
    if let Some(parent) = parent {
        h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("{parent} menu"))
            .click();
        h.run_steps(4);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn feature(h: &Harness<'static, App>) -> i64 {
    h.state().shell.sketch.as_ref().unwrap().feature
}

fn info(h: &Harness<'static, App>, feature: i64) -> Value {
    call(h, "sketch.info", json!({"sketch": feature}))["result"].clone()
}

fn tool_is(h: &Harness<'static, App>) -> Tool {
    h.state().shell.sketch.as_ref().unwrap().tool
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn edit<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

fn entities_of(h: &Harness<'static, App>, kind: &str) -> Vec<Value> {
    info(h, feature(h))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == json!(kind))
        .cloned()
        .collect()
}

fn constraints_of(h: &Harness<'static, App>, kind: &str) -> Vec<Value> {
    info(h, feature(h))["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == json!(kind))
        .cloned()
        .collect()
}

fn point_xy(h: &Harness<'static, App>, id: u64) -> (f64, f64) {
    let i = info(h, feature(h));
    let p = i["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap()
        .clone();
    (p["at"][0].as_f64().unwrap(), p["at"][1].as_f64().unwrap())
}

fn box_text(h: &Harness<'static, App>) -> Option<String> {
    h.query_by_label("Dimension value")
        .map(|n| n.value().unwrap_or_default())
}

/// Type into the box (its text is selected when it opens) and press Enter.
fn type_and_enter(h: &mut Harness<'static, App>, text: &str) {
    h.get_by_label("Dimension value").type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn draw_line(h: &mut Harness<'static, App>, a: V2, b: V2) {
    tool(h, "Line");
    click_at(h, a);
    click_at(h, b);
    idle(h);
    tool(h, "Select");
}

// --------------------------------------------------------------------------------- the Point tool

#[test]
fn the_point_tool_places_free_points_points_on_curves_midpoints_and_centres() {
    let mut h = window();
    start(&mut h);
    // a line and a circle to put points on
    draw_line(&mut h, [-20.0, -20.0], [30.0, -20.0]);
    tool(&mut h, "Circle");
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [30.0, 20.0]);
    idle(&mut h);
    let line = entities_of(&h, "line")[0]["id"].as_u64().unwrap();
    let circle = entities_of(&h, "circle")[0].clone();
    tool(&mut h, "Point");
    assert_eq!(tool_is(&h), Tool::Point);
    // a click in the open: a free point at the grid place clicked
    click_at(&mut h, [-30.0, 10.0]);
    idle(&mut h);
    let free = entities_of(&h, "point");
    assert_eq!(free.len(), 1);
    assert!(near(free[0]["at"][0].as_f64().unwrap(), -30.0));
    assert!(near(free[0]["at"][1].as_f64().unwrap(), 10.0));
    // a click on the line, off the grid: held on it by a constraint, y is the line's
    click_at(&mut h, [13.0, -20.0]);
    idle(&mut h);
    let on = constraints_of(&h, "point_on");
    assert_eq!(on.len(), 1, "{on:?}");
    assert_eq!(on[0]["entities"], json!([line]));
    let pid = on[0]["points"][0].as_u64().unwrap();
    let (x, y) = point_xy(&h, pid);
    assert!(near(x, 13.0) && near(y, -20.0), "{x}, {y}");
    // a click on the middle of the line: the midpoint, (-20 + 30) / 2 = 5
    click_at(&mut h, [5.0, -20.0]);
    idle(&mut h);
    let mid = constraints_of(&h, "midpoint");
    assert_eq!(mid.len(), 1);
    let (x, y) = point_xy(&h, mid[0]["points"][0].as_u64().unwrap());
    assert!(near(x, 5.0) && near(y, -20.0), "{x}, {y}");
    // a click on the centre of the circle: a point entity on the centre point itself
    click_at(&mut h, [20.0, 20.0]);
    idle(&mut h);
    let centre = circle["points"][0].clone();
    assert!(
        entities_of(&h, "point")
            .iter()
            .any(|p| p["points"] == json!([centre])),
        "a sketch point on the circle's centre"
    );
    // nothing is a curve: the points are no profile
    assert_eq!(view(&h).regions, Some(1), "only the circle encloses");
    let before = entities_of(&h, "point").len();
    assert_eq!(before, 4);
    // the new point can be dimensioned like any other: from the free one to the origin
    tool(&mut h, "Select");
    // Select it with a click and delete it with the Delete key
    click_at(&mut h, [-30.0, 10.0]);
    assert_eq!(edit(&h).selection.len(), 1);
    h.key_press(egui::Key::Delete);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(entities_of(&h, "point").len(), before - 1);
    // undo brings it back, redo takes it away again
    call(&h, "session.undo", json!({}));
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    assert_eq!(entities_of(&h, "point").len(), before);
    call(&h, "session.redo", json!({}));
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    assert_eq!(entities_of(&h, "point").len(), before - 1);
    // the sketch is saved, closed and opened again with its points
    call(&h, "session.undo", json!({}));
    h.get_by_label("Finish Sketch").click();
    h.run_steps(3);
    let r = call(
        &h,
        "document.save",
        json!({"path": "points.sforge", "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let path = r["result"]["path"].as_str().unwrap().to_owned();
    h.state_mut().shell.close_document(0, false);
    settle(&mut h, "the document closed", |a| {
        !a.shell
            .docs
            .iter()
            .any(|d| d.features.iter().any(|f| f.kind == "sketch"))
    });
    let r = call(&h, "document.open", json!({"path": path}));
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the file", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.features.iter().any(|f| f.kind == "sketch"))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.features.iter().any(|f| f.kind == "sketch"))
        .unwrap();
    h.state_mut().shell.show_document(at);
    let id = h.state().shell.docs[at]
        .features
        .iter()
        .find(|f| f.kind == "sketch")
        .unwrap()
        .id;
    h.state_mut().shell.sketch_enter(id);
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    assert_eq!(entities_of(&h, "point").len(), before);
    assert_eq!(constraints_of(&h, "midpoint").len(), 1);
}

// ---------------------------------------------------------------------------------------- arcs

#[test]
fn the_three_point_arc_goes_through_its_three_clicks_whichever_way_round() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "3-Point Arc");
    // start (30, 0), end (-30, 0), then a place on the arc (0, 30): the circle about the origin
    click_all(&mut h, &[[30.0, 0.0], [-30.0, 0.0], [0.0, 30.0]]);
    idle(&mut h);
    let arcs = entities_of(&h, "arc");
    assert_eq!(arcs.len(), 1);
    let a = &arcs[0];
    assert!(near(a["radius"].as_f64().unwrap(), 30.0), "{a}");
    assert!(
        near(a["center"][0].as_f64().unwrap(), 0.0) && near(a["center"][1].as_f64().unwrap(), 0.0)
    );
    assert!(
        near(a["start_deg"].as_f64().unwrap(), 0.0) && near(a["end_deg"].as_f64().unwrap(), 180.0)
    );
    // the other way round, through (0, -30): the lower half
    click_all(&mut h, &[[30.0, 0.0], [-30.0, 0.0], [0.0, -30.0]]);
    idle(&mut h);
    let arcs = entities_of(&h, "arc");
    assert_eq!(arcs.len(), 2);
    let b = &arcs[1];
    assert!(near(b["radius"].as_f64().unwrap(), 30.0));
    let sweep = b["end_deg"].as_f64().unwrap() - b["start_deg"].as_f64().unwrap();
    assert!(near(sweep, 180.0), "{b}");
    assert!(
        near(b["start_deg"].as_f64().unwrap().rem_euclid(360.0), 180.0),
        "{b}"
    );
    // three clicks on one line make no arc, and say so
    click_all(&mut h, &[[-40.0, 40.0], [-20.0, 40.0], [-30.0, 40.0]]);
    idle(&mut h);
    assert_eq!(entities_of(&h, "arc").len(), 2);
    assert!(
        h.state().shell.status.contains("one line"),
        "{}",
        h.state().shell.status
    );
    // dragging from the start to the end and then clicking the third also draws it
    let at = screen(&h, [10.0, -45.0]);
    let to = screen(&h, [40.0, -45.0]);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.run_steps(2);
    click_at(&mut h, [25.0, -30.0]);
    idle(&mut h);
    assert_eq!(entities_of(&h, "arc").len(), 3);
}

#[test]
fn the_tangent_arc_leaves_the_end_of_a_line_without_a_corner() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [-40.0, -20.0], [0.0, -20.0]);
    tool(&mut h, "Tangent Arc");
    // a first click that is not on an end of a line or arc is refused
    click_at(&mut h, [-20.0, -20.0]);
    assert!(edit(&h).clicks.is_empty());
    assert!(
        h.state().shell.status.contains("end of a line"),
        "{}",
        h.state().shell.status
    );
    // the end (0, -20) heading +x, to (20, 0): n = (0, 1), t = (20^2 + 20^2) / (2 * 20) = 20,
    // so a quarter circle of radius 20 about the origin
    click_at(&mut h, [0.0, -20.0]);
    assert_eq!(edit(&h).clicks.len(), 1);
    // while the pointer is on its way the arc to it is shown: the same quarter circle
    match edit(&h).tangent_preview([20.0, 0.0]).as_slice() {
        [sf_gui::sketchedit::Shape::Arc(c, r, a0, a1)] => {
            assert!(
                near(c[0], 0.0) && near(c[1], 0.0) && near(*r, 20.0),
                "{c:?} {r}"
            );
            assert!(near(*a0, -90.0) && near(*a1, 0.0), "{a0} {a1}");
        }
        other => panic!("a preview arc, not {other:?}"),
    }
    click_at(&mut h, [20.0, 0.0]);
    idle(&mut h);
    let arcs = entities_of(&h, "arc");
    assert_eq!(arcs.len(), 1);
    let a = &arcs[0];
    assert!(near(a["radius"].as_f64().unwrap(), 20.0), "{a}");
    assert!(
        near(a["center"][0].as_f64().unwrap(), 0.0) && near(a["center"][1].as_f64().unwrap(), 0.0)
    );
    assert!(
        near(a["start_deg"].as_f64().unwrap(), -90.0) && near(a["end_deg"].as_f64().unwrap(), 0.0),
        "{a}"
    );
    assert_eq!(constraints_of(&h, "tangent").len(), 1);
    assert!(view(&h).solved && view(&h).conflicting.is_empty());
    // from the end of that arc, straight on: it continues round the same way, to (40, -20)?
    // the arc ends at (20, 0) heading +y; to (0, 20) is the half circle about (0, 0)... no: the
    // centre is on the normal (-1, 0): t = (20^2 + 20^2) / (2 * -20) = -20, centre (0, 0)
    click_at(&mut h, [20.0, 0.0]);
    click_at(&mut h, [0.0, 20.0]);
    idle(&mut h);
    let arcs = entities_of(&h, "arc");
    assert_eq!(arcs.len(), 2, "{arcs:?}");
    assert!(near(arcs[1]["radius"].as_f64().unwrap(), 20.0));
    assert_eq!(constraints_of(&h, "tangent").len(), 2);
    assert!(view(&h).solved);
}

// ------------------------------------------------------------------------------ own dimensions

#[test]
fn the_angle_tool_sets_the_angle_between_two_lines() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [-40.0, -30.0], [0.0, -30.0]);
    draw_line(&mut h, [0.0, -30.0], [25.0, -5.0]);
    press(&mut h, "Angle");
    assert!(edit(&h).dim.armed && edit(&h).dim.only == Some("angle"));
    click_at(&mut h, [-20.0, -30.0]);
    assert_eq!(edit(&h).dim.picks.len(), 1);
    assert!(box_text(&h).is_none());
    click_at(&mut h, [12.5, -17.5]);
    assert_eq!(edit(&h).dim.picks.len(), 2);
    click_at(&mut h, [10.0, -22.0]);
    h.run_steps(3);
    // the second line leaves at 45 degrees from the first
    assert_eq!(box_text(&h).as_deref(), Some("45"));
    type_and_enter(&mut h, "60");
    idle(&mut h);
    let d = constraints_of(&h, "angle");
    assert_eq!(d.len(), 1);
    assert!(near(d[0]["value"].as_f64().unwrap(), 60.0));
    let lines = entities_of(&h, "line");
    let dir = |e: &Value| {
        let (a, b) = (e["from"].clone(), e["to"].clone());
        (b[1].as_f64().unwrap() - a[1].as_f64().unwrap())
            .atan2(b[0].as_f64().unwrap() - a[0].as_f64().unwrap())
    };
    let turn = (dir(&lines[1]) - dir(&lines[0]))
        .to_degrees()
        .rem_euclid(360.0);
    assert!((turn - 60.0).abs() < 1e-4, "{turn}");
    assert!(view(&h).solved);
}

#[test]
fn the_angle_follows_the_pointer_to_the_corner_it_is_placed_in() {
    let mut h = window();
    start(&mut h);
    // two lines that cross at the origin, 71 degrees apart
    let t = 71.0_f64.to_radians();
    // (drawn by the command: the mouse would snap the 71 degrees to the grid)
    let f = feature(&h);
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": f, "from": [-40, 0], "to": [0, 0]}),
    );
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": f, "from": [0, 0], "to": [30.0 * t.cos(), 30.0 * t.sin()]}),
    );
    settle(&mut h, "both lines", |a| {
        a.shell
            .sketch
            .as_ref()
            .and_then(|s| s.view.as_ref())
            .is_some_and(|v| v.entities.len() >= 2)
    });
    idle(&mut h);
    // the pointer at 35, 125, 215 and 305 degrees round the crossing: the corners between the
    // directions of the lines (0 and 71 degrees, and the opposite rays 180 and 251)
    // are 71, 109, 71 and 109 degrees
    for (q, at, want) in [
        (0_u64, 35.0_f64, 71.0_f64),
        (1, 125.0, 109.0),
        (2, 215.0, 71.0),
        (3, 305.0, 109.0),
    ] {
        // (the tool stays on after a Cancel; a second press would switch it off)
        if !edit(&h).dim.armed {
            press(&mut h, "Angle");
        }
        assert!(edit(&h).dim.armed, "armed");
        click_at(&mut h, [-20.0, 0.0]);
        assert_eq!(edit(&h).dim.picks.len(), 1, "{:?}", view(&h).entities);
        click_at(&mut h, [15.0 * t.cos(), 15.0 * t.sin()]);
        assert_eq!(edit(&h).dim.picks.len(), 2);
        let r = 14.0;
        let place = [r * at.to_radians().cos(), r * at.to_radians().sin()];
        click_at(&mut h, place);
        h.run_steps(3);
        let shown: f64 = box_text(&h).unwrap().parse().unwrap();
        // the lines run to the directions 0 and 71 degrees, the first from its far end
        let (d1, d2) = ([1.0_f64, 0.0], [t.cos(), t.sin()]);
        let (s1, s2) = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)][q as usize];
        let dot = s1 * s2 * (d1[0] * d2[0] + d1[1] * d2[1]);
        assert!(
            (shown - dot.acos().to_degrees()).abs() < 1e-3,
            "{q}: {shown}"
        );
        assert!((shown - want).abs() < 1e-3, "{q}: {shown}");
        if q < 3 {
            press(&mut h, "Cancel");
            assert!(box_text(&h).is_none());
        }
    }
    // the last one is set: 109 degrees in the corner below the first line, kept as asked
    type_and_enter(&mut h, "100");
    idle(&mut h);
    let d = constraints_of(&h, "angle");
    assert_eq!(d.len(), 1);
    assert_eq!(d[0]["quadrant"], json!(3));
    assert!(near(d[0]["value"].as_f64().unwrap(), 100.0));
    let lines = entities_of(&h, "line");
    let dir = |e: &Value| {
        let (a, b) = (e["from"].clone(), e["to"].clone());
        [
            b[0].as_f64().unwrap() - a[0].as_f64().unwrap(),
            b[1].as_f64().unwrap() - a[1].as_f64().unwrap(),
        ]
    };
    let (u, v) = (dir(&lines[0]), dir(&lines[1]));
    let cos = (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1]));
    // corner 3 is between the first ray and the opposite of the second: 100, so the rays 80
    assert!((cos.acos().to_degrees() - 80.0).abs() < 1e-3, "{cos}");
    assert!(view(&h).solved);
    // the dimension is drawn on the screen again from the stored corner
    assert_eq!(
        view(&h)
            .constraints
            .iter()
            .find(|c| c.kind == "angle")
            .unwrap()
            .quadrant,
        Some(3)
    );
}

#[test]
fn the_radius_tool_sets_a_radius_and_a_reference_dimension_follows_the_geometry() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Circle");
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [30.0, 20.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    press(&mut h, "Radius");
    click_at(&mut h, [30.0, 20.0]);
    click_at(&mut h, [35.0, 28.0]);
    h.run_steps(3);
    assert_eq!(box_text(&h).as_deref(), Some("10"));
    type_and_enter(&mut h, "12.5");
    idle(&mut h);
    let r = constraints_of(&h, "radius");
    assert_eq!(r.len(), 1);
    assert!(near(
        entities_of(&h, "circle")[0]["radius"].as_f64().unwrap(),
        12.5
    ));
    let driver = r[0]["id"].as_u64().unwrap();
    // a reference dimension of the same circle: the Diameter button, with the box's tick set
    tool(&mut h, "Select");
    click_at(&mut h, [32.5, 20.0]);
    press(&mut h, "Diameter");
    h.run_steps(3);
    h.get_by_label("Reference dimension").click();
    h.run_steps(2);
    type_and_enter(&mut h, "1");
    idle(&mut h);
    let reference = constraints_of(&h, "diameter");
    assert_eq!(reference.len(), 1);
    assert_eq!(reference[0]["driving"], json!(false));
    // it shows the diameter the geometry has (2 x 12.5), not the 1 that was typed
    assert!(
        near(reference[0]["value"].as_f64().unwrap(), 25.0),
        "{reference:?}"
    );
    assert!(view(&h).solved && view(&h).conflicting.is_empty());
    // the list shows it in brackets on the canvas text and its number box is not editable
    let name = reference[0]["name"].as_str().unwrap().to_owned();
    let c = view(&h)
        .constraints
        .into_iter()
        .find(|c| c.name == name)
        .unwrap();
    assert_eq!(sf_gui::sketchdim::text_of(&c, true), "(\u{d8}25)");
    // the driver changes to 15: the reference follows to 30
    let driver_name = view(&h)
        .constraints
        .iter()
        .find(|c| c.id == driver)
        .unwrap()
        .name
        .clone();
    type_into(&mut h, &format!("{driver_name} value"), "15");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    let reference = constraints_of(&h, "diameter");
    assert!(
        near(reference[0]["value"].as_f64().unwrap(), 30.0),
        "{reference:?}"
    );
    // made to drive with the tick box of its row: it keeps 30 and nothing conflicts
    h.get_by_label(&format!("{name} driving")).click();
    h.run_steps(3);
    idle(&mut h);
    let now = constraints_of(&h, "diameter");
    assert_eq!(now[0]["driving"], json!(true));
    assert!(near(now[0]["value"].as_f64().unwrap(), 30.0));
    assert!(view(&h).solved && view(&h).conflicting.is_empty());
}

#[test]
fn the_arc_length_tool_sets_radius_times_sweep() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Arc");
    click_all(&mut h, &[[0.0, 0.0], [20.0, 0.0], [0.0, 20.0]]);
    idle(&mut h);
    tool(&mut h, "Select");
    // fix the radius first, so the length can only change the sweep
    press(&mut h, "Radius");
    click_at(&mut h, [14.0, 14.0]);
    click_at(&mut h, [25.0, 25.0]);
    type_and_enter(&mut h, "20");
    idle(&mut h);
    press(&mut h, "Arc Length");
    assert!(edit(&h).dim.only == Some("arc_length"));
    click_at(&mut h, [14.0, 14.0]);
    click_at(&mut h, [30.0, 30.0]);
    h.run_steps(3);
    // a quarter circle of radius 20: 20 * pi / 2
    let quarter = 20.0 * std::f64::consts::FRAC_PI_2;
    let shown: f64 = box_text(&h).unwrap().parse().unwrap();
    assert!((shown - quarter).abs() < 1e-3, "{shown}");
    type_and_enter(&mut h, "50");
    idle(&mut h);
    let a = entities_of(&h, "arc")[0].clone();
    let sweep = (a["end_deg"].as_f64().unwrap() - a["start_deg"].as_f64().unwrap()).to_radians();
    assert!(
        (a["radius"].as_f64().unwrap() * sweep - 50.0).abs() < 1e-4,
        "{a}"
    );
    assert_eq!(constraints_of(&h, "arc_length").len(), 1);
}

#[test]
fn the_symmetric_dimension_is_twice_the_distance_from_the_axis() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [0.0, -20.0], [0.0, 20.0]);
    // hold the axis where it is
    click_at(&mut h, [0.0, 10.0]);
    press(&mut h, "Grounded");
    idle(&mut h);
    tool(&mut h, "Point");
    click_at(&mut h, [20.0, 10.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    press(&mut h, "Symmetric Dim");
    assert!(edit(&h).dim.only == Some("distance_sym"));
    click_at(&mut h, [20.0, 10.0]);
    click_at(&mut h, [0.0, 15.0]);
    click_at(&mut h, [10.0, 25.0]);
    h.run_steps(3);
    assert_eq!(
        box_text(&h).as_deref(),
        Some("40"),
        "twice the 20 it is from the axis"
    );
    type_and_enter(&mut h, "30");
    idle(&mut h);
    let d = constraints_of(&h, "distance_sym");
    assert_eq!(d.len(), 1);
    let pid = d[0]["points"][0].as_u64().unwrap();
    let (x, y) = point_xy(&h, pid);
    assert!(near(x.abs(), 15.0), "x = {x}");
    assert!(near(y, 10.0), "y = {y}");
}

// ------------------------------------------------------------------------------------ conflicts

#[test]
fn conflicting_constraints_are_listed_by_name_with_a_delete_button_for_each() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [-40.0, 30.0], [-30.0, 30.0]);
    draw_line(&mut h, [0.0, 0.0], [10.0, 0.0]);
    let f = feature(&h);
    let lines = entities_of(&h, "line");
    let ends = |i: usize| -> Vec<u64> {
        lines[i]["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_u64().unwrap())
            .collect()
    };
    let calm = call(
        &h,
        "sketch.constrain",
        json!({"sketch": f, "kind": "distance", "points": ends(0), "value": 10}),
    );
    assert_eq!(calm["ok"], json!(true));
    let a = call(
        &h,
        "sketch.constrain",
        json!({"sketch": f, "kind": "distance", "points": ends(1), "value": 10}),
    );
    let b = call(
        &h,
        "sketch.constrain",
        json!({"sketch": f, "kind": "distance", "points": ends(1), "value": 20}),
    );
    let (ia, ib) = (
        a["result"]["constraint"].as_u64().unwrap(),
        b["result"]["constraint"].as_u64().unwrap(),
    );
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.conflicts.len(), 2, "{:?}", v.conflicts);
    let mut ids: Vec<u64> = v.conflicts.iter().map(|c| c.constraint).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec![ia, ib], "the unrelated dimension is not blamed");
    assert!(
        v.conflicts
            .iter()
            .any(|c| c.description.contains("20") && c.description.contains("distance"))
    );
    // the badge says so, and each has a button
    assert!(h.query_by_label("Conflicts (2)").is_some());
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        &format!("Delete conflicting constraint {ia}"),
    );
    // delete the newer one: the sketch solves
    press(&mut h, &format!("Delete conflicting constraint {ib}"));
    idle(&mut h);
    let v = view(&h);
    assert!(v.conflicts.is_empty() && v.solved, "{:?}", v.conflicts);
    assert!(h.query_by_label("Conflicts (2)").is_none());
    // undo puts the conflict back
    call(&h, "session.undo", json!({}));
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    assert_eq!(view(&h).conflicts.len(), 2);
}

// ---------------------------------------------------------------------------------- DXF import

#[test]
fn the_import_dxf_window_reads_a_drawing_into_the_sketch_in_one_undoable_step() {
    let mut h = window();
    start(&mut h);
    let dir = std::env::temp_dir().join(format!("sf-skdxf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pairs = |items: &[(i64, &str)]| -> String {
        items.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
    };
    let mut text = pairs(&[
        (0, "SECTION"),
        (2, "HEADER"),
        (9, "$INSUNITS"),
        (70, "1"),
        (0, "ENDSEC"),
        (0, "SECTION"),
        (2, "ENTITIES"),
    ]);
    for (a, b) in [
        ((0, 0), (2, 0)),
        ((2, 0), (2, 1)),
        ((2, 1), (0, 1)),
        ((0, 1), (0, 0)),
    ] {
        text += &pairs(&[
            (0, "LINE"),
            (8, "0"),
            (10, &a.0.to_string()),
            (20, &a.1.to_string()),
            (11, &b.0.to_string()),
            (21, &b.1.to_string()),
        ]);
    }
    text += &pairs(&[(0, "SPLINE"), (8, "0"), (0, "ENDSEC"), (0, "EOF")]);
    let path = dir.join("plate.dxf");
    std::fs::write(&path, text).unwrap();
    let path = path.to_str().unwrap().to_owned();
    // the button opens the window; Cancel closes it and sends nothing
    press(&mut h, "Import DXF");
    assert!(edit(&h).dxf_in.open);
    press(&mut h, "Import DXF Cancel");
    assert!(!edit(&h).dxf_in.open);
    assert_eq!(entities_of(&h, "line").len(), 0);
    // a missing file is said, not sent
    press(&mut h, "Import DXF");
    press(&mut h, "Import DXF OK");
    assert!(edit(&h).dxf_in.open, "still open: no file was chosen");
    assert!(h.query_by_label("Choose a DXF file.").is_some());
    // a scale of nothing is said, not sent
    type_into(&mut h, "DXF file", &path);
    type_into(&mut h, "Scale", "0");
    press(&mut h, "Import DXF OK");
    assert!(edit(&h).dxf_in.open);
    assert!(
        h.query_by_label("The scale must be more than zero.")
            .is_some()
    );
    type_into(&mut h, "Scale", "1");
    // the file's own unit (inches): 2 x 1 in = 50.8 x 25.4 mm
    press(&mut h, "Import DXF OK");
    idle(&mut h);
    assert!(!edit(&h).dxf_in.open);
    assert_eq!(entities_of(&h, "line").len(), 4);
    let (lo, hi) = view(&h).bounds();
    assert!(
        near(hi[0] - lo[0], 50.8) && near(hi[1] - lo[1], 25.4),
        "{lo:?} {hi:?}"
    );
    assert_eq!(view(&h).regions, Some(1), "the outline is a closed profile");
    assert!(
        h.state().shell.status.contains("SPLINE"),
        "{}",
        h.state().shell.status
    );
    // one undo takes all four lines away
    call(&h, "session.undo", json!({}));
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    assert_eq!(entities_of(&h, "line").len(), 0);
    // millimetres by choice from the unit list: 2 x 1 mm
    press(&mut h, "Import DXF");
    type_into(&mut h, "DXF file", &path);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Drawing unit")
        .click();
    h.run_steps(3);
    h.get_by_label("Millimetres").click();
    h.run_steps(3);
    press(&mut h, "Import DXF OK");
    idle(&mut h);
    let (lo, hi) = view(&h).bounds();
    assert!(
        near(hi[0] - lo[0], 2.0) && near(hi[1] - lo[1], 1.0),
        "{lo:?} {hi:?}"
    );
}
