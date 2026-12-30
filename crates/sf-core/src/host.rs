//! A session on a thread of its own.
//!
//! The session cannot be shared between threads (see [`crate::session`]), so
//! the front ends do not hold it: they hold a [`SessionHost`], send it commands
//! and get JSON back. One thread runs every command in the order they arrive,
//! which is also what keeps changes to a document in one clear order.
//!
//! More than one front end can hold the same host: the program's own window and an agent
//! over MCP. Each command says who it is run for (its *origin*), the undo steps it makes
//! remember that, and everyone who has subscribed is told what changed after each command.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::command::{CommandKind, CommandRegistry};
use crate::progress::Jobs;
use crate::session::{Session, SessionSnapshot};

/// What happened to a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Opened,
    /// Its content is new: it has a new generation.
    Changed,
    Closed,
    /// Its unsaved changes were written.
    Saved,
    /// It became the active document.
    Activated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocChange {
    pub doc: String,
    pub generation: u64,
    pub change: Change,
}

/// Told to every subscriber after a command that is not only a look, or that changed something.
#[derive(Debug, Clone)]
pub struct Event {
    /// Counts up from 1, so a subscriber can see that it missed none.
    pub seq: u64,
    pub origin: String,
    pub command: String,
    pub kind: CommandKind,
    pub ok: bool,
    /// What the command said besides its result: among it what the document's rules did.
    pub warnings: Vec<String>,
    pub docs: Vec<DocChange>,
    /// Steps that can be undone after the command.
    pub undo_depth: usize,
    pub redo_depth: usize,
    /// When the command was done.
    pub at: SystemTime,
}

type Closure = Box<dyn FnOnce(&mut Session, &CommandRegistry) + Send>;

enum Job {
    Command {
        name: String,
        args: Value,
        origin: String,
        reply: Sender<Value>,
    },
    Run(Closure),
}

type Subscribers = Arc<Mutex<Vec<Sender<Event>>>>;

pub struct SessionHost {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
    subscribers: Subscribers,
    /// The long commands running on the session, with their progress and cancel flags
    /// (`crate::progress`): read and set without waiting for the session.
    board: Arc<Jobs>,
}

/// The origin of a command nobody said anything about.
pub const LOCAL: &str = "local";

/// The origin of the commands the person's own window gives. What the person chose in the
/// window (a file in its file dialog) is theirs to choose, so it is not kept to the project
/// folder the way an agent's commands are (see [`Session::resolve_path`]). Only the window
/// uses it: an agent is `agent#N` (over the socket) or `mcp` (over stdio).
pub const PERSON: &str = "gui";

fn diff(before: &SessionSnapshot, after: &SessionSnapshot) -> Vec<DocChange> {
    let mut out = Vec::new();
    for (id, generation, dirty) in &after.docs {
        match before.docs.iter().find(|(b, _, _)| b == id) {
            None => out.push(DocChange {
                doc: id.clone(),
                generation: *generation,
                change: Change::Opened,
            }),
            Some((_, g, d)) => {
                if g != generation {
                    out.push(DocChange {
                        doc: id.clone(),
                        generation: *generation,
                        change: Change::Changed,
                    });
                } else if *d && !*dirty {
                    out.push(DocChange {
                        doc: id.clone(),
                        generation: *generation,
                        change: Change::Saved,
                    });
                }
            }
        }
    }
    for (id, generation, _) in &before.docs {
        if !after.docs.iter().any(|(a, _, _)| a == id) {
            out.push(DocChange {
                doc: id.clone(),
                generation: *generation,
                change: Change::Closed,
            });
        }
    }
    if before.active != after.active
        && let Some(id) = &after.active
    {
        let generation = after
            .docs
            .iter()
            .find(|(d, _, _)| d == id)
            .map_or(0, |(_, g, _)| *g);
        out.push(DocChange {
            doc: id.clone(),
            generation,
            change: Change::Activated,
        });
    }
    out
}

impl SessionHost {
    /// Start the thread. `setup` runs on it and makes the registry and session,
    /// since neither can be handed across.
    pub fn spawn(
        setup: impl FnOnce() -> (CommandRegistry, Session) + Send + 'static,
    ) -> SessionHost {
        let (tx, rx) = channel::<Job>();
        let subscribers: Subscribers = Arc::new(Mutex::new(Vec::new()));
        let told = Arc::clone(&subscribers);
        let board = Jobs::new();
        let board_inside = Arc::clone(&board);
        let thread = std::thread::Builder::new()
            .name("session".to_owned())
            // the kernel works deep in the stack on large shapes
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                let (registry, mut session) = setup();
                // the long commands report on the host's board, which the front ends read
                *session.ext::<Arc<Jobs>>() = board_inside;
                // scripts in documents call commands by name through the session
                let registry = std::rc::Rc::new(registry);
                session.attach_registry(std::rc::Rc::clone(&registry));
                // who opened the group that is open, so another's change can close it
                let mut group_owner: Option<String> = None;
                let mut seq = 0u64;
                for job in rx {
                    match job {
                        Job::Run(f) => f(&mut session, &registry),
                        Job::Command {
                            name,
                            args,
                            origin,
                            reply,
                        } => {
                            let kind = registry.spec(&name).map(|s| s.kind);
                            let looks = kind == Some(CommandKind::Read);
                            // a group one front end left open must not swallow another's work
                            // or block its undo
                            if !looks
                                && session.group_open()
                                && group_owner.as_deref().is_some_and(|o| o != origin)
                            {
                                while session.end_group() {}
                                group_owner = None;
                            }
                            let before = session.snapshot();
                            session.set_origin(Some(origin.clone()));
                            let answer = registry.call(&mut session, &name, args).0;
                            session.set_origin(None);
                            if session.group_open() {
                                group_owner.get_or_insert_with(|| origin.clone());
                            } else {
                                group_owner = None;
                            }
                            let after = session.snapshot();
                            let docs = diff(&before, &after);
                            if !looks || !docs.is_empty() {
                                seq += 1;
                                let event = Event {
                                    seq,
                                    origin,
                                    command: name,
                                    kind: kind.unwrap_or(CommandKind::Session),
                                    ok: answer["ok"] == json!(true),
                                    warnings: answer["warnings"]
                                        .as_array()
                                        .map(|w| {
                                            w.iter()
                                                .filter_map(|t| t.as_str().map(str::to_owned))
                                                .collect()
                                        })
                                        .unwrap_or_default(),
                                    docs,
                                    undo_depth: after.history_depth,
                                    redo_depth: after.redo_depth,
                                    at: SystemTime::now(),
                                };
                                let mut subs = told.lock().expect("subscribers");
                                subs.retain(|s| s.send(event.clone()).is_ok());
                            }
                            let _ = reply.send(answer);
                        }
                    }
                }
            })
            .expect("a thread can be started");
        SessionHost {
            jobs: Some(tx),
            thread: Some(thread),
            subscribers,
            board,
        }
    }

    /// The board of long commands running on the session (`crate::progress`): what they are
    /// doing and how far they got, and their cancel flags. Usable while the session is busy.
    pub fn jobs(&self) -> Arc<Jobs> {
        Arc::clone(&self.board)
    }

    /// Run a command for someone and wait for its answer: `{"ok": …}` as the registry gives it.
    /// `session.progress` and `session.cancel` are answered at once on this thread, so that they
    /// work while a long command keeps the session busy.
    pub fn call_as(&self, origin: &str, name: &str, args: Value) -> Value {
        Self::answer_of(&self.submit_as(origin, name, args))
    }

    /// Put a command in the session's line now and give back where its answer will come, without
    /// waiting for it. Commands submitted one after another from one thread are run in that order
    /// (a thread per command that each called `call_as` would race to the line). Read the answer
    /// with [`SessionHost::answer_of`].
    pub fn submit_as(&self, origin: &str, name: &str, args: Value) -> Receiver<Value> {
        let args = if args.is_null() { json!({}) } else { args };
        let (reply, answer) = channel();
        if let Some(now) = crate::progress::immediate(&self.board, origin, name, &args) {
            let _ = reply.send(now);
            return answer;
        }
        if let Some(tx) = self.jobs.as_ref() {
            // (when the session has stopped the job is dropped with its `reply`, and the answer
            // is `stopped`)
            let _ = tx.send(Job::Command {
                name: name.to_owned(),
                args,
                origin: origin.to_owned(),
                reply,
            });
        }
        answer
    }

    /// Wait for the answer of a submitted command: `{"ok": …}`, or `session_stopped` when the
    /// session went before answering.
    pub fn answer_of(answer: &Receiver<Value>) -> Value {
        answer.recv().unwrap_or_else(|_| stopped())
    }

    /// Run a command for nobody in particular.
    pub fn call(&self, name: &str, args: Value) -> Value {
        self.call_as(LOCAL, name, args)
    }

    /// Run a piece of code on the session's thread, with the session and the commands, and wait
    /// for what it gives back. For what a front end needs that is not a command: shapes to draw,
    /// which cannot leave the thread as they are.
    pub fn run<R: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Session, &CommandRegistry) -> R + Send + 'static,
    ) -> Option<R> {
        let (tx, rx) = channel();
        let sent = self.jobs.as_ref().is_some_and(|jobs| {
            jobs.send(Job::Run(Box::new(move |s, r| {
                let _ = tx.send(f(s, r));
            })))
            .is_ok()
        });
        if !sent {
            return None;
        }
        rx.recv().ok()
    }

    /// Be told about every command that changed something or that was not only a look. The
    /// receiver is dropped from the list when it is dropped.
    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = channel();
        self.subscribers.lock().expect("subscribers").push(tx);
        rx
    }
}

fn stopped() -> Value {
    json!({"ok": false, "error": {
        "code": "session_stopped",
        "message": "The session has stopped, probably because a command crashed it.",
        "hint": "Start a new session."}})
}

impl Drop for SessionHost {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
