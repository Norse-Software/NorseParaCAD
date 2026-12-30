//! A batch: a list of commands that all work, or none of them happened.
//!
//! `commands.batch` runs its steps in order as one undo step with a name. When a step fails, or a
//! feature it adds does not build, everything the steps before it did is taken back: the
//! documents are as they were, a document that had nothing unsaved still has nothing unsaved,
//! and the undo and redo lists have not moved. A step may use what an earlier step answered:
//! `{"$from": 0, "path": "feature"}` stands for the field `feature` of step 0's result.
//!
//! What a batch cannot take back, it does not run: writing files, opening, closing and saving
//! documents, undo and redo, and everything else that works on the session and not on a document.
//! That is checked for the whole list before the first step runs, and again for every command
//! that runs while the batch does ([`refusal`], asked by [`CommandRegistry::run`]), so a command
//! that calls others, or a rule a step sets off, cannot do it either.
//!
//! A front end that asks a person before a command runs must ask about the steps and not about
//! the batch: [`parse`] gives them exactly as they will run (the steps of [`Batch::to_args`]).

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};

use crate::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use crate::session::Session;

/// The command.
pub const NAME: &str = "commands.batch";

/// How many steps a batch may have.
pub const MAX_STEPS: usize = 100;

/// The field that makes an object a reference to an earlier step's result.
const FROM: &str = "$from";

/// One command of a batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchStep {
    /// The command, such as `feature.add_extrude`.
    pub command: String,
    /// Its input. Anywhere in it, `{"$from": 0, "path": "bodies.0.name"}` is replaced by that
    /// field of the result of step 0 (the first); without `path`, by the whole result.
    #[serde(default, deserialize_with = "or_its_text")]
    pub args: Map<String, Value>,
}

// (`parse` reads and checks it; what is said here with `///` is in the schema a caller sees)
/// A list of commands that all work or none of them happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    /// What the undo step is called, for example `Make the bracket`.
    pub label: String,
    /// The commands, run in order: 1 to 100.
    #[serde(deserialize_with = "or_its_text")]
    #[schemars(length(min = 1, max = 100))]
    pub steps: Vec<BatchStep>,
    /// Keep a feature that was added but does not build, instead of taking the batch back.
    #[serde(default)]
    pub allow_unbuilt: bool,
}

/// Some clients send a list or an object as its JSON text, and nothing as `null`.
fn or_its_text<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    use serde::de::Error;
    match Value::deserialize(d)? {
        Value::Null => Ok(T::default()),
        Value::String(text) => serde_json::from_str(&text).map_err(D::Error::custom),
        v => serde_json::from_value(v).map_err(D::Error::custom),
    }
}

/// What has to be known about a command to say whether a batch may run it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepKind {
    /// It works on the session or on files and is not an undo step.
    pub session: bool,
    pub writes_files: bool,
}

/// Why a batch may not run a command, if it may not.
pub fn refusal(name: &str, kind: StepKind) -> Option<&'static str> {
    if name == NAME {
        Some("a batch cannot hold another batch")
    } else if kind.writes_files {
        Some("it can write files, and a batch could not take that back")
    } else if kind.session {
        Some(
            "it works on the session (opening, saving and closing, undo, groups, what is shown) and not on a document, and a batch could not take that back",
        )
    } else {
        None
    }
}

fn step_error(code: &str, at: usize, command: &str, why: &str) -> CommandError {
    CommandError::new(
        code,
        format!("Step {at} (`{command}`) {why}. Nothing was run."),
    )
    .with_details(json!({"step": at, "command": command}))
}

/// Read a batch and check everything that can be known before it runs, except what the commands
/// are ([`Batch::check`]). Command names may be written as tool names (`feature_add_extrude`).
pub fn parse(args: &Value) -> Result<Batch, CommandError> {
    let batch: Batch = serde_json::from_value(args.clone()).map_err(|e| {
        CommandError::new("invalid_input", e.to_string())
            .with_hint(format!("See input_schema of `{NAME}` in commands.list."))
    })?;
    batch.tidy()
}

impl Batch {
    fn tidy(mut self) -> Result<Batch, CommandError> {
        self.label = self.label.trim().to_owned();
        if self.label.is_empty() {
            return Err(CommandError::new("invalid_input", "`label` is empty.")
                .with_hint("Say in a few words what the steps make: it names the undo step."));
        }
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(CommandError::new(
                "invalid_input",
                format!(
                    "`steps` has {} commands; a batch takes 1 to {MAX_STEPS}.",
                    self.steps.len()
                ),
            ));
        }
        for (at, step) in self.steps.iter_mut().enumerate() {
            let name = step.command.trim();
            step.command = if name.contains('.') {
                name.to_owned()
            } else {
                name.replacen('_', ".", 1)
            };
            let bad = |why: &str| {
                step_error("bad_reference", at, &step.command, why).with_hint(format!(
                    "A reference is {{\"{FROM}\": 0, \"path\": \"feature\"}}: an earlier step's number, counting from 0, and a field of its result."
                ))
            };
            // Who may change a document is decided for each document before anything runs, so
            // which document a step is about cannot be left open.
            if step.args.contains_key(FROM) {
                return Err(bad(
                    "takes its whole input from a reference: give each field",
                ));
            }
            if step.args.get("doc").is_some_and(has_reference) {
                return Err(bad("takes `doc` from a reference: write the document's id"));
            }
            for v in step.args.values() {
                check_references(v, at).map_err(|why| bad(&why))?;
            }
        }
        Ok(self)
    }

    /// The batch as the command's input: what [`parse`] made of what was given.
    pub fn to_args(&self) -> Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// Check that every command is there (`find` knows them) and may be in a batch.
    pub fn check(&self, find: impl Fn(&str) -> Option<StepKind>) -> Result<(), CommandError> {
        for (at, step) in self.steps.iter().enumerate() {
            let name = &step.command;
            let Some(kind) = find(name) else {
                return Err(
                    step_error("unknown_command", at, name, "is not a command here")
                        .with_hint("Find commands with commands.search or commands.list."),
                );
            };
            if let Some(why) = refusal(name, kind) {
                return Err(
                    step_error("not_in_batch", at, name, &format!("is refused: {why}"))
                        .with_hint("Run it by itself, before or after the batch."),
                );
            }
        }
        Ok(())
    }
}

// -- references ----------------------------------------------------------------------------

fn has_reference(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.contains_key(FROM) || o.values().any(has_reference),
        Value::Array(a) => a.iter().any(has_reference),
        _ => false,
    }
}

fn check_references(v: &Value, at: usize) -> Result<(), String> {
    match v {
        Value::Object(o) if o.contains_key(FROM) => {
            if let Some(k) = o.keys().find(|k| *k != FROM && *k != "path") {
                return Err(format!("has a reference with the unknown field `{k}`"));
            }
            if o.get("path").is_some_and(|p| !p.is_string()) {
                return Err("has a reference whose `path` is not a text".to_owned());
            }
            match o[FROM].as_u64() {
                Some(n) if (n as usize) < at => Ok(()),
                _ => Err(format!(
                    "refers to step {}, which is not a step before it",
                    o[FROM]
                )),
            }
        }
        Value::Object(o) => o.values().try_for_each(|v| check_references(v, at)),
        Value::Array(a) => a.iter().try_for_each(|v| check_references(v, at)),
        _ => Ok(()),
    }
}

/// The value with every reference replaced by what it stands for.
fn resolved(v: &Value, results: &[Value]) -> Result<Value, CommandError> {
    Ok(match v {
        Value::Object(o) => {
            if let Some(from) = o.get(FROM) {
                let step = from.as_u64().unwrap_or(u64::MAX) as usize;
                let path = o.get("path").and_then(Value::as_str).unwrap_or("");
                return pick(results.get(step).unwrap_or(&Value::Null), step, path);
            }
            let mut out = Map::new();
            for (k, v) in o {
                out.insert(k.clone(), resolved(v, results)?);
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|v| resolved(v, results))
                .collect::<Result<_, _>>()?,
        ),
        other => other.clone(),
    })
}

/// The field `path` (`bodies.0.name`) of the result of `step`.
fn pick(result: &Value, step: usize, path: &str) -> Result<Value, CommandError> {
    let mut at = result;
    for part in path.split('.').filter(|p| !p.is_empty()) {
        let next = match at {
            Value::Object(o) => o.get(part),
            Value::Array(a) => part.parse::<usize>().ok().and_then(|i| a.get(i)),
            _ => None,
        };
        at = next.ok_or_else(|| {
            let there = match at {
                Value::Object(o) => {
                    let keys: Vec<&str> = o.keys().map(String::as_str).collect();
                    format!("There is: {}.", keys.join(", "))
                }
                Value::Array(a) => format!("There is a list of {}.", a.len()),
                _ => "There is a single value.".to_owned(),
            };
            CommandError::new(
                "bad_reference",
                format!("The result of step {step} has no `{path}` (`{part}` is not there)."),
            )
            .with_hint(there)
        })?;
    }
    Ok(at.clone())
}

// -- running -------------------------------------------------------------------------------

/// What a step's result says about a feature it added that does not build.
fn unbuilt(result: &Value) -> Option<String> {
    let said = |v: &Value| {
        (v["built"] == json!(false)).then(|| {
            let why = v["error"].as_str().unwrap_or("no reason was given");
            match v["name"].as_str() {
                // (the reason often begins with the name)
                Some(n) if !why.starts_with(n) => format!("{n} does not build: {why}"),
                _ => format!("The feature does not build: {why}"),
            }
        })
    };
    // a template adds several features and lists them
    said(result).or_else(|| result["features"].as_array()?.iter().find_map(said))
}

fn run(s: &mut Session, batch: Batch) -> CommandResult {
    let batch = batch.tidy()?;
    let registry = s.registry().ok_or_else(|| {
        CommandError::new("no_registry", "A batch needs the program's command list.")
    })?;
    let kind_of = |name: &str| registry.spec(name).map(|c| c.step_kind());
    batch.check(kind_of)?;
    let of = batch.steps.len();
    let job = crate::progress::start(s, NAME);
    let mut warnings: Vec<String> = Vec::new();
    let steps = s.all_or_nothing(|s| {
        let mut results: Vec<Value> = Vec::new();
        for (at, step) in batch.steps.iter().enumerate() {
            job.check()?;
            job.report(
                &format!("{} ({} of {of})", step.command, at + 1),
                None,
                at as f64 / of as f64,
            );
            let ran = resolved(&Value::Object(step.args.clone()), &results)
                .and_then(|args| registry.run(s, &step.command, args))
                .and_then(|out| {
                    let writes = registry
                        .spec(&step.command)
                        .is_none_or(|c| c.kind != CommandKind::Read);
                    match unbuilt(&out.value) {
                        Some(why) if writes && !batch.allow_unbuilt => {
                            Err(CommandError::new("not_built", why)
                                .with_hint("Change the step, or give `allow_unbuilt: true` to keep a feature that does not build.")
                                .with_details(out.value))
                        }
                        _ => Ok(out),
                    }
                });
            match ran {
                Ok(out) => {
                    warnings.extend(out.warnings.iter().map(|w| format!("step {at}: {w}")));
                    results.push(out.value);
                }
                Err(e) if e.code == crate::progress::CANCELLED => return Err(e),
                Err(e) => return Err(failed(&batch, at, &e, &results, &warnings)),
            }
        }
        Ok(results)
    })?;
    s.name_step(&batch.label);
    let mut out = Output::new(json!({"label": batch.label, "steps": rows(&batch, &steps)}));
    out.warnings = warnings;
    Ok(out)
}

fn rows(batch: &Batch, results: &[Value]) -> Vec<Value> {
    results
        .iter()
        .zip(&batch.steps)
        .enumerate()
        .map(|(at, (r, step))| json!({"step": at, "command": step.command, "result": r}))
        .collect()
}

fn failed(
    batch: &Batch,
    at: usize,
    e: &CommandError,
    results: &[Value],
    warnings: &[String],
) -> CommandError {
    let command = &batch.steps[at].command;
    let of = batch.steps.len();
    CommandError::new(
        "batch_failed",
        format!(
            "Step {at} (`{command}`, counting {of} steps from 0) failed: {} Everything was taken back: the documents are as they were.",
            e.message
        ),
    )
    .with_hint(
        e.hint
            .clone()
            .unwrap_or_else(|| "Change that step and send the whole batch again.".to_owned()),
    )
    .with_details(json!({
        "step": at, "of": of, "command": command, "error": e.to_json(),
        // what the steps before it answered, though it is taken back
        "steps": rows(batch, results), "warnings": warnings,
    }))
}

/// Add the command.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        "core",
        NAME,
        CommandKind::Write,
        "Run a list of commands as one undo step that happens as a whole or not at all: if a step fails, or a feature it adds does not build (unless `allow_unbuilt`), every document is put back as it was and the error says which step (`step`, counting from 0) and why. A step can use an earlier step's result: `{\"$from\": 0, \"path\": \"feature\"}`. The answer lists each step's result. Commands that write files, open, save or close documents, undo, or work on the session are refused, and so is a batch in a batch; make the document first. Who may change the document is decided for every step before the first one runs. Example: {\"label\": \"Longer block\", \"steps\": [{\"command\": \"feature.add_primitive\", \"args\": {\"kind\": \"box\", \"a\": 20, \"b\": 10, \"c\": 5}}, {\"command\": \"feature.update\", \"args\": {\"feature\": {\"$from\": 0, \"path\": \"feature\"}, \"set\": {\"a\": 30}}}]}.",
        run,
    );
    // It can hold a command that takes something away. A front end that asks by the steps does
    // not need this; one that does not, and a script (which may not remove anything), do.
    r.mark_destructive(NAME);
}
