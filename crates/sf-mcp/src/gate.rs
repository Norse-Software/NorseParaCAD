//! What an agent may do to a document that a person has open.
//!
//! The person's window and the agent hold the same session, so the agent's changes show up
//! at once, in the same undo stack. The gate is the person's hand on it. An agent may always
//! look. What it may change is a *level* the person sets: never, ask every time, or ask only
//! for what takes something away. Asking is a request that waits in a list the window shows,
//! with the command and its input, until the person allows or refuses it. One press of *stop*
//! refuses everything waiting, shuts the level to *never* and cuts the agent's connections.
//!
//! The gate has no window in it. A front end reads [`Gate::view`] when it is told by the
//! waker that something happened, and calls [`Gate::approve`], [`Gate::deny`], [`Gate::stop`]
//! and [`Gate::set_level`].

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tokio::sync::oneshot;

/// How much an agent may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteLevel {
    /// Nothing: the agent can only look.
    Never,
    /// Every change waits for the person.
    AskAlways,
    /// Changes go through; what takes something away (or writes a file) waits.
    AskDestructive,
}

impl WriteLevel {
    pub fn label(self) -> &'static str {
        match self {
            WriteLevel::Never => "never",
            WriteLevel::AskAlways => "ask every time",
            WriteLevel::AskDestructive => "ask only for what removes something",
        }
    }
}

/// What the gate did with a command, for the log the person can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Let through, still running.
    Running,
    /// Let through and finished; `true` if the command worked.
    Done(bool),
    /// Waiting for the person.
    Waiting,
    Allowed,
    /// The person said no.
    Refused,
    /// The level is *never*.
    Blocked,
    /// Nobody answered in time.
    TimedOut,
    /// The person pressed stop.
    Stopped,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub id: u64,
    pub at: SystemTime,
    pub who: String,
    pub command: String,
    /// The commands inside, for a batch: name and how many times.
    pub detail: String,
    pub outcome: Outcome,
}

/// A request waiting for the person.
#[derive(Debug, Clone)]
pub struct PendingView {
    pub id: u64,
    pub who: String,
    pub command: String,
    pub destructive: bool,
    /// Whether the person can allow it for good ([`Gate::approve_always`]): not what takes
    /// something away, and not a batch, whose steps are other commands each time.
    pub can_always: bool,
    /// The input, as the agent sent it, shortened for a window. For a batch: its name, and a
    /// line for every step with the command and its input.
    pub input: String,
    pub waiting: Duration,
}

/// Everything a window needs to draw the gate.
#[derive(Debug, Clone)]
pub struct GateView {
    pub level: WriteLevel,
    pub pending: Vec<PendingView>,
    /// A change is being made, or waits for the person: show that the agent is writing.
    pub writing: bool,
    /// How many of the agent's connections are open.
    pub connections: usize,
    /// Latest last.
    pub log: Vec<LogEntry>,
    /// The documents given a level of their own.
    pub doc_levels: Vec<(String, WriteLevel)>,
    /// What the person has said an agent may always do: (agent, command).
    pub always: Vec<(String, String)>,
    /// The agents connected: how the gate knows them, and the name the person gave.
    pub agents: Vec<AgentView>,
}

/// An agent that is connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentView {
    pub who: String,
    /// What the person calls it; empty if nothing.
    pub name: String,
}

struct Pending {
    id: u64,
    who: String,
    command: String,
    destructive: bool,
    can_always: bool,
    input: String,
    since: std::time::Instant,
    tx: oneshot::Sender<bool>,
}

struct Connection {
    id: u64,
    close: Box<dyn Fn() + Send + Sync>,
}

struct State {
    level: WriteLevel,
    /// Documents with a level of their own, by the document's id.
    doc_levels: HashMap<String, WriteLevel>,
    /// The document a command without `doc` acts on.
    active_doc: Option<String>,
    /// Allowed for good: (agent, command).
    always: Vec<(String, String)>,
    /// Names the person gave the agents, by how the gate knows them.
    names: HashMap<String, String>,
    pending: Vec<Pending>,
    running: usize,
    log: VecDeque<LogEntry>,
    next: u64,
    connections: Vec<Connection>,
}

struct Inner {
    state: Mutex<State>,
    waker: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    timeout: Mutex<Duration>,
}

#[derive(Clone)]
pub struct Gate {
    inner: Arc<Inner>,
}

const LOG_LIMIT: usize = 200;

fn shorten(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() <= 300 {
        s
    } else {
        format!("{}…", s.chars().take(300).collect::<String>())
    }
}

/// What the gate asks about a command: from `commands.list`.
pub struct CommandInfo {
    pub name: String,
    pub kind: String,
    pub destructive: bool,
    pub writes_files: bool,
}

impl CommandInfo {
    pub fn from_spec(spec: &Value) -> CommandInfo {
        CommandInfo {
            name: spec["name"].as_str().unwrap_or_default().to_owned(),
            kind: spec["kind"].as_str().unwrap_or("write").to_owned(),
            destructive: spec["destructive"].as_bool().unwrap_or(false),
            writes_files: spec["writes_files"].as_bool().unwrap_or(false),
        }
    }

    /// Everything that is not a look is a change: opening, closing, switching and undoing too,
    /// since they change what the person sees and what the person's next command acts on.
    pub fn changes(&self) -> bool {
        self.kind != "read"
    }

    /// Whether it always asks: it takes something away, or writes a file.
    fn takes_away(&self) -> bool {
        self.destructive || self.writes_files
    }
}

/// A command with its input, at the gate.
type Asked<'a> = (&'a CommandInfo, &'a Value);

/// The steps of a batch as the person is asked about them: all of them, a line each.
fn listed(label: &str, steps: &[Asked<'_>]) -> String {
    // (as JSON text: a name or an input with a line break in it cannot pass for another step)
    let mut out = format!(
        "{}: {} steps, one undo step",
        shorten(&Value::String(label.to_owned())),
        steps.len()
    );
    for (at, (info, input)) in steps.iter().enumerate() {
        let takes = if info.takes_away() {
            " (takes something away)"
        } else {
            ""
        };
        out.push_str(&format!("\n{at}. {}{takes} {}", info.name, shorten(input)));
    }
    out
}

/// The commands of a batch for the log: each name once, with how many times.
fn counted(steps: &[Asked<'_>]) -> String {
    let mut names: Vec<(&str, usize)> = Vec::new();
    for (info, _) in steps {
        match names.iter_mut().find(|(n, _)| *n == info.name) {
            Some((_, times)) => *times += 1,
            None => names.push((&info.name, 1)),
        }
    }
    let text = |(n, times): &(&str, usize)| match times {
        1 => (*n).to_owned(),
        _ => format!("{n} x{times}"),
    };
    names.iter().map(text).collect::<Vec<_>>().join(", ")
}

/// What the levels say about one command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    /// It only looks.
    Look,
    Pass,
    Ask,
    Block,
}

/// A command that went through the gate: tell the gate how it ended.
pub struct Permit {
    gate: Option<Gate>,
    log_id: Option<u64>,
}

impl Permit {
    pub fn finish(mut self, ok: bool) {
        if let (Some(g), Some(id)) = (self.gate.take(), self.log_id) {
            g.finish(id, ok);
        }
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        // a command that was cut off still stops being "running"
        if let (Some(g), Some(id)) = (self.gate.take(), self.log_id) {
            g.finish(id, false);
        }
    }
}

impl Gate {
    pub fn new(level: WriteLevel) -> Gate {
        Gate {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    level,
                    doc_levels: HashMap::new(),
                    active_doc: None,
                    always: Vec::new(),
                    names: HashMap::new(),
                    pending: Vec::new(),
                    running: 0,
                    log: VecDeque::new(),
                    next: 1,
                    connections: Vec::new(),
                }),
                waker: Mutex::new(None),
                timeout: Mutex::new(Duration::from_secs(120)),
            }),
        }
    }

    /// Called, from whatever thread it happens on, when anything the window shows has changed.
    pub fn set_waker(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.inner.waker.lock().expect("waker") = Some(Box::new(f));
    }

    /// How long a request waits for the person before it is refused. 120 seconds to begin with.
    pub fn set_timeout(&self, d: Duration) {
        *self.inner.timeout.lock().expect("timeout") = d;
    }

    fn wake(&self) {
        if let Some(f) = self.inner.waker.lock().expect("waker").as_ref() {
            f();
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().expect("gate state")
    }

    fn log(state: &mut State, who: &str, command: &str, detail: &str, outcome: Outcome) -> u64 {
        let id = state.next;
        state.next += 1;
        state.log.push_back(LogEntry {
            id,
            at: SystemTime::now(),
            who: who.to_owned(),
            command: command.to_owned(),
            detail: detail.to_owned(),
            outcome,
        });
        while state.log.len() > LOG_LIMIT {
            state.log.pop_front();
        }
        id
    }

    fn set_outcome(state: &mut State, id: u64, outcome: Outcome) {
        if let Some(e) = state.log.iter_mut().find(|e| e.id == id) {
            e.outcome = outcome;
        }
    }

    pub fn level(&self) -> WriteLevel {
        self.state().level
    }

    pub fn set_level(&self, level: WriteLevel) {
        self.state().level = level;
        self.wake();
    }

    /// Give a document a level of its own, or (with `None`) let it follow the general one.
    pub fn set_doc_level(&self, doc: &str, level: Option<WriteLevel>) {
        {
            let mut s = self.state();
            match level {
                Some(l) => {
                    s.doc_levels.insert(doc.to_owned(), l);
                }
                None => {
                    s.doc_levels.remove(doc);
                }
            }
        }
        self.wake();
    }

    pub fn doc_level(&self, doc: &str) -> Option<WriteLevel> {
        self.state().doc_levels.get(doc).copied()
    }

    /// Say which document a command without `doc` acts on (the window tells it).
    pub fn set_active_doc(&self, doc: Option<&str>) {
        self.state().active_doc = doc.map(str::to_owned);
    }

    /// Give an agent a name a person can read. An empty name takes it away.
    pub fn set_agent_name(&self, who: &str, name: &str) {
        {
            let mut s = self.state();
            if name.trim().is_empty() {
                s.names.remove(who);
            } else {
                s.names.insert(who.to_owned(), name.trim().to_owned());
            }
        }
        self.wake();
    }

    /// Let a waiting request through, and every later one of that command from that agent that
    /// does not take something away. A batch is let through this once and not remembered, and
    /// neither are the commands in it. Returns false if nothing waits under the number.
    pub fn approve_always(&self, id: u64) -> bool {
        let remember = {
            let s = self.state();
            s.pending
                .iter()
                .find(|p| p.id == id)
                .filter(|p| p.can_always)
                .map(|p| (p.who.clone(), p.command.clone()))
        };
        if let Some(pair) = remember {
            let mut s = self.state();
            if !s.always.contains(&pair) {
                s.always.push(pair);
            }
        }
        self.resolve(id, true)
    }

    /// Take back an "always".
    pub fn forget_always(&self, who: &str, command: &str) {
        self.state()
            .always
            .retain(|(w, c)| !(w == who && c == command));
        self.wake();
    }

    pub fn view(&self) -> GateView {
        let s = self.state();
        let named = |who: &str| s.names.get(who).cloned().unwrap_or_else(|| who.to_owned());
        GateView {
            level: s.level,
            doc_levels: s.doc_levels.iter().map(|(d, l)| (d.clone(), *l)).collect(),
            always: s.always.clone(),
            agents: s
                .connections
                .iter()
                .map(|c| {
                    let who = format!("agent#{}", c.id);
                    AgentView {
                        name: s.names.get(&who).cloned().unwrap_or_default(),
                        who,
                    }
                })
                .collect(),
            pending: s
                .pending
                .iter()
                .map(|p| PendingView {
                    id: p.id,
                    who: named(&p.who),
                    command: p.command.clone(),
                    destructive: p.destructive,
                    can_always: p.can_always,
                    input: p.input.clone(),
                    waiting: p.since.elapsed(),
                })
                .collect(),
            writing: s.running > 0 || !s.pending.is_empty(),
            connections: s.connections.len(),
            log: s
                .log
                .iter()
                .cloned()
                .map(|mut e| {
                    e.who = named(&e.who);
                    e
                })
                .collect(),
        }
    }

    fn resolve(&self, id: u64, allow: bool) -> bool {
        let found = {
            let mut s = self.state();
            let at = s.pending.iter().position(|p| p.id == id);
            at.map(|i| {
                let p = s.pending.remove(i);
                let outcome = if allow {
                    Outcome::Allowed
                } else {
                    Outcome::Refused
                };
                Self::set_outcome(&mut s, p.id, outcome);
                p
            })
        };
        let Some(p) = found else { return false };
        let _ = p.tx.send(allow);
        self.wake();
        true
    }

    /// Let a waiting request through.
    pub fn approve(&self, id: u64) -> bool {
        self.resolve(id, true)
    }

    /// Refuse a waiting request.
    pub fn deny(&self, id: u64) -> bool {
        self.resolve(id, false)
    }

    /// The person presses stop: every request waiting is refused, the level becomes *never*, and
    /// the agent's connections are cut. A command already being made is not interrupted (each is
    /// short and atomic); the next one is refused.
    pub fn stop(&self) {
        let (pending, closers) = {
            let mut s = self.state();
            s.level = WriteLevel::Never;
            // nothing is left that lets an agent on: not a level of a document, not an "always"
            for l in s.doc_levels.values_mut() {
                *l = WriteLevel::Never;
            }
            s.always.clear();
            let pending: Vec<Pending> = std::mem::take(&mut s.pending);
            for p in &pending {
                Self::set_outcome(&mut s, p.id, Outcome::Stopped);
            }
            Self::log(&mut s, "person", "stop", "", Outcome::Stopped);
            let closers: Vec<Connection> = std::mem::take(&mut s.connections);
            (pending, closers)
        };
        for p in pending {
            let _ = p.tx.send(false);
        }
        for c in closers {
            (c.close)();
        }
        self.wake();
    }

    /// A connection was made; the gate can cut it. Returns its number for `unregister`.
    pub fn register(&self, close: impl Fn() + Send + Sync + 'static) -> u64 {
        let id = {
            let mut s = self.state();
            let id = s.next;
            s.next += 1;
            s.connections.push(Connection {
                id,
                close: Box::new(close),
            });
            id
        };
        self.wake();
        id
    }

    pub fn unregister(&self, id: u64) {
        self.state().connections.retain(|c| c.id != id);
        self.wake();
    }

    fn finish(&self, log_id: u64, ok: bool) {
        {
            let mut s = self.state();
            s.running = s.running.saturating_sub(1);
            Self::set_outcome(&mut s, log_id, Outcome::Done(ok));
        }
        self.wake();
    }

    /// What the levels and what the person allowed for good say about one command.
    fn judge(state: &State, who: &str, info: &CommandInfo, input: &Value) -> Verdict {
        if !info.changes() {
            return Verdict::Look;
        }
        // the document it acts on has the level it was given, else the general one
        let doc = input
            .get("doc")
            .and_then(Value::as_str)
            .or(state.active_doc.as_deref());
        let level = doc
            .and_then(|d| state.doc_levels.get(d))
            .copied()
            .unwrap_or(state.level);
        let takes = info.takes_away();
        let allowed_always = !takes
            && state
                .always
                .iter()
                .any(|(w, c)| w == who && *c == info.name);
        match level {
            WriteLevel::Never => Verdict::Block,
            _ if allowed_always => Verdict::Pass,
            WriteLevel::AskDestructive if !takes => Verdict::Pass,
            WriteLevel::AskAlways | WriteLevel::AskDestructive => Verdict::Ask,
        }
    }

    /// Ask whether `who` may run `command`. Returns a permit to finish when it ran, or the error
    /// to give the agent. A look goes straight through. A change waits when the level says so,
    /// and only the person (or the time-out, or stop) ends the wait.
    pub async fn admit(
        &self,
        who: &str,
        info: &CommandInfo,
        input: &Value,
    ) -> Result<Permit, Value> {
        self.enter(who, &[(info, input)], None).await
    }

    /// As `admit`, for a batch: `steps` are the commands in it with their input, exactly as they
    /// will run. Each is judged as if it came by itself, and the strictest answer counts: one
    /// step the agent may not do stops them all, and if one has to be asked about, the person is
    /// asked once and shown every step. What the person has allowed for good covers the steps
    /// that are that command; allowing the batch covers this batch only.
    pub async fn admit_batch(
        &self,
        who: &str,
        label: &str,
        steps: &[(CommandInfo, Value)],
    ) -> Result<Permit, Value> {
        let steps: Vec<(&CommandInfo, &Value)> = steps.iter().map(|(i, v)| (i, v)).collect();
        self.enter(who, &steps, Some(label)).await
    }

    /// `batch`: the label, when the steps are those of a batch and not one command by itself.
    async fn enter(
        &self,
        who: &str,
        steps: &[Asked<'_>],
        batch: Option<&str>,
    ) -> Result<Permit, Value> {
        let single = steps.first().map_or("", |(i, _)| i.name.as_str());
        let command = batch.map_or(single, |_| sf_core::batch::NAME);
        let detail = batch.map_or_else(String::new, |_| counted(steps));
        let destructive = steps.iter().any(|(i, _)| i.takes_away());
        enum Plan {
            /// Which step it was.
            Block(usize),
            Ask(oneshot::Receiver<bool>, u64),
        }
        let timeout = *self.inner.timeout.lock().expect("timeout");
        let plan = {
            // judged and entered under one lock, so a stop cannot come in between
            let mut s = self.state();
            let verdicts: Vec<Verdict> = steps
                .iter()
                .map(|(info, input)| Self::judge(&s, who, info, input))
                .collect();
            let verdict = verdicts.iter().copied().max().unwrap_or(Verdict::Look);
            match verdict {
                Verdict::Look => {
                    return Ok(Permit {
                        gate: None,
                        log_id: None,
                    });
                }
                Verdict::Block => {
                    Self::log(&mut s, who, command, &detail, Outcome::Blocked);
                    Plan::Block(verdicts.iter().position(|v| *v == verdict).unwrap_or(0))
                }
                Verdict::Pass => {
                    s.running += 1;
                    let id = Self::log(&mut s, who, command, &detail, Outcome::Running);
                    return {
                        drop(s);
                        self.wake();
                        Ok(Permit {
                            gate: Some(self.clone()),
                            log_id: Some(id),
                        })
                    };
                }
                Verdict::Ask => {
                    let (tx, rx) = oneshot::channel();
                    let id = Self::log(&mut s, who, command, &detail, Outcome::Waiting);
                    s.pending.push(Pending {
                        id,
                        who: who.to_owned(),
                        command: command.to_owned(),
                        destructive,
                        // (the steps of a batch are other commands each time)
                        can_always: batch.is_none() && !destructive,
                        input: match batch {
                            Some(label) => listed(label, steps),
                            None => steps.first().map_or_else(String::new, |(_, v)| shorten(v)),
                        },
                        since: std::time::Instant::now(),
                        tx,
                    });
                    Plan::Ask(rx, id)
                }
            }
        };
        match plan {
            Plan::Block(at) => {
                self.wake();
                let name = steps.get(at).map_or("", |(i, _)| i.name.as_str());
                let changes = match batch {
                    Some(_) => format!("Step {at} of the batch (`{name}`) changes something"),
                    None => format!("`{name}` changes something"),
                };
                Err(error(
                    "agent_writes_off",
                    format!(
                        "{changes}, and the person using the program has set the agent to look only."
                    ),
                    "Say what you would do and ask the person to allow changes, or keep to commands that only look.",
                ))
            }
            Plan::Ask(rx, id) => {
                self.wake();
                let answer = tokio::time::timeout(timeout, rx).await;
                match answer {
                    Ok(Ok(true)) => {
                        let mut s = self.state();
                        s.running += 1;
                        Self::set_outcome(&mut s, id, Outcome::Running);
                        drop(s);
                        self.wake();
                        Ok(Permit {
                            gate: Some(self.clone()),
                            log_id: Some(id),
                        })
                    }
                    Ok(_) => Err(error(
                        "refused_by_person",
                        format!("The person using the program did not allow `{command}`."),
                        "Do not try the same change again. Ask what they want instead, or carry on with something that only looks.",
                    )),
                    Err(_) => {
                        {
                            let mut s = self.state();
                            s.pending.retain(|p| p.id != id);
                            Self::set_outcome(&mut s, id, Outcome::TimedOut);
                        }
                        self.wake();
                        Err(error(
                            "approval_timed_out",
                            format!(
                                "Nobody answered the request to run `{command}` in {} seconds.",
                                timeout.as_secs()
                            ),
                            "The person may be away. Ask in the conversation, and try again when they are back.",
                        ))
                    }
                }
            }
        }
    }
}

fn error(code: &str, message: String, hint: &str) -> Value {
    json!({"ok": false, "error": {"code": code, "message": message, "hint": hint}})
}
