#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bottom switches of the Supports window and the supports in the print check, done with
//! the mouse (F16.10h, i, j and the print check): Chamfer with brim, Anti-warp raft, Velcro
//! raft and Zero-gap interface send the same commands an agent would and the plate follows;
//! the Print window's check shows how much of the overhang the supports reach. The part is the
//! T of `print_support_ui.rs` (a column 10 x 10 x 20 and a shelf 40 x 10 x 4 on it from
//! x = -15), standing with the middle of its footprint at (100, 100).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::reach;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-bottom-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
    );
    settle(&mut h, "the T", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(_, hi)| (hi[2] - 24.0).abs() < 1e-6)
    });
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [100, 100]}),
    );
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(&mut h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    // since F20 the Print tab switches Show on plate on by itself and draws the bed (its bodies
    // count in the view's bounds and list); this test is about the part as before
    h.state_mut().shell.print.bed.hidden = true;
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(2);
    reach(&mut h, Role::Button, "Supports").click();
    h.run_steps(3);
    settle(&mut h, "the supports window", |a| {
        a.shell.print.support.list.is_some() && a.shell.print.state.is_some()
    });
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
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

fn get(h: &Harness<'static, App>) -> Value {
    call(h, "print.get", json!({}))["result"].clone()
}

fn state(a: &App) -> Value {
    a.shell.print.state.clone().unwrap_or(Value::Null)
}

fn switch(h: &mut Harness<'static, App>, name: &str) {
    reach(h, Role::CheckBox, name).click();
    h.run_steps(3);
}

fn lift(v: &Value) -> f64 {
    v["bodies"][0]["translation"][2].as_f64().unwrap()
}

#[test]
fn the_bottom_switches_chamfer_put_on_rafts_and_take_them_off() {
    let mut h = window();
    // the chamfer with brim: on for the body on the plate, and the window's state says so
    switch(&mut h, "Chamfer with brim");
    settle(&mut h, "the chamfer", |a| {
        state(a)["chamfer_brims"][0]["enabled"] == json!(true)
    });
    h.run_steps(3);
    let g = get(&h);
    assert_eq!(g["chamfer_brims"][0]["body"], json!("Solid1"));
    assert!(
        h.state().shell.status.starts_with("Chamfer with brim"),
        "{}",
        h.state().shell.status
    );
    assert!(
        h.get_by_role_and_label(Role::CheckBox, "Chamfer with brim")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    );
    // the anti-warp raft: the T stands on it (1.0 thick, 0.2 of air), the chamfer goes off
    switch(&mut h, "Anti-warp raft");
    settle(&mut h, "the raft", |a| {
        state(a)["rafts"][0]["enabled"] == json!(true) && (lift(&state(a)) - 1.2).abs() < 1e-9
    });
    let g = get(&h);
    assert_eq!(g["rafts"][0]["type"], json!("anti_warp"));
    assert_eq!(g["chamfer_brims"][0]["enabled"], json!(false));
    assert!((g["bodies"][0]["height"].as_f64().unwrap() - 25.2).abs() < 1e-9);
    // off again: back on the plate
    switch(&mut h, "Anti-warp raft");
    settle(&mut h, "the raft off", |a| {
        state(a)["rafts"][0]["enabled"] == json!(false) && lift(&state(a)).abs() < 1e-12
    });
    // the velcro raft: 4 thick, ribs 1 high, no air
    switch(&mut h, "Velcro raft");
    settle(&mut h, "the velcro raft", |a| {
        (lift(&state(a)) - 5.0).abs() < 1e-9
    });
    assert_eq!(get(&h)["rafts"][0]["type"], json!("velcro"));
    // with the plate shown the raft is drawn as a part of its own, the T standing on it (since
    // F20 step 3 the sidebar is one panel: "Print Setup" brings its Printer section, with the
    // Show on plate box, into view; the Supports window that had to be closed first is gone)
    reach(&mut h, Role::Button, "Print Setup").click();
    h.run_steps(3);
    settle(&mut h, "the Print window", |a| a.shell.print.open);
    h.run_steps(20);
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    settle(&mut h, "the raft on the plate", |a| {
        let d = &a.shell.docs[0];
        d.on_plate() && d.bodies.iter().any(|b| b.name == "Solid1 - Raft")
    });
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    assert!(
        lo[2].abs() < 1e-6 && (hi[2] - 29.0).abs() < 1e-6,
        "{lo:?} {hi:?}"
    );
    // the raft reaches 3 past what stands on it, the column (y 95..105; the T is no wider)
    assert!(
        (lo[1] - 92.0).abs() < 1e-2 && (hi[1] - 108.0).abs() < 1e-2,
        "{lo:?} {hi:?}"
    );
}

#[test]
fn zero_gap_supports_meet_the_model_and_the_check_shows_what_they_reach() {
    let mut h = window();
    call(
        &h,
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let before = h.state().shell.print.support.answers;
    switch(&mut h, "Zero-gap interface on the supports");
    settle(&mut h, "the zero gap", |a| {
        a.shell.print.support.answers > before
            && a.shell
                .print
                .support
                .supports()
                .first()
                .is_some_and(|s| s["top"].as_f64().is_some_and(|t| (t - 20.0).abs() < 2e-5))
    });
    h.run_steps(3);
    let s = &h.state().shell.print.support.supports()[0];
    assert_eq!(s["interface"]["slot"], json!(2), "{s}");
    assert!(
        h.get_by_role_and_label(Role::CheckBox, "Zero-gap interface on the supports")
            .accesskit_node()
            .toggled()
            == Some(Toggled::True)
    );
    // the print check in the Print window: the circle of 4 round the tip is held
    reach(&mut h, Role::Button, "Print Check").click();
    h.run_steps(3);
    settle(&mut h, "the check", |a| a.shell.print.check.is_some());
    h.run_steps(5);
    let held = 0.5 * 48.0 * 16.0 * (std::f64::consts::TAU / 48.0).sin();
    let c = h.state().shell.print.check.clone().unwrap();
    let got = c["bodies"][0]["overhang"]["supported_mm2"]
        .as_f64()
        .unwrap();
    assert!((got - held).abs() < 1e-3, "{got} vs {held}");
    assert!(
        h.query_by_label_contains("held by supports").is_some(),
        "the body's line says how much is held"
    );
    assert!(
        h.query_by_label_contains("Supports: 1 of 1 made, 0 pair(s) touching")
            .is_some()
    );
    // the thumbtack holds the circle of 4 round its tip only (the rest of the 300 mm2 of
    // overhang is not reached), so the headline is amber, not green; the print is not stopped
    assert!(
        h.query_by_label("Needs attention: the print is possible, see the notes")
            .is_some()
    );
    assert!(h.query_by_label("Ready: nothing to warn about").is_none());
    let left = 300.0 - held;
    assert!(
        h.query_by_label_contains(&format!("{left:.1} mm2 of overhang that no support holds"))
            .is_some()
    );
    assert!(
        h.state()
            .shell
            .status
            .starts_with("Print Check: needs attention"),
        "{}",
        h.state().shell.status
    );
    // a second thumbtack whose foot touches the first: not ready, and the window says why
    call(
        &h,
        "print.support_add",
        json!({"type": "thumbtack", "at": [90.5, 100]}),
    );
    reach(&mut h, Role::Button, "Print Check").click();
    h.run_steps(3);
    settle(&mut h, "the second check", |a| {
        a.shell
            .print
            .check
            .as_ref()
            .is_some_and(|c| c["ready"] == json!(false))
    });
    h.run_steps(5);
    assert!(h.query_by_label("Stopped: see the issues").is_some());
    // in the check's issues (and in the Supports window's warnings)
    assert!(
        h.query_all_by_label_contains("Supports 1 and 2 touch")
            .count()
            >= 2
    );
}
