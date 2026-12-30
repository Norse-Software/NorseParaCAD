#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Print tab (F16, preview) done with the mouse: it is hidden until the setting "Show Print
//! (preview)" is ticked, its window places, turns and colours a body through the `print.*`
//! commands, Lay Flat puts a face clicked in the 3D view onto the plate, Check gives the print
//! check and Export 3MF writes the file through the file dialog. Expected heights come from the
//! box 10 x 20 x 30.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::reach;

static N: AtomicUsize = AtomicUsize::new(0);

/// A part with a box 10 x 20 x 30 from the origin, fitted in the view; and the project folder.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-print-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.clone();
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
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    (h, folder)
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

fn click(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Role::Button, label).click();
    h.run_steps(3);
}

fn has_tab(h: &Harness<'static, App>, name: &str) -> bool {
    h.query_all_by_label(name).next().is_some()
}

/// Tick "Show Print (preview)" in the Settings window and go to the Print tab.
fn show_print(h: &mut Harness<'static, App>) {
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    assert!(h.state().shell.show_print);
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

/// The body (the box) as the window knows it.
fn body(h: &Harness<'static, App>) -> Value {
    h.state().shell.print.state.as_ref().unwrap()["bodies"][0].clone()
}

fn height(h: &Harness<'static, App>) -> f64 {
    body(h)["height"].as_f64().unwrap()
}

fn open_window(h: &mut Harness<'static, App>) {
    click(h, "Print Setup");
    settle(h, "the recipe", |a| a.shell.print.state.is_some());
    h.run_steps(3);
}

#[test]
fn the_print_tab_is_hidden_until_the_setting_is_ticked_and_the_setting_is_remembered() {
    let (mut h, _) = window();
    // the tab is on by default since the public alpha, and the default is what a settings file
    // without the key (every file from before) gets
    assert!(h.state().shell.show_print);
    assert!(has_tab(&h, "Print"), "the Print tab is there by default");
    assert!(h.state().shell.settings().show_print);
    assert!(sf_gui::settings::Settings::default().show_print);
    let mut loaded = sf_gui::settings::Settings::default();
    loaded.load_from(&json!({"dark": false}));
    assert!(loaded.show_print);
    // a person who switched it off keeps it off
    loaded.load_from(&json!({"show_print": false}));
    assert!(!loaded.show_print);
    // switched off, the tab is gone, and the setting brings it back
    let mut off = h.state().shell.settings();
    off.show_print = false;
    h.state_mut().shell.apply_settings(&off);
    h.run_steps(3);
    assert!(
        !has_tab(&h, "Print"),
        "no Print tab when it is switched off"
    );
    show_print(&mut h);
    assert!(has_tab(&h, "Print"));
    // the five buttons of the tab are there
    for b in [
        "Print Setup",
        "Lay Flat",
        "Filament",
        "Print Check",
        "Export 3MF",
    ] {
        h.get_by_role_and_label(Role::Button, b);
    }
    assert!(h.state().shell.settings().show_print);
    // the window goes with the tab when the setting is turned off another way (settings taken in
    // from a file)
    click(&mut h, "Print Setup");
    settle(&mut h, "the window", |a| a.shell.print.state.is_some());
    let mut off = h.state().shell.settings();
    off.show_print = false;
    h.state_mut().shell.apply_settings(&off);
    h.run_steps(3);
    assert!(!h.state().shell.print.open);
    assert!(h.query_by_label("Print (preview)").is_none());
    h.state_mut().shell.show_print = true;
    h.run_steps(3);
    // and unticking it takes the tab away again
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    reach(&mut h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(5);
    assert!(!h.state().shell.show_print);
    assert!(
        h.query_by_role_and_label(Role::Button, "Print Setup")
            .is_none()
    );
}

#[test]
fn the_window_turns_colours_places_and_checks_the_body_with_the_mouse() {
    let (mut h, _) = window();
    show_print(&mut h);
    open_window(&mut h);
    assert!((height(&h) - 30.0).abs() < 1e-6);
    // the slot: 2
    reach(&mut h, Role::ComboBox, "Slot of Solid1").click();
    h.run_steps(3);
    h.get_by_label("Slot 2").click();
    h.run_steps(3);
    settle(&mut h, "slot 2", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["slot"] == json!(2)
    });
    // a quarter about X: 10 x 30 footprint and 20 high
    click(&mut h, "Turn Solid1 X+90");
    settle(&mut h, "the turn", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["height"]
            .as_f64()
            .is_some_and(|z| (z - 20.0).abs() < 1e-6)
    });
    // and reset
    click(&mut h, "Reset turn of Solid1");
    settle(&mut h, "the reset", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["height"]
            .as_f64()
            .is_some_and(|z| (z - 30.0).abs() < 1e-6)
    });
    // the place typed, then Place: the footprint's middle at (50, 60). (An answer still on its way
    // from the reset would put the body's own place back in the fields.)
    print_side::quiet(&mut h);
    h.state_mut()
        .shell
        .print
        .at
        .insert("Solid1".into(), [50.0, 60.0]);
    click(&mut h, "Place Solid1");
    settle(&mut h, "the place", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["footprint"]["min"]
            == json!([45.0, 50.0])
    });
    // the colour of slot 2: Green
    reach(&mut h, Role::ComboBox, "Colour of slot 2").click();
    h.run_steps(3);
    h.get_all_by_label("Green").last().unwrap().click();
    h.run_steps(3);
    settle(&mut h, "green", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["colour"] == json!("#2A9D3F")
    });
    // the role: Support
    reach(&mut h, Role::ComboBox, "Role of Solid1").click();
    h.run_steps(3);
    h.get_all_by_label("Support").last().unwrap().click();
    h.run_steps(3);
    settle(&mut h, "support", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["role"] == json!("support")
    });
    // Check: ready, in words in the window
    click(&mut h, "Check");
    settle(&mut h, "the check", |a| a.shell.print.check.is_some());
    h.run_steps(3);
    h.get_by_label("Ready: nothing to warn about");
    // who the file says wrote it: Bambu Studio by default, with the honest note; Norse ParaCAD
    // chosen with the mouse is kept in the part
    assert_eq!(
        h.state().shell.print.state.as_ref().unwrap()["writer"],
        json!("bambu_studio")
    );
    h.get_by_label(sf_gui::printui::writer_note("bambu_studio"));
    reach(&mut h, Role::ComboBox, "File written as").click();
    h.run_steps(3);
    h.get_all_by_label("Norse ParaCAD").last().unwrap().click();
    h.run_steps(3);
    settle(&mut h, "norse_paracad", |a| {
        a.shell.print.state.as_ref().unwrap()["writer"] == json!("norse_paracad")
    });
    h.run_steps(3);
    h.get_by_label(sf_gui::printui::writer_note("norse_paracad"));
    assert!(sf_gui::printui::writer_note("norse_paracad").contains("invalid config"));
    assert!(sf_gui::printui::writer_note("bambu_studio").contains("IN the slicer"));
    assert_eq!(
        call(&h, "print.get", json!({}))["result"]["writer"],
        json!("norse_paracad")
    );
    call(&h, "session.undo", json!({}));
    // all of it is in the part: one undo takes the role back
    call(&h, "session.undo", json!({}));
    let g = call(&h, "print.get", json!({}));
    assert_eq!(g["result"]["bodies"][0]["role"], json!("model"));
    assert_eq!(g["result"]["bodies"][0]["slot"], json!(2));
}

#[test]
fn lay_flat_is_grey_until_a_face_is_selected_and_then_puts_that_face_on_the_plate() {
    let (mut h, _) = window();
    show_print(&mut h);
    // grey, with the reason
    let looks = h.state().shell.ribbon_looks("Print");
    assert!(!looks["Lay Flat"].enabled);
    assert!(
        looks["Lay Flat"]
            .why_not
            .as_deref()
            .unwrap()
            .contains("Select a flat face")
    );
    // a click on the front face (y = 0) in the view selects it
    let p = on_screen(&h, [5.0, 0.0, 15.0]);
    press(&mut h, p);
    settle(&mut h, "the face", |a| a.shell.docs[0].face_selected());
    assert!(h.state().shell.ribbon_looks("Print")["Lay Flat"].enabled);
    click(&mut h, "Lay Flat");
    settle(&mut h, "laid flat", |a| {
        a.shell.print.state.as_ref().is_some_and(|s| {
            s["bodies"][0]["height"]
                .as_f64()
                .is_some_and(|z| (z - 20.0).abs() < 1e-6)
        })
    });
    // the front face is down: the box is 10 wide and 30 deep now
    let f = &body(&h)["footprint"];
    let w = f["max"][0].as_f64().unwrap() - f["min"][0].as_f64().unwrap();
    let d = f["max"][1].as_f64().unwrap() - f["min"][1].as_f64().unwrap();
    assert!((w - 10.0).abs() < 1e-6 && (d - 30.0).abs() < 1e-6, "{f}");
}

#[test]
fn export_3mf_writes_the_plate_through_the_file_dialog() {
    let (mut h, project) = window();
    show_print(&mut h);
    // the part is saved in the project folder; the folder used last is another one: the dialog
    // starts by the part
    let saved = call(&h, "document.save", json!({"path": "part.sforge"}));
    assert_eq!(saved["ok"], json!(true), "{saved}");
    settle(&mut h, "the saved path", |a| a.shell.docs[0].path.is_some());
    let elsewhere = project.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    h.state_mut().shell.last_folder = Some(elsewhere.clone());
    click(&mut h, "Export 3MF");
    h.run_steps(8);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportPrint)
    );
    let name_box = || {
        h.query_all_by_role(Role::TextInput)
            .last()
            .expect("a box for the name")
    };
    name_box().click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.query_all_by_role(Role::TextInput)
        .last()
        .unwrap()
        .type_text("plate.3mf");
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, "Save")
        .last()
        .unwrap()
        .click();
    h.run_steps(10);
    let file = project.join("plate.3mf");
    settle(&mut h, "the file", |_| file.exists());
    assert!(!elsewhere.join("plate.3mf").exists());
    // the status line says where it went and as whom
    settle(&mut h, "the status", |a| {
        a.shell.status.starts_with("3MF written to")
    });
    let status = h.state().shell.status.clone();
    assert!(
        status.contains("plate.3mf")
            && status.contains("(as Bambu Studio)")
            && status.ends_with(sf_gui::printui::export_quirk("bambu_studio"))
            && status.contains("IN the slicer"),
        "{status}"
    );
    let back = sf_print::threemf::read(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(back.objects.len(), 1);
    assert_eq!(back.objects[0].name, "Solid1");
    let m = back.placed_mesh(&back.items[0]).unwrap();
    assert!((m.signed_volume() - 6000.0).abs() < 1e-6);
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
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
