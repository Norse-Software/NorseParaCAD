//! Autosave and crash recovery, the window's side (the files are `recovery.rs`).
//!
//! Every few minutes (two at first; Settings > Saving changes it or turns it off) each document
//! with changes that are not saved, and that changed since the last autosave, is copied into this
//! program's recovery folder. Nothing is written next to the person's own file and their file is
//! never written. The copy is taken on the session's thread (a clone of the document, which is
//! quick) and written on a worker thread that `Live::drop` waits for, like a command's, so the
//! window does not wait for the disk and nothing is written while the program shuts the geometry
//! library down. A document that is saved or closed has its copy removed at once, and a normal
//! exit removes the whole folder.
//!
//! At the next start, copies left by a program that stopped (a crash, a kill, a power cut) are
//! offered in the "Recover documents" window: Recover all, Recover selected, or Discard. A
//! recovered document opens with unsaved changes and with NO file, called "Untitled (recovered)"
//! (or "Untitled (recovered 2)" for the next one): Save asks for a file name, so the file it was a
//! copy of is never overwritten by accident, and File > Exit asks about it. The window says where
//! the original was ("Recovered from: ..."), and autosave keeps copying the document (with that
//! original in the note) until it is saved.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::recovery::{self, Meta, Scan, Store};
use crate::shell::Shell;

/// The interval at first.
pub const DEFAULT_MINUTES: u32 = 2;
/// The settings file of autosave, in the settings folder.
pub const SETTINGS_FILE: &str = "autosave.json";
/// The title of the window that offers the copies.
pub const RECOVER_TITLE: &str = "Recover documents";

/// The purpose line of the Recover documents window.
pub const RECOVER_PURPOSE: &str = "Bring back the work autosave kept.";

/// What a worker says about one document.
#[derive(Debug)]
enum Outcome {
    Saved {
        doc: String,
        generation: u64,
    },
    Failed {
        doc: String,
        why: String,
    },
    /// The worker has done all it was given.
    Finished,
}

/// The state of autosave in the window.
pub struct Autosave {
    /// Copies are made.
    pub on: bool,
    /// How often.
    pub every: Duration,
    /// The recovery folder; nothing is written while it is not set (tests, `--no-settings`).
    pub root: Option<PathBuf>,
    /// Where the two settings above are kept.
    pub settings_file: Option<PathBuf>,
    store: Option<Store>,
    /// When the time to the next autosave began (the last one, or the first change after none).
    last: Instant,
    /// A worker is writing.
    pub running: bool,
    tx: Sender<Outcome>,
    rx: Receiver<Outcome>,
    /// The generation each document's copy in the folder has.
    kept: HashMap<String, u64>,
    /// Held while a copy is written or removed; `true` once the program is closing (no more
    /// copies are written then).
    guard: Arc<Mutex<bool>>,
    /// The last problem, for the status bar and the diagnostics.
    pub note: String,
    /// How many copies were written since the start.
    pub writes: u64,
    saved_settings: (bool, Duration),
    /// The copies of programs that stopped, while the person decides (and while the answers to
    /// a recovery come in).
    pub recover: Option<Recover>,
    /// Recovered documents that have no file yet, by the session's id.
    pub recovered: HashMap<String, RecoveredDoc>,
    /// How many documents were recovered in this run (they are numbered in order).
    recovered_count: usize,
    /// Old copies (of a stopped program) of documents that are open again now, by the new
    /// document's id. Each stays until the recovered document has a copy of its own in this
    /// program's folder (or is saved or closed), so there is never a moment with no copy. The
    /// flag is set once the document has been seen open with unsaved changes.
    pub old_copies: Vec<(String, recovery::Found, bool)>,
    /// The stopped programs' folders while `old_copies` is not empty: still claimed, and removed
    /// with everything in them when the last old copy goes (unless a copy could not be opened).
    leftover: Option<(Scan, bool)>,
}

/// A recovered document that still has no file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveredDoc {
    /// Its number among the recovered documents of this run (1 is the first).
    pub number: usize,
    /// The file it was a copy of, if it had one.
    pub original: Option<String>,
}

impl RecoveredDoc {
    /// The tab's name: `Untitled (recovered)`, `Untitled (recovered 2)`.
    pub fn title(&self) -> String {
        if self.number <= 1 {
            "Untitled (recovered)".to_owned()
        } else {
            format!("Untitled (recovered {})", self.number)
        }
    }
}

impl Default for Autosave {
    fn default() -> Self {
        let (tx, rx) = channel();
        let every = Duration::from_secs(u64::from(DEFAULT_MINUTES) * 60);
        Autosave {
            on: true,
            every,
            root: None,
            settings_file: None,
            store: None,
            last: Instant::now(),
            running: false,
            tx,
            rx,
            kept: HashMap::new(),
            guard: Arc::new(Mutex::new(false)),
            note: String::new(),
            writes: 0,
            saved_settings: (true, every),
            recover: None,
            recovered: HashMap::new(),
            recovered_count: 0,
            old_copies: Vec::new(),
            leftover: None,
        }
    }
}

/// The "Recover documents" window's state.
pub struct Recover {
    pub scan: Scan,
    /// Which of `scan.found` are ticked.
    pub picked: Vec<bool>,
    /// Copies to be opened, in order, with the file each belonged to: the first is with the
    /// session now (one at a time, so each answer is known to be about it).
    pub sent: Vec<(PathBuf, Option<String>)>,
    /// Copies that could not be opened (kept for the next start).
    pub failed: Vec<String>,
    /// The person has answered (the window is gone; answers may still come).
    pub answered: bool,
}

impl Autosave {
    /// This program's folder, if it has one yet.
    pub fn folder(&self) -> Option<&Path> {
        self.store.as_ref().map(Store::dir)
    }

    /// How many documents have a copy in the folder now.
    pub fn kept_count(&self) -> usize {
        self.kept.len()
    }

    /// The minutes between copies, as the setting shows them.
    pub fn minutes(&self) -> u32 {
        u32::try_from(self.every.as_secs() / 60)
            .unwrap_or(u32::MAX)
            .max(1)
    }

    /// Read the settings of autosave from `file` (a missing or damaged file means the defaults).
    pub fn load_settings(&mut self, file: &Path) {
        if let Some(v) = std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            if let Some(on) = v.get("on").and_then(Value::as_bool) {
                self.on = on;
            }
            if let Some(m) = v.get("minutes").and_then(Value::as_u64) {
                self.every = Duration::from_secs(m.clamp(1, 60) * 60);
            }
        }
        self.settings_file = Some(file.to_path_buf());
        self.saved_settings = (self.on, self.every);
    }

    /// Write the settings when they changed.
    fn remember_settings(&mut self) {
        let now = (self.on, self.every);
        if now == self.saved_settings {
            return;
        }
        self.saved_settings = now;
        if let Some(file) = &self.settings_file {
            if let Some(d) = file.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let text = json!({"on": self.on, "minutes": self.minutes()}).to_string();
            let _ = recovery::write_atomically(file, text.as_bytes());
        }
    }

    /// Remove every copy of this program (autosave turned off, or the program closes): the lock
    /// is waited for, so a copy being written finishes first and none is written after.
    fn clear(&mut self, closing: bool) {
        let mut g = self
            .guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if closing {
            *g = true;
        }
        if let Some(store) = self.store.take() {
            store.close();
        }
        self.kept.clear();
    }
}

impl Shell {
    /// At the start: where the copies go, the settings of autosave, and the copies of programs
    /// that stopped (offered in the "Recover documents" window when there are any).
    pub fn autosave_start(&mut self, root: PathBuf, settings_file: Option<&Path>) {
        if let Some(f) = settings_file {
            self.autosave.load_settings(f);
        }
        let scan = recovery::scan(&root, None);
        self.autosave.root = Some(root);
        if !scan.found.is_empty() || !scan.skipped.is_empty() {
            let picked = vec![true; scan.found.len()];
            self.autosave.recover = Some(Recover {
                scan,
                picked,
                sent: Vec::new(),
                failed: Vec::new(),
                answered: false,
            });
        }
    }

    /// The program ends normally (File > Exit, the window closed, `--exit-after`): this
    /// program's copies are removed and no more are written.
    pub fn autosave_finish(&mut self) {
        // the person has answered for every document by now: the old copies kept while the
        // recovered documents waited for their own are of no use any more
        for (_, f, _) in self.autosave.old_copies.drain(..) {
            f.remove();
        }
        if let Some((mut scan, true)) = self.autosave.leftover.take() {
            scan.discard_all();
        }
        self.autosave.clear(true);
    }

    /// Have the next `autosave_tick` write the copies of documents with changes at once (the
    /// graphics memory is full and the program may have to stop). Does nothing when autosave is
    /// off or the program has no session.
    pub fn autosave_now(&mut self) {
        if let Some(t) = Instant::now().checked_sub(self.autosave.every) {
            self.autosave.last = t;
        }
    }

    /// Each frame: take what the worker said, remove the copies of documents that were saved or
    /// closed, and start the next autosave when its time has come. Quick: no file is written here.
    pub fn autosave_tick(&mut self, ctx: &egui::Context) {
        self.autosave.remember_settings();
        while let Ok(o) = self.autosave.rx.try_recv() {
            match o {
                Outcome::Saved { doc, generation } => {
                    // the recovered document has a copy of its own now: the old one can go
                    self.autosave.old_copies.retain(|(id, f, _)| {
                        if *id == doc {
                            f.remove();
                            false
                        } else {
                            true
                        }
                    });
                    self.autosave.kept.insert(doc, generation);
                    self.autosave.writes += 1;
                }
                Outcome::Failed { doc, why } => {
                    let title = self
                        .docs
                        .iter()
                        .find(|d| d.id.as_deref() == Some(doc.as_str()))
                        .map_or(doc, |d| d.title.clone());
                    self.autosave.note = format!("Autosave of {title} failed: {why}");
                    self.status.clone_from(&self.autosave.note);
                }
                Outcome::Finished => self.autosave.running = false,
            }
        }
        if !self.autosave.on {
            if self.autosave.store.is_some() {
                self.autosave.clear(false);
            }
            return;
        }
        self.old_copies_settle();
        // a document saved or closed: its copy goes (unless a copy is being written just now:
        // then in a later frame)
        let gone: Vec<String> = self
            .autosave
            .kept
            .keys()
            .filter(|id| {
                !self
                    .docs
                    .iter()
                    .any(|d| d.id.as_deref() == Some(id.as_str()) && d.modified)
            })
            .cloned()
            .collect();
        if !gone.is_empty()
            && let Ok(g) = self.autosave.guard.try_lock()
            && !*g
            && let Some(dir) = self.autosave.store.as_ref().map(|s| s.dir().to_path_buf())
        {
            for id in gone {
                recovery::forget(&dir, &id);
                self.autosave.kept.remove(&id);
            }
        }
        let changed: Vec<(String, String, String, Option<String>)> = self
            .docs
            .iter()
            .filter(|d| d.session && d.modified)
            .filter_map(|d| {
                let kind = d.session_kind.map_or("part", |k| k.as_str()).to_owned();
                let original = d.path.clone().or_else(|| {
                    self.autosave
                        .recovered
                        .get(d.id.as_deref()?)
                        .and_then(|r| r.original.clone())
                });
                Some((d.id.clone()?, d.title.clone(), kind, original))
            })
            .collect();
        if changed.is_empty() {
            // the time to the first copy starts with the first change
            self.autosave.last = Instant::now();
            return;
        }
        let Some(root) = self.autosave.root.clone() else {
            return;
        };
        if self.autosave.running || self.live.is_none() {
            return;
        }
        let waited = self.autosave.last.elapsed();
        if waited < self.autosave.every {
            ctx.request_repaint_after(self.autosave.every - waited);
            return;
        }
        if self.autosave.store.is_none() {
            match Store::create(&root) {
                Ok(s) => self.autosave.store = Some(s),
                Err(e) => {
                    self.autosave.note = format!("Autosave cannot use {}: {e}", root.display());
                    self.autosave.last = Instant::now();
                    return;
                }
            }
        }
        let Some(dir) = self.autosave.store.as_ref().map(|s| s.dir().to_path_buf()) else {
            return;
        };
        self.autosave.last = Instant::now();
        self.autosave.running = true;
        let jobs: Vec<Job> = changed
            .into_iter()
            .map(|(doc, title, kind, original)| Job {
                known: self.autosave.kept.get(&doc).copied(),
                doc,
                title,
                kind,
                original,
            })
            .collect();
        let tx = self.autosave.tx.clone();
        let guard = Arc::clone(&self.autosave.guard);
        if let Some(live) = &self.live {
            live.background(move |host| write_copies(host, &dir, jobs, &guard, &tx));
        }
    }

    /// The "Recover documents" window, while the copies of a stopped program wait for an answer.
    pub fn recover_ui(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.autosave.recover.take() else {
            return;
        };
        if r.answered {
            self.autosave.recover = Some(r);
            return;
        }
        let now = recovery::now_ms();
        let (mut all, mut some, mut discard) = (false, false, false);
        let crash = self.crash_note.clone();
        let head = crate::dialogshell::Head::new(RECOVER_TITLE).purpose(Some(RECOVER_PURPOSE));
        crate::dialogshell::show(
            ctx,
            egui::Id::new("recover-documents"),
            self.centred(egui::Window::new(RECOVER_TITLE))
                .resizable(false),
            &head,
            |ui| {
                if let Some(c) = &crash {
                    ui.label(RichText::new("The program stopped last time:").strong());
                    ui.label(RichText::new(c.as_str()).monospace());
                    ui.add_space(crate::theme::space::MD);
                }
                if r.scan.found.is_empty() {
                    ui.label("The program stopped last time, and nothing of it can be recovered.");
                } else {
                    ui.label(
                        "The program stopped last time without saving these documents. \
                         Autosave kept copies of them:",
                    );
                }
                egui::Grid::new("recover-list")
                    .num_columns(4)
                    .spacing(egui::vec2(crate::theme::space::LG, crate::theme::space::SM))
                    .show(ui, |ui| {
                        if !r.scan.found.is_empty() {
                            ui.label("");
                            ui.label(RichText::new("Name").strong());
                            ui.label(RichText::new("Saved").strong());
                            ui.label(RichText::new("Size").strong());
                            ui.end_row();
                        }
                        for (i, f) in r.scan.found.iter().enumerate() {
                            let name = f.meta.title.clone();
                            let c = crate::theme::paint::checkbox(ui, &mut r.picked[i], "");
                            let on = r.picked[i];
                            c.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::Checkbox,
                                    true,
                                    on,
                                    format!("Recover {name}"),
                                )
                            });
                            crate::tips::on(c, "recover:Pick", "Recover this one", None);
                            let shown = match &f.meta.original {
                                Some(o) => format!(
                                    "{name} - Recovered from: {}",
                                    crate::diagnostics::tidy(o)
                                ),
                                None => format!("{name} (no file yet)"),
                            };
                            ui.label(shown);
                            ui.label(recovery::age_text(f.meta.saved_ms, now));
                            ui.label(recovery::size_text(f.meta.size));
                            ui.end_row();
                        }
                    });
                for s in &r.scan.skipped {
                    ui.label(
                        RichText::new(format!("Skipped {}: {}.", s.name, s.why))
                            .color(ui.visuals().warn_fg_color),
                    );
                }
                // Recover all is the primary (grey when there is nothing to recover)
                crate::dialogshell::footer(ui, None, |ui| {
                    let any = !r.scan.found.is_empty();
                    let picked = r.picked.iter().any(|p| *p);
                    let button =
                        |ui: &mut egui::Ui, text: &str, key: &str, on: bool, main: bool| -> bool {
                            let b = if main {
                                crate::dialogshell::primary_button(ui, text, on)
                            } else {
                                crate::dialogshell::secondary_button(ui, text, on)
                            };
                            let why = (!on).then_some("Nothing is ticked.");
                            crate::tips::on(b, key, text, why).clicked()
                        };
                    all = button(ui, "Recover all", "recover:Recover all", any, true);
                    some = button(
                        ui,
                        "Recover selected",
                        "recover:Recover selected",
                        picked,
                        false,
                    );
                    discard = button(ui, "Discard", "recover:Discard", true, false);
                });
            },
        );
        if all {
            r.picked.iter_mut().for_each(|p| *p = true);
        }
        if all || some {
            let picked: Vec<(PathBuf, Option<String>)> = r
                .scan
                .found
                .iter()
                .zip(&r.picked)
                .filter(|(_, p)| **p)
                .map(|(f, _)| (f.copy.clone(), f.meta.original.clone()))
                .collect();
            // the ones not ticked are thrown away now
            for (f, p) in r.scan.found.iter().zip(&r.picked) {
                if !*p {
                    f.remove();
                }
            }
            r.answered = true;
            let n = picked.len();
            r.sent = picked;
            self.autosave.recover = Some(r);
            self.crash_note = None;
            self.status = format!("Recovering {n} document(s)...");
            self.recover_next();
            self.recover_settle();
        } else if discard {
            r.scan.discard_all();
            self.crash_note = None;
            self.status = "The recovered copies were thrown away".into();
        } else {
            self.autosave.recover = Some(r);
        }
    }

    /// The session answered a recovery: the copy is no longer needed once the document is open
    /// (and autosave makes a new copy of it at once).
    pub fn recover_answered(&mut self, name: &str, result: &Value) -> bool {
        if name != "document.recover" {
            return false;
        }
        let Some(r) = self.autosave.recover.as_mut() else {
            return false;
        };
        let ok = result["ok"] == json!(true);
        // the answer is about the first one: they go one at a time
        if !r.sent.is_empty() {
            let (path, original) = r.sent.remove(0);
            if ok {
                if let Some(id) = result["result"]["doc"].as_str() {
                    self.autosave.recovered_count += 1;
                    let rec = RecoveredDoc {
                        number: self.autosave.recovered_count,
                        original,
                    };
                    // the session may have told the window about the document already
                    if let Some(d) = self.docs.iter_mut().find(|d| d.id.as_deref() == Some(id)) {
                        d.title = rec.title();
                    }
                    self.autosave.recovered.insert(id.to_owned(), rec);
                }
                // the old copy stays until the recovered document has a copy of its own
                if let Some(f) = r.scan.found.iter().find(|f| f.copy == path) {
                    match result["result"]["doc"].as_str() {
                        Some(id) => {
                            self.autosave
                                .old_copies
                                .push((id.to_owned(), f.clone(), false))
                        }
                        None => f.remove(),
                    }
                }
                // the recovered document is copied again soon: one autosave interval at most
                // would otherwise pass without a copy of it
                self.autosave.last = Instant::now()
                    .checked_sub(self.autosave.every)
                    .unwrap_or_else(Instant::now);
            } else {
                let name = r
                    .scan
                    .found
                    .iter()
                    .find(|f| f.copy == path)
                    .map_or_else(|| path.display().to_string(), |f| f.meta.title.clone());
                r.failed.push(name);
            }
        }
        self.status = if ok {
            "Recovered as Untitled (recovered): it has no file yet. Save it to choose a file name."
                .into()
        } else {
            format!(
                "Could not recover a document: {}",
                result["error"]["message"].as_str().unwrap_or("")
            )
        };
        self.recover_next();
        self.recover_settle();
        true
    }

    /// Give the session the next copy to open.
    fn recover_next(&mut self) {
        let Some((copy, original)) = self
            .autosave
            .recover
            .as_ref()
            .and_then(|r| r.sent.first().cloned())
        else {
            return;
        };
        if let Some(l) = &self.live {
            l.command(
                "document.recover",
                json!({"path": copy.display().to_string(), "original": original}),
            );
        }
    }

    /// Every answer of a recovery is in: the folders of the stopped program go, unless a copy
    /// in them could not be opened (it is offered again at the next start).
    fn recover_settle(&mut self) {
        let Some(r) = self.autosave.recover.as_mut() else {
            return;
        };
        if !r.answered || !r.sent.is_empty() {
            return;
        }
        let all_opened = r.failed.is_empty();
        if !all_opened {
            self.autosave.note = format!("Could not recover: {}", r.failed.join(", "));
        }
        let mut scan = std::mem::take(&mut r.scan);
        self.autosave.recover = None;
        if self.autosave.old_copies.is_empty() {
            if all_opened {
                scan.discard_all();
            }
        } else {
            // the folders stay (and stay claimed) until the last old copy has been replaced
            self.autosave.leftover = Some((scan, all_opened));
        }
    }

    /// Old copies whose recovered document is saved, closed or gone need no replacement: they
    /// go. When none is left, the stopped programs' folders go too.
    fn old_copies_settle(&mut self) {
        let docs = &self.docs;
        self.autosave.old_copies.retain_mut(|(id, f, seen)| {
            let open_and_unsaved = docs
                .iter()
                .any(|d| d.id.as_deref() == Some(id.as_str()) && d.modified);
            *seen |= open_and_unsaved;
            // a document the window has not heard of yet is not "closed"
            let gone = *seen && !open_and_unsaved;
            if gone {
                f.remove();
            }
            !gone
        });
        if self.autosave.old_copies.is_empty()
            && let Some((mut scan, discard)) = self.autosave.leftover.take()
            && discard
        {
            scan.discard_all();
        }
    }

    /// The Saving section of the Settings window.
    pub fn settings_saving(&mut self, ui: &mut egui::Ui) {
        let mut on = self.autosave.on;
        let c = crate::theme::paint::checkbox(ui, &mut on, "Autosave for recovery");
        c.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, on, "Autosave for recovery")
        });
        crate::tips::on(c, "settings:Autosave", "Autosave for recovery", None);
        self.autosave.on = on;
        ui.horizontal(|ui| {
            ui.label("Every");
            let mut m = self.autosave.minutes();
            let s = ui
                .add_enabled_ui(on, |ui| {
                    crate::theme::paint::slider(
                        ui,
                        egui::Slider::new(&mut m, 1..=30).suffix(" min"),
                    )
                })
                .inner;
            s.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Slider, on, "Minutes between autosaves")
            });
            crate::tips::on(
                s,
                "settings:Autosave minutes",
                "Minutes between autosaves",
                None,
            );
            if m != self.autosave.minutes() {
                self.autosave.every = Duration::from_secs(u64::from(m) * 60);
            }
        });
        let at = self.autosave.root.as_ref().map_or_else(
            || "not kept in this run".to_owned(),
            |r| crate::diagnostics::tidy(&r.display().to_string()),
        );
        ui.label(RichText::new(format!("Copies are kept in {at}")).weak());
    }
}

/// One document for a worker to copy.
struct Job {
    doc: String,
    title: String,
    kind: String,
    original: Option<String>,
    /// The generation of the copy that is there already.
    known: Option<u64>,
}

/// The worker: take copies of the documents that changed on the session's thread, then write
/// them here, one by one, each under the guard.
fn write_copies(
    host: &sf_core::host::SessionHost,
    dir: &Path,
    jobs: Vec<Job>,
    guard: &Mutex<bool>,
    tx: &Sender<Outcome>,
) {
    let folder = dir.to_path_buf();
    let wanted: Vec<(String, Option<u64>)> =
        jobs.iter().map(|j| (j.doc.clone(), j.known)).collect();
    let copies = host
        .run(move |s, _| {
            wanted
                .into_iter()
                .map(|(doc, known)| {
                    let fresh = s
                        .entry(Some(&doc))
                        .ok()
                        .is_some_and(|(_, e)| e.dirty() && Some(e.generation) != known);
                    fresh
                        .then(|| sf_io::doccmds::copy_for_autosave(s, &doc, &folder))
                        .flatten()
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for (job, copy) in jobs.into_iter().zip(copies) {
        let Some((document, generation)) = copy else {
            continue;
        };
        let closed = guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *closed {
            break;
        }
        let file = recovery::copy_name(&job.doc, generation);
        let path = dir.join(&file);
        let written = sf_io::sforge::write(&path, &document)
            .map_err(|e| e.to_string())
            .and_then(|()| std::fs::metadata(&path).map_err(|e| e.to_string()))
            .and_then(|m| {
                let meta = Meta {
                    doc: job.doc.clone(),
                    title: job.title.clone(),
                    kind: job.kind.clone(),
                    original: job.original.clone(),
                    file: file.clone(),
                    size: m.len(),
                    saved_ms: recovery::now_ms(),
                    generation,
                    version: sf_core::VERSION.to_owned(),
                };
                recovery::commit(dir, &meta).map_err(|e| e.to_string())
            });
        drop(closed);
        let _ = tx.send(match written {
            Ok(()) => Outcome::Saved {
                doc: job.doc,
                generation,
            },
            Err(why) => Outcome::Failed { doc: job.doc, why },
        });
    }
    let _ = tx.send(Outcome::Finished);
}
