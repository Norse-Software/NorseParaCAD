#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An export file name without a folder (found in a real window: `Part2.nc` typed in Post Process
//! landed in the folder the program was started from, the source tree). Now a bare name goes to
//! the document's folder, or for a document with no file to the Documents folder (else home),
//! the dialog shows the full path first, and the status line says where it was written. Checked
//! on the disk in a temporary folder: the file is at `<folder>/<name>` and nowhere else.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::exportpath::{documents_in_user_dirs, folder_for, resolve};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-export-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_bare_name_goes_to_the_folder_and_a_full_path_stays_as_it_is() {
    let folder = Path::new("/data/work");
    let home = Path::new("/home/someone");
    assert_eq!(
        resolve("Part2.nc", folder, Some(home)),
        folder.join("Part2.nc")
    );
    assert_eq!(
        resolve("  out/a.nc ", folder, Some(home)),
        folder.join("out/a.nc")
    );
    assert_eq!(
        resolve("/tmp/x.nc", folder, Some(home)),
        PathBuf::from("/tmp/x.nc")
    );
    assert_eq!(resolve("~/x.nc", folder, Some(home)), home.join("x.nc"));
    assert_eq!(resolve("~/x.nc", folder, None), folder.join("~/x.nc"));
}

#[test]
fn the_folder_is_the_documents_then_documents_then_home() {
    let p = |s: &str| Some(PathBuf::from(s));
    let none = || None;
    let docs = || Some(PathBuf::from("/h/Docs"));
    assert_eq!(
        folder_for(p("/w/a"), None, docs, p("/h")),
        PathBuf::from("/w/a")
    );
    assert_eq!(
        folder_for(None, None, docs, p("/h")),
        PathBuf::from("/h/Docs")
    );
    assert_eq!(folder_for(None, None, none, p("/h")), PathBuf::from("/h"));
    assert_eq!(folder_for(None, None, none, None), PathBuf::from("."));
    // a session kept to a project folder writes only there
    assert_eq!(
        folder_for(p("/w/a"), p("/proj"), docs, p("/h")),
        PathBuf::from("/proj")
    );
    assert_eq!(
        folder_for(p("/proj/sub"), p("/proj"), docs, p("/h")),
        PathBuf::from("/proj/sub")
    );
    assert_eq!(
        folder_for(None, p("/proj"), docs, p("/h")),
        PathBuf::from("/proj")
    );
}

#[test]
fn the_documents_folder_is_read_from_the_desktops_file() {
    let home = Path::new("/home/someone");
    let text =
        "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOCUMENTS_DIR=\"$HOME/Dokumenter\"\n";
    assert_eq!(
        documents_in_user_dirs(text, Some(home)),
        Some(home.join("Dokumenter"))
    );
    assert_eq!(
        documents_in_user_dirs("XDG_DOCUMENTS_DIR=\"/srv/docs\"", Some(home)),
        Some(PathBuf::from("/srv/docs"))
    );
    assert_eq!(
        documents_in_user_dirs("XDG_DOCUMENTS_DIR=\"$HOME/\"", Some(home)),
        Some(home.to_path_buf())
    );
    assert_eq!(
        documents_in_user_dirs("XDG_MUSIC_DIR=\"$HOME/M\"", Some(home)),
        None
    );
    assert_eq!(
        documents_in_user_dirs("XDG_DOCUMENTS_DIR=\"relative\"", Some(home)),
        None
    );
}

// ------------------------------------------------------------------ in the window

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
    let at = h.get_by_role_and_label(Role::Button, label).rect().center();
    click_at(h, at);
}

/// Press a button of a window once the button stays where it is: a window that grows (the
/// program's text arriving in the Post Process window) moves its buttons, and a press and release
/// that land on two different places are no click.
///
/// No mutation check: whether the window is still growing when the button is pressed depends on
/// when the session's answer arrives relative to the frames, which only a slow or busy machine
/// makes late. Removing the wait loop leaves the test green on an idle machine and red only
/// under load, so there is no deterministic mutation to make it red.
fn press_when_still(h: &mut Harness<'static, App>, label: &str) {
    let mut last = None;
    let mut same = 0;
    for _ in 0..200 {
        h.step();
        let at = h.get_by_role_and_label(Role::Button, label).rect();
        if last == Some(at) {
            same += 1;
            if same >= 3 {
                break;
            }
        } else {
            same = 0;
        }
        last = Some(at);
    }
    press(h, label);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let at = h
        .get_by_role_and_label(Role::TextInput, label)
        .rect()
        .center();
    click_at(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

/// A plate with a pocket sketch, a tool and a setup, in a session that may write anywhere (as
/// the program's own is); saved to `saved_in/plate.sforge` when that is given.
fn window(saved_in: Option<&Path>) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.edition = sf_gui::ribbon::Edition::Full;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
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
    call(
        &h,
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": "Sketch", "depth": 2}),
    );
    if let Some(dir) = saved_in {
        h.state_mut()
            .shell
            .file_picked(Purpose::SaveAs, dir.join("plate.sforge"));
        settle(&mut h, "the save", |a| a.shell.docs[0].path.is_some());
    }
    let manage = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    h.state_mut().shell.ribbon_tab = manage;
    h.run_steps(4);
    h
}

fn post_dialog(h: &mut Harness<'static, App>) {
    press(h, "Machining menu");
    press(h, "Post Process");
    settle(h, "the post dialog", |a| a.shell.machine.dialog.is_some());
    // the window asks the session for the program when it opens and shows its first lines above
    // OK when the answer comes: on a busy machine that is many frames later, and the OK button
    // moves down then (a press before it and the release after it are no click)
    settle(h, "the program in the post dialog", |a| {
        a.shell
            .machine
            .dialog
            .as_ref()
            .is_some_and(|d| d.text.is_some() || d.error.is_some())
    });
}

#[test]
fn a_bare_g_code_name_is_written_beside_the_document_and_the_full_path_is_shown() {
    let dir = scratch("beside");
    let mut h = window(Some(&dir));
    post_dialog(&mut h);
    let name = format!("bare-{}.nc", std::process::id());
    type_into(&mut h, "File", &name);
    let want = dir.join(&name);
    h.get_by_label(&format!("Writes to {}", want.display()));
    press_when_still(&mut h, "OK");
    // the answer first (the file is there as soon as it is begun, and written after)
    settle(&mut h, "the status", |a| {
        a.shell.status.contains(&want.display().to_string())
    });
    assert!(want.exists());
    assert!(
        std::fs::read_to_string(&want)
            .unwrap()
            .contains("Not tried on a machine")
    );
    let cwd = std::env::current_dir().unwrap();
    assert!(
        !cwd.join(&name).exists(),
        "nothing in the folder the program runs in"
    );
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(files.len(), 2, "the document and the G-code: {files:?}");
}

#[test]
fn an_unsaved_document_shows_the_documents_or_home_folder_and_a_full_path_is_kept() {
    let mut h = window(None);
    post_dialog(&mut h);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let folder = folder_for(None, None, sf_gui::exportpath::documents_dir, home);
    // the name it starts with, by the document's title
    h.get_by_label(&format!("Writes to {}", folder.join("Part1.nc").display()));
    // a full path is written where it says
    let dir = scratch("full");
    let full = dir.join("given.nc");
    type_into(&mut h, "File", &full.display().to_string());
    h.get_by_label(&format!("Writes to {}", full.display()));
    press_when_still(&mut h, "OK");
    settle(&mut h, "the status", |a| {
        a.shell.status.contains(&full.display().to_string())
    });
    assert!(full.exists());
}

#[test]
fn a_file_dialog_answer_without_a_folder_is_put_beside_the_document_too() {
    let dir = scratch("dialog");
    let mut h = window(Some(&dir));
    let name = format!("bare-{}.step", std::process::id());
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportStep, PathBuf::from(&name));
    settle(&mut h, "the STEP file", |_| dir.join(&name).exists());
    assert!(!std::env::current_dir().unwrap().join(&name).exists());
    assert_eq!(h.state().shell.last_folder.as_deref(), Some(dir.as_path()));
}
