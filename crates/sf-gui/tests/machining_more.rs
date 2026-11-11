#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, second round, in the window with the pointer: the way into a pocket chosen in the
//! Pocket dialog, the Waterline Finish and Trochoidal Slot dialogs, and the G-code button of a
//! cutting sheet writing the sheet's program. Every new field gives its long tip to a real press
//! of the mouse wheel.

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
fn a_pocket_goes_in_on_a_helix_chosen_in_the_dialog_and_the_new_fields_answer_the_wheel() {
    let (mut h, _) = window();
    entry(&mut h, "Pocket");
    type_into(&mut h, "Depth (mm)", "4");
    type_into(&mut h, "Stepover (mm)", "2.4");
    choose(&mut h, "Way in", "Helix");
    type_into(&mut h, "Entry angle (degrees)", "4");
    wheel_on_field(&mut h, Role::ComboBox, "Way in", "field:mill.entry");
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Entry angle (degrees)",
        "field:mill.entry_angle",
    );
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Helix diameter (mm, 0: half the tool)",
        "field:mill.helix_diameter",
    );
    // the preview is planned with the helix
    settle(&mut h, "the preview", |a| {
        !a.shell.machine.preview.is_empty()
    });
    ok_and_wait(&mut h, 1);
    let op = &operations(&h)[0];
    assert_eq!(op["entry"], "helix");
    assert_eq!(op["entry_angle"], 4.0);
    assert_eq!(op["facts"]["entries"][0]["kind"], "helix");
}

#[test]
fn waterline_and_trochoidal_dialogs_add_their_operations() {
    let (mut h, _) = window();
    // the entries under the arrow give their long tips to the wheel and do not open by it
    press(&mut h, "Machining menu");
    h.run_steps(3);
    for label in ["Waterline Finish", "Trochoidal Slot"] {
        let at = h.get_by_role_and_label(Role::Button, label).rect().center();
        middle(&mut h, at);
        h.get_by_label(long_tip(label));
        assert!(h.state().shell.machine.dialog.is_none(), "{label}");
    }
    // the menu is still open: choose from it
    press(&mut h, "Waterline Finish");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.get_by_label("Waterline Finish");
    type_into(&mut h, "Depth (mm, empty: to the lowest point)", "4");
    type_into(&mut h, "Stepdown (mm, 0: from the scallop)", "2");
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Scallop height (mm)",
        "field:mill.scallop",
    );
    ok_and_wait(&mut h, 1);
    let ops = operations(&h);
    assert_eq!(ops[0]["kind"], "waterline");
    // round the block's walls at -2 and -4
    assert_eq!(ops[0]["facts"]["levels"], json!([-2.0, -4.0]), "{}", ops[0]);
    entry(&mut h, "Trochoidal Slot");
    type_into(&mut h, "Depth (mm)", "2");
    type_into(&mut h, "Stepdown (mm)", "0");
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Slot width (mm)",
        "field:mill.slot_width",
    );
    wheel_on_field(
        &mut h,
        Role::TextInput,
        "Most engagement (degrees)",
        "field:mill.engagement",
    );
    ok_and_wait(&mut h, 2);
    let ops = operations(&h);
    assert_eq!(ops[1]["kind"], "trochoidal");
    assert_eq!(ops[1]["slot_width"], 9.0);
    assert!(ops[1]["facts"]["engagement"].as_f64().unwrap() <= 90.0);
}

#[test]
fn the_g_code_button_of_a_cutting_sheet_writes_the_sheets_program() {
    let (mut h, project) = window();
    call(&h, "document.save", json!({"path": "block"}));
    let sheet = call(&h, "cam.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &h,
        "cam.set_sheet",
        json!({"doc": sheet, "width": 200, "height": 150, "thickness": 10, "margin": 10}),
    );
    call(
        &h,
        "cam.add_part",
        json!({"doc": sheet, "path": "block.sforge"}),
    );
    settle(&mut h, "the sheet", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(sf_core::model::DocKind::Cam))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(sf_core::model::DocKind::Cam))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(4);
    manage(&mut h);
    // the wheel on the button gives its long tip, which no longer says it is not made
    let at = h
        .get_by_role_and_label(Role::Button, "G-code")
        .rect()
        .center();
    middle(&mut h, at);
    h.get_by_label(long_tip("G-code"));
    assert!(h.state().shell.machine.dialog.is_none());
    press(&mut h, "G-code");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.get_by_label("Sheet G-code");
    // the program is shown before it is written
    settle(&mut h, "the text", |a| {
        a.shell
            .machine
            .dialog
            .as_ref()
            .is_some_and(|d| d.text.is_some())
    });
    choose(&mut h, "Dialect", "GRBL");
    for (role, label, key) in [
        (Role::ComboBox, "Material", "field:mill_sheet.material"),
        (
            Role::TextInput,
            "Below the sheet (mm)",
            "field:mill_sheet.breakthrough",
        ),
        (
            Role::TextInput,
            "Stepdown (mm, 0: through at once)",
            "field:mill_sheet.stepdown",
        ),
    ] {
        wheel_on_field(&mut h, role, label, key);
    }
    // the holding tabs: each field has its long tip on a real middle press, then the values
    for (label, key) in [
        ("Holding tabs per outline", "field:mill_sheet.tabs"),
        ("Tab length (mm)", "field:mill_sheet.tab_width"),
        ("Tab height (mm)", "field:mill_sheet.tab_height"),
    ] {
        wheel_on_field(&mut h, Role::TextInput, label, key);
    }
    type_into(&mut h, "Holding tabs per outline", "2");
    type_into(&mut h, "Tab length (mm)", "10");
    type_into(&mut h, "Tab height (mm)", "2");
    type_into(&mut h, "File", "sheet_out.nc");
    press(&mut h, "OK");
    settle(&mut h, "written", |a| {
        a.shell.status.starts_with("G-code written")
    });
    let status = h.state().shell.status.clone();
    let path = status
        .trim_start_matches("G-code written: ")
        .split(" (")
        .next()
        .unwrap()
        .to_owned();
    assert!(path.ends_with("sheet_out.nc"), "{status}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Dialect grbl"), "{text}");
    assert!(
        text.contains("Z-10.2"),
        "through the 10 mm sheet and 0.2 more"
    );
    assert!(!text.contains("M6"), "GRBL has no tool changer");
    // tabs of 2 mm from the bottom of the 10 mm sheet: the cutter rises to Z-8 over them
    assert!(
        text.contains("Holding tabs: 2 per outline, 10 mm long, 2 mm high"),
        "{text}"
    );
    assert!(
        text.contains("Z-8"),
        "the tab height is in the program: {text}"
    );
    let _ = project;
}
