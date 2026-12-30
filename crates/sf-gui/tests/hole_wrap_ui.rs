#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Holes placed from two edges, tapered holes and a depth to the tip of the drill point, and an
//! engraving wrapped round a cylinder, made from their windows with real pointer events: faces
//! and edges are picked by clicking in the 3D view. Every result is compared with a number worked
//! out here: the centre of a hole 7 from the back edge and 12 from the left edge of a 40 x 30 box
//! is at (12, 23), by hand; a tapered hole is a frustum; a 10 x 6 loop wrapped round a cylinder of
//! radius 10 and sunk 1 deep takes 60 x (1 - 1 / 20) out.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-hole-wrap-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 1400.0))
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
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

/// The ribbon's button on the 3D Model tab, the highest one of that name on the screen.
fn button(h: &mut Harness<'static, App>, label: &str) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    let at = h
        .get_all_by_role_and_label(Role::Button, label)
        .map(|n| n.rect())
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap_or_else(|| panic!("no {label} button"))
        .center();
    press(h, at);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
}

fn click_label(h: &mut Harness<'static, App>, role: Role, label: &str, nth: usize) {
    h.query_all_by_role_and_label(role, label)
        .nth(nth)
        .unwrap_or_else(|| panic!("{label} number {nth}"))
        .scroll_to_me();
    h.run_steps(10);
    h.query_all_by_role_and_label(role, label)
        .nth(nth)
        .unwrap()
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label)
        .scroll_to_me();
    h.run_steps(10);
    h.get_by_role_and_label(Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(Role::ComboBox, list).scroll_to_me();
    h.run_steps(10);
    h.get_by_role_and_label(Role::ComboBox, list).click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn ok(h: &mut Harness<'static, App>, kind: &str) {
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    let said = h.state().shell.dialog.as_ref().map(|d| {
        format!(
            "error {:?}, missing {:?}, values {:?}",
            d.error, d.missing, d.values
        )
    });
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(3);
    let t = Instant::now();
    while !(h.state().shell.dialog.is_none()
        && h.state().shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == kind))
    {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {kind}: {said:?}; status {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn there(h: &Harness<'static, App>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

fn box_part(h: &mut Harness<'static, App>) {
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(h, "the box", |app| !app.shell.docs[0].bodies.is_empty());
    fit(h);
}

/// The bounding boxes of the round faces of the part.
fn round_faces(h: &Harness<'static, App>) -> Vec<([f64; 3], [f64; 3])> {
    let v = call(h, "model.faces", json!({"where": {"type": "cylinder"}}));
    v["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let p = |k: &str| [0, 1, 2].map(|i| f["bbox"][k][i].as_f64().unwrap());
            (p("min"), p("max"))
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

#[test]
fn a_hole_placed_from_two_edges_picked_in_the_view_sits_where_the_distances_say() {
    let mut h = window();
    box_part(&mut h);
    button(&mut h, "Hole");
    // a sketch is asked for only while the hole goes at a sketch's circles or points
    assert!(there(&h, "Sketch with the hole centres"));
    choose(
        &mut h,
        "Place the hole",
        "On a face, measured from two edges",
    );
    assert!(!there(&h, "Sketch with the hole centres"));
    assert!(!there(&h, "Work point"));
    // the top face, then the back edge and the left edge of the top
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    press(&mut h, top);
    click_label(&mut h, Role::Button, "Add selected face", 0);
    let back = on_screen(&h, [20.0, 30.0, 20.0]);
    press(&mut h, back);
    click_label(&mut h, Role::Button, "Add selected edge", 0);
    let left = on_screen(&h, [0.0, 15.0, 20.0]);
    press(&mut h, left);
    click_label(&mut h, Role::Button, "Add selected edge", 1);
    type_in(&mut h, "Distance from the first edge (mm)", "7");
    type_in(&mut h, "Distance from the second edge (mm)", "12");
    type_in(&mut h, "Diameter (mm)", "4");
    ok(&mut h, "hole");
    // by hand: 12 in from x = 0 and 7 in from y = 30
    let faces = round_faces(&h);
    assert_eq!(faces.len(), 1, "{faces:?}");
    let (lo, hi) = faces[0];
    assert!(near((lo[0] + hi[0]) / 2.0, 12.0), "{lo:?} {hi:?}");
    assert!(near((lo[1] + hi[1]) / 2.0, 23.0), "{lo:?} {hi:?}");
    assert!(near(lo[2], 0.0) && near(hi[2], 20.0), "{lo:?} {hi:?}");
    let got = 24000.0 - volume(&h);
    assert!(near(got, PI * 4.0 * 20.0), "{got}");
}

#[test]
fn a_tapered_blind_hole_with_its_depth_to_the_tip_from_the_window() {
    let mut h = window();
    box_part(&mut h);
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    call(&h, "sketch.add_point", json!({"sketch": s, "at": [20, 15]}));
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    button(&mut h, "Hole");
    choose(&mut h, "Place the hole", "At the points of a sketch");
    // (the sketch just made is the one the window starts with)
    type_in(&mut h, "Diameter (mm)", "6");
    click_label(&mut h, Role::CheckBox, "Through the whole part", 0);
    type_in(&mut h, "Depth (mm)", "10");
    assert!(!there(&h, "Depth measured to"));
    click_label(&mut h, Role::CheckBox, "Drill point at the bottom", 0);
    choose(&mut h, "Depth measured to", "The tip of the drill point");
    type_in(&mut h, "Taper (degrees each side)", "2");
    ok(&mut h, "hole");
    // the full cone goes d where d + (3 - d tan 2) / tan 59 = 10, then the point
    let (s2, t59) = (2.0_f64.to_radians().tan(), 59.0_f64.to_radians().tan());
    let d = (10.0 - 3.0 / t59) / (1.0 - s2 / t59);
    let rb = 3.0 - d * s2;
    let want = PI * d / 3.0 * (9.0 + 3.0 * rb + rb * rb) + PI * rb * rb * (rb / t59) / 3.0;
    let got = 24000.0 - volume(&h);
    assert!(near(got, want), "{got} against {want}");
    let id = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "hole")
        .unwrap()
        .id;
    let text = call(&h, "feature.get", json!({"feature": id})).to_string();
    assert!(
        text.contains("\"depth_to\":\"tip\"") && text.contains("\"placement\":\"sketch_points\""),
        "{text}"
    );
}

#[test]
fn an_engraving_wrapped_round_a_cylinder_from_the_emboss_window() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30}),
    );
    // a 10 x 6 loop on the XZ plane, through the axis
    let s = call(&h, "sketch.new", json!({"plane": "XZ"}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [-5, 10], "corner2": [5, 16]}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    fit(&mut h);
    // the round side where it faces the eye, above the loop
    let eye = h.state().shell.docs[0].camera.eye();
    let (ex, ey) = (eye[0], eye[1]);
    let len = (ex * ex + ey * ey).sqrt();
    let side = on_screen(&h, [10.0 * ex / len, 10.0 * ey / len, 25.0]);
    press(&mut h, side);
    button(&mut h, "Emboss");
    click_label(&mut h, Role::Button, "Add selected face", 0);
    type_in(&mut h, "Depth (mm)", "1");
    choose(&mut h, "Relief", "Sunk into the face (engrave)");
    click_label(&mut h, Role::CheckBox, "Wrap round a cylinder", 0);
    ok(&mut h, "emboss");
    let cylinder = PI * 100.0 * 30.0;
    let want = cylinder - 60.0 * (1.0 - 1.0 / 20.0);
    let got = volume(&h);
    assert!(near(got, want), "{got} against {want}");
}
