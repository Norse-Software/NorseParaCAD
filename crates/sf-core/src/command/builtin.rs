//! The commands every front end has whatever modules are loaded: asking what
//! commands there are, looking at the open documents, and undo.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{CommandError, CommandKind, CommandRegistry, NoInput, Output};
use crate::session::{DocEntry, Session};

const MODULE: &str = "core";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    /// Only the commands of this module (for example `part`).
    module: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The document id, like `doc1`. The active document when left out.
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ActivateInput {
    /// The document id to make active.
    doc: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CloseInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// Close even if there are changes that have not been saved.
    #[serde(default)]
    discard: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CancelInput {
    /// The job to stop (its number from session.progress). When left out: every job you started
    /// that is running.
    job: Option<u64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GroupInput {
    /// What the group is called in the history, for example `Make the bracket`.
    label: String,
}

/// A short description of an open document.
pub fn summary(id: &str, entry: &DocEntry, active: bool) -> Value {
    json!({
        "id": id,
        "kind": entry.doc.kind.as_str(),
        "path": entry.path.as_ref().map(|p| p.display().to_string()),
        "dirty": entry.dirty(),
        "active": active,
        // the title kept in its properties (a part made from the catalogue has one), if any
        "title": entry.doc.model.get("properties").and_then(|p| p.get("Title")).and_then(Value::as_str),
        "state": entry.doc.lifecycle(),
        "read_only": entry.doc.is_read_only(),
        "units": entry.doc.units,
    })
}

fn info(session: &Session, doc: Option<&str>) -> Result<Value, CommandError> {
    let (id, entry) = session.entry(doc)?;
    let d = &entry.doc;
    let mut v = summary(id, entry, session.active() == Some(id));
    v["read_only"] = json!(session.is_read_only(id));
    v["units"] = json!(d.units);
    v["application"] = json!(d.application);
    v["created"] = json!(d.created);
    v["modified"] = json!(d.modified);
    v["generation"] = json!(entry.generation);
    v["parameters"] = json!(d.parameters().len());
    v["features"] = d
        .features()
        .iter()
        .map(|f| json!({"id": f.id, "type": f.type_name, "name": f.name, "suppressed": f.suppressed}))
        .collect();
    Ok(v)
}

/// Add the core commands.
pub fn register_core(r: &mut CommandRegistry) {
    // how the window looks (`settings.get`, `settings.set_look`)
    crate::look::register(r);
    // the command search of the window, for agents (`commands.search`)
    crate::cmdsearch::register(r);
    r.add(
        MODULE,
        "commands.list",
        CommandKind::Read,
        "List the commands that can be called, with what each is for and the JSON Schema of its input.",
        |s: &mut Session, i: ListInput| {
            let list: Vec<Value> = s
                .catalog()
                .iter()
                .filter(|c| i.module.as_deref().is_none_or(|m| c.module == m))
                .map(|c| c.to_json())
                .collect();
            Ok(Output::new(json!({"commands": list})))
        },
    );
    r.add(
        MODULE,
        "document.list",
        CommandKind::Read,
        "List the open documents and say which is active.",
        |s: &mut Session, _: NoInput| {
            let active = s.active().map(str::to_owned);
            let docs: Vec<Value> = s
                .ids()
                .iter()
                .filter_map(|id| {
                    let (id, e) = s.entry(Some(id)).ok()?;
                    let mut v = summary(id, e, active.as_deref() == Some(id));
                    v["read_only"] = json!(s.is_read_only(id));
                    Some(v)
                })
                .collect();
            Ok(Output::new(json!({"documents": docs, "active": active})))
        },
    );
    r.add(
        MODULE,
        "document.info",
        CommandKind::Read,
        "Describe one document: its kind, units, file, whether it has unsaved changes, and its features in order.",
        |s: &mut Session, i: DocInput| Ok(Output::new(info(s, i.doc.as_deref())?)),
    );
    r.add(
        MODULE,
        "document.activate",
        CommandKind::Session,
        "Make a document the active one, the one commands act on when they are not told which.",
        |s: &mut Session, i: ActivateInput| {
            s.set_active(&i.doc)?;
            Ok(Output::new(json!({"active": i.doc})))
        },
    );
    r.add(
        MODULE,
        "document.close",
        CommandKind::Session,
        "Close a document. Refused when it has unsaved changes, unless `discard` is true.",
        |s: &mut Session, i: CloseInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let (_, entry) = s.entry(Some(&id))?;
            if entry.dirty() && !i.discard {
                return Err(CommandError::new(
                    "unsaved_changes",
                    format!("`{id}` has changes that are not saved."),
                )
                .with_hint("Save it with document.save, or close it with discard: true."));
            }
            s.close_document(&id);
            crate::track::forget(s, &id);
            Ok(Output::new(json!({"closed": id, "active": s.active()})))
        },
    );
    r.add(
        MODULE,
        "session.progress",
        CommandKind::Read,
        "What the long commands running now are doing: per job its number, the command, who started it, the stage (meshing, assembling, factorising, ...), how far through it and the whole job (0 to 1), the seconds so far and whether it was asked to stop. Answered at once, also while a long command (the finite element check) keeps the session busy. Example: {}.",
        |s: &mut Session, _: NoInput| {
            Ok(Output::new(crate::progress::progress_answer(
                &crate::progress::board(s),
            )))
        },
    );
    r.add(
        MODULE,
        "session.cancel",
        CommandKind::Session,
        "Ask a long command that is running (the finite element check or its report) to stop. It stops at its next safe point, within about a second (a large stiffness factorisation finishes first), frees what it made, changes nothing and answers with the error `cancelled` (\"Cancelled.\"). Without `job`: every running job you started; with `job`: that one, when it is yours. Answered at once, also while the session is busy. Example: {}.",
        |s: &mut Session, i: CancelInput| {
            let origin = s.origin().unwrap_or(crate::host::LOCAL).to_owned();
            Ok(Output::new(crate::progress::cancel_answer(
                &crate::progress::board(s),
                &origin,
                i.job,
            )?))
        },
    );
    r.add(
        MODULE,
        "session.undo",
        CommandKind::Session,
        "Take back the last change (a group of changes counts as one).",
        |s: &mut Session, _: NoInput| {
            let label = s.undo()?;
            Ok(Output::new(json!({"undone": label})))
        },
    );
    r.add(
        MODULE,
        "session.redo",
        CommandKind::Session,
        "Do again what was just undone.",
        |s: &mut Session, _: NoInput| {
            let label = s.redo()?;
            Ok(Output::new(json!({"redone": label})))
        },
    );
    r.add(
        MODULE,
        "session.history",
        CommandKind::Read,
        "List the steps that can be undone and the steps that can be redone. Both lists end with the step that comes next.",
        |s: &mut Session, _: NoInput| {
            let (undo, redo) = s.history();
            Ok(Output::new(json!({"undo": undo, "redo": redo})))
        },
    );
    r.add(
        MODULE,
        "session.begin_group",
        CommandKind::Session,
        "Start collecting the changes that follow into one undo step, until session.end_group. Use it around a whole piece of work so it can be taken back in one go.",
        |s: &mut Session, i: GroupInput| {
            s.begin_group(&i.label);
            Ok(Output::new(json!({"group": i.label})))
        },
    );
    r.add(
        MODULE,
        "session.end_group",
        CommandKind::Session,
        "End the group started with session.begin_group.",
        |s: &mut Session, _: NoInput| {
            if !s.end_group() {
                return Err(CommandError::new("no_group", "No group is open."));
            }
            Ok(Output::new(json!({"group_open": s.group_open()})))
        },
    );
    r.mark_destructive("document.close");
    crate::track::register(r);
    crate::macros::register(r);
    // several commands as one step, or none (`commands.batch`)
    crate::batch::register(r);
    // the unit a document shows its lengths in (`document.set_units`)
    crate::units::register(r);
}
