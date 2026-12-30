#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The cavity panels of the Supports window (F16.10k, experimental): for each cavity kind that is
//! switched on a panel with every number of the engine, typed with the keyboard (Enter applies,
//! `print.cavity_set`), the recommended range as a hint, the engine's warnings and refusals under the
//! field, the answer line, and Reset to defaults. The part is a box 60 x 50 x 10, so the
//! checkerboard has 3 x 2 squares and its slits are `h sw ((nx-1)(B-2w) + (ny-1)(A-2w) -
//! (nx-1)(ny-1) sw)` mm3 with A = 60, B = 50, h = 0.5, w = 1.2.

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

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-cavity-panel-{}-{n}", std::process::id()));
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
        json!({"kind": "box", "a": 60, "b": 50, "c": 10}),
    );
    settle(&mut h, "the box", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(_, hi)| (hi[2] - 10.0).abs() < 1e-6)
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

fn cavities(h: &Harness<'static, App>) -> Value {
    call(h, "print.get", json!({}))["result"]["cavities"].clone()
}

fn wait_cavities(h: &mut Harness<'static, App>, n: usize, on: usize) {
    let t = Instant::now();
    loop {
        let c = cavities(h);
        let c = c.as_array().unwrap();
        if c.len() == n && c.iter().filter(|x| x["enabled"] == json!(true)).count() == on {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for the cavities: {c:?}"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn switch_on(h: &mut Harness<'static, App>, i: usize, on_count: usize) {
    let name = sf_gui::printsupport::CAVITY_SWITCHES[i].0;
    reach(h, Role::CheckBox, name).click();
    wait_cavities(h, on_count, on_count);
    h.run_steps(8);
}

/// Click a number field, replace its text and press Enter: real pointer and keyboard.
fn type_number(h: &mut Harness<'static, App>, label: &str, kind: &str, field: &str, text: &str) {
    type_number_as(h, label, kind, field, text, false);
}

fn type_number_as(
    h: &mut Harness<'static, App>,
    label: &str,
    kind: &str,
    field: &str,
    text: &str,
    refused: bool,
) {
    reveal(h, Role::SpinButton, label);
    reach(h, Role::SpinButton, label).click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::SpinButton, label)
        .type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    // one frame for the field to take the Enter before waiting for the answer (with the field
    // in the sidebar, waiting at once never saw the number go: found while moving the panel from
    // the Supports window to the sidebar's Support tab; the number does go with this frame)
    h.run_steps(1);
    if refused {
        settle(h, "the refusal", |a| {
            a.shell.print.support.cavity.refused.is_some()
        });
        h.run_steps(8);
    } else {
        answered(h, kind, field, text.parse().unwrap());
    }
}

fn reveal(h: &mut Harness<'static, App>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run_steps(3);
}

/// Wait until the window's last cavity answer has this number (or refused it), then let the
/// window draw it.
fn answered(h: &mut Harness<'static, App>, kind: &str, field: &str, v: f64) {
    settle(h, "the cavity answer", |a| {
        let c = &a.shell.print.support.cavity;
        c.refused.is_none()
            && c.answer.as_ref().is_some_and(|x| {
                x["cavities"].as_array().is_some_and(|l| {
                    l.iter().any(|o| {
                        o["type"] == json!(kind)
                            && o["sizes"][field]
                                .as_f64()
                                .is_some_and(|y| (y - v).abs() < 1e-9)
                    })
                })
            })
    });
    h.run_steps(8);
}

fn removed(h: &Harness<'static, App>, kind: &str) -> f64 {
    let l = call(h, "print.cavity_list", json!({}));
    l["result"]["worked_out"][0]["cavities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == json!(kind))
        .map_or(0.0, |c| c["removed_mm3"].as_f64().unwrap())
}

fn size(h: &Harness<'static, App>, kind: &str, name: &str) -> f64 {
    cavities(h)
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == json!(kind))
        .unwrap()["sizes"][name]
        .as_f64()
        .unwrap()
}

/// `h sw ((nx-1)(B-2w) + (ny-1)(A-2w) - (nx-1)(ny-1) sw^2)` for the 60 x 50 box, 3 x 2 squares.
fn slits(h: f64, sw: f64, w: f64) -> f64 {
    let (a, b) = (60.0, 50.0);
    let (nx, ny) = (3.0, 2.0);
    h * sw
        * ((nx - 1.0) * (b - 2.0 * w) + (ny - 1.0) * (a - 2.0 * w) - (nx - 1.0) * (ny - 1.0) * sw)
}

#[test]
fn a_panel_appears_for_each_kind_that_is_on_and_only_then() {
    let mut h = window();
    assert!(
        h.query_by_role_and_label(Role::SpinButton, "Checkerboard relief slit width")
            .is_none()
    );
    assert!(h.query_by_label("Reset to defaults").is_none());
    switch_on(&mut h, 0, 1);
    assert!(
        h.query_by_role_and_label(Role::SpinButton, "Checkerboard relief slit width")
            .is_some()
    );
    assert!(
        h.query_by_role_and_label(Role::SpinButton, "Stress breakers diameter")
            .is_none()
    );
    switch_on(&mut h, 1, 2);
    assert!(
        h.query_by_role_and_label(Role::SpinButton, "Stress breakers diameter")
            .is_some()
    );
    assert!(
        h.query_by_role_and_label(Role::SpinButton, "Corrugated walls groove depth")
            .is_none()
    );
    switch_on(&mut h, 2, 3);
    for n in [
        "Corrugated walls groove depth",
        "Corrugated walls groove width",
        "Corrugated walls groove pitch",
        "Corrugated walls shortest wall",
        "Corrugated walls end margin",
        "Corrugated walls start height",
        "Corrugated walls top margin",
        "Corrugated walls wall kept",
    ] {
        assert!(
            h.query_by_role_and_label(Role::SpinButton, n).is_some(),
            "{n}"
        );
    }
    for n in [
        "Checkerboard relief slit width",
        "Checkerboard relief slit height",
        "Checkerboard relief start height",
        "Checkerboard relief square size",
        "Checkerboard relief wall kept",
        "Stress breakers diameter",
        "Stress breakers count",
        "Stress breakers bottom margin",
        "Stress breakers top margin",
        "Stress breakers wall kept",
    ] {
        assert!(
            h.query_by_role_and_label(Role::SpinButton, n).is_some(),
            "{n}"
        );
    }
    assert!(
        h.query_by_role_and_label(Role::ComboBox, "Groove side")
            .is_some()
    );
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Breaker positions")
            .is_some()
    );
    // the recommended ranges are written beside the fields
    assert!(
        h.query_by_label_contains("Recommended 0.4 to 0.8; limits 0.2 to 3")
            .is_some()
    );
    assert!(h.query_by_label_contains("Recommended 20 to 25").is_some());
    // off again: the panel goes, the numbers stay
    reach(
        &mut h,
        Role::CheckBox,
        sf_gui::printsupport::CAVITY_SWITCHES[0].0,
    )
    .click();
    wait_cavities(&mut h, 3, 2);
    h.run_steps(8);
    assert!(
        h.query_by_role_and_label(Role::SpinButton, "Checkerboard relief slit width")
            .is_none()
    );
}

#[test]
fn a_typed_number_is_sent_exactly_and_the_removed_volume_follows_the_formula() {
    let mut h = window();
    switch_on(&mut h, 0, 1);
    // the answer line at the defaults
    let first = slits(0.5, 0.6, 1.2);
    assert!(
        (removed(&h, "checkerboard") - first).abs() < 1e-3,
        "{} vs {first}",
        removed(&h, "checkerboard")
    );
    assert!(
        h.query_by_label_contains(&format!("Removed {} mm3 in 3 slit lines", short(first)))
            .is_some(),
        "answer line"
    );
    assert!(
        h.query_by_label_contains("of the cross-section left")
            .is_some()
    );
    // type 0.8 into the slit width
    type_number(
        &mut h,
        "Checkerboard relief slit width",
        "checkerboard",
        "slit_width",
        "0.8",
    );
    assert_eq!(size(&h, "checkerboard", "slit_width"), 0.8);
    let want = slits(0.5, 0.8, 1.2);
    let got = removed(&h, "checkerboard");
    assert!((got - want).abs() < 1e-3, "{got} vs {want}");
    assert!(got > first + 10.0);
    settle(&mut h, "the line", |_| true);
    let line: Vec<String> = h
        .query_all_by_label_contains("Removed")
        .map(|n| format!("{:?}", n.accesskit_node().label()))
        .collect();
    assert!(
        h.query_by_label_contains(&format!("Removed {} mm3", short(want)))
            .is_some(),
        "{line:?} want {}",
        short(want)
    );
    // the wall: 2.0 instead of 1.2
    type_number(
        &mut h,
        "Checkerboard relief wall kept",
        "checkerboard",
        "wall",
        "2",
    );
    assert_eq!(size(&h, "checkerboard", "wall"), 2.0);
    let want = slits(0.5, 0.8, 2.0);
    assert!(
        (removed(&h, "checkerboard") - want).abs() < 1e-3,
        "{} vs {want}",
        removed(&h, "checkerboard")
    );
}

fn short(x: f64) -> String {
    let t = format!("{x:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[test]
fn a_number_outside_recommended_range_is_allowed_and_said_in_amber() {
    let mut h = window();
    switch_on(&mut h, 0, 1);
    type_number(
        &mut h,
        "Checkerboard relief slit width",
        "checkerboard",
        "slit_width",
        "1.0",
    );
    assert_eq!(size(&h, "checkerboard", "slit_width"), 1.0);
    assert!(
        h.query_all_by_label_contains("`slit_width` 1 is outside the recommended range 0.4 to 0.8")
            .count()
            >= 1
    );
    assert!(h.state().shell.print.support.cavity.refused.is_none());
}

#[test]
fn a_refused_number_shows_the_message_and_changes_nothing() {
    let mut h = window();
    switch_on(&mut h, 0, 1);
    let before = removed(&h, "checkerboard");
    // 0.1 mm is under the hard limit of 0.2
    type_number_as(
        &mut h,
        "Checkerboard relief slit width",
        "checkerboard",
        "slit_width",
        "0.1",
        true,
    );
    assert_eq!(
        size(&h, "checkerboard", "slit_width"),
        0.6,
        "the recipe is as it was"
    );
    assert!((removed(&h, "checkerboard") - before).abs() < 1e-9);
    let r = h
        .state()
        .shell
        .print
        .support
        .cavity
        .refused
        .clone()
        .expect("a refusal");
    assert_eq!(
        (r.kind.as_str(), r.field.as_str()),
        ("checkerboard", "slit_width")
    );
    assert!(
        r.message
            .contains("`slit_width` must be from 0.2 to 3, not 0.1"),
        "{}",
        r.message
    );
    assert!(
        h.query_by_label_contains("Refused, nothing changed")
            .is_some()
    );
    // the field shows the number it has
    let v = h.get_by_role_and_label(Role::SpinButton, "Checkerboard relief slit width");
    assert!(
        v.accesskit_node()
            .numeric_value()
            .is_some_and(|x| (x - 0.6).abs() < 1e-9)
            || v.accesskit_node()
                .value()
                .is_some_and(|t| t.starts_with("0.6")),
        "{:?}",
        v.accesskit_node().value()
    );
    // a good number takes the message away
    type_number(
        &mut h,
        "Checkerboard relief slit width",
        "checkerboard",
        "slit_width",
        "0.5",
    );
    assert_eq!(size(&h, "checkerboard", "slit_width"), 0.5);
    assert!(
        h.query_by_label_contains("Refused, nothing changed")
            .is_none()
    );
}

#[test]
fn reset_puts_every_number_of_the_kind_back_to_defaults() {
    let mut h = window();
    switch_on(&mut h, 0, 1);
    switch_on(&mut h, 1, 2);
    type_number(
        &mut h,
        "Checkerboard relief slit width",
        "checkerboard",
        "slit_width",
        "0.8",
    );
    type_number(
        &mut h,
        "Checkerboard relief square size",
        "checkerboard",
        "pitch",
        "20",
    );
    type_number(
        &mut h,
        "Stress breakers diameter",
        "stress_breakers",
        "diameter",
        "2",
    );
    assert_eq!(size(&h, "checkerboard", "slit_width"), 0.8);
    assert_eq!(size(&h, "checkerboard", "pitch"), 20.0);
    // reset the checkerboard only
    reveal(
        &mut h,
        Role::Button,
        "Reset Checkerboard relief to defaults",
    );
    reach(
        &mut h,
        Role::Button,
        "Reset Checkerboard relief to defaults",
    )
    .click();
    answered(&mut h, "checkerboard", "pitch", 25.0);
    assert_eq!(size(&h, "checkerboard", "slit_width"), 0.6);
    assert_eq!(size(&h, "checkerboard", "pitch"), 25.0);
    assert_eq!(size(&h, "checkerboard", "wall"), 1.2);
    assert_eq!(
        size(&h, "stress_breakers", "diameter"),
        2.0,
        "the other kind is left alone"
    );
    assert!((removed(&h, "checkerboard") - slits(0.5, 0.6, 1.2)).abs() < 1e-3);
    reveal(&mut h, Role::Button, "Reset Stress breakers to defaults");
    reach(&mut h, Role::Button, "Reset Stress breakers to defaults").click();
    answered(&mut h, "stress_breakers", "diameter", 1.5);
    assert_eq!(size(&h, "stress_breakers", "diameter"), 1.5);
    assert_eq!(size(&h, "stress_breakers", "count"), 4.0);
}

#[test]
fn the_stress_breakers_count_and_the_corrugated_side_are_set_from_the_panel() {
    let mut h = window();
    switch_on(&mut h, 1, 1);
    let four = removed(&h, "stress_breakers");
    type_number(
        &mut h,
        "Stress breakers count",
        "stress_breakers",
        "count",
        "2",
    );
    assert_eq!(size(&h, "stress_breakers", "count"), 2.0);
    let two = removed(&h, "stress_breakers");
    assert!((two * 2.0 - four).abs() < 1e-2, "{two} {four}");
    switch_on(&mut h, 2, 2);
    reveal(&mut h, Role::ComboBox, "Groove side");
    reach(&mut h, Role::ComboBox, "Groove side").click();
    h.run_steps(3);
    h.get_by_label("Both").click();
    settle(&mut h, "the side", |a| {
        a.shell
            .print
            .support
            .cavity
            .answer
            .as_ref()
            .is_some_and(|x| {
                x["cavities"]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|o| o["side"] == json!("both")))
            })
    });
    let c = cavities(&h);
    let g = c
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == json!("corrugated"))
        .unwrap();
    assert_eq!(g["side"], json!("both"));
}
