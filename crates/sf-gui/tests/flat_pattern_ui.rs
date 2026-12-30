#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The flat pattern window with the mouse: the bend deduction table is opened, a row is typed and
//! set, the bend table in the window shows the allowance the row gives (marked as from the table),
//! the blank is shown flat in the view with its bend lines, and clearing the table puts the
//! K-factor back. The numbers are worked out here by hand:
//! 2 (r + t) tan(angle / 2) minus the deduction, and angle * (r + K t). (Wave 5, agent 5.4.)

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
    let project = std::env::temp_dir().join(format!("sf-flatui-{}-{n}", std::process::id()));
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

fn click_button(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(4);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let b = h.get_by_role_and_label(egui::accesskit::Role::TextInput, label);
    b.click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(2);
}

/// The first bend of the pattern the window holds.
fn bend(h: &Harness<'static, App>) -> Value {
    h.state().shell.sheet.pattern.as_ref().unwrap()["bend_lines"][0].clone()
}

/// Wait for a new pattern after something changed it.
fn next_pattern(h: &mut Harness<'static, App>, before: u64) {
    settle(h, "a new pattern", |a| a.shell.sheet.answers > before);
    h.run_steps(4);
}

#[test]
fn a_deduction_row_typed_in_the_window_sets_the_allowance_and_clearing_it_brings_the_k_factor_back()
{
    let mut h = window();
    call(
        &h,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    call(
        &h,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]]}),
    );
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    call(
        &h,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 20}),
    );
    settle(&mut h, "the flange", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_flange")
    });
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Unfold")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap()
        .click();
    settle(&mut h, "the pattern", |a| a.shell.sheet.pattern.is_some());
    h.run_steps(4);
    // by hand: K gives 90 degrees x (2 + 0.8) = 4.398; the table row gives 8 - 3.2 = 4.8
    let k_ba = PI / 2.0 * 2.8;
    assert!((bend(&h)["allowance"].as_f64().unwrap() - k_ba).abs() < 1e-9);
    assert_eq!(bend(&h)["rule"], json!("k_factor"));
    // the table is closed to begin with, and opens with a click on its title
    assert!(h.query_by_label("Set deduction").is_none());
    h.get_by_label("Bend deductions").click();
    h.run_steps(4);
    h.get_by_label_contains("No rows");
    // nothing typed: the session says what is wrong, in the window
    let before = h.state().shell.sheet.answers;
    click_button(&mut h, "Set deduction");
    settle(&mut h, "the refusal", |a| a.shell.sheet.error.is_some());
    h.run_steps(3);
    assert_eq!(h.state().shell.sheet.answers, before, "no new pattern");
    // an angle of 90 and a deduction of 3.2, the radius left blank: the sheet's
    type_into(&mut h, "Angle", "90");
    type_into(&mut h, "Deduction", "3.2");
    let before = h.state().shell.sheet.answers;
    click_button(&mut h, "Set deduction");
    next_pattern(&mut h, before);
    assert!(h.state().shell.sheet.error.is_none());
    assert!((bend(&h)["allowance"].as_f64().unwrap() - 4.8).abs() < 1e-9);
    assert_eq!(bend(&h)["rule"], json!("deduction"));
    h.get_by_label_contains("4.8 (table)");
    h.get_by_label_contains("1 rows, 1 for this sheet");
    // the blank is 40 + 4.8 + 20 long and 60 wide, as the window says
    h.get_by_label_contains("Blank size: 60 x 64.8 mm");
    // shown flat in the view, the bend line is drawn
    click_button(&mut h, "Show unfolded");
    h.run_steps(6);
    assert!(h.state().shell.sheet.unfolded);
    click_button(&mut h, "Show folded");
    // clearing the table puts the K-factor back
    let before = h.state().shell.sheet.answers;
    click_button(&mut h, "Clear deductions");
    next_pattern(&mut h, before);
    assert!((bend(&h)["allowance"].as_f64().unwrap() - k_ba).abs() < 1e-9);
    assert_eq!(bend(&h)["rule"], json!("k_factor"));
    assert!(h.state().shell.sheet.deductions.is_empty());
}

#[test]
fn the_new_controls_of_the_window_have_tips() {
    let h = window();
    for key in [
        "sheet:Deduction radius",
        "sheet:Deduction angle",
        "sheet:Deduction value",
        "sheet:Set deduction",
        "sheet:Clear deductions",
    ] {
        let (short, long) = sf_gui::tips::tip(key).expect(key);
        assert!(short.chars().count() <= 60, "{key}: {short}");
        assert!(long.chars().count() <= 330, "{key}: {long}");
    }
    drop(h);
}
