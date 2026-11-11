#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The windows of files among files and of macros, driven with pointer events: Record Macro and
//! Play Macro, Document History (state, read-only, revisions, the list of changes), References
//! and Pack and Go. Effects are measured on the documents in the session, against formulas written
//! here, not on what the windows say.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5 * a.abs().max(b.abs()).max(1.0)
}

fn window(name: &str) -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-filesui-{}-{n}-{name}", std::process::id()));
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
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    (h, project)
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

fn raw(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("agent", name, args)
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = raw(h, name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["total_volume"]
        .as_f64()
        .unwrap()
}

fn tab(h: &mut Harness<'static, App>, n: usize) {
    h.state_mut().shell.ribbon_tab = n;
    h.run_steps(3);
}

/// The pointer leaves what it rested on (as a hand does between two buttons), so that the tip
/// of the last control, which comes up after a time that depends on how many frames were drawn
/// while the engine worked, is gone, and the press that follows meets the control and not a tip.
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

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry).last().unwrap().click();
    h.run_steps(3);
}

/// A box made in the part that is open, saved.
fn box_here(h: &Harness<'static, App>, file: &str, a: f64, b: f64, c: f64) {
    call(h, "feature.add_primitive", json!({"a": a, "b": b, "c": c}));
    call(h, "document.save", json!({"path": file}));
}

/// A box made in a part of its own, saved.
fn make_box(h: &Harness<'static, App>, file: &str, a: f64, b: f64, c: f64) {
    call(h, "part.new", json!({}));
    call(h, "feature.add_primitive", json!({"a": a, "b": b, "c": c}));
    call(h, "document.save", json!({"path": file}));
}

// -------------------------------------------------------------------------- macros

fn sketch_plate(h: &Harness<'static, App>) {
    let sk = call(h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    );
    call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5}),
    );
}

#[test]
fn a_macro_is_recorded_named_saved_and_played_in_a_fresh_part_with_one_undo() {
    let (mut h, project) = window("macro");
    tab(&mut h, 0); // File
    // Stop is grey until a recording is on, and Record is grey while one is
    assert!(h.state().shell.why_grey("Stop Recording").is_some());
    press(&mut h, "Record Macro");
    settle(&mut h, "the recording", |a| a.shell.filewins.recording);
    assert!(h.state().shell.why_grey("Record Macro").is_some());
    assert!(h.state().shell.why_grey("Play Macro").is_some());
    sketch_plate(&h);
    assert!(near(volume(&h), 20.0 * 10.0 * 5.0));
    press(&mut h, "Stop Recording");
    settle(&mut h, "the name window", |a| {
        a.shell.filewins.save_macro.is_some()
    });
    h.run_steps(3);
    type_into(&mut h, "Macro name", "plate");
    press(&mut h, "Save the macro");
    let file = project.join("macros/plate.sfmacro");
    settle(&mut h, "the macro file", |_| file.is_file());
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let commands: Vec<_> = saved["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["command"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        commands,
        ["sketch.new", "sketch.add_rectangle", "feature.add_extrude"]
    );

    // a fresh part, and the macro played from the list
    call(&h, "part.new", json!({}));
    settle(&mut h, "the new part", |a| {
        a.shell.docs.iter().any(|d| d.id.as_deref() == Some("doc2"))
    });
    press(&mut h, "Play Macro");
    settle(&mut h, "the list", |a| {
        a.shell
            .filewins
            .macros
            .as_ref()
            .is_some_and(|m| !m.list.is_empty())
    });
    h.run_steps(3);
    h.get_by_label("Macro plate").click();
    settle(&mut h, "the steps", |a| {
        a.shell
            .filewins
            .macros
            .as_ref()
            .is_some_and(|m| m.detail.is_some())
    });
    h.run_steps(3);
    let before = call(&h, "session.history", json!({}))["undo"]
        .as_array()
        .unwrap()
        .len();
    press(&mut h, "Play the macro");
    settle(&mut h, "the plate", |a| {
        a.shell.status.contains("Played 3 step")
    });
    assert!(near(volume(&h), 1000.0), "20 x 10 x 5");
    let after = call(&h, "session.history", json!({}))["undo"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        after.len(),
        before + 1,
        "the whole macro is one undo step: {after:?}"
    );
    call(&h, "session.undo", json!({}));
    assert!(near(volume(&h), 0.0));

    // the depth is asked for: marked in the window, a new value typed, played in another part
    press(&mut h, "Ask for distance in step 3");
    settle(&mut h, "the variable", |a| {
        a.shell
            .filewins
            .macros
            .as_ref()
            .and_then(|m| m.detail.as_ref())
            .is_some_and(|d| d["variables"].as_array().is_some_and(|v| !v.is_empty()))
    });
    h.run_steps(3);
    type_into(&mut h, "Value of distance", "8");
    call(&h, "part.new", json!({}));
    h.run_steps(3);
    press(&mut h, "Play the macro");
    settle(&mut h, "the second plate", |a| {
        a.shell.status.contains("Played 3 step")
    });
    assert!(
        near(volume(&h), 20.0 * 10.0 * 8.0),
        "the depth that was typed"
    );
    let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        on_disk["variables"][0]["default"], 5,
        "the recorded depth is what is suggested"
    );
}

#[test]
fn a_macro_can_be_renamed_and_deleted_from_the_window_and_a_failing_step_is_named() {
    let (mut h, project) = window("macro-manage");
    call(
        &h,
        "macro.save",
        json!({"name": "odd", "steps": [
            {"command": "sketch.new", "args": {"plane": "XY"}},
            {"command": "feature.update", "args": {"feature": 99, "set": {"distance": 1}}},
        ]}),
    );
    tab(&mut h, 0);
    press(&mut h, "Macros");
    settle(&mut h, "the list", |a| {
        a.shell
            .filewins
            .macros
            .as_ref()
            .is_some_and(|m| !m.list.is_empty())
    });
    h.run_steps(3);
    h.get_by_label("Macro odd").click();
    settle(&mut h, "the steps", |a| {
        a.shell
            .filewins
            .macros
            .as_ref()
            .is_some_and(|m| m.detail.is_some())
    });
    h.run_steps(3);
    press(&mut h, "Play the macro");
    settle(&mut h, "the failure", |a| {
        a.shell.status.contains("Step 2 of 2")
    });
    assert!(
        h.state().shell.status.contains("`feature.update`"),
        "{}",
        h.state().shell.status
    );
    type_into(&mut h, "New macro name", "even");
    press(&mut h, "Rename the macro");
    settle(&mut h, "the new name", |_| {
        project.join("macros/even.sfmacro").is_file()
    });
    assert!(!project.join("macros/odd.sfmacro").exists());
    // the file is renamed on the engine thread before the window has taken the answer; a press on
    // Delete before that is aimed at the old name (or at a selection the list reload then drops),
    // so wait until the window shows the new name as the selected one
    settle(&mut h, "the window to take the rename", |a| {
        a.shell.filewins.macros.as_ref().is_some_and(|m| {
            m.selected.as_deref() == Some("even")
                && m.detail.is_some()
                && m.list.iter().any(|x| x["name"] == "even")
                && !m.list.iter().any(|x| x["name"] == "odd")
        })
    });
    h.run_steps(3);
    // two presses: the first only asks
    // (the pointer leaves the tip of Rename before it goes to the next button, as a hand does)
    h.hover_at(egui::pos2(5.0, 5.0));
    h.run_steps(4);
    press(&mut h, "Delete the macro");
    assert!(
        h.state()
            .shell
            .filewins
            .macros
            .as_ref()
            .unwrap()
            .confirm_delete,
        "the first press asks"
    );
    assert!(
        project.join("macros/even.sfmacro").is_file(),
        "one press does not delete"
    );
    press(&mut h, "Delete the macro");
    settle(&mut h, "the delete", |_| {
        !project.join("macros/even.sfmacro").exists()
    });
}

// --------------------------------------------------------------- document history

#[test]
fn state_read_only_revisions_and_the_list_of_changes_are_in_one_window() {
    let (mut h, project) = window("history");
    box_here(&h, "gear", 10.0, 10.0, 10.0);
    settle(&mut h, "the saved part", |a| a.shell.docs[0].path.is_some());
    tab(&mut h, 0); // File
    press(&mut h, "Document History");
    settle(&mut h, "the history", |a| {
        a.shell
            .filewins
            .history
            .as_ref()
            .is_some_and(|w| !w.entries.is_empty())
    });
    h.run_steps(3);

    // who is written in the log
    type_into(&mut h, "Name in the log", "Ragnhild");
    press(&mut h, "Set the name in the log");
    h.run_steps(5);

    // the state, from the list
    choose(&mut h, "Lifecycle state", "In review");
    settle(&mut h, "the state", |a| {
        a.shell.docs[0].state == "In review"
    });
    assert_eq!(call(&h, "document.info", json!({}))["state"], "In review");
    assert!(h.state().shell.docs[0].label().contains("In review"));

    // a revision with a note, then a change, then back
    type_into(&mut h, "Revision note", "first cut");
    press(&mut h, "Save as revision");
    let rev = project.join("gear.revisions/r0001.sforge");
    settle(&mut h, "the revision file", |_| rev.is_file());
    settle(&mut h, "the revision in the list", |a| {
        a.shell
            .filewins
            .history
            .as_ref()
            .is_some_and(|w| w.revisions.len() == 1)
    });
    assert_eq!(
        h.state().shell.filewins.history.as_ref().unwrap().revisions[0]["note"],
        "first cut"
    );
    call(
        &h,
        "feature.update",
        json!({"feature": 1, "set": {"c": 30}}),
    );
    assert!(near(volume(&h), 10.0 * 10.0 * 30.0));
    h.run_steps(3);
    press(&mut h, "Restore revision 1");
    let t = Instant::now();
    while !near(volume(&h), 1000.0) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "waited for the restore"
        );
        h.step();
    }
    // one undo brings the latest work back
    call(&h, "session.undo", json!({}));
    assert!(near(volume(&h), 3000.0));
    call(&h, "session.redo", json!({}));

    // the list of changes: who, which command
    h.run_steps(5);
    let log = call(&h, "document.history", json!({}));
    let entries = log["entries"].as_array().unwrap();
    let who_cmd: Vec<_> = entries
        .iter()
        .map(|e| {
            (
                e["u"].as_str().unwrap().to_owned(),
                e["c"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert!(
        who_cmd.contains(&("Ragnhild".to_owned(), "feature.update".to_owned())),
        "{who_cmd:?}"
    );
    assert!(
        who_cmd.contains(&(
            "Ragnhild".to_owned(),
            "document.revision_restore".to_owned()
        )),
        "{who_cmd:?}"
    );
    assert!(who_cmd.iter().any(|(_, c)| c == "document.set_state"));
    h.get_all_by_label_contains("document.revision_restore")
        .next()
        .expect("the log is shown in the window");

    // a revision opened is a read-only document of its own
    press(&mut h, "Open revision 1");
    settle(&mut h, "the opened revision", |a| {
        a.shell.docs.len() == 2 && a.shell.docs.iter().any(|d| d.read_only)
    });
    let opened = h
        .state()
        .shell
        .docs
        .iter()
        .find(|d| d.read_only)
        .and_then(|d| d.id.clone())
        .unwrap();
    let refused = raw(
        &h,
        "feature.update",
        json!({"doc": opened, "feature": 1, "set": {"c": 5}}),
    );
    assert_eq!(refused["error"]["code"], "read_only", "{refused}");
    assert!(near(
        call(&h, "part.measure", json!({"doc": opened}))["total_volume"]
            .as_f64()
            .unwrap(),
        1000.0
    ));
    call(&h, "document.activate", json!({"doc": "doc1"}));
    h.run_steps(3);

    // read-only from the window: edits are refused with a plain message, the file keeps the flag
    call(&h, "document.save", json!({"doc": "doc1"}));
    settle(&mut h, "clean", |a| !a.shell.docs[0].modified);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Read-only")
        .click();
    settle(&mut h, "read-only", |a| a.shell.docs[0].read_only);
    let t = Instant::now();
    loop {
        let on_disk = sf_io::sforge::read(&project.join("gear.sforge"), None).unwrap();
        if on_disk.is_read_only() {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "the flag was not written to the file"
        );
        h.step();
    }
    let refused = raw(
        &h,
        "feature.update",
        json!({"doc": "doc1", "feature": 1, "set": {"c": 5}}),
    );
    assert_eq!(refused["error"]["code"], "read_only");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("read-only")
    );
    assert!(
        h.state().shell.docs[0].label().contains("(read-only)"),
        "{}",
        h.state().shell.docs[0].label()
    );
    assert!(near(volume(&h), 1000.0), "nothing changed");
    // turned off again, the part can be edited
    settle(&mut h, "the window knows", |a| {
        a.shell
            .filewins
            .history
            .as_ref()
            .is_some_and(|w| w.read_only)
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Read-only")
        .click();
    settle(&mut h, "editable", |a| !a.shell.docs[0].read_only);
    call(
        &h,
        "feature.update",
        json!({"feature": 1, "set": {"c": 20}}),
    );
}

#[test]
fn save_a_copy_works_on_a_read_only_document_and_leaves_the_document_where_it_is() {
    let (mut h, project) = window("copy");
    box_here(&h, "base", 10.0, 10.0, 10.0);
    settle(&mut h, "saved", |a| a.shell.docs[0].path.is_some());
    call(&h, "document.set_read_only", json!({"read_only": true}));
    settle(&mut h, "read-only", |a| a.shell.docs[0].read_only);
    tab(&mut h, 0);
    // Save a Copy asks for a file
    press(&mut h, "Save a Copy");
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::SaveCopy)
    );
    h.state_mut().shell.picking = None;
    let copy = project.join("base-copy.sforge");
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveCopy, copy.clone());
    settle(&mut h, "the copy", |_| copy.is_file());
    let doc = sf_io::sforge::read(&copy, None).unwrap();
    assert!(!doc.is_read_only(), "the copy can be edited");
    assert_eq!(
        h.state().shell.docs[0].path.as_deref(),
        Some(project.join("base.sforge").to_str().unwrap())
    );
    // Save itself is refused with a message that points at Save a Copy (once the flag is in the file)
    call(&h, "document.save", json!({}));
    let r = raw(&h, "document.save", json!({}));
    assert!(r["error"]["hint"].as_str().unwrap().contains("Save a copy"));
}

// -------------------------------------------------------- references and Pack and Go

fn frame(h: &mut Harness<'static, App>) {
    make_box(h, "plate", 20.0, 30.0, 10.0);
    make_box(h, "post", 5.0, 5.0, 40.0);
    call(h, "assembly.new", json!({}));
    call(h, "assembly.place", json!({"path": "plate.sforge"}));
    call(
        h,
        "assembly.place",
        json!({"path": "post.sforge", "position": [50, 0, 0]}),
    );
    call(h, "document.save", json!({"path": "frame"}));
    settle(h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.path.is_some())
    });
}

fn whole(h: &Harness<'static, App>) -> f64 {
    call(h, "assembly.measure", json!({}))["volume"]
        .as_f64()
        .unwrap()
}

#[test]
fn references_are_listed_changed_files_are_read_again_and_a_file_can_be_swapped() {
    let (mut h, project) = window("refs");
    frame(&mut h);
    make_box(&h, "post2", 5.0, 5.0, 100.0);
    let asm = call(&h, "document.list", json!({}))["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "assembly")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(&h, "document.activate", json!({"doc": asm}));
    settle(&mut h, "the assembly in front", |a| {
        a.shell.docs[a.shell.active].kind == Kind::Assembly
    });
    assert!(near(whole(&h), 20.0 * 30.0 * 10.0 + 5.0 * 5.0 * 40.0));

    tab(&mut h, 0);
    press(&mut h, "References");
    settle(&mut h, "the rows", |a| {
        a.shell
            .filewins
            .refs
            .as_ref()
            .is_some_and(|w| w.rows.len() == 2)
    });
    h.run_steps(3);
    assert_eq!(h.get_all_by_label("Up to date").count(), 2);

    // the post is made longer by someone else, in a document of its own
    call(&h, "document.open", json!({"path": "post.sforge"}));
    let other = call(&h, "document.list", json!({}))["active"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &h,
        "feature.update",
        json!({"doc": other, "feature": 1, "set": {"c": 60}}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": other, "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": other}));
    call(&h, "document.activate", json!({"doc": asm}));
    h.run_steps(3);
    press(&mut h, "Update references");
    settle(&mut h, "the update", |a| {
        a.shell
            .filewins
            .refs
            .as_ref()
            .is_some_and(|w| w.note.starts_with("Read again"))
    });
    assert!(
        h.state()
            .shell
            .filewins
            .refs
            .as_ref()
            .unwrap()
            .note
            .contains("post.sforge")
    );
    assert!(
        near(whole(&h), 20.0 * 30.0 * 10.0 + 5.0 * 5.0 * 60.0),
        "the assembly follows the file"
    );
    settle(&mut h, "all up to date", |a| {
        a.shell
            .filewins
            .refs
            .as_ref()
            .is_some_and(|w| w.rows.iter().all(|r| r["changed"] == false))
    });

    // swap the post for the long one: Replace... opens the file dialog; the file picked is swapped in
    press(&mut h, "Replace post.sforge");
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::ReplaceReference)
    );
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::ReplaceReference, project.join("post2.sforge"));
    settle(&mut h, "the swap", |a| {
        a.shell
            .filewins
            .refs
            .as_ref()
            .is_some_and(|w| w.note.starts_with("Swapped"))
    });
    assert!(near(whole(&h), 20.0 * 30.0 * 10.0 + 5.0 * 5.0 * 100.0));
    call(&h, "session.undo", json!({}));
    assert!(
        near(whole(&h), 20.0 * 30.0 * 10.0 + 5.0 * 5.0 * 60.0),
        "one undo step"
    );
}

#[test]
fn pack_and_go_makes_a_folder_that_opens_with_the_same_volume() {
    let (mut h, project) = window("pack");
    frame(&mut h);
    let want = 20.0 * 30.0 * 10.0 + 5.0 * 5.0 * 40.0;
    assert!(near(whole(&h), want));
    tab(&mut h, 0);
    press(&mut h, "Pack and Go");
    settle(&mut h, "the rows", |a| {
        a.shell
            .filewins
            .pack
            .as_ref()
            .is_some_and(|w| w.rows.len() == 2)
    });
    h.run_steps(3);
    let target = project.join("delivery");
    type_into(&mut h, "Pack folder", &target.display().to_string());
    press(&mut h, "Pack the document");
    settle(&mut h, "the packing", |a| {
        a.shell
            .filewins
            .pack
            .as_ref()
            .is_some_and(|w| w.packed.is_some())
    });
    assert!(
        h.state()
            .shell
            .filewins
            .pack
            .as_ref()
            .unwrap()
            .note
            .starts_with("Packed 3 file")
    );
    for f in ["frame.sforge", "plate.sforge", "post.sforge"] {
        assert!(target.join(f).is_file(), "{f}");
    }
    // opened from there: the same parts list and volume
    call(
        &h,
        "document.open",
        json!({"path": target.join("frame.sforge").display().to_string()}),
    );
    let bom = call(&h, "assembly.bom", json!({}));
    assert_eq!(bom["rows"].as_array().unwrap().len(), 2);
    assert!(near(whole(&h), want));
    // and it does not lean on the originals: they point inside the packed folder
    let refs = call(&h, "document.references", json!({}));
    for r in refs["references"].as_array().unwrap() {
        assert!(
            Path::new(r["resolved"].as_str().unwrap()).starts_with(&target),
            "{r}"
        );
    }
    // a second pack into the same folder is refused until it is allowed
    press(&mut h, "Pack the document");
    settle(&mut h, "the refusal", |a| {
        a.shell
            .filewins
            .pack
            .as_ref()
            .is_some_and(|w| w.note.contains("already has files"))
    });
    assert!(
        h.state()
            .shell
            .filewins
            .pack
            .as_ref()
            .unwrap()
            .packed
            .is_none()
    );
}

#[test]
fn the_home_page_and_the_tab_say_where_a_document_is_in_its_life() {
    let (mut h, project) = window("home");
    box_here(&h, "lever", 10.0, 10.0, 10.0);
    settle(&mut h, "saved", |a| a.shell.docs[0].path.is_some());
    let path = project.join("lever.sforge").display().to_string();
    h.state_mut().shell.recent = vec![path.clone()];
    // an ordinary draft says nothing
    h.state_mut().shell.home = true;
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Open lever.sforge");
    call(&h, "document.set_state", json!({"state": "Released"}));
    call(&h, "document.set_read_only", json!({"read_only": true}));
    settle(&mut h, "the state", |a| {
        a.shell.docs[0].state == "Released" && a.shell.docs[0].read_only
    });
    h.run_steps(4);
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        "Open lever.sforge (Released, read-only)",
    );
    // the tab of the document says it too
    h.state_mut().shell.home = false;
    h.run_steps(4);
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        "lever.sforge - Released (read-only) (unsaved)",
    );
}
