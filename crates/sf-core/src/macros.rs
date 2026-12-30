//! Macros: record what is done with the commands, play it back.
//!
//! The recorder listens to the same command bus the window and the agents use, so a macro is
//! exactly the list of commands that ran: name and arguments. Commands that only look (anything
//! of kind `read`, the `view` module), the file and session commands and the macro commands
//! themselves are not recorded. A macro is a JSON file (`<name>.sfmacro`) in the project's
//! `macros` folder, or in the settings folder when there is no project. Some arguments can be
//! marked as variables: playing then asks for a value for each (or takes the default).
//!
//! Playing runs every step through the bus as one undo step. It stops at the first step that
//! fails and says which step it was; the steps before it stay done, in that same undo step.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::command::{CommandError, CommandKind, CommandRegistry, NoInput, Output};
use crate::model::now_iso;
use crate::session::Session;

const MODULE: &str = "macro";
/// The extension of a macro file, without the dot.
pub const EXTENSION: &str = "sfmacro";
/// A fixed identifier of the file format, so macro files open in every version.
const FORMAT: &str = crate::names::MACRO_FORMAT;
/// What a macro file is called inside: the longest name allowed.
const MAX_NAME: usize = 80;
/// Modules whose commands are never recorded: they look, or they are about files and the session.
const NOT_RECORDED: [&str; 6] = [
    "macro", "view", "session", "document", "commands", "settings",
];

/// One recorded command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Step {
    /// The command, like `feature.add_extrude`.
    pub command: String,
    /// What it was given.
    #[serde(default)]
    pub args: Value,
}

/// Where in a step a variable puts its value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Target {
    /// The step, counting from 1.
    pub step: usize,
    /// The argument, as a JSON pointer into the step's arguments (`/distance`).
    pub pointer: String,
}

/// An argument that is asked for when the macro is played.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Variable {
    pub name: String,
    /// What to ask, for example `Height of the box (mm)`.
    #[serde(default)]
    pub prompt: String,
    /// The value used when none is given: the one that was recorded.
    pub default: Value,
    pub at: Vec<Target>,
}

#[derive(Default)]
struct State {
    recording: Option<Vec<Step>>,
    /// What the last recording gave, until it is saved or another is made.
    last: Vec<Step>,
    playing: u32,
}

fn is_recorded(name: &str) -> bool {
    // (a batch is in the module of the commands that tell about commands, but it changes things)
    name == crate::batch::NAME || !NOT_RECORDED.contains(&name.split('.').next().unwrap_or(""))
}

/// Called after each command that ran: keep it when a recording is on.
pub(crate) fn observe(s: &mut Session, name: &str, kind: CommandKind, args: &Value) {
    let st = s.ext::<State>();
    if st.recording.is_none() || st.playing > 0 || kind == CommandKind::Read {
        return;
    }
    if !is_recorded(name) {
        return;
    }
    let mut args = if args.is_null() {
        Value::Object(Map::new())
    } else {
        args.clone()
    };
    // a step that names the active document means "the document it is played in"
    let active = s.active().map(str::to_owned);
    let unnamed = |args: &mut Value| {
        if let Some(o) = args.as_object_mut()
            && o.get("doc").and_then(Value::as_str) == active.as_deref()
        {
            o.remove("doc");
        }
    };
    unnamed(&mut args);
    if name == crate::batch::NAME
        && let Some(steps) = args.get_mut("steps").and_then(Value::as_array_mut)
    {
        steps
            .iter_mut()
            .filter_map(|st| st.get_mut("args"))
            .for_each(unnamed);
    }
    if let Some(list) = s.ext::<State>().recording.as_mut() {
        list.push(Step {
            command: name.to_owned(),
            args,
        });
    }
}

// -- files -------------------------------------------------------------------------------

/// The folder macros are kept in.
pub fn folder(s: &Session) -> PathBuf {
    match &s.project_dir {
        Some(p) => p.join("macros"),
        None => settings_dir().join("macros"),
    }
}

fn settings_dir() -> PathBuf {
    crate::names::config_dir()
}

fn clean_name(name: &str) -> Result<String, CommandError> {
    let name = name.trim();
    let bad = name.is_empty()
        || name.chars().count() > MAX_NAME
        || name.starts_with('.')
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')'));
    if bad {
        return Err(CommandError::new(
            "invalid_name",
            format!("`{name}` cannot be the name of a macro."),
        )
        .with_hint(
            "Use letters, digits, spaces, - _ . ( ), up to 80 characters, not starting with a dot.",
        ));
    }
    Ok(name.to_owned())
}

fn file_of(s: &Session, name: &str) -> Result<PathBuf, CommandError> {
    Ok(folder(s).join(format!("{}.{EXTENSION}", clean_name(name)?)))
}

/// A macro as the file holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MacroFile {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub variables: Vec<Variable>,
    pub steps: Vec<Step>,
}

fn read_macro(path: &Path, name: &str) -> Result<MacroFile, CommandError> {
    let text = std::fs::read_to_string(path).map_err(|_| {
        CommandError::new(
            "unknown_macro",
            format!("There is no macro called `{name}`."),
        )
        .with_hint("Call macro.list to see the macros there are.")
    })?;
    let m: MacroFile = serde_json::from_str(&text).map_err(|e| {
        CommandError::new(
            "unreadable_macro",
            format!("The macro `{name}` cannot be read: {e}."),
        )
    })?;
    if m.format != FORMAT {
        return Err(CommandError::new(
            "unreadable_macro",
            format!("`{name}` is not a {} macro file.", crate::APP_NAME),
        ));
    }
    Ok(m)
}

fn write_macro(path: &Path, m: &MacroFile) -> Result<(), CommandError> {
    let fail = |e: std::io::Error| {
        CommandError::new(
            "file_error",
            format!("The macro could not be written to {}: {e}.", path.display()),
        )
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let text = serde_json::to_string_pretty(m).unwrap_or_default();
    std::fs::write(path, text).map_err(fail)
}

/// The macros there are, by name.
pub fn names(s: &Session) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(folder(s))
        .map(|d| {
            d.filter_map(Result::ok)
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().is_some_and(|x| x == EXTENSION))
                        .then(|| p.file_stem().map(|n| n.to_string_lossy().into_owned()))
                        .flatten()
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

// -- playing -------------------------------------------------------------------------------

fn apply_variables(
    m_variables: &[Variable],
    steps: &mut [Step],
    given: &Map<String, Value>,
) -> Result<(), CommandError> {
    for k in given.keys() {
        if !m_variables.iter().any(|v| &v.name == k) {
            let known: Vec<&str> = m_variables.iter().map(|v| v.name.as_str()).collect();
            return Err(CommandError::new(
                "unknown_variable",
                format!("This macro has no variable `{k}`."),
            )
            .with_hint(if known.is_empty() {
                "It has no variables: leave `variables` out.".to_owned()
            } else {
                format!("Its variables are: {}.", known.join(", "))
            }));
        }
    }
    for v in m_variables {
        let value = given.get(&v.name).unwrap_or(&v.default);
        for t in &v.at {
            let slot = t
                .step
                .checked_sub(1)
                .and_then(|i| steps.get_mut(i))
                .and_then(|st| st.args.pointer_mut(&t.pointer));
            match slot {
                Some(slot) => *slot = value.clone(),
                None => {
                    return Err(CommandError::new(
                        "bad_variable",
                        format!(
                            "The variable `{}` points at {} in step {}, which is not there.",
                            v.name, t.pointer, t.step
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn play(
    s: &mut Session,
    label: &str,
    steps: &[Step],
) -> Result<(Vec<Value>, Vec<String>), CommandError> {
    let registry = s.registry().ok_or_else(|| {
        CommandError::new("no_registry", "Macros need the program's command list.")
    })?;
    for (i, st) in steps.iter().enumerate() {
        if st.command.starts_with("macro.") {
            return Err(CommandError::new(
                "invalid_macro",
                format!(
                    "Step {} is `{}`: a macro cannot run macro commands.",
                    i + 1,
                    st.command
                ),
            ));
        }
    }
    s.begin_group(&format!("Macro {label}"));
    s.ext::<State>().playing += 1;
    let mut done: Vec<Value> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut failure: Option<(usize, CommandError)> = None;
    for (i, st) in steps.iter().enumerate() {
        match registry.run(s, &st.command, st.args.clone()) {
            Ok(out) => {
                warnings.extend(out.warnings.iter().map(|w| format!("step {}: {w}", i + 1)));
                done.push(json!({"step": i + 1, "command": st.command, "ok": true}));
            }
            Err(e) => {
                failure = Some((i, e));
                break;
            }
        }
    }
    s.ext::<State>().playing -= 1;
    s.end_group();
    match failure {
        None => Ok((done, warnings)),
        Some((i, e)) => {
            let earlier = if i == 0 {
                "Nothing was done.".to_owned()
            } else {
                format!("Steps 1 to {i} were done; Undo takes them back in one go.")
            };
            Err(CommandError::new(
                "macro_failed",
                format!(
                    "Step {} of {} (`{}`) failed: {} {earlier}",
                    i + 1,
                    steps.len(),
                    steps[i].command,
                    e.message
                ),
            )
            .with_hint(e.hint.clone().unwrap_or_else(|| {
                "Fix the step in the macro file, or record the macro again.".to_owned()
            }))
            .with_details(
                json!({"step": i + 1, "of": steps.len(), "command": steps[i].command,
                                 "error": e.to_json(), "done": done}),
            ))
        }
    }
}

// -- the commands --------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StopInput {
    /// Save the recording as a macro with this name. Leave out to keep it until `macro.save`.
    name: Option<String>,
    /// A line about what the macro is for.
    note: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveInput {
    /// The name of the macro. An existing macro of that name is replaced.
    name: String,
    note: Option<String>,
    /// The steps to save. The last recording when left out.
    steps: Option<Vec<Step>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PlayInput {
    /// The macro to play. Left out: `steps`, or else the last recording.
    r#macro: Option<String>,
    /// Steps to play without saving them.
    steps: Option<Vec<Step>>,
    /// A value for each variable the macro asks for (those left out use the recorded value).
    variables: Option<Map<String, Value>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NameInput {
    /// The name of the macro.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RenameInput {
    name: String,
    new_name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct VariableInput {
    /// The macro.
    name: String,
    /// The variable's name (letters, digits and `_`). Marking more arguments with one name makes them one variable.
    variable: String,
    /// The step, counting from 1.
    step: usize,
    /// The argument, as a JSON pointer into the step's arguments, like `/distance`.
    pointer: String,
    /// What to ask when the macro is played.
    prompt: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UnmarkInput {
    name: String,
    /// The variable to take away; its arguments keep the recorded value.
    variable: String,
}

fn summary(m: &MacroFile) -> Value {
    json!({
        "name": m.name, "note": m.note, "created": m.created, "steps": m.steps.len(),
        "variables": m.variables.iter().map(|v| json!({"name": v.name, "prompt": v.prompt, "default": v.default})).collect::<Vec<_>>(),
    })
}

/// Add the macro commands.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "macro.record_start",
        CommandKind::Session,
        "Start recording the commands that change something (not the ones that only look, and not file or session commands). Stop with macro.record_stop.",
        |s: &mut Session, _: NoInput| {
            let st = s.ext::<State>();
            if st.recording.is_some() {
                return Err(CommandError::new("already_recording", "A recording is already on.")
                    .with_hint("Stop it with macro.record_stop first."));
            }
            st.recording = Some(Vec::new());
            Ok(Output::new(json!({"recording": true})))
        },
    );
    r.add(
        MODULE,
        "macro.record_stop",
        CommandKind::Session,
        "Stop recording. With a `name` the recording is saved as a macro; without, it is kept until macro.save or the next recording.",
        |s: &mut Session, i: StopInput| {
            let Some(steps) = s.ext::<State>().recording.take() else {
                return Err(CommandError::new("not_recording", "No recording is on.")
                    .with_hint("Start one with macro.record_start."));
            };
            let count = steps.len();
            s.ext::<State>().last = steps.clone();
            let mut saved = Value::Null;
            if let Some(name) = i.name {
                if steps.is_empty() {
                    return Err(CommandError::new("empty_recording", "Nothing was recorded, so there is nothing to save.")
                        .with_hint("Do something that changes the model between start and stop."));
                }
                saved = save(s, &name, i.note.unwrap_or_default(), steps.clone(), Vec::new())?;
            }
            Ok(Output::new(json!({"recording": false, "steps": count, "saved": saved,
                "recorded": steps})))
        },
    );
    r.add(
        MODULE,
        "macro.status",
        CommandKind::Read,
        "Say whether a recording is on, how many steps it has, and how many the last finished recording has.",
        |s: &mut Session, _: NoInput| {
            let st = s.ext::<State>();
            Ok(Output::new(json!({
                "recording": st.recording.is_some(),
                "steps": st.recording.as_ref().map_or(0, Vec::len),
                "last_recording_steps": st.last.len(),
            })))
        },
    );
    r.add(
        MODULE,
        "macro.save",
        CommandKind::Session,
        "Save steps (or the last recording) as a macro file in the project's macros folder.",
        |s: &mut Session, i: SaveInput| {
            let steps = match i.steps {
                Some(steps) => steps,
                None => s.ext::<State>().last.clone(),
            };
            if steps.is_empty() {
                return Err(CommandError::new("empty_recording", "There are no steps to save.")
                    .with_hint("Record something with macro.record_start / macro.record_stop, or give `steps`."));
            }
            let saved = save(s, &i.name, i.note.unwrap_or_default(), steps, Vec::new())?;
            Ok(Output::new(saved))
        },
    );
    r.mark_writes_files("macro.save");
    r.add(
        MODULE,
        "macro.list",
        CommandKind::Read,
        "List the saved macros with their number of steps and variables.",
        |s: &mut Session, _: NoInput| {
            let mut list = Vec::new();
            for n in names(s) {
                if let Ok(m) = file_of(s, &n).and_then(|p| read_macro(&p, &n)) {
                    list.push(summary(&m));
                }
            }
            Ok(Output::new(
                json!({"macros": list, "folder": folder(s).display().to_string()}),
            ))
        },
    );
    r.add(
        MODULE,
        "macro.get",
        CommandKind::Read,
        "Show one macro: its steps and variables.",
        |s: &mut Session, i: NameInput| {
            let m = read_macro(&file_of(s, &i.name)?, &i.name)?;
            Ok(Output::new(serde_json::to_value(&m).unwrap_or_default()))
        },
    );
    r.add(
        MODULE,
        "macro.play",
        CommandKind::Session,
        "Play a macro (or steps, or the last recording) through the command bus as one undo step. Stops at the first step that fails and says which step it was. A macro can hold any command, so a gate that guards writes treats playing it as a write that may remove something.",
        |s: &mut Session, i: PlayInput| {
            let (label, mut steps, vars) = match (&i.r#macro, i.steps) {
                (Some(_), Some(_)) => {
                    return Err(CommandError::new("invalid_input", "Give either `macro` or `steps`, not both."));
                }
                (Some(name), None) => {
                    let m = read_macro(&file_of(s, name)?, name)?;
                    (m.name.clone(), m.steps, m.variables)
                }
                (None, Some(steps)) => ("(steps)".to_owned(), steps, Vec::new()),
                (None, None) => ("(last recording)".to_owned(), s.ext::<State>().last.clone(), Vec::new()),
            };
            if steps.is_empty() {
                return Err(CommandError::new("empty_recording", "There are no steps to play.")
                    .with_hint("Name a macro (macro.list), or record one first."));
            }
            if s.ext::<State>().recording.is_some() {
                return Err(CommandError::new("recording", "A recording is on, so nothing can be played.")
                    .with_hint("Stop it with macro.record_stop first."));
            }
            apply_variables(&vars, &mut steps, &i.variables.unwrap_or_default())?;
            let (done, warnings) = play(s, &label, &steps)?;
            let mut out = Output::new(json!({"macro": label, "played": done.len(), "steps": done}));
            out.warnings = warnings;
            Ok(out)
        },
    );
    r.mark_destructive("macro.play");
    r.mark_writes_files("macro.play");
    r.add(
        MODULE,
        "macro.delete",
        CommandKind::Session,
        "Delete a saved macro file.",
        |s: &mut Session, i: NameInput| {
            let p = file_of(s, &i.name)?;
            read_macro(&p, &i.name)?;
            std::fs::remove_file(&p).map_err(|e| {
                CommandError::new(
                    "file_error",
                    format!("The macro could not be deleted: {e}."),
                )
            })?;
            Ok(Output::new(json!({"deleted": i.name})))
        },
    );
    r.mark_destructive("macro.delete");
    r.mark_writes_files("macro.delete");
    r.add(
        MODULE,
        "macro.rename",
        CommandKind::Session,
        "Give a saved macro another name.",
        |s: &mut Session, i: RenameInput| {
            let from = file_of(s, &i.name)?;
            let to = file_of(s, &i.new_name)?;
            let mut m = read_macro(&from, &i.name)?;
            if to.exists() && from != to {
                return Err(CommandError::new(
                    "macro_exists",
                    format!("A macro called `{}` exists already.", i.new_name),
                )
                .with_hint("Choose another name, or delete that one first."));
            }
            m.name = clean_name(&i.new_name)?;
            write_macro(&to, &m)?;
            if from != to {
                let _ = std::fs::remove_file(&from);
            }
            Ok(Output::new(json!({"renamed": i.name, "to": m.name})))
        },
    );
    r.mark_writes_files("macro.rename");
    r.add(
        MODULE,
        "macro.set_variable",
        CommandKind::Session,
        "Make one argument of one step a variable that is asked for when the macro is played. Its recorded value becomes the default.",
        |s: &mut Session, i: VariableInput| {
            let p = file_of(s, &i.name)?;
            let mut m = read_macro(&p, &i.name)?;
            let ok_name = !i.variable.is_empty()
                && i.variable.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !ok_name {
                return Err(CommandError::new("invalid_name", format!("`{}` cannot be the name of a variable.", i.variable))
                    .with_hint("Use letters, digits and _."));
            }
            let current = i
                .step
                .checked_sub(1)
                .and_then(|k| m.steps.get(k))
                .and_then(|st| st.args.pointer(&i.pointer))
                .cloned()
                .ok_or_else(|| {
                    CommandError::new(
                        "invalid_input",
                        format!("Step {} has no argument at {}.", i.step, i.pointer),
                    )
                    .with_hint("Look at the steps with macro.get; the pointer is like /distance or /size/0.")
                })?;
            let target = Target { step: i.step, pointer: i.pointer };
            match m.variables.iter_mut().find(|v| v.name == i.variable) {
                Some(v) => {
                    if !v.at.contains(&target) {
                        v.at.push(target);
                    }
                    if let Some(prompt) = i.prompt {
                        v.prompt = prompt;
                    }
                }
                None => m.variables.push(Variable {
                    prompt: i.prompt.unwrap_or_else(|| i.variable.clone()),
                    name: i.variable.clone(),
                    default: current,
                    at: vec![target],
                }),
            }
            write_macro(&p, &m)?;
            Ok(Output::new(summary(&m)))
        },
    );
    r.mark_writes_files("macro.set_variable");
    r.add(
        MODULE,
        "macro.clear_variable",
        CommandKind::Session,
        "Take a variable away from a macro; its arguments keep the recorded value.",
        |s: &mut Session, i: UnmarkInput| {
            let p = file_of(s, &i.name)?;
            let mut m = read_macro(&p, &i.name)?;
            let Some(at) = m.variables.iter().position(|v| v.name == i.variable) else {
                return Err(CommandError::new(
                    "unknown_variable",
                    format!("This macro has no variable `{}`.", i.variable),
                ));
            };
            m.variables.remove(at);
            write_macro(&p, &m)?;
            Ok(Output::new(summary(&m)))
        },
    );
    r.mark_writes_files("macro.clear_variable");
}

fn save(
    s: &mut Session,
    name: &str,
    note: String,
    steps: Vec<Step>,
    variables: Vec<Variable>,
) -> Result<Value, CommandError> {
    let path = file_of(s, name)?;
    let name = clean_name(name)?;
    // saving again under a name keeps the variables the macro had, as far as they still fit
    let kept = read_macro(&path, &name)
        .map(|m| m.variables)
        .unwrap_or_default();
    let variables = if variables.is_empty() {
        kept
    } else {
        variables
    };
    let variables = variables
        .into_iter()
        .filter(|v| {
            v.at.iter().all(|t| {
                t.step
                    .checked_sub(1)
                    .and_then(|k| steps.get(k))
                    .is_some_and(|st| st.args.pointer(&t.pointer).is_some())
            })
        })
        .collect();
    let m = MacroFile {
        format: FORMAT.to_owned(),
        version: 1,
        name: name.clone(),
        note,
        created: now_iso(),
        variables,
        steps,
    };
    write_macro(&path, &m)?;
    Ok(json!({"name": name, "path": path.display().to_string(), "steps": m.steps.len()}))
}
