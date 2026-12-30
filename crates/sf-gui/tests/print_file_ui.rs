#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Print File window (File tab) with the mouse: the choice is read from the document, set
//! with OK and left alone by Cancel; a save then writes the file beside the part, and an
//! autosave does not.

use std::path::PathBuf;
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
use sf_io::printfile::PrintFile;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(5);
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{r}");
    r["result"].clone()
}

fn press(h: &mut Harness<'static, App>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(3);
}

fn open_window(h: &mut Harness<'static, App>) {
    let tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "File")
        .unwrap();
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    press(h, Role::Button, "Print File");
    settle(h, "the choice", |a| a.shell.printfile.stored.is_some());
}

#[test]
fn the_choice_is_made_in_the_window_and_a_save_but_not_an_autosave_writes_the_file() {
    let dir: PathBuf = std::env::temp_dir().join(format!("sf-printfile-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("project");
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
    shell.autosave_start(dir.join("autosave"), None);
    shell.autosave.every = Duration::from_secs(3600);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let state = dir.join("state");
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .run(move |s, _| {
            s.ext::<sf_io::printfile::NotesAt>().0 = Some(state);
        });
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());

    // Cancel leaves the document as it was
    open_window(&mut h);
    assert_eq!(h.state().shell.printfile.stored, Some(PrintFile::Off));
    press(&mut h, Role::RadioButton, "3MF");
    press(&mut h, Role::Button, "Cancel");
    assert_eq!(
        call(&h, "document.get_print_file", json!({}))["format"],
        "off"
    );

    // OK sets it
    open_window(&mut h);
    press(&mut h, Role::RadioButton, "STL");
    press(&mut h, Role::Button, "OK");
    assert!(!h.state().shell.printfile.open);
    let t = Instant::now();
    while call(&h, "document.get_print_file", json!({}))["format"] != "stl" {
        assert!(t.elapsed() < Duration::from_secs(30));
        h.step();
    }
    call(&h, "document.save", json!({"path": "block"}));
    let stl = project.join("block.stl");
    assert!(stl.is_file());

    // an autosave writes its own copy and no print file
    std::fs::remove_file(&stl).unwrap();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 1, "b": 1, "c": 1, "origin": [50, 0, 0]}),
    );
    let before = h.state().shell.autosave.writes;
    h.run_steps(5);
    h.state_mut().shell.autosave_now();
    settle(&mut h, "the autosave", |a| a.shell.autosave.writes > before);
    assert!(!stl.exists());
    let copies = std::fs::read_dir(h.state().shell.autosave.folder().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x == "stl" || x == "3mf" || x == "step")
        })
        .count();
    assert_eq!(copies, 0);
    h.state_mut().shell.autosave_finish();

    // a file of someone else's: the window says so, and only its tick lets a save replace it
    std::fs::write(&stl, b"from a supplier").unwrap();
    let saved_as_it_was = |h: &Harness<'static, App>| {
        call(h, "document.save", json!({}));
        std::fs::read(&stl).unwrap() == b"from a supplier"
    };
    assert!(saved_as_it_was(&h));
    open_window(&mut h);
    press(&mut h, Role::Button, "OK");
    assert!(saved_as_it_was(&h), "OK without the tick replaces nothing");
    open_window(&mut h);
    press(&mut h, Role::CheckBox, "Replace block.stl");
    press(&mut h, Role::Button, "OK");
    assert!(h.state().shell.status.contains("replaced at the next save"));
    assert!(!saved_as_it_was(&h), "replaced");
    // the tick was for that file as it was, not for whatever comes later
    std::fs::write(&stl, b"from a supplier").unwrap();
    assert!(saved_as_it_was(&h));
}
