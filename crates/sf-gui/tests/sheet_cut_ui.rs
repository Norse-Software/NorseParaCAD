#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Sheet Cut window, done with the pointer: a sketch of a closed outline over a bend is picked
//! under the arrow of the Flange button, an outline that reaches past the blank is explained, and
//! the hole that is cut takes the volume worked out here by hand (area x thickness on the plate and
//! the leg, area x thickness x (r + t/2) / (r + K t) in the bend; the pieces of a diamond are
//! triangles), not taken from the program.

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
    let project = std::env::temp_dir().join(format!("sf-sheetcut-{}-{n}", std::process::id()));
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

// the plate: 60 x 40 centred on the origin, 2 mm steel, r = 2, K = 0.4
const T: f64 = 2.0;
const R: f64 = 2.0;
const K: f64 = 0.4;
const W: f64 = 60.0;
const D: f64 = 40.0;

fn ba90() -> f64 {
    std::f64::consts::FRAC_PI_2 * (R + K * T)
}

fn plate_with_wall() -> Harness<'static, App> {
    let h = window();
    call(
        &h,
        "sheetmetal.define",
        json!({"thickness": T, "radius": R, "k_factor": K, "material": "steel"}),
    );
    let r = call(
        &h,
        "feature.add_sheet_base",
        json!({"points": [[-30, -20], [30, -20], [30, 20], [-30, 20]]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    // a wall on the front edge (y = -20), bent up 90 degrees, leg 20
    let r = call(
        &h,
        "feature.add_flange",
        json!({"name": "Wall", "edge": {"index": 0}, "length": 20}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let mut h = h;
    settle(&mut h, "the wall", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_flange")
            && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    h
}

/// A sketch on XY with one closed polyline; returns its name.
fn sketch(h: &mut Harness<'static, App>, points: Value) -> String {
    let n = h.state().shell.docs[0].features.len();
    let sk = call(h, "sketch.new", json!({}))["result"]["sketch"].clone();
    let r = call(
        h,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": points, "closed": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(h, "the sketch", |a| a.shell.docs[0].features.len() > n);
    h.run_steps(3);
    h.state().shell.docs[0]
        .features
        .iter()
        .rfind(|f| f.kind == "sketch")
        .unwrap()
        .name
        .clone()
}

#[test]
fn a_diamond_over_the_bend_is_cut_from_its_sketch_in_the_sheet_cut_window() {
    let mut h = plate_with_wall();
    // one that reaches past the right side of the plate, and a diamond on the middle of the bend
    let off = sketch(&mut h, json!([[26, 0], [34, 0], [34, 6], [26, 6]]));
    let (c, d) = (-20.0 - ba90() / 2.0, 4.0);
    let good = sketch(&mut h, json!([[0.0, c - d], [d, c], [0.0, c + d], [-d, c]]));
    let before = volume(&h);
    menu(&mut h, "Flange", "Sheet Cut");
    pick(&mut h, "Sketch of the outlines to cut", &off);
    let e = wait_error(&mut h, "not wholly inside the flat blank");
    assert!(e.contains("mm2"), "{e}");
    assert!(ok_is_off(&h));
    pick(&mut h, "Sketch of the outlines to cut", &good);
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_cut", 1);
    // by hand: each tip (d - BA/2 high) is a triangle of its height squared, in the plate and in
    // the leg; the rest of the diamond is in the bend
    let tip = (d - ba90() / 2.0).powi(2);
    let in_bend = 2.0 * d * d - 2.0 * tip;
    let removed = 2.0 * tip * T + in_bend * T * (R + T / 2.0) / (R + K * T);
    let got = volume_is(&mut h, before - removed);
    assert!(
        (before - got - removed).abs() < 2e-3 * removed,
        "removed {} by hand {removed}",
        before - got
    );
    // a hole in the flat shape, the area of the diamond taken from the blank
    let p = call(&h, "sheetmetal.flat_pattern", json!({}))["result"].clone();
    assert_eq!(p["holes"].as_array().unwrap().len(), 1, "{p}");
    let blank = W * D + W * (ba90() + 20.0);
    assert!(
        (p["area"].as_f64().unwrap() - (blank - 2.0 * d * d)).abs() < 1e-6,
        "{p}"
    );
    // one step of undo takes it away
    call(&h, "session.undo", json!({}));
    let back = volume_is(&mut h, before);
    assert!((back - before).abs() < 1e-2);
}

#[test]
fn the_sheet_cut_entry_and_its_sketch_field_have_a_short_tip_and_a_longer_one_on_the_wheel() {
    let mut h = plate_with_wall();
    sketch(&mut h, json!([[-5, -5], [5, -5], [5, 5], [-5, 5]]));
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Flange menu")
        .click();
    h.run_steps(3);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Sheet Cut")
        .rect()
        .center();
    tip_of(&mut h, at, "Sheet Cut");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Sheet Cut")
        .click();
    h.run_steps(3);
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::ComboBox,
            "Sketch of the outlines to cut",
        )
        .rect()
        .center();
    tip_of(&mut h, at, "field:sheet_cut.sketch_id");
}

#[test]
fn a_bend_drawn_after_the_wall_carries_the_wall_on_its_leg() {
    let mut h = plate_with_wall();
    // a line 15 from the front edge, along it
    let n = h.state().shell.docs[0].features.len();
    let sk = call(&h, "sketch.new", json!({}))["result"]["sketch"].clone();
    let r = call(
        &h,
        "sketch.add_line",
        json!({"sketch": sk, "from": [-40.0, -5.0], "to": [40.0, -5.0]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the sketch", |a| a.shell.docs[0].features.len() > n);
    h.run_steps(3);
    let line = h.state().shell.docs[0]
        .features
        .iter()
        .rfind(|f| f.kind == "sketch")
        .unwrap()
        .name
        .clone();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Bend")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the Bend button")
        .click();
    h.run_steps(3);
    pick(&mut h, "Sketch with the bend line", &line);
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_bend", 1);
    // by hand: the plate keeps 25 - BA/2 of its 40, the strip's leg is 15 - BA/2, the wall rides
    // on it (a quarter ring of radii 2 and 4 and a 20 mm leg, 60 long, as before)
    let ring = 60.0 * std::f64::consts::FRAC_PI_4 * ((R + T).powi(2) - R * R);
    let kept = 25.0 - ba90() / 2.0;
    let leg = 15.0 - ba90() / 2.0;
    let want = kept * W * T + 2.0 * ring + leg * W * T + 20.0 * W * T;
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // the strip stands up, and the wall on its end turns back over the plate
    let top = body(&h)["bbox"]["max"][2].as_f64().unwrap();
    assert!((top - (2.0 * (T + R) + leg)).abs() < 1e-4, "{top}");
    // the flat shape is as it was: the plate and the wall's blank
    let p = call(&h, "sheetmetal.flat_pattern", json!({}))["result"].clone();
    assert!(
        (p["area"].as_f64().unwrap() - (W * D + W * (ba90() + 20.0))).abs() < 1e-6,
        "{p}"
    );
}
