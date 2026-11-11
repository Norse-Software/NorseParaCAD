#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Leaving the program with documents that have changes (found in a real window: File > Exit
//! closed three unsaved documents without a word). File > Exit, the quit key and the window's own
//! close button ask "Save changes to <name>?" for each such document (Save, Don't save, Cancel,
//! and "Don't save any" while more are left). The buttons get real pointer clicks; what is claimed
//! about files is checked on the files, and "the program closes" is the flag that sends the
//! window its close (`shell.quit`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::quitprompt::{CANCEL, DONT_SAVE, DONT_SAVE_ANY, SAVE};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-quit-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The window as the program starts with a session and one empty part, on the File tab.
fn window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.ribbon_tab = 0;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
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

/// Give document `i` a change (a primitive: one more feature in its tree).
fn change(h: &mut Harness<'static, App>, i: usize, what: &str) {
    h.state_mut().shell.show_document(i);
    settle(h, "the document is shown", |a| a.shell.active == i);
    // the session has made it its active one before the change is sent to it
    let id = h.state().shell.docs[i].id.clone().unwrap();
    let t = Instant::now();
    while call(h, "document.list", json!({}))["result"]["active"] != json!(id) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "the session shows {id}"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    let nodes = h.state().shell.docs[i].nodes.len();
    h.state_mut().shell.run_command(what);
    settle(h, "the change", |a| {
        a.shell.docs[i].modified && a.shell.docs[i].nodes.len() > nodes
    });
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(3);
}

fn add_part(h: &mut Harness<'static, App>) {
    let n = h.state().shell.docs.len();
    call(h, "part.new", json!({}));
    settle(h, "the new part", |a| {
        a.shell.docs.len() == n + 1 && a.shell.docs[n].id.is_some()
    });
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}

/// File > Exit, clicked.
fn exit(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(2);
    press(h, "Exit");
}

fn asks_about(h: &Harness<'static, App>, name: &str) -> bool {
    h.query_by_label(&format!("Save changes to {name}?"))
        .is_some()
}

/// The desktop asks the window to close (its close button); whether the window answered with
/// "do not close" (`CancelClose`, which eframe reads to keep the window).
fn window_close_button(h: &mut Harness<'static, App>) -> bool {
    h.input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    h.step();
    let held = h.output().viewport_output[&egui::ViewportId::ROOT]
        .commands
        .contains(&egui::ViewportCommand::CancelClose);
    h.run_steps(3);
    held
}

#[test]
fn nothing_modified_exits_without_a_question() {
    let mut h = window();
    exit(&mut h);
    assert!(h.state().shell.quit, "the program closes at once");
    assert!(h.query_by_label_contains("Save changes to").is_none());
}

#[test]
fn exit_with_a_change_asks_and_cancel_keeps_the_program_and_the_document() {
    let mut h = window();
    change(&mut h, 0, "Box");
    exit(&mut h);
    assert!(asks_about(&h, "Part1"), "the question is shown");
    assert!(!h.state().shell.quit, "nothing closes before the answer");
    // only one document has changes: no shortcut for the rest
    assert!(
        h.query_by_role_and_label(Role::Button, DONT_SAVE_ANY)
            .is_none()
    );
    press(&mut h, CANCEL);
    assert!(!asks_about(&h, "Part1"));
    h.run_steps(6);
    assert!(!h.state().shell.quit, "Cancel keeps the program open");
    assert!(h.state().shell.docs[0].modified, "and the change");
    assert_eq!(
        h.state().shell.docs[0].bodies.len(),
        1,
        "the box is still there"
    );
    assert_eq!(h.state().shell.status, "Exit cancelled");
    // asking again works after a Cancel, and Esc is a Cancel too
    exit(&mut h);
    assert!(asks_about(&h, "Part1"));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!asks_about(&h, "Part1"));
    assert!(!h.state().shell.quit);
}

#[test]
fn dont_save_closes_and_writes_nothing() {
    let dir = scratch("dont");
    let mut h = window();
    change(&mut h, 0, "Box");
    exit(&mut h);
    press(&mut h, DONT_SAVE);
    assert!(h.state().shell.quit, "the program closes");
    assert!(
        std::fs::read_dir(&dir).unwrap().next().is_none(),
        "nothing is written"
    );
}

#[test]
fn save_writes_the_file_then_exits_and_the_file_reopens_with_the_change() {
    let dir = scratch("save");
    let mut h = window();
    change(&mut h, 0, "Box");
    let file = dir.join("keep.sforge");
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the first save", |a| {
        a.shell.docs[0].path.is_some() && !a.shell.docs[0].modified
    });
    let first = std::fs::read(&file).unwrap();
    change(&mut h, 0, "Sphere");
    let nodes = h.state().shell.docs[0].nodes.len();
    exit(&mut h);
    assert!(asks_about(&h, "keep.sforge"));
    // the session is kept busy for a while, so the save waits in its queue: a close that does
    // not wait for the save to be confirmed is caught however fast the save itself is
    let host = h.state().shell.live.as_ref().unwrap().host.clone();
    let busy =
        std::thread::spawn(move || host.run(|_, _| std::thread::sleep(Duration::from_millis(800))));
    std::thread::sleep(Duration::from_millis(100));
    h.get_by_role_and_label(Role::Button, SAVE).click();
    // frame by frame: the program closes only once the session says the save is done
    let t = Instant::now();
    while !h.state().shell.quit {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for the exit");
        // (no pause: a close that does not wait for the save comes within two frames)
        h.step();
    }
    assert!(
        !h.state().shell.docs[0].modified,
        "closing before the save was confirmed"
    );
    busy.join().unwrap();
    let second = std::fs::read(&file).unwrap();
    assert_ne!(first, second, "the file now holds the second change");
    // reopened in a fresh window: the part has both features, the box and the sphere
    drop(h);
    let mut h = window();
    h.state_mut().shell.file_picked(Purpose::Open, file);
    settle(&mut h, "the file is open with both features", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.title == "keep.sforge" && d.nodes.len() == nodes && !d.modified)
    });
    // undo and redo are the session's: the file reopened has its history from here on
    let i = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.title == "keep.sforge")
        .unwrap();
    h.state_mut().shell.show_document(i);
    change(&mut h, i, "Cylinder");
    h.state_mut().shell.run_command("Undo");
    settle(&mut h, "the undo", |a| a.shell.docs[i].nodes.len() == nodes);
    h.state_mut().shell.run_command("Redo");
    settle(&mut h, "the redo", |a| {
        a.shell.docs[i].nodes.len() == nodes + 1
    });
}

#[test]
fn save_of_an_untitled_document_opens_save_as_and_closing_that_keeps_the_program() {
    let dir = scratch("untitled");
    let mut h = window();
    change(&mut h, 0, "Box");
    assert!(h.state().shell.docs[0].path.is_none());
    exit(&mut h);
    press(&mut h, SAVE);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::SaveAs),
        "the Save as window"
    );
    assert!(!h.state().shell.quit);
    // the person closes the Save as window without a file: the program stays
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.state().shell.picking.is_none());
    assert!(!h.state().shell.quit);
    assert!(
        h.state().shell.quitting.is_none(),
        "the leaving was given up"
    );
    assert!(h.state().shell.docs[0].modified);
    // again, this time a file is chosen
    exit(&mut h);
    press(&mut h, SAVE);
    let file = dir.join("named.sforge");
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the exit", |a| a.shell.quit);
    assert!(std::fs::read(&file).unwrap().starts_with(b"PK"));
}

#[test]
fn a_save_over_a_file_that_is_there_waits_for_replace_and_its_cancel_keeps_the_program() {
    let dir = scratch("replace");
    let file = dir.join("there.sforge");
    std::fs::write(&file, b"not mine").unwrap();
    let mut h = window();
    change(&mut h, 0, "Box");
    exit(&mut h);
    press(&mut h, SAVE);
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the Replace question", |a| {
        a.shell.replace.is_some()
    });
    h.run_steps(2);
    assert!(!h.state().shell.quit);
    press(&mut h, "Cancel");
    h.run_steps(3);
    assert!(!h.state().shell.quit, "the program stays");
    assert!(h.state().shell.quitting.is_none());
    assert_eq!(std::fs::read(&file).unwrap(), b"not mine");
    // and with Replace, it is saved and the program closes
    exit(&mut h);
    press(&mut h, SAVE);
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the Replace question", |a| {
        a.shell.replace.is_some()
    });
    h.run_steps(2);
    press(&mut h, "Replace");
    settle(&mut h, "the exit", |a| a.shell.quit);
    assert!(std::fs::read(&file).unwrap().starts_with(b"PK"));
}

#[test]
fn a_save_that_fails_keeps_the_program_open() {
    let dir = scratch("fails");
    let mut h = window();
    change(&mut h, 0, "Box");
    exit(&mut h);
    press(&mut h, SAVE);
    h.state_mut().shell.picking = None;
    let file = dir.join("no-such-folder").join("x.sforge");
    h.state_mut().shell.file_picked(Purpose::SaveAs, file);
    settle(&mut h, "the leaving is given up", |a| {
        a.shell.quitting.is_none()
    });
    h.run_steps(4);
    assert!(!h.state().shell.quit);
    assert!(h.state().shell.docs[0].modified);
}

#[test]
fn several_modified_documents_are_asked_in_turn_with_a_shortcut() {
    let mut h = window();
    add_part(&mut h);
    add_part(&mut h);
    for i in 0..3 {
        change(&mut h, i, "Box");
    }
    exit(&mut h);
    assert!(asks_about(&h, "Part1"));
    h.get_by_label("2 more documents with changes are open.");
    press(&mut h, DONT_SAVE);
    assert!(asks_about(&h, "Part2"), "the next one is asked about");
    h.get_by_label("1 more document with changes are open.");
    assert!(!h.state().shell.quit);
    press(&mut h, DONT_SAVE_ANY);
    assert!(h.state().shell.quit, "the shortcut answers for the rest");
}

#[test]
fn cancel_in_the_middle_keeps_everything_and_the_last_has_no_shortcut() {
    let mut h = window();
    add_part(&mut h);
    change(&mut h, 0, "Box");
    change(&mut h, 1, "Box");
    exit(&mut h);
    press(&mut h, DONT_SAVE);
    assert!(asks_about(&h, "Part2"));
    assert!(
        h.query_by_role_and_label(Role::Button, DONT_SAVE_ANY)
            .is_none(),
        "one left: no shortcut"
    );
    press(&mut h, CANCEL);
    h.run_steps(4);
    assert!(!h.state().shell.quit);
    assert!(h.state().shell.docs.iter().all(|d| d.modified));
    // the next Exit asks about the first one again: a Cancel forgets the answers
    exit(&mut h);
    assert!(asks_about(&h, "Part1"));
}

#[test]
fn the_window_close_button_goes_the_same_way() {
    let mut h = window();
    change(&mut h, 0, "Box");
    assert!(window_close_button(&mut h), "the close was held back");
    assert_eq!(h.state().closes_held, 1);
    assert!(asks_about(&h, "Part1"));
    assert!(!h.state().shell.quit);
    press(&mut h, CANCEL);
    assert!(!h.state().shell.quit);
    assert!(window_close_button(&mut h));
    assert_eq!(h.state().closes_held, 2);
    assert!(asks_about(&h, "Part1"));
    press(&mut h, DONT_SAVE);
    assert!(h.state().shell.quit);
}

#[test]
fn the_window_close_button_with_nothing_modified_closes_and_exit_after_is_not_held_back() {
    let mut h = window();
    assert!(
        !window_close_button(&mut h),
        "nothing to ask about: the window closes"
    );
    assert_eq!(h.state().closes_held, 0);
    assert!(h.state().shell.quit);
    // a timed run (--exit-after) closes whatever is unsaved
    let mut h = window();
    change(&mut h, 0, "Box");
    h.state_mut().exit_after = Some(0.0);
    h.state_mut().reported = true;
    h.run_steps(2);
    assert!(h.state().forced_close);
    assert!(!window_close_button(&mut h));
    assert_eq!(h.state().closes_held, 0, "no question for a timed run");
    assert!(h.state().shell.quitting.is_none());
}

#[test]
fn the_buttons_have_a_long_tip_on_a_middle_press() {
    let mut h = window();
    add_part(&mut h);
    change(&mut h, 0, "Box");
    change(&mut h, 1, "Box");
    exit(&mut h);
    for (name, key) in [
        (SAVE, "quit:Save"),
        (DONT_SAVE, "quit:Dont save"),
        (DONT_SAVE_ANY, "quit:Dont save any"),
        (CANCEL, "quit:Cancel"),
    ] {
        let at = h.get_by_role_and_label(Role::Button, name).rect().center();
        h.hover_at(at);
        h.run_steps(3);
        let (short, long) = sf_gui::tips::tip(key).unwrap();
        h.get_by_label(short);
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
        h.get_by_label(long);
        h.hover_at(egui::pos2(5.0, 890.0));
        h.run_steps(3);
    }
    assert!(!h.state().shell.quit, "a middle press does not answer");
}
