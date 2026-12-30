//! Rules in a running session: which documents may run theirs, what each document's watching
//! rules last saw, and the hooks that run rules when a document is opened, changed or saved.
//!
//! A rule that runs here is part of the command that set it off: its changes are in that
//! command's undo step, and what it logged and changed comes back as the command's warnings.
//! The session is moved into the script's keeping while it runs (so that `call(...)` can run
//! commands) and given back after.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use indexmap::IndexMap;
use serde_json::Value;
use sf_core::command::{CommandHooks, CommandRegistry, Output};
use sf_core::session::Session;
use sf_part::{CodeHost, CodeOutput, CodeWho};

use crate::engine::{Limits, RhaiHost};
use crate::env::{Bridge, FormMode};
use crate::named::ReadParams;
use crate::rule::{RuleResult, RuleSet};
use crate::runner::{Event, run_rule_bridged};
use crate::trust::{Trust, default_store};

/// What the session knows about scripts.
pub struct ScriptState {
    pub trust: Trust,
    /// Whether scripts of a document from a file may be allowed by a command: only a front end
    /// with a person at it says yes.
    pub can_allow: bool,
    /// What each document's watching rules last saw, by document.
    seen: HashMap<String, IndexMap<String, f64>>,
    /// What they had seen when the batch that is running began, for when it is taken back.
    seen_before_batch: Option<HashMap<String, IndexMap<String, f64>>>,
    /// A rule is running: rules set off by what it does would be a loop.
    busy: bool,
}

impl Default for ScriptState {
    fn default() -> Self {
        let mut trust = Trust::load(default_store());
        trust.allow_all = std::env::var_os("SF_ALLOW_SCRIPTS").is_some_and(|v| v == "1");
        ScriptState {
            trust,
            can_allow: false,
            seen: HashMap::new(),
            seen_before_batch: None,
            busy: false,
        }
    }
}

pub fn state(session: &mut Session) -> &mut ScriptState {
    session.ext::<ScriptState>()
}

/// May the scripts of this document run?
pub fn trusted(session: &mut Session, id: &str) -> bool {
    let (path, from_disk) = match session.entry(Some(id)) {
        Ok((_, e)) => (e.path.clone(), session.arrived_from_disk(id)),
        Err(_) => return false,
    };
    state(session).trust.allows(id, path.as_deref(), from_disk)
}

/// What a rule or an event gave, as lines for a person or an agent.
pub fn notes(results: &[RuleResult]) -> Vec<String> {
    let mut out = Vec::new();
    for r in results {
        let mut line = format!("rule {}", r.summary());
        if !r.output.is_empty() {
            line.push_str(&format!(" | {}", r.output.replace('\n', " | ")));
        }
        out.push(line);
    }
    out
}

/// Which rules to run.
pub enum Which {
    Event(Event),
    One(i64),
    All,
}

/// Run rules on a document of the session, the way `which` says. The rules (and what they
/// call) are one step in whatever command is running them.
pub fn run_rules(
    session: &mut Session,
    id: &str,
    which: Which,
    forms: &FormMode,
    limits: Limits,
) -> Vec<RuleResult> {
    let allowed = trusted(session, id);
    let Ok((_, entry)) = session.entry(Some(id)) else {
        return vec![];
    };
    let mut doc = entry.doc.clone();
    let mut set = RuleSet::from_model(&doc.model);
    set.seen = state(session).seen.get(id).cloned().unwrap_or_default();
    if set.is_empty() {
        return vec![];
    }
    let registry = session.registry();
    state(session).busy = true;
    session.set_quiet(true);
    // the session goes into the script's keeping, so that it can call commands
    let rc = Rc::new(RefCell::new(std::mem::take(session)));
    let bridge = registry.map(|registry| Bridge {
        session: Rc::clone(&rc),
        registry,
        doc_id: id.to_owned(),
    });
    let results = match which {
        Which::Event(event) => {
            set.run_event_bridged(&mut doc, event, allowed, limits, bridge.as_ref())
        }
        Which::All | Which::One(_) if !allowed => vec![],
        Which::All => {
            let mut out = Vec::new();
            for rule in set.rules.clone().iter().filter(|r| r.enabled) {
                out.push(run_rule_bridged(
                    rule,
                    &mut doc,
                    limits,
                    forms.clone(),
                    bridge.as_ref(),
                ));
            }
            out
        }
        Which::One(rule_id) => match set.get(rule_id).cloned() {
            Some(rule) => vec![run_rule_bridged(
                &rule,
                &mut doc,
                limits,
                forms.clone(),
                bridge.as_ref(),
            )],
            None => vec![],
        },
    };
    drop(bridge);
    *session = Rc::try_unwrap(rc)
        .map(RefCell::into_inner)
        .unwrap_or_else(|_| Session::new());
    session.set_quiet(false);
    state(session).busy = false;
    state(session).seen.insert(id.to_owned(), set.seen);
    if let Ok(e) = session.document_mut(Some(id)) {
        e.model = doc.model;
    }
    results
}

/// Note where the watched parameters stand, if nobody has yet, so that the first change after
/// this is a change and not the first look.
fn ensure_baseline(session: &mut Session, id: &str) {
    if state(session).seen.contains_key(id) {
        return;
    }
    let Ok((_, e)) = session.entry(Some(id)) else {
        return;
    };
    if !RuleSet::from_model(&e.doc.model)
        .rules
        .iter()
        .any(|r| !r.watch.is_empty())
    {
        return;
    }
    let now: IndexMap<String, f64> = e
        .doc
        .parameters()
        .iter()
        .map(|p| (p.name.clone(), p.value))
        .collect();
    state(session).seen.insert(id.to_owned(), now);
}

/// Whether the document has rules that would run (as against none, or only old ones).
fn has_rules(session: &Session, id: &str) -> (usize, usize) {
    let Ok((_, e)) = session.entry(Some(id)) else {
        return (0, 0);
    };
    let set = RuleSet::from_model(&e.doc.model);
    (
        set.rules
            .iter()
            .filter(|r| r.enabled && r.runnable())
            .count(),
        set.rules.iter().filter(|r| !r.runnable()).count(),
    )
}

fn event_notes(session: &mut Session, id: &str, event: Event) -> Vec<String> {
    let (runnable, old) = has_rules(session, id);
    let mut out = Vec::new();
    if event == Event::Open {
        if old > 0 {
            out.push(format!(
                "{id} has {old} rule(s) written in Python; they are kept and do not run (script.legacy lists them)."
            ));
        }
        if runnable > 0 && !trusted(session, id) {
            out.push(format!(
                "{id} has rules, which do not run until the document is allowed (script.allow, or start the server with --allow-scripts)."
            ));
        }
    }
    if runnable == 0 {
        return out;
    }
    let results = run_rules(
        session,
        id,
        Which::Event(event),
        &FormMode::Automatic,
        rule_limits(),
    );
    out.extend(notes(&results));
    out
}

/// What the hooks and the code host share: a copy of who may run what, and a number that changes
/// when it does, so that what was built under the old answer is built again.
pub struct HostShared {
    trust: RefCell<Trust>,
    fingerprint: Cell<u64>,
    epoch: Cell<u64>,
}

impl HostShared {
    fn new() -> HostShared {
        HostShared {
            trust: RefCell::new(Trust::default()),
            fingerprint: Cell::new(0),
            epoch: Cell::new(1),
        }
    }

    /// Take over what the session says about trust.
    fn sync(&self, session: &mut Session) {
        let t = state(session).trust.clone();
        let fp = t.fingerprint();
        if fp != self.fingerprint.get() {
            self.fingerprint.set(fp);
            self.epoch.set(self.epoch.get() + 1);
        }
        *self.trust.borrow_mut() = t;
    }
}

thread_local! {
    static CODE_LIMITS: Cell<Option<Limits>> = const { Cell::new(None) };
    static RULE_LIMITS: Cell<Option<Limits>> = const { Cell::new(None) };
}

/// The limits a rule runs under on this thread: the usual, or what the server was told.
pub fn rule_limits() -> Limits {
    RULE_LIMITS.with(Cell::get).unwrap_or_else(Limits::rule)
}

/// The limits a code feature runs under on this thread.
pub fn code_limits() -> Limits {
    CODE_LIMITS
        .with(Cell::get)
        .unwrap_or_else(Limits::code_feature)
}

/// Change the limits of this thread's session (from the server's flags): how many operations a
/// script may take and how many seconds it may run, for rules and for code features. What is
/// left out stays what it was.
pub fn configure_limits(
    rule_operations: Option<u64>,
    rule_seconds: Option<u64>,
    code_operations: Option<u64>,
    code_seconds: Option<u64>,
) {
    let mut rule = rule_limits();
    if let Some(n) = rule_operations {
        rule.operations = n;
    }
    if let Some(s) = rule_seconds {
        rule.wall_time = std::time::Duration::from_secs(s);
    }
    RULE_LIMITS.with(|l| l.set(Some(rule)));
    let mut code = code_limits();
    if let Some(n) = code_operations {
        code.operations = n;
    }
    if let Some(s) = code_seconds {
        code.wall_time = std::time::Duration::from_secs(s);
    }
    CODE_LIMITS.with(|l| l.set(Some(code)));
}

/// Run the code features on this thread under other limits than the usual (for a test that must
/// not wait for a script that never ends to use all of what it is given).
pub fn set_code_limits(limits: Option<Limits>) {
    CODE_LIMITS.with(|l| l.set(limits));
}

/// Runs the code features of parts, for the part model, in Rhai.
pub struct ScriptCodeHost(Rc<HostShared>);

impl CodeHost for ScriptCodeHost {
    fn allows(&self, who: &CodeWho) -> bool {
        self.0.trust.borrow().allows(
            who.doc.as_deref().unwrap_or(""),
            who.path.as_deref(),
            who.from_disk,
        )
    }

    fn run(
        &self,
        _name: &str,
        source: &str,
        scope: &HashMap<String, f64>,
    ) -> Result<CodeOutput, String> {
        let params = ReadParams::new(scope.iter().map(|(k, v)| (k.clone(), *v)));
        let limits = code_limits();
        let built = RhaiHost::new(limits)
            .build_solid_with(source, &[], Some(&params))
            .map_err(|e| e.to_string())?;
        Ok(CodeOutput {
            shape: built.solid.and_then(|s| s.shape),
            log: built.log,
        })
    }

    fn epoch(&self) -> u64 {
        self.0.epoch.get()
    }
}

/// Runs the rules a document asked to have run when it is opened, changed or saved.
pub struct ScriptHooks(Rc<HostShared>);

impl CommandHooks for ScriptHooks {
    fn before(&self, session: &mut Session, name: &str, args: &Value) -> Vec<String> {
        self.0.sync(session);
        if state(session).busy {
            return vec![];
        }
        for id in session.ids() {
            ensure_baseline(session, &id);
        }
        if name == sf_core::batch::NAME {
            let st = state(session);
            st.seen_before_batch = Some(st.seen.clone());
        }
        if name != "document.save" {
            return vec![];
        }
        let id = args["doc"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| session.active().map(str::to_owned));
        match id {
            Some(id) => event_notes(session, &id, Event::BeforeSave),
            None => vec![],
        }
    }

    fn after(
        &self,
        session: &mut Session,
        name: &str,
        _args: &Value,
        output: &Output,
        changed: &[String],
    ) -> Vec<String> {
        self.0.sync(session);
        if state(session).busy || ["rule.", "script."].iter().any(|p| name.starts_with(p)) {
            return vec![];
        }
        if name == "document.open" || name == "example.open" {
            return match output.value["doc"].as_str() {
                Some(id) => {
                    ensure_baseline(session, id);
                    event_notes(session, id, Event::Open)
                }
                None => vec![],
            };
        }
        // the steps of a batch have set the rules off already, each its own
        if name == sf_core::batch::NAME {
            state(session).seen_before_batch = None;
            return vec![];
        }
        let mut out = Vec::new();
        for id in changed {
            out.extend(event_notes(session, id, Event::Rebuild));
        }
        out
    }

    fn taken_back(&self, session: &mut Session, name: &str) {
        if name == sf_core::batch::NAME
            && let Some(seen) = state(session).seen_before_batch.take()
        {
            // the parameters are what they were, so that is what the watching rules have seen
            state(session).seen = seen;
        }
    }
}

/// Have the registry run rules when documents are opened, changed and saved.
pub fn register_hooks(registry: &mut CommandRegistry) {
    let shared = Rc::new(HostShared::new());
    registry.add_hooks(Rc::new(ScriptHooks(Rc::clone(&shared))));
    sf_part::set_code_host(Some(Rc::new(ScriptCodeHost(shared))));
}
