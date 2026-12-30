#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Use sculpt shape" in the Print window, done with the mouse: a body with a sculpt skin has the
//! box ticked (the default) and is printed and drawn as its sculpted shape; unticking it prints
//! the CAD body; a body without a sculpt has the box grey. The plate is 60 x 40 x 10 with a
//! bump of 2 mm; the heights come from the points of `sculpt.mesh`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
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

const LABEL: &str = "Use sculpt shape of Solid1";

/// A part with a plate 60 x 40 x 10, a sculpt on its body with a bump of 2 mm, or without
/// the sculpt.
fn window(sculpt: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-sculpt-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    if sculpt {
        for (name, args) in [
            (
                "sculpt.create",
                json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 24}),
            ),
            ("sculpt.layer_add", json!({"name": "dents"})),
            (
                "sculpt.stroke",
                json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
            ),
        ] {
            let r = call(&h, name, args);
            assert_eq!(r["ok"], json!(true), "{name}: {r}");
        }
    }
    h.run_steps(5);
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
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

fn show_print(h: &mut Harness<'static, App>) {
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(h, Role::CheckBox, "Show Print (preview)").click();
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
}

fn open_window(h: &mut Harness<'static, App>) {
    reach(h, Role::Button, "Print Setup").click();
    h.run_steps(3);
    settle(h, "the recipe", |a| a.shell.print.state.is_some());
    h.run_steps(3);
}

fn body(h: &Harness<'static, App>) -> Value {
    h.state().shell.print.state.as_ref().unwrap()["bodies"][0].clone()
}

fn sculpt_height(h: &Harness<'static, App>) -> f64 {
    let m = call(h, "sculpt.mesh", json!({}))["result"].clone();
    m["bbox"]["max"][2].as_f64().unwrap() - m["bbox"]["min"][2].as_f64().unwrap()
}

#[test]
fn the_box_is_ticked_for_a_body_with_a_sculpt_and_unticking_prints_the_cad_body() {
    let mut h = window(true);
    show_print(&mut h);
    open_window(&mut h);
    let tall = sculpt_height(&h);
    assert!(tall > 11.0 && tall <= 12.0 + 1e-9, "{tall}");
    let b = body(&h);
    assert_eq!(b["shape"], json!("sculpt"));
    assert!((b["height"].as_f64().unwrap() - tall).abs() < 1e-3, "{b}");
    let c = reach(&mut h, Role::CheckBox, LABEL);
    assert!(!c.accesskit_node().is_disabled());
    assert_eq!(
        c.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    // untick: the CAD body, 10 mm high
    c.click();
    h.run_steps(3);
    settle(&mut h, "the CAD body", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["shape"] == json!("cad")
    });
    let b = body(&h);
    assert!((b["height"].as_f64().unwrap() - 10.0).abs() < 1e-6, "{b}");
    assert_eq!(b["use_sculpt"], json!(false));
    let c = h.get_by_role_and_label(Role::CheckBox, LABEL);
    assert_eq!(
        c.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    // the command saw the same
    let l = call(&h, "print.list", json!({}));
    assert_eq!(l["result"]["bodies"][0]["use_sculpt"], json!(false));
    // tick again: back to the sculpt
    reach(&mut h, Role::CheckBox, LABEL).click();
    h.run_steps(3);
    settle(&mut h, "the sculpt again", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["shape"] == json!("sculpt")
    });
    assert!((body(&h)["height"].as_f64().unwrap() - tall).abs() < 1e-3);
}

#[test]
fn show_on_plate_draws_the_sculpted_shape_when_the_box_is_ticked() {
    let mut h = window(true);
    show_print(&mut h);
    open_window(&mut h);
    let tall = sculpt_height(&h);
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    // the drawn shape is as tall as the skin, resting on the plate
    let draw = |h: &Harness<'static, App>| {
        let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
        (lo[2], hi[2])
    };
    settle(&mut h, "the sculpt drawn", |a| {
        let (lo, hi) = a.shell.docs[0].bounds.unwrap();
        (hi[2] - lo[2] - tall).abs() < 1e-2
    });
    let (lo, hi) = draw(&h);
    assert!(lo.abs() < 1e-2 && (hi - tall).abs() < 1e-2, "{lo} {hi}");
    // untick the sculpt: the drawn body is the CAD body, 10 high
    reach(&mut h, Role::CheckBox, LABEL).click();
    h.run_steps(3);
    settle(&mut h, "the CAD body drawn", |a| {
        let (lo, hi) = a.shell.docs[0].bounds.unwrap();
        a.shell.docs[0].on_plate() && (hi[2] - lo[2] - 10.0).abs() < 1e-2
    });
}

#[test]
fn the_box_is_grey_for_a_body_without_a_sculpt() {
    let mut h = window(false);
    show_print(&mut h);
    open_window(&mut h);
    let c = h.get_by_role_and_label(Role::CheckBox, LABEL);
    assert!(c.accesskit_node().is_disabled());
    assert_eq!(body(&h)["shape"], json!("cad"));
}

/// The line under the table (where the body stands, "Use sculpt shape") must not be squeezed into
/// one narrow column of the table: the real window once broke it letter by letter.
#[test]
fn the_sculpt_box_is_not_squeezed_into_a_narrow_column() {
    let mut h = window(true);
    show_print(&mut h);
    open_window(&mut h);
    let r = h.get_by_role_and_label(Role::CheckBox, LABEL).rect();
    // one line: wide enough for its words, not a tall strip
    assert!(r.width() >= 100.0, "the box is {} pt wide", r.width());
    assert!(r.height() <= 30.0, "the box is {} pt tall", r.height());
}
