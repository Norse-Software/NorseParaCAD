#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Create Sculpt with the mouse: which body it takes, what it says when the part has none, and
//! what it says while an Extrude (or another feature) is open and not yet confirmed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::sculptui::Where;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
const SCULPT_TAB: usize = 5;
const NONE: &str = "No 3D body found. Extrude a sketch in 3D Model first.";

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-skpick-{}-{n}", std::process::id()));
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

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn add_box(h: &mut Harness<'static, App>, origin: [f64; 3], bodies: usize) {
    let r = call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20, "operation": "new", "origin": origin}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(h, "the body", |a| a.shell.docs[0].bodies.len() == bodies);
    h.run_steps(3);
}

#[test]
fn a_part_with_no_body_says_what_to_do_in_the_window() {
    let mut h = window();
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    // the window already says it
    h.get_by_label_contains(NONE);
    press(&mut h, "Create");
    settle(&mut h, "the trouble", |a| {
        a.shell.sculpt.errors.contains_key(&Where::Create)
    });
    let e = h.state().shell.sculpt.errors[&Where::Create].clone();
    assert!(e.contains(NONE), "{e}");
    assert!(!e.contains("Say which body"), "{e}");
}

#[test]
fn with_several_bodies_the_one_the_list_shows_is_the_one_taken() {
    let mut h = window();
    add_box(&mut h, [0.0, 0.0, 0.0], 1);
    add_box(&mut h, [500.0, 0.0, 0.0], 2);
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    // the list shows the first body; Create is pressed without touching it
    press(&mut h, "Create");
    settle(&mut h, "the sculpt", |a| a.shell.sculpt.sculpt().is_some());
    assert!(
        !h.state().shell.sculpt.errors.contains_key(&Where::Create),
        "{:?}",
        h.state().shell.sculpt.errors
    );
    let l = call(&h, "sculpt.list", json!({}));
    assert_eq!(l["result"]["sculpts"][0]["frame"]["body"], "Solid1", "{l}");
}

#[test]
fn an_extrude_not_yet_confirmed_is_told_to_be_finished_first() {
    let mut h = window();
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [0, 0], "radius": 30}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.id == s && f.closed_regions == Some(1))
    });
    button(&mut h, 1, "Extrude");
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    settle(&mut h, "the preview", |a| a.shell.docs[0].preview.is_some());
    let features = h.state().shell.docs[0].features.len();
    // on to the Sculpt tab, without OK
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    assert_eq!(
        h.state().shell.status,
        "Finish the Extrude first: press OK or Cancel"
    );
    assert!(!h.state().shell.sculpt.create_open);
    // nothing was confirmed or thrown away
    assert!(h.state().shell.dialog.is_some());
    assert_eq!(h.state().shell.docs[0].features.len(), features);
    assert!(h.state().shell.docs[0].bodies.is_empty() || h.state().shell.docs[0].preview.is_some());
    // Cancel, and the window opens as it did
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    press(&mut h, "Cancel");
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    assert!(h.state().shell.sculpt.create_open);
}
