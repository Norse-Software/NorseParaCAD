#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Project window, driven with pointer events: make a project, name library folders, open a
//! part from the library, set the default material, close, open again from the recent list, and
//! the pick-up of the project when a document inside its folder is opened. The effects are read
//! from the project file on the disk, which is written out by hand here.

use std::path::{Path, PathBuf};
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
/// The place of the recent list is one for the process, so the scenarios take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn window(name: &str) -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("sf-projectui-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    // the recent list of a test is kept in the test's folder, not in a person's settings
    sf_io::project::set_default_recent_store(Some(root.join("recent-projects.json")));
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(root.clone()),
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
    call(&h, "document.save", json!({"path": "template"}));
    (h, root)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}; the status line says {:?}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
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

fn pointer_away(h: &mut Harness<'static, App>) {
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    pointer_away(h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    pointer_away(h);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

/// A part on the disk: a copy of the file the session saved at the start (a document made by
/// hand lacks keys the window's view of a part reads).
fn part_file(root: &Path, path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::copy(root.join("template.sforge"), path).unwrap();
}

fn file_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Wait until the project the session has open is `open` (and, when named, has this name).
fn project_is(h: &mut Harness<'static, App>, open: bool, name: &str) {
    settle(h, "the project", |a| {
        let r = a
            .shell
            .live
            .as_ref()
            .unwrap()
            .host
            .call_as("agent", "project.info", json!({}));
        r["result"]["open"] == json!(open) && (!open || r["result"]["name"] == name)
    });
    h.run_steps(5);
}

#[test]
fn the_project_window_makes_edits_closes_and_reopens_a_project() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut h, root) = window("flow");
    let proj = root.join("bike");
    let file = proj.join("Bike.npcproject");
    // a part in the library folder-to-be, made and saved by the session
    part_file(&root, &proj.join("lib/wheel.sforge"));
    h.state_mut().shell.ribbon_tab = 0; // File
    h.run_steps(3);
    press(&mut h, "Project");
    // nothing is open: make a project
    type_into(&mut h, "Project name", "Bike");
    type_into(&mut h, "Project folder", proj.to_str().unwrap());
    press(&mut h, "Make the project");
    project_is(&mut h, true, "Bike");
    assert_eq!(
        file_json(&file),
        json!({"format": "npcproject", "version": 1, "name": "Bike",
               "libraries": [], "catalogues": [], "templates": []})
    );
    // name the library folder; the part in it shows with an Open button
    type_into(&mut h, "New library folder", "lib");
    press(&mut h, "Add the library folder");
    settle(&mut h, "the library in the file", |_| {
        file_json(&file)["libraries"] == json!(["lib"])
    });
    h.run_steps(5);
    press(&mut h, "Open part wheel.sforge");
    settle(&mut h, "the library part opened", |a| {
        a.shell.docs.iter().any(|d| {
            d.path
                .as_deref()
                .is_some_and(|p| p.ends_with("lib/wheel.sforge"))
        })
    });
    // a catalogue folder and the default material
    type_into(&mut h, "New catalogue folder", "../shared-catalogues");
    press(&mut h, "Add the catalogue folder");
    type_into(&mut h, "Default material", "Brass");
    press(&mut h, "Set the default material");
    settle(&mut h, "the material in the file", |_| {
        file_json(&file)["default_material"] == json!("Brass")
    });
    assert_eq!(
        file_json(&file)["catalogues"],
        json!(["../shared-catalogues"])
    );
    // the library folder goes out again
    press(&mut h, "Remove lib");
    settle(&mut h, "the library removed", |_| {
        file_json(&file)["libraries"] == json!([])
    });
    // close, then open it again from the list of recent projects
    press(&mut h, "Close the project");
    project_is(&mut h, false, "");
    h.run_steps(5);
    press(&mut h, "Open project Bike");
    project_is(&mut h, true, "Bike");
    let recent = file_json(&root.join("recent-projects.json"));
    assert_eq!(recent, json!([file.display().to_string()]));
}

#[test]
fn opening_a_file_inside_a_project_folder_brings_the_project_along() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut h, root) = window("pickup");
    let proj = root.join("cnc");
    let mut p = sf_io::project::ProjectFile::new("Mill");
    p.libraries = vec!["parts".into()];
    std::fs::create_dir_all(proj.join("parts")).unwrap();
    p.write(&proj.join("Mill.npcproject")).unwrap();
    part_file(&root, &proj.join("parts/clamp.sforge"));
    project_is(&mut h, false, "");
    // the same click as one on a recent file of Home: open it by its path
    let path = proj.join("parts/clamp.sforge").display().to_string();
    h.state_mut().shell.open_path(&path);
    project_is(&mut h, true, "Mill");
    let info = call(&h, "project.info", json!({}));
    assert_eq!(info["libraries"][0]["files"], json!(["clamp.sforge"]));
    // and the window, opened now, shows it
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(3);
    press(&mut h, "Project");
    h.run_steps(5);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close the project");
}
