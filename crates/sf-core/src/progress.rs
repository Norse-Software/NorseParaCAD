//! Long commands that say how far they got and can be asked to stop.
//!
//! The session runs one command at a time on its own thread (see [`crate::host`]), so while a
//! long one runs (the finite element check: meshing, assembly, solve) nothing else can reach
//! the session. The [`Jobs`] board lives beside it, shared by the session's thread and every
//! front end: a long command starts a [`Job`] on it and reports its stage and fraction; a front
//! end reads the board ([`Jobs::list`]) and sets a job's cancel flag ([`Jobs::cancel`]) without
//! waiting for the session. The command looks at the flag at safe points and stops with the
//! error `cancelled` ("Cancelled."), leaving the documents as they were.
//!
//! Two commands read and write the board: `session.progress` and `session.cancel`. A host
//! answers them at once on the caller's thread ([`immediate`]), even while the session is busy.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use serde_json::{Value, json};

use crate::command::CommandError;
use crate::session::Session;

/// The error code of a command that was stopped on request.
pub const CANCELLED: &str = "cancelled";

/// What a cancelled command says.
pub const CANCELLED_MESSAGE: &str = "Cancelled.";

/// The error of a command that was stopped on request.
pub fn cancelled_error() -> CommandError {
    CommandError::new(CANCELLED, CANCELLED_MESSAGE)
        .with_hint("Nothing was changed. Run it again when you want the result.")
}

/// The commands a host answers on the caller's thread.
pub const IMMEDIATE: [&str; 2] = ["session.progress", "session.cancel"];

/// One running job, as the board shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct JobInfo {
    /// Counts up from 1 in this session.
    pub id: u64,
    /// The command that runs it (`analysis.check`).
    pub command: String,
    /// Who asked for it (`gui`, `mcp`, an agent's name).
    pub origin: String,
    /// The stage now under way, in a few words.
    pub stage: String,
    /// How far through the stage, 0 to 1, when it can tell.
    pub stage_fraction: Option<f64>,
    /// How far through the whole job, 0 to 1 (never goes back).
    pub fraction: f64,
    /// Seconds since it started.
    pub seconds: f64,
    /// Whether it was asked to stop (it stops at the next safe point).
    pub cancel_requested: bool,
}

impl JobInfo {
    /// As JSON, for the commands and events.
    pub fn to_json(&self) -> Value {
        json!({
            "job": self.id,
            "command": self.command,
            "origin": self.origin,
            "stage": self.stage,
            "stage_fraction": self.stage_fraction,
            "fraction": (self.fraction * 1000.0).round() / 1000.0,
            "seconds": (self.seconds * 100.0).round() / 100.0,
            "cancel_requested": self.cancel_requested,
        })
    }
}

#[derive(Debug)]
struct Shown {
    stage: String,
    stage_fraction: Option<f64>,
    fraction: f64,
}

#[derive(Debug)]
struct JobState {
    id: u64,
    command: String,
    origin: String,
    started: Instant,
    cancel: AtomicBool,
    shown: Mutex<Shown>,
}

/// The board of running jobs of one session.
#[derive(Debug, Default)]
pub struct Jobs {
    running: Mutex<Vec<Arc<JobState>>>,
    next: AtomicU64,
}

/// A job while it runs; it leaves the board when dropped (however the command ends).
#[derive(Debug)]
pub struct Job {
    state: Arc<JobState>,
    board: Arc<Jobs>,
}

impl Jobs {
    /// An empty board.
    pub fn new() -> Arc<Jobs> {
        Arc::new(Jobs::default())
    }

    /// Put a job on the board.
    pub fn start(self: &Arc<Self>, command: &str, origin: &str) -> Job {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let state = Arc::new(JobState {
            id,
            command: command.to_owned(),
            origin: origin.to_owned(),
            started: Instant::now(),
            cancel: AtomicBool::new(false),
            shown: Mutex::new(Shown {
                stage: "Starting".to_owned(),
                stage_fraction: None,
                fraction: 0.0,
            }),
        });
        self.lock().push(Arc::clone(&state));
        Job {
            state,
            board: Arc::clone(self),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Arc<JobState>>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The jobs running now, oldest first.
    pub fn list(&self) -> Vec<JobInfo> {
        self.lock().iter().map(|s| info(s)).collect()
    }

    /// Ask one job to stop. Gives whether it was running.
    pub fn cancel(&self, id: u64) -> bool {
        self.cancel_where(|s| s.id == id) > 0
    }

    /// Ask every job of `origin` to stop. Gives how many.
    pub fn cancel_origin(&self, origin: &str) -> usize {
        self.cancel_where(|s| s.origin == origin)
    }

    /// Ask every job to stop (the program is closing). Gives how many.
    pub fn cancel_all(&self) -> usize {
        self.cancel_where(|_| true)
    }

    fn cancel_where(&self, pick: impl Fn(&JobState) -> bool) -> usize {
        let list = self.lock();
        let mut n = 0;
        for s in list.iter().filter(|s| pick(s)) {
            s.cancel.store(true, Ordering::SeqCst);
            n += 1;
        }
        n
    }
}

fn info(s: &JobState) -> JobInfo {
    let shown = s.shown.lock().unwrap_or_else(PoisonError::into_inner);
    JobInfo {
        id: s.id,
        command: s.command.clone(),
        origin: s.origin.clone(),
        stage: shown.stage.clone(),
        stage_fraction: shown.stage_fraction,
        fraction: shown.fraction,
        seconds: s.started.elapsed().as_secs_f64(),
        cancel_requested: s.cancel.load(Ordering::SeqCst),
    }
}

impl Job {
    /// The job's number on the board.
    pub fn id(&self) -> u64 {
        self.state.id
    }

    /// Whether it was asked to stop.
    pub fn cancelled(&self) -> bool {
        self.state.cancel.load(Ordering::Relaxed)
    }

    /// `Err(cancelled)` when it was asked to stop: `job.check()?` at a safe point.
    pub fn check(&self) -> Result<(), CommandError> {
        if self.cancelled() {
            Err(cancelled_error())
        } else {
            Ok(())
        }
    }

    /// Say which stage is under way and how far through it (`stage_fraction`), and how far
    /// through the whole job that is (`fraction`, kept from going back).
    pub fn report(&self, stage: &str, stage_fraction: Option<f64>, fraction: f64) {
        let mut shown = self
            .state
            .shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if shown.stage != stage {
            stage.clone_into(&mut shown.stage);
        }
        shown.stage_fraction = stage_fraction.map(|f| f.clamp(0.0, 1.0));
        if fraction.is_finite() {
            shown.fraction = shown.fraction.max(fraction.clamp(0.0, 1.0));
        }
    }

    /// The job as the board shows it now.
    pub fn info(&self) -> JobInfo {
        info(&self.state)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let id = self.state.id;
        self.board.lock().retain(|s| s.id != id);
    }
}

/// The board of a session (the host puts its own in; a session made alone has one of its own).
pub fn board(s: &mut Session) -> Arc<Jobs> {
    Arc::clone(s.ext::<Arc<Jobs>>())
}

/// Start a job for the command now running on the session, under the session's origin.
pub fn start(s: &mut Session, command: &str) -> Job {
    let origin = s.origin().unwrap_or(crate::host::LOCAL).to_owned();
    board(s).start(command, &origin)
}

/// The answer of `session.progress`: the running jobs (all of them: anyone may look).
pub fn progress_answer(jobs: &Jobs) -> Value {
    let list: Vec<Value> = jobs.list().iter().map(JobInfo::to_json).collect();
    json!({"running": list.len(), "jobs": list})
}

/// What `session.cancel` does: stop the job `job` when it is the caller's own (or `origin` is
/// the person's window, `gui`), else every running job of the caller. Gives the answer.
pub fn cancel_answer(jobs: &Jobs, origin: &str, job: Option<u64>) -> Result<Value, CommandError> {
    let mine = |info: &JobInfo| info.origin == origin || origin == "gui";
    let list = jobs.list();
    let cancelled: Vec<u64> = match job {
        Some(id) => {
            let Some(found) = list.iter().find(|j| j.id == id) else {
                return Err(CommandError::new(
                    "no_such_job",
                    format!("Job {id} is not running (it may have ended)."),
                )
                .with_hint("session.progress lists the jobs that are running."));
            };
            if !mine(found) {
                return Err(CommandError::new(
                    "not_your_job",
                    format!(
                        "Job {id} ({}) was started by `{}`; only they can stop it.",
                        found.command, found.origin
                    ),
                ));
            }
            jobs.cancel(id);
            vec![id]
        }
        None => {
            let ids: Vec<u64> = list.iter().filter(|j| mine(j)).map(|j| j.id).collect();
            for id in &ids {
                jobs.cancel(*id);
            }
            ids
        }
    };
    Ok(json!({
        "cancelled": cancelled,
        "note": if cancelled.is_empty() {
            "Nothing of yours was running."
        } else {
            "Asked to stop: the command stops at its next safe point (within about a second; the factorisation of a large stiffness matrix finishes first) and answers `cancelled`."
        },
    }))
}

/// Answer `session.progress` or `session.cancel` on the caller's thread (the host does this so
/// that they work while the session is busy). `None` for any other command.
pub fn immediate(jobs: &Jobs, origin: &str, name: &str, args: &Value) -> Option<Value> {
    let reply = |r: Result<Value, CommandError>| match r {
        Ok(v) => json!({"ok": true, "result": v, "warnings": []}),
        Err(e) => json!({"ok": false, "error": e.to_json()}),
    };
    let fields = args.as_object().map(|o| o.len()).unwrap_or(0);
    let unknown = |allowed: &[&str]| {
        args.as_object()
            .and_then(|o| o.keys().find(|k| !allowed.contains(&k.as_str())).cloned())
    };
    match name {
        "session.progress" => Some(reply(if fields > 0 {
            Err(CommandError::new(
                "invalid_input",
                format!(
                    "unknown field `{}`, expected nothing",
                    unknown(&[]).unwrap_or_default()
                ),
            ))
        } else {
            Ok(progress_answer(jobs))
        })),
        "session.cancel" => {
            if let Some(k) = unknown(&["job"]) {
                return Some(reply(Err(CommandError::new(
                    "invalid_input",
                    format!("unknown field `{k}`, expected `job`"),
                ))));
            }
            let job = match args.get("job") {
                None | Some(Value::Null) => None,
                Some(v) => match v.as_u64() {
                    Some(id) => Some(id),
                    None => {
                        return Some(reply(Err(CommandError::new(
                            "invalid_input",
                            "`job` must be a job number from session.progress",
                        ))));
                    }
                },
            };
            Some(reply(cancel_answer(jobs, origin, job)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_is_listed_while_it_runs_and_its_flag_is_set_by_cancel() {
        let jobs = Jobs::new();
        let job = jobs.start("analysis.check", "gui");
        job.report("Meshing", Some(0.5), 0.2);
        job.report("Meshing", Some(0.6), 0.1); // the whole never goes back
        let l = jobs.list();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].stage, "Meshing");
        assert!((l[0].fraction - 0.2).abs() < 1e-12);
        assert!(!job.cancelled());
        assert!(job.check().is_ok());
        assert!(jobs.cancel(job.id()));
        assert!(job.cancelled());
        assert_eq!(job.check().unwrap_err().code, CANCELLED);
        drop(job);
        assert!(jobs.list().is_empty());
        assert!(!jobs.cancel(1));
    }

    #[test]
    fn an_agent_may_stop_only_its_own_jobs_and_the_window_any() {
        let jobs = Jobs::new();
        let person = jobs.start("analysis.check", "gui");
        let r = immediate(&jobs, "agent", "session.cancel", &json!({})).unwrap();
        assert_eq!(r["result"]["cancelled"], json!([]));
        assert!(!person.cancelled());
        let r = immediate(
            &jobs,
            "agent",
            "session.cancel",
            &json!({"job": person.id()}),
        )
        .unwrap();
        assert_eq!(r["error"]["code"], "not_your_job");
        let agents = jobs.start("analysis.report", "agent");
        let r = immediate(&jobs, "agent", "session.cancel", &json!({})).unwrap();
        assert_eq!(r["result"]["cancelled"], json!([agents.id()]));
        assert!(agents.cancelled() && !person.cancelled());
        let r = immediate(&jobs, "gui", "session.cancel", &json!({"job": person.id()})).unwrap();
        assert_eq!(r["ok"], true);
        assert!(person.cancelled());
        let r = immediate(&jobs, "gui", "session.cancel", &json!({"job": 99})).unwrap();
        assert_eq!(r["error"]["code"], "no_such_job");
        let r = immediate(&jobs, "gui", "session.cancel", &json!({"what": 1})).unwrap();
        assert_eq!(r["error"]["code"], "invalid_input");
        let p = immediate(&jobs, "gui", "session.progress", &json!({})).unwrap();
        assert_eq!(p["result"]["running"], 2);
        assert_eq!(p["result"]["jobs"][0]["command"], "analysis.check");
        assert!(immediate(&jobs, "gui", "session.undo", &json!({})).is_none());
    }
}
