//! Messages with a severity (audit 2026-11-21, P1 "Error feedback"). The status line used to be
//! one plain string: a tester missed why a command did nothing. Now every line the program says
//! is a [`Message`] with a [`Severity`] (Info, Success, Warning, Error):
//!
//! * the status line shows the latest one with a small severity mark (painted, not a font glyph,
//!   so it needs no emoji font) and keeps it until the next one replaces it;
//! * the last [`LOG_CAP`] messages are kept; a click on the status line opens the "Messages" list
//!   (newest first, with the time, and a Clear button);
//! * warnings and errors also come up as a toast card (bottom right of the view, clear of the
//!   cards, the tray and the navigation cube in the floating layout). A warning goes away after
//!   [`TOAST_SECS`]; an error stays until it is closed. At most [`MAX_TOASTS`] are shown.
//!
//! The model ([`Messages`]) is plain data with the time passed in, so it is tested without a
//! window. Code that has a plain status string keeps writing `self.status = ...`: the status line
//! notices a changed string, reads its severity from the words ([`classify`]) and records it.
//! Code that knows better calls [`Shell::notify`] with the severity.
//!
//! **Problems** (P1 error UX, `docs/RESEARCH-ERROR-UX.md` section 4): what is wrong *now* (a
//! feature that does not build, a sketch that does not solve) is a [`Problem`] with a stable
//! [`ProblemKey`] (code + document + subject). Raising the same key again updates it in place;
//! the producer says what is current and the model resolves the rest by itself. The Messages
//! window has two views: *Problems* (what is wrong now, errors first, then in the order of the
//! feature tree) and *History* (the log). The status bar counts the errors and warnings. A card
//! points to the problems of one change rather than holding them: closing it loses nothing.
//! Against flicker a problem shows only after [`APPEAR_SECS`], leaves [`RESOLVE_SECS`] after it
//! was solved, and one raised again within [`REVIVE_SECS`] comes back as it was (same card); no
//! card comes up while cards are paused (a drag, an open feature dialog's preview).
//!
//! **P2 error UX**: the problems of a feature carry the catalogue code `sf_part::problems` gives
//! their error ("fillet.too_large", "profile.open", "refs.lost" ...) with its plain words; a
//! reference the rebuild guessed is a warning of its own (`refs.fallback`, `refs.partial`); a
//! feature that built before a change and does not now says which change stopped it
//! (`rebuild.broke_later`, with Undo); a command that crashed is an error with a report to copy
//! (`internal.crash`). Which problems pop up as cards is a setting ([`Popup`]), and a warning can
//! be ignored for its code and document (it leaves the count and the cards, and is listed under
//! "Ignored" with Stop ignoring).

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, Frame, Margin, Rect, Response, RichText, Sense,
    Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::shell::Shell;
use crate::theme::{self, Tokens, radius, space, stroke};

/// The tip keys of this module's controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 20] = [
    "messages:Status line",
    "messages:Close",
    "messages:Clear",
    "messages:Problem count",
    "messages:Problems",
    "messages:History",
    "messages:Show",
    "messages:Fix",
    "messages:Copy",
    "messages:Suppress",
    "messages:Roll back here",
    "messages:Ignore",
    "messages:Stop ignoring",
    "messages:Dismiss",
    "messages:Copy details",
    "settings:Pop up",
    "settings:Over-constraining dimension",
    "overconstrain:Make it a reference",
    "overconstrain:Keep it driving",
    "overconstrain:Cancel",
];

/// A problem counts, is listed and may get a card only once it has stood this long (seconds):
/// one that comes and goes while a point is dragged never flashes.
pub const APPEAR_SECS: f64 = 0.3;

/// A solved problem stays listed this long before it leaves (seconds).
pub const RESOLVE_SECS: f64 = 0.3;

/// A problem raised again within this many seconds of being solved comes back as it was: the
/// same row, the same card (if that card was closed only because it was solved).
pub const REVIVE_SECS: f64 = 1.0;

/// A card that a command's answer put up this recently takes the problems that come of the same
/// change, instead of a second card coming up for them (one card per change).
pub const ATTACH_SECS: f64 = 2.0;

/// The code of a feature that does not build.
pub const FEATURE_FAILED: &str = "feature.failed";
/// The code of a sketch whose constraints conflict.
pub const SKETCH_CONFLICT: &str = "sketch.conflict";
/// The code of a sketch that does not solve, with no conflicting set found.
pub const SKETCH_UNSOLVED: &str = "sketch.unsolved";
/// The code of a feature that built before a change and does not now.
pub const BROKE_LATER: &str = sf_part::problems::BROKE_LATER;
/// The code of a command that crashed.
pub const INTERNAL_CRASH: &str = sf_part::problems::INTERNAL_CRASH;

/// Which problems and messages come up as a card by themselves (Settings > Messages). The status
/// line, the count and the Problems list are the same whatever is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Popup {
    /// Errors and warnings (the default).
    #[default]
    ErrorsAndWarnings,
    /// Errors only.
    ErrorsOnly,
    /// Nothing comes up by itself.
    Quiet,
}

impl Popup {
    pub const ALL: [Popup; 3] = [Popup::ErrorsAndWarnings, Popup::ErrorsOnly, Popup::Quiet];

    /// Whether a message of `severity` comes up as a card.
    pub fn allows(self, severity: Severity) -> bool {
        match self {
            Popup::ErrorsAndWarnings => severity.toasts(),
            Popup::ErrorsOnly => severity == Severity::Error,
            Popup::Quiet => false,
        }
    }

    /// The word the settings file keeps.
    pub fn key(self) -> &'static str {
        match self {
            Popup::ErrorsAndWarnings => "errors_and_warnings",
            Popup::ErrorsOnly => "errors",
            Popup::Quiet => "none",
        }
    }

    pub fn from_key(k: &str) -> Option<Popup> {
        Popup::ALL.into_iter().find(|p| p.key() == k)
    }

    /// What the Settings window calls it.
    pub fn label(self) -> &'static str {
        match self {
            Popup::ErrorsAndWarnings => "Errors and warnings",
            Popup::ErrorsOnly => "Errors only",
            Popup::Quiet => "None",
        }
    }
}

/// How many messages the list keeps.
pub const LOG_CAP: usize = 100;

/// How many toast cards are shown at once.
pub const MAX_TOASTS: usize = 3;

/// How long a toast of a warning stays, in seconds ("normal" in the design language, section 7;
/// an error is critical and stays until it is closed).
pub const TOAST_SECS: f64 = 7.0;

/// How long a quiet toast (information, done) stays ("low").
pub const LOW_SECS: f64 = 4.0;

/// The same text again within this many seconds is not recorded twice.
const REPEAT_SECS: f64 = 2.0;

/// The width of a toast card, in points (less in a narrow window).
pub const TOAST_WIDTH: f32 = 356.0;

/// How serious a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Success,
    Warning,
    Error,
}

impl Severity {
    /// The word a screen reader and the list use.
    pub fn label(self) -> &'static str {
        match self {
            Severity::Info => "Info",
            Severity::Success => "Done",
            Severity::Warning => "Warning",
            Severity::Error => "Error",
        }
    }

    /// The colour of its mark: the theme's role for it (never a literal).
    pub fn colour(self, t: &Tokens) -> Color32 {
        match self {
            Severity::Info => t.info,
            Severity::Success => t.success,
            Severity::Warning => t.warning,
            Severity::Error => t.danger,
        }
    }

    /// Whether a message of this severity comes up as a toast card by itself.
    pub fn toasts(self) -> bool {
        matches!(self, Severity::Warning | Severity::Error)
    }

    /// How long its toast stays, in seconds (`None`: until it is closed).
    pub fn toast_secs(self) -> Option<f64> {
        match self {
            Severity::Error => None,
            Severity::Warning => Some(TOAST_SECS),
            Severity::Info | Severity::Success => Some(LOW_SECS),
        }
    }

    /// Whether its toast stays until it is closed.
    pub fn sticky(self) -> bool {
        self == Severity::Error
    }
}

/// Where a message stands as a toast.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Toast {
    /// Not a toast (or never was).
    No,
    /// Shown until `until` (seconds), or until closed when `None`.
    Live { until: Option<f64> },
    /// Closed or run out.
    Gone,
    /// Closed by the program because every problem it pointed to was solved (it comes back if
    /// one of them is raised again within [`REVIVE_SECS`]).
    Solved,
}

/// One message.
#[derive(Debug, Clone)]
pub struct Message {
    pub id: u64,
    pub severity: Severity,
    pub text: String,
    /// The time of day it was said, "14:03:21" (UTC).
    pub clock: String,
    /// The program's own time (seconds) when it was said.
    pub at: f64,
    toast: Toast,
    /// The problems this message (a card) points to: none for a plain message.
    pub problems: Vec<u64>,
    /// The time of day the last of its problems was solved.
    pub solved: Option<String>,
}

/// What a problem is about: what Show selects.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    /// Nothing in particular (Show opens the Problems view).
    None,
    /// A feature of the tree, by id.
    Feature(i64),
    /// A sketch (feature id): Show opens its problems list.
    Sketch(i64),
    /// A command (by name) that crashed: Show opens the Problems view.
    Command(String),
    /// A bolted connection of an assembly, by id: Show opens its window.
    Bolted(i64),
}

/// What makes one problem the same problem from one report to the next: its catalogue code, the
/// document (the session's id) and the subject.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProblemKey {
    pub code: &'static str,
    pub doc: String,
    pub subject: Subject,
}

/// The one action a problem offers to put it right (shown only where it can work).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// Open the feature's dialog.
    EditFeature(i64),
    /// Open the sketch in the editor.
    EditSketch(i64),
    /// Undo the last change (offered only while there is something to undo).
    Undo,
    /// Copy the problem's report (a crash: the command, what it was given and what it said).
    CopyDetails,
    /// Give a bolted connection (by id) the size and length it needs now.
    UpdateBolts(i64),
}

impl Fix {
    pub fn label(self) -> &'static str {
        match self {
            Fix::EditFeature(_) => "Edit feature",
            Fix::EditSketch(_) => "Edit sketch",
            Fix::Undo => "Undo",
            Fix::CopyDetails => "Copy details",
            Fix::UpdateBolts(_) => "Update",
        }
    }

    /// The tip of its button.
    pub fn tip_key(self) -> &'static str {
        match self {
            Fix::CopyDetails => TIP_KEYS[14],
            _ => TIP_KEYS[7],
        }
    }
}

/// A problem as its producer reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub key: ProblemKey,
    pub severity: Severity,
    /// What failed, in a few words ("Fillet1 does not build").
    pub title: String,
    /// Why, and what next (the same words as the tree row's tip).
    pub text: String,
    /// Its place in the feature tree (the order of the Problems view).
    pub order: usize,
    pub fix: Option<Fix>,
}

/// Where a problem stands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    /// Raised, not yet [`APPEAR_SECS`] old: not counted, not listed.
    Waiting,
    /// Counted and listed.
    Shown,
    /// Solved at `since`; still listed until [`RESOLVE_SECS`] later.
    Solving { since: f64 },
    /// Solved and no longer listed; remembered until [`REVIVE_SECS`] after `since`.
    Gone { since: f64 },
}

/// A problem that is (or very recently was) current.
#[derive(Debug, Clone)]
pub struct Problem {
    pub id: u64,
    pub report: Report,
    /// When it was first raised (seconds).
    pub since: f64,
    stage: Stage,
    /// The card that told of it, if any.
    card: Option<u64>,
}

impl Problem {
    pub fn key(&self) -> &ProblemKey {
        &self.report.key
    }

    fn current(&self) -> bool {
        matches!(self.stage, Stage::Shown | Stage::Solving { .. })
    }
}

/// Which view of the Messages window is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// What is wrong now.
    #[default]
    Problems,
    /// Everything that was said.
    History,
}

/// The messages of the session, oldest first.
#[derive(Debug, Default)]
pub struct Messages {
    log: Vec<Message>,
    next_id: u64,
    /// The program's time now, in seconds (set once a frame by [`Messages::tick`]).
    pub now: f64,
    /// The list window is open.
    pub open: bool,
    /// Which of its views.
    pub view: View,
    /// The problem a Show from the tree asked for (drawn as chosen in the Problems view).
    pub focus: Option<u64>,
    /// The status string last recorded (a different one is recorded by [`Shell::messages_sync`]).
    seen: String,
    /// The height the toast stack had in the last frame, for placing it clear of the cards.
    pub toast_height: f32,
    problems: Vec<Problem>,
    /// No new card comes up (the pointer is down, a feature dialog previews).
    cards_paused: bool,
    /// Problems that came up while cards were paused: told in one card once they are not.
    untold: Vec<u64>,
    /// The sketch (feature id) whose problems list is open, and the row Previous / Next is at.
    pub sketch_list: Option<i64>,
    pub sketch_at: usize,
    /// Which problems and messages come up as a card by themselves.
    pub popup: Popup,
    /// The warnings that are ignored, by code and document: not counted, no card, listed under
    /// "Ignored" until Stop ignoring.
    ignored: Vec<(&'static str, String)>,
    /// Features that built before a change and do not now: (document, feature) and the name of
    /// the feature whose change stopped them. Forgotten when the feature builds again.
    pub broke_later: std::collections::HashMap<(String, i64), String>,
    /// A report to copy for a problem (a crash: the command, what it was given, what it said).
    pub details: std::collections::HashMap<ProblemKey, String>,
}

impl Messages {
    /// Tell the model the time (seconds): drop the toasts that ran out and move the problems on
    /// (show those that have stood long enough, drop those solved a while ago, close the cards
    /// whose problems are all solved). Returns the text of a card that came up for problems, so
    /// the status line can say it.
    pub fn tick(&mut self, now: f64) -> Option<String> {
        self.now = now;
        self.expire(now);
        self.settle(now)
    }

    /// Record a message at `now`, with `clock` as its time of day. `toast`: whether it also
    /// comes up as a card. Returns its id, or `None` when it repeats the last one (same text and
    /// severity within [`REPEAT_SECS`]).
    pub fn post_at(
        &mut self,
        severity: Severity,
        text: &str,
        toast: bool,
        now: f64,
        clock: String,
    ) -> Option<u64> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if let Some(last) = self.log.last()
            && last.text == text
            && last.severity == severity
            && now - last.at < REPEAT_SECS
        {
            return None;
        }
        self.next_id += 1;
        let id = self.next_id;
        let toast = if toast {
            Toast::Live {
                until: severity.toast_secs().map(|s| now + s),
            }
        } else {
            Toast::No
        };
        self.log.push(Message {
            id,
            severity,
            text: text.to_owned(),
            clock,
            at: now,
            toast,
            problems: vec![],
            solved: None,
        });
        if self.log.len() > LOG_CAP {
            let over = self.log.len() - LOG_CAP;
            self.log.drain(..over);
        }
        Some(id)
    }

    /// [`post_at`](Self::post_at) at the model's own time and the clock of the day; a warning or
    /// an error comes up as a toast.
    pub fn post(&mut self, severity: Severity, text: &str) -> Option<u64> {
        let (now, clock) = (self.now, utc_clock());
        let toast = self.popup.allows(severity);
        self.post_at(severity, text, toast, now, clock)
    }

    /// [`post`](Self::post) for words the window that asked is already showing in place (a
    /// refusal written between its fields and OK): recorded in the History, never a card. The
    /// window is where it is read and where it goes when it is fixed; a sticky error card of
    /// the same words would stay behind after the fix ("inline as the truth",
    /// `docs/RESEARCH-ERROR-UX.md` section 3).
    pub fn post_in_place(&mut self, severity: Severity, text: &str) -> Option<u64> {
        let (now, clock) = (self.now, utc_clock());
        self.post_at(severity, text, false, now, clock)
    }

    /// The latest message (what the status line shows).
    pub fn latest(&self) -> Option<&Message> {
        self.log.last()
    }

    /// The list, newest first.
    pub fn history(&self) -> impl Iterator<Item = &Message> {
        self.log.iter().rev()
    }

    pub fn len(&self) -> usize {
        self.log.len()
    }

    pub fn is_empty(&self) -> bool {
        self.log.is_empty()
    }

    /// Close the toast of message `id` (it stays in the list).
    pub fn dismiss(&mut self, id: u64) {
        if let Some(m) = self.log.iter_mut().find(|m| m.id == id)
            && matches!(m.toast, Toast::Live { .. })
        {
            m.toast = Toast::Gone;
        }
    }

    /// Empty the list and close every toast.
    pub fn clear(&mut self) {
        self.log.clear();
    }

    /// Close the toasts whose time has run out.
    pub fn expire(&mut self, now: f64) {
        for m in &mut self.log {
            if let Toast::Live { until: Some(u) } = m.toast
                && now >= u
            {
                m.toast = Toast::Gone;
            }
        }
    }

    /// The toasts to show now, top of the stack first: errors above everything else (an error
    /// stays until it is closed, so a newer note must not push it out of sight), then newest
    /// first within a severity; at most [`MAX_TOASTS`].
    pub fn toasts(&self) -> Vec<&Message> {
        let mut live: Vec<&Message> = self
            .log
            .iter()
            .rev()
            .filter(|m| matches!(m.toast, Toast::Live { .. }))
            .collect();
        // (a stable sort keeps newest first within each group)
        live.sort_by_key(|m| m.severity != Severity::Error);
        live.truncate(MAX_TOASTS);
        live
    }

    /// Pause the timers for `dt` seconds (the pointer is over the toasts): every timed toast
    /// keeps the time it has left.
    pub fn pause_timers(&mut self, dt: f64) {
        for m in &mut self.log {
            if let Toast::Live { until: Some(u) } = &mut m.toast {
                *u += dt;
            }
        }
    }

    /// Hold new cards back (`true` while the pointer is down on the view or a feature dialog
    /// previews): problems are still counted and listed, and those that came up meanwhile are
    /// told in one card when the hold ends, if they are still there.
    pub fn pause_cards(&mut self, on: bool) {
        self.cards_paused = on;
    }

    pub fn cards_paused(&self) -> bool {
        self.cards_paused
    }

    // ------------------------------------------------------------------------------ problems

    /// Raise a problem: a new one waits [`APPEAR_SECS`] before it shows; one with the same key
    /// is updated in place (its words, severity, place and fix), and one solved a moment ago
    /// comes back as it was. Returns its id.
    pub fn raise(&mut self, report: Report, now: f64) -> u64 {
        if let Some(p) = self
            .problems
            .iter_mut()
            .find(|p| p.report.key == report.key)
        {
            p.report = report;
            p.stage = match p.stage {
                Stage::Waiting => Stage::Waiting,
                Stage::Shown | Stage::Solving { .. } => Stage::Shown,
                Stage::Gone { .. } => {
                    if let Some(c) = p.card
                        && let Some(m) = self.log.iter_mut().find(|m| m.id == c)
                    {
                        // the same card comes back: no new card for a problem that was away
                        // for a moment (one the person closed stays closed)
                        if m.toast == Toast::Solved {
                            m.toast = Toast::Live {
                                until: m.severity.toast_secs().map(|s| now + s),
                            };
                        }
                        m.solved = None;
                    }
                    Stage::Shown
                }
            };
            return p.id;
        }
        self.next_id += 1;
        let id = self.next_id;
        self.problems.push(Problem {
            id,
            report,
            since: now,
            stage: Stage::Waiting,
            card: None,
        });
        id
    }

    /// Say a problem is solved: one that never showed goes at once, one that showed leaves
    /// [`RESOLVE_SECS`] later (unless it is raised again meanwhile).
    pub fn resolve(&mut self, key: &ProblemKey, now: f64) {
        if let Some(at) = self.problems.iter().position(|p| &p.report.key == key) {
            match self.problems[at].stage {
                Stage::Waiting => {
                    let id = self.problems[at].id;
                    self.problems.remove(at);
                    self.untold.retain(|u| *u != id);
                }
                Stage::Shown => self.problems[at].stage = Stage::Solving { since: now },
                Stage::Solving { .. } | Stage::Gone { .. } => {}
            }
        }
    }

    /// The producer of the problems that `mine` says are its own reports the ones it sees now:
    /// each is raised, and every other problem of its own is resolved.
    pub fn sync(&mut self, mine: impl Fn(&ProblemKey) -> bool, now_seen: Vec<Report>, now: f64) {
        let keys: Vec<ProblemKey> = now_seen.iter().map(|r| r.key.clone()).collect();
        for r in now_seen {
            self.raise(r, now);
        }
        let stale: Vec<ProblemKey> = self
            .problems
            .iter()
            .filter(|p| mine(&p.report.key) && !keys.contains(&p.report.key))
            .map(|p| p.report.key.clone())
            .collect();
        for k in stale {
            self.resolve(&k, now);
        }
    }

    /// Whether a problem counts now: current and not ignored.
    fn live(&self, p: &Problem) -> bool {
        p.current() && !self.is_ignored(&p.report.key)
    }

    /// Whether problems of `key`'s code in its document are ignored.
    pub fn is_ignored(&self, key: &ProblemKey) -> bool {
        self.ignored
            .iter()
            .any(|(c, d)| *c == key.code && *d == key.doc)
    }

    /// Ignore the warnings of `key`'s code in its document ("ignore this warning"): they leave the
    /// count and the cards and are listed under "Ignored". Errors are not ignored.
    pub fn ignore(&mut self, key: &ProblemKey) {
        if !self.is_ignored(key) {
            self.ignored.push((key.code, key.doc.clone()));
        }
    }

    /// Take back [`ignore`](Self::ignore): those warnings count and are listed again.
    pub fn stop_ignoring(&mut self, code: &str, doc: &str) {
        self.ignored.retain(|(c, d)| !(*c == code && d == doc));
    }

    /// What is ignored, as (code, document).
    pub fn ignored(&self) -> &[(&'static str, String)] {
        &self.ignored
    }

    /// The current problems that are ignored (the "Ignored" part of the Problems view).
    pub fn ignored_problems(&self) -> Vec<&Problem> {
        self.problems
            .iter()
            .filter(|p| p.current() && self.is_ignored(&p.report.key))
            .collect()
    }

    /// Take a problem away at once (a crash the person has read: nothing will resolve it).
    pub fn dismiss_problem(&mut self, key: &ProblemKey) {
        let now = self.now;
        self.resolve(key, now);
    }

    /// The problems that are current, errors first, then by document and their place in the
    /// tree. Ignored warnings are not among them ([`ignored_problems`](Self::ignored_problems)).
    pub fn problems(&self) -> Vec<&Problem> {
        let mut v: Vec<&Problem> = self.problems.iter().filter(|p| self.live(p)).collect();
        v.sort_by(|a, b| {
            b.report
                .severity
                .cmp(&a.report.severity)
                .then_with(|| a.report.key.doc.cmp(&b.report.key.doc))
                .then_with(|| a.report.order.cmp(&b.report.order))
                .then_with(|| a.id.cmp(&b.id))
        });
        v
    }

    /// Whether something waits on the clock: a problem to show, to leave or to be forgotten, or
    /// problems to be told once cards are no longer held (a frame is asked for then).
    pub fn settling(&self) -> bool {
        !self.untold.is_empty() || self.problems.iter().any(|p| p.stage != Stage::Shown)
    }

    /// A current problem by id (not an ignored one).
    pub fn problem(&self, id: u64) -> Option<&Problem> {
        self.problems.iter().find(|p| p.id == id && self.live(p))
    }

    /// A current problem by key (not an ignored one).
    pub fn problem_of(&self, key: &ProblemKey) -> Option<&Problem> {
        self.problems
            .iter()
            .find(|p| &p.report.key == key && self.live(p))
    }

    /// How many current problems are errors and how many are warnings (ignored ones not).
    pub fn counts(&self) -> (usize, usize) {
        let cur = self.problems.iter().filter(|p| self.live(p));
        cur.fold((0, 0), |(e, w), p| match p.report.severity {
            Severity::Error => (e + 1, w),
            Severity::Warning => (e, w + 1),
            _ => (e, w),
        })
    }

    /// The problems of a card that are still current.
    pub fn card_problems(&self, m: &Message) -> Vec<&Problem> {
        m.problems
            .iter()
            .filter_map(|id| self.problem(*id))
            .collect()
    }

    /// Show what has stood long enough, drop what was solved a while ago, tell the new problems
    /// in one card (unless cards are paused) and close the cards whose problems are all solved.
    fn settle(&mut self, now: f64) -> Option<String> {
        for p in &mut self.problems {
            match p.stage {
                Stage::Solving { since } if now - since >= RESOLVE_SECS => {
                    p.stage = Stage::Gone { since }
                }
                _ => {}
            }
        }
        self.problems
            .retain(|p| !matches!(p.stage, Stage::Gone { since } if now - since >= REVIVE_SECS));
        let keys: Vec<&ProblemKey> = self.problems.iter().map(|p| &p.report.key).collect();
        self.details.retain(|k, _| keys.contains(&k));
        let mut fresh = Vec::new();
        for p in &mut self.problems {
            if p.stage == Stage::Waiting && now - p.since >= APPEAR_SECS {
                p.stage = Stage::Shown;
                fresh.push(p.id);
            }
        }
        self.untold.extend(fresh);
        let mut said = None;
        if !self.cards_paused && !self.untold.is_empty() {
            let ids: Vec<u64> = std::mem::take(&mut self.untold)
                .into_iter()
                .filter(|id| self.problem(*id).is_some())
                .collect();
            said = self.tell(&ids, now);
        }
        // a card goes when every problem it points to is solved (or ignored)
        let current: std::collections::HashSet<u64> = self
            .problems
            .iter()
            .filter(|p| self.live(p))
            .map(|p| p.id)
            .collect();
        for m in &mut self.log {
            if !m.problems.is_empty() && m.solved.is_none() {
                let open = m.problems.iter().any(|id| current.contains(id));
                if !open {
                    m.solved = Some(utc_clock());
                    if matches!(m.toast, Toast::Live { .. }) {
                        m.toast = Toast::Solved;
                    }
                }
            }
        }
        said
    }

    /// One card for problems that came up together: a card that a command put up a moment ago
    /// takes them (it said what was done; now it also points to what is wrong), else a new
    /// card says them. Only warnings and errors come up as a card; the others are listed only.
    fn tell(&mut self, ids: &[u64], now: f64) -> Option<String> {
        let loud: Vec<u64> = ids
            .iter()
            .copied()
            .filter(|id| {
                self.problem(*id)
                    .is_some_and(|p| self.popup.allows(p.report.severity))
            })
            .collect();
        if loud.is_empty() {
            return None;
        }
        let severity = loud
            .iter()
            .filter_map(|id| self.problem(*id))
            .map(|p| p.report.severity)
            .max()
            .unwrap_or(Severity::Warning);
        let recent = self.log.iter().rposition(|m| {
            matches!(m.toast, Toast::Live { .. })
                && m.problems.is_empty()
                && m.severity.toasts()
                && now - m.at <= ATTACH_SECS
        });
        let card = if let Some(at) = recent {
            let m = &mut self.log[at];
            m.problems = loud.clone();
            if severity > m.severity {
                m.severity = severity;
                m.toast = Toast::Live {
                    until: severity.toast_secs().map(|s| m.at + s),
                };
            }
            m.id
        } else {
            let text = self.summary(&loud);
            self.next_id += 1;
            let id = self.next_id;
            self.log.push(Message {
                id,
                severity,
                text,
                clock: utc_clock(),
                at: now,
                toast: Toast::Live {
                    until: severity.toast_secs().map(|s| now + s),
                },
                problems: loud.clone(),
                solved: None,
            });
            if self.log.len() > LOG_CAP {
                let over = self.log.len() - LOG_CAP;
                self.log.drain(..over);
            }
            id
        };
        for p in &mut self.problems {
            if loud.contains(&p.id) {
                p.card = Some(card);
            }
        }
        if recent.is_some() {
            None
        } else {
            self.log.last().map(|m| m.text.clone())
        }
    }

    /// What a card for these problems says: the problem's own words for one, the count and
    /// the names for several ("3 features do not build: Fillet1, Shell1 and Draft1").
    pub fn summary(&self, ids: &[u64]) -> String {
        let ps: Vec<&Problem> = ids.iter().filter_map(|id| self.problem(*id)).collect();
        match ps.as_slice() {
            [] => String::new(),
            [p] => format!("{}. {}", p.report.title, p.report.text),
            many => {
                // features that do not build: by their names
                let all_features = many.iter().all(|p| {
                    matches!(p.report.key.subject, Subject::Feature(_))
                        && p.report.severity == Severity::Error
                });
                let all_later =
                    all_features && many.iter().all(|p| p.report.key.code == BROKE_LATER);
                let head = if all_later {
                    format!("{} features no longer build", many.len())
                } else if all_features {
                    format!("{} features do not build", many.len())
                } else {
                    format!("{} new problems", many.len())
                };
                let names: Vec<String> = many
                    .iter()
                    .map(|p| match &p.report.key.subject {
                        Subject::Feature(_) if all_features => p
                            .report
                            .title
                            .trim_end_matches(" does not build")
                            .trim_end_matches(" no longer builds")
                            .to_owned(),
                        _ => p.report.title.clone(),
                    })
                    .collect();
                format!("{head}: {}", and_list(&names))
            }
        }
    }

    /// Seconds until the next toast runs out (to ask for a frame then).
    pub fn next_expiry(&self, now: f64) -> Option<f64> {
        self.toasts()
            .iter()
            .filter_map(|m| match m.toast {
                Toast::Live { until: Some(u) } => Some((u - now).max(0.0)),
                _ => None,
            })
            .reduce(f64::min)
    }
}

/// The time of day in UTC, "HH:MM:SS" (no time-zone library is used).
pub fn utc_clock() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let day = secs % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, day % 3600 / 60, day % 60)
}

/// The severity of a plain status line, read from its words: "failed", "could not", "cannot" and
/// the like are errors; "note:" and a few others warn; "Saved ..." is a success. Everything else
/// is information.
pub fn classify(text: &str) -> Severity {
    let l = text.to_lowercase();
    const ERROR: [&str; 9] = [
        "failed",
        "could not",
        "couldn't",
        "cannot",
        "can't",
        "unable to",
        "error",
        "not found",
        "is not valid",
    ];
    if ERROR.iter().any(|w| l.contains(w)) {
        return Severity::Error;
    }
    const WARN: [&str; 8] = [
        "warning",
        ". note:",
        "over-constrained",
        "conflict",
        "dropped",
        "skipped",
        "did not",
        "nothing was",
    ];
    if WARN.iter().any(|w| l.contains(w)) {
        return Severity::Warning;
    }
    const DONE: [&str; 5] = ["saved ", "exported", "imported", "brought in", "recovered "];
    if DONE.iter().any(|w| l.starts_with(w)) {
        return Severity::Success;
    }
    Severity::Info
}

impl Shell {
    /// Say `text` in the status line with a severity: it is recorded in the Messages list, and a
    /// warning or an error also comes up as a toast card.
    pub fn notify(&mut self, severity: Severity, text: impl Into<String>) {
        let text = text.into();
        self.status = text.clone();
        self.msgs.seen = text.clone();
        self.msgs.post(severity, &text);
    }

    /// [`notify`](Self::notify) for a refusal the window that sent the command shows inside
    /// itself: the status line and the History have it, no toast card repeats it.
    pub fn notify_in_place(&mut self, severity: Severity, text: impl Into<String>) {
        let text = text.into();
        self.status = text.clone();
        self.msgs.seen = text.clone();
        self.msgs.post_in_place(severity, &text);
    }

    /// Record a status string that was set the plain way, with the severity its words show.
    pub fn messages_sync(&mut self) {
        if self.status != self.msgs.seen {
            let text = self.status.clone();
            self.msgs.seen = text.clone();
            self.msgs.post(classify(&text), &text);
        }
    }

    /// Tell the model what is wrong now, then move it on to `now`: every feature of every open
    /// document that does not build, and the sketch being edited when it does not solve. Cards
    /// are held back while the pointer is down (a drag) or a feature dialog is open (its
    /// preview says the problem in place). A card that comes up is also said in the status line.
    pub fn problems_sync(&mut self, now: f64, pointer_down: bool) {
        let mut docs = Vec::new();
        let undo = self.live.as_ref().is_some_and(|l| !l.undo.is_empty());
        for d in &self.docs {
            let doc = problem_doc(d);
            // a feature that builds again no longer counts as broken by a change
            self.msgs.broke_later.retain(|(bd, id), _| {
                *bd != doc || d.features.iter().any(|f| f.id == *id && f.error.is_some())
            });
            let reports = feature_reports(d, &doc, &self.msgs.broke_later, undo);
            // (only the codes of this producer: other code raises problems of features too)
            self.msgs.sync(
                |k| {
                    matches!(k.subject, Subject::Feature(_))
                        && k.doc == doc
                        && sf_part::problems::FEATURE_CODES.contains(&k.code)
                },
                reports,
                now,
            );
            docs.push(doc);
        }
        // the problems of documents that were closed (a crash stays until it is dismissed)
        self.msgs.sync(
            |k| !docs.contains(&k.doc) && !matches!(k.subject, Subject::Command(_)),
            vec![],
            now,
        );
        self.msgs.broke_later.retain(|(d, _), _| docs.contains(d));
        let reports = self.sketch_reports();
        self.msgs.sync(
            |k| matches!(k.code, SKETCH_CONFLICT | SKETCH_UNSOLVED),
            reports,
            now,
        );
        let reports = self.bolt_reports();
        self.msgs
            .sync(|k| k.code == crate::boltui::MISFIT, reports, now);
        let dragging = self
            .sketch
            .as_ref()
            .is_some_and(|e| e.drag.is_some() || e.drag_shape.is_some());
        self.msgs
            .pause_cards(pointer_down || dragging || self.dialog.is_some());
        if let Some(said) = self.msgs.tick(now) {
            self.status = said.clone();
            self.msgs.seen = said;
        }
    }

    /// What the sketch being edited reports: one problem for the sketch when it does not solve.
    fn sketch_reports(&self) -> Vec<Report> {
        let Some(e) = &self.sketch else {
            return vec![];
        };
        let (Some(v), Some(d)) = (&e.view, self.docs.get(e.doc)) else {
            return vec![];
        };
        let order = d
            .features
            .iter()
            .position(|f| f.id == e.feature)
            .unwrap_or(0);
        let name = if v.name.is_empty() {
            "The sketch".to_owned()
        } else {
            v.name.clone()
        };
        let key = |code| ProblemKey {
            code,
            doc: problem_doc(d),
            subject: Subject::Sketch(e.feature),
        };
        if !v.conflicts.is_empty() {
            let names: Vec<String> = v
                .conflicts
                .iter()
                .map(|c| constraint_name(v, c.constraint, &c.name, &c.description))
                .collect();
            let verb = if names.len() == 1 {
                "conflicts"
            } else {
                "conflict"
            };
            return vec![Report {
                key: key(SKETCH_CONFLICT),
                severity: Severity::Warning,
                title: format!("{name} not solved"),
                text: format!(
                    "{} {verb} with the others, so the sketch cannot hold them all. They are \
                     marked in the sketch: delete one of them, or undo the last change.",
                    and_list(&names)
                ),
                order,
                fix: Some(Fix::Undo),
            }];
        }
        if !v.solved {
            return vec![Report {
                key: key(SKETCH_UNSOLVED),
                severity: Severity::Warning,
                title: format!("{name} not solved"),
                text: "The constraints cannot all be met from here. Undo the last change, or \
                       delete a dimension that pulls against the others."
                    .to_owned(),
                order,
                fix: Some(Fix::Undo),
            }];
        }
        vec![]
    }

    /// Whether `fix` can work now: Undo only while there is something to undo, the others only
    /// with a session to send them to (an action that cannot work is not offered).
    pub fn fix_works(&self, fix: Fix) -> bool {
        match (fix, &self.live) {
            (Fix::CopyDetails, _) => true,
            (Fix::Undo, Some(l)) => !l.undo.is_empty(),
            (Fix::EditFeature(_) | Fix::EditSketch(_) | Fix::UpdateBolts(_), Some(_)) => true,
            (_, None) => false,
        }
    }

    /// Run a problem's fix.
    pub fn run_fix(&mut self, fix: Fix) {
        if !self.fix_works(fix) {
            return;
        }
        match fix {
            Fix::Undo => self.run_command("Undo"),
            Fix::EditFeature(id) => self.feature_edit_request(id),
            Fix::EditSketch(id) => self.sketch_enter(id),
            Fix::UpdateBolts(id) => self.bolt_put_right(id),
            // (the card or the row copies its own problem's details)
            Fix::CopyDetails => {}
        }
    }

    /// What a command answered, for the problems: a command that crashed is an error with a
    /// report to copy (`internal.crash`); features that a change stopped from building are
    /// remembered with that change (`rebuild.broke_later`). Called first in
    /// [`Shell::answered`]; it never takes the answer away from the others.
    pub fn problems_answered(&mut self, name: &str, result: &serde_json::Value) {
        let e = &result["error"];
        if result["ok"] != serde_json::json!(true) && e["code"] == "internal_error" {
            let doc = self
                .docs
                .get(self.active)
                .map(problem_doc)
                .unwrap_or_default();
            let order = self.docs.get(self.active).map_or(0, |d| d.features.len());
            let report = crash_report(name, result);
            let words = format!(
                "{} {}",
                e["message"].as_str().unwrap_or("It crashed."),
                e["hint"].as_str().unwrap_or(
                    "This is a bug in Norse ParaCAD. The document is as it was before the command."
                )
            );
            let phrase = crate::actions::command_phrase(name);
            let now = self.msgs.now;
            self.msgs.raise(
                Report {
                    key: ProblemKey {
                        code: INTERNAL_CRASH,
                        doc,
                        subject: Subject::Command(name.to_owned()),
                    },
                    severity: Severity::Error,
                    title: format!("{phrase} crashed"),
                    text: format!("{words} Copy the details for a report."),
                    order,
                    fix: Some(Fix::CopyDetails),
                },
                now,
            );
            self.msgs.details.insert(
                ProblemKey {
                    code: INTERNAL_CRASH,
                    doc: self
                        .docs
                        .get(self.active)
                        .map(problem_doc)
                        .unwrap_or_default(),
                    subject: Subject::Command(name.to_owned()),
                },
                report,
            );
            return;
        }
        if let Some(list) = result["result"]["broke_later"].as_array() {
            for b in list {
                if let (Some(doc), Some(id)) = (b["doc"].as_str(), b["feature"].as_i64()) {
                    let changed = b["changed"].as_str().unwrap_or("an earlier feature");
                    self.msgs
                        .broke_later
                        .insert((doc.to_owned(), id), changed.to_owned());
                }
            }
        }
    }

    /// Show what a problem is about: the feature chosen in the tree (in its document), or the
    /// sketch's own problems list.
    pub fn show_problem(&mut self, key: &ProblemKey) {
        let Some(i) = self.docs.iter().position(|d| problem_doc(d) == key.doc) else {
            if matches!(key.subject, Subject::Command(_) | Subject::None) {
                self.msgs.open = true;
                self.msgs.view = View::Problems;
            }
            return;
        };
        match &key.subject {
            Subject::Feature(id) => {
                let id = *id;
                self.active = i;
                self.docs[i].selected_feature = Some(id);
                if let Some(f) = self.docs[i].features.iter().find(|f| f.id == id) {
                    self.status = format!("{} is chosen in the tree", f.name);
                }
            }
            Subject::Sketch(id) => {
                let id = *id;
                if self.sketch.as_ref().is_none_or(|e| e.feature != id) {
                    self.active = i;
                    self.sketch_enter(id);
                }
                self.msgs.sketch_list = Some(id);
            }
            Subject::Bolted(_) => {
                self.active = i;
                self.bolt_open(None);
            }
            Subject::None | Subject::Command(_) => {
                self.msgs.open = true;
                self.msgs.view = View::Problems;
                self.msgs.focus = self.msgs.problem_of(key).map(|p| p.id);
            }
        }
    }

    /// Open the Problems view with the problem of feature `id` chosen (the tree's "Show
    /// problem").
    pub fn show_feature_problem(&mut self, doc: usize, id: i64) {
        let Some(d) = self.docs.get(doc) else {
            return;
        };
        let doc = problem_doc(d);
        // the feature's error first (it may have a note as well)
        self.msgs.focus = self
            .msgs
            .problems()
            .into_iter()
            .find(|p| p.report.key.doc == doc && p.report.key.subject == Subject::Feature(id))
            .map(|p| p.id);
        self.msgs.open = true;
        self.msgs.view = View::Problems;
    }
}

/// The key of a document's problems: the session's id for it, else its title.
pub fn problem_doc(d: &crate::docs::Doc) -> String {
    d.id.clone().unwrap_or_else(|| d.title.clone())
}

/// The problems of the features of `d`: one for every feature that does not build (not those
/// suppressed or past the rollback mark: they are not built at all), with the catalogue code of
/// its error and its plain words (`sf_part::problems`); a feature that a change stopped from
/// building (in `broke`) says which change (`rebuild.broke_later`, with Undo when `undo` can
/// work); and a warning for each note of the rebuild (a reference that was guessed or partly
/// lost).
fn feature_reports(
    d: &crate::docs::Doc,
    doc: &str,
    broke: &std::collections::HashMap<(String, i64), String>,
    undo: bool,
) -> Vec<Report> {
    let mut out = Vec::new();
    for (i, f) in d
        .features
        .iter()
        .enumerate()
        .filter(|(i, f)| !f.suppressed && !d.rollback.is_some_and(|b| *i >= b))
    {
        let edit = if matches!(f.kind.as_str(), "sketch") {
            Some(Fix::EditSketch(f.id))
        } else if crate::featuredlg::spec_of_type(&f.kind).is_some() {
            Some(Fix::EditFeature(f.id))
        } else {
            None
        };
        let key = |code| ProblemKey {
            code,
            doc: doc.to_owned(),
            subject: Subject::Feature(f.id),
        };
        if let Some(err) = &f.error {
            let waits = crate::actions::script_wait_words(err);
            let code = sf_part::problems::error_code(err);
            let words = sf_part::problems::error_words(err);
            out.push(match (waits, broke.get(&(doc.to_owned(), f.id))) {
                (Some(w), _) => Report {
                    key: key(FEATURE_FAILED),
                    severity: Severity::Warning,
                    title: format!("{} waits for its rules", f.name),
                    text: w,
                    order: i,
                    fix: edit,
                },
                (None, Some(changed)) => Report {
                    key: key(BROKE_LATER),
                    severity: Severity::Error,
                    title: format!("{} no longer builds", f.name),
                    text: format!("The change to {changed} stopped it from building. {words}"),
                    order: i,
                    fix: if undo { Some(Fix::Undo) } else { edit },
                },
                (None, None) => Report {
                    key: key(code),
                    severity: Severity::Error,
                    title: format!("{} does not build", f.name),
                    text: words,
                    order: i,
                    fix: edit,
                },
            });
        }
        for n in &f.notes {
            out.push(Report {
                key: key(n.code),
                severity: Severity::Warning,
                title: match n.code {
                    sf_part::problems::REFS_FALLBACK => format!("{} guessed a reference", f.name),
                    _ => format!("{} lost part of its selection", f.name),
                },
                text: n.text.clone(),
                order: i,
                fix: edit,
            });
        }
    }
    out
}

/// The report a crash's Copy details puts on the clipboard: the program, the command, what it
/// was given and what it said.
fn crash_report(name: &str, result: &serde_json::Value) -> String {
    let e = &result["error"];
    let d = &e["details"];
    let args = d.get("args").map_or_else(String::new, |a| {
        serde_json::to_string(a).unwrap_or_default()
    });
    format!(
        "Norse ParaCAD {}\nCommand: {name}\nArguments: {args}\nMessage: {}\nPanic: {}\nCode: {}",
        env!("CARGO_PKG_VERSION"),
        e["message"].as_str().unwrap_or_default(),
        d["panic"].as_str().unwrap_or_default(),
        e["code"].as_str().unwrap_or_default(),
    )
}

/// How a constraint is named to the person: a dimension by its name (d3), the others by what
/// they hold ("horizontal line 4").
fn constraint_name(
    v: &crate::sketchedit::SketchView,
    id: u64,
    name: &str,
    description: &str,
) -> String {
    if !name.is_empty() {
        return name.to_owned();
    }
    if let Some(c) = v.constraints.iter().find(|c| c.id == id)
        && c.is_dimension()
    {
        return c.name.clone();
    }
    if description.is_empty() {
        "a constraint".to_owned()
    } else {
        description.to_owned()
    }
}

/// "a", "a and b", "a, b and c".
pub fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The mark of a severity, painted in a square of `side` points: an "i" in a ring, a tick, a
/// triangle with a bar, a cross in a ring. A screen reader reads the severity's word.
pub fn mark(ui: &mut Ui, severity: Severity, side: f32) -> Response {
    let t = theme::tokens_of(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, severity.label()));
    if ui.is_rect_visible(rect) {
        paint_mark(ui, rect, severity, severity.colour(&t));
    }
    r
}

fn paint_mark(ui: &Ui, rect: Rect, severity: Severity, c: Color32) {
    let p = ui.painter();
    let w = Stroke::new(1.6, c);
    let m = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;
    match severity {
        Severity::Info => {
            p.circle_stroke(m, r, w);
            p.circle_filled(pos2(m.x, m.y - r * 0.42), 1.1, c);
            p.line_segment([pos2(m.x, m.y - r * 0.08), pos2(m.x, m.y + r * 0.5)], w);
        }
        Severity::Success => {
            p.circle_stroke(m, r, w);
            p.line_segment(
                [
                    pos2(m.x - r * 0.45, m.y + r * 0.02),
                    pos2(m.x - r * 0.1, m.y + r * 0.38),
                ],
                w,
            );
            p.line_segment(
                [
                    pos2(m.x - r * 0.1, m.y + r * 0.38),
                    pos2(m.x + r * 0.5, m.y - r * 0.32),
                ],
                w,
            );
        }
        Severity::Warning => {
            let top = pos2(m.x, m.y - r);
            let l = pos2(m.x - r * 1.05, m.y + r * 0.8);
            let rr = pos2(m.x + r * 1.05, m.y + r * 0.8);
            p.add(egui::Shape::closed_line(vec![top, rr, l], w));
            p.line_segment([pos2(m.x, m.y - r * 0.3), pos2(m.x, m.y + r * 0.25)], w);
            p.circle_filled(pos2(m.x, m.y + r * 0.55), 1.0, c);
        }
        Severity::Error => {
            p.circle_stroke(m, r, w);
            let k = r * 0.42;
            p.line_segment([pos2(m.x - k, m.y - k), pos2(m.x + k, m.y + k)], w);
            p.line_segment([pos2(m.x - k, m.y + k), pos2(m.x + k, m.y - k)], w);
        }
    }
}

/// The side of a mark that sits in a line of text.
pub fn mark_side(ui: &Ui) -> f32 {
    ui.text_style_height(&egui::TextStyle::Body).max(14.0)
}

// ---------------------------------------------------------------------------------- the toasts

/// Where the stack of toast cards goes: its bottom-right corner is put at the bottom right of
/// `view`, then moved left of, or above, whatever of `obstacles` (cards, pills, the navigation
/// cube) it would cover. `size` is the stack's width and height. Always inside `view` when it
/// fits.
pub fn toast_rect(view: Rect, obstacles: &[Rect], size: egui::Vec2) -> Rect {
    let gap = space::MD;
    let w = size.x.min((view.width() - 2.0 * gap).max(1.0));
    let h = size.y.min((view.height() - 2.0 * gap).max(1.0));
    let mut r = Rect::from_min_size(
        pos2(view.right() - gap - w, view.bottom() - gap - h),
        vec2(w, h),
    );
    for _ in 0..12 {
        let Some(o) = obstacles.iter().find(|o| o.intersects(r)) else {
            break;
        };
        let left = o.left() - gap - w;
        if left >= view.left() + gap {
            r = Rect::from_min_size(pos2(left, r.top()), r.size());
        } else {
            let above = o.top() - gap - h;
            if above >= view.top() + gap {
                r = Rect::from_min_size(pos2(view.right() - gap - w, above), r.size());
            } else {
                break;
            }
        }
    }
    r
}

/// The status bar's left part: the mark and the message, one click target. True when it was
/// clicked (the caller opens or closes the list). The line is a polite live region: a screen
/// reader says a new line when it is idle.
pub fn status_line(ui: &mut Ui, severity: Severity, text: &str) -> bool {
    let t = theme::tokens_of(ui);
    let side = mark_side(ui);
    let mut clicked = false;
    ui.horizontal(|ui| {
        let m = mark(ui, severity, side);
        let l = ui.add(
            egui::Label::new(RichText::new(text).size(theme::text::CAPTION).color(t.text))
                .sense(Sense::click())
                .truncate(),
        );
        ui.ctx().accesskit_node_builder(l.id, |n| {
            n.set_live(egui::accesskit::Live::Polite);
        });
        let l = crate::tips::on(l, TIP_KEYS[0], "Messages", None);
        clicked = l.clicked() || m.clicked();
        if l.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    });
    clicked
}

/// The status bar's count of the problems there are now: the error mark and how many, the
/// warning mark and how many (a mark and a number, never a colour alone), only those that are
/// not nought (`counts` is [`Messages::counts`]). True when it was clicked (the caller opens the
/// Problems view).
pub fn problem_count(ui: &mut Ui, counts: (usize, usize)) -> bool {
    let (errors, warnings) = counts;
    if errors == 0 && warnings == 0 {
        return false;
    }
    let t = theme::tokens_of(ui);
    let side = mark_side(ui);
    let mut clicked = false;
    for (sev, n, one, many) in [
        (Severity::Error, errors, "error", "errors"),
        (Severity::Warning, warnings, "warning", "warnings"),
    ] {
        if n == 0 {
            continue;
        }
        let name = format!("{n} {}", if n == 1 { one } else { many });
        let r = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                if ui.is_rect_visible(rect) {
                    paint_mark(ui, rect, sev, sev.colour(&t));
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(n.to_string())
                            .size(theme::text::CAPTION)
                            .color(t.text),
                    )
                    .selectable(false),
                );
            })
            .response;
        let r = ui.interact(r.rect, ui.id().with(("problem-count", one)), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
        let r = crate::tips::on(r, TIP_KEYS[3], "Problems", None);
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        clicked |= r.clicked();
    }
    clicked
}

/// A text link (underlined, in the text colour so its contrast is the text's): "Show".
pub fn link(ui: &mut Ui, text: &str, name: &str) -> Response {
    let t = theme::tokens_of(ui);
    let r = ui.add(
        egui::Label::new(RichText::new(text).underline().color(t.text))
            .selectable(false)
            .sense(Sense::click()),
    );
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Link, true, name));
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r
}

/// The one action button of a card or a Problems row: the accent mixed into the surface
/// (`accent_soft`) with the text colour on it.
pub fn fix_button(ui: &mut Ui, label: &str) -> Response {
    let t = theme::tokens_of(ui);
    let r = ui.add(
        egui::Button::new(RichText::new(label).color(t.text))
            .fill(t.accent_soft)
            .stroke(Stroke::new(stroke::HAIRLINE, t.border)),
    );
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    r
}

/// What a card shows, worked out from the problems it points to (so it says what is wrong now).
struct Card {
    id: u64,
    severity: Severity,
    title: String,
    text: String,
    /// What Show selects (for one problem), or open the Problems view (`Subject::None`).
    show: Option<ProblemKey>,
    fix: Option<Fix>,
    /// What a screen reader says of it, severity first.
    said: String,
}

fn card_of(msgs: &Messages, m: &Message) -> Card {
    let ps = msgs.card_problems(m);
    match ps.as_slice() {
        [] => Card {
            id: m.id,
            severity: m.severity,
            title: m.severity.label().to_owned(),
            text: m.text.clone(),
            show: None,
            fix: None,
            said: format!("{}: {}", m.severity.label(), m.text),
        },
        [p] => Card {
            id: m.id,
            severity: p.report.severity,
            title: p.report.title.clone(),
            text: p.report.text.clone(),
            show: Some(p.report.key.clone()),
            fix: p.report.fix,
            said: format!(
                "{}: {}. {}",
                p.report.severity.label(),
                p.report.title,
                p.report.text
            ),
        },
        many => {
            let ids: Vec<u64> = many.iter().map(|p| p.id).collect();
            let summary = msgs.summary(&ids);
            let (title, text) = summary
                .split_once(": ")
                .map_or((summary.clone(), String::new()), |(a, b)| {
                    (a.to_owned(), format!("{b}. They are listed in Problems."))
                });
            let severity = many
                .iter()
                .map(|p| p.report.severity)
                .max()
                .unwrap_or(m.severity);
            Card {
                id: m.id,
                said: format!("{}: {title}. {text}", severity.label()),
                severity,
                title,
                text,
                show: Some(ProblemKey {
                    code: "",
                    doc: String::new(),
                    subject: Subject::None,
                }),
                fix: None,
            }
        }
    }
}

/// The toast cards, over the view. Called after the middle of the window is drawn, so the view
/// and the floating cards are known. First the problems are brought up to date
/// ([`Shell::problems_sync`]).
pub fn toasts_ui(ctx: &Context, shell: &mut Shell) {
    let now = ctx.input(|i| i.time);
    let down = ctx.input(|i| i.pointer.any_down());
    shell.problems_sync(now, down);
    if shell.msgs.settling() {
        // a problem waits to show or to leave: look again then
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(APPEAR_SECS / 2.0));
    }
    let cards: Vec<Card> = shell
        .msgs
        .toasts()
        .iter()
        .map(|m| card_of(&shell.msgs, m))
        .collect();
    if let Some(wait) = shell.msgs.next_expiry(now) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait + 0.05));
    }
    if cards.is_empty() {
        shell.msgs.toast_height = 0.0;
        return;
    }
    let view = toast_view(shell, ctx);
    let width = TOAST_WIDTH.min((view.width() - 2.0 * space::MD).max(120.0));
    let last = if shell.msgs.toast_height > 0.0 {
        shell.msgs.toast_height
    } else {
        64.0 * cards.len() as f32
    };
    let mut obstacles = crate::floating::over_view_rects(&shell.cards);
    if shell.layout == theme::Layout::Floating
        && let Some((cw, ch)) =
            crate::autofit::cube_corner((f64::from(view.width()), f64::from(view.height())))
    {
        obstacles.push(Rect::from_min_size(
            pos2(view.right() - cw as f32, view.top()),
            vec2(cw as f32, ch as f32),
        ));
    }
    if shell.layout != theme::Layout::Floating {
        obstacles.clear();
    }
    // and clear of the windows open over the view, in either layout (a feature dialog, the joint
    // window ...): a card over a window's OK took the click meant for it
    obstacles.extend(open_windows(ctx, view));
    let place = toast_rect(view, &obstacles, vec2(width, last));
    let t = theme::tokens(ctx);
    let mut closed = Vec::new();
    let mut show = None;
    let mut fix = None;
    let works: Vec<bool> = cards
        .iter()
        .map(|c| c.fix.is_some_and(|f| shell.fix_works(f)))
        .collect();
    let r = egui::Area::new(egui::Id::new("norse-toasts"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(place.left(), place.bottom()))
        .pivot(Align2::LEFT_BOTTOM)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = space::SM;
            // the top of the stack first: errors, then the newest
            for (c, works) in cards.iter().zip(&works) {
                let frame = Frame::new()
                    .fill(t.overlay)
                    .stroke(Stroke::new(stroke::HAIRLINE, t.border))
                    .corner_radius(CornerRadius::same(radius::XL.round() as u8))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: t.shadow_popup,
                    })
                    .inner_margin(Margin::same(space::LG as i8));
                let card = frame.show(ui, |ui| {
                    ui.set_width(width - 2.0 * space::LG);
                    ui.horizontal_top(|ui| {
                        mark(ui, c.severity, mark_side(ui));
                        ui.vertical(|ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&c.title).strong().color(t.text))
                                    .selectable(false),
                            );
                            ui.add(egui::Label::new(RichText::new(&c.text).color(t.text)).wrap());
                        });
                    });
                    ui.horizontal(|ui| {
                        if let Some(k) = &c.show {
                            let l = link(ui, "Show", "Show");
                            if crate::tips::on(l, TIP_KEYS[6], "Show", None).clicked() {
                                show = Some(k.clone());
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let b = crate::dialogshell::secondary_button(ui, "Close", true);
                            if crate::tips::on(b, TIP_KEYS[1], "Close", None).clicked() {
                                closed.push(c.id);
                            }
                            if let Some(f) = c.fix
                                && *works
                            {
                                let b = fix_button(ui, f.label());
                                if crate::tips::on(b, f.tip_key(), f.label(), None).clicked() {
                                    fix = Some((f, c.show.clone()));
                                }
                            }
                        });
                    });
                });
                card.response
                    .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &c.said));
                // an error is said at once (assertive), the rest when the reader is idle
                let live = if c.severity == Severity::Error {
                    egui::accesskit::Live::Assertive
                } else {
                    egui::accesskit::Live::Polite
                };
                ctx.accesskit_node_builder(card.response.id, |n| n.set_live(live));
            }
        });
    shell.msgs.toast_height = r.response.rect.height();
    // the timers wait while the pointer is over the cards
    if ctx
        .pointer_hover_pos()
        .is_some_and(|p| r.response.rect.contains(p))
    {
        let dt = f64::from(ctx.input(|i| i.stable_dt));
        shell.msgs.pause_timers(dt);
        ctx.request_repaint();
    }
    for id in closed {
        shell.msgs.dismiss(id);
    }
    if let Some(k) = show {
        shell.show_problem(&k);
    }
    match fix {
        Some((Fix::CopyDetails, Some(k))) => shell.copy_details(ctx, &k),
        Some((f, _)) => shell.run_fix(f),
        None => {}
    }
}

impl Shell {
    /// Put a problem's report on the clipboard (Copy details of a crash).
    pub fn copy_details(&mut self, ctx: &Context, key: &ProblemKey) {
        if let Some(p) = self.msgs.problem_of(key) {
            let text = self
                .msgs
                .details
                .get(key)
                .cloned()
                .unwrap_or_else(|| format!("{}. {}", p.report.title, p.report.text));
            ctx.copy_text(text);
            self.status = "Copied the details of the problem".into();
            self.msgs.seen = self.status.clone();
        }
    }
}

/// The windows open over `view` (egui windows live on the middle layer; menus, tooltips and the
/// cards themselves are above it), as rectangles for the toasts to keep clear of.
fn open_windows(ctx: &Context, view: Rect) -> Vec<Rect> {
    ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| l.order == egui::Order::Middle)
            .filter_map(|l| m.area_rect(l.id))
            .filter(|r| r.is_positive() && r.intersects(view))
            .collect()
    })
}

/// The rectangle toasts stand in: the active 3D view when it is known, else the middle of the
/// window.
fn toast_view(shell: &Shell, ctx: &Context) -> Rect {
    if let Some(r) = shell.viewport_rects.get(&shell.active).copied()
        && r.is_positive()
        && shell.layout != theme::Layout::Floating
    {
        return r;
    }
    if shell.central.is_positive() {
        shell.central
    } else {
        ctx.content_rect()
    }
}

/// The id of the Messages window (for tests and placement).
pub const WINDOW_ID: &str = "norse-messages";

/// What a Problems row asks for.
enum RowAct {
    Show(ProblemKey),
    Fix(Fix),
    Copy(String),
    Suppress(String, i64),
    RollBack(String, i64),
    CopyDetails(ProblemKey),
    Ignore(ProblemKey),
    StopIgnoring(&'static str, String),
    Dismiss(ProblemKey),
}

/// The Messages window: *Problems* (what is wrong now, errors first, in tree order, each with
/// Show, its fix and the feature's other actions) and *History* (what was said, newest first,
/// with the time, Copy and Clear).
pub fn list_ui(ctx: &Context, shell: &mut Shell) {
    crate::sketchproblems::list_ui(ctx, shell);
    crate::overconstrain::ask_ui(ctx, shell);
    if !shell.msgs.open {
        return;
    }
    let t = theme::tokens(ctx);
    let purpose = match shell.msgs.view {
        View::Problems => "What is wrong now, errors first, in the order of the tree.",
        View::History => "What the status line said, newest first. Times are UTC.",
    };
    let head = crate::dialogshell::Head::new("Messages")
        .purpose(Some(purpose))
        .closable();
    let mut clear = false;
    let mut close = false;
    let mut copy_all = false;
    let mut act: Option<RowAct> = None;
    let history: Vec<(Severity, String, String, Option<String>)> = shell
        .msgs
        .history()
        .map(|m| {
            (
                m.severity,
                m.clock.clone(),
                m.text.clone(),
                m.solved.clone(),
            )
        })
        .collect();
    // the active document's problems first
    let active = shell.docs.get(shell.active).map(problem_doc);
    let mut problems: Vec<(Problem, bool)> = shell
        .msgs
        .problems()
        .into_iter()
        .map(|p| (p.clone(), p.report.fix.is_some_and(|f| shell.fix_works(f))))
        .collect();
    problems.sort_by_key(|(p, _)| Some(&p.report.key.doc) != active.as_ref());
    let ignored: Vec<Problem> = shell.msgs.ignored_problems().into_iter().cloned().collect();
    let titles: std::collections::HashMap<String, String> = shell
        .docs
        .iter()
        .map(|d| (problem_doc(d), d.title.clone()))
        .collect();
    let can_act = shell.live.is_some();
    let focus = shell.msgs.focus;
    let mut view = shell.msgs.view;
    let w = egui::Window::new("Messages")
        .anchor(
            Align2::LEFT_BOTTOM,
            vec2(space::MD, -(space::XXXL + space::MD)),
        )
        .resizable(false)
        .fixed_size(vec2(440.0_f32.min(ctx.content_rect().width() - 16.0), 0.0));
    let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW_ID), w, &head, |ui| {
        let (e, wn) = (
            problems
                .iter()
                .filter(|(p, _)| p.report.severity == Severity::Error)
                .count(),
            problems
                .iter()
                .filter(|(p, _)| p.report.severity == Severity::Warning)
                .count(),
        );
        let label = if problems.is_empty() {
            "Problems".to_owned()
        } else {
            format!("Problems ({})", e + wn)
        };
        let rs = crate::theme::paint::segmented(
            ui,
            &mut view,
            &[
                (View::Problems, label.as_str(), "Problems"),
                (View::History, "History", "History"),
            ],
        );
        for (r, (k, title)) in rs
            .into_iter()
            .zip([(TIP_KEYS[4], "Problems"), (TIP_KEYS[5], "History")])
        {
            crate::tips::on(r, k, title, None);
        }
        ui.add_space(space::SM);
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() * 0.4).clamp(120.0, 320.0))
            .min_scrolled_height((ctx.content_rect().height() * 0.4).clamp(120.0, 320.0))
            .auto_shrink([false, true])
            .show(ui, |ui| match view {
                View::Problems => {
                    if problems.is_empty() && ignored.is_empty() {
                        crate::theme::panel::empty(ui, "Nothing is wrong: everything builds.");
                    } else if problems.is_empty() {
                        crate::theme::panel::empty(
                            ui,
                            "Nothing is wrong apart from what is ignored.",
                        );
                    }
                    let several_docs = problems
                        .iter()
                        .any(|(p, _)| Some(&p.report.key.doc) != active.as_ref());
                    let mut last_doc: Option<&str> = None;
                    for (p, works) in &problems {
                        if several_docs && last_doc != Some(p.report.key.doc.as_str()) {
                            let name = titles
                                .get(&p.report.key.doc)
                                .cloned()
                                .unwrap_or_else(|| p.report.key.doc.clone());
                            crate::dialogshell::section(ui, &name);
                            last_doc = Some(p.report.key.doc.as_str());
                        }
                        let chosen = focus == Some(p.id);
                        let row = Frame::new()
                            .fill(if chosen {
                                t.accent_soft
                            } else {
                                Color32::TRANSPARENT
                            })
                            .corner_radius(CornerRadius::same(radius::MD.round() as u8))
                            .inner_margin(Margin::same(space::XS as i8))
                            .show(ui, |ui| {
                                ui.horizontal_top(|ui| {
                                    mark(ui, p.report.severity, mark_side(ui));
                                    ui.vertical(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&p.report.title)
                                                    .strong()
                                                    .color(t.text),
                                            )
                                            .selectable(false),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&p.report.text).color(t.text),
                                            )
                                            .wrap(),
                                        );
                                        ui.horizontal_wrapped(|ui| {
                                            problem_row_actions(ui, p, *works, can_act, &mut act);
                                        });
                                    });
                                });
                            });
                        let said = format!(
                            "{}: {}. {}",
                            p.report.severity.label(),
                            p.report.title,
                            p.report.text
                        );
                        row.response
                            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &said));
                    }
                    if !ignored.is_empty() {
                        crate::dialogshell::section(ui, &format!("Ignored ({})", ignored.len()));
                        for p in &ignored {
                            ui.horizontal_top(|ui| {
                                mark(ui, p.report.severity, mark_side(ui));
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&p.report.title).color(t.text_muted),
                                        )
                                        .selectable(false),
                                    );
                                    let b = crate::dialogshell::secondary_button(
                                        ui,
                                        "Stop ignoring",
                                        true,
                                    );
                                    if crate::tips::on(b, TIP_KEYS[12], "Stop ignoring", None)
                                        .clicked()
                                    {
                                        act = Some(RowAct::StopIgnoring(
                                            p.report.key.code,
                                            p.report.key.doc.clone(),
                                        ));
                                    }
                                });
                            });
                        }
                    }
                }
                View::History => {
                    if history.is_empty() {
                        crate::theme::panel::empty(ui, "Nothing has been said yet.");
                    }
                    for (sev, clock, text, solved) in &history {
                        ui.horizontal_top(|ui| {
                            mark(ui, *sev, mark_side(ui));
                            ui.label(RichText::new(clock).monospace().color(t.text_muted));
                            let shown = match solved {
                                Some(at) => format!("{text} (solved at {at})"),
                                None => text.clone(),
                            };
                            ui.add(egui::Label::new(RichText::new(shown).color(t.text)).wrap());
                        });
                    }
                }
            });
        crate::dialogshell::footer(ui, None, |ui| {
            let c = crate::dialogshell::primary_button(ui, "Close", true);
            if crate::tips::on(c, TIP_KEYS[1], "Close", None).clicked() {
                close = true;
            }
            if view == View::History {
                let k = crate::dialogshell::secondary_button(ui, "Clear", !history.is_empty());
                if crate::tips::on(k, TIP_KEYS[2], "Clear", None).clicked() {
                    clear = true;
                }
                let k = crate::dialogshell::secondary_button(ui, "Copy", !history.is_empty());
                if crate::tips::on(k, TIP_KEYS[8], "Copy", None).clicked() {
                    copy_all = true;
                }
            }
        });
    });
    shell.msgs.view = view;
    if clear {
        shell.msgs.clear();
    }
    if copy_all {
        let text: Vec<String> = history
            .iter()
            .rev()
            .map(|(s, clock, text, solved)| {
                let solved = solved
                    .as_ref()
                    .map_or(String::new(), |a| format!(" (solved at {a})"));
                format!("{clock} {}: {text}{solved}", s.label())
            })
            .collect();
        ctx.copy_text(text.join("\n"));
        shell.status = format!("Copied {} messages", history.len());
    }
    match act {
        Some(RowAct::Show(k)) => shell.show_problem(&k),
        Some(RowAct::Fix(f)) => shell.run_fix(f),
        Some(RowAct::CopyDetails(k)) => shell.copy_details(ctx, &k),
        Some(RowAct::Ignore(k)) => {
            shell.msgs.ignore(&k);
            shell.status = "Ignored: that warning is not counted and does not pop up in this \
                            document until Stop ignoring under Problems"
                .into();
            shell.msgs.seen = shell.status.clone();
        }
        Some(RowAct::StopIgnoring(code, doc)) => {
            shell.msgs.stop_ignoring(code, &doc);
            shell.status = "That warning counts again".into();
            shell.msgs.seen = shell.status.clone();
        }
        Some(RowAct::Dismiss(k)) => shell.msgs.dismiss_problem(&k),
        Some(RowAct::Copy(text)) => {
            ctx.copy_text(text);
            shell.status = "Copied the problem's words".into();
        }
        Some(RowAct::Suppress(doc, id)) => shell.problem_command(
            "feature.suppress",
            serde_json::json!({"doc": doc, "feature": id, "suppressed": true}),
            "Suppressed...",
        ),
        Some(RowAct::RollBack(doc, id)) => {
            let at = shell
                .docs
                .iter()
                .find(|d| problem_doc(d) == doc)
                .and_then(|d| d.features.iter().position(|f| f.id == id));
            if let Some(at) = at {
                shell.problem_command(
                    "part.rollback",
                    serde_json::json!({"doc": doc, "index": at}),
                    "Rolled...",
                );
            }
        }
        None => {}
    }
    if close || shown.closed || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        shell.msgs.open = false;
        shell.msgs.focus = None;
    }
}

/// The controls under a Problems row: Show, its fix (when it can work), and for a feature the
/// actions that hide the problem rather than fix it (Suppress, Roll back here), and Copy.
fn problem_row_actions(
    ui: &mut Ui,
    p: &Problem,
    works: bool,
    can_act: bool,
    act: &mut Option<RowAct>,
) {
    let l = link(ui, "Show", &format!("Show {}", p.report.title));
    if crate::tips::on(l, TIP_KEYS[6], "Show", None).clicked() {
        *act = Some(RowAct::Show(p.report.key.clone()));
    }
    if let Some(f) = p.report.fix
        && works
    {
        let b = fix_button(ui, f.label());
        if crate::tips::on(b, f.tip_key(), f.label(), None).clicked() {
            *act = Some(if f == Fix::CopyDetails {
                RowAct::CopyDetails(p.report.key.clone())
            } else {
                RowAct::Fix(f)
            });
        }
    }
    // a warning can be ignored for its code in its document (with a way back); a crash the
    // person has read can be taken away, since nothing else will
    if p.report.severity == Severity::Warning {
        let b = crate::dialogshell::secondary_button(ui, "Ignore", true);
        if crate::tips::on(b, TIP_KEYS[11], "Ignore", None).clicked() {
            *act = Some(RowAct::Ignore(p.report.key.clone()));
        }
    }
    if matches!(p.report.key.subject, Subject::Command(_)) {
        let b = crate::dialogshell::secondary_button(ui, "Dismiss", true);
        if crate::tips::on(b, TIP_KEYS[13], "Dismiss", None).clicked() {
            *act = Some(RowAct::Dismiss(p.report.key.clone()));
        }
    }
    if let Subject::Feature(id) = p.report.key.subject
        && can_act
    {
        let doc = p.report.key.doc.clone();
        let b = crate::dialogshell::secondary_button(ui, "Suppress", true);
        if crate::tips::on(b, TIP_KEYS[9], "Suppress", None).clicked() {
            *act = Some(RowAct::Suppress(doc.clone(), id));
        }
        let b = crate::dialogshell::secondary_button(ui, "Roll back here", true);
        if crate::tips::on(b, TIP_KEYS[10], "Roll back here", None).clicked() {
            *act = Some(RowAct::RollBack(doc, id));
        }
    }
    let b = crate::dialogshell::secondary_button(ui, "Copy", true);
    if crate::tips::on(b, TIP_KEYS[8], "Copy", None).clicked() {
        *act = Some(RowAct::Copy(format!(
            "{}: {}. {} ({})",
            p.report.severity.label(),
            p.report.title,
            p.report.text,
            p.report.key.code
        )));
    }
}

impl Shell {
    /// Settings > Messages: which problems pop up as a card by themselves, and how many warnings
    /// are ignored (they are listed under Problems, with Stop ignoring).
    pub(crate) fn settings_messages(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Pop up");
            let mut p = self.msgs.popup;
            let options = Popup::ALL.map(|o| (o, o.label(), o.label()));
            let rs = crate::theme::paint::segmented(ui, &mut p, &options);
            for (r, (_, text, _)) in rs.into_iter().zip(options) {
                crate::tips::on(r, TIP_KEYS[15], text, None);
            }
            self.msgs.popup = p;
        });
        let t = theme::tokens_of(ui);
        let n = self.msgs.ignored().len();
        let words = if n == 0 {
            "The status bar counts every problem, and Problems lists them, whatever pops up."
                .to_owned()
        } else {
            format!(
                "{n} kind(s) of warning are ignored in this session; Problems lists them under \
                 Ignored, with Stop ignoring."
            )
        };
        ui.add(egui::Label::new(RichText::new(words).color(t.text_muted)).wrap());
    }

    /// Send a command a Problems row asked for, and say it in the status line.
    fn problem_command(&mut self, name: &str, args: serde_json::Value, said: &str) {
        if let Some(l) = &self.live {
            l.command(name, args);
            self.status = said.to_owned();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn post(m: &mut Messages, s: Severity, text: &str, now: f64) -> Option<u64> {
        m.post_at(s, text, s.toasts(), now, "00:00:00".into())
    }

    #[test]
    fn words_shown_in_their_window_are_kept_but_not_carded() {
        let mut m = Messages::default();
        m.post_in_place(Severity::Error, "Could not add the feature frame: no datum");
        assert!(m.toasts().is_empty(), "the window says it already");
        assert_eq!(
            m.latest().map(|l| (l.severity, l.text.as_str())),
            Some((Severity::Error, "Could not add the feature frame: no datum"))
        );
        // the same words from elsewhere (no window showing them) are a card as before
        m.now = 10.0;
        m.post(Severity::Error, "Could not add the feature frame: no datum");
        assert_eq!(m.toasts().len(), 1);
    }

    #[test]
    fn newest_first_and_latest() {
        let mut m = Messages::default();
        post(&mut m, Severity::Info, "a", 0.0);
        post(&mut m, Severity::Error, "b", 1.0);
        post(&mut m, Severity::Success, "c", 2.0);
        let texts: Vec<_> = m.history().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["c", "b", "a"]);
        assert_eq!(m.latest().unwrap().text, "c");
    }

    #[test]
    fn log_is_capped() {
        let mut m = Messages::default();
        for i in 0..(LOG_CAP + 25) {
            post(&mut m, Severity::Info, &format!("m{i}"), i as f64 * 10.0);
        }
        assert_eq!(m.len(), LOG_CAP);
        assert_eq!(
            m.history().next().unwrap().text,
            format!("m{}", LOG_CAP + 24)
        );
        assert_eq!(m.history().last().unwrap().text, "m25");
    }

    #[test]
    fn repeat_within_two_seconds_is_one() {
        let mut m = Messages::default();
        assert!(post(&mut m, Severity::Error, "x", 0.0).is_some());
        assert!(post(&mut m, Severity::Error, "x", 1.0).is_none());
        assert!(post(&mut m, Severity::Error, "x", 3.5).is_some());
        assert!(post(&mut m, Severity::Info, "  ", 9.0).is_none());
    }

    #[test]
    fn only_warnings_and_errors_toast_and_errors_stay() {
        let mut m = Messages::default();
        post(&mut m, Severity::Info, "i", 0.0);
        post(&mut m, Severity::Success, "s", 0.0);
        assert!(
            m.toasts().is_empty(),
            "information does not toast by itself"
        );
        let w = post(&mut m, Severity::Warning, "w", 0.0).unwrap();
        let e = post(&mut m, Severity::Error, "e", 0.0).unwrap();
        let ids: Vec<_> = m.toasts().iter().map(|x| x.id).collect();
        assert_eq!(ids, [e, w]);
        m.expire(TOAST_SECS + 0.1);
        let ids: Vec<_> = m.toasts().iter().map(|x| x.id).collect();
        assert_eq!(ids, [e], "the warning ran out, the error stays");
        m.expire(10_000.0);
        assert_eq!(m.toasts().len(), 1);
        m.dismiss(e);
        assert!(m.toasts().is_empty());
        assert_eq!(
            m.len(),
            4,
            "dismissing a toast keeps the message in the list"
        );
    }

    #[test]
    fn at_most_three_toasts_and_older_ones_come_back() {
        let mut m = Messages::default();
        let ids: Vec<u64> = (0..5)
            .map(|i| {
                post(
                    &mut m,
                    Severity::Error,
                    &format!("e{i}"),
                    f64::from(i) * 5.0,
                )
                .unwrap()
            })
            .collect();
        let shown: Vec<_> = m.toasts().iter().map(|x| x.id).collect();
        assert_eq!(shown, [ids[4], ids[3], ids[2]]);
        m.dismiss(ids[4]);
        let shown: Vec<_> = m.toasts().iter().map(|x| x.id).collect();
        assert_eq!(shown, [ids[3], ids[2], ids[1]]);
    }

    #[test]
    fn clear_empties_everything() {
        let mut m = Messages::default();
        post(&mut m, Severity::Error, "e", 0.0);
        m.clear();
        assert!(m.is_empty() && m.toasts().is_empty() && m.latest().is_none());
    }

    #[test]
    fn next_expiry_counts_only_timed_toasts() {
        let mut m = Messages::default();
        post(&mut m, Severity::Error, "e", 0.0);
        assert!(m.next_expiry(1.0).is_none());
        post(&mut m, Severity::Warning, "w", 1.0);
        let left = m.next_expiry(2.0).unwrap();
        assert!((left - (TOAST_SECS - 1.0)).abs() < 1e-9);
    }

    #[test]
    fn words_give_the_severity() {
        assert_eq!(
            classify("Could not save: disk full (/tmp/a.sforge)"),
            Severity::Error
        );
        assert_eq!(
            classify("Extrude: Rebuild failed at feature 3"),
            Severity::Error
        );
        assert_eq!(classify("Mate cannot go further"), Severity::Error);
        assert_eq!(
            classify("Mirror. Note: the sketch is over-constrained"),
            Severity::Warning
        );
        assert_eq!(classify("Saved /a/b.sforge"), Severity::Success);
        assert_eq!(classify("Ready"), Severity::Info);
        assert_eq!(classify("Extrude..."), Severity::Info);
    }

    #[test]
    fn toast_rect_is_bottom_right_and_moves_clear() {
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        let size = vec2(300.0, 100.0);
        let free = toast_rect(view, &[], size);
        assert!((free.right() - (1000.0 - space::MD)).abs() < 0.01);
        assert!((free.bottom() - (600.0 - space::MD)).abs() < 0.01);
        let card = Rect::from_min_size(pos2(700.0, 400.0), vec2(290.0, 190.0));
        let moved = toast_rect(view, &[card], size);
        assert!(!moved.intersects(card));
        assert!(view.contains_rect(moved));
        // no room to the left: it goes above
        let wide = Rect::from_min_size(pos2(0.0, 450.0), vec2(1000.0, 140.0));
        let up = toast_rect(view, &[wide], size);
        assert!(!up.intersects(wide) && view.contains_rect(up));
    }

    // ------------------------------------------------------------------------- problems

    fn report(code: &'static str, doc: &str, id: i64, sev: Severity, order: usize) -> Report {
        Report {
            key: ProblemKey {
                code,
                doc: doc.into(),
                subject: Subject::Feature(id),
            },
            severity: sev,
            title: format!("Feature{id} does not build"),
            text: format!("reason {id}"),
            order,
            fix: Some(Fix::EditFeature(id)),
        }
    }

    fn fail(id: i64, order: usize) -> Report {
        report(FEATURE_FAILED, "doc1", id, Severity::Error, order)
    }

    #[test]
    fn the_same_key_raised_twice_is_one_problem_updated_in_place() {
        let mut m = Messages::default();
        let a = m.raise(fail(3, 2), 0.0);
        let mut again = fail(3, 2);
        again.text = "a new reason".into();
        let b = m.raise(again, 0.1);
        assert_eq!(a, b, "one key, one problem");
        m.tick(1.0);
        let ps = m.problems();
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].report.text, "a new reason");
        // a different document is a different problem
        m.raise(report(FEATURE_FAILED, "doc2", 3, Severity::Error, 2), 1.0);
        m.tick(2.0);
        assert_eq!(m.problems().len(), 2);
    }

    #[test]
    fn problems_are_listed_errors_first_then_in_tree_order() {
        let mut m = Messages::default();
        m.raise(fail(9, 5), 0.0);
        m.raise(
            report(SKETCH_CONFLICT, "doc1", 1, Severity::Warning, 0),
            0.0,
        );
        m.raise(fail(4, 1), 0.0);
        m.tick(1.0);
        let order: Vec<_> = m
            .problems()
            .iter()
            .map(|p| (p.report.severity, p.report.order))
            .collect();
        assert_eq!(
            order,
            [
                (Severity::Error, 1),
                (Severity::Error, 5),
                (Severity::Warning, 0)
            ]
        );
        assert_eq!(m.counts(), (2, 1));
    }

    #[test]
    fn a_problem_that_is_not_seen_any_more_resolves_by_itself_and_its_card_goes() {
        let mut m = Messages::default();
        m.sync(|k| k.code == FEATURE_FAILED, vec![fail(3, 0)], 0.0);
        let said = m.tick(0.5);
        assert!(said.is_some(), "a card came up");
        assert_eq!(m.toasts().len(), 1);
        assert_eq!(m.counts(), (1, 0));
        // the producer no longer sees it
        m.sync(|k| k.code == FEATURE_FAILED, vec![], 1.0);
        m.tick(1.1);
        assert_eq!(m.counts(), (1, 0), "still listed for a moment");
        m.tick(1.0 + RESOLVE_SECS + 0.01);
        assert_eq!(m.counts(), (0, 0));
        assert!(m.toasts().is_empty(), "the card goes with its problem");
        let card = m.history().next().unwrap();
        assert!(card.solved.is_some(), "the history says it was solved");
    }

    #[test]
    fn a_problem_that_comes_and_goes_within_the_flicker_window_never_shows() {
        let mut m = Messages::default();
        // a drag: the problem flips on and off every 0.1 s for 3 s
        let mut t = 0.0;
        for i in 0..30 {
            let now = if i % 2 == 0 { vec![fail(3, 0)] } else { vec![] };
            m.sync(|k| k.code == FEATURE_FAILED, now, t);
            assert!(m.tick(t).is_none());
            t += 0.1;
        }
        assert_eq!(m.counts(), (0, 0));
        assert!(
            m.toasts().is_empty() && m.is_empty(),
            "no card, nothing said"
        );
    }

    #[test]
    fn a_problem_solved_and_raised_again_within_a_second_keeps_its_card() {
        let mut m = Messages::default();
        let id = m.raise(fail(3, 0), 0.0);
        m.tick(0.4);
        let card = m.toasts()[0].id;
        m.resolve(&fail(3, 0).key, 0.5);
        m.tick(0.9);
        assert!(m.toasts().is_empty(), "solved: the card went");
        assert_eq!(m.raise(fail(3, 0), 1.2), id, "the same problem");
        m.tick(1.25);
        assert_eq!(m.toasts().len(), 1);
        assert_eq!(
            m.toasts()[0].id,
            card,
            "the same card came back, no new one"
        );
        assert_eq!(m.len(), 1, "one entry in the history");
        // after more than REVIVE_SECS it is a new problem with a new card
        m.resolve(&fail(3, 0).key, 2.0);
        m.tick(2.0 + RESOLVE_SECS + 0.01);
        m.tick(2.0 + REVIVE_SECS + 0.1);
        assert_ne!(m.raise(fail(3, 0), 3.5), id);
    }

    #[test]
    fn problems_that_come_up_together_share_one_card() {
        let mut m = Messages::default();
        m.sync(
            |k| k.code == FEATURE_FAILED,
            vec![fail(3, 0), fail(4, 1), fail(5, 2)],
            0.0,
        );
        let said = m.tick(0.4).unwrap();
        assert_eq!(m.toasts().len(), 1, "one card for one change");
        assert!(said.starts_with("3 features do not build: Feature3, Feature4 and Feature5"));
        // closing the card loses nothing: the problems stay listed
        let card = m.toasts()[0].id;
        m.dismiss(card);
        assert!(m.toasts().is_empty());
        assert_eq!(m.counts(), (3, 0));
    }

    #[test]
    fn a_card_said_by_the_command_a_moment_ago_takes_the_problems_of_that_change() {
        let mut m = Messages::default();
        post(
            &mut m,
            Severity::Warning,
            "Extrude: the feature was added but does not build",
            0.0,
        );
        m.raise(fail(3, 0), 0.2);
        assert!(m.tick(0.6).is_none(), "no second card");
        let cards = m.toasts();
        assert_eq!(cards.len(), 1);
        assert_eq!(
            cards[0].severity,
            Severity::Error,
            "it is now about an error"
        );
        assert_eq!(m.card_problems(cards[0]).len(), 1);
        // an error card does not time out
        m.tick(100.0);
        assert_eq!(m.toasts().len(), 1);
    }

    #[test]
    fn no_card_while_cards_are_paused_and_one_after() {
        let mut m = Messages::default();
        m.pause_cards(true);
        for i in 0..120 {
            let t = f64::from(i) / 60.0;
            m.sync(|k| k.code == FEATURE_FAILED, vec![fail(3, 0)], t);
            assert!(m.tick(t).is_none());
        }
        assert!(m.toasts().is_empty(), "nothing while held");
        assert_eq!(m.counts(), (1, 0), "but counted and listed");
        m.pause_cards(false);
        assert!(m.tick(2.1).is_some());
        assert_eq!(m.toasts().len(), 1, "one card after the hold");
        // a problem that went during the hold gets no card after it
        let mut m = Messages::default();
        m.pause_cards(true);
        m.raise(fail(3, 0), 0.0);
        m.tick(0.5);
        m.resolve(&fail(3, 0).key, 0.6);
        m.tick(1.0);
        m.pause_cards(false);
        assert!(m.tick(1.1).is_none() && m.toasts().is_empty());
    }

    #[test]
    fn errors_stand_above_newer_cards_of_other_kinds() {
        let mut m = Messages::default();
        let e = post(&mut m, Severity::Error, "e", 0.0).unwrap();
        let w1 = post(&mut m, Severity::Warning, "w1", 1.0).unwrap();
        let w2 = post(&mut m, Severity::Warning, "w2", 2.0).unwrap();
        let w3 = post(&mut m, Severity::Warning, "w3", 3.0).unwrap();
        let ids: Vec<_> = m.toasts().iter().map(|x| x.id).collect();
        assert_eq!(
            ids,
            [e, w3, w2],
            "the error keeps its place, the oldest warning waits"
        );
        let _ = w1;
    }

    #[test]
    fn warnings_and_infos_have_no_card_of_their_own_unless_loud() {
        let mut m = Messages::default();
        m.raise(report(SKETCH_CONFLICT, "doc1", 1, Severity::Info, 0), 0.0);
        assert!(m.tick(1.0).is_none(), "information is listed, not carded");
        assert_eq!(m.problems().len(), 1);
        assert_eq!(m.counts(), (0, 0), "the count is errors and warnings");
    }

    // ------------------------------------------------------------------------- P2 error UX

    fn warn(code: &'static str, doc: &str, id: i64) -> Report {
        let mut r = report(code, doc, id, Severity::Warning, 0);
        r.title = format!("Feature{id} guessed a reference");
        r
    }

    #[test]
    fn the_popup_setting_decides_which_problems_and_messages_get_a_card() {
        for (popup, error_card, warning_card) in [
            (Popup::ErrorsAndWarnings, true, true),
            (Popup::ErrorsOnly, true, false),
            (Popup::Quiet, false, false),
        ] {
            let mut m = Messages {
                popup,
                ..Messages::default()
            };
            m.raise(fail(3, 0), 0.0);
            m.tick(0.5);
            assert_eq!(!m.toasts().is_empty(), error_card, "{popup:?}: error card");
            let mut m = Messages {
                popup,
                ..Messages::default()
            };
            m.raise(warn(sf_part::problems::REFS_FALLBACK, "doc1", 4), 0.0);
            m.tick(0.5);
            assert_eq!(
                !m.toasts().is_empty(),
                warning_card,
                "{popup:?}: warning card"
            );
            // counted and listed whatever pops up
            assert_eq!(m.counts(), (0, 1), "{popup:?}");
            // a plain message follows the same rule
            m.now = 10.0;
            m.post(Severity::Warning, "Note: something");
            let carded = m.toasts().iter().any(|t| t.text == "Note: something");
            assert_eq!(carded, warning_card, "{popup:?}: plain warning");
        }
        assert_eq!(
            Popup::from_key(Popup::ErrorsOnly.key()),
            Some(Popup::ErrorsOnly)
        );
        assert_eq!(Popup::from_key("loud"), None);
    }

    #[test]
    fn an_ignored_warning_leaves_the_count_and_its_card_and_comes_back_on_stop_ignoring() {
        let mut m = Messages::default();
        let w = warn(sf_part::problems::REFS_FALLBACK, "doc1", 4);
        m.sync(
            |k| matches!(k.subject, Subject::Feature(_)),
            vec![w.clone(), fail(3, 1)],
            0.0,
        );
        m.tick(0.5);
        assert_eq!(m.counts(), (1, 1));
        m.ignore(&w.key);
        m.tick(0.6);
        assert_eq!(m.counts(), (1, 0), "the warning is not counted");
        assert_eq!(m.problems().len(), 1);
        assert_eq!(m.ignored_problems().len(), 1, "listed under Ignored");
        // the same code in another document is not ignored
        m.raise(warn(sf_part::problems::REFS_FALLBACK, "doc2", 4), 0.7);
        m.tick(1.2);
        assert_eq!(m.counts(), (1, 1));
        // a new warning of that code in the same document gets no card either
        let mut quiet = Messages::default();
        quiet.ignore(&w.key);
        quiet.raise(warn(sf_part::problems::REFS_FALLBACK, "doc1", 9), 0.0);
        assert!(quiet.tick(0.5).is_none() && quiet.toasts().is_empty());
        // stop ignoring: it counts again
        m.stop_ignoring(w.key.code, &w.key.doc);
        assert_eq!(m.counts(), (1, 2));
        assert!(m.ignored_problems().is_empty());
    }

    #[test]
    fn features_a_change_stopped_from_building_are_summed_up_as_no_longer_building() {
        let mut m = Messages::default();
        let later = |id: i64, name: &str| {
            let mut r = report(BROKE_LATER, "doc1", id, Severity::Error, id as usize);
            r.title = format!("{name} no longer builds");
            r
        };
        m.sync(
            |k| matches!(k.subject, Subject::Feature(_)),
            vec![later(3, "Fillet1"), later(4, "Shell1")],
            0.0,
        );
        let said = m.tick(0.5).unwrap();
        assert!(
            said.starts_with("2 features no longer build: Fillet1 and Shell1"),
            "{said}"
        );
        // mixed with a plain failure: they all do not build
        let mut m = Messages::default();
        let mut plain = fail(5, 5);
        plain.title = "Draft1 does not build".into();
        m.sync(|_| true, vec![later(3, "Fillet1"), plain], 0.0);
        let said = m.tick(0.5).unwrap();
        assert!(
            said.starts_with("2 features do not build: Fillet1 and Draft1"),
            "{said}"
        );
    }

    #[test]
    fn a_crash_is_an_error_until_it_is_dismissed() {
        let mut m = Messages::default();
        let crash = Report {
            key: ProblemKey {
                code: INTERNAL_CRASH,
                doc: "doc1".into(),
                subject: Subject::Command("feature.add_fillet".into()),
            },
            severity: Severity::Error,
            title: "Fillet crashed".into(),
            text: "It crashed.".into(),
            order: 0,
            fix: Some(Fix::CopyDetails),
        };
        m.raise(crash.clone(), 0.0);
        m.tick(0.5);
        assert_eq!(m.counts(), (1, 0));
        assert_eq!(m.toasts().len(), 1, "an error card");
        assert_eq!(Fix::CopyDetails.label(), "Copy details");
        assert_eq!(Fix::CopyDetails.tip_key(), "messages:Copy details");
        // the feature producer does not own it
        m.sync(|k| matches!(k.subject, Subject::Feature(_)), vec![], 1.0);
        m.tick(5.0);
        assert_eq!(m.counts(), (1, 0), "nothing resolves it by itself");
        m.now = 5.0;
        m.dismiss_problem(&crash.key);
        m.tick(5.0 + RESOLVE_SECS + 0.01);
        assert_eq!(m.counts(), (0, 0));
        assert!(m.toasts().is_empty(), "the card goes with it");
    }

    #[test]
    fn the_words_of_the_problems_avoid_blame_and_ids() {
        // the catalogue words used by the producers (feature_reports, sketch_reports)
        for text in [
            "does not build",
            "waits for its rules",
            "not solved",
            "conflict with the others, so the sketch cannot hold them all. They are marked in \
             the sketch: delete one of them, or undo the last change.",
            "The constraints cannot all be met from here. Undo the last change, or delete a \
             dimension that pulls against the others.",
            "Nothing is wrong: everything builds.",
        ] {
            let l = text.to_lowercase();
            assert!(!l.contains("invalid"), "{text}");
            assert!(!text.contains('['), "{text}");
            assert!(!text.contains('\u{26a0}'), "{text}");
        }
        assert_eq!(and_list(&["a".into()]), "a");
        assert_eq!(
            and_list(&["a".into(), "b".into(), "c".into()]),
            "a, b and c"
        );
    }
}
