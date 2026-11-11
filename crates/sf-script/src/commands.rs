//! The commands for rules and scripts: write them, look at them, run them, ask what the
//! language is, and read the old program's scripts that are kept and not run.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::engine::{RhaiHost, ScriptHost};
use crate::env::FormMode;
use crate::help::{HELP, PORTING};
use crate::rule::{Rule, RuleSet};
use crate::session::{Which, code_limits, rule_limits, run_rules, state, trusted};

const MODULE: &str = "rule";
const SCRIPT: &str = "script";

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

/// A rule, by its number or its name.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
enum RuleRef {
    Id(i64),
    Name(String),
}

fn doc_id(s: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    Ok(s.entry(doc)?.0.to_owned())
}

fn rules_of(s: &Session, id: &str) -> Result<RuleSet, CommandError> {
    Ok(RuleSet::from_model(&s.entry(Some(id))?.1.doc.model))
}

fn store(s: &mut Session, id: &str, set: &RuleSet) -> Result<(), CommandError> {
    set.write_into(&mut s.document_mut(Some(id))?.model);
    Ok(())
}

fn find(set: &RuleSet, which: &RuleRef) -> Result<i64, CommandError> {
    let found = match which {
        RuleRef::Id(i) => set.get(*i),
        RuleRef::Name(n) => set.find(n),
    };
    found.map(|r| r.id).ok_or_else(|| {
        let names: Vec<String> = set
            .rules
            .iter()
            .map(|r| format!("{} ({})", r.id, r.name))
            .collect();
        CommandError::new("unknown_rule", "There is no such rule.").with_hint(format!(
            "The rules are: {}.",
            if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            }
        ))
    })
}

fn rule_json(r: &Rule) -> Value {
    let mut v = json!({
        "id": r.id, "name": r.name, "source": r.source, "enabled": r.enabled,
        "on_rebuild": r.on_rebuild, "on_open": r.on_open, "before_save": r.before_save,
        "watch": r.watch, "button": r.button,
        "language": if r.language.is_empty() { "python" } else { r.language.as_str() },
        "runs": r.runnable(), "triggers": r.triggers(),
    });
    if !r.runnable() {
        v["note"] = json!(
            "Written in Python, which Norse ParaCAD does not run. Write it again in Rhai with rule.set."
        );
    }
    v
}

fn listing(set: &RuleSet) -> Value {
    Value::Array(set.rules.iter().map(rule_json).collect())
}

fn check(source: &str) -> Result<(), CommandError> {
    RhaiHost::new(rule_limits()).check(source).map_err(|e| {
        CommandError::new("script_error", e.to_string())
            .with_details(json!({"line": e.line, "message": e.message}))
            .with_hint("Fix the script and try again; script.help describes the language.")
    })
}

// ------------------------------------------------------------------ writing rules

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddInput {
    doc: Option<String>,
    /// A name for the rule. `Rule0`, `Rule1` .. when left out.
    name: Option<String>,
    /// The script, in Rhai. `script.help` describes what it can reach.
    source: String,
    /// Run when the document is opened (once it is allowed to run).
    #[serde(default)]
    on_open: bool,
    /// Run after every change of the document.
    #[serde(default)]
    on_rebuild: bool,
    /// Run just before the document is saved.
    #[serde(default)]
    before_save: bool,
    /// Run when one of these parameters changes.
    #[serde(default)]
    watch: Vec<String>,
    /// Shown as a button where there is a screen.
    #[serde(default)]
    button: bool,
}

fn add(s: &mut Session, i: AddInput) -> CommandResult {
    let id = doc_id(s, i.doc.as_deref())?;
    check(&i.source)?;
    let mut set = rules_of(s, &id)?;
    if let Some(n) = &i.name
        && set.rules.iter().any(|r| &r.name == n)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("A rule is already called `{n}`."),
        ));
    }
    let rule = set.add(i.name.as_deref().unwrap_or(""), &i.source);
    (
        rule.on_open,
        rule.on_rebuild,
        rule.before_save,
        rule.watch,
        rule.button,
    ) = (i.on_open, i.on_rebuild, i.before_save, i.watch, i.button);
    let made = rule_json(rule);
    store(s, &id, &set)?;
    Ok(Output::new(
        json!({"doc": id, "rule": made, "rules": listing(&set)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    doc: Option<String>,
    /// The rule, by number or name.
    rule: RuleRef,
    name: Option<String>,
    /// A new script. Writing one in Rhai over a rule from the old program makes it a Rhai rule.
    source: Option<String>,
    enabled: Option<bool>,
    on_open: Option<bool>,
    on_rebuild: Option<bool>,
    before_save: Option<bool>,
    watch: Option<Vec<String>>,
    button: Option<bool>,
}

fn set_rule(s: &mut Session, i: SetInput) -> CommandResult {
    let id = doc_id(s, i.doc.as_deref())?;
    let mut set = rules_of(s, &id)?;
    let rid = find(&set, &i.rule)?;
    if let Some(src) = &i.source {
        check(src)?;
    }
    if let Some(n) = &i.name
        && set.rules.iter().any(|r| &r.name == n && r.id != rid)
    {
        return Err(CommandError::new(
            "name_taken",
            format!("A rule is already called `{n}`."),
        ));
    }
    let rule = set.get_mut(rid).expect("found above");
    if let Some(n) = i.name {
        rule.name = n;
    }
    if let Some(src) = i.source {
        rule.source = src;
        rule.language = crate::rule::LANGUAGE.to_owned();
    }
    macro_rules! put {
        ($field:ident) => {
            if let Some(v) = i.$field {
                rule.$field = v;
            }
        };
    }
    put!(enabled);
    put!(on_open);
    put!(on_rebuild);
    put!(before_save);
    put!(watch);
    put!(button);
    let made = rule_json(rule);
    store(s, &id, &set)?;
    Ok(Output::new(
        json!({"doc": id, "rule": made, "rules": listing(&set)}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemoveInput {
    doc: Option<String>,
    rule: RuleRef,
}

fn remove(s: &mut Session, i: RemoveInput) -> CommandResult {
    let id = doc_id(s, i.doc.as_deref())?;
    let mut set = rules_of(s, &id)?;
    let rid = find(&set, &i.rule)?;
    set.remove(rid);
    store(s, &id, &set)?;
    Ok(Output::new(
        json!({"doc": id, "removed": rid, "rules": listing(&set)}),
    ))
}

fn list(s: &mut Session, i: DocInput) -> CommandResult {
    let id = doc_id(s, i.doc.as_deref())?;
    let set = rules_of(s, &id)?;
    let allowed = trusted(s, &id);
    Ok(Output::new(
        json!({"doc": id, "rules": listing(&set), "may_run": allowed}),
    ))
}

// ------------------------------------------------------------------ running them

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RunInput {
    doc: Option<String>,
    /// One rule, by number or name (it runs even if it is switched off). Every enabled rule when left out.
    rule: Option<RuleRef>,
    /// Answers for the forms the rules ask, by parameter (or `material`): `{"width": 120}`.
    /// Without them a form is not answered, and the result lists what it asked.
    answers: Option<serde_json::Map<String, Value>>,
}

fn not_allowed(id: &str) -> CommandError {
    CommandError::new(
        "scripts_not_allowed",
        format!("{id} came from a file, and its scripts do not run until it is allowed."),
    )
    .with_hint("Only the person using the program can allow it (script.allow), or the server can be started with --allow-scripts.")
}

fn run(s: &mut Session, i: RunInput) -> CommandResult {
    let id = doc_id(s, i.doc.as_deref())?;
    let set = rules_of(s, &id)?;
    if set.is_empty() {
        return Err(CommandError::new("no_rules", format!("{id} has no rules."))
            .with_hint("Write one with rule.add."));
    }
    let which = match &i.rule {
        Some(r) => Which::One(find(&set, r)?),
        None => Which::All,
    };
    if !trusted(s, &id) {
        return Err(not_allowed(&id));
    }
    let forms = match i.answers {
        Some(a) => FormMode::Answers(a),
        None => FormMode::Headless,
    };
    let results = run_rules(s, &id, which, &forms, rule_limits());
    let mut out = Output::new(json!({
        "doc": id,
        "results": results.iter().map(crate::rule::RuleResult::to_json).collect::<Vec<_>>(),
    }));
    if results.iter().any(|r| !r.ok) {
        out = out.with_warning("A rule failed. What it had changed before it stopped stays; session.undo takes the whole run back.");
    }
    if results.is_empty() {
        out = out.with_warning("No rule ran: none is enabled.");
    }
    Ok(out)
}

// ------------------------------------------------------------------ trust, language, legacy

/// The code features of a part: id, name, language, source.
fn code_features(s: &Session, id: &str) -> Vec<Value> {
    let Ok((_, e)) = s.entry(Some(id)) else {
        return vec![];
    };
    e.doc.features_json()
        .iter()
        .filter(|f| f["type"] == "code")
        .map(|f| json!({"id": f["id"], "name": f["name"], "source": f["source"], "operation": f["operation"],
                        "suppressed": f["suppressed"],
                        "language": if f["language"] == "rhai" { "rhai" } else { "python" }}))
        .collect()
}

fn status(s: &mut Session, i: DocInput) -> CommandResult {
    let ids = match i.doc.as_deref() {
        Some(d) => vec![doc_id(s, Some(d))?],
        None => s.ids(),
    };
    let mut docs = Vec::new();
    for id in ids {
        let set = rules_of(s, &id)?;
        let from_disk = s.arrived_from_disk(&id);
        let allowed = trusted(s, &id);
        docs.push(json!({
            "doc": id, "from_file": from_disk, "may_run": allowed,
            "rules": set.rules.iter().filter(|r| r.runnable()).count(),
            "python_rules": set.rules.iter().filter(|r| !r.runnable()).count(),
            "code_features": code_features(s, &id).len(),
            "python_code_features": code_features(s, &id).iter().filter(|f| f["language"] != "rhai").count(),
        }));
    }
    let st = state(s);
    Ok(Output::new(json!({
        "documents": docs,
        "allow_all": st.trust.allow_all,
        "trusted_folders": st.trust.folders().iter().map(|f| f.display().to_string()).collect::<Vec<_>>(),
        "limits": {"rules": {"operations": rule_limits().operations, "seconds": rule_limits().wall_time.as_secs(), "call_depth": rule_limits().call_depth},
                   "code_features": {"operations": code_limits().operations, "seconds": code_limits().wall_time.as_secs()}},
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AllowInput {
    doc: Option<String>,
    /// Trust everything in the document's folder from now on, not only this document.
    #[serde(default)]
    folder: bool,
}

/// The files an assembly places, and those the assemblies among them place.
fn component_files(
    model: &serde_json::Map<String, Value>,
    base: &std::path::Path,
    depth: usize,
    out: &mut Vec<std::path::PathBuf>,
) {
    if depth > 8 {
        return;
    }
    for c in sf_assembly::Assembly::from_model(model).components() {
        let Some(file) = c.resolve(base) else {
            continue;
        };
        if out.contains(&file) {
            continue;
        }
        out.push(file.clone());
        if file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("adat") || e.eq_ignore_ascii_case("sforge"))
            && let Ok(doc) = sf_assembly::read_document(&file)
            && doc.kind == sf_core::model::DocKind::Assembly
        {
            component_files(&doc.model, file.parent().unwrap_or(base), depth + 1, out);
        }
    }
}

fn allow(s: &mut Session, i: AllowInput) -> CommandResult {
    let id = doc_id(s, i.doc.as_deref())?;
    if !state(s).can_allow {
        return Err(CommandError::new(
            "needs_the_user",
            "Only the person using the program can allow the scripts of a document from a file.",
        )
        .with_hint("Ask them to start the server with --allow-scripts, or to allow the document in the program."));
    }
    let (path, kind, model) = {
        let e = s.entry(Some(&id))?.1;
        (e.path.clone(), e.doc.kind, e.doc.model.clone())
    };
    let st = state(s);
    st.trust.allow_document(&id);
    if let Some(p) = &path {
        st.trust.allow_path(p);
    }
    // an assembly that is allowed allows the parts it places, and what they place
    if kind == sf_core::model::DocKind::Assembly {
        let base = path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(std::path::Path::to_path_buf)
            .or_else(|| s.project_dir.clone())
            .unwrap_or_default();
        let mut files = Vec::new();
        component_files(&model, &base, 0, &mut files);
        let st = state(s);
        for f in files {
            st.trust.allow_path(&f);
        }
    }
    let st = state(s);
    if i.folder {
        let dir = path
            .as_deref()
            .and_then(std::path::Path::parent)
            .ok_or_else(|| invalid("The document has no folder: save it first."))?;
        st.trust
            .allow_folder(dir)
            .map_err(|e| CommandError::new("file_error", e))?;
    }
    // what was built while the answer was no is built again
    for other in s.ids() {
        s.refresh(&other);
    }
    Ok(Output::new(
        json!({"doc": id, "may_run": true, "folder": i.folder}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CheckInput {
    /// The script to look at.
    source: String,
}

fn check_command(_: &mut Session, i: CheckInput) -> CommandResult {
    match RhaiHost::new(rule_limits()).check(&i.source) {
        Ok(()) => Ok(Output::new(json!({"ok": true}))),
        Err(e) => Ok(Output::new(
            json!({"ok": false, "line": e.line, "message": e.message}),
        )),
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HelpInput {
    /// `language` (the default): the language and what a script can reach. `porting`: how to
    /// write a rule or code feature from the old program (Python) again in Rhai.
    topic: Option<String>,
}

fn help(_: &mut Session, i: HelpInput) -> CommandResult {
    match i.topic.as_deref() {
        None | Some("language") => Ok(Output::new(json!({"topic": "language", "text": HELP}))),
        Some("porting") => Ok(Output::new(json!({"topic": "porting", "text": PORTING}))),
        Some(other) => Err(invalid(format!("There is no help on `{other}`."))
            .with_hint("The topics are `language` and `porting`.")),
    }
}

fn legacy(s: &mut Session, i: DocInput) -> CommandResult {
    let id = doc_id(s, i.doc.as_deref())?;
    let set = rules_of(s, &id)?;
    let old: Vec<Value> = set
        .rules
        .iter()
        .filter(|r| !r.runnable())
        .map(rule_json)
        .collect();
    let old_code: Vec<Value> = code_features(s, &id)
        .into_iter()
        .filter(|f| f["language"] == "python")
        .collect();
    Ok(Output::new(json!({
        "doc": id,
        "python_rules": old,
        "python_code_features": old_code,
        "how": "Write each again in Rhai (script.help describes the language, and script.help with topic `porting` says what Python becomes). A rule goes back in its place with rule.set (the rule's number and the new source; it keeps its triggers), a code feature with feature.update (the feature and the new source).",
    })))
}

pub fn register(r: &mut CommandRegistry) {
    crate::session::register_hooks(r);
    r.add(MODULE, "rule.list", CommandKind::Read,
        "List the rules of a document with what sets each off, whether it runs (rules written in Python do not), and whether the document may run them.",
        list);
    r.add(MODULE, "rule.add", CommandKind::Write,
        "Write a rule in Rhai on a document. It runs only when asked (rule.run) unless `on_open`, `on_rebuild`, `before_save` or `watch` say when. The script is checked for syntax first. script.help describes the language.",
        add);
    r.add(MODULE, "rule.set", CommandKind::Write,
        "Change a rule: its script, name, switches and triggers. A script written here over one from the old program makes it a Rhai rule.",
        set_rule);
    r.add(
        MODULE,
        "rule.remove",
        CommandKind::Write,
        "Take a rule away from a document, by number or name.",
        remove,
    );
    r.mark_destructive("rule.remove");
    r.add(MODULE, "rule.run", CommandKind::Write,
        "Run one rule, or every enabled rule, on a document: what they change, log and ask comes back. Forms are answered with `answers`. A rule that fails keeps what it had done (session.undo takes it back). Refused for a document from a file until it is allowed.",
        run);
    r.add(SCRIPT, "script.status", CommandKind::Read,
        "Say which documents may run their scripts and why, how many rules each has, which folders are trusted, and the limits a script runs under.",
        status);
    r.add(SCRIPT, "script.allow", CommandKind::Session,
        "Allow the scripts of a document that came from a file (for this session, or for its whole folder). Only the person using the program can do this; an agent is told to ask them.",
        allow);
    r.add(SCRIPT, "script.check", CommandKind::Read,
        "Check that a script is written correctly, without running it: gives the line and what is wrong.",
        check_command);
    r.add(SCRIPT, "script.help", CommandKind::Read,
        "The language of rules and code features and what a script can reach, with examples (`topic: language`, the default), or how to write a rule or code feature from the old program (Python) again in Rhai (`topic: porting`).",
        help);
    r.add(SCRIPT, "script.legacy", CommandKind::Read,
        "List the rules of a document that were written in Python by the old program, with their source, so they can be written again in Rhai.",
        legacy);
}
