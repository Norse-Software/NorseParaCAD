#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Bed part of the Print (preview) window (F20) done with the mouse and the keyboard: choose a
//! profile from the drop-down and the plate numbers and the bed in the 3D model's state follow;
//! type a custom size and a name, press Save as..., and it is in the list, in the settings file
//! on disk and still there when the file is read again by a new session; the last-used list is
//! newest first; Delete takes a saved bed away; a starter cannot be deleted. The settings file is
//! a scratch file for this process (the commands use `sf_print::bed::set_file`).
//!
//! One test in this file: the file is chosen for the whole process.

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

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn window(project: std::path::PathBuf) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = true;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 2200.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.get_by_label("Print").click();
    h.run_steps(3);
    reach(&mut h, Role::Button, "Print Setup").click();
    h.run_steps(3);
    settle(&mut h, "the recipe and the bed list", |a| {
        a.shell.print.state.is_some() && a.shell.print.bed.list.is_some()
    });
    h.run_steps(3);
    h
}

fn plate(h: &Harness<'static, App>) -> Value {
    h.state().shell.print.state.as_ref().unwrap()["plate"].clone()
}

fn doc_plate(h: &Harness<'static, App>) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", "print.get", json!({}))["result"]["plate"]
        .clone()
}

fn names(list: &Value, key: &str) -> Vec<String> {
    list[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect()
}

/// Open the drop-down and choose an entry.
fn choose(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Role::ComboBox, "Bed profile").click();
    h.run_steps(3);
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// Type a number into a drag box: click it, select all, type, Enter.
fn type_number(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.run_steps(8);
    reach(h, Role::SpinButton, label).click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::SpinButton, label)
        .type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn list(h: &Harness<'static, App>) -> Value {
    h.state().shell.print.bed.list.clone().unwrap()
}

#[test]
fn a_bed_is_chosen_typed_saved_listed_remembered_and_deleted_with_the_mouse_and_keys() {
    let dir = std::env::temp_dir().join(format!("sf-print-bed-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("print-beds.json");
    sf_print::bed::set_file(Some(file.clone()));
    let mut h = window(dir.clone());
    // the default bed is the first starter, 256 x 256 x 256
    assert_eq!(plate(&h)["width"], json!(256.0));
    assert_eq!(
        h.state().shell.print.bed.current(&plate(&h)),
        "Bambu Lab A1"
    );
    assert!(names(&list(&h), "starters").contains(&"Bambu Lab A2L".to_owned()));
    // choose a profile: the plate numbers (in the window and in the document) follow
    choose(&mut h, "Bambu Lab A1 mini");
    settle(&mut h, "the plate", |a| {
        a.shell.print.state.as_ref().unwrap()["plate"]["width"] == json!(180.0)
    });
    assert_eq!(doc_plate(&h)["height"], json!(180.0));
    assert_eq!(h.state().shell.print.plate, [180.0, 180.0, 180.0]);
    // the bed in the view is made again from it
    settle(&mut h, "the bed", |a| {
        a.shell.docs[0]
            .plate
            .view
            .as_ref()
            .and_then(|v| v.bed.as_ref())
            .is_some_and(|b| b.width == 180.0)
    });
    // Show bed: off takes the bed out of the picture, on brings it back
    assert!(h.state().shell.docs[0].bed_shown());
    reach(&mut h, Role::CheckBox, "Show bed").click();
    h.run_steps(4);
    assert!(!h.state().shell.docs[0].bed_shown());
    assert!(
        h.state().shell.docs[0].on_plate(),
        "the bodies are still on the plate"
    );
    reach(&mut h, Role::CheckBox, "Show bed").click();
    h.run_steps(4);
    assert!(h.state().shell.docs[0].bed_shown());
    // the last-used list has it first
    settle(&mut h, "the list", |a| {
        names(a.shell.print.bed.list.as_ref().unwrap(), "last_used").first()
            == Some(&"Bambu Lab A1 mini".to_owned())
    });
    // a second choice goes in front of the first
    choose(&mut h, "Prusa MK4");
    settle(&mut h, "the list", |a| {
        names(a.shell.print.bed.list.as_ref().unwrap(), "last_used")
            == ["Prusa MK4", "Bambu Lab A1 mini"]
    });
    assert_eq!(plate(&h)["depth"], json!(210.0));
    // custom numbers: typed, shape and front chosen, a name typed, Save as...
    type_number(&mut h, "Plate width", "300");
    type_number(&mut h, "Plate depth", "280");
    type_number(&mut h, "Plate height", "350");
    reach(&mut h, Role::ComboBox, "Bed shape").click();
    h.run_steps(3);
    h.get_by_label("Round").click();
    h.run_steps(3);
    reach(&mut h, Role::ComboBox, "Bed front edge").click();
    h.run_steps(3);
    h.get_by_label("East (x = width)").click();
    h.run_steps(3);
    // Save as... is grey until there is a name
    assert!(
        h.get_by_role_and_label(Role::Button, "Save bed as")
            .accesskit_node()
            .is_disabled()
    );
    reach(&mut h, Role::TextInput, "Bed name").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Bed name")
        .type_text("Garage");
    h.run_steps(3);
    reach(&mut h, Role::Button, "Save bed as").click();
    h.run_steps(3);
    settle(&mut h, "the saved bed", |a| {
        names(a.shell.print.bed.list.as_ref().unwrap(), "saved") == ["Garage"]
    });
    let saved = list(&h)["saved"][0].clone();
    assert_eq!(saved["width"], json!(300.0));
    assert_eq!(saved["depth"], json!(280.0));
    assert_eq!(saved["height"], json!(350.0));
    assert_eq!(saved["shape"], json!("round"));
    assert_eq!(saved["front"], json!("east"));
    // it is used for the plate now, first in the last-used list, and the field is empty again
    settle(&mut h, "the plate after save", |a| {
        a.shell.print.state.as_ref().unwrap()["plate"]["front"] == json!("east")
    });
    assert_eq!(doc_plate(&h)["shape"], json!("round"));
    settle(&mut h, "the list", |a| {
        names(a.shell.print.bed.list.as_ref().unwrap(), "last_used").first()
            == Some(&"Garage".to_owned())
    });
    assert_eq!(h.state().shell.print.bed.name, "");
    // the file on disk has it, and a new session (the file read again) lists it
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("Garage"), "{text}");
    let again = sf_print::bed::Beds::load(&file).unwrap();
    assert_eq!(again.saved.len(), 1);
    assert_eq!(again.saved[0].name, "Garage");
    assert_eq!(again.saved[0].width, 300.0);
    assert_eq!(again.last_used[0].name, "Garage");
    assert_eq!(again.last_used.len(), 3);
    drop(h);
    let mut h = window(dir.clone());
    assert_eq!(names(&list(&h), "saved"), ["Garage"]);
    assert_eq!(names(&list(&h), "last_used")[0], "Garage");
    // choose a starter again from the last-used part of the drop-down
    choose(&mut h, "Recent: Prusa MK4");
    settle(&mut h, "the plate of the MK4", |a| {
        a.shell.print.state.as_ref().unwrap()["plate"]["width"] == json!(250.0)
    });
    assert!(
        h.get_by_role_and_label(Role::Button, "Delete bed")
            .accesskit_node()
            .is_disabled(),
        "a starter cannot be deleted"
    );
    choose(&mut h, "Garage");
    settle(&mut h, "the saved plate", |a| {
        a.shell.print.state.as_ref().unwrap()["plate"]["width"] == json!(300.0)
    });
    assert_eq!(h.state().shell.print.bed.current(&plate(&h)), "Garage");
    // Delete: gone from the list and from the file; the document keeps its numbers
    reach(&mut h, Role::Button, "Delete bed").click();
    h.run_steps(3);
    settle(&mut h, "the deletion", |a| {
        names(a.shell.print.bed.list.as_ref().unwrap(), "saved").is_empty()
    });
    assert!(sf_print::bed::Beds::load(&file).unwrap().saved.is_empty());
    assert_eq!(doc_plate(&h)["width"], json!(300.0));
    sf_print::bed::set_file(None);
}
