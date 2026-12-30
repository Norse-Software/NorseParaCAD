//! What the program can say about itself for a problem report, with nothing private in it: the
//! "Copy diagnostics" text (version, build, system, graphics card, scale, the settings that
//! matter, the last lines of the log, the state of autosave), a small rolling log file in the
//! settings folder, and the note a crash leaves for the next start.
//!
//! Nothing here names the person: the home folder is written `~` and the login name `<user>`,
//! and no document's content is put in (only how many are open). The log keeps what the status
//! line said and the commands that were refused, with the same clean-up when it is read for a
//! report; those lines can name a file (as the status line did), so the text is shown to the
//! person to copy or save, never sent anywhere by the program.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};

use crate::shell::Shell;

/// The folder of the log and the crash notes, in the settings folder.
pub const LOG_FOLDER: &str = "logs";
/// The log file; the one before it is kept as `<name>.1`.
pub const LOG_FILE: &str = "norseparacad.log";
/// When the log is this big it is started again (the old one is kept once).
pub const LOG_CAP: u64 = 1_000_000;
/// How many of the last lines go into the diagnostics.
pub const KEEP_LINES: usize = 200;

/// `text` with the home folder written `~` and the user's name taken out, so a path can be shown
/// or copied without saying who the person is or how their disk is laid out.
pub fn tidy(text: &str) -> String {
    tidy_with(
        text,
        std::env::var("HOME").ok().as_deref(),
        user_name().as_deref(),
    )
}

/// The user's login name, from the environment.
pub fn user_name() -> Option<String> {
    ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|k| std::env::var(k).ok())
        .filter(|u| !u.trim().is_empty())
}

/// [`tidy`] with the home folder and the user name given.
pub fn tidy_with(text: &str, home: Option<&str>, user: Option<&str>) -> String {
    let mut out = text.to_owned();
    if let Some(h) = home
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| h.len() > 1)
    {
        out = out.replace(h, "~");
    }
    // a name of two letters or more, wherever it stands as a word or a part of a path
    if let Some(u) = user.filter(|u| u.len() >= 2) {
        out = replace_word(&out, u, "<user>");
    }
    out
}

/// Replace `word` where it is not part of a longer word (letters, digits and `_` around it).
fn replace_word(text: &str, word: &str, with: &str) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(word) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + word.len()..].chars().next();
        out.push_str(&rest[..at]);
        if before.is_some_and(is_word) || after.is_some_and(is_word) {
            out.push_str(word);
        } else {
            out.push_str(with);
        }
        rest = &rest[at + word.len()..];
    }
    out.push_str(rest);
    out
}

// ------------------------------------------------------------------ the log

struct LogState {
    file: Option<File>,
    path: Option<PathBuf>,
    size: u64,
    lines: VecDeque<String>,
}

static LOG: Mutex<LogState> = Mutex::new(LogState {
    file: None,
    path: None,
    size: 0,
    lines: VecDeque::new(),
});

fn log_state() -> std::sync::MutexGuard<'static, LogState> {
    LOG.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Keep the log in `folder` from now on (made if it is not there). The last lines of the log
/// that is there already (a run that stopped) are read in, so a report made now has them.
pub fn start_log(folder: &Path) {
    let _ = std::fs::create_dir_all(folder);
    let path = folder.join(LOG_FILE);
    let old: Vec<String> = std::fs::read_to_string(&path)
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok();
    let mut s = log_state();
    s.size = std::fs::metadata(&path).map_or(0, |m| m.len());
    s.file = file;
    s.path = Some(path);
    let skip = old.len().saturating_sub(KEEP_LINES);
    s.lines = old.into_iter().skip(skip).collect();
}

/// Put a line in the log (with the time). The file is started again when it reaches
/// [`LOG_CAP`]; the one before is kept as `.1`.
pub fn log(text: &str) {
    let line = format!(
        "{} {}",
        utc_text(crate::recovery::now_ms() / 1000),
        text.replace('\n', " ")
    );
    let mut s = log_state();
    s.lines.push_back(line.clone());
    while s.lines.len() > KEEP_LINES {
        s.lines.pop_front();
    }
    let bytes = line.len() as u64 + 1;
    if s.size + bytes > LOG_CAP
        && let Some(path) = s.path.clone()
    {
        s.file = None;
        let mut older = path.as_os_str().to_owned();
        older.push(".1");
        let _ = std::fs::rename(&path, PathBuf::from(older));
        s.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        s.size = 0;
    }
    if let Some(f) = s.file.as_mut()
        && writeln!(f, "{line}").is_ok()
    {
        s.size += bytes;
    }
}

/// The last lines of the log, oldest first.
pub fn recent_lines() -> Vec<String> {
    log_state().lines.iter().cloned().collect()
}

/// `2026-11-01 09:30:05 UTC` for seconds since 1970.
pub fn utc_text(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0);
    let rest = secs % 86_400;
    // days since 1970 to a date (the civil calendar, as in Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

// ------------------------------------------------------------------ crash notes

/// The note a panic leaves: the version, the message, where in the code, the thread; no paths
/// that name the person.
pub fn crash_note(
    message: &str,
    location: Option<&str>,
    thread: Option<&str>,
    secs: u64,
) -> String {
    tidy(&format!(
        "{} {} stopped with an error at {}.\nThread: {}\nWhere: {}\nMessage: {}",
        sf_core::APP_NAME,
        sf_core::DISPLAY_VERSION,
        utc_text(secs),
        thread.unwrap_or("(no name)"),
        location.unwrap_or("(not known)"),
        message
    ))
}

/// From now on a panic writes a crash note into `folder` (and the log), before the usual report
/// on the terminal.
pub fn install_panic_hook(folder: PathBuf) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
        let thread = std::thread::current().name().map(str::to_owned);
        let secs = crate::recovery::now_ms() / 1000;
        let note = crash_note(&message, location.as_deref(), thread.as_deref(), secs);
        let _ = std::fs::create_dir_all(&folder);
        let _ = std::fs::write(folder.join(format!("crash-{secs}.txt")), &note);
        log(&format!("crash: {}", note.replace('\n', " | ")));
        before(info);
    }));
}

/// The crash notes in `folder` that have not been shown yet, newest last, as one text; they
/// are marked as shown (renamed `.seen`), so each is shown once.
pub fn take_crash_notes(folder: &Path) -> Option<String> {
    let mut notes: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt"))
        })
        .collect();
    notes.sort();
    let text: Vec<String> = notes
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect();
    for p in &notes {
        let _ = std::fs::rename(p, p.with_extension("seen"));
    }
    (!text.is_empty()).then(|| text.join("\n\n"))
}

// ------------------------------------------------------------------ the report

/// What goes into the diagnostics, gathered from the window.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub gpu: String,
    pub display: String,
    pub settings: Vec<(String, String)>,
    pub recovery: Vec<String>,
    pub documents: usize,
    pub log: Vec<String>,
}

/// The diagnostics text, with the home folder and the user name `home` and `user` taken out.
pub fn report_with(f: &Facts, home: Option<&str>, user: Option<&str>) -> String {
    let mut t = String::new();
    t.push_str(&format!(
        "{} {} ({})\n",
        sf_core::APP_NAME,
        sf_core::DISPLAY_VERSION,
        sf_core::PUBLISHER
    ));
    t.push_str(&format!("Build: {}\n", build_id()));
    t.push_str(&format!("System: {}\n", system()));
    t.push_str(&format!("Graphics: {}\n", f.gpu));
    t.push_str(&format!("Display: {}\n", f.display));
    t.push_str(&format!("Documents open: {}\n", f.documents));
    t.push_str("\nSettings:\n");
    for (k, v) in &f.settings {
        t.push_str(&format!("  {k}: {v}\n"));
    }
    t.push_str("\nRecovery:\n");
    for r in &f.recovery {
        t.push_str(&format!("  {r}\n"));
    }
    t.push_str(&format!("\nLast {} lines of the log:\n", f.log.len()));
    for l in &f.log {
        t.push_str(l);
        t.push('\n');
    }
    tidy_with(&t, home, user)
}

/// The build: the id a release build is given (`NORSE_PARACAD_BUILD_ID` when it was built),
/// the kind of build and the machine it is for.
pub fn build_id() -> String {
    format!(
        "{} ({}, {}-{})",
        option_env!("NORSE_PARACAD_BUILD_ID").unwrap_or("local"),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        std::env::consts::ARCH,
        std::env::consts::OS
    )
}

/// The system: the distribution's name, the kernel, and the desktop's kind of display.
pub fn system() -> String {
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.strip_prefix("PRETTY_NAME=")
                    .map(|v| v.trim_matches('"').to_owned())
            })
        })
        .unwrap_or_else(|| std::env::consts::OS.to_owned());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|k| k.trim().to_owned())
        .unwrap_or_else(|_| "?".into());
    let session = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        "Wayland"
    } else if std::env::var_os("DISPLAY").is_some() {
        "X11"
    } else {
        "no display"
    };
    format!("{os}, kernel {kernel}, {session}")
}

/// The windows of this part: the result of the last copy or save, shown in the About window.
#[derive(Clone, Debug, Default)]
pub struct DiagUi {
    /// What the status line said last frame (a change is put in the log).
    pub last_status: String,
    /// Where the status line's words were said: the document in front, the ribbon tab and
    /// whether Home was in front ([`Shell::status_scope_tick`]).
    pub status_at: Option<(usize, usize, bool)>,
    /// What the last Copy diagnostics or Save did.
    pub note: String,
}

/// The tip keys of the buttons of this part.
pub const TIP_KEYS: [&str; 4] = [
    "about:Copy diagnostics",
    "about:Save diagnostics",
    "crash:Copy diagnostics",
    "crash:OK",
];

impl Shell {
    /// What the window knows about itself now.
    pub fn diagnostics_facts(&self, ctx: &egui::Context) -> Facts {
        let gpu = self.render.as_ref().map_or_else(
            || "no graphics device (a window without a GPU, or a test)".to_owned(),
            |r| {
                let i = r.adapter.get_info();
                format!(
                    "{} ({:?}, {:?}, driver {} {})",
                    i.name, i.backend, i.device_type, i.driver, i.driver_info
                )
            },
        );
        let display = format!(
            "{:.2} pixels per point (system {:?}), interface {:.0} %, window {:.0} x {:.0} points",
            ctx.pixels_per_point(),
            ctx.input(|i| i.viewport().native_pixels_per_point),
            self.ui_scale * 100.0,
            ctx.content_rect().width(),
            ctx.content_rect().height()
        );
        let yes = |b: bool| if b { "on" } else { "off" }.to_owned();
        let settings = vec![
            (
                "theme".to_owned(),
                if self.dark { "dark" } else { "light" }.to_owned(),
            ),
            ("edition".to_owned(), format!("{:?}", self.edition)),
            ("edges".to_owned(), yes(self.show_edges)),
            ("wire".to_owned(), self.wire.key().to_owned()),
            ("print tab".to_owned(), yes(self.show_print)),
            ("radial menu".to_owned(), yes(self.radial_menu)),
            ("agent panel".to_owned(), yes(self.agent_open)),
            ("autosave".to_owned(), yes(self.autosave.on)),
            (
                "autosave every".to_owned(),
                format!("{} min", self.autosave.minutes()),
            ),
        ];
        let a = &self.autosave;
        let mut recovery = vec![
            format!(
                "folder: {}",
                a.root.as_ref().map_or_else(
                    || "not kept in this run".to_owned(),
                    |r| r.display().to_string()
                )
            ),
            format!("copies written this run: {}", a.writes),
            format!("copies kept now: {}", a.kept_count()),
        ];
        if let Some(r) = &a.recover {
            recovery.push(format!(
                "from a run that stopped: {} to recover, {} skipped",
                r.scan.found.len(),
                r.scan.skipped.len()
            ));
        }
        if !a.note.is_empty() {
            recovery.push(format!("last problem: {}", a.note));
        }
        Facts {
            gpu,
            display,
            settings,
            recovery,
            documents: self.docs.iter().filter(|d| d.id.is_some()).count(),
            log: recent_lines(),
        }
    }

    /// The diagnostics, cleaned of the home folder and the user's name.
    pub fn diagnostics_text(&self, ctx: &egui::Context) -> String {
        report_with(
            &self.diagnostics_facts(ctx),
            std::env::var("HOME").ok().as_deref(),
            user_name().as_deref(),
        )
    }

    /// Each frame: the status line's words go when their place is left
    /// ([`Shell::status_scope_tick`]), and a new status line goes into the log.
    pub fn diagnostics_tick(&mut self) {
        self.status_scope_tick();
        if self.status != self.diag.last_status {
            self.diag.last_status.clone_from(&self.status);
            if !self.status.is_empty() {
                log(&format!("status: {}", self.status));
            }
        }
    }

    /// The status line speaks of where it was said: "Selected Solid1" of the document then in
    /// front, a tab's long hint of that tab. When another document comes in front, another
    /// ribbon tab is chosen or Home is opened or left (and the words have not changed in that
    /// same frame), the old words go (run 3 found them still there).
    pub fn status_scope_tick(&mut self) {
        let here = (self.active, self.ribbon_tab, self.home);
        if self.status != self.diag.last_status {
            self.diag.status_at = Some(here);
        } else if self.diag.status_at.is_some_and(|at| at != here) {
            self.diag.status_at = None;
            self.status.clear();
        }
    }

    /// A command the session refused goes into the log.
    pub fn diagnostics_answered(&self, name: &str, result: &serde_json::Value) {
        if result["ok"] != serde_json::json!(true) {
            log(&format!(
                "refused: {name}: {}: {}",
                result["error"]["code"].as_str().unwrap_or("?"),
                result["error"]["message"].as_str().unwrap_or("")
            ));
        }
    }

    /// Copy the diagnostics to the clipboard.
    pub fn diagnostics_copy(&mut self, ctx: &egui::Context) {
        ctx.copy_text(self.diagnostics_text(ctx));
        self.diag.note = "Copied. Paste it into your report.".into();
        self.status.clone_from(&self.diag.note);
    }

    /// Write the diagnostics to a file in the export folder (by the document, or Documents).
    pub fn diagnostics_save(&mut self, ctx: &egui::Context) {
        let name = format!(
            "norseparacad-diagnostics-{}.txt",
            utc_text(crate::recovery::now_ms() / 1000)
                .trim_end_matches(" UTC")
                .replace([' ', ':'], "-")
        );
        let path = self.export_path(&name);
        self.diag.note = match std::fs::write(&path, self.diagnostics_text(ctx)) {
            Ok(()) => format!("Wrote {}", path.display()),
            Err(e) => format!("Could not write {}: {e}", path.display()),
        };
        self.status.clone_from(&self.diag.note);
    }

    /// The two buttons in the About window.
    pub fn diagnostics_buttons(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let b = ui.button("Copy diagnostics");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Copy diagnostics"));
            if crate::tips::on(b, "about:Copy diagnostics", "Copy diagnostics", None).clicked() {
                self.diagnostics_copy(ui.ctx());
            }
            let s = ui.button("Save as a file");
            s.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Save diagnostics as a file")
            });
            if crate::tips::on(
                s,
                "about:Save diagnostics",
                "Save diagnostics as a file",
                None,
            )
            .clicked()
            {
                self.diagnostics_save(ui.ctx());
            }
        });
        if !self.diag.note.is_empty() {
            ui.label(RichText::new(self.diag.note.as_str()).weak());
        }
    }

    /// The note of a crash in the last run, when there is nothing to recover (with copies to
    /// recover it is shown in the "Recover documents" window).
    pub fn crash_ui(&mut self, ctx: &egui::Context) {
        let Some(note) = self.crash_note.clone() else {
            return;
        };
        if self.autosave.recover.as_ref().is_some_and(|r| !r.answered) {
            return;
        }
        let (mut copy, mut ok) = (false, false);
        self.centred(egui::Window::new("The program stopped last time"))
            .id(egui::Id::new("crash-note"))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("It stopped with an error, and no autosaved copies were left to recover. What it said:");
                ui.label(RichText::new(note.as_str()).monospace());
                ui.label("Copy the diagnostics into a report to help find the cause.");
                ui.horizontal(|ui| {
                    let b = ui.button("Copy diagnostics");
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Copy diagnostics of the crash")
                    });
                    copy = crate::tips::on(b, "crash:Copy diagnostics", "Copy diagnostics", None).clicked();
                    let o = ui.button("OK");
                    o.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close the crash note"));
                    ok = crate::tips::on(o, "crash:OK", "OK", None).clicked();
                });
            });
        if copy {
            self.diagnostics_copy(ctx);
        }
        if ok {
            self.crash_note = None;
        }
    }
}
