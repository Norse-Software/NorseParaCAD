#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 5, agent 5.1, done with the pointer: an overlapping corner chosen in the Corner window, and
//! the Convert to Sheet Metal window on an L profile and on a cylinder with a flange (refused).
//! The volumes and areas are worked out here from the geometry (boxes for the tabs, quarter rings
//! for the bends, straight walls), not taken from the program.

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
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-w51-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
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
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn body(h: &Harness<'static, App>) -> Value {
    call(h, "part.measure", json!({}))["result"]["bodies"][0].clone()
}

fn volume(h: &Harness<'static, App>) -> f64 {
    body(h)["volume"].as_f64().unwrap_or(0.0)
}

/// The volume once it has come to `want` (a rebuild after OK takes a moment).
fn volume_is(h: &mut Harness<'static, App>, want: f64) -> f64 {
    let t = Instant::now();
    while (volume(h) - want).abs() > 1e-2 && t.elapsed() < Duration::from_secs(20) {
        h.run_steps(2);
    }
    volume(h)
}

/// An entry of the drop-down under a ribbon button.
fn menu(h: &mut Harness<'static, App>, button: &str, entry: &str) {
    h.state_mut().shell.ribbon_tab = 1;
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
    // the entry in the open list, at the window (which opens at either side of the view)
    let window = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    let from = h
        .ctx
        .memory(|m| m.area_rect(window))
        .map_or(300.0, |r| r.left().min(300.0));
    h.get_all_by_label(entry)
        .rfind(|n| n.rect().left() >= from)
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn ok_is_off(h: &Harness<'static, App>) -> bool {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .accesskit_node()
        .is_disabled()
}

fn wait_error(h: &mut Harness<'static, App>, needle: &str) -> String {
    settle(h, needle, |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.as_deref().is_some_and(|e| e.contains(needle)))
    });
    h.run_steps(3);
    h.state()
        .shell
        .dialog
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap()
}

fn wait_preview(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.showing)
    });
}

fn wait_count(h: &mut Harness<'static, App>, kind: &'static str, n: usize) {
    settle(h, kind, |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == kind)
            .count()
            == n
            && a.shell.dialog.is_none()
    });
    h.run_steps(3);
}

// the plate: 60 x 40 centred on the origin, 2 mm steel, r = 2, K = 0.4
const T: f64 = 2.0;
const W: f64 = 60.0;
const D: f64 = 40.0;

/// area of one millimetre of a 90 degree bend (a quarter of a ring of radii 2 and 4)
fn bend_section() -> f64 {
    PI / 4.0 * 12.0
}

fn plate() -> Harness<'static, App> {
    let h = window();
    call(
        &h,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    let r = call(
        &h,
        "feature.add_sheet_base",
        json!({"points": [[-30, -20], [30, -20], [30, 20], [-30, 20]]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let mut h = h;
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    h
}

fn flange(h: &mut Harness<'static, App>, name: &str, edge: usize, length: f64) -> i64 {
    let r = call(
        h,
        "feature.add_flange",
        json!({"name": name, "edge": {"index": edge}, "length": length}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let n = h.state().shell.docs[0].features.len();
    settle(h, "the flange", |a| a.shell.docs[0].features.len() > n);
    h.run_steps(3);
    r["result"]["feature"].as_i64().unwrap()
}

fn flat(h: &Harness<'static, App>) -> Value {
    call(h, "sheetmetal.flat_pattern", json!({}))["result"].clone()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Hover the control and the short tip with the reminder shows; the wheel shows the longer one.
fn tip_of(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    use sf_gui::tips::{HINT, tip};
    h.hover_at(at);
    h.run_steps(16);
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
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
    // away again, so the next one starts clean
    h.hover_at(egui::pos2(5.0, 5.0));
    h.run_steps(4);
}

// ------------------------------------------------------------------ overlapping corner

#[test]
fn an_overlapping_corner_is_chosen_in_the_corner_window_and_adds_both_leg_tabs() {
    let mut h = plate();
    flange(&mut h, "Wall A", 0, 10.0);
    flange(&mut h, "Wall B", 1, 10.0);
    let cross = bend_section() + 10.0 * T;
    let full = W * D * T + (W + D) * cross;
    assert!((volume(&h) - full).abs() < 1e-2);
    let area_before = f(&flat(&h)["area"]);
    menu(&mut h, "Flange", "Corner");
    pick(&mut h, "First flange", "Wall A");
    pick(&mut h, "Second flange", "Wall B");
    pick(
        &mut h,
        "Corner kind",
        "Overlap, the first leg covers the second",
    );
    // the kind has its tips: short on hover, long on the wheel
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Corner kind")
        .rect()
        .center();
    tip_of(&mut h, at, "field:sheet_corner.kind");
    // the space between the legs is asked for; 0 closes it
    type_in(&mut h, "Seam width (mm)", "0");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_corner", 1);
    // Wall A's leg runs r + t = 4 past the corner, Wall B's r - 0 = 2 towards it, both 10 long
    let tabs = (4.0 + 2.0) * 10.0;
    let want = full + tabs * T;
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    let area = f(&flat(&h)["area"]);
    assert!((area - (area_before + tabs)).abs() < 1e-6, "{area}");
    // the tab is flush with the outer face of Wall B: x = 30 + r + t
    assert!((f(&body(&h)["bbox"]["max"][0]) - 34.0).abs() < 1e-3);
}

#[test]
fn an_overlapping_corner_on_a_flange_not_at_90_degrees_is_explained_in_the_window() {
    let mut h = plate();
    let r = call(
        &h,
        "feature.add_flange",
        json!({"name": "Slope", "edge": {"index": 0}, "length": 10, "angle": 60}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    flange(&mut h, "Wall B", 1, 10.0);
    menu(&mut h, "Flange", "Corner");
    pick(&mut h, "First flange", "Slope");
    pick(&mut h, "Second flange", "Wall B");
    pick(
        &mut h,
        "Corner kind",
        "Overlap, the first leg covers the second",
    );
    type_in(&mut h, "Seam width (mm)", "0");
    let e = wait_error(&mut h, "bent 90 degrees");
    assert!(e.contains("overlapping corner"), "{e}");
    assert!(ok_is_off(&h));
}

// ------------------------------------------------------------------ convert

#[test]
fn an_l_profile_is_converted_in_its_window_to_a_base_and_a_flange_with_the_same_outer_faces() {
    let mut h = window();
    for b in [
        json!({"kind": "box", "a": 80, "b": 40, "c": 2, "origin": [0, 0, 0]}),
        json!({"kind": "box", "a": 80, "b": 2, "c": 30, "origin": [0, 38, 0]}),
    ] {
        let r = call(&h, "feature.add_primitive", b);
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    settle(&mut h, "the L", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    menu(&mut h, "Sheet Base", "Convert to Sheet Metal");
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Seam at the corners (mm, 0: closed)",
        )
        .rect()
        .center();
    tip_of(&mut h, at, "field:sheet_convert.corner_gap");
    type_in(&mut h, "Sheet thickness (mm)", "2");
    type_in(&mut h, "Bend radius (mm, empty: the thickness)", "2");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_flange", 1);
    // the base runs 0..36 (to the inner corner at 38 less r), the wall from z = 4 to 30
    let want = 80.0 * (36.0 * T + bend_section() + 26.0 * T);
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    let b = body(&h);
    for (i, (lo, hi)) in [(0.0, 80.0), (0.0, 40.0), (0.0, 30.0)].iter().enumerate() {
        assert!((f(&b["bbox"]["min"][i]) - lo).abs() < 1e-3, "{b}");
        assert!((f(&b["bbox"]["max"][i]) - hi).abs() < 1e-3, "{b}");
    }
    assert_eq!(flat(&h)["bend_count"], json!(1));
}

#[test]
fn a_cylinder_with_a_flange_is_refused_in_the_convert_window_as_a_curved_shape() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 40}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 60, "c": 2, "origin": [-30, -30, 0]}),
    );
    settle(&mut h, "the solid", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    menu(&mut h, "Sheet Base", "Convert to Sheet Metal");
    let e = wait_error(&mut h, "curved faces");
    assert!(e.contains("cylinder with a flange"), "{e}");
    assert!(ok_is_off(&h));
}
