#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Parabola and Hyperbola tools of the Sketch tab with real pointer events: chosen from the
//! menu under Circle, drawn with a press-and-drag and clicks, extruded, undone, redone, saved and
//! opened again. The expectations are the formulas, worked out here: a parabola with its vertex at
//! the origin and its focus at (0, 5) is y = x^2 / 20, so closed at x = +-10 (y = 5) it encloses
//! (4/3) 10 5; every point of a hyperbola with a = 5 is 2a = 10 further from one focus than the
//! other, the foci sqrt(a^2 + b^2) from the centre.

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
use sf_gui::sketchedit::{SketchView, Tool, V2, build};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-conics-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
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
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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

fn drag_over(h: &mut Harness<'static, App>, from: V2, to: V2) {
    let (from, to) = (screen(h, from), screen(h, to));
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=6 {
        let t = k as f32 / 6.0;
        h.hover_at(from + (to - from) * t);
        h.run_steps(2);
    }
    h.drop_at(to);
    h.run_steps(2);
}

/// Choose a tool from the menu under Circle.
fn from_circle_menu(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Circle menu")
        .click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, name)
        .click();
    h.run_steps(3);
}

fn tool_is(h: &Harness<'static, App>) -> Tool {
    h.state().shell.sketch.as_ref().unwrap().tool
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"]
        .as_array()
        .map_or(0.0, |b| {
            b.iter().map(|b| b["volume"].as_f64().unwrap()).sum()
        })
}

fn wait_volume(h: &mut Harness<'static, App>, want: f64, tol: f64) {
    let t = Instant::now();
    loop {
        let v = volume(h);
        if (v - want).abs() <= tol {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "volume {v}, want {want}"
        );
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(2);
    }
}

#[test]
fn a_parabola_drawn_with_the_mouse_is_y_equals_x_squared_over_20_and_extrudes_to_its_area() {
    let (mut h, _project) = window();
    start(&mut h);
    from_circle_menu(&mut h, "Parabola");
    assert_eq!(tool_is(&h), Tool::Parabola);
    // press on the vertex and drag to the focus, then click the two ends
    drag_over(&mut h, [0.0, 0.0], [0.0, 5.0]);
    assert_eq!(
        h.state().shell.sketch.as_ref().unwrap().clicks.len(),
        2,
        "the drag gave the vertex and the focus"
    );
    click_at(&mut h, [-10.0, 20.0]);
    click_at(&mut h, [10.0, 20.0]);
    idle(&mut h);
    let v = view(&h);
    let p = v
        .entities
        .iter()
        .find(|e| e.kind == "parabola")
        .expect("a parabola");
    let f = 5.0;
    assert!(p.curve.len() > 10);
    for q in &p.curve {
        assert!((q[1] - q[0] * q[0] / (4.0 * f)).abs() < 1e-6, "{q:?}");
    }
    // the ends are on the curve where the clicks were across the axis
    let ends: Vec<V2> = p.points[2..]
        .iter()
        .map(|id| v.point(*id).unwrap().at)
        .collect();
    for (e, x) in ends.iter().zip([-10.0, 10.0]) {
        assert!(
            (e[0] - x).abs() < 1e-6 && (e[1] - x * x / 20.0).abs() < 1e-6,
            "{e:?}"
        );
    }
    // close it with a line and extrude it 2 deep
    h.get_by_label("Line").click();
    h.run_steps(2);
    click_at(&mut h, [-10.0, 5.0]);
    click_at(&mut h, [10.0, 5.0]);
    idle(&mut h);
    assert_eq!(view(&h).regions, Some(1));
    let sk = h.state().shell.sketch.as_ref().unwrap().feature;
    h.get_by_label("Finish Sketch").click();
    h.run_steps(3);
    let r = call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 2}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let want = 4.0 / 3.0 * 10.0 * 5.0 * 2.0;
    wait_volume(&mut h, want, 1e-6 * want);
    // undo takes the solid away, redo brings it back
    call(&h, "session.undo", json!({}));
    wait_volume(&mut h, 0.0, 1e-9);
    call(&h, "session.redo", json!({}));
    wait_volume(&mut h, want, 1e-6 * want);
    // saved and opened again it is the same
    let saved = call(&h, "document.save", json!({"path": "conics"}));
    assert_eq!(saved["ok"], json!(true), "{saved}");
    let opened = call(&h, "document.open", json!({"path": "conics.sforge"}));
    let doc = opened["result"]["doc"].as_str().unwrap().to_owned();
    let v2: f64 = call(&h, "part.measure", json!({"doc": doc}))["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum();
    assert!((v2 - want).abs() < 1e-6 * want, "{v2}");
}

#[test]
fn a_hyperbola_drawn_with_clicks_keeps_its_points_2a_nearer_one_focus() {
    let (mut h, _project) = window();
    start(&mut h);
    from_circle_menu(&mut h, "Hyperbola");
    assert_eq!(tool_is(&h), Tool::Hyperbola);
    // centre (30, 0), vertex (35, 0): a = 5; the start (40, 5) sets b: (10/5)^2 - (5/b)^2 = 1
    // (the clicks are on the grid, 5 mm at this zoom)
    click_at(&mut h, [30.0, 0.0]);
    click_at(&mut h, [35.0, 0.0]);
    click_at(&mut h, [40.0, 5.0]);
    click_at(&mut h, [40.0, -5.0]);
    idle(&mut h);
    let v = view(&h);
    let e = v
        .entities
        .iter()
        .find(|e| e.kind == "hyperbola")
        .expect("a hyperbola");
    let (a, b) = (5.0_f64, 5.0 / 3.0_f64.sqrt());
    assert!((e.minor - b).abs() < 1e-6, "b = {}", e.minor);
    let c = (a * a + b * b).sqrt();
    for q in &e.curve {
        let d1 = (q[0] - (30.0 + c)).hypot(q[1]);
        let d2 = (q[0] - (30.0 - c)).hypot(q[1]);
        assert!(((d2 - d1) - 2.0 * a).abs() < 1e-6, "{q:?}");
    }
    let ends: Vec<V2> = e.points[2..]
        .iter()
        .map(|id| v.point(*id).unwrap().at)
        .collect();
    assert!((ends[0][0] - 40.0).abs() < 1e-6 && (ends[0][1] - 5.0).abs() < 1e-6);
    assert!((ends[1][0] - 40.0).abs() < 1e-6 && (ends[1][1] + 5.0).abs() < 1e-6);
}

#[test]
fn the_clicks_of_a_conic_make_the_command_an_agent_would_send() {
    let (name, args) = build(
        Tool::Parabola,
        &[[0.0, 0.0], [0.0, 5.0], [-10.0, 3.0], [4.0, 9.0]],
        6,
    )
    .unwrap();
    assert_eq!(name, "sketch.add_parabola");
    assert_eq!(args["vertex"], json!([0.0, 0.0]));
    // across the axis (0, 1) is (-1, 0): x = -10 is 10 across, x = 4 is -4
    assert!((args["start"].as_f64().unwrap() - 10.0).abs() < 1e-12);
    assert!((args["end"].as_f64().unwrap() + 4.0).abs() < 1e-12);
    let (name, args) = build(
        Tool::Hyperbola,
        &[[0.0, 0.0], [5.0, 0.0], [10.0, 6.0], [10.0, -6.0]],
        6,
    )
    .unwrap();
    assert_eq!(name, "sketch.add_hyperbola");
    assert!((args["minor_radius"].as_f64().unwrap() - 6.0 / 3.0_f64.sqrt()).abs() < 1e-12);
    // refused: no focal length, a start inside the vertex, two ends at one place
    for (t, pts) in [
        (
            Tool::Parabola,
            vec![[0.0, 0.0], [0.0, 0.0], [1.0, 1.0], [2.0, 2.0]],
        ),
        (
            Tool::Parabola,
            vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 5.0]],
        ),
        (
            Tool::Hyperbola,
            vec![[0.0, 0.0], [5.0, 0.0], [3.0, 6.0], [10.0, -6.0]],
        ),
        (
            Tool::Hyperbola,
            vec![[0.0, 0.0], [5.0, 0.0], [10.0, 6.0], [12.0, 6.0]],
        ),
        (Tool::Hyperbola, vec![[0.0, 0.0], [5.0, 0.0], [10.0, 6.0]]),
    ] {
        assert!(build(t, &pts, 6).is_err(), "{t:?} {pts:?}");
    }
}

#[test]
fn the_conic_buttons_have_short_and_extended_tips_on_the_mouse_wheel() {
    let (mut h, _project) = window();
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    start(&mut h);
    // the arrow under Circle
    let arrow = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Circle menu")
        .rect()
        .center();
    hover_and_wheel(&mut h, arrow, "Conics menu");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Circle menu")
        .click();
    h.run_steps(4);
    for (name, key) in [
        ("Parabola", "sketch:Parabola"),
        ("Hyperbola", "sketch:Hyperbola"),
    ] {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, name)
            .rect()
            .center();
        hover_and_wheel(&mut h, at, key);
    }
}

/// Hover a control: its short tip shows; the mouse wheel pressed over it shows the long one.
fn hover_and_wheel(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    let (short, long) = sf_gui::tips::tip(key).expect(key);
    h.hover_at(at);
    h.run_steps(4);
    assert!(h.query_by_label(short).is_some(), "{key}: short tip");
    assert!(
        h.query_by_label(long).is_none(),
        "{key}: the long tip waits"
    );
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(4);
    assert!(
        h.query_by_label(long).is_some(),
        "{key}: the long tip on the wheel"
    );
}
