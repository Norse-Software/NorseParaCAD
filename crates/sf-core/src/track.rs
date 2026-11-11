//! Who changed a document, when, and with which command.
//!
//! Every command that changes a document is noted in a log that is kept with the session while
//! the document is open and written into the file when it is saved, as `extra/history.json`,
//! compact and capped at the last [`MAX_ENTRIES`] entries. The log is not part of the undo
//! history: taking a step back does not take its note away (the note of the undo is added).

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use schemars::JsonSchema;
use serde::Deserialize;

use crate::command::{CommandError, CommandHooks, CommandKind, CommandRegistry, Output};
use crate::model::now_iso;
use crate::session::Session;

/// The member of the file that holds the log (under `extra/`).
pub const MEMBER: &str = "history.json";

/// The most entries a file keeps: the last ones.
pub const MAX_ENTRIES: usize = 500;

/// What the session keeps for the logs.
#[derive(Default)]
pub struct Tracker {
    logs: HashMap<String, Vec<Value>>,
    /// Documents whose log was read from the file already.
    loaded: HashSet<String>,
    /// The name to write in the log instead of [`DEFAULT_USER`].
    user: Option<String>,
    /// Documents made read-only while nothing was unsaved: the flag is then the only thing to
    /// save, so saving them is allowed once.
    flag_only: HashSet<String>,
}

/// The name written in the log when none has been set. The login name of the machine is never
/// used: a saved file travels, and it must not carry who was logged in where it was made.
pub const DEFAULT_USER: &str = "user";

/// The display name of the person: the setting when there is one, else [`DEFAULT_USER`].
pub fn user_name(s: &mut Session) -> String {
    s.ext::<Tracker>()
        .user
        .clone()
        .unwrap_or_else(|| DEFAULT_USER.to_owned())
}

/// Whether the only unsaved change of a read-only document is the flag itself.
pub fn flag_is_only_change(s: &mut Session, id: &str) -> bool {
    s.ext::<Tracker>().flag_only.contains(id)
}

/// The document was written: nothing is pending.
pub fn saved(s: &mut Session, id: &str) {
    s.ext::<Tracker>().flag_only.remove(id);
}

/// Use this name in the log from now on; an empty name goes back to [`DEFAULT_USER`].
pub fn set_user_name(s: &mut Session, name: &str) {
    let name = name.trim();
    s.ext::<Tracker>().user = (!name.is_empty()).then(|| name.to_owned());
}

/// The name set with [`set_user_name`], if any.
pub fn user_setting(s: &mut Session) -> Option<String> {
    s.ext::<Tracker>().user.clone()
}

fn from_member(v: &Value) -> Vec<Value> {
    v.get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn load(s: &mut Session, id: &str) {
    if s.ext::<Tracker>().loaded.contains(id) {
        return;
    }
    let found = s
        .entry(Some(id))
        .ok()
        .and_then(|(_, e)| e.doc.extra.get(MEMBER).map(from_member))
        .unwrap_or_default();
    let t = s.ext::<Tracker>();
    t.loaded.insert(id.to_owned());
    t.logs.insert(id.to_owned(), found);
}

/// Whether a text is a path from the root of a disk or from a home folder.
fn is_absolute_path(text: &str) -> bool {
    let b = text.as_bytes();
    text.starts_with('/')
        || text.starts_with("~/")
        || text.starts_with("\\\\")
        || (b.len() > 2
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/'))
}

/// The arguments with every absolute path cut down to the name of its file: the log is saved in
/// the document, and a folder structure (which carries the home folder and so the user's login
/// name) does not belong in a file that is passed on.
fn without_folders(args: &Value) -> Value {
    match args {
        Value::String(t) if is_absolute_path(t) => {
            let name = t.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or("");
            Value::String(name.to_owned())
        }
        Value::Array(a) => Value::Array(a.iter().map(without_folders).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| (k.clone(), without_folders(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// A few characters of what the command was given, so the log says what was done and not only
/// which command.
fn brief(args: &Value) -> String {
    let args = without_folders(args);
    let text = match &args {
        Value::Object(o) if o.is_empty() => String::new(),
        other => other.to_string(),
    };
    if text.chars().count() > 80 {
        let mut short: String = text.chars().take(79).collect();
        short.push('\u{2026}');
        short
    } else {
        text
    }
}

/// Note a change to a document.
pub fn record(s: &mut Session, id: &str, command: &str, args: &Value) {
    load(s, id);
    let who = user_name(s);
    let via = s.origin().unwrap_or("local").to_owned();
    let entry = json!({"t": now_iso(), "u": who, "c": command, "v": via, "a": brief(args)});
    let log = s.ext::<Tracker>().logs.entry(id.to_owned()).or_default();
    log.push(entry);
    if log.len() > MAX_ENTRIES {
        let extra = log.len() - MAX_ENTRIES;
        log.drain(..extra);
    }
}

/// The log of a document, oldest first.
pub fn entries(s: &mut Session, id: &str) -> Vec<Value> {
    load(s, id);
    s.ext::<Tracker>().logs.get(id).cloned().unwrap_or_default()
}

/// Put the log into the document, to be written with it.
pub fn flush(s: &mut Session, id: &str) {
    let list = entries(s, id);
    if let Ok(e) = s.entry_mut(Some(id)) {
        if list.is_empty() {
            e.doc.extra.shift_remove(MEMBER);
        } else {
            e.doc
                .extra
                .insert(MEMBER.to_owned(), json!({"v": 1, "entries": list}));
        }
    }
}

/// Forget the log of a document that was closed.
pub fn forget(s: &mut Session, id: &str) {
    let t = s.ext::<Tracker>();
    t.logs.remove(id);
    t.loaded.remove(id);
}

/// Hooks that note every change, and give the macro recorder what ran.
pub(crate) struct Hooks;

impl CommandHooks for Hooks {
    fn after(
        &self,
        session: &mut Session,
        name: &str,
        args: &Value,
        _output: &Output,
        changed: &[String],
    ) -> Vec<String> {
        if session.is_quiet() {
            return Vec::new();
        }
        let kind = session
            .catalog()
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.kind);
        if kind == Some(CommandKind::Write) {
            for id in changed {
                record(session, id, name, args);
            }
        }
        if let Some(kind) = kind {
            crate::macros::observe(session, name, kind, args);
        }
        Vec::new()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReadOnlyInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// true to refuse edits, false to allow them again.
    read_only: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HistoryInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// Only the newest this many entries. All of them when left out.
    last: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UserInput {
    /// The name to write in the log of changes. Empty goes back to the default, `user`. The login name of the machine is never used.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StateInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// `Draft`, `In review` or `Released`.
    state: String,
}

/// The lifecycle state a text names, in the spelling the document keeps.
pub fn parse_state(text: &str) -> Option<&'static str> {
    let t = text.trim().to_lowercase().replace(['_', '-'], " ");
    crate::model::LIFECYCLE_STATES
        .iter()
        .copied()
        .find(|s| s.to_lowercase() == t)
}

/// Add the commands for read-only documents, the log of changes and the lifecycle state.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        "document",
        "document.set_read_only",
        CommandKind::Session,
        "Make a document read-only (edits are refused with a message; saving a copy still works) or editable again. The flag is kept in the file.",
        |s: &mut Session, i: ReadOnlyInput| {
            let id = s.resolve(i.doc.as_deref())?;
            if !i.read_only && s.is_locked_on_disk(&id) {
                return Err(CommandError::new(
                    "locked_on_disk",
                    format!("`{id}` is read-only because its file is read-only on the disk."),
                )
                .with_hint("Change the permissions of the file on the disk, or use Save a copy."));
            }
            let entry = s.entry_mut(Some(&id))?;
            if entry.doc.is_read_only() != i.read_only {
                let was_clean = !entry.dirty();
                entry.doc.set_read_only(i.read_only);
                s.touch(&id);
                if was_clean && i.read_only {
                    s.ext::<Tracker>().flag_only.insert(id.clone());
                } else {
                    s.ext::<Tracker>().flag_only.remove(&id);
                }
                let name = if i.read_only { "document.set_read_only" } else { "document.clear_read_only" };
                record(s, &id, name, &Value::Null);
            }
            Ok(Output::new(json!({"doc": id, "read_only": i.read_only})))
        },
    );
    // turning the flag off lets edits through, so a gate that guards writes guards this too
    r.mark_writes_files("document.set_read_only");
    r.add(
        "document",
        "document.set_state",
        CommandKind::Write,
        "Set where the document is in its life: Draft, In review or Released. Kept in the document properties as `Lifecycle`; one undo step.",
        |s: &mut Session, i: StateInput| {
            let Some(state) = parse_state(&i.state) else {
                return Err(CommandError::new(
                    "invalid_state",
                    format!("`{}` is not a state a document can be in.", i.state),
                )
                .with_hint("Use Draft, In review or Released."));
            };
            let id = s.resolve(i.doc.as_deref())?;
            s.document_mut(Some(&id))?.set_lifecycle(state);
            Ok(Output::new(json!({"doc": id, "state": state})))
        },
    );
    r.add(
        "document",
        "document.history",
        CommandKind::Read,
        "List who changed the document, when and with which command, oldest first (the last 500 are kept in the file), with the user name used now.",
        |s: &mut Session, i: HistoryInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let mut list = entries(s, &id);
            let total = list.len();
            if let Some(n) = i.last
                && list.len() > n
            {
                list.drain(..list.len() - n);
            }
            let user = user_name(s);
            Ok(Output::new(json!({"doc": id, "entries": list, "total": total, "user": user,
                "read_only": s.is_read_only(&id)})))
        },
    );
    r.add(
        "document",
        "document.set_user_name",
        CommandKind::Session,
        "Set the name written in the log of changes (the system user name is used otherwise).",
        |s: &mut Session, i: UserInput| {
            set_user_name(s, &i.name);
            Ok(Output::new(json!({"user": user_name(s)})))
        },
    );
    r.add_hooks(std::rc::Rc::new(Hooks));
}
