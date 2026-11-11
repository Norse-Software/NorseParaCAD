#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 3A with the pointer: a corner relief chosen in the *Corner* window, and a weld preparation
//! round the rim of a hole made in the *Weld Prep* window by clicking the face and the round edge
//! in the 3D view. The results are compared with volumes worked out here (ring sectors and boxes
//! for the relief, cone frustums for the groove), and the new fields' long tips are opened with a
//! real press of the mouse wheel.

use std::f64::consts::PI;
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
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-wave3a-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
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
    r
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn wait_volume(h: &mut Harness<'static, App>, what: &str, want: f64) {
    let t = Instant::now();
    loop {
        let now = volume(h);
        if (now - want).abs() <= 1e-6 * want.abs().max(1.0) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}: volume {now}, wanted {want}"
        );
        h.run_steps(2);
    }
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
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

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn tab(name: &str) -> usize {
    sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == name)
        .unwrap()
}

fn button(h: &mut Harness<'static, App>, tab_name: &str, label: &str) {
    h.state_mut().shell.ribbon_tab = tab(tab_name);
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

/// An entry of the drop-down under a ribbon button of the 3D Model tab.
fn menu(h: &mut Harness<'static, App>, button: &str, entry: &str) {
    h.state_mut().shell.ribbon_tab = tab("3D Model");
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("{button} menu"))
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, entry)
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn pick(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .rfind(|n| n.rect().left() > 300.0)
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn ok(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.error.is_none() && d.asked.is_some())
    });
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
    settle(h, "the window to close", |a| a.shell.dialog.is_none());
}

fn wait_error(h: &mut Harness<'static, App>, needle: &str) -> String {
    settle(h, needle, |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.as_deref().is_some_and(|e| e.contains(needle)))
    });
    h.state()
        .shell
        .dialog
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap()
}

/// Hover the control and the short tip shows; a real press of the wheel shows the long one.
fn tip_of(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str, key: &str) {
    use sf_gui::tips::{HINT, tip};
    let at = h.get_by_role_and_label(role, label).rect().center();
    h.hover_at(at);
    h.run_steps(16);
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    assert!(long.chars().count() <= 330, "{key} long tip too long");
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(h.query_by_label(long).is_none());
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(16);
    h.get_by_label(long);
    h.hover_at(egui::pos2(5.0, 5.0));
    h.run_steps(4);
}

// ------------------------------------------------------------------ corner relief

// the plate: 60 x 40 centred on the origin, 2 mm steel, r = 2, K = 0.4, flanges of leg 10
const T: f64 = 2.0;
const RAD: f64 = 2.0;
const K: f64 = 0.4;

fn ba90() -> f64 {
    PI / 2.0 * (RAD + K * T)
}

/// What one flange loses to a corner relief: `w` wide, running `a` across its flat blank.
fn flange_part(w: f64, a: f64) -> f64 {
    let phi = a.min(ba90()) / ba90() * PI / 2.0;
    w * (phi / 2.0 * ((RAD + T).powi(2) - RAD * RAD) + (a - ba90()).max(0.0) * T)
}

fn sheet_with_two_flanges(h: &mut Harness<'static, App>) {
    call(
        h,
        "sheetmetal.define",
        json!({"thickness": T, "radius": RAD, "k_factor": K, "material": "steel"}),
    );
    call(
        h,
        "feature.add_sheet_base",
        json!({"points": [[-30, -20], [30, -20], [30, 20], [-30, 20]]}),
    );
    for (name, edge) in [("Wall A", 0), ("Wall B", 1)] {
        call(
            h,
            "feature.add_flange",
            json!({"name": name, "edge": {"index": edge}, "length": 10}),
        );
    }
    settle(h, "the flanges", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == "sheet_flange")
            .count()
            == 2
            && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
}

#[test]
fn a_square_corner_relief_is_chosen_in_the_corner_window_and_takes_its_squares_out() {
    let mut h = window();
    sheet_with_two_flanges(&mut h);
    let before = volume(&h);
    let flat_before = call(&h, "sheetmetal.flat_pattern", json!({}))["result"]["area"]
        .as_f64()
        .unwrap();
    menu(&mut h, "Flange", "Corner");
    pick(&mut h, "First flange", "Wall A");
    pick(&mut h, "Second flange", "Wall B");
    tip_of(
        &mut h,
        egui::accesskit::Role::ComboBox,
        "Corner relief",
        "field:sheet_corner.relief",
    );
    // the size is asked for only once a relief is chosen
    let size = "Corner relief size (mm, empty: the thickness)";
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, size)
            .is_none()
    );
    pick(&mut h, "Corner relief", "Square corner relief");
    tip_of(
        &mut h,
        egui::accesskit::Role::TextInput,
        size,
        "field:sheet_corner.relief_size",
    );
    // longer than the flat blank (ba + 10 = 14.4) is explained, and OK stays off
    type_in(&mut h, size, "15");
    let e = wait_error(&mut h, "shorter than the flat blank");
    assert!(e.contains("Corner"), "{e}");
    type_in(&mut h, size, "3");
    ok(&mut h);
    let a = 3.0;
    let removed = a * a * T + 2.0 * flange_part(a, a);
    wait_volume(&mut h, "the relief", before - removed);
    let flat = call(&h, "sheetmetal.flat_pattern", json!({}))["result"]["area"]
        .as_f64()
        .unwrap();
    assert!((flat_before - flat - 3.0 * a * a).abs() < 1e-9, "{flat}");
    // undo takes it away again
    call(&h, "session.undo", json!({}));
    wait_volume(&mut h, "undo", before);
}

// ------------------------------------------------------------------ groove round a hole

fn hole_oracle(r0: f64, t: f64, bevel: f64, land: f64, gap: f64) -> f64 {
    let (d, tn, h) = (t - land, bevel.to_radians().tan(), gap / 2.0);
    let (ra, rb) = (r0 + h + d * tn, r0 + h);
    let frustum = PI * d / 3.0 * (ra * ra + ra * rb + rb * rb);
    (frustum - PI * r0 * r0 * d) + PI * ((r0 + h).powi(2) - r0 * r0) * (t - d)
}

#[test]
fn a_weld_preparation_round_a_hole_is_made_by_clicking_the_face_and_the_round_edge() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": 10}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 10, "origin": [50, 50, 0], "operation": "cut"}),
    );
    settle(&mut h, "the plate", |a| {
        a.shell.docs[0].features.len() == 2 && !a.shell.docs[0].bodies.is_empty()
    });
    fit(&mut h);
    let plate = 100.0 * 100.0 * 10.0 - PI * 400.0 * 10.0;
    wait_volume(&mut h, "the holed plate", plate);
    button(&mut h, "Design", "Weld Prep");
    let top = on_screen(&h, [15.0, 15.0, 10.0]);
    click(&mut h, top);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .next()
        .unwrap()
        .click();
    h.run_steps(3);
    // the rim of the hole, on its near side
    let rim = on_screen(&h, [50.0, 30.0, 10.0]);
    click(&mut h, rim);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    type_in(&mut h, "Bevel angle (degrees)", "30");
    type_in(&mut h, "Root face (mm)", "2");
    type_in(&mut h, "Root gap (mm)", "2");
    ok(&mut h);
    let want = hole_oracle(20.0, 10.0, 30.0, 2.0, 2.0);
    wait_volume(&mut h, "the groove", plate - want);
    let rep = call(&h, "weld.report", json!({}));
    assert_eq!(rep["result"]["welds"][0]["curved_edges"], json!(1), "{rep}");
}
