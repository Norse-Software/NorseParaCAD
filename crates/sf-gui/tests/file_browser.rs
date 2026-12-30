#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The program's own file dialog (`filebrowser.rs`) in the window: a part saved through it, a
//! second Save As over the same file asked once (Replace in the dialog, no second question), the
//! grid and the list, a new folder, Esc, and the folder and view remembered for the next dialog.
//! A window with a session, no GPU; what is claimed about files is checked on the files.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::filebrowser::{NAME_FIELD, NEW_FOLDER, NEW_FOLDER_NAME, View};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-fbui-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A window with a session kept to a project folder (as `--live` and BUG-38): the dialog must
/// still write where the person points it.
fn window(project: Option<PathBuf>) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(project, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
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

fn type_name(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(NAME_FIELD).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(NAME_FIELD).type_text(name);
    h.run_steps(2);
}

/// The dialog's own button (the ribbon has a Save button too: the dialog's is the last one).
fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .last()
        .unwrap_or_else(|| panic!("a {label} button"))
        .click();
    h.run_steps(4);
}

#[test]
fn a_part_is_saved_through_the_dialog_and_saving_over_it_asks_once() {
    let project = scratch("project");
    let elsewhere = scratch("elsewhere");
    let mut h = window(Some(project));
    h.state_mut().shell.last_folder = Some(elsewhere.clone());
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    h.state_mut().shell.run_command("Save As");
    h.run_steps(4);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::SaveAs)
    );
    // it opens where it was last, with the document's name ready
    assert_eq!(
        h.state().shell.picking.as_ref().unwrap().browser.dir(),
        elsewhere.canonicalize().unwrap()
    );
    assert_eq!(
        h.get_by_label(NAME_FIELD).value().as_deref(),
        Some("Part1.sforge")
    );
    type_name(&mut h, "block");
    press(&mut h, "Save");
    let file = elsewhere.join("block.sforge");
    settle(&mut h, "the file", |_| file.exists());
    assert!(h.state().shell.picking.is_none(), "the dialog closes");
    // the file shows in the next dialog, and saving over it asks in the dialog, once
    h.state_mut().shell.run_command("Save As");
    h.run_steps(4);
    h.get_by_label("File block.sforge").click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_label(NAME_FIELD).value().as_deref(),
        Some("block.sforge")
    );
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(30));
    press(&mut h, "Save");
    assert!(h.state().shell.picking.is_some(), "the first press asks");
    h.get_by_label("block.sforge is there already. Press Replace to write over it.");
    press(&mut h, "Replace");
    settle(&mut h, "the file written again", |_| {
        std::fs::metadata(&file).unwrap().modified().unwrap() > before
    });
    h.run_steps(4);
    assert!(h.state().shell.replace.is_none(), "not asked a second time");
    assert!(h.state().shell.picking.is_none());
}

#[test]
fn the_view_a_new_folder_and_esc() {
    let dir = scratch("view");
    std::fs::write(dir.join("a.sforge"), b"x").unwrap();
    std::fs::write(dir.join("notes.txt"), b"x").unwrap();
    let mut h = window(None);
    h.state_mut().shell.last_folder = Some(dir.clone());
    h.state_mut().shell.run_command("Open");
    h.run_steps(4);
    // only the files of the kind are listed
    h.get_by_label("File a.sforge");
    assert!(h.query_by_label("File notes.txt").is_none());
    // the list, then a new folder made in it
    h.get_by_label("List").click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.picking.as_ref().unwrap().browser.view(),
        View::List
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, NEW_FOLDER)
        .click();
    h.run_steps(3);
    h.get_by_label(NEW_FOLDER_NAME).type_text("Parts");
    h.run_steps(2);
    h.get_by_label("Create folder").click();
    h.run_steps(3);
    assert!(dir.join("Parts").is_dir());
    h.get_by_label("Folder Parts");
    // Esc closes the dialog; the next one stands in the same folder, in the list
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.picking.is_none());
    h.state_mut().shell.run_command("Open");
    h.run_steps(4);
    let b = &h.state().shell.picking.as_ref().unwrap().browser;
    assert_eq!(b.dir(), dir.canonicalize().unwrap());
    assert_eq!(b.view(), View::List);
    assert!(
        !h.get_by_label("List").accesskit_node().is_disabled(),
        "the view buttons answer"
    );
}

#[test]
fn the_dialog_fits_the_window_in_every_look_layout_and_size() {
    use sf_gui::theme::{Layout, Look};
    let mut h = window(None);
    h.set_size(egui::vec2(1280.0, 720.0));
    for scale in [1.0_f32, 1.25, 1.5] {
        for look in Look::ALL {
            for dark in [true, false] {
                for layout in [Layout::Classic, Layout::Floating] {
                    let what = format!("{look:?} dark={dark} {layout:?} x{scale}");
                    {
                        let s = &mut h.state_mut().shell;
                        (s.look, s.dark, s.layout, s.ui_scale) = (look, dark, layout, scale);
                        s.picking = None;
                    }
                    h.run_steps(3);
                    h.state_mut().shell.run_command("Save As");
                    h.run_steps(5);
                    assert!(h.state().shell.picking.is_some(), "{what}");
                    let screen = h.ctx.content_rect();
                    for label in ["Save", "Cancel", NAME_FIELD, "Parent folder", NEW_FOLDER] {
                        let r = h
                            .get_all_by_label(label)
                            .last()
                            .unwrap_or_else(|| panic!("{what}: {label}"))
                            .rect();
                        let r = egui::Rect::from_min_max(
                            egui::pos2(r.min.x, r.min.y),
                            egui::pos2(r.max.x, r.max.y),
                        );
                        assert!(
                            screen.contains_rect(r.shrink(0.5)),
                            "{what}: {label} at {r:?} is outside {screen:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn enter_in_the_path_bar_goes_there_and_saves_nothing() {
    let start = scratch("enter-start");
    let other = scratch("enter-other");
    let mut h = window(None);
    h.state_mut().shell.last_folder = Some(start);
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    h.state_mut().shell.run_command("Save As");
    h.run_steps(4);
    h.get_by_label(sf_gui::filebrowser::PATH_FIELD).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(sf_gui::filebrowser::PATH_FIELD)
        .type_text(other.to_str().unwrap());
    h.run_steps(2);
    // as a keyboard does it: down, a few frames, up
    let key = |pressed| egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(key(true));
    h.run_steps(3);
    h.event(key(false));
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    let picking = h.state().shell.picking.as_ref().expect("the dialog stays");
    assert_eq!(picking.browser.dir(), other.canonicalize().unwrap());
    assert!(!other.join("Part1.sforge").exists(), "nothing is written");
}
