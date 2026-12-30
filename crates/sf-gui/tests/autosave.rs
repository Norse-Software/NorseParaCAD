#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Autosave and crash recovery. The files are checked on the disk: a copy is in the recovery
//! folder after the interval (with exactly the document's model), not before, not again when
//! nothing changed, and gone after a save, a close and a normal exit; a copy half written when the
//! program stopped never spoils the last whole one; a program that still runs keeps its copies to
//! itself. A program that is killed (a real child process, SIGKILL) leaves copies that the next
//! start offers in the "Recover documents" window, and the buttons there get real clicks.

mod dialog_reach;

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::recovery::{self, Meta, Store};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A new process holds copies of every open file of this one until it has started its program,
/// the lock files of the recovery folders included, so a folder let go of in that moment still
/// looks locked (seen once in a full run: a copy "of a running program" was not offered). The
/// test that starts a child takes this for writing while it does; the others hold it for reading.
static SPAWNING: std::sync::RwLock<()> = std::sync::RwLock::new(());

fn no_spawning() -> std::sync::RwLockReadGuard<'static, ()> {
    SPAWNING
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-autosave-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A window with a session and one empty part, autosaving into `root` every `every`.
fn window(root: &Path, every: Duration) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.autosave_start(root.to_path_buf(), None);
    shell.autosave.every = every;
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

/// Step for a while (real time, as the interval is real time).
fn wait(h: &mut Harness<'static, App>, d: Duration) {
    let t = Instant::now();
    while t.elapsed() < d {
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
}

/// The files of this program's recovery folder, by name.
fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn folder(h: &Harness<'static, App>) -> PathBuf {
    h.state().shell.autosave.folder().unwrap().to_path_buf()
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(4);
}

/// The model of a `.sforge` file.
fn model_of(path: &Path) -> Value {
    Value::Object(sf_io::sforge::read(path, None).unwrap().model)
}

// ------------------------------------------------------------------ the files alone

fn meta(doc: &str, file: &str, size: u64) -> Meta {
    Meta {
        doc: doc.into(),
        title: format!("Title of {doc}"),
        kind: "part".into(),
        original: None,
        file: file.into(),
        size,
        saved_ms: recovery::now_ms(),
        generation: 1,
        version: "0".into(),
    }
}

/// A real, small document file to stand in for a copy.
fn plain_part(path: &Path) {
    let doc = sf_core::model::Document::new(sf_core::model::DocKind::Part);
    sf_io::sforge::write(path, &doc).unwrap();
}

/// Write a copy and its note into `dir` as autosave does.
fn put_copy(dir: &Path, doc: &str, generation: u64) -> PathBuf {
    let file = recovery::copy_name(doc, generation);
    let path = dir.join(&file);
    plain_part(&path);
    let mut m = meta(doc, &file, std::fs::metadata(&path).unwrap().len());
    m.generation = generation;
    recovery::commit(dir, &m).unwrap();
    path
}

#[test]
fn a_running_program_keeps_its_copies_and_a_stopped_one_is_offered_once() {
    let _quiet = no_spawning();
    let root = scratch("lock");
    let store = Store::create(&root).unwrap();
    put_copy(store.dir(), "doc1", 3);
    // a second program looks while the first runs: not offered, not touched
    let s = recovery::scan(&root, None);
    assert_eq!((s.found.len(), s.running), (0, 1));
    assert_eq!(
        files_in(store.dir()),
        ["doc1-g3.sforge", "doc1.json", "lock"]
    );
    // the first stops without cleaning up (its lock is let go, as at a crash)
    let dir = store.dir().to_path_buf();
    drop(store);
    let first = recovery::scan(&root, None);
    assert_eq!((first.found.len(), first.running), (1, 0));
    assert_eq!(first.found[0].meta.title, "Title of doc1");
    assert_eq!(first.found[0].copy, dir.join("doc1-g3.sforge"));
    // while that one offers it, a third program does not offer it too
    let other = recovery::scan(&root, None);
    assert_eq!((other.found.len(), other.running), (0, 1));
    drop(first);
    assert_eq!(recovery::scan(&root, None).found.len(), 1);
}

#[test]
fn a_copy_half_written_when_the_program_stopped_leaves_the_last_whole_one() {
    let _quiet = no_spawning();
    let root = scratch("half");
    let store = Store::create(&root).unwrap();
    let whole = put_copy(store.dir(), "doc1", 1);
    let bytes = std::fs::read(&whole).unwrap();
    // the next copy was being written (the temporary file of an atomic write) when it stopped
    std::fs::write(
        store.dir().join("doc1-g2.sforge.saving"),
        b"PK\x03\x04 half",
    )
    .unwrap();
    drop(store);
    let s = recovery::scan(&root, None);
    assert_eq!(s.found.len(), 1);
    assert!(s.skipped.is_empty(), "{:?}", s.skipped);
    assert_eq!(s.found[0].meta.generation, 1);
    assert_eq!(
        std::fs::read(&s.found[0].copy).unwrap(),
        bytes,
        "the whole copy, as it was"
    );
}

#[test]
fn a_damaged_or_missing_copy_is_skipped_with_the_reason() {
    let _quiet = no_spawning();
    let root = scratch("damaged");
    let store = Store::create(&root).unwrap();
    let dir = store.dir().to_path_buf();
    // a copy cut short after its note was written
    let short = put_copy(&dir, "doc1", 1);
    let len = std::fs::metadata(&short).unwrap().len();
    std::fs::write(&short, &std::fs::read(&short).unwrap()[..20]).unwrap();
    // a note whose copy is gone
    let gone = put_copy(&dir, "doc2", 1);
    std::fs::remove_file(gone).unwrap();
    // a note that is not one
    std::fs::write(dir.join("doc3.json"), b"{ not json").unwrap();
    // a copy of the right size that is not a document
    let wrong = dir.join(recovery::copy_name("doc4", 1));
    std::fs::write(&wrong, vec![b'x'; 300]).unwrap();
    recovery::commit(&dir, &meta("doc4", &recovery::copy_name("doc4", 1), 300)).unwrap();
    // only a copy that was being written
    std::fs::write(dir.join("doc5-g1.sforge.saving"), b"half").unwrap();
    // and one whole copy
    put_copy(&dir, "doc6", 1);
    drop(store);
    let s = recovery::scan(&root, None);
    assert_eq!(s.found.len(), 1);
    assert_eq!(s.found[0].meta.doc, "doc6");
    let why: Vec<String> = s
        .skipped
        .iter()
        .map(|k| format!("{}: {}", k.name, k.why))
        .collect();
    assert_eq!(
        why,
        [
            format!("Title of doc1: the copy is incomplete (20 of {len} bytes)"),
            "Title of doc2: the copy is missing".to_owned(),
            "doc3: its note is damaged, so it is not known what it is".to_owned(),
            why[3].clone(),
            "doc5: it was being written when the program stopped; nothing whole was kept"
                .to_owned(),
        ]
    );
    assert!(
        why[3].starts_with("Title of doc4: the copy cannot be read ("),
        "{}",
        why[3]
    );
}

#[test]
fn discard_removes_the_stopped_programs_folders_and_a_normal_end_its_own() {
    let _quiet = no_spawning();
    let root = scratch("discard");
    for _ in 0..2 {
        let store = Store::create(&root).unwrap();
        put_copy(store.dir(), "doc1", 1);
        drop(store);
        std::thread::sleep(Duration::from_millis(3));
    }
    let running = Store::create(&root).unwrap();
    put_copy(running.dir(), "doc1", 1);
    let mut s = recovery::scan(&root, None);
    assert_eq!(s.found.len(), 2);
    s.discard_all();
    drop(s);
    assert_eq!(files_in(&root).len(), 1, "only the running one is left");
    running.close();
    assert!(files_in(&root).is_empty());
    // a stopped program with nothing in its folder: the folder is cleared away by a look
    let empty = Store::create(&root).unwrap();
    drop(empty);
    assert!(recovery::scan(&root, None).found.is_empty());
    assert!(files_in(&root).is_empty());
}

#[test]
fn the_words_for_size_and_age() {
    let _quiet = no_spawning();
    assert_eq!(recovery::size_text(812), "812 bytes");
    assert_eq!(recovery::size_text(12_449), "12.4 kB");
    assert_eq!(recovery::size_text(3_100_000), "3.1 MB");
    let now = 10_000_000_000;
    assert_eq!(recovery::age_text(now - 5_000, now), "just now");
    assert_eq!(
        recovery::age_text(now - 4 * 60_000 - 59_000, now),
        "4 min ago"
    );
    assert_eq!(recovery::age_text(now - 2 * 3_600_000, now), "2 h ago");
    // from a day on: the date (UTC); 10_000_000_000 ms minus a day lands on
    assert_eq!(recovery::age_text(now - 86_400_000, now), "1970-04-25");
    assert_eq!(recovery::date_text(1_793_491_200), "2026-11-01");
}

#[test]
fn the_age_words_at_their_boundaries() {
    let _quiet = no_spawning();
    let now = 10_000_000_000;
    let at = |s: u64| recovery::age_text(now - s * 1000, now);
    assert_eq!(at(0), "just now");
    assert_eq!(at(9), "just now");
    assert_eq!(at(10), "10 s ago");
    assert_eq!(at(59), "59 s ago");
    assert_eq!(at(60), "1 min ago");
    assert_eq!(at(3599), "59 min ago");
    assert_eq!(at(3600), "1 h ago");
    assert_eq!(at(86_399), "23 h ago");
}

// ------------------------------------------------------------------ autosave in the window

#[test]
fn a_copy_is_made_after_the_interval_with_exactly_the_documents_model_and_only_after_a_change() {
    let _quiet = no_spawning();
    let root = scratch("interval");
    let mut h = window(&root, Duration::from_millis(1500));
    wait(&mut h, Duration::from_millis(400));
    assert!(
        h.state().shell.autosave.folder().is_none(),
        "nothing changed: nothing written"
    );
    assert!(
        !h.state().shell.docs[0].modified,
        "a new part has no changes"
    );
    // the time counts from the first frame that knows of the change
    // the clock starts before the change is made: the time the program counts from is later, so
    // a copy written before 1500 ms on this clock is a copy written too early, however slow the
    // frames are on a busy machine
    let changed_at = Instant::now();
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the change", |a| a.shell.docs[0].modified);
    wait(&mut h, Duration::from_millis(600));
    let writes = h.state().shell.autosave.writes;
    if changed_at.elapsed() < Duration::from_millis(1500) {
        assert_eq!(writes, 0, "not before the interval");
    }
    settle(&mut h, "the first autosave", |a| {
        a.shell.autosave.writes == 1
    });
    assert!(changed_at.elapsed() >= Duration::from_millis(1500));
    let dir = folder(&h);
    let files = files_in(&dir);
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(files.contains(&"lock".to_owned()));
    let id = h.state().shell.docs[0].id.clone().unwrap();
    let note: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{id}.json"))).unwrap()).unwrap();
    let copy = dir.join(note["file"].as_str().unwrap());
    assert_eq!(note["title"], "Part1");
    assert_eq!(note["original"], Value::Null);
    assert_eq!(note["size"], json!(std::fs::metadata(&copy).unwrap().len()));
    // the copy holds what the document holds now: compared with a copy the session writes
    let check = scratch("check").join("same.sforge");
    let r = call(
        &h,
        "document.save_copy",
        json!({"path": check.display().to_string()}),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(model_of(&copy), model_of(&check));
    // the user's document is still unsaved and has no file
    assert!(h.state().shell.docs[0].modified);
    assert!(h.state().shell.docs[0].path.is_none());
    // three intervals more with no change: no new copy
    wait(&mut h, Duration::from_millis(3 * 1500 + 300));
    assert_eq!(h.state().shell.autosave.writes, 1, "nothing changed since");
    // a change: one new copy, and the old one is gone
    change(&mut h, 0, "Cylinder");
    settle(&mut h, "the second autosave", |a| {
        a.shell.autosave.writes == 2
    });
    let files = files_in(&dir);
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(!files.contains(&note["file"].as_str().unwrap().to_owned()));
    let note2: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{id}.json"))).unwrap()).unwrap();
    assert!(note2["generation"].as_u64() > note["generation"].as_u64());
    let r = call(
        &h,
        "document.save_copy",
        json!({"path": check.display().to_string(), "overwrite": true}),
    );
    assert_eq!(r["ok"], true);
    assert_eq!(
        model_of(&dir.join(note2["file"].as_str().unwrap())),
        model_of(&check)
    );
}

#[test]
fn saving_closing_and_a_normal_exit_remove_the_copies() {
    let _quiet = no_spawning();
    let root = scratch("cleanup");
    let mut h = window(&root, Duration::from_millis(200));
    // a second document, so one can be closed and one saved
    call(&h, "part.new", json!({}));
    settle(&mut h, "the second part", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    change(&mut h, 0, "Box");
    change(&mut h, 1, "Box");
    settle(&mut h, "both copied", |a| a.shell.autosave.writes >= 2);
    let dir = folder(&h);
    let (a, b) = (
        h.state().shell.docs[0].id.clone().unwrap(),
        h.state().shell.docs[1].id.clone().unwrap(),
    );
    assert!(dir.join(format!("{a}.json")).exists() && dir.join(format!("{b}.json")).exists());
    // saved: its copy goes
    let saved = scratch("saved").join("kept.sforge");
    h.state_mut().shell.show_document(0);
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, saved.clone());
    settle(&mut h, "the save", |a| !a.shell.docs[0].modified);
    h.run_steps(3);
    assert!(!dir.join(format!("{a}.json")).exists(), "saved: no copy");
    assert!(
        files_in(&dir)
            .iter()
            .all(|f| !f.starts_with(&format!("{a}-g")))
    );
    assert!(saved.exists(), "the person's own file");
    // closed without saving: its copy goes
    let i = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.id.as_deref() == Some(b.as_str()))
        .unwrap();
    h.state_mut().shell.close_document(i, true);
    settle(&mut h, "the close", |a| {
        !a.shell
            .docs
            .iter()
            .any(|d| d.id.as_deref() == Some(b.as_str()))
    });
    h.run_steps(3);
    assert_eq!(files_in(&dir), ["lock"]);
    // a change again, then File > Exit and Don't save: the whole folder goes
    change(&mut h, 0, "Sphere");
    settle(&mut h, "a copy", |a| a.shell.autosave.writes >= 3);
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(2);
    press(&mut h, "Exit");
    press(&mut h, sf_gui::quitprompt::DONT_SAVE);
    assert!(h.state().shell.quit);
    h.run_steps(2);
    assert!(!dir.exists(), "a normal exit leaves no copies");
    assert!(files_in(&root).is_empty());
}

#[test]
fn the_off_switch_in_the_settings_window_stops_the_copies_and_removes_them() {
    let _quiet = no_spawning();
    let root = scratch("off");
    let file = root.join("settings").join(sf_gui::autosave::SETTINGS_FILE);
    let mut h = window(&root, Duration::from_millis(200));
    h.state_mut().shell.autosave.load_settings(&file);
    h.state_mut().shell.autosave.every = Duration::from_millis(200);
    change(&mut h, 0, "Box");
    settle(&mut h, "a copy", |a| a.shell.autosave.writes == 1);
    let dir = folder(&h);
    h.state_mut().shell.settings_open = true;
    h.run_steps(6);
    // (the Settings window scrolls its body: the switch is scrolled into sight first)
    dialog_reach::reach_in(
        &mut h,
        egui::Id::new("Settings"),
        Some(Role::CheckBox),
        "Autosave for recovery",
    );
    h.get_by_role_and_label(Role::CheckBox, "Autosave for recovery")
        .click();
    h.run_steps(4);
    assert!(!h.state().shell.autosave.on);
    assert!(!dir.exists(), "turned off: the copies go");
    change(&mut h, 0, "Cylinder");
    wait(&mut h, Duration::from_millis(800));
    assert_eq!(
        h.state().shell.autosave.writes,
        1,
        "and no new ones are made"
    );
    // the choice is kept for the next start
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["on"], false);
    let mut fresh = sf_gui::autosave::Autosave::default();
    assert!(fresh.on);
    assert_eq!(fresh.minutes(), sf_gui::autosave::DEFAULT_MINUTES);
    fresh.load_settings(&file);
    assert!(!fresh.on);
    // the interval: written as whole minutes, read back
    std::fs::write(&file, br#"{"on": true, "minutes": 7}"#).unwrap();
    fresh.load_settings(&file);
    assert_eq!((fresh.on, fresh.minutes()), (true, 7));
    std::fs::write(&file, b"damaged").unwrap();
    let mut d = sf_gui::autosave::Autosave::default();
    d.load_settings(&file);
    assert_eq!(
        (d.on, d.minutes()),
        (true, 2),
        "a damaged file: the defaults"
    );
}

// ------------------------------------------------------------------ recovering

/// A program that stopped with `n` unsaved parts (one with a file of its own when `with_file`
/// is given), its copies in `root`. Gives the number of features of each, in order.
fn stopped_program(root: &Path, with_file: Option<&Path>) -> Vec<usize> {
    let mut h = window(root, Duration::from_millis(150));
    call(&h, "part.new", json!({}));
    settle(&mut h, "the second part", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    if let Some(f) = with_file {
        h.state_mut().shell.show_document(1);
        h.state_mut()
            .shell
            .file_picked(Purpose::SaveAs, f.to_path_buf());
        settle(&mut h, "the file", |a| a.shell.docs[1].path.is_some());
    }
    change(&mut h, 0, "Box");
    change(&mut h, 1, "Box");
    change(&mut h, 1, "Cylinder");
    settle(&mut h, "the copies", |a| a.shell.autosave.writes >= 2);
    wait(&mut h, Duration::from_millis(500));
    settle(&mut h, "the copies of the last changes", |a| {
        !a.shell.autosave.running
    });
    let nodes = h.state().shell.docs.iter().map(|d| d.nodes.len()).collect();
    // the program "crashes": no Exit, no clean-up; its lock is let go as the process would
    drop(h);
    nodes
}

/// A window at the next start, with what the stopped program left.
fn next_start(root: &Path) -> Harness<'static, App> {
    let mut h = window(root, Duration::from_secs(600));
    h.run_steps(4);
    h
}

fn open_titles(h: &Harness<'static, App>) -> Vec<String> {
    h.state()
        .shell
        .docs
        .iter()
        .filter(|d| d.id.is_some())
        .map(|d| d.title.clone())
        .collect()
}

#[test]
fn recover_all_opens_the_copies_with_unsaved_changes_and_exit_asks_about_them() {
    let _quiet = no_spawning();
    let root = scratch("recover-all");
    let own = scratch("own-file").join("Mine.sforge");
    let nodes = stopped_program(&root, Some(&own));
    let own_before = std::fs::read(&own).unwrap();
    let mut h = next_start(&root);
    h.get_by_label("The program stopped last time without saving these documents. Autosave kept copies of them:");
    h.get_by_label("Part1 (no file yet)");
    h.get_by_label_contains("Mine.sforge - Recovered from: ");
    assert_eq!(h.query_all_by_label("just now").count(), 2);
    assert_eq!(
        h.query_all_by_label_contains(" kB").count()
            + h.query_all_by_label_contains(" bytes").count(),
        2
    );
    press(&mut h, "Recover all");
    assert!(
        h.query_by_label(sf_gui::autosave::RECOVER_TITLE).is_none(),
        "the window goes"
    );
    settle(&mut h, "the two documents", |a| {
        a.shell
            .docs
            .iter()
            .filter(|d| d.id.is_some() && d.modified)
            .count()
            == 2
    });
    h.run_steps(3);
    // no recovered document has a file; they have distinct names, and none is called after the
    // file it was a copy of
    {
        let docs = &h.state().shell.docs;
        assert!(
            docs.iter()
                .filter(|d| d.id.is_some())
                .all(|d| d.path.is_none()),
            "a recovered document has no file"
        );
        let mut titles: Vec<&str> = docs
            .iter()
            .filter(|d| d.modified)
            .map(|d| d.title.as_str())
            .collect();
        titles.sort_unstable();
        assert_eq!(titles, ["Untitled (recovered 2)", "Untitled (recovered)"]);
    }
    let mine = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| {
            d.id.as_ref()
                .and_then(|id| h.state().shell.autosave.recovered.get(id))
                .is_some_and(|r| r.original.as_deref() == Some(own.to_str().unwrap()))
        })
        .expect("one of them was a copy of the person's file");
    let other = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.modified && d.id.is_some())
        .into_iter()
        .chain(
            h.state()
                .shell
                .docs
                .iter()
                .rposition(|d| d.modified && d.id.is_some()),
        )
        .find(|i| *i != mine)
        .expect("the other recovered document");
    // as they were: the same features in each (a tab gets its tree when it is shown)
    for (i, want) in [(mine, nodes[1]), (other, nodes[0])] {
        h.state_mut().shell.show_document(i);
        settle(&mut h, "the features, as they were", |a| {
            a.shell.docs[i].nodes.len() == want
        });
    }
    assert_eq!(
        std::fs::read(&own).unwrap(),
        own_before,
        "the person's file is not written"
    );
    // the stopped program's old copies are gone; only this program's own folder can be there
    settle(&mut h, "the old copies are removed", |a| {
        recovery::scan(&root, a.shell.autosave.folder())
            .found
            .is_empty()
    });
    // Save on the recovered document asks for a file name (Save As) and writes nothing
    h.state_mut().shell.show_document(mine);
    h.run_steps(2);
    assert!(h.state().shell.picking.is_none());
    // a real click on the first Save button (the quick-access bar)
    h.query_all_by_role_and_label(Role::Button, "Save")
        .next()
        .expect("a Save button")
        .click();
    h.run_steps(4);
    let picking = h.state().shell.picking.as_ref();
    assert!(
        picking.is_some_and(|p| p.purpose == Purpose::SaveAs),
        "Save opens the Save As dialog"
    );
    assert!(h.state().shell.docs[mine].modified, "still unsaved");
    assert_eq!(
        std::fs::read(&own).unwrap(),
        own_before,
        "Save did not write the original file"
    );
    // a name chosen on purpose: the document is saved there, and it is an ordinary one now
    let chosen = scratch("recover-save-as").join("Chosen.sforge");
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, chosen.clone());
    h.state_mut().shell.picking = None;
    settle(&mut h, "the save", |a| !a.shell.docs[mine].modified);
    assert!(chosen.exists());
    assert_eq!(h.state().shell.docs[mine].title, "Chosen.sforge");
    assert_eq!(std::fs::read(&own).unwrap(), own_before);
    // and File > Exit asks about the other one
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(2);
    press(&mut h, "Exit");
    assert!(
        h.query_by_label_contains("Save changes to Untitled (recovered")
            .is_some(),
        "a recovered document that is not saved is asked about"
    );
    assert!(!h.state().shell.quit);
}

#[test]
fn the_old_copy_stays_until_the_recovered_document_has_a_copy_of_its_own() {
    let _quiet = no_spawning();
    let root = scratch("recover-keeps-old");
    stopped_program(&root, None);
    let mut h = next_start(&root);
    // autosave is held off, so the moment between "the document is open" and "it has its own
    // copy" lasts as long as this test wants
    h.state_mut().shell.autosave.on = false;
    press(&mut h, "Recover all");
    settle(&mut h, "the two documents", |a| {
        a.shell
            .docs
            .iter()
            .filter(|d| d.id.is_some() && d.modified)
            .count()
            == 2
            && a.shell.autosave.old_copies.len() == 2
    });
    h.run_steps(10);
    let old: Vec<PathBuf> = h
        .state()
        .shell
        .autosave
        .old_copies
        .iter()
        .map(|(_, f, _)| f.copy.clone())
        .collect();
    assert_eq!(old.len(), 2);
    for c in &old {
        assert!(
            c.exists(),
            "the old copy {} went before the new document had a copy",
            c.display()
        );
    }
    assert_eq!(h.state().shell.autosave.writes, 0);
    // now the new copies are written; the old ones go after them, not before
    h.state_mut().shell.autosave.on = true;
    settle(&mut h, "the two new copies", |a| {
        a.shell.autosave.writes >= 2
    });
    settle(&mut h, "the old copies are removed", |a| {
        a.shell.autosave.old_copies.is_empty()
    });
    let own = folder(&h);
    for id in h
        .state()
        .shell
        .docs
        .iter()
        .filter(|d| d.modified)
        .filter_map(|d| d.id.clone())
        .collect::<Vec<_>>()
    {
        assert!(
            own.join(format!("{id}.json")).exists(),
            "the new copy of {id} is there"
        );
    }
    for c in &old {
        assert!(!c.exists(), "the old copy {} is removed after", c.display());
        assert!(
            !c.parent().unwrap().exists(),
            "and so is the stopped program's folder"
        );
    }
}

#[test]
fn recover_selected_opens_the_ticked_one_and_throws_the_other_away() {
    let _quiet = no_spawning();
    let root = scratch("recover-some");
    stopped_program(&root, None);
    let mut h = next_start(&root);
    let before = open_titles(&h).len();
    h.get_by_role_and_label(Role::CheckBox, "Recover Part1")
        .click();
    h.run_steps(3);
    press(&mut h, "Recover selected");
    settle(&mut h, "one recovered document", |a| {
        a.shell
            .docs
            .iter()
            .filter(|d| d.id.is_some() && d.modified)
            .count()
            == 1
    });
    h.run_steps(4);
    assert_eq!(open_titles(&h).len(), before + 1);
    settle(&mut h, "nothing left to offer", |a| {
        recovery::scan(&root, a.shell.autosave.folder())
            .found
            .is_empty()
            && recovery::scan(&root, a.shell.autosave.folder())
                .skipped
                .is_empty()
    });
}

#[test]
fn a_copy_that_cannot_be_opened_is_kept_for_the_next_start_and_the_unticked_one_is_not() {
    let _quiet = no_spawning();
    let root = scratch("recover-fails");
    stopped_program(&root, None);
    let mut h = next_start(&root);
    // Part1 is ticked, Part2 is not; Part1's copy goes bad after it was offered
    h.get_by_role_and_label(Role::CheckBox, "Recover Part2")
        .click();
    h.run_steps(3);
    let copy = h
        .state()
        .shell
        .autosave
        .recover
        .as_ref()
        .unwrap()
        .scan
        .found
        .iter()
        .find(|f| f.meta.title == "Part1")
        .unwrap()
        .copy
        .clone();
    std::fs::write(&copy, b"no longer a document").unwrap();
    press(&mut h, "Recover selected");
    settle(&mut h, "the answer", |a| a.shell.autosave.recover.is_none());
    assert!(
        h.state()
            .shell
            .autosave
            .note
            .contains("Could not recover: Part1"),
        "{}",
        h.state().shell.autosave.note
    );
    drop(h);
    // the next start offers the one that failed (now skipped as damaged), not the one left out
    let s = recovery::scan(&root, None);
    let named: Vec<String> = s
        .found
        .iter()
        .map(|f| f.meta.title.clone())
        .chain(s.skipped.iter().map(|k| k.name.clone()))
        .collect();
    assert_eq!(named, ["Part1"], "{:?} {:?}", s.found, s.skipped);
}

#[test]
fn discard_throws_every_copy_away_and_opens_nothing() {
    let _quiet = no_spawning();
    let root = scratch("recover-discard");
    stopped_program(&root, None);
    let mut h = next_start(&root);
    let before = open_titles(&h);
    // nothing ticked: Recover selected is grey
    for name in ["Recover Part1", "Recover Part2"] {
        h.get_by_role_and_label(Role::CheckBox, name).click();
        h.run_steps(2);
    }
    assert!(
        h.get_by_role_and_label(Role::Button, "Recover selected")
            .accesskit_node()
            .is_disabled()
    );
    press(&mut h, "Discard");
    h.run_steps(3);
    assert_eq!(open_titles(&h), before);
    assert!(files_in(&root).is_empty(), "{:?}", files_in(&root));
}

#[test]
fn a_damaged_copy_is_named_in_the_window_and_the_rest_is_offered() {
    let _quiet = no_spawning();
    let root = scratch("recover-damaged");
    stopped_program(&root, None);
    let s = recovery::scan(&root, None);
    let bad = s
        .found
        .iter()
        .find(|f| f.meta.title == "Part2")
        .unwrap()
        .copy
        .clone();
    drop(s);
    std::fs::write(&bad, b"PK broken").unwrap();
    let mut h = next_start(&root);
    h.get_by_label_contains("Skipped Part2: the copy is incomplete (9 of ");
    h.get_by_label("Part1 (no file yet)");
    assert!(h.query_by_label("Part2 (no file yet)").is_none());
    press(&mut h, "Recover all");
    settle(&mut h, "the whole one", |a| {
        a.shell
            .docs
            .iter()
            .filter(|d| d.id.is_some() && d.modified)
            .count()
            == 1
    });
}

#[test]
fn the_new_buttons_have_a_long_tip_on_a_middle_press() {
    let _quiet = no_spawning();
    let root = scratch("recover-tips");
    stopped_program(&root, None);
    let mut h = next_start(&root);
    let mut targets = vec![
        (Role::Button, "Recover all", "recover:Recover all"),
        (Role::Button, "Recover selected", "recover:Recover selected"),
        (Role::Button, "Discard", "recover:Discard"),
        (Role::CheckBox, "Recover Part1", "recover:Pick"),
    ];
    let check = |h: &mut Harness<'static, App>, role: Role, name: &str, key: &str| {
        // (the Settings window scrolls its body: the control is scrolled into sight first)
        h.get_by_role_and_label(role, name).scroll_to_me();
        h.run_steps(10);
        let at = h.get_by_role_and_label(role, name).rect().center();
        h.hover_at(at);
        h.run_steps(3);
        let (short, long) = sf_gui::tips::tip(key).unwrap();
        assert!(long.len() <= 330);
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
    };
    for (role, name, key) in targets.drain(..) {
        check(&mut h, role, name, key);
    }
    assert!(
        h.query_by_label(sf_gui::autosave::RECOVER_TITLE).is_some(),
        "nothing was pressed"
    );
    press(&mut h, "Discard");
    // the two settings
    h.state_mut().shell.settings_open = true;
    h.run_steps(6);
    check(
        &mut h,
        Role::CheckBox,
        "Autosave for recovery",
        "settings:Autosave",
    );
    check(
        &mut h,
        Role::Slider,
        "Minutes between autosaves",
        "settings:Autosave minutes",
    );
}

// ------------------------------------------------------------------ a real crash

const CHILD: &str = "SF_AUTOSAVE_TEST_CHILD";

/// Run only as the child of `a_killed_program_leaves_copies_that_the_next_start_recovers`: a
/// window with a change that autosaves, says so, and waits to be killed.
#[test]
fn child_process_that_autosaves_and_waits_to_be_killed() {
    let Some(root) = std::env::var_os(CHILD) else {
        return;
    };
    let root = PathBuf::from(root);
    // never outlive the test that started this: it holds the files (and whatever its parent
    // passed down), so it goes when the parent goes, and after two minutes in any case
    let parent = std::os::unix::process::parent_id();
    let started = Instant::now();
    let orphaned = move || {
        std::os::unix::process::parent_id() != parent
            || started.elapsed() > Duration::from_secs(120)
    };
    let mut h = window(&root, Duration::from_millis(200));
    change(&mut h, 0, "Box");
    change(&mut h, 0, "Cylinder");
    settle(&mut h, "the copy", |a| {
        a.shell.autosave.writes >= 1 && !a.shell.autosave.running
    });
    wait(&mut h, Duration::from_millis(500));
    println!("AUTOSAVED {}", h.state().shell.docs[0].nodes.len());
    // the parent kills this process
    while !orphaned() {
        std::thread::sleep(Duration::from_millis(50));
        h.step();
    }
    std::process::exit(3);
}

/// Kills the child when the test ends in any way (a failed assert included).
struct KillOnDrop(std::process::Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_killed_program_leaves_copies_that_the_next_start_recovers() {
    let root = scratch("killed");
    let spawning = SPAWNING
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "child_process_that_autosaves_and_waits_to_be_killed",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, &root)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    drop(spawning);
    let mut child = KillOnDrop(child);
    let out = std::io::BufReader::new(child.0.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in out.lines().map_while(Result::ok) {
            if let Some(n) = line.strip_prefix("AUTOSAVED ") {
                let _ = tx.send(n.trim().parse::<usize>().unwrap());
            }
        }
    });
    let nodes = rx
        .recv_timeout(Duration::from_secs(240))
        .expect("the child autosaved");
    // while it runs, its copies are its own
    let s = recovery::scan(&root, None);
    assert_eq!((s.found.len(), s.running), (0, 1));
    drop(s);
    child.0.kill().unwrap();
    let status = child.0.wait().unwrap();
    assert!(!status.success(), "it was killed");
    // the next start offers what it left, and recovers it as it was
    let mut h = next_start(&root);
    h.get_by_label("Part1 (no file yet)");
    press(&mut h, "Recover all");
    settle(&mut h, "the recovered document", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.is_some() && d.modified && d.nodes.len() == nodes)
    });
    settle(&mut h, "the killed program's folder is gone", |a| {
        recovery::scan(&root, a.shell.autosave.folder())
            .found
            .is_empty()
    });
}
