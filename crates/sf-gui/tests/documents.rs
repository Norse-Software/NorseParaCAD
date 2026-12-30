#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Documents: making them, having several open as tabs, saving, opening, closing with and without
//! changes, bringing files in and out, the start page, and the rules of a file waiting for the
//! person. A window with a session, no GPU; what is claimed about files is checked on the files.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-docs-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A window the way the program starts: a session, one empty part. The session may write anywhere.
fn window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // (not `run`: the session's first answers wake the window while the engine thread makes them)
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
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

fn titles(h: &Harness<'static, App>) -> Vec<String> {
    h.state()
        .shell
        .docs
        .iter()
        .filter(|d| d.id.is_some())
        .map(|d| d.title.clone())
        .collect()
}

fn active_in_session(h: &Harness<'static, App>) -> String {
    call(h, "document.list", json!({}))["result"]["active"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_new_document_of_each_kind_gets_a_tab_and_is_shown() {
    let mut h = window();
    assert_eq!(titles(&h), ["Part1"]);
    for (kind, tab) in [
        ("New assembly", "Assembly1"),
        ("New drawing", "Drawing1"),
        ("New cutting sheet", "Cutting1"),
        ("New part", "Part2"),
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "New")
            .click();
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::Button, kind)
            .click();
        h.run_steps(3);
        let want = tab.to_owned();
        settle(&mut h, tab, |a| {
            a.shell.docs.iter().any(|d| d.title == want)
        });
        h.run_steps(3);
        let shell = &h.state().shell;
        assert_eq!(
            shell.docs[shell.active].title, tab,
            "the new one is the one shown"
        );
        assert!(
            h.query_by_label("New cutting sheet").is_none(),
            "the window closes when a kind is chosen"
        );
    }
    assert_eq!(
        titles(&h),
        ["Part1", "Assembly1", "Drawing1", "Cutting1", "Part2"]
    );
    assert_eq!(h.state().shell.docs[1].kind, Kind::Assembly);
    // the assembly's ribbon has the assembly's own tab
    let dk: Vec<Option<DocKind>> = h
        .state()
        .shell
        .docs
        .iter()
        .map(|d| d.session_kind)
        .collect();
    assert_eq!(dk[0], Some(DocKind::Part));
    assert_eq!(dk[2], Some(DocKind::Drawing));
}

#[test]
fn clicking_a_tab_shows_that_document_and_makes_it_the_sessions_active_one() {
    let mut h = window();
    h.state_mut().shell.run_command("New");
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New assembly")
        .click();
    settle(&mut h, "the assembly", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    h.run_steps(4);
    h.get_by_label("Part1").click();
    h.run_steps(4);
    assert_eq!(h.state().shell.active, 0);
    let first = h.state().shell.docs[0].id.clone().unwrap();
    settle(&mut h, "the session's active document", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .host
            .call_as("t", "document.list", json!({}))["result"]["active"]
            == json!(first)
    });
    // a command with no document named works on the shown one
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box in the first", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    assert!(h.state().shell.docs[1].bodies.is_empty());
}

#[test]
fn a_document_with_changes_says_so_and_closing_it_asks_first() {
    let mut h = window();
    assert!(h.query_by_label("Part1 (unsaved)").is_none());
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the change", |a| a.shell.docs[0].modified);
    h.run_steps(4);
    h.get_by_label("Part1 (unsaved)");
    // closing asks; cancel keeps it
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close Part1 (unsaved)")
        .click();
    settle(&mut h, "the question", |a| a.shell.confirm_close.is_some());
    h.run_steps(4);
    h.get_by_label("Part1 has changes that are not saved.");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(4);
    assert_eq!(titles(&h), ["Part1"]);
    // discarding closes it, and with nothing open the window shows the start page
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close Part1 (unsaved)")
        .click();
    settle(&mut h, "the question", |a| a.shell.confirm_close.is_some());
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Discard")
        .click();
    settle(&mut h, "the close", |a| titles_of(a).is_empty());
    h.run_steps(4);
    assert!(
        h.state().shell.home,
        "the start page is shown when nothing is open"
    );
}

fn titles_of(a: &App) -> Vec<String> {
    a.shell
        .docs
        .iter()
        .filter(|d| d.id.is_some())
        .map(|d| d.title.clone())
        .collect()
}

#[test]
fn a_document_without_changes_closes_at_once() {
    let mut h = window();
    h.state_mut().shell.run_command("New");
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New part")
        .click();
    settle(&mut h, "the second part", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close Part2")
        .click();
    settle(&mut h, "the close", |a| titles_of(a) == ["Part1"]);
    assert!(h.state().shell.confirm_close.is_none());
    assert_eq!(
        active_in_session(&h),
        h.state().shell.docs[0].id.clone().unwrap()
    );
}

#[test]
fn save_as_writes_the_file_names_the_tab_and_a_second_save_goes_to_the_same_file() {
    let dir = scratch("save");
    let mut h = window();
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    // Save on a document with no file asks where
    h.state_mut().shell.run_command("Save");
    assert!(h.state().shell.picking.is_some(), "the file dialog is open");
    assert_eq!(
        h.state().shell.picking.as_ref().unwrap().purpose,
        Purpose::SaveAs
    );
    h.run_steps(2);
    // as if the person chose this file in it
    let file = dir.join("block.sforge");
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the save", |a| a.shell.docs[0].path.is_some());
    assert!(file.exists());
    assert_eq!(h.state().shell.docs[0].title, "block.sforge");
    assert!(!h.state().shell.docs[0].modified);
    assert_eq!(
        h.state().shell.recent[0],
        file.display().to_string(),
        "it is the last used"
    );
    assert_eq!(h.state().shell.last_folder.as_deref(), Some(dir.as_path()));
    // a change, then Save: no dialog, the same file, and it is no longer modified
    h.state_mut().shell.run_command("Sphere");
    settle(&mut h, "the change", |a| a.shell.docs[0].modified);
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(30));
    h.state_mut().shell.run_command("Save");
    assert!(
        h.state().shell.picking.is_none(),
        "no question: the document has its file"
    );
    settle(&mut h, "the second save", |a| !a.shell.docs[0].modified);
    assert!(std::fs::metadata(&file).unwrap().modified().unwrap() > before);
}

#[test]
fn saving_over_another_file_asks_and_replace_replaces_it() {
    let dir = scratch("replace");
    let mut h = window();
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    let file = dir.join("taken.sforge");
    std::fs::write(&file, "something else").unwrap();
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the question", |a| a.shell.replace.is_some());
    h.run_steps(4);
    assert!(h.get_all_by_label_contains("is there already").count() >= 1);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "something else",
        "nothing is written before the answer"
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Replace")
        .click();
    settle(&mut h, "the save", |a| a.shell.docs[0].path.is_some());
    assert!(
        std::fs::read(&file).unwrap().starts_with(b"PK"),
        "now a document"
    );
    // and Cancel leaves it as it is
    let other = dir.join("other.sforge");
    std::fs::write(&other, "keep me").unwrap();
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, other.clone());
    settle(&mut h, "the question", |a| a.shell.replace.is_some());
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(4);
    assert!(h.state().shell.replace.is_none());
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "keep me");
}

#[test]
fn a_file_that_is_open_already_is_shown_not_opened_a_second_time() {
    let dir = scratch("open");
    let mut h = window();
    let file = saved_part(&mut h, &dir, "pin.sforge");
    // changes that are not saved stay when the file is asked for again
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the change", |a| a.shell.docs[0].modified);
    call(&h, "part.new", json!({}));
    settle(&mut h, "the second document", |a| titles_of(a).len() == 2);
    settle(&mut h, "it is shown", |a| a.shell.active == 1);
    let first = active_in_session(&h);
    h.state_mut().shell.file_picked(Purpose::Open, file.clone());
    settle(&mut h, "the first is shown", |a| a.shell.active == 0);
    h.run_steps(5);
    assert_eq!(titles(&h).len(), 2, "no second tab for the same file");
    assert_ne!(
        active_in_session(&h),
        first,
        "the session's active one follows"
    );
    assert!(
        h.state().shell.docs[0].modified,
        "its changes are still there"
    );
    // the same file by another spelling of the path is the same file
    let odd = dir.join(".").join("pin.sforge");
    h.state_mut().shell.show_document(1);
    h.run_steps(3);
    h.state_mut().shell.file_picked(Purpose::Open, odd);
    settle(&mut h, "the first is shown again", |a| a.shell.active == 0);
    assert_eq!(titles(&h).len(), 2);
    // the start page offers the file, and a click shows the tab
    h.run_steps(10);
    h.state_mut().shell.home = true;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Open pin.sforge")
        .click();
    h.run_steps(5);
    assert!(!h.state().shell.home, "the document is shown");
    assert_eq!(titles(&h).len(), 2, "and no third tab");
    // the list is kept without the same file twice
    assert!(
        h.state()
            .shell
            .recent
            .iter()
            .filter(|p| p.ends_with("pin.sforge"))
            .count()
            <= 1
    );
}

#[test]
fn a_file_the_program_cannot_open_says_so_and_changes_nothing() {
    let dir = scratch("bad");
    let mut h = window();
    let junk = dir.join("junk.sforge");
    std::fs::write(&junk, "not a document").unwrap();
    h.state_mut().shell.file_picked(Purpose::Open, junk.clone());
    settle(&mut h, "the answer", |a| !a.shell.status.ends_with("..."));
    // said in plain words (not the command's name), as a failure of the document, with the
    // reason after it
    let status = h.state().shell.status.clone();
    let (what, why) = status
        .split_once(": ")
        .unwrap_or_else(|| panic!("not said as a failure: {status}"));
    assert!(what.starts_with("Could not "), "{status}");
    assert!(!why.trim().is_empty(), "no reason: {status}");
    assert!(!status.contains("did not work"), "{status}");
    assert!(!status.contains("document.open"), "{status}");
    assert_eq!(titles(&h), ["Part1"]);
    assert!(
        h.state().shell.recent.is_empty(),
        "a file that did not open is not remembered"
    );
}

#[test]
fn export_step_and_import_go_through_files_that_other_programs_can_read() {
    let dir = scratch("step");
    let mut h = window();
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    let step = dir.join("block.step");
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportStep, step.clone());
    // (the file is there before it is written to the end: the answer says when it is)
    settle(&mut h, "the answer", |a| {
        a.shell.status.starts_with("Wrote")
    });
    assert!(
        std::fs::read_to_string(&step)
            .unwrap()
            .starts_with("ISO-10303-21;")
    );
    // a new part brings it in
    h.state_mut().shell.run_command("New");
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New part")
        .click();
    settle(&mut h, "the second part", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    h.run_steps(4);
    h.state_mut().shell.file_picked(Purpose::Import, step);
    settle(&mut h, "the body", |a| !a.shell.docs[1].bodies.is_empty());
    let r = call(&h, "part.measure", json!({}));
    assert!((r["result"]["bodies"][0]["volume"].as_f64().unwrap() - 24000.0).abs() < 1e-3);
    // a PNG of the view
    let png = dir.join("view.png");
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportPng, png.clone());
    settle(&mut h, "the picture", |_| png.exists());
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn a_file_button_that_does_not_fit_the_document_says_why_and_opens_nothing() {
    let mut h = window();
    for (label, why) in [
        ("Export PDF", "it works on a drawing"),
        ("Export SVG", "it works on a drawing"),
        ("Export DXF", "it works on a drawing or a cutting sheet"),
    ] {
        h.state_mut().shell.run_command(label);
        assert!(h.state().shell.picking.is_none(), "{label}");
        assert_eq!(h.state().shell.status, format!("{label}: {why}"));
    }
    // on a drawing the PDF can be asked for, and Import and STEP cannot
    h.state_mut().shell.run_command("New");
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New drawing")
        .click();
    settle(&mut h, "the drawing", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    h.run_steps(4);
    h.state_mut().shell.run_command("Export PDF");
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::ExportPdf)
    );
    h.state_mut().shell.picking = None;
    h.state_mut().shell.run_command("Export STEP");
    assert!(h.state().shell.picking.is_none());
    assert!(h.state().shell.export.open.is_none());
    assert_eq!(
        h.state().shell.status,
        "Export STEP: it works on a part or an assembly"
    );
}

#[test]
fn the_rules_of_a_file_wait_until_the_person_allows_them() {
    let dir = scratch("rules");
    let mut h = window();
    // a part with a rule, saved, and opened again: it is now a file from somewhere
    assert_eq!(
        call(&h, "rule.add", json!({"name": "Say", "source": "log(1);"}))["ok"],
        json!(true)
    );
    let file = dir.join("with-rule.sforge");
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the save", |a| a.shell.docs[0].path.is_some());
    // (a file that is open is shown, not opened again: close it first)
    call(&h, "document.close", json!({"discard": true}));
    settle(&mut h, "it is closed", |a| titles_of(a).is_empty());
    h.state_mut().shell.file_picked(Purpose::Open, file);
    settle(&mut h, "the question", |a| a.shell.trust.is_some());
    h.run_steps(3);
    h.get_by_label_contains("do not run until you allow them");
    let doc = h.state().shell.trust.clone().unwrap();
    let may = |h: &Harness<'static, App>| {
        call(h, "script.status", json!({"doc": doc}))["result"]["documents"][0]["may_run"]
            .as_bool()
            .unwrap()
    };
    assert!(!may(&h), "they do not run before the person says");
    // Not now leaves them waiting
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Not now")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.trust.is_none() && !may(&h));
    // opened again, and this time allowed
    let again = h.state().shell.recent[0].clone();
    call(&h, "document.close", json!({"discard": true}));
    settle(&mut h, "it is closed", |a| titles_of(a).is_empty());
    h.state_mut().shell.open_path(&again);
    settle(&mut h, "the question", |a| a.shell.trust.is_some());
    h.run_steps(3);
    let doc = h.state().shell.trust.clone().unwrap();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Allow the rules")
        .click();
    settle(&mut h, "the allowing", |a| a.shell.trust.is_none());
    assert!(
        call(&h, "script.status", json!({"doc": doc}))["result"]["documents"][0]["may_run"]
            .as_bool()
            .unwrap()
    );
    // an agent cannot do the same thing with the same command: the opening is shut again at once
    let r = call(&h, "script.allow", json!({"doc": doc}));
    assert_eq!(r["error"]["code"], "needs_the_user");
}

#[test]
fn the_keys_of_the_file_menu_work() {
    let mut h = window();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run_steps(4);
    assert!(h.state().shell.new_open);
    h.state_mut().shell.new_open = false;
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::O);
    h.run_steps(4);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::Open)
    );
    h.state_mut().shell.picking = None;
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    h.run_steps(4);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::SaveAs),
        "no file yet: it asks"
    );
    h.state_mut().shell.picking = None;
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::S,
    );
    h.run_steps(4);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::SaveAs)
    );
}

#[test]
fn the_file_dialog_is_drawn_in_the_window_and_cancel_closes_it_without_a_command() {
    let mut h = window();
    h.state_mut().shell.run_command("Open");
    h.run_steps(4);
    assert!(h.state().shell.picking.is_some());
    // the dialog is part of the window's accessibility tree: its own buttons can be reached
    let seen: Vec<String> = h
        .get_all_by_role(egui::accesskit::Role::Button)
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    // its own buttons have plain names (the rows of the listing keep a small picture of a folder)
    assert!(
        seen.iter().any(|l| l == "Cancel") && seen.iter().all(|l| !l.starts_with("🚫")),
        "{seen:?}"
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(4);
    assert!(h.state().shell.picking.is_none(), "cancel closes it");
    assert_eq!(titles(&h), ["Part1"], "and nothing was opened");
    // a save dialog offers the document's name with the right extension
    h.state_mut().shell.run_command("Save As");
    h.run_steps(4);
    let name = h
        .get_all_by_role(egui::accesskit::Role::TextInput)
        .filter_map(|n| n.value())
        .collect::<Vec<_>>();
    assert!(name.iter().any(|v| v == "Part1.sforge"), "{name:?}");
}

#[test]
fn the_list_of_files_used_last_keeps_ten_newest_first() {
    let mut h = window();
    for n in 0..13 {
        h.state_mut()
            .shell
            .remember_file(&format!("/work/f{n}.sforge"));
    }
    let r = &h.state().shell.recent;
    assert_eq!(r.len(), 10);
    assert_eq!(r[0], "/work/f12.sforge");
    assert_eq!(r[9], "/work/f3.sforge");
    h.state_mut().shell.remember_file("/work/f5.sforge");
    assert_eq!(h.state().shell.recent[0], "/work/f5.sforge");
    assert_eq!(
        h.state().shell.recent.len(),
        10,
        "the same file is not there twice"
    );
}

#[test]
fn open_offers_the_old_programs_files_and_the_dxf_of_a_cutting_sheet_is_the_sheets_command() {
    // what a dialog for each purpose lists
    assert_eq!(
        Purpose::Open.extensions(),
        ["sforge", "pdat", "adat", "cdat", "ddat"]
    );
    assert_eq!(
        Purpose::Import.extensions(),
        ["step", "stp", "iges", "igs", "brep", "stl", "3mf", "obj"]
    );
    assert_eq!(Purpose::SaveAs.extensions(), ["sforge"]);
    assert!(
        Purpose::SaveAs.saves()
            && Purpose::ExportPng.saves()
            && !Purpose::Open.saves()
            && !Purpose::Import.saves()
    );
    // on a cutting sheet the DXF is the toolpath's; on a drawing it is the sheet's
    let dir = scratch("dxf");
    let mut h = window();
    h.state_mut().shell.run_command("New");
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New cutting sheet")
        .click();
    settle(&mut h, "the sheet", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportDxf, dir.join("cut.dxf"));
    assert_eq!(
        h.state().shell.file_cmd.as_ref().unwrap().0,
        "cam.export_dxf"
    );
    h.state_mut().shell.run_command("New");
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New drawing")
        .click();
    settle(&mut h, "the drawing", |a| {
        a.shell.docs.len() == 3 && a.shell.docs[2].id.is_some()
    });
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportDxf, dir.join("sheet.dxf"));
    assert_eq!(
        h.state().shell.file_cmd.as_ref().unwrap().0,
        "drawing.export_dxf"
    );
}

/// A saved part to open: its file, with the window showing no document of it.
fn saved_part(h: &mut Harness<'static, App>, dir: &std::path::Path, name: &str) -> PathBuf {
    h.state_mut().shell.run_command("Cylinder");
    settle(h, "the cylinder", |a| a.shell.docs[0].modified);
    let file = dir.join(name);
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(h, "the save", |a| a.shell.docs[0].path.is_some());
    file
}

#[test]
fn a_file_path_typed_in_the_path_bar_of_the_open_dialog_opens_that_file() {
    let dir = scratch("pathbar");
    let mut h = window();
    let file = saved_part(&mut h, &dir, "typed.sforge");
    call(&h, "document.close", json!({"discard": true}));
    settle(&mut h, "it is closed", |a| titles_of(a).is_empty());
    h.state_mut().shell.last_folder = Some(dir.clone());
    h.state_mut().shell.run_command("Open");
    h.run_steps(6);
    assert!(h.state().shell.picking.is_some());
    // the path bar above the files is a text box with the folder in it (the dialog until
    // 2026-12 had a pencil button that turned it into one): what is typed replaces the folder
    let bar = h.get_by_label(sf_gui::filebrowser::PATH_FIELD);
    assert!(
        bar.value()
            .is_some_and(|v| v.contains(dir.file_name().unwrap().to_str().unwrap()))
    );
    bar.click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(sf_gui::filebrowser::PATH_FIELD)
        .type_text(file.to_str().unwrap());
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(10);
    settle(&mut h, "the part is open", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.is_some() && d.title == "typed.sforge")
    });
    assert!(h.state().shell.picking.is_none(), "the dialog closes");
}

#[test]
fn a_feature_dialog_closes_when_another_document_is_shown() {
    let mut h = window();
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    call(&h, "part.new", json!({}));
    settle(&mut h, "the second part", |a| titles_of(a).len() == 2);
    h.run_steps(5);
    // back to the box, and its Shell dialog opens
    h.get_by_label("Part1 (unsaved)").click();
    h.run_steps(5);
    assert_eq!(h.state().shell.active, 0);
    assert!(h.state_mut().shell.feature_dialog_open("Shell"));
    h.run_steps(5);
    assert!(h.state().shell.dialog.is_some(), "the dialog is open");
    // a click on the other tab shows the other part, and the dialog does not stay
    h.get_by_label("Part2").click();
    h.run_steps(8);
    assert_eq!(h.state().shell.active, 1);
    assert!(
        h.state().shell.dialog.is_none(),
        "the dialog of the box does not stay on the other part"
    );
    assert!(h.query_by_label("Add selected face").is_none());
    // and the same when the session shows another document (a new one)
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| !a.shell.docs[1].bodies.is_empty());
    assert!(h.state_mut().shell.feature_dialog_open("Fillet"));
    h.run_steps(5);
    assert!(h.state().shell.dialog.is_some());
    call(&h, "part.new", json!({}));
    settle(&mut h, "the third part", |a| titles_of(a).len() == 3);
    h.run_steps(8);
    assert!(
        h.state().shell.dialog.is_none(),
        "a new document closes it too"
    );
}

#[test]
fn a_window_that_is_not_to_report_is_not_woken_for_the_start_of_the_quiet_stretch() {
    // the 5 s mark of the idle-CPU report used to ask for a frame just before it, which kept
    // `Harness::run` from going idle in any test that happened to be at the mark (a full run of
    // the test binaries, with the machine busy, failed `documents` at 5.15 s that way)
    let mut h = window();
    // first until the engine's answers have all come (each wakes the window), with the mark far off
    h.state_mut().window_after = 3600.0;
    let t = Instant::now();
    while h.try_run().is_err() {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "the window never went idle"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    // then the mark is 0.15 s off: a window that is not to report must be idle at once
    h.state_mut().window_after = h.state().started.elapsed().as_secs_f64() + 0.15;
    h.run();
    // and a run that is to report still gets its frame
    h.state_mut().exit_after = Some(3600.0);
    h.state_mut().window_after = h.state().started.elapsed().as_secs_f64() + 0.15;
    assert!(
        h.try_run().is_err(),
        "a report run is woken at the start of its quiet stretch"
    );
}
