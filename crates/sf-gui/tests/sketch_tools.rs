#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The edit tools of the sketch window: the ellipse, trim, extend, split, offset, fillet and
//! chamfer, mirror, the patterns, move, copy, rotate and scale. The clicks are real pointer events
//! on the canvas; what they did is compared with the geometry worked out by formula and with what
//! the same command makes when an agent sends it to another session.

use std::f64::consts::PI;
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
use sf_gui::sketchedit::{SketchView, Tool, V2, build, ellipse_of, ellipse_param, ellipse_points};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sktools-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    // these tests are about the edit tools and compare what they make with the commands; the
    // constraints inferred while the curves are drawn are tested in sketch_infer_ui.rs
    shell.sketch_infer = false;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 900.0))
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

fn shift_click(h: &mut Harness<'static, App>, p: V2) {
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    h.run_steps(1);
    click_at(h, p);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(1);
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

fn press(h: &mut Harness<'static, App>, label: &str) {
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

fn sent(h: &Harness<'static, App>) -> u64 {
    h.state().shell.sketch.as_ref().unwrap().sent
}

// ------------------------------------------------------------------------------ comparing

fn round(v: &Value) -> Value {
    match v {
        Value::Number(n) => {
            let x = n.as_f64().unwrap();
            json!((x * 1000.0).round() / 1000.0 + 0.0)
        }
        Value::Array(a) => Value::Array(a.iter().map(round).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), round(v))).collect()),
        other => other.clone(),
    }
}

/// What a sketch is, without the numbers its parts were given: the curves (ids and the points they
/// use left out, the rest to three decimals), the kinds of constraint, the points and the freedom.
fn canon(info: &Value) -> Value {
    let mut ents: Vec<String> = info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let mut e = e.clone();
            e.as_object_mut().unwrap().remove("id");
            e.as_object_mut().unwrap().remove("points");
            round(&e).to_string()
        })
        .collect();
    ents.sort();
    let mut kinds: Vec<String> = info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kind"].as_str().unwrap().to_owned())
        .collect();
    kinds.sort();
    json!({
        "entities": ents,
        "constraints": kinds,
        "points": info["points"].as_array().unwrap().len(),
        "dof": info["status"]["degrees_of_freedom"],
    })
}

fn ids_of(info: &Value, kind: &str) -> Vec<u64> {
    info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .map(|e| e["id"].as_u64().unwrap())
        .collect()
}

fn of_kind(info: &Value, kind: &str) -> Vec<Value> {
    info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .cloned()
        .collect()
}

/// The same sketch made the way an agent would, in another session: each step is a command
/// without its `sketch`, which is put in. Returns `sketch.info` at the end.
fn agent(steps: &[(&str, Value)]) -> Value {
    let other = sf_mcp::start_session(None);
    assert_eq!(
        other.call_as("t", "part.new", json!({"title": "Q"}))["ok"],
        json!(true)
    );
    let s = other.call_as("t", "sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    for (n, a) in steps {
        let mut a = a.clone();
        a["sketch"] = s.clone();
        let r = other.call_as("t", n, a);
        assert_eq!(r["ok"], json!(true), "{n}: {r}");
    }
    other.call_as("t", "sketch.info", json!({"sketch": s}))["result"].clone()
}

/// The volume of the sketch pushed out `height`, in the window's part.
fn extruded_volume(h: &Harness<'static, App>, sk: i64, height: f64) -> f64 {
    let e = call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": height}),
    );
    assert_eq!(e["result"]["built"], json!(true), "{e}");
    call(h, "part.measure", json!({}))["result"]["total_volume"]
        .as_f64()
        .unwrap()
}

fn agent_volume(steps: &[(&str, Value)], height: f64) -> f64 {
    let other = sf_mcp::start_session(None);
    other.call_as("t", "part.new", json!({"title": "Q"}));
    let s = other.call_as("t", "sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    for (n, a) in steps {
        let mut a = a.clone();
        a["sketch"] = s.clone();
        assert_eq!(other.call_as("t", n, a)["ok"], json!(true));
    }
    let e = other.call_as(
        "t",
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": height}),
    );
    assert_eq!(e["result"]["built"], json!(true), "{e}");
    other.call_as("t", "part.measure", json!({}))["result"]["total_volume"]
        .as_f64()
        .unwrap()
}

/// Undo through the window and wait until the canvas shows what was there before.
fn undo_to(h: &mut Harness<'static, App>, f: i64, before: &Value) {
    h.state_mut().shell.run_command("Undo");
    let want = before.clone();
    settle(h, "the undo in the session", |a| {
        let r = a.shell.live.as_ref().unwrap().host.call_as(
            "test",
            "sketch.info",
            json!({"sketch": f}),
        );
        canon(&r["result"]) == want
    });
    let n = before["entities"].as_array().unwrap().len();
    settle(h, "the canvas to follow the undo", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| s.view.as_ref().is_some_and(|v| v.entities.len() == n))
    });
    idle(h);
    assert_eq!(canon(&info(h, f)), *before);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn close_to(p: &Value, x: f64, y: f64) -> bool {
    near(p[0].as_f64().unwrap(), x) && near(p[1].as_f64().unwrap(), y)
}

fn status(h: &Harness<'static, App>) -> String {
    h.state().shell.status.clone()
}

// --------------------------------------------------------------------------------- ellipse

#[test]
fn an_ellipse_is_three_clicks_and_is_the_ellipse_the_command_makes_and_extrudes_to_pi_a_b_h() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Ellipse");
    h.get_by_label("Ellipse: click the centre");
    click_at(&mut h, [5.0, 5.0]);
    h.get_by_label("Ellipse: click the end of the major axis");
    click_at(&mut h, [25.0, 5.0]);
    assert!(
        view(&h).entities.is_empty(),
        "two clicks draw nothing yet, the minor radius is still to come"
    );
    click_at(&mut h, [5.0, 15.0]);
    idle(&mut h);
    let i = info(&h, f);
    let el = of_kind(&i, "ellipse");
    assert_eq!(el.len(), 1, "{i}");
    let e = &el[0];
    // a = |(25,5) - (5,5)| = 20 and b = the distance of (5,15) from the major axis y = 5: 10
    assert!(near(e["major_radius"].as_f64().unwrap(), 20.0), "{e}");
    assert!(near(e["minor_radius"].as_f64().unwrap(), 10.0), "{e}");
    assert!(near(e["rotation_deg"].as_f64().unwrap(), 0.0), "{e}");
    assert!(close_to(&e["center"], 5.0, 5.0), "{e}");
    // the same as the command, sent to another session
    let want = agent(&[(
        "sketch.add_ellipse",
        json!({"center": [5, 5], "major_radius": 20, "minor_radius": 10}),
    )]);
    assert_eq!(canon(&i), canon(&want));
    // pushed out: the volume is pi a b h
    let v = extruded_volume(&h, f, 7.0);
    let formula = PI * 20.0 * 10.0 * 7.0;
    assert!(
        (v - formula).abs() < 1e-6 * formula,
        "{v} against {formula}"
    );
    let w = agent_volume(
        &[(
            "sketch.add_ellipse",
            json!({"center": [5, 5], "major_radius": 20, "minor_radius": 10}),
        )],
        7.0,
    );
    assert!((v - w).abs() < 1e-9 * v, "{v} and the command's {w}");
}

#[test]
fn a_turned_ellipse_takes_its_turn_from_the_major_axis_clicks() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Ellipse");
    // the major axis runs up and to the right: (0,0)->(30,40) is 50 long at atan2(40,30)
    click_all(
        &mut h,
        [[-10.0, -10.0], [20.0, 30.0], [-30.0, 5.0]].as_slice(),
    );
    idle(&mut h);
    let e = &of_kind(&info(&h, f), "ellipse")[0].clone();
    let rot = (40.0f64).atan2(30.0).to_degrees();
    assert!(near(e["major_radius"].as_f64().unwrap(), 50.0), "{e}");
    assert!(near(e["rotation_deg"].as_f64().unwrap(), rot), "{e}");
    // the minor radius is the distance of (-30,5) from the line through (-10,-10) along (3,4):
    // |(-20)*4 - 15*3| / 5 = |-80 - 45| / 5 = 25
    assert!(near(e["minor_radius"].as_f64().unwrap(), 25.0), "{e}");
}

#[test]
fn a_turned_ellipse_is_picked_where_the_curve_is_and_not_where_it_would_be_unturned() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    // a = 40, b = 15, turned 30 degrees, centre (0, 30)
    let r = call(
        &h,
        "sketch.add_ellipse",
        json!({"sketch": f, "center": [0, 30], "major_radius": 40, "minor_radius": 15,
               "rotation_deg": 30}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    let id = ids_of(&info(&h, f), "ellipse")[0];
    tool(&mut h, "Select");
    // the curve at parametric 50 degrees: (a cos t, b sin t) turned by 30 degrees
    let (t, rot) = (50f64.to_radians(), 30f64.to_radians());
    let (x, y) = (40.0 * t.cos(), 15.0 * t.sin());
    let on = [
        x * rot.cos() - y * rot.sin(),
        30.0 + x * rot.sin() + y * rot.cos(),
    ];
    click_at(&mut h, on);
    assert_eq!(
        h.state().shell.sketch.as_ref().unwrap().selection,
        vec![sf_gui::sketchedit::Pick::Entity(id)],
        "a click on the curve at {on:?}"
    );
    // the same place, turned the other way, is on the unturned curve, 11 mm or more off this one
    click_at(&mut h, [-60.0, -30.0]);
    assert!(
        h.state()
            .shell
            .sketch
            .as_ref()
            .unwrap()
            .selection
            .is_empty()
    );
    let off = [
        x * rot.cos() + y * rot.sin(),
        30.0 - x * rot.sin() + y * rot.cos(),
    ];
    click_at(&mut h, off);
    assert!(
        h.state()
            .shell
            .sketch
            .as_ref()
            .unwrap()
            .selection
            .is_empty(),
        "{off:?} is not on the turned ellipse"
    );
}

#[test]
fn an_ellipse_whose_minor_radius_would_be_the_longer_is_refused_with_the_reason() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Ellipse");
    click_all(&mut h, [[0.0, 10.0], [10.0, 10.0], [0.0, 30.0]].as_slice());
    idle(&mut h);
    assert!(view(&h).entities.is_empty());
    assert!(
        status(&h).contains("minor radius is longer"),
        "{}",
        status(&h)
    );
}

#[test]
fn an_elliptic_arc_is_five_clicks_from_the_start_angle_to_the_end_angle() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Elliptic Arc");
    click_all(
        &mut h,
        [[5.0, 5.0], [25.0, 5.0], [5.0, 15.0], [5.0, 15.0]].as_slice(),
    );
    assert!(view(&h).entities.is_empty(), "four clicks are not enough");
    click_at(&mut h, [-15.0, 5.0]);
    idle(&mut h);
    let i = info(&h, f);
    let a = &of_kind(&i, "elliptic_arc");
    assert_eq!(a.len(), 1, "{i}");
    // the start (5,15) is the top of the ellipse: parametric 90; the end (-15,5) its left end: 180
    assert!(near(a[0]["start_deg"].as_f64().unwrap(), 90.0), "{}", a[0]);
    assert!(near(a[0]["end_deg"].as_f64().unwrap(), 180.0), "{}", a[0]);
    assert!(near(a[0]["major_radius"].as_f64().unwrap(), 20.0));
    assert!(near(a[0]["minor_radius"].as_f64().unwrap(), 10.0));
    let want = agent(&[(
        "sketch.add_elliptic_arc",
        json!({"center": [5, 5], "major_radius": 20, "minor_radius": 10,
               "start_deg": 90, "end_deg": 180}),
    )]);
    assert_eq!(canon(&i), canon(&want));
}

#[test]
fn an_ellipse_is_picked_dragged_and_deleted_like_a_circle_and_undo_brings_it_back() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Ellipse");
    click_all(&mut h, [[5.0, 5.0], [25.0, 5.0], [5.0, 15.0]].as_slice());
    idle(&mut h);
    let drawn = canon(&info(&h, f));
    tool(&mut h, "Select");
    // the top of the ellipse is on the curve, away from its points
    click_at(&mut h, [5.0, 15.0]);
    let sel = h.state().shell.sketch.as_ref().unwrap().selection.clone();
    let id = ids_of(&info(&h, f), "ellipse")[0];
    assert_eq!(sel, vec![sf_gui::sketchedit::Pick::Entity(id)]);
    // and a click that is off the curve by more than the reach picks nothing
    click_at(&mut h, [5.0, 5.0]);
    assert!(
        !matches!(
            h.state()
                .shell
                .sketch
                .as_ref()
                .unwrap()
                .selection
                .as_slice(),
            [sf_gui::sketchedit::Pick::Entity(_)]
        ),
        "the middle of the ellipse is not on it"
    );
    // the end of the major axis is a point: drag it from (25,5) to (35,5): the major radius is 30
    let (from, to) = (screen(&h, [25.0, 5.0]), screen(&h, [35.0, 5.0]));
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=4 {
        h.hover_at(from + (to - from) * (k as f32 / 4.0));
        h.run_steps(2);
    }
    h.drop_at(to);
    h.run_steps(2);
    idle(&mut h);
    let e = of_kind(&info(&h, f), "ellipse")[0].clone();
    assert!(near(e["major_radius"].as_f64().unwrap(), 30.0), "{e}");
    assert!(near(e["minor_radius"].as_f64().unwrap(), 10.0), "{e}");
    assert!(close_to(&e["center"], 5.0, 5.0), "{e}");
    // a drag is a number of small moves, each a step of its own: undo until it is as drawn
    for _ in 0..12 {
        if canon(&info(&h, f)) == drawn {
            break;
        }
        h.state_mut().shell.run_command("Undo");
        h.run_steps(6);
        std::thread::sleep(Duration::from_millis(60));
    }
    idle(&mut h);
    settle(&mut h, "the canvas to show the drawn ellipse", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| {
            s.view
                .as_ref()
                .is_some_and(|v| v.entities.iter().any(|e| (e.major - 20.0).abs() < 1e-6))
        })
    });
    assert_eq!(canon(&info(&h, f)), drawn);
    // delete the picked ellipse
    click_at(&mut h, [5.0, 15.0]);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    idle(&mut h);
    assert!(of_kind(&info(&h, f), "ellipse").is_empty());
    h.state_mut().shell.run_command("Undo");
    settle(&mut h, "the ellipse back", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| s.view.as_ref().is_some_and(|v| !v.entities.is_empty()))
    });
    assert_eq!(canon(&info(&h, f)), drawn);
}

#[test]
fn the_dimension_tool_asks_an_ellipse_which_radius_and_the_ellipse_follows() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Ellipse");
    click_all(&mut h, [[5.0, 5.0], [25.0, 5.0], [5.0, 15.0]].as_slice());
    idle(&mut h);
    let id = ids_of(&info(&h, f), "ellipse")[0];
    tool(&mut h, "Select");
    click_at(&mut h, [5.0, 15.0]);
    press(&mut h, "Dimension");
    // it starts with the major radius, as the ellipse has it now
    assert_eq!(
        h.get_by_label("Dimension value").value().as_deref(),
        Some("20")
    );
    // the other radius is a click away, and the number follows
    h.get_by_label("Minor radius").click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_label("Dimension value").value().as_deref(),
        Some("10")
    );
    h.get_by_label("Dimension value").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Dimension value").type_text("8");
    h.run_steps(2);
    h.get_by_label("Set dimension").click();
    h.run_steps(2);
    idle(&mut h);
    let i = info(&h, f);
    let e = &of_kind(&i, "ellipse")[0];
    assert!(near(e["minor_radius"].as_f64().unwrap(), 8.0), "{e}");
    assert!(near(e["major_radius"].as_f64().unwrap(), 20.0), "{e}");
    let c = i["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "radius_minor")
        .expect("a minor radius dimension");
    assert!(near(c["value"].as_f64().unwrap(), 8.0));
    assert_eq!(c["entities"], json!([id]));
    let want = agent(&[
        (
            "sketch.add_ellipse",
            json!({"center": [5, 5], "major_radius": 20, "minor_radius": 10}),
        ),
        (
            "sketch.constrain",
            json!({"kind": "radius_minor", "entities": [id], "value": 8}),
        ),
    ]);
    assert_eq!(canon(&i), canon(&want));
    // and the major one
    click_at(&mut h, [5.0, 13.0]);
    press(&mut h, "Dimension");
    h.get_by_label("Dimension value").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Dimension value").type_text("24");
    h.run_steps(2);
    h.get_by_label("Set dimension").click();
    h.run_steps(2);
    idle(&mut h);
    let e = of_kind(&info(&h, f), "ellipse")[0].clone();
    assert!(near(e["major_radius"].as_f64().unwrap(), 24.0), "{e}");
    assert!(near(e["minor_radius"].as_f64().unwrap(), 8.0), "{e}");
}

// ------------------------------------------------------------------------------------ trim

/// A line from (0,20) to (40,20) across a circle of radius 10 at (20,20).
fn line_across_circle(h: &mut Harness<'static, App>) -> Value {
    tool(h, "Line");
    click_all(h, [[0.0, 20.0], [40.0, 20.0]].as_slice());
    tool(h, "Circle");
    click_all(h, [[20.0, 20.0], [30.0, 20.0]].as_slice());
    idle(h);
    let f = feature(h);
    info(h, f)
}

fn across_steps() -> Vec<(&'static str, Value)> {
    vec![
        ("sketch.add_line", json!({"from": [0, 20], "to": [40, 20]})),
        (
            "sketch.add_circle",
            json!({"center": [20, 20], "radius": 10}),
        ),
    ]
}

#[test]
fn trim_cuts_the_clicked_piece_of_a_line_and_of_a_circle_and_undo_puts_each_back() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = line_across_circle(&mut h);
    let line = ids_of(&before, "line")[0];
    let circle = ids_of(&before, "circle")[0];
    let start_state = canon(&before);
    // the piece inside the circle goes: the line meets the circle at x = 10 and x = 30
    tool(&mut h, "Trim");
    h.get_by_label("Trim: click the piece of a line, arc or circle to remove");
    click_at(&mut h, [20.0, 20.0]);
    idle(&mut h);
    let i = info(&h, f);
    let mut lines: Vec<(f64, f64, f64, f64)> = of_kind(&i, "line")
        .iter()
        .map(|l| {
            let (a, b) = (l["from"].clone(), l["to"].clone());
            let (mut x0, mut x1) = (a[0].as_f64().unwrap(), b[0].as_f64().unwrap());
            assert!(near(a[1].as_f64().unwrap(), 20.0) && near(b[1].as_f64().unwrap(), 20.0));
            if x0 > x1 {
                std::mem::swap(&mut x0, &mut x1);
            }
            (
                x0,
                x1,
                a[1].as_f64().unwrap(),
                l["length"].as_f64().unwrap(),
            )
        })
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(lines.len(), 2, "{i}");
    assert!(near(lines[0].0, 0.0) && near(lines[0].1, 10.0), "{lines:?}");
    assert!(
        near(lines[1].0, 30.0) && near(lines[1].1, 40.0),
        "{lines:?}"
    );
    assert!(near(lines[0].3, 10.0) && near(lines[1].3, 10.0));
    let mut steps = across_steps();
    steps.push(("sketch.trim", json!({"entity": line, "at": [20, 20]})));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    let after_line = canon(&i);
    // the circle, crossed at both ends of the cut: the top goes and an arc is left
    click_at(&mut h, [20.0, 30.0]);
    idle(&mut h);
    let i = info(&h, f);
    assert!(of_kind(&i, "circle").is_empty(), "{i}");
    let arcs = of_kind(&i, "arc");
    assert_eq!(arcs.len(), 1, "{i}");
    let a = &arcs[0];
    assert!(near(a["radius"].as_f64().unwrap(), 10.0));
    let sweep =
        (a["end_deg"].as_f64().unwrap() - a["start_deg"].as_f64().unwrap()).rem_euclid(360.0);
    assert!(near(sweep, 180.0), "half a circle is left: {sweep}");
    steps.push(("sketch.trim", json!({"entity": circle, "at": [20, 30]})));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    // undo takes back one cut at a time
    undo_to(&mut h, f, &after_line);
    undo_to(&mut h, f, &start_state);
}

#[test]
fn trim_on_something_that_crosses_nothing_changes_nothing_and_says_why() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Line");
    click_all(&mut h, [[0.0, 20.0], [40.0, 20.0]].as_slice());
    idle(&mut h);
    let before = canon(&info(&h, f));
    tool(&mut h, "Trim");
    click_at(&mut h, [20.0, 20.0]);
    idle(&mut h);
    assert_eq!(canon(&info(&h, f)), before);
    let said = status(&h);
    assert!(
        said.starts_with("Could not ")
            && said.contains("does not cross anything")
            && !said.contains("sketch."),
        "{said}"
    );
    // a click on empty canvas sends nothing at all
    let n = sent(&h);
    click_at(&mut h, [20.0, -30.0]);
    idle(&mut h);
    assert_eq!(sent(&h), n);
    assert!(status(&h).contains("Click on a line"), "{}", status(&h));
}

// --------------------------------------------------------------------- extend and split

#[test]
fn extend_grows_the_end_nearer_the_click_up_to_the_wall() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Line");
    click_all(
        &mut h,
        [[0.0, 10.0], [20.0, 10.0], [40.0, 0.0], [40.0, 30.0]].as_slice(),
    );
    idle(&mut h);
    let before = info(&h, f);
    let start_state = canon(&before);
    let line = of_kind(&before, "line")
        .into_iter()
        .find(|l| near(l["length"].as_f64().unwrap(), 20.0))
        .unwrap();
    tool(&mut h, "Extend");
    // near the right end, so it is the right end that grows
    click_at(&mut h, [18.0, 10.0]);
    idle(&mut h);
    let i = info(&h, f);
    let grown = of_kind(&i, "line")
        .into_iter()
        .find(|l| l["id"] == line["id"])
        .unwrap();
    // the wall is at x = 40: the line now runs from 0 to 40
    assert!(near(grown["length"].as_f64().unwrap(), 40.0), "{grown}");
    let xs = [
        grown["from"][0].as_f64().unwrap(),
        grown["to"][0].as_f64().unwrap(),
    ];
    assert!(
        (near(xs[0], 0.0) && near(xs[1], 40.0)) || (near(xs[1], 0.0) && near(xs[0], 40.0)),
        "{grown}"
    );
    let want = agent(&[
        ("sketch.add_line", json!({"from": [0, 10], "to": [20, 10]})),
        ("sketch.add_line", json!({"from": [40, 0], "to": [40, 30]})),
        (
            "sketch.extend",
            json!({"entity": line["id"], "end": [18, 10]}),
        ),
    ]);
    assert_eq!(canon(&i), canon(&want));
    undo_to(&mut h, f, &start_state);
    // near the left end it is the left end that would grow, and nothing is there to stop it
    click_at(&mut h, [2.0, 10.0]);
    idle(&mut h);
    assert_eq!(canon(&info(&h, f)), start_state);
    let said = status(&h);
    assert!(
        said.starts_with("Could not ")
            && said.contains("Nothing is in the way")
            && !said.contains("sketch."),
        "{said}"
    );
}

#[test]
fn split_cuts_a_line_in_two_where_it_was_clicked() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Line");
    click_all(&mut h, [[0.0, 10.0], [40.0, 10.0]].as_slice());
    idle(&mut h);
    let start_state = canon(&info(&h, f));
    let line = ids_of(&info(&h, f), "line")[0];
    tool(&mut h, "Split");
    // 17 along the line, between grid lines: the cut is where the click was, not on the grid
    click_at(&mut h, [17.0, 10.0]);
    idle(&mut h);
    let i = info(&h, f);
    let mut lines = of_kind(&i, "line");
    assert_eq!(lines.len(), 2, "{i}");
    lines.sort_by(|a, b| {
        a["length"]
            .as_f64()
            .unwrap()
            .total_cmp(&b["length"].as_f64().unwrap())
    });
    // 17 and 23 long, give or take the pixel the click was rounded to
    assert!(
        (lines[0]["length"].as_f64().unwrap() - 17.0).abs() < 0.3,
        "{lines:?}"
    );
    assert!(
        (lines[1]["length"].as_f64().unwrap() - 23.0).abs() < 0.3,
        "{lines:?}"
    );
    let total: f64 = lines.iter().map(|l| l["length"].as_f64().unwrap()).sum();
    assert!(near(total, 40.0), "the halves make the whole: {total}");
    // the halves share a new point
    let shared = i["points"].as_array().unwrap().len();
    assert_eq!(shared, 3 + 1, "origin, the two ends and the new point: {i}");
    let want = agent(&[
        ("sketch.add_line", json!({"from": [0, 10], "to": [40, 10]})),
        ("sketch.split", json!({"entity": line, "at": [17, 10]})),
    ]);
    assert_eq!(
        canon(&want)["points"],
        canon(&i)["points"],
        "the same points as the command makes"
    );
    assert_eq!(canon(&want)["entities"].as_array().unwrap().len(), 2);
    undo_to(&mut h, f, &start_state);
}

// ---------------------------------------------------------------------------------- offset

fn rectangle(h: &mut Harness<'static, App>) -> Value {
    tool(h, "Rectangle");
    click_all(h, [[5.0, 5.0], [25.0, 15.0]].as_slice());
    idle(h);
    let f = feature(h);
    info(h, f)
}

fn rectangle_step() -> (&'static str, Value) {
    (
        "sketch.add_rectangle",
        json!({"corner1": [5, 5], "corner2": [25, 15]}),
    )
}

/// The four sides of the rectangle, one click each, the first plain and the rest with Shift.
fn pick_the_sides(h: &mut Harness<'static, App>) {
    click_at(h, [15.0, 5.0]);
    shift_click(h, [25.0, 10.0]);
    shift_click(h, [15.0, 15.0]);
    shift_click(h, [5.0, 10.0]);
}

fn corners(i: &Value) -> Vec<[f64; 2]> {
    let mut v: Vec<[f64; 2]> = i["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [p["at"][0].as_f64().unwrap(), p["at"][1].as_f64().unwrap()])
        .collect();
    v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    v
}

#[test]
fn offset_a_rectangle_inward_by_two_with_a_click_on_the_side_makes_the_smaller_one() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = rectangle(&mut h);
    let start_state = canon(&before);
    let sides = ids_of(&before, "line");
    tool(&mut h, "Offset");
    h.get_by_label("Offset: click the curves to offset (Shift adds more)");
    type_into(&mut h, "Offset distance", "2");
    pick_the_sides(&mut h);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 4);
    h.get_by_label(
        "Offset: move to set the distance, click to place it, or type a distance and press Enter (Shift adds curves)",
    );
    // nothing has been sent for the picking
    let n = sent(&h);
    click_at(&mut h, [15.0, 10.0]);
    idle(&mut h);
    assert_eq!(sent(&h) - n, 2, "one offset and the sketch read again");
    let i = info(&h, f);
    assert_eq!(of_kind(&i, "line").len(), 8, "{i}");
    // 20 x 10 less 2 on each side is 16 x 6: the new corners are (7,7) (23,7) (23,13) (7,13)
    let c = corners(&i);
    for want in [[7.0, 7.0], [23.0, 7.0], [23.0, 13.0], [7.0, 13.0]] {
        assert!(
            c.iter().any(|p| near(p[0], want[0]) && near(p[1], want[1])),
            "{want:?} in {c:?}"
        );
    }
    // and its area is 16 x 6 = 96: pushed out, the frame between is 200 - 96 = 104 thick
    let v = extruded_volume(&h, f, 1.0);
    assert!((v - (200.0 - 96.0)).abs() < 1e-6, "{v}");
    let want = agent(&[
        rectangle_step(),
        (
            "sketch.offset",
            json!({"entities": sides, "distance": 2, "toward": [15, 10]}),
        ),
    ]);
    assert_eq!(canon(&i), canon(&want));
    undo_to_after_feature(&mut h, f, &start_state);
}

/// Undo the extrusion that was added to look at the volume, then the sketch step.
fn undo_to_after_feature(h: &mut Harness<'static, App>, f: i64, before: &Value) {
    h.state_mut().shell.run_command("Undo");
    h.run_steps(5);
    undo_to(h, f, before);
}

#[test]
fn offset_outside_by_the_buttons_and_the_distance_field_needs_no_click_on_the_canvas() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = rectangle(&mut h);
    let start_state = canon(&before);
    let sides = ids_of(&before, "line");
    tool(&mut h, "Offset");
    // the buttons wait for something to offset
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply offset")
            .accesskit_node()
            .is_disabled()
    );
    pick_the_sides(&mut h);
    type_into(&mut h, "Offset distance", "3");
    h.get_by_label("Offset outside").click();
    h.run_steps(2);
    press(&mut h, "Apply offset");
    idle(&mut h);
    let i = info(&h, f);
    let c = corners(&i);
    // 3 out on every side: (2,2) to (28,18), 26 x 16 = 416
    for want in [[2.0, 2.0], [28.0, 2.0], [28.0, 18.0], [2.0, 18.0]] {
        assert!(
            c.iter().any(|p| near(p[0], want[0]) && near(p[1], want[1])),
            "{want:?} in {c:?}"
        );
    }
    let want = agent(&[
        rectangle_step(),
        (
            "sketch.offset",
            json!({"entities": sides, "distance": 3, "side": "outside"}),
        ),
    ]);
    assert_eq!(canon(&i), canon(&want));
    undo_to(&mut h, f, &start_state);
    // a word where the distance goes is not sent
    type_into(&mut h, "Offset distance", "wide");
    press(&mut h, "Apply offset");
    idle(&mut h);
    assert!(status(&h).contains("needs a number"), "{}", status(&h));
    assert_eq!(canon(&info(&h, f)), start_state);
}

/// A level line 40 long at y = 0, picked, with the Offset tool on and the grid snap off.
fn level_line_picked(h: &mut Harness<'static, App>) -> i64 {
    start(h);
    let f = feature(h);
    tool(h, "Line");
    click_all(h, &[[0.0, 0.0], [40.0, 0.0]]);
    idle(h);
    h.state_mut().shell.sketch.as_mut().unwrap().snap_grid = false;
    tool(h, "Offset");
    click_at(h, [20.0, 0.0]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    f
}

fn hover_only(h: &mut Harness<'static, App>, p: V2) -> V2 {
    let at = screen(h, p);
    h.hover_at(at);
    h.run_steps(2);
    h.state().shell.sketch.as_ref().unwrap().last_hover.unwrap()
}

/// The level lines of the sketch other than the one at y = 0: their (y, length).
fn copies(i: &Value) -> Vec<(f64, f64)> {
    of_kind(i, "line")
        .iter()
        .filter_map(|l| {
            let (a, b) = (&l["from"], &l["to"]);
            let (ya, yb) = (a[1].as_f64().unwrap(), b[1].as_f64().unwrap());
            let len = (a[0].as_f64().unwrap() - b[0].as_f64().unwrap()).abs();
            ((ya - yb).abs() < 1e-9 && ya.abs() > 1e-9).then_some((ya, len))
        })
        .collect()
}

#[test]
fn offset_distance_follows_the_pointer_and_a_click_places_the_copy_there() {
    let mut h = window();
    let f = level_line_picked(&mut h);
    let at = hover_only(&mut h, [20.0, -17.5]);
    assert!((at[1] + 17.5).abs() < 0.05, "{at:?}");
    // the copy is drawn at the pointer's distance, on its side, while the pointer is only over
    let pre = h.state().shell.sketch.as_ref().unwrap().offset_preview();
    assert_eq!(pre.len(), 1);
    match &pre[0] {
        sf_gui::sketchedit::Shape::Line(a, b) => {
            assert!(
                (a[1] - at[1]).abs() < 1e-6 && (b[1] - at[1]).abs() < 1e-6,
                "{pre:?}"
            );
            assert!((b[0] - a[0]).abs() - 40.0 < 1e-6);
        }
        other => panic!("{other:?}"),
    }
    let n = sent(&h);
    click_at(&mut h, [20.0, -17.5]);
    idle(&mut h);
    assert_eq!(sent(&h) - n, 2, "one offset and the sketch read again");
    let c = copies(&info(&h, f));
    assert_eq!(c.len(), 1, "{c:?}");
    assert!((c[0].0 - at[1]).abs() < 1e-6, "{c:?} {at:?}");
    assert!((c[0].1 - 40.0).abs() < 1e-6, "{c:?}");
    // and on the other side of the line, the other way
    click_at(&mut h, [20.0, 0.0]);
    let at = hover_only(&mut h, [20.0, 9.0]);
    click_at(&mut h, [20.0, 9.0]);
    idle(&mut h);
    let c = copies(&info(&h, f));
    assert!(
        c.iter().any(|(y, _)| (y - at[1]).abs() < 1e-6),
        "{c:?} {at:?}"
    );
}

#[test]
fn a_typed_offset_distance_is_used_as_it_stands_on_the_pointers_side() {
    let mut h = window();
    let f = level_line_picked(&mut h);
    type_into(&mut h, "Offset distance", "12");
    // the preview is at 12, not where the pointer is
    hover_only(&mut h, [20.0, -17.5]);
    let pre = h.state().shell.sketch.as_ref().unwrap().offset_preview();
    match &pre[0] {
        sf_gui::sketchedit::Shape::Line(a, _) => assert!((a[1] + 12.0).abs() < 1e-6, "{pre:?}"),
        other => panic!("{other:?}"),
    }
    click_at(&mut h, [20.0, -17.5]);
    idle(&mut h);
    let c = copies(&info(&h, f));
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(
        (c[0].0 + 12.0).abs() < 1e-6 && (c[0].1 - 40.0).abs() < 1e-6,
        "{c:?}"
    );
    // Enter in the box does it without a click: on the side the pointer was last on (above)
    hover_only(&mut h, [20.0, 25.0]);
    type_into(&mut h, "Offset distance", "7");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    let c = copies(&info(&h, f));
    assert!(c.iter().any(|(y, _)| (y - 7.0).abs() < 1e-6), "{c:?}");
}

#[test]
fn the_offset_distance_is_drawn_to_the_grid_when_snapping_is_on() {
    let mut h = window();
    let f = level_line_picked(&mut h);
    h.state_mut().shell.sketch.as_mut().unwrap().snap_grid = true;
    let step = {
        let e = h.state().shell.sketch.as_ref().unwrap();
        sf_gui::sketchedit::grid_step(e.cam.scale)
    };
    let at = hover_only(&mut h, [20.0, -17.3]);
    click_at(&mut h, [20.0, -17.3]);
    idle(&mut h);
    let c = copies(&info(&h, f));
    assert_eq!(c.len(), 1, "{c:?}");
    let want = (-at[1] / step).round() * step;
    assert!((c[0].0 + want).abs() < 1e-6, "{c:?} {want} {step}");
}

// ----------------------------------------------------------------------- fillet, chamfer

#[test]
fn fillet_a_right_angle_corner_with_radius_five_takes_25_times_one_less_pi_over_four_from_the_area()
{
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = rectangle(&mut h);
    let start_state = canon(&before);
    tool(&mut h, "Fillet");
    h.get_by_label("Fillet corner: click the corner where two lines meet");
    type_into(&mut h, "Fillet radius", "5");
    click_at(&mut h, [25.0, 15.0]);
    idle(&mut h);
    let i = info(&h, f);
    let arcs = of_kind(&i, "arc");
    assert_eq!(arcs.len(), 1, "{i}");
    assert!(near(arcs[0]["radius"].as_f64().unwrap(), 5.0));
    // its centre is 5 in from both sides of the corner (25,15): (20,10)
    assert!(close_to(&arcs[0]["center"], 20.0, 10.0), "{}", arcs[0]);
    let want = agent(&[
        rectangle_step(),
        ("sketch.fillet", json!({"corner": [25, 15], "radius": 5})),
    ]);
    assert_eq!(canon(&i), canon(&want));
    // area 20 x 10 - 25 (1 - pi/4), seen as the volume of a 1 mm extrusion
    let v = extruded_volume(&h, f, 1.0);
    let formula = 200.0 - 25.0 * (1.0 - PI / 4.0);
    assert!(
        (v - formula).abs() < 1e-6 * formula,
        "{v} against {formula}"
    );
    let w = agent_volume(
        &[
            rectangle_step(),
            ("sketch.fillet", json!({"corner": [25, 15], "radius": 5})),
        ],
        1.0,
    );
    assert!((v - w).abs() < 1e-9 * v);
    undo_to_after_feature(&mut h, f, &start_state);
}

#[test]
fn chamfer_a_corner_by_four_takes_eight_from_the_area_and_a_radius_too_big_is_refused() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = rectangle(&mut h);
    let start_state = canon(&before);
    tool(&mut h, "Chamfer");
    type_into(&mut h, "Chamfer distance", "4");
    click_at(&mut h, [5.0, 5.0]);
    idle(&mut h);
    let i = info(&h, f);
    assert_eq!(of_kind(&i, "line").len(), 5, "four sides and the cut: {i}");
    let want = agent(&[
        rectangle_step(),
        ("sketch.chamfer", json!({"corner": [5, 5], "distance": 4})),
    ]);
    assert_eq!(canon(&i), canon(&want));
    // the corner is cut 4 along each side: a triangle of 4 x 4 / 2 = 8 is gone
    let v = extruded_volume(&h, f, 1.0);
    assert!((v - 192.0).abs() < 1e-6, "{v}");
    undo_to_after_feature(&mut h, f, &start_state);
    // a round that needs more than a side has: the session says no, nothing changes
    tool(&mut h, "Fillet");
    type_into(&mut h, "Fillet radius", "50");
    click_at(&mut h, [25.0, 15.0]);
    idle(&mut h);
    assert_eq!(canon(&info(&h, f)), start_state);
    // (said in plain words, as a failure with the session's reason)
    let said = status(&h);
    assert!(
        said.starts_with("Could not ")
            && said.contains("radius of 50")
            && !said.contains("sketch."),
        "{said}"
    );
}

// ------------------------------------------------------------------------------- mirror

fn circle_and_axis(h: &mut Harness<'static, App>) -> Value {
    tool(h, "Circle");
    click_all(h, [[25.0, 10.0], [30.0, 10.0]].as_slice());
    tool(h, "Line");
    click_all(h, [[10.0, -5.0], [10.0, 25.0]].as_slice());
    idle(h);
    let f = feature(h);
    info(h, f)
}

fn mirror_steps() -> Vec<(&'static str, Value)> {
    vec![
        (
            "sketch.add_circle",
            json!({"center": [25, 10], "radius": 5}),
        ),
        ("sketch.add_line", json!({"from": [10, -5], "to": [10, 25]})),
    ]
}

#[test]
fn mirror_a_circle_across_a_vertical_line_by_clicking_the_circle_and_the_line() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = circle_and_axis(&mut h);
    let start_state = canon(&before);
    let circle = ids_of(&before, "circle")[0];
    let axis = ids_of(&before, "line")[0];
    tool(&mut h, "Mirror");
    h.get_by_label("Mirror: click the curves to mirror (Shift adds more)");
    click_at(&mut h, [25.0, 15.0]);
    h.get_by_label("Mirror: click the axis line (Shift adds curves)");
    click_at(&mut h, [10.0, 0.0]);
    idle(&mut h);
    let i = info(&h, f);
    let circles = of_kind(&i, "circle");
    assert_eq!(circles.len(), 2, "{i}");
    // across x = 10 the centre (25,10) goes to (2 * 10 - 25, 10) = (-5,10), the radius stays
    let mirrored = circles
        .iter()
        .find(|c| close_to(&c["center"], -5.0, 10.0))
        .expect("the mirrored circle");
    assert!(near(mirrored["radius"].as_f64().unwrap(), 5.0));
    assert!(
        circles.iter().any(|c| close_to(&c["center"], 25.0, 10.0)),
        "the original stays"
    );
    let mut steps = mirror_steps();
    steps.push((
        "sketch.mirror",
        json!({"entities": [circle], "axis_line": axis}),
    ));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    undo_to(&mut h, f, &start_state);
}

#[test]
fn a_click_on_nothing_or_on_the_curve_itself_is_not_an_axis_and_the_axis_buttons_use_the_sketch_axes()
 {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = circle_and_axis(&mut h);
    let start_state = canon(&before);
    let circle = ids_of(&before, "circle")[0];
    tool(&mut h, "Mirror");
    // the buttons are grey until there is something to mirror
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Mirror about Y axis")
            .accesskit_node()
            .is_disabled()
    );
    click_at(&mut h, [25.0, 15.0]);
    // a click on the circle again (without Shift) is not a line
    let n = sent(&h);
    click_at(&mut h, [25.0, 15.0]);
    click_at(&mut h, [60.0, -30.0]);
    assert_eq!(sent(&h), n, "nothing was sent");
    assert!(
        status(&h).contains("Click a line of the sketch"),
        "{}",
        status(&h)
    );
    // the Y axis is the line x = 0: the centre (25,10) goes to (-25,10)
    press(&mut h, "Mirror about Y axis");
    idle(&mut h);
    let i = info(&h, f);
    assert!(
        of_kind(&i, "circle")
            .iter()
            .any(|c| close_to(&c["center"], -25.0, 10.0)),
        "{i}"
    );
    let mut steps = mirror_steps();
    steps.push((
        "sketch.mirror",
        json!({"entities": [circle], "axis_line": "y"}),
    ));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    undo_to(&mut h, f, &start_state);
    // the X axis: the centre (25,10) goes to (25,-10)
    press(&mut h, "Mirror about X axis");
    idle(&mut h);
    assert!(
        of_kind(&info(&h, f), "circle")
            .iter()
            .any(|c| close_to(&c["center"], 25.0, -10.0))
    );
}

// ----------------------------------------------------------------------------- patterns

#[test]
fn a_circular_pattern_of_five_circles_puts_all_five_centres_72_degrees_apart_on_one_circle() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Circle");
    click_all(&mut h, [[30.0, 0.0], [35.0, 0.0]].as_slice());
    idle(&mut h);
    let before = info(&h, f);
    let start_state = canon(&before);
    let circle = ids_of(&before, "circle")[0];
    tool(&mut h, "Circular Pattern");
    type_into(&mut h, "Pattern count", "5");
    // the total angle is 360 as it starts
    assert_eq!(
        h.get_by_label("Pattern total angle").value().as_deref(),
        Some("360")
    );
    click_at(&mut h, [35.0, 0.0]);
    h.get_by_label("Repeat circular: click the centre (Shift adds curves)");
    click_at(&mut h, [0.0, 0.0]);
    idle(&mut h);
    let i = info(&h, f);
    let circles = of_kind(&i, "circle");
    assert_eq!(circles.len(), 5, "{i}");
    // centres on a circle of radius 30 about the origin, at 0, 72, 144, 216 and 288 degrees
    for k in 0..5 {
        let a = (72.0 * f64::from(k)).to_radians();
        let (x, y) = (30.0 * a.cos(), 30.0 * a.sin());
        assert!(
            circles.iter().any(|c| close_to(&c["center"], x, y)),
            "the centre {k} at ({x:.3}, {y:.3}) in {circles:?}"
        );
    }
    assert!(
        circles
            .iter()
            .all(|c| near(c["radius"].as_f64().unwrap(), 5.0))
    );
    let want = agent(&[
        ("sketch.add_circle", json!({"center": [30, 0], "radius": 5})),
        (
            "sketch.pattern_circular",
            json!({"entities": [circle], "count": 5, "center": [0, 0], "total_angle_deg": 360}),
        ),
    ]);
    assert_eq!(canon(&i), canon(&want));
    undo_to(&mut h, f, &start_state);
    // a count that is not a whole number is not sent
    type_into(&mut h, "Pattern count", "2.5");
    let n = sent(&h);
    click_at(&mut h, [0.0, 0.0]);
    idle(&mut h);
    assert_eq!(sent(&h), n);
    assert!(status(&h).contains("whole number"), "{}", status(&h));
}

#[test]
fn a_circular_pattern_over_a_part_of_the_circle_ends_at_the_total_angle() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Circle");
    click_all(&mut h, [[30.0, 0.0], [35.0, 0.0]].as_slice());
    tool(&mut h, "Circular Pattern");
    type_into(&mut h, "Pattern count", "4");
    type_into(&mut h, "Pattern total angle", "90");
    click_at(&mut h, [35.0, 0.0]);
    click_at(&mut h, [0.0, 0.0]);
    idle(&mut h);
    let circles = of_kind(&info(&h, f), "circle");
    assert_eq!(circles.len(), 4);
    // 4 in all over 90 degrees: every 30 degrees, the last at 90
    for k in 0..4 {
        let a = (30.0 * f64::from(k)).to_radians();
        assert!(
            circles
                .iter()
                .any(|c| close_to(&c["center"], 30.0 * a.cos(), 30.0 * a.sin())),
            "{k}: {circles:?}"
        );
    }
}

#[test]
fn a_linear_pattern_steps_by_the_two_clicks_for_as_many_as_the_count() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Circle");
    click_all(&mut h, [[10.0, 10.0], [15.0, 10.0]].as_slice());
    idle(&mut h);
    let before = info(&h, f);
    let start_state = canon(&before);
    let circle = ids_of(&before, "circle")[0];
    tool(&mut h, "Linear Pattern");
    type_into(&mut h, "Pattern count", "4");
    click_at(&mut h, [15.0, 10.0]);
    h.get_by_label("Repeat linear: click a base point (Shift adds curves)");
    // base: the centre (10,10); the next copy is to be at (25,10): a step of 15
    click_at(&mut h, [10.0, 10.0]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().clicks.len(), 1);
    h.get_by_label("Repeat linear: click where the next copy goes");
    click_at(&mut h, [25.0, 10.0]);
    idle(&mut h);
    let i = info(&h, f);
    let circles = of_kind(&i, "circle");
    assert_eq!(circles.len(), 4, "{i}");
    for k in 0..4 {
        let x = 10.0 + 15.0 * f64::from(k);
        assert!(
            circles.iter().any(|c| close_to(&c["center"], x, 10.0)),
            "{k}: x = {x}"
        );
    }
    let want = agent(&[
        (
            "sketch.add_circle",
            json!({"center": [10, 10], "radius": 5}),
        ),
        (
            "sketch.pattern_linear",
            json!({"entities": [circle], "count": 4, "spacing": [15, 0]}),
        ),
    ]);
    assert_eq!(canon(&i), canon(&want));
    undo_to(&mut h, f, &start_state);
}

// ----------------------------------------------------- move, copy, rotate and scale

/// A circle at (20,20), radius 5, and a line from (20,10) to (40,10).
fn circle_and_line(h: &mut Harness<'static, App>) -> Value {
    tool(h, "Circle");
    click_all(h, [[20.0, 20.0], [25.0, 20.0]].as_slice());
    tool(h, "Line");
    click_all(h, [[20.0, 10.0], [40.0, 10.0]].as_slice());
    idle(h);
    let f = feature(h);
    info(h, f)
}

fn cl_steps() -> Vec<(&'static str, Value)> {
    vec![
        (
            "sketch.add_circle",
            json!({"center": [20, 20], "radius": 5}),
        ),
        ("sketch.add_line", json!({"from": [20, 10], "to": [40, 10]})),
    ]
}

#[test]
fn move_and_copy_take_a_base_point_and_a_target_and_undo_each() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = circle_and_line(&mut h);
    let start_state = canon(&before);
    let circle = ids_of(&before, "circle")[0];
    tool(&mut h, "Move");
    h.get_by_label("Move: click the curves to move (Shift adds more)");
    click_at(&mut h, [20.0, 25.0]);
    h.get_by_label("Move: click a base point (Shift adds curves)");
    click_at(&mut h, [20.0, 20.0]);
    h.get_by_label("Move: click where the base point goes");
    click_at(&mut h, [35.0, 30.0]);
    idle(&mut h);
    let i = info(&h, f);
    let c = of_kind(&i, "circle");
    assert_eq!(c.len(), 1);
    // (35,30) - (20,20) = (15,10): the centre goes from (20,20) to (35,30)
    assert!(close_to(&c[0]["center"], 35.0, 30.0), "{}", c[0]);
    let mut steps = cl_steps();
    steps.push((
        "sketch.move",
        json!({"entities": [circle], "delta": [15, 10]}),
    ));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    undo_to(&mut h, f, &start_state);
    // copy: the circle is still picked, so it is the base point and the target at once
    tool(&mut h, "Copy");
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [35.0, 30.0]);
    idle(&mut h);
    let i = info(&h, f);
    let c = of_kind(&i, "circle");
    assert_eq!(c.len(), 2, "{i}");
    assert!(c.iter().any(|c| close_to(&c["center"], 20.0, 20.0)));
    assert!(c.iter().any(|c| close_to(&c["center"], 35.0, 30.0)));
    let mut steps = cl_steps();
    steps.push((
        "sketch.copy",
        json!({"entities": [circle], "delta": [15, 10]}),
    ));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    undo_to(&mut h, f, &start_state);
}

#[test]
fn rotate_turns_a_line_by_the_typed_angle_about_the_clicked_point_and_can_keep_the_original() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = circle_and_line(&mut h);
    let start_state = canon(&before);
    let line = ids_of(&before, "line")[0];
    tool(&mut h, "Rotate");
    type_into(&mut h, "Rotate angle", "90");
    click_at(&mut h, [30.0, 10.0]);
    h.get_by_label("Rotate: click the centre to turn about (Shift adds curves)");
    click_at(&mut h, [10.0, 10.0]);
    idle(&mut h);
    let i = info(&h, f);
    let l = of_kind(&i, "line");
    assert_eq!(l.len(), 1);
    // about (10,10) by 90 degrees: (20,10) -> (10,20) and (40,10) -> (10,40)
    let ends = [l[0]["from"].clone(), l[0]["to"].clone()];
    assert!(
        (close_to(&ends[0], 10.0, 20.0) && close_to(&ends[1], 10.0, 40.0))
            || (close_to(&ends[1], 10.0, 20.0) && close_to(&ends[0], 10.0, 40.0)),
        "{ends:?}"
    );
    assert!(near(l[0]["length"].as_f64().unwrap(), 20.0));
    let mut steps = cl_steps();
    steps.push((
        "sketch.rotate",
        json!({"entities": [line], "angle_deg": 90, "about": [10, 10], "copy": false}),
    ));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    undo_to(&mut h, f, &start_state);
    // with Keep originals it makes a turned copy beside the line
    h.get_by_label("Keep originals").click();
    h.run_steps(2);
    click_at(&mut h, [10.0, 10.0]);
    idle(&mut h);
    let i = info(&h, f);
    assert_eq!(of_kind(&i, "line").len(), 2, "{i}");
    let mut steps = cl_steps();
    steps.push((
        "sketch.rotate",
        json!({"entities": [line], "angle_deg": 90, "about": [10, 10], "copy": true}),
    ));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    undo_to(&mut h, f, &start_state);
}

#[test]
fn scale_by_a_typed_factor_about_the_clicked_point_and_undo() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = circle_and_line(&mut h);
    let start_state = canon(&before);
    let line = ids_of(&before, "line")[0];
    let circle = ids_of(&before, "circle")[0];
    tool(&mut h, "Scale");
    type_into(&mut h, "Scale factor", "2");
    click_at(&mut h, [30.0, 10.0]);
    shift_click(&mut h, [20.0, 25.0]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 2);
    click_at(&mut h, [10.0, 10.0]);
    idle(&mut h);
    let i = info(&h, f);
    let l = of_kind(&i, "line");
    // about (10,10), twice: (20,10) -> (30,10), (40,10) -> (70,10): 40 long
    let ends = [l[0]["from"].clone(), l[0]["to"].clone()];
    assert!(
        (close_to(&ends[0], 30.0, 10.0) && close_to(&ends[1], 70.0, 10.0))
            || (close_to(&ends[1], 30.0, 10.0) && close_to(&ends[0], 70.0, 10.0)),
        "{ends:?}"
    );
    // the circle: centre (20,20) -> (30,30), radius 5 -> 10
    let c = of_kind(&i, "circle");
    assert!(close_to(&c[0]["center"], 30.0, 30.0), "{}", c[0]);
    assert!(near(c[0]["radius"].as_f64().unwrap(), 10.0));
    let mut steps = cl_steps();
    steps.push((
        "sketch.scale",
        json!({"entities": [circle, line], "factor": 2, "about": [10, 10], "copy": false}),
    ));
    assert_eq!(canon(&i), canon(&agent(&steps)));
    undo_to(&mut h, f, &start_state);
}

// ------------------------------------------------------------------- escape and selection

#[test]
fn escape_takes_back_a_base_point_then_the_tool_then_the_selection_and_sends_nothing() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = circle_and_line(&mut h);
    let start_state = canon(&before);
    tool(&mut h, "Move");
    click_at(&mut h, [20.0, 25.0]);
    click_at(&mut h, [20.0, 20.0]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().clicks.len(), 1);
    let n = sent(&h);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().shell.sketch.as_ref().unwrap().clicks.is_empty());
    assert_eq!(
        tool_is(&h),
        Tool::Move,
        "the first Escape takes back the click"
    );
    // after Escape the next click is a base point again, not a target
    click_at(&mut h, [20.0, 20.0]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().clicks.len(), 1);
    h.key_press(egui::Key::Escape);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(tool_is(&h), Tool::Select);
    assert_eq!(
        h.state().shell.sketch.as_ref().unwrap().selection.len(),
        1,
        "the picked circle is still picked"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(
        h.state()
            .shell
            .sketch
            .as_ref()
            .unwrap()
            .selection
            .is_empty()
    );
    assert_eq!(sent(&h), n, "nothing was sent by all that");
    assert_eq!(canon(&info(&h, f)), start_state);
    // a half-drawn elliptic arc is taken back as well
    tool(&mut h, "Elliptic Arc");
    click_all(&mut h, [[5.0, -25.0], [25.0, -25.0]].as_slice());
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().clicks.len(), 2);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().shell.sketch.as_ref().unwrap().clicks.is_empty());
    for t in ["Trim", "Extend", "Split", "Fillet", "Mirror"] {
        tool(&mut h, t);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert_eq!(tool_is(&h), Tool::Select, "{t}");
    }
}

#[test]
fn what_was_picked_with_select_is_what_the_edit_tool_works_on_and_a_drawing_tool_drops_it() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    let before = circle_and_line(&mut h);
    let circle = ids_of(&before, "circle")[0];
    tool(&mut h, "Select");
    click_at(&mut h, [20.0, 25.0]);
    tool(&mut h, "Copy");
    assert_eq!(
        h.state().shell.sketch.as_ref().unwrap().selection,
        vec![sf_gui::sketchedit::Pick::Entity(circle)]
    );
    h.get_by_label("Copy: click a base point (Shift adds curves)");
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [20.0, 45.0]);
    idle(&mut h);
    assert_eq!(of_kind(&info(&h, f), "circle").len(), 2);
    // the circle stays picked after the copy, ready for the next
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    // a drawing tool starts with nothing picked
    tool(&mut h, "Line");
    assert!(
        h.state()
            .shell
            .sketch
            .as_ref()
            .unwrap()
            .selection
            .is_empty()
    );
}

// ------------------------------------------------------------------ the toolbar and tips

const NEW_TOOLS: [&str; 15] = [
    "Ellipse",
    "Elliptic Arc",
    "Trim",
    "Extend",
    "Split",
    "Offset",
    "Fillet",
    "Chamfer",
    "Mirror",
    "Linear Pattern",
    "Circular Pattern",
    "Move",
    "Copy",
    "Rotate",
    "Scale",
];

/// The label of the button of a tool in the Sketch tab of the ribbon.
fn label_of(t: Tool) -> &'static str {
    sf_gui::sketchribbon::label_of(sf_gui::sketchribbon::Button::Tool(t)).expect("a button")
}

/// The groups of the Sketch tab and the labels in them.
fn sketch_groups() -> Vec<(&'static str, Vec<&'static str>)> {
    sf_gui::ribbon::groups("Sketch")
        .iter()
        .map(|g| (g.name, g.items.iter().map(|i| i.label).collect()))
        .collect()
}

#[test]
fn every_tool_has_a_button_in_the_sketch_tab_and_the_numbers_of_each_edit_tool_stay_inside_at_both_interface_sizes()
 {
    let mut h = window();
    start(&mut h);
    // the other ways of drawing a shape are under the arrow of its button, as in common
    // parametric CAD (tester feedback, 3 Nov 2026): they are looked for in those menus, below
    let menus: [(&str, &[&str]); 4] = [
        ("Rectangle", &["Centre Rectangle"]),
        ("Arc", &["3-Point Arc", "Tangent Arc"]),
        (
            "Slot",
            &[
                "Overall Slot",
                "Centre-Point Slot",
                "3-Point Arc Slot",
                "Centre-Point Arc Slot",
            ],
        ),
        (
            "Circle",
            &["Ellipse", "Elliptic Arc", "Parabola", "Hyperbola"],
        ),
    ];
    let mut dropped: Vec<&str> = Vec::new();
    for (button, entries) in menus {
        let under: Vec<&str> = sf_gui::ribbon::drop_down(button)
            .iter()
            .map(|e| e.0)
            .collect();
        assert_eq!(under, entries, "under {button}");
        dropped.extend(entries);
    }
    // a group that does not fit the window is in the menu "More buttons", not half drawn
    let any_missing = Tool::ALL
        .into_iter()
        .filter(|t| !dropped.contains(&label_of(*t)))
        .any(|t| h.query_all_by_label(label_of(t)).next().is_none());
    if any_missing {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
            .click();
        h.run_steps(4);
    }
    for t in Tool::ALL {
        // Select is a button too: the other tools are left with Escape
        let name = label_of(t);
        if dropped.contains(&name) {
            continue;
        }
        assert!(
            h.query_all_by_label(name).next().is_some(),
            "{name} is in the tree"
        );
    }
    if any_missing {
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
    }
    for (button, entries) in menus {
        h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("{button} menu"))
            .click();
        h.run_steps(4);
        for name in entries {
            assert!(
                h.query_all_by_label(name).next().is_some(),
                "{name} is in the {button} menu"
            );
        }
        close_menu(&mut h);
    }
    // and the row of numbers of each tool stays inside, between the ribbon and the canvas
    let rows: [(&str, &[&str]); 7] = [
        (
            "Offset",
            &[
                "Offset distance",
                "Offset inside",
                "Offset outside",
                "Offset left",
                "Offset right",
                "Apply offset",
            ],
        ),
        ("Mirror", &["Mirror about X axis", "Mirror about Y axis"]),
        (
            "Circular Pattern",
            &["Pattern count", "Pattern total angle"],
        ),
        ("Rotate", &["Rotate angle", "Keep originals"]),
        ("Scale", &["Scale factor", "Keep originals"]),
        ("Fillet", &["Fillet radius"]),
        ("Chamfer", &["Chamfer distance"]),
    ];
    for scale in [1.0, 2.0] {
        h.state_mut().shell.set_scale(scale);
        h.run_steps(10);
        for (t, names) in rows {
            if scale == 1.0 {
                tool(&mut h, t);
            } else {
                // at 200 % the buttons of the tab are partly in the menu (ribbon_fit.rs has them
                // all); the tool is chosen as the button does
                let tool = Tool::ALL.into_iter().find(|x| label_of(*x) == t).unwrap();
                h.state_mut().shell.sketch.as_mut().unwrap().choose(tool);
            }
            h.run_steps(3);
            let screen = h.ctx.content_rect();
            let canvas = h.get_by_label("Sketch canvas").rect();
            let mut seen: Vec<(String, egui::Rect)> = vec![];
            for name in names {
                let r = h.get_by_label(name).rect();
                assert!(
                    screen.contains_rect(r.shrink(0.5)) && r.bottom() <= canvas.top() + 1.0,
                    "{t} at {scale}: {name} is out of the window or under the canvas: {r:?}"
                );
                seen.push(((*name).to_owned(), r));
            }
            for (i, (a, ra)) in seen.iter().enumerate() {
                for (b, rb) in &seen[i + 1..] {
                    let x = ra.intersect(*rb);
                    assert!(
                        x.width() <= 0.5 || x.height() <= 0.5,
                        "{t}: {a} and {b} overlap"
                    );
                }
            }
        }
    }
}

#[test]
fn the_new_tools_are_there_in_their_groups_with_names_and_the_tools_are_picked_by_their_buttons() {
    let mut h = window();
    start(&mut h);
    // the groups of a sketch tab of common parametric CAD, in its order (Draw became Create and
    // Reference became Insert in the regrouping of the tab)
    let groups = sketch_groups();
    let names: Vec<&str> = groups.iter().map(|(n, _)| *n).collect();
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
    for g in ["Create", "Modify", "Pattern"] {
        h.get_by_label(g);
    }
    for (name, t) in NEW_TOOLS.iter().zip([
        Tool::Ellipse,
        Tool::EllipticArc,
        Tool::Trim,
        Tool::Extend,
        Tool::Split,
        Tool::Offset,
        Tool::Fillet,
        Tool::Chamfer,
        Tool::Mirror,
        Tool::LinearPattern,
        Tool::CircularPattern,
        Tool::Move,
        Tool::Copy,
        Tool::Rotate,
        Tool::Scale,
    ]) {
        assert_eq!(label_of(t), *name);
        assert!(t.icon().is_some(), "{name} has an icon");
        tool(&mut h, name);
        assert_eq!(tool_is(&h), t, "{name}");
        // the button is pressed in while its tool is in use
        assert!(h.state().shell.sketch_look(name).selected, "{name}");
        let group = match t.group() {
            "Create" => "Create",
            "Edit" => "Modify",
            _ => "Pattern",
        };
        // in the group, or under the arrow of a button of the group (the ellipses under Circle)
        let (_, labels) = groups.iter().find(|(n, _)| *n == group).unwrap();
        assert!(
            labels.contains(name)
                || labels
                    .iter()
                    .any(|l| sf_gui::ribbon::drop_down(l).iter().any(|e| e.0 == *name)),
            "{name} is in {group}"
        );
    }
    // the groups of the tools of the model are as the sketch says: the transforms are in Modify
    // with the other edit tools, as in common parametric CAD
    assert_eq!(Tool::Ellipse.group(), "Create");
    assert_eq!(Tool::Project.group(), "Create");
    assert_eq!(Tool::Offset.group(), "Edit");
    for t in [Tool::Move, Tool::Copy, Tool::Rotate, Tool::Scale] {
        assert_eq!(t.group(), "Edit", "{t:?}");
    }
    assert_eq!(Tool::Mirror.group(), "Pattern");
}

#[test]
fn the_edit_buttons_have_tips_that_show_on_hovering() {
    let mut h = window();
    start(&mut h);
    for t in NEW_TOOLS {
        // a tool under the arrow of a button (the ellipses under Circle) is in its menu
        let parent = sf_gui::ribbon::groups("Sketch")
            .iter()
            .flat_map(|g| g.items.iter())
            .find(|i| sf_gui::ribbon::drop_down(i.label).iter().any(|e| e.0 == t))
            .map(|i| i.label);
        if let Some(p) = parent {
            h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("{p} menu"))
                .click();
            h.run_steps(4);
        }
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, t)
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        let key = sf_gui::ribbon::groups("Sketch")
            .iter()
            .flat_map(|g| g.items.iter())
            .find(|i| i.label == t)
            .map_or_else(|| sf_gui::ribbon::drop_entry_key(t), |i| i.key);
        let (short, _) = sf_gui::tips::tip(key).expect(t);
        h.get_by_label(short);
        if parent.is_some() {
            close_menu(&mut h);
        }
    }
}

/// Close a drop-down list of the ribbon: a click on an empty place of the canvas (the Select
/// tool is on, so it only clears the selection).
fn close_menu(h: &mut Harness<'static, App>) {
    let c = h.get_by_label("Sketch canvas").rect();
    let at = egui::pos2(c.right() - 30.0, c.bottom() - 30.0);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

// ------------------------------------------------------------------ pure arithmetic

#[test]
fn the_ellipse_of_three_clicks_and_the_angle_of_a_click_on_it_are_worked_out_by_formula() {
    // centre (5,5), major end (25,5), a place 10 from the axis
    let (a, b, rot) = ellipse_of([5.0, 5.0], [25.0, 5.0], [9.0, 15.0]);
    assert_eq!((a, b, rot), (20.0, 10.0, 0.0));
    // the axis turned 90 degrees: the minor distance is measured across it
    let (a, b, rot) = ellipse_of([0.0, 0.0], [0.0, 30.0], [-7.0, 12.0]);
    assert_eq!((a, b, rot), (30.0, 7.0, 90.0));
    // the point of the ellipse in the direction of (0, 10) from the centre (0,0) of a=20 b=10
    // is the top, parametric 90; the one towards (-20, 0) is the left end, 180
    assert!((ellipse_param([0.0, 0.0], 20.0, 10.0, 0.0, [0.0, 10.0]) - 90.0).abs() < 1e-9);
    assert!((ellipse_param([0.0, 0.0], 20.0, 10.0, 0.0, [-20.0, 0.0]).abs() - 180.0).abs() < 1e-9);
    // the point at parametric 60 is (20 cos 60, 10 sin 60) = (10, 8.66): its direction from the
    // centre is 40.9 degrees, but its parametric angle is 60
    let on = [
        20.0 * 60f64.to_radians().cos(),
        10.0 * 60f64.to_radians().sin(),
    ];
    assert!((ellipse_param([0.0, 0.0], 20.0, 10.0, 0.0, on) - 60.0).abs() < 1e-9);
    // a place further out in the same direction from the centre (three times as far) has the same parametric angle
    assert!((ellipse_param([0.0, 0.0], 20.0, 10.0, 0.0, [30.0, 25.980_762]) - 60.0).abs() < 0.01);
    // turned 90 degrees the major axis is up: the click at (0, 20) is parametric 0
    assert!(ellipse_param([0.0, 0.0], 20.0, 10.0, 90.0, [0.0, 20.0]).abs() < 1e-9);
    // the points of an ellipse all satisfy x^2/a^2 + y^2/b^2 = 1 in its own axes
    for p in ellipse_points([3.0, 2.0], 10.0, 6.0, 30.0, 0.0, 360.0, 72) {
        let (s, c) = 30f64.to_radians().sin_cos();
        let (dx, dy) = (p[0] - 3.0, p[1] - 2.0);
        let (x, y) = (dx * c + dy * s, -dx * s + dy * c);
        assert!((x * x / 100.0 + y * y / 36.0 - 1.0).abs() < 1e-9);
    }
    // an arc runs from its start to its end and no further
    let arc = ellipse_points([0.0, 0.0], 20.0, 10.0, 0.0, 0.0, 90.0, 360);
    assert!((arc[0][0] - 20.0).abs() < 1e-9 && arc[0][1].abs() < 1e-9);
    let last = arc.last().unwrap();
    assert!(last[0].abs() < 1e-9 && (last[1] - 10.0).abs() < 1e-9);
}

#[test]
fn the_clicks_of_an_ellipse_make_the_command_an_agent_would_send() {
    let (name, args) = build(Tool::Ellipse, &[[5.0, 5.0], [25.0, 5.0], [5.0, 15.0]], 6).unwrap();
    assert_eq!(name, "sketch.add_ellipse");
    assert_eq!(args["center"], json!([5.0, 5.0]));
    assert_eq!(args["major_radius"], json!(20.0));
    assert_eq!(args["minor_radius"], json!(10.0));
    assert_eq!(args["rotation_deg"], json!(0.0));
    let (name, args) = build(
        Tool::EllipticArc,
        &[
            [0.0, 0.0],
            [20.0, 0.0],
            [0.0, 10.0],
            [0.0, 10.0],
            [-20.0, 0.0],
        ],
        6,
    )
    .unwrap();
    assert_eq!(name, "sketch.add_elliptic_arc");
    assert!((args["start_deg"].as_f64().unwrap() - 90.0).abs() < 1e-9);
    assert!((args["end_deg"].as_f64().unwrap().abs() - 180.0).abs() < 1e-9);
    // refused: no length, no width, wider than long, an arc of no sweep, too few clicks
    for (t, pts) in [
        (Tool::Ellipse, vec![[0.0, 0.0], [0.0, 0.0], [0.0, 5.0]]),
        (Tool::Ellipse, vec![[0.0, 0.0], [10.0, 0.0], [5.0, 0.0]]),
        (Tool::Ellipse, vec![[0.0, 0.0], [10.0, 0.0], [0.0, 20.0]]),
        (
            Tool::EllipticArc,
            vec![
                [0.0, 0.0],
                [10.0, 0.0],
                [0.0, 5.0],
                [10.0, 0.0],
                [10.0, 0.0],
            ],
        ),
        (Tool::EllipticArc, vec![[0.0, 0.0], [10.0, 0.0], [0.0, 5.0]]),
        (Tool::Trim, vec![[0.0, 0.0]]),
    ] {
        assert!(build(t, &pts, 6).is_err(), "{t:?} {pts:?}");
    }
}
