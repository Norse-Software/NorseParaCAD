#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A 3D sketch drawn with real pointer events in the model view: started from the arrow under
//! Start 2D Sketch, drawn on the XZ working plane with the Line tool (clicks, and a press and
//! drag), a grip dragged, constrained from the 3D Sketch window, swept, undone, redone, saved and
//! opened again. The expectations are worked out here: the path (0,0,0)-(0,0,10)-(10,0,10) is
//! 10 + 10 = 20 long, and a 2 x 2 square swept along it with a mitred bend fills 4 x 20.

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
use sf_gui::spacesketch::{SpaceTool, SpaceView, WorkPlane};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-space-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
        .with_size(egui::vec2(1600.0, 1000.0))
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

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the 3D sketch to be read", |a| {
        a.shell
            .space
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.view.is_some())
    });
    h.run_steps(3);
}

fn view(h: &Harness<'static, App>) -> SpaceView {
    h.state()
        .shell
        .space
        .as_ref()
        .unwrap()
        .view
        .clone()
        .unwrap()
}

fn button<'a>(h: &'a Harness<'static, App>, name: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(egui::accesskit::Role::Button, name)
}

fn press(h: &mut Harness<'static, App>, name: &str) {
    button(h, name).click();
    h.run_steps(3);
}

/// Where a point in space is on the screen now.
fn screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.get_by_label("3D view").rect();
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the eye");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_px(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn click_space(h: &mut Harness<'static, App>, p: [f64; 3]) {
    let at = screen(h, p);
    click_px(h, at);
}

fn drag_px(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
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
    h.run_steps(3);
}

fn near3(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"]
        .as_array()
        .map_or(0.0, |b| {
            b.iter().map(|b| b["volume"].as_f64().unwrap()).sum()
        })
}

fn wait_volume(h: &mut Harness<'static, App>, want: f64, tol: f64) -> f64 {
    let t = Instant::now();
    loop {
        let v = volume(h);
        if (v - want).abs() <= tol {
            return v;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "volume {v}, want {want}"
        );
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(2);
    }
}

/// Start a 3D sketch from the arrow under Start 2D Sketch.
fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    press(h, "Start 2D Sketch menu");
    press(h, "Start 3D Sketch");
    settle(h, "the 3D sketch", |a| {
        a.shell.space.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    // the model view looks at the place the path is drawn
    let cam = &mut h.state_mut().shell.docs[0].camera;
    cam.target = [5.0, 0.0, 5.0];
    cam.distance = 60.0;
    h.state_mut().shell.docs[0].dirty = true;
    h.run_steps(3);
}

const LEGS: [[f64; 3]; 3] = [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [10.0, 0.0, 10.0]];

#[test]
fn a_path_clicked_in_space_is_twenty_long_and_a_square_swept_along_it_fills_eighty() {
    let mut h = window();
    start(&mut h);
    // the window; the feature tree may by now also list the sketch under the same name
    h.get_by_role_and_label(egui::accesskit::Role::Window, "3D Sketch");
    assert_eq!(
        h.state().shell.space.as_ref().unwrap().tool,
        SpaceTool::Line
    );
    // the path stands in the XZ plane: the clicks land on it
    press(&mut h, "XZ");
    assert_eq!(h.state().shell.space.as_ref().unwrap().plane, WorkPlane::XZ);
    let (a, b) = (screen(&h, LEGS[0]), screen(&h, LEGS[1]));
    assert!(
        (a - b).length() > 40.0,
        "the legs are far enough apart on the screen"
    );
    for p in LEGS {
        click_space(&mut h, p);
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.curves.len(), 2, "two lines joined at the corner");
    assert_eq!(v.points.len(), 3);
    for (p, want) in v.points.iter().zip(LEGS) {
        assert!(near3(p.at, want, 1e-3), "{:?} vs {want:?}", p.at);
    }
    assert!((v.path_length - 20.0).abs() < 2e-3, "{}", v.path_length);
    // a grip dragged: the end goes up to z = 15, in the plane through it parallel to XZ
    press(&mut h, "Select");
    let end = v.points[2].id;
    let (from, to) = (screen(&h, LEGS[2]), screen(&h, [10.0, 0.0, 15.0]));
    drag_px(&mut h, from, to);
    idle(&mut h);
    let moved = view(&h).point(end).unwrap().at;
    assert!(near3(moved, [10.0, 0.0, 15.0], 1e-3), "{moved:?}");
    // a press and drag with Line draws one line, which Delete takes away again
    press(&mut h, "Line");
    let (p, q) = (screen(&h, [20.0, 0.0, 0.0]), screen(&h, [30.0, 0.0, 0.0]));
    drag_px(&mut h, p, q);
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.curves.len(), 3);
    let dragged = v
        .curves
        .iter()
        .find(|c| {
            !c.points.contains(&end) && c.points.iter().all(|p| v.point(*p).unwrap().at[0] > 15.0)
        })
        .expect("the dragged line");
    assert!((dragged.length - 10.0).abs() < 1e-3, "{}", dragged.length);
    press(&mut h, "Select");
    let mid = screen(&h, [25.0, 0.0, 0.0]);
    click_px(&mut h, mid);
    press(&mut h, "Delete");
    idle(&mut h);
    assert_eq!(view(&h).curves.len(), 2);
    // constrained from the window: the first leg along Z, the second along X, both 10 long
    let lines: Vec<u64> = view(&h).curves.iter().map(|c| c.id).collect();
    // a line is picked by a click at the middle of it as it is now
    let pick_line = |h: &mut Harness<'static, App>, id: u64| {
        let v = view(h);
        let c = v.curve(id).unwrap();
        let (a, b) = (
            v.point(c.points[0]).unwrap().at,
            v.point(c.points[1]).unwrap().at,
        );
        let p = screen(h, [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0));
        click_px(h, p);
        assert_eq!(
            h.state().shell.space.as_ref().unwrap().selection,
            vec![sf_gui::spacesketch::SpacePick::Curve(id)]
        );
    };
    pick_line(&mut h, lines[0]);
    press(&mut h, "Parallel to Z");
    idle(&mut h);
    pick_line(&mut h, lines[1]);
    press(&mut h, "Parallel to X");
    idle(&mut h);
    // the distance box, then Dimension on each leg
    let field = h.get_by_label("Distance value");
    field.click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Distance value").type_text("10");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!((h.state().shell.space.as_ref().unwrap().distance - 10.0).abs() < 1e-9);
    for id in [lines[0], lines[1]] {
        pick_line(&mut h, id);
        press(&mut h, "Dimension");
        idle(&mut h);
    }
    let v = view(&h);
    assert!((v.path_length - 20.0).abs() < 1e-6, "{}", v.path_length);
    assert!(v.solved);
    let feature = h.state().shell.space.as_ref().unwrap().feature;
    press(&mut h, "Finish 3D Sketch");
    assert!(h.state().shell.space.is_none());
    // a 2 x 2 square about where the path starts, swept along it
    let start_at = v
        .points
        .iter()
        .find(|p| v.curves[0].points[0] == p.id)
        .unwrap()
        .at;
    let sq = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sq, "corner1": [start_at[0] - 1.0, start_at[1] - 1.0],
               "corner2": [start_at[0] + 1.0, start_at[1] + 1.0]}),
    );
    let r = call(
        &h,
        "feature.add_sweep",
        json!({"sketch_id": sq, "path_id": feature}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let want = 2.0 * 2.0 * 20.0;
    let v1 = wait_volume(&mut h, want, 0.01 * want);
    call(&h, "session.undo", json!({}));
    wait_volume(&mut h, 0.0, 1e-9);
    call(&h, "session.redo", json!({}));
    wait_volume(&mut h, v1, 1e-9 * want);
    // saved and opened again: the same path
    call(&h, "document.save", json!({"path": "space"}));
    let opened = call(&h, "document.open", json!({"path": "space.sforge"}));
    let doc = opened["result"]["doc"].as_str().unwrap().to_owned();
    let again = call(
        &h,
        "sketch.space_info",
        json!({"doc": doc, "sketch": feature}),
    );
    assert!((again["result"]["path_length"].as_f64().unwrap() - 20.0).abs() < 1e-6);
}

#[test]
fn every_new_control_shows_its_long_tip_on_the_mouse_wheel() {
    let mut h = window();
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    let arrow = button(&h, "Start 2D Sketch menu").rect().center();
    wheel(&mut h, arrow, "Sketch menu");
    press(&mut h, "Start 2D Sketch menu");
    let entry = button(&h, "Start 3D Sketch").rect().center();
    wheel(&mut h, entry, "Start 3D Sketch");
    press(&mut h, "Start 3D Sketch");
    settle(&mut h, "the 3D sketch", |a| {
        a.shell.space.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    let keys = sf_gui::spacesketch::tip_keys();
    let mut covered = 0;
    for key in &keys {
        let label = key.trim_start_matches("space:");
        let at = h.get_by_label(label).rect().center();
        wheel(&mut h, at, key);
        covered += 1;
    }
    assert_eq!(covered, keys.len());
    assert!(covered >= 26, "{covered}");
}

/// Hover a control: the short tip; the mouse wheel pressed over it: the long one.
fn wheel(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    let (short, long) = sf_gui::tips::tip(key).expect(key);
    h.hover_at(at + egui::vec2(0.5, 0.0));
    h.run_steps(2);
    h.hover_at(at);
    h.run_steps(4);
    assert!(h.query_by_label(short).is_some(), "{key}: the short tip");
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
