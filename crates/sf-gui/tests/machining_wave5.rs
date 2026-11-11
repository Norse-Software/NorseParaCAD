#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, fifth round, in the window with the pointer: the Adaptive Clearing dialog, its
//! entry under the arrow of Machining, and the long tip of every new field given to a real press of
//! the mouse wheel.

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

/// A window on a part: a block 60 x 50 x 10 with its top at z 0, a sketch on XY with a 40 x 30
/// rectangle from (10, 10), the work zero on the XY plane, a 6 mm flat end mill as T1, and the
/// Manage tab in front.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-mill2-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    shell.edition = sf_gui::ribbon::Edition::Full;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
    );
    call(
        &h,
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0}),
    );
    call(
        &h,
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    settle(&mut h, "the sketch in the tree", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "sketch")
    });
    manage(&mut h);
    (h, project)
}

fn manage(h: &mut Harness<'static, App>) {
    let manage = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    h.state_mut().shell.ribbon_tab = manage;
    h.run_steps(4);
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}: {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(2);
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, label)
        .rect()
        .center();
    click_at(h, at);
}

/// The wheel pressed and let go over a place, after the pointer rested there.
fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(3);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
}

fn long_tip(key: &str) -> &'static str {
    sf_gui::tips::tip(key)
        .unwrap_or_else(|| panic!("a tip for {key}"))
        .1
}

/// The wheel over a field of the dialog (a text box or a list) shows the field's long tip.
fn wheel_on_field(
    h: &mut Harness<'static, App>,
    role: egui::accesskit::Role,
    label: &str,
    key: &str,
) {
    let at = h.get_by_role_and_label(role, label).rect().center();
    middle(h, at);
    h.get_by_label(long_tip(key));
    // away again, so the tip goes
    h.hover_at(egui::pos2(5.0, 1090.0));
    h.run_steps(4);
}

fn entry(h: &mut Harness<'static, App>, label: &str) {
    press(h, "Machining menu");
    h.run_steps(3);
    press(h, label);
    h.run_steps(3);
    settle(h, "the dialog", |a| a.shell.machine.dialog.is_some());
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .rect()
        .center();
    click_at(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, item: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .rect()
        .center();
    click_at(h, at);
    let at = h
        .get_all_by_label(item)
        .last()
        .unwrap_or_else(|| panic!("{item} in {list}"))
        .rect()
        .center();
    click_at(h, at);
}

fn operations(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "cam.machining", json!({}))["operations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn ok_and_wait(h: &mut Harness<'static, App>, n: usize) {
    press(h, "OK");
    settle(h, "the dialog closes", |a| a.shell.machine.dialog.is_none());
    let t = Instant::now();
    while operations(h).len() < n {
        assert!(t.elapsed() < Duration::from_secs(30));
        h.step();
    }
}

use egui::accesskit::Role;

#[test]
fn the_adaptive_clearing_dialog_adds_its_operation_and_its_fields_answer_the_wheel() {
    let (mut h, _) = window();
    // the entry under the arrow gives its long tip to the wheel and is not opened by it
    press(&mut h, "Machining menu");
    h.run_steps(3);
    let at = h
        .get_by_role_and_label(Role::Button, "Adaptive Clearing")
        .rect()
        .center();
    middle(&mut h, at);
    h.get_by_label(long_tip("Adaptive Clearing"));
    assert!(h.state().shell.machine.dialog.is_none());
    // the menu is still open: choose from it
    press(&mut h, "Adaptive Clearing");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.get_by_label("Adaptive Clearing");
    type_into(&mut h, "Depth (mm)", "2");
    type_into(&mut h, "Stepdown (mm)", "0");
    type_into(&mut h, "Most engagement (mm, 0: 15% of the tool)", "1.2");
    type_into(&mut h, "Turn radius (mm, 0: half the tool)", "2");
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Most engagement (mm, 0: 15% of the tool)",
        "field:mill.stepover",
    );
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Turn radius (mm, 0: half the tool)",
        "field:mill.turn_radius",
    );
    wheel_on_field(&mut h, Role::ComboBox, "Way in", "field:mill.entry");
    // the preview is planned by the same command an agent gives
    settle(&mut h, "the preview", |a| {
        !a.shell.machine.preview.is_empty()
    });
    ok_and_wait(&mut h, 1);
    let ops = operations(&h);
    assert_eq!(ops[0]["kind"], "adaptive");
    assert_eq!(ops[0]["stepover"], 1.2);
    assert_eq!(ops[0]["turn_radius"], 2.0);
    assert_eq!(ops[0]["facts"]["entry"], "helix");
    assert!(
        ops[0]["facts"]["max_engagement"].as_f64().unwrap() <= 1.2 + 1e-9,
        "{}",
        ops[0]
    );
    assert!(ops[0]["facts"]["uncut_area"].as_f64().unwrap() < 1.0);
    // a second one, with a ramp as the way in, chosen from the list
    entry(&mut h, "Adaptive Clearing");
    type_into(&mut h, "Depth (mm)", "2");
    type_into(&mut h, "Stepdown (mm)", "0");
    choose(&mut h, "Way in", "Ramp along the first pass");
    ok_and_wait(&mut h, 2);
    let ops = operations(&h);
    assert_eq!(ops[1]["kind"], "adaptive");
    assert_eq!(ops[1]["entry"], "ramp");
    assert_eq!(ops[1]["facts"]["entries"][0]["kind"], "ramp");
}
