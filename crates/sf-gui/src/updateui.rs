//! Check for updates in the window: a card at the bottom of the Home page and the same card in
//! the About window. Nothing happens by itself: no check at start-up, no timer, no setting for
//! it. The person presses the button; the check and the download run on a background thread
//! (`norse_update::Job`), and the window only reads where it stands each frame.
//!
//! States: idle -> checking (Cancel) -> up to date, or a newer version (version, short notes as
//! plain text, Update now / Not now) -> downloading (progress, Cancel) -> installed (Restart now /
//! Later), or an error in plain words (the program untouched). Outside an AppImage (a build run
//! from the source tree), or when this build trusts no release key, the card offers only the
//! release page in the browser. Restart now leaves the usual way (`Shell::request_quit`, with the
//! question about unsaved documents) and then starts the new AppImage without this process's
//! AppImage variables.
//!
//! The settings are `sf_update::config` (the same as the commands `update.check` and
//! `update.install`, which MCP and `norseparacad update` run).

use std::path::PathBuf;

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use norse_update::{Config, ErrorKind, Job, Phase, Relation, Target};

use crate::shell::Shell;

/// The tooltip keys of the card's buttons (for the tooltip guard).
pub const TIP_KEYS: [&str; 9] = [
    "update:Check for updates",
    "update:Check again",
    "update:Try again",
    "update:Cancel",
    "update:Update now",
    "update:Not now",
    "update:Open release page",
    "update:Restart now",
    "update:Later",
];

/// The card's heading.
pub const TITLE: &str = "Updates";

fn job_id() -> egui::Id {
    egui::Id::new("norseparacad-update-job")
}
fn restart_id() -> egui::Id {
    egui::Id::new("norseparacad-update-restart")
}
fn config_id() -> egui::Id {
    egui::Id::new("norseparacad-update-config")
}
fn target_id() -> egui::Id {
    egui::Id::new("norseparacad-update-target")
}
fn opened_id() -> egui::Id {
    egui::Id::new("norseparacad-update-opened-url")
}

fn rect_id(place: &str) -> egui::Id {
    egui::Id::new(("norseparacad-update-card", place.to_owned()))
}

/// Where the card was drawn last (`place` is `home` or `about`), for the layout tests.
pub fn card_rect(ctx: &egui::Context, place: &str) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp::<egui::Rect>(rect_id(place)))
}

/// The window's update job (one for the window, kept in the context).
pub fn job(ctx: &egui::Context) -> Job {
    ctx.data_mut(|d| d.get_temp_mut_or_insert_with(job_id(), Job::new).clone())
}

/// The updater settings: the program's (`sf_update::config`) unless a test put others in place.
pub fn config(ctx: &egui::Context) -> Config {
    ctx.data(|d| d.get_temp::<Config>(config_id()))
        .unwrap_or_else(sf_update::config)
}

/// What the program runs from (`APPIMAGE`), unless a test put another target in place.
pub fn target(ctx: &egui::Context) -> Target {
    ctx.data(|d| d.get_temp::<Target>(target_id()))
        .unwrap_or_else(sf_update::target)
}

/// Tests: other updater settings and target for this window.
pub fn set_for_test(ctx: &egui::Context, cfg: Config, target: Target) {
    ctx.data_mut(|d| {
        d.insert_temp(config_id(), cfg);
        d.insert_temp(target_id(), target);
    });
}

/// The release page last asked for (tests: no browser is started in a test window).
pub fn opened_url(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<String>(opened_id()))
}

/// The text the card shows for an error kind, in plain words.
pub fn error_text(k: ErrorKind) -> &'static str {
    match k {
        ErrorKind::Network => "Could not reach GitHub. Check the internet connection.",
        ErrorKind::Http => "GitHub answered with an error. Try again later.",
        ErrorKind::NoRelease => "There is no published release yet.",
        ErrorKind::BadResponse => "The answer from GitHub could not be read.",
        ErrorKind::NoAsset => "The release has no signed AppImage for this computer.",
        ErrorKind::NoTrustedKeys => "This copy trusts no release key, so it installs nothing.",
        ErrorKind::BadSignature => {
            "The signature of the release is not valid. Nothing was installed."
        }
        ErrorKind::Checksum => "The download did not match its checksum. Nothing was installed.",
        ErrorKind::NotNewer => "The release is not newer than this version.",
        ErrorKind::NotAppImage => "This copy does not run from an AppImage.",
        ErrorKind::NotWritable => "The AppImage or its folder cannot be written to.",
        ErrorKind::Io => "A file could not be read or written.",
        ErrorKind::Cancelled => "Cancelled.",
        ErrorKind::Busy => "Another update is already running.",
    }
}

/// Every state of the card with a name, as a window shows it (for the layout, contrast and
/// tooltip tests: a newer release, downloading, installed, an error and so on).
pub fn example_phases() -> Vec<(&'static str, Phase)> {
    let release = |v: &str| {
        norse_update::Release {
        version: v.into(),
        tag: v.into(),
        name: format!("{} {v}", sf_core::APP_NAME),
        notes: "## What is new\n- **Faster** fillets on long edge chains\n- The catalogue has more bearings and O-rings\n- Fixes for drawings with many views".into(),
        page_url: format!("https://github.com/{}/{}/releases/tag/{v}", sf_update::OWNER, sf_update::REPO),
        prerelease: true,
        asset: None,
        sums: None,
        sig: None,
    }
    };
    let checked = |relation: Relation, v: &str| {
        Phase::Checked(Box::new(norse_update::Check {
            current: sf_update::version(),
            release: release(v),
            relation,
        }))
    };
    let fail = |k: ErrorKind, d: &str| Phase::Failed(norse_update::Error::new(k, d));
    vec![
        ("idle", Phase::Idle),
        ("checking", Phase::Checking),
        ("newer", checked(Relation::Newer, "99.12.1-alpha")),
        ("same", checked(Relation::Same, &sf_update::version())),
        ("older", checked(Relation::Older, "26.10.1")),
        (
            "downloading",
            Phase::Downloading {
                version: "99.12.1-alpha".into(),
                done: 52_428_800,
                total: 104_857_600,
            },
        ),
        (
            "installed",
            Phase::Installed(Box::new(norse_update::Installed {
                path: "/tmp/NorseParaCAD-26.11.1-alpha-x86_64.AppImage".into(),
                old: None,
                version: "99.12.1-alpha".into(),
                key: "norse-2026-11".into(),
            })),
        ),
        ("cancelled", fail(ErrorKind::Cancelled, "cancelled")),
        (
            "network",
            fail(
                ErrorKind::Network,
                "https://api.github.com/repos/Norse-Software/NorseParaCAD/releases?per_page=30: io: Connection refused (os error 111)",
            ),
        ),
        (
            "no release",
            fail(
                ErrorKind::NoRelease,
                "https://api.github.com/repos/Norse-Software/NorseParaCAD/releases?per_page=30: not found (404)",
            ),
        ),
        (
            "forged",
            fail(
                ErrorKind::BadSignature,
                "the signature by key `norse-2026-11` does not match SHA256SUMS",
            ),
        ),
    ]
}

/// Why this copy cannot install a release itself (`None`: it can).
fn cannot_install(ctx: &egui::Context) -> Option<&'static str> {
    if !config(ctx).can_install() {
        return Some(
            "This copy trusts no release key, so it cannot install the update. Download it from the release page.",
        );
    }
    match target(ctx) {
        Target::AppImage(_) => None,
        Target::Elsewhere(e) if e.kind == ErrorKind::NotWritable => Some(
            "The AppImage cannot be replaced here (its folder is read-only). Download the new version from the release page.",
        ),
        Target::Elsewhere(_) => Some(
            "This copy does not run from an AppImage, so it cannot update itself. Download the new version from the release page.",
        ),
    }
}

fn page_of(ctx: &egui::Context, phase: &Phase) -> String {
    match phase {
        Phase::Checked(c) if !c.release.page_url.is_empty() => c.release.page_url.clone(),
        _ => config(ctx).feed.page(),
    }
}

/// One button of the card, with its tooltip and its name for a screen reader.
fn button(ui: &mut egui::Ui, text: &str, key: &str) -> bool {
    let b = ui.button(text);
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, text));
    crate::tips::on(b, key, text, None).clicked()
}

fn line(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text.into()).weak()).wrap());
}

impl Shell {
    fn start_update_check(&self, ctx: &egui::Context) {
        let c = ctx.clone();
        job(ctx).start_check(config(ctx), move || c.request_repaint());
    }

    fn open_release_page(&mut self, ctx: &egui::Context, url: &str) {
        ctx.data_mut(|d| d.insert_temp(opened_id(), url.to_owned()));
        if !self.spawns_processes {
            return;
        }
        if let Err(e) = std::process::Command::new("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .spawn()
        {
            self.status = format!("Could not open the release page: {e}");
        }
    }

    /// The card. `place` keeps the ids of the Home card and the About card apart.
    pub fn update_card(&mut self, ui: &mut egui::Ui, place: &str) {
        let ctx = ui.ctx().clone();
        let job = job(&ctx);
        let phase = job.phase();
        if phase.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let shown = egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_max_width(560.0_f32.min(ui.available_width()));
            ui.label(RichText::new(TITLE).strong());
            ui.add_space(2.0);
            self.update_body(ui, place, &phase, &job);
        });
        let rect = shown.response.rect;
        ctx.data_mut(|d| d.insert_temp(rect_id(place), rect));
    }

    fn update_body(&mut self, ui: &mut egui::Ui, place: &str, phase: &Phase, job: &Job) {
        let ctx = ui.ctx().clone();
        match phase {
            Phase::Idle => {
                line(
                    ui,
                    format!(
                        "You have version {}. Nothing is checked until you press the button.",
                        sf_core::DISPLAY_VERSION
                    ),
                );
                ui.add_space(4.0);
                if button(ui, "Check for updates", "update:Check for updates") {
                    self.start_update_check(&ctx);
                }
            }
            Phase::Checking => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    line(ui, "Asking GitHub for the newest release...");
                });
                ui.add_space(4.0);
                if button(ui, "Cancel", "update:Cancel") {
                    job.cancel();
                }
            }
            Phase::Checked(c) if c.relation == Relation::Newer => {
                let r = &c.release;
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Version {} is available (you have {}).",
                            r.version, c.current
                        ))
                        .strong(),
                    )
                    .wrap(),
                );
                let notes = norse_update::plain_notes(&r.notes, 700);
                if !notes.is_empty() {
                    ui.add_space(2.0);
                    egui::ScrollArea::vertical()
                        .id_salt(format!("update-notes-{place}"))
                        .max_height(120.0)
                        .show(ui, |ui| line(ui, notes));
                }
                ui.add_space(4.0);
                let why = cannot_install(&ctx);
                if let Some(w) = why {
                    line(ui, w);
                    ui.add_space(4.0);
                }
                ui.horizontal_wrapped(|ui| {
                    if why.is_none() {
                        if button(ui, "Update now", "update:Update now") {
                            let c2 = ctx.clone();
                            job.start_install(config(&ctx), r.clone(), target(&ctx), move || {
                                c2.request_repaint()
                            });
                        }
                    } else if button(ui, "Open release page", "update:Open release page") {
                        let url = page_of(&ctx, phase);
                        self.open_release_page(&ctx, &url);
                    }
                    if button(ui, "Not now", "update:Not now") {
                        job.set_phase(Phase::Idle);
                    }
                });
            }
            Phase::Checked(c) => {
                let text = if c.relation == Relation::Same {
                    format!("You have the newest version ({}).", c.current)
                } else {
                    format!(
                        "This version ({}) is newer than the newest release ({}).",
                        c.current, c.release.version
                    )
                };
                line(ui, text);
                ui.add_space(4.0);
                if button(ui, "Check again", "update:Check again") {
                    self.start_update_check(&ctx);
                }
            }
            Phase::Downloading {
                version,
                done,
                total,
            } => {
                let frac = if *total > 0 {
                    (*done as f32 / *total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let mb = |n: u64| format!("{:.1}", n as f64 / 1_048_576.0);
                line(
                    ui,
                    format!(
                        "Downloading version {version}: {} of {} MB.",
                        mb(*done),
                        mb(*total)
                    ),
                );
                let bar = ui.add(egui::ProgressBar::new(frac).desired_width(260.0));
                bar.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::ProgressIndicator, true, "Download progress")
                });
                ui.add_space(4.0);
                if button(ui, "Cancel", "update:Cancel") {
                    job.cancel();
                }
            }
            Phase::Installed(i) => {
                ui.label(RichText::new(format!("Version {} is installed.", i.version)).strong());
                line(
                    ui,
                    "Restart the program to use it. The version before is kept next to it as a .old file.",
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, "Restart now", "update:Restart now") {
                        ctx.data_mut(|d| d.insert_temp(restart_id(), i.path.clone()));
                        ctx.request_repaint();
                    }
                    if button(ui, "Later", "update:Later") {
                        // the new file is in place: the next start uses it
                        job.set_phase(Phase::Idle);
                    }
                });
            }
            Phase::Failed(e) if e.kind == ErrorKind::Cancelled => {
                line(ui, "Cancelled. Nothing was changed.");
                ui.add_space(4.0);
                if button(ui, "Check again", "update:Check again") {
                    self.start_update_check(&ctx);
                }
            }
            Phase::Failed(e) => {
                let head = if e.kind == ErrorKind::NoRelease {
                    "No update was found."
                } else {
                    "The update did not work."
                };
                ui.label(RichText::new(head).strong());
                line(ui, error_text(e.kind));
                ui.add(egui::Label::new(RichText::new(&e.detail).weak().small()).wrap());
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, "Try again", "update:Try again") {
                        self.start_update_check(&ctx);
                    }
                    if matches!(
                        e.kind,
                        ErrorKind::BadSignature
                            | ErrorKind::Checksum
                            | ErrorKind::NoAsset
                            | ErrorKind::NotWritable
                            | ErrorKind::NotAppImage
                            | ErrorKind::NoTrustedKeys
                    ) && button(ui, "Open release page", "update:Open release page")
                    {
                        let url = page_of(&ctx, phase);
                        self.open_release_page(&ctx, &url);
                    }
                });
            }
        }
    }

    /// Each frame, before the window looks at `quit`: Restart now asks to leave (the question
    /// about unsaved documents comes first). When that question is cancelled, the restart is
    /// forgotten; the new version starts the next time.
    pub fn update_tick(&mut self, ctx: &egui::Context) {
        if let Some(p) = ctx.data_mut(|d| d.remove_temp::<PathBuf>(restart_id())) {
            self.update_restart = Some(p);
            self.request_quit();
            return;
        }
        if self.update_restart.is_some() && !self.quit && self.quitting.is_none() {
            self.update_restart = None;
            self.status = "Restart cancelled: the new version starts the next time.".to_owned();
        }
    }

    /// Called when the window is about to close because of `quit`: starts the new AppImage, if a
    /// restart was asked for. False when that failed: the window then stays open and the card
    /// says why.
    pub fn update_restart_now(&mut self, ctx: &egui::Context) -> bool {
        let Some(p) = self.update_restart.take() else {
            return true;
        };
        self.update_restarted = Some(p.clone());
        if !self.spawns_processes {
            return true;
        }
        match norse_update::install::restart(&p) {
            Ok(()) => true,
            Err(e) => {
                job(ctx).set_phase(Phase::Failed(e));
                self.quit = false;
                false
            }
        }
    }
}
