//! The live mode: the window holds a session that an agent can also work in, over a socket, and
//! shows what the agent does as it does it.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use serde_json::{Value, json};
use sf_bridge::{Bridge, DocInfo, Param, Scene, Update};
use sf_core::host::SessionHost;
use sf_core::session::HistoryItem;
use sf_mcp::gate::{Gate, WriteLevel};
use sf_mcp::local::{LocalServer, serve_local};

/// What the bridge has said since last time.
#[derive(Default)]
pub struct Polled {
    /// The newest scene of each document that has had one.
    pub scenes: Vec<Scene>,
    /// The open documents, if that has changed.
    pub docs: Option<Vec<DocInfo>>,
    /// Someone else (an agent) changed something.
    pub foreign: bool,
}

/// What a command would do, as the session showed it before taking it back.
pub struct Previewed {
    /// Which request this answers.
    pub token: u64,
    /// The command's answer (`{"ok": …}`).
    pub answer: Value,
    /// The part as it would be, if the command worked.
    pub scene: Option<Scene>,
    /// The answer of the check command that was run on the part as it would be, if one was asked.
    pub check: Option<Value>,
}

pub struct Live {
    pub host: Arc<SessionHost>,
    pub gate: Gate,
    /// The way in for an agent, when there is one.
    pub server: Option<LocalServer>,
    /// The folder the session is kept to (it writes only there), if it is (a check run).
    pub project: Option<PathBuf>,
    results_tx: std::sync::mpsc::Sender<(String, Value)>,
    results: std::sync::mpsc::Receiver<(String, Value)>,
    previews_tx: std::sync::mpsc::Sender<Previewed>,
    previews: std::sync::mpsc::Receiver<Previewed>,
    bridge: Bridge,
    /// The threads that wait for the session's answers; `Drop` waits for them.
    workers: Workers,
    /// The commands put to the session by `command`, in the order they were put, to the one
    /// thread that waits for their answers and hands them on in that order.
    line: std::sync::mpsc::Sender<Waiting>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
    pub undo: Vec<HistoryItem>,
    pub redo: Vec<HistoryItem>,
    /// What commands said besides their results, newest last: among it what rules did.
    pub rule_log: VecDeque<String>,
    pub params: Vec<Param>,
    pub scenes: u64,
    /// How many times something changed that a window which keeps a copy of the session's data
    /// (Animate, Timeline) must read again: the history moved, or an agent wrote.
    pub changes: u64,
    pub last_took_ms: f64,
    pub last_generation: u64,
    /// The newest try a feature dialog has asked for: a try still waiting for the session when a
    /// newer one is asked is dropped unworked (see `preview_newest`).
    newest_preview: Arc<AtomicU64>,
    /// How many tries were dropped that way, for tests.
    dropped_previews: Arc<AtomicU64>,
}

pub fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

impl Live {
    /// Start the session and the bridge, and the way in for an agent when `socket` says where
    /// (a folder for its socket and key). With `plate` a plate is made to start with: 60 wide,
    /// 40 deep, 30 high; without it an empty part.
    pub fn start(
        project: Option<PathBuf>,
        socket: Option<PathBuf>,
        level: WriteLevel,
        plate: bool,
    ) -> Live {
        Live::start_with(project, socket, level, plate, true)
    }

    /// As `start`, but with nothing open: the program opens on Home, and the first document is
    /// made when the person chooses New or Open.
    pub fn start_blank(
        project: Option<PathBuf>,
        socket: Option<PathBuf>,
        level: WriteLevel,
    ) -> Live {
        Live::start_with(project, socket, level, false, false)
    }

    fn start_with(
        project: Option<PathBuf>,
        socket: Option<PathBuf>,
        level: WriteLevel,
        plate: bool,
        first_part: bool,
    ) -> Live {
        let kept_to = project.clone();
        let host = Arc::new(sf_mcp::start_session(project));
        let gate = Gate::new(level);
        let server = socket.map(|dir| {
            serve_local(Arc::clone(&host), gate.clone(), &dir).expect("the socket can be made")
        });
        let (results_tx, results) = std::sync::mpsc::channel();
        let (previews_tx, previews) = std::sync::mpsc::channel();
        let ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
        let wake = {
            let ctx = Arc::clone(&ctx);
            move || {
                if let Some(c) = ctx.lock().expect("ctx").as_ref() {
                    c.request_repaint();
                }
            }
        };
        gate.set_waker(wake.clone());
        let steps: Vec<(&str, Value)> = if plate {
            vec![
                ("part.new", json!({"title": "Plate"})),
                ("param.set", json!({"name": "width", "expression": 60})),
                ("param.set", json!({"name": "height", "expression": 30})),
                (
                    "feature.add_primitive",
                    json!({"a": "width", "b": 40, "c": "height"}),
                ),
            ]
        } else if first_part {
            vec![("part.new", json!({"title": "Part1"}))]
        } else {
            Vec::new()
        };
        for (name, args) in steps {
            let r = host.call_as("gui", name, args);
            assert_eq!(r["ok"], json!(true), "{name}: {r}");
        }
        let bridge = Bridge::start(Arc::clone(&host), wake);
        let line = answers_in_order(results_tx.clone(), Arc::clone(&ctx));
        Live {
            host,
            gate,
            server,
            project: kept_to,
            results_tx,
            results,
            previews_tx,
            previews,
            bridge,
            workers: Workers::default(),
            line,
            ctx,
            undo: Vec::new(),
            redo: Vec::new(),
            rule_log: VecDeque::new(),
            params: Vec::new(),
            scenes: 0,
            changes: 0,
            last_took_ms: 0.0,
            last_generation: 0,
            newest_preview: Arc::new(AtomicU64::new(0)),
            dropped_previews: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_context(&self, ctx: &egui::Context) {
        *self.ctx.lock().expect("ctx") = Some(ctx.clone());
    }

    /// Take what the bridge has queued.
    pub fn poll(&mut self) -> Polled {
        let mut polled = Polled::default();
        while let Ok(u) = self.bridge.updates.try_recv() {
            match u {
                Update::Scene(s) => {
                    self.scenes += 1;
                    self.last_took_ms = s.took.as_secs_f64() * 1000.0;
                    self.last_generation = s.generation;
                    self.params = s.params.clone();
                    println!(
                        "{}",
                        json!({"event": "scene", "generation": s.generation, "bodies": s.bodies.len(), "unix_ms": unix_ms() as u64,
                               "built_ms": self.last_took_ms})
                    );
                    polled.scenes.retain(|o| o.doc != s.doc);
                    polled.scenes.push(s);
                }
                Update::Docs(d) => polled.docs = Some(d),
                Update::Event(e) => {
                    if e.origin != "gui" && e.ok && e.kind != sf_core::command::CommandKind::Read {
                        polled.foreign = true;
                        self.changes += 1;
                    }
                    for w in &e.warnings {
                        self.rule_log.push_back(format!("{}: {}", e.command, w));
                    }
                    while self.rule_log.len() > 50 {
                        self.rule_log.pop_front();
                    }
                    println!(
                        "{}",
                        json!({"event": "command", "origin": e.origin, "command": e.command, "ok": e.ok, "unix_ms": unix_ms() as u64})
                    );
                }
                Update::History(u, r) => {
                    if self.undo != u || self.redo != r {
                        self.changes += 1;
                    }
                    self.undo = u;
                    self.redo = r;
                }
                Update::Nothing => {}
            }
        }
        polled
    }

    /// Run a command as the person, without holding up the window.
    ///
    /// Commands are put in the session's line here, on the caller's thread, so two sent one after
    /// the other run in that order and their answers come back in that order (the Post Process
    /// window sends `cam.set_post` and then `cam.export_gcode`: with a thread per command the two
    /// raced to the session, and on a busy machine the G-code could be written with the old post
    /// and the status line say `cam.set_post: done` instead of where the file went).
    pub fn command(&self, name: &str, args: Value) {
        let answer = self.host.submit_as("gui", name, args);
        let held = self.workers.hold();
        let _ = self.line.send(Waiting {
            name: name.to_owned(),
            answer,
            held,
        });
    }

    /// Ask what a command would do to a document, without doing it: the session tries it, builds
    /// the part, and takes it back (no undo step, nothing marked as changed). The answer comes
    /// back through `previewed`.
    pub fn preview(&self, token: u64, doc: &str, name: &str, args: Value) {
        self.preview_checked(token, doc, name, args, None);
    }

    /// The same for the try of a feature dialog, where only the newest counts: when the values
    /// change while a try is out, the window asks again at once (`token` higher than before), and
    /// a try that has not yet reached the session when a newer one is asked is answered as
    /// dropped without being worked out. A try the session has already started runs to its end
    /// (the geometry library cannot be stopped half way), and its answer is left unread by the
    /// window, which waits for the newest.
    pub fn preview_newest(&self, token: u64, doc: &str, name: &str, args: Value) {
        self.newest_preview.fetch_max(token, Ordering::SeqCst);
        let newest = Arc::clone(&self.newest_preview);
        let dropped = Arc::clone(&self.dropped_previews);
        self.preview_job(token, doc, name, args, None, move || {
            let stale = newest.load(Ordering::SeqCst) > token;
            if stale {
                dropped.fetch_add(1, Ordering::SeqCst);
            }
            stale
        });
    }

    /// How many tries of feature dialogs were dropped unworked because a newer one was asked.
    pub fn dropped_previews(&self) -> u64 {
        self.dropped_previews.load(Ordering::SeqCst)
    }

    /// The same, and a command that looks (`assembly.interference`) is run on the part as it would
    /// be, before it is taken back.
    pub fn preview_checked(
        &self,
        token: u64,
        doc: &str,
        name: &str,
        args: Value,
        check: Option<(&str, Value)>,
    ) {
        self.preview_job(token, doc, name, args, check, || false);
    }

    /// A try on the session's thread; `stale` is asked there first, and when it says yes the
    /// try is answered as dropped without being worked out.
    fn preview_job(
        &self,
        token: u64,
        doc: &str,
        name: &str,
        args: Value,
        check: Option<(&str, Value)>,
        stale: impl FnOnce() -> bool + Send + 'static,
    ) {
        let host = Arc::clone(&self.host);
        let workers = self.workers.clone();
        let (name, doc) = (name.to_owned(), doc.to_owned());
        let check = check.map(|(n, a)| (n.to_owned(), a));
        let tx = self.previews_tx.clone();
        let wake = Arc::clone(&self.ctx);
        workers.spawn(move || {
            let out = host.run(move |session, registry| {
                if stale() {
                    let dropped = json!({"ok": false, "error": {"code": "superseded", "message": "A newer try was asked for."}});
                    return (dropped, None, None);
                }
                session.preview(|s| {
                    let answer = registry.call(s, &name, args).0;
                    let ok = answer["ok"] == json!(true);
                    let scene = ok.then(|| sf_bridge::scene_of(s, &doc));
                    let checked = check.filter(|_| ok).map(|(n, a)| registry.call(s, &n, a).0);
                    (answer, scene, checked)
                })
            });
            let (answer, scene, check) = out.unwrap_or_else(|| {
                (
                    json!({"ok": false, "error": {"message": "The session has stopped."}}),
                    None,
                    None,
                )
            });
            let _ = tx.send(Previewed {
                token,
                answer,
                scene,
                check,
            });
            if let Some(c) = wake.lock().ok().and_then(|g| g.clone()) {
                c.request_repaint();
            }
        });
    }

    /// Slide a component of an assembly from `from` towards `to` in the session, a few millimetres
    /// at a time, checking after each step that it runs into nothing. The answer's `check` says
    /// where it could get to (`free`) and which component stopped it (`blocked`), and the scene is
    /// the assembly with it there. Nothing is kept.
    pub fn drag_probe(&self, token: u64, doc: &str, component: &str, from: [f64; 3], to: [f64; 3]) {
        let host = Arc::clone(&self.host);
        let workers = self.workers.clone();
        let (doc, component) = (doc.to_owned(), component.to_owned());
        let tx = self.previews_tx.clone();
        let wake = Arc::clone(&self.ctx);
        workers.spawn(move || {
            let out = host.run(move |session, registry| {
                session.preview(|s| {
                    let dist = (0..3)
                        .map(|i| (to[i] - from[i]).powi(2))
                        .sum::<f64>()
                        .sqrt();
                    let n = ((dist / 4.0).ceil() as usize).clamp(1, 60);
                    let at = |k: usize| {
                        [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * k as f64 / n as f64)
                    };
                    let mut free = from;
                    let mut blocked: Option<String> = None;
                    let mut last = json!({"ok": true});
                    for k in 1..=n {
                        let p = at(k);
                        last = registry
                            .call(
                                s,
                                "assembly.move",
                                json!({"doc": doc, "occurrence": component, "position": p}),
                            )
                            .0;
                        if last["ok"] != json!(true) {
                            break;
                        }
                        let hit = registry
                            .call(s, "assembly.interference", json!({"doc": doc}))
                            .0;
                        let other = hit["result"]["overlaps"].as_array().and_then(|l| {
                            l.iter().find_map(|o| {
                                let (x, y) = (o["a"].as_str()?, o["b"].as_str()?);
                                if x == component {
                                    Some(y.to_owned())
                                } else if y == component {
                                    Some(x.to_owned())
                                } else {
                                    None
                                }
                            })
                        });
                        if other.is_some() {
                            blocked = other;
                            break;
                        }
                        free = p;
                    }
                    // the assembly with the component at the last free place
                    let back = registry
                        .call(
                            s,
                            "assembly.move",
                            json!({"doc": doc, "occurrence": component, "position": free}),
                        )
                        .0;
                    let ok = back["ok"] == json!(true);
                    let scene = ok.then(|| sf_bridge::scene_of(s, &doc));
                    (last, scene, Some(json!({"free": free, "blocked": blocked})))
                })
            });
            let (answer, scene, check) = out.unwrap_or_else(|| (json!({"ok": false}), None, None));
            let _ = tx.send(Previewed {
                token,
                answer,
                scene,
                check,
            });
            if let Some(c) = wake.lock().ok().and_then(|g| g.clone()) {
                c.request_repaint();
            }
        });
    }

    /// What previews have come back since last time.
    pub fn previewed(&self) -> Vec<Previewed> {
        self.previews.try_iter().collect()
    }

    /// Allow the rules of a document that came from a file to run (this session, or for its whole
    /// folder). Only the person can: the session's own check lets it through for this one call, made
    /// on the session's thread, and shuts again at once, so that an agent cannot use the opening.
    pub fn allow_scripts(&self, doc: &str, folder: bool) {
        let host = Arc::clone(&self.host);
        let workers = self.workers.clone();
        let doc = doc.to_owned();
        let tx = self.results_tx.clone();
        let wake = Arc::clone(&self.ctx);
        workers.spawn(move || {
            let r = host.run(move |s, reg| {
                sf_script::state(s).can_allow = true;
                let r = reg
                    .call(s, "script.allow", json!({"doc": doc, "folder": folder}))
                    .0;
                sf_script::state(s).can_allow = false;
                r
            });
            let _ = tx.send((
                "script.allow".into(),
                r.unwrap_or_else(|| json!({"ok": false})),
            ));
            if let Some(c) = wake.lock().ok().and_then(|g| g.clone()) {
                c.request_repaint();
            }
        });
    }

    /// Make the shown document's scene again, for a change that no event tells of (the answer to
    /// whether code may run).
    pub fn refresh_view(&self) {
        self.bridge.refresh();
    }

    /// What the commands the person gave have answered since last time.
    pub fn answers(&self) -> Vec<(String, Value)> {
        self.results.try_iter().collect()
    }

    pub fn undo_step(&self) {
        self.command("session.undo", json!({}));
    }

    pub fn redo_step(&self) {
        self.command("session.redo", json!({}));
    }
}

/// The short-lived threads that put a command to the session and wait for its answer. They hold
/// the session, so the window must not go while one of them still waits: the session would be
/// inside the geometry library's code while the process runs that library's destructors at exit,
/// and that crashes (SIGSEGV at exit, seen in `print_zero_gap_ui` with a print preview still
/// being made).
#[derive(Clone, Default)]
struct Workers(Arc<(Mutex<usize>, std::sync::Condvar)>);

/// Counts one worker down when it ends, however it ends.
struct Done(Workers);

/// A command put to the session whose answer is still to come.
struct Waiting {
    name: String,
    answer: std::sync::mpsc::Receiver<Value>,
    /// Counted as in flight until the answer is handed on.
    held: Done,
}

/// The commands whose refusal is not a failure of the program: the window says it in words next
/// to the field (a half-typed number in the catalogue form is refused at every key), so the log
/// has nothing to add.
fn refusal_is_quiet(name: &str) -> bool {
    name == "catalog.dimensions"
}

/// What the log has got, newest last, for tests (a line is written to stderr as well).
static FAILURES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The lines `answers_in_order` wrote to the log about commands that failed (the last 200).
pub fn logged_failures() -> Vec<String> {
    FAILURES.lock().map(|f| f.clone()).unwrap_or_default()
}

fn log_failure(name: &str, answer: &Value) {
    if refusal_is_quiet(name) {
        return;
    }
    let line = format!("{name} failed: {answer}");
    eprintln!("{line}");
    if let Ok(mut f) = FAILURES.lock() {
        if f.len() >= 200 {
            f.remove(0);
        }
        f.push(line);
    }
}

/// The thread that waits for the answers of `Live::command` one by one, in the order the
/// commands were put to the session (which answers them in that order), and hands each to the
/// window. It ends when the `Live` goes.
fn answers_in_order(
    results: std::sync::mpsc::Sender<(String, Value)>,
    wake: Arc<Mutex<Option<egui::Context>>>,
) -> std::sync::mpsc::Sender<Waiting> {
    let (tx, rx) = std::sync::mpsc::channel::<Waiting>();
    std::thread::Builder::new()
        .name("answers".to_owned())
        .spawn(move || {
            for w in rx {
                let r = SessionHost::answer_of(&w.answer);
                if r["ok"] != json!(true) {
                    log_failure(&w.name, &r);
                }
                let _ = results.send((w.name, r));
                drop(w.held);
                if let Some(c) = wake.lock().ok().and_then(|g| g.clone()) {
                    c.request_repaint();
                }
            }
        })
        .expect("a thread can be started");
    tx
}

impl Drop for Done {
    fn drop(&mut self) {
        let (count, ended) = &*(self.0).0;
        let mut n = count
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *n -= 1;
        ended.notify_all();
    }
}

impl Workers {
    /// Count one more in flight until the guard goes.
    fn hold(&self) -> Done {
        *(self.0)
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        Done(self.clone())
    }

    fn spawn(&self, work: impl FnOnce() + Send + 'static) {
        let done = self.hold();
        std::thread::spawn(move || {
            // `work` is consumed by the call, so what it holds (the session) is let go before
            // `done` counts this worker out
            work();
            drop(done);
        });
    }

    /// Wait until none is left, or until `limit` has passed. Gives whether none is left.
    fn wait_idle(&self, limit: std::time::Duration) -> bool {
        let (count, ended) = &*self.0;
        let end = std::time::Instant::now() + limit;
        let mut n = count
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while *n > 0 {
            let Some(left) = end.checked_duration_since(std::time::Instant::now()) else {
                return false;
            };
            n = ended
                .wait_timeout(n, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        true
    }

    fn running(&self) -> usize {
        *(self.0)
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Live {
    /// Wait for the commands the window has put to the session and not had an answer to, up to
    /// `limit`. Gives whether all have been answered.
    pub fn wait_idle(&self, limit: std::time::Duration) -> bool {
        self.workers.wait_idle(limit)
    }

    /// How many commands the window has put to the session and not had an answer to.
    pub fn in_flight(&self) -> usize {
        self.workers.running()
    }

    /// Run `work` with the session's host on a thread of its own that `Drop` waits for, as a
    /// command's thread is (an autosave: the copy is taken on the session's thread and written on
    /// this one). The window is woken when it ends.
    pub fn background(&self, work: impl FnOnce(&SessionHost) + Send + 'static) {
        let host = Arc::clone(&self.host);
        let wake = Arc::clone(&self.ctx);
        self.workers.spawn(move || {
            work(&host);
            drop(host);
            if let Some(c) = wake.lock().ok().and_then(|g| g.clone()) {
                c.request_repaint();
            }
        });
    }
}

impl Drop for Live {
    /// Wait until the session is idle before anything is let go: a command that is still being
    /// worked on (a print preview, a mesh) would otherwise run on in the geometry library while the
    /// process runs its destructors. A long command that can stop (the finite element check) is
    /// asked to first, so the wait is short. The wait is bounded so that a quit cannot hang for
    /// ever.
    fn drop(&mut self) {
        self.host.jobs().cancel_all();
        self.workers.wait_idle(std::time::Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn dropping_the_session_waits_for_a_command_that_is_still_being_worked_on() {
        // the crash at exit: the window went while a worker still held the session
        static FINISHED: AtomicBool = AtomicBool::new(false);
        let live = Live::start_blank(None, None, WriteLevel::AskAlways);
        // the session has started (starting takes a second, which would hide the wait)
        live.host.run(|_, _| ()).expect("the session answers");
        let host = Arc::clone(&live.host);
        live.workers.spawn(move || {
            // a command in flight, holding the session as the real ones do
            let _held = host;
            std::thread::sleep(Duration::from_millis(800));
            FINISHED.store(true, Ordering::SeqCst);
        });
        assert_eq!(live.in_flight(), 1, "the worker is counted while it runs");
        assert!(!FINISHED.load(Ordering::SeqCst));
        drop(live);
        assert!(
            FINISHED.load(Ordering::SeqCst),
            "Live::drop returned while a worker was still running"
        );
    }

    #[test]
    fn dropping_the_session_stops_a_long_check_instead_of_waiting_for_it() {
        // a finite element check of a block that takes many seconds; the window closes during it
        if sf_netgen::Mesher::load().is_err() {
            eprintln!("SKIPPED: mesher not available");
            return;
        }
        let live = Live::start_blank(None, None, WriteLevel::AskAlways);
        for (name, args) in [
            ("part.new", json!({})),
            (
                "feature.add_primitive",
                json!({"kind": "box", "a": 100, "b": 50, "c": 50}),
            ),
            (
                "analysis.set_options",
                json!({"material": "Steel S235", "method": "fem", "mesh_size": 4}),
            ),
            (
                "analysis.add_support",
                json!({"face": {"near": [0, 25, 25]}}),
            ),
            (
                "analysis.add_load",
                json!({"kind": "force", "face": {"near": [100, 25, 25]}, "magnitude": 1000, "direction": [0, 0, -1]}),
            ),
        ] {
            let r = live.host.call_as("gui", name, args);
            assert_eq!(r["ok"], json!(true), "{name}: {r}");
        }
        live.command("analysis.check", json!({}));
        let jobs = live.host.jobs();
        let t = std::time::Instant::now();
        while jobs.list().is_empty() {
            assert!(
                t.elapsed() < Duration::from_secs(30),
                "the check never started"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // well under way
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(live.in_flight(), 1);
        let closing = std::time::Instant::now();
        drop(live);
        let took = closing.elapsed();
        assert!(
            took < Duration::from_millis(1500),
            "Live::drop waited {took:?} for the check"
        );
        assert!(
            jobs.list().is_empty(),
            "the check stopped and left the board"
        );
    }

    #[test]
    fn commands_sent_one_after_another_are_run_and_answered_in_that_order() {
        // the Post Process window sends `cam.set_post` and then `cam.export_gcode` in one frame;
        // with a thread per command the two raced to the session on a busy machine
        let live = Live::start(None, None, WriteLevel::AskAlways, false);
        live.host.run(|_, _| ()).expect("the session answers");
        // the session busy for a moment, so every command below is waiting in the line at once
        let host = Arc::clone(&live.host);
        let busy = std::thread::spawn(move || {
            host.run(|_, _| std::thread::sleep(Duration::from_millis(300)))
        });
        std::thread::sleep(Duration::from_millis(30));
        let n = 300;
        for i in 0..n {
            if i % 2 == 0 {
                live.command("part.set_title", json!({"title": format!("T{i}")}));
            } else {
                live.command("param.set", json!({"name": "n", "expression": i}));
            }
        }
        assert!(live.wait_idle(Duration::from_secs(60)), "all answered");
        busy.join().expect("the busy job ends");
        let answers = live.answers();
        assert_eq!(answers.len(), n);
        for (i, (name, r)) in answers.iter().enumerate() {
            let want = if i % 2 == 0 {
                "part.set_title"
            } else {
                "param.set"
            };
            assert_eq!(name, want, "answer {i} is out of order");
            assert_eq!(r["ok"], json!(true), "{name}: {r}");
        }
        // and the last of each was the last one done
        let props = live.host.call_as("gui", "part.property_list", json!({}));
        assert!(
            props.to_string().contains(&format!("\"T{}\"", n - 2)),
            "{props}"
        );
        let params = live.host.call_as("gui", "param.list", json!({}));
        assert!(
            params.to_string().contains(&format!("{}", n - 1)),
            "{params}"
        );
    }

    #[test]
    fn wait_idle_gives_up_after_its_limit_and_says_so() {
        let live = Live::start_blank(None, None, WriteLevel::AskAlways);
        live.workers
            .spawn(|| std::thread::sleep(Duration::from_millis(600)));
        assert!(!live.wait_idle(Duration::from_millis(50)), "still running");
        assert!(live.wait_idle(Duration::from_secs(30)), "ends in the end");
        assert_eq!(live.in_flight(), 0);
    }
}
