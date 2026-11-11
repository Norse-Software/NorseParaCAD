#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Diagnostics for a problem report: the text says what the program and the machine are and the
//! last lines of the log, and never who the person is (the home folder is `~`, the login name
//! `<user>`); the log keeps its size; a panic leaves a note the next start shows once; the
//! buttons in the About window and in the crash note get real clicks, and the copy is checked in
//! what the window hands the clipboard.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::diagnostics::{
    self, Facts, LOG_CAP, LOG_FILE, crash_note, recent_lines, report_with, take_crash_notes,
    tidy_with, utc_text,
};
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
/// The log is one for the whole program, so the tests that read it take turns.
static LOG_TURN: Mutex<()> = Mutex::new(());

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-diag-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LOG_TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ------------------------------------------------------------------ the text alone

#[test]
fn the_report_names_the_program_and_the_machine_but_not_the_person() {
    let f = Facts {
        gpu: "Some GPU".into(),
        display: "1.00 pixels per point".into(),
        settings: vec![("theme".into(), "dark".into())],
        recovery: vec!["folder: /home/fakeuser/.config/x/recovery".into()],
        documents: 2,
        log: vec![
            "status: Saved /home/fakeuser/Parts/plate.sforge".into(),
            "refused: document.open: not_found: /home/fakeuser/gone.sforge for fakeuser".into(),
            "fakeusers and fakeuser_x are other words".into(),
        ],
    };
    let t = report_with(&f, Some("/home/fakeuser"), Some("fakeuser"));
    assert!(
        t.starts_with(&format!(
            "{} {} ({})\n",
            sf_core::APP_NAME,
            sf_core::DISPLAY_VERSION,
            sf_core::PUBLISHER
        )),
        "{t}"
    );
    for want in [
        "Build: ",
        "System: ",
        "Graphics: Some GPU\n",
        "Display: 1.00 pixels per point\n",
        "Documents open: 2\n",
        "  theme: dark\n",
        "  folder: ~/.config/x/recovery\n",
        "Last 3 lines of the log:\n",
        "status: Saved ~/Parts/plate.sforge\n",
        "not_found: ~/gone.sforge for <user>\n",
        "fakeusers and fakeuser_x are other words\n",
    ] {
        assert!(t.contains(want), "{want:?} in\n{t}");
    }
    assert!(!t.contains("/home/"), "{t}");
    assert!(
        !t.replace("fakeusers", "")
            .replace("fakeuser_x", "")
            .contains("fakeuser"),
        "{t}"
    );
    // a one-letter name or the root as home is left alone (it would eat every `a` and `/`)
    assert_eq!(tidy_with("a/b at /x", Some("/"), Some("a")), "a/b at /x");
    assert_eq!(tidy_with("/home/u2/x", Some("/home/u2/"), None), "~/x");
}

#[test]
fn the_dates_are_the_calendars() {
    assert_eq!(utc_text(0), "1970-01-01 00:00:00 UTC");
    assert_eq!(utc_text(951_825_045), "2000-02-29 11:50:45 UTC");
    assert_eq!(utc_text(1_793_439_005), "2026-10-31 09:30:05 UTC");
    assert_eq!(utc_text(4_107_542_399), "2100-02-28 23:59:59 UTC");
}

#[test]
fn the_log_keeps_its_size_and_its_last_lines() {
    let _t = turn();
    let dir = scratch("log");
    let file = dir.join(LOG_FILE);
    // a log left by a run that stopped: its last lines are read in
    std::fs::write(&file, "old one\nold two\n").unwrap();
    diagnostics::start_log(&dir);
    let r = recent_lines();
    assert_eq!(&r[r.len() - 2..], ["old one", "old two"]);
    diagnostics::log("a line\nin two parts");
    let last = recent_lines().pop().unwrap();
    assert!(last.ends_with(" UTC a line in two parts"), "{last}");
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .ends_with(&format!("{last}\n"))
    );
    // past the cap the file starts again and the one before is kept as .1
    let long = "x".repeat(999);
    for _ in 0..1100 {
        diagnostics::log(&long);
    }
    let older = dir.join(format!("{LOG_FILE}.1"));
    assert!(older.exists());
    assert!(std::fs::metadata(&older).unwrap().len() <= LOG_CAP);
    assert!(std::fs::metadata(&file).unwrap().len() <= LOG_CAP);
    assert!(
        std::fs::read_to_string(&older)
            .unwrap()
            .starts_with("old one\n")
    );
    assert_eq!(recent_lines().len(), diagnostics::KEEP_LINES);
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    names.sort();
    assert_eq!(names.len(), 2, "the log and one older: {names:?}");
}

#[test]
fn a_panic_leaves_a_note_that_is_shown_once_without_the_home_folder() {
    let _t = turn();
    let dir = scratch("crash");
    let home = std::env::var("HOME").unwrap();
    diagnostics::install_panic_hook(dir.clone());
    let at = format!("{home}/Parts/boom.sforge");
    let r = std::thread::Builder::new()
        .name("worker-x".into())
        .spawn(move || panic!("could not read {at}"))
        .unwrap()
        .join();
    assert!(r.is_err());
    let note = take_crash_notes(&dir).expect("a note");
    assert!(
        note.contains(&format!(
            "{} {} stopped with an error at ",
            sf_core::APP_NAME,
            sf_core::DISPLAY_VERSION
        )),
        "{note}"
    );
    assert!(note.contains("Thread: worker-x\n"), "{note}");
    assert!(
        note.contains("Where: crates/sf-gui/tests/diagnostics.rs:"),
        "{note}"
    );
    assert!(
        note.contains("Message: could not read ~/Parts/boom.sforge"),
        "{note}"
    );
    assert!(!note.contains(&home), "{note}");
    assert!(
        recent_lines()
            .iter()
            .any(|l| l.contains("crash: ") && l.contains("could not read ~/Parts"))
    );
    // shown once: the next start finds nothing new, the old one is kept as seen
    assert_eq!(take_crash_notes(&dir), None);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    // the note alone, for a thread without a name
    let n = crash_note("m", None, None, 0);
    assert!(
        n.contains(
            "at 1970-01-01 00:00:00 UTC.\nThread: (no name)\nWhere: (not known)\nMessage: m"
        ),
        "{n}"
    );
    // a folder that is not there has no notes
    assert_eq!(take_crash_notes(&dir.join("none")), None);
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

/// A window with a part saved in `dir` (so a file it writes goes there, not into the real
/// Documents folder).
fn window(dir: &std::path::Path, crash: Option<&str>) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.crash_note = crash.map(str::to_owned);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, dir.join("plate.sforge"));
    settle(&mut h, "the save", |a| a.shell.docs[0].path.is_some());
    h
}

/// A real left click on the button with this name; what the window handed the clipboard in the
/// frames of the click.
fn click(h: &mut Harness<'static, App>, name: &str) -> Vec<String> {
    let at = h.get_by_role_and_label(Role::Button, name).rect().center();
    let mut copied = Vec::new();
    let mut frame = |h: &mut Harness<'static, App>| {
        h.step();
        for c in &h.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                copied.push(t.clone());
            }
        }
    };
    h.hover_at(at);
    frame(h);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        frame(h);
    }
    for _ in 0..3 {
        frame(h);
    }
    copied
}

fn middle_tip(h: &mut Harness<'static, App>, name: &str, key: &str) {
    let at = h.get_by_role_and_label(Role::Button, name).rect().center();
    h.hover_at(at);
    h.run_steps(3);
    let (short, long) = sf_gui::tips::tip(key).unwrap();
    assert!(long.len() <= 330, "{key}");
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

#[test]
fn copy_diagnostics_in_the_about_window_hands_over_the_report_and_save_writes_it_beside_the_document()
 {
    let _t = turn();
    let dir = scratch("about");
    let mut h = window(&dir, None);
    // a status line goes into the log, cleaned when it is read for the report
    let home = std::env::var("HOME").unwrap();
    h.state_mut().shell.status = format!("Looked in {home}/Parts for the test");
    h.run_steps(2);
    h.state_mut().shell.run_command("About");
    h.run_steps(4);
    let copied = click(&mut h, "Copy diagnostics");
    assert_eq!(copied.len(), 1, "one copy");
    let t = &copied[0];
    assert!(t.starts_with(sf_core::APP_NAME), "{t}");
    assert!(t.contains("Documents open: 1\n"), "{t}");
    assert!(t.contains("  autosave: "), "{t}");
    assert!(t.contains("status: Looked in ~/Parts for the test"), "{t}");
    assert!(!t.contains(&home), "{t}");
    if let Some(u) = diagnostics::user_name().filter(|u| u.len() >= 2) {
        assert!(
            !t.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|w| w == u),
            "the user name in\n{t}"
        );
    }
    // what the status line said, as it said it (with the home folder cleaned)
    assert!(
        t.contains(&format!(
            "status: Saved {}",
            dir.join("plate.sforge").display()
        )),
        "{t}"
    );
    // in the About window and on the status line
    assert_eq!(
        h.query_all_by_label("Copied. Paste it into your report.")
            .count(),
        2
    );
    // saved as a file next to the document
    assert!(click(&mut h, "Save diagnostics as a file").is_empty());
    let written: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("norseparacad-diagnostics-")
        })
        .collect();
    assert_eq!(written.len(), 1, "{written:?}");
    let text = std::fs::read_to_string(&written[0]).unwrap();
    assert!(
        text.starts_with(sf_core::APP_NAME) && text.contains("Last "),
        "{text}"
    );
    assert_eq!(
        h.state().shell.status,
        format!("Wrote {}", written[0].display())
    );
    // the two buttons have their long tip on a middle press
    middle_tip(&mut h, "Copy diagnostics", "about:Copy diagnostics");
    middle_tip(
        &mut h,
        "Save diagnostics as a file",
        "about:Save diagnostics",
    );
}

#[test]
fn the_crash_note_of_the_last_run_is_shown_and_its_buttons_work() {
    let dir = scratch("note");
    let mut h = window(&dir, Some("Message: could not mesh"));
    h.get_by_label("The program stopped last time");
    h.get_by_label("Message: could not mesh");
    middle_tip(
        &mut h,
        "Copy diagnostics of the crash",
        "crash:Copy diagnostics",
    );
    middle_tip(&mut h, "Close the crash note", "crash:OK");
    let copied = click(&mut h, "Copy diagnostics of the crash");
    assert_eq!(copied.len(), 1);
    assert!(copied[0].starts_with(sf_core::APP_NAME));
    assert!(
        h.query_by_label("The program stopped last time").is_some(),
        "still open after the copy"
    );
    let _ = click(&mut h, "Close the crash note");
    assert!(h.state().shell.crash_note.is_none());
    assert!(h.query_by_label("The program stopped last time").is_none());
}
