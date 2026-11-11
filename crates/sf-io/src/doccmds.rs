//! Commands about a document as a file among files: what it references (and Pack and Go),
//! saving a copy, and numbered revisions.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, Output};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;
use sf_core::track;

use crate::commands::io_error;
use crate::refs::{self, resolve, set_slot, slots};
use crate::{pack, paths, revisions, sforge};

const MODULE: &str = "document";

/// What the session last saw of the files a document references: modification time and size.
#[derive(Default)]
pub struct Seen {
    docs: HashMap<String, HashMap<PathBuf, (u64, u64)>>,
}

/// The folder a document's paths are relative to.
pub fn base_of(s: &Session, id: &str) -> PathBuf {
    s.entry(Some(id))
        .ok()
        .and_then(|(_, e)| {
            e.path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
        })
        .or_else(|| s.project_dir.clone())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
}

/// Remember what the referenced files look like now (when a document is opened, or its
/// references are brought up to date).
pub fn take_baseline(s: &mut Session, id: &str) {
    let base = base_of(s, id);
    let Ok((_, e)) = s.entry(Some(id)) else {
        return;
    };
    let now: HashMap<PathBuf, (u64, u64)> = refs::list(&e.doc, &base)
        .into_iter()
        .filter_map(|r| r.stamp.map(|st| (r.resolved, st)))
        .collect();
    s.ext::<Seen>().docs.insert(id.to_owned(), now);
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PackInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// The folder to pack into, inside the project folder. It is made if it is not there.
    to_folder: String,
    /// true: every file straight into the folder. false (the default): the folder structure the
    /// files had, below the folder they have in common.
    #[serde(default)]
    flat: bool,
    /// Only bring along references of these kinds (`part`, `drawing model`, `cutting part`,
    /// `import`, `parameter file`). All of them when left out.
    include: Option<Vec<String>>,
    /// Pack although some referenced files are missing (their paths stay as they were).
    #[serde(default)]
    allow_missing: bool,
    /// Pack into a folder that already has files in it.
    #[serde(default)]
    overwrite: bool,
    /// The file name to give a document that has none yet.
    name: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// The referenced file to swap out, as written in the document (see document.references).
    old: String,
    /// The file to use instead, relative to the project folder or absolute.
    new: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveCopyInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// Where to write the copy, inside the project folder. `.sforge` is added if it has no extension.
    path: String,
    /// Allow replacing a file that already exists.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecoverInput {
    /// The copy to open: a file the window's autosave wrote.
    path: String,
    /// The file the document belonged to when the copy was made. Left out for a document that
    /// had no file yet. The recovered document is NOT attached to it (it has no file, so Save
    /// asks for a name and the original is never overwritten by accident); it only tells where
    /// paths in the copy are carried over from.
    original: Option<String>,
}

/// A copy of document `id` as it is now, for an autosave into `folder`: its paths carried over
/// so that the copy finds the same files from there, with the generation it was taken at. The
/// copy can be written on another thread (the session is not held while it is written).
pub fn copy_for_autosave(s: &Session, id: &str, folder: &Path) -> Option<(Document, u64)> {
    let (_, e) = s.entry(Some(id)).ok()?;
    let mut doc = e.doc.clone();
    let generation = e.generation;
    refs::rebase(&mut doc, &base_of(s, id), folder);
    Some((doc, generation))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RevisionSaveInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// What this revision is: a line to find it again by.
    #[serde(default)]
    note: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RevisionInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// The revision number (see document.revision_list).
    revision: u32,
}

fn reference_json(r: &refs::Reference, changed: bool) -> Value {
    json!({
        "path": r.path, "resolved": r.resolved.display().to_string(), "kinds": r.kinds,
        "uses": r.uses, "exists": r.exists, "modified": r.modified, "bytes": r.bytes,
        "changed": changed,
    })
}

/// The references of a document with whether each changed on the disk since they were last seen.
fn list_references(s: &mut Session, id: &str) -> Vec<(refs::Reference, bool)> {
    let base = base_of(s, id);
    let list = match s.entry(Some(id)) {
        Ok((_, e)) => refs::list(&e.doc, &base),
        Err(_) => return Vec::new(),
    };
    if !s.ext::<Seen>().docs.contains_key(id) {
        take_baseline(s, id);
    }
    let seen = s.ext::<Seen>().docs.get(id).cloned().unwrap_or_default();
    list.into_iter()
        .map(|r| {
            let changed = match (seen.get(&r.resolved), r.stamp) {
                (Some(was), Some(now)) => *was != now,
                // it was there and is gone, or was not there and is now
                (Some(_), None) => true,
                _ => false,
            };
            (r, changed)
        })
        .collect()
}

fn require_path(s: &Session, id: &str) -> Result<PathBuf, CommandError> {
    s.entry(Some(id))?.1.path.clone().ok_or_else(|| {
        CommandError::new(
            "no_path",
            "This document has no file yet, so it has nowhere to keep revisions.",
        )
        .with_hint("Save it first with document.save.")
    })
}

fn rev_json(r: &revisions::Revision) -> Value {
    json!({"revision": r.n, "file": r.file, "note": r.note, "who": r.who, "when": r.when, "state": r.state})
}

fn unreadable(path: &Path, e: &crate::IoError) -> CommandError {
    let mut err = io_error(e);
    err = err.with_hint(format!("{} could not be read.", path.display()));
    err
}

fn read_revision(
    folder: &Path,
    list: &[revisions::Revision],
    n: u32,
) -> Result<Document, CommandError> {
    let Some(rev) = list.iter().find(|r| r.n == n) else {
        return Err(
            CommandError::new("unknown_revision", format!("There is no revision {n}.")).with_hint(
                if list.is_empty() {
                    "This document has no revisions yet: make one with document.revision_save."
                        .to_owned()
                } else {
                    format!(
                        "Revisions: {}.",
                        list.iter()
                            .map(|r| r.n.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                },
            ),
        );
    };
    let path = folder.join(&rev.file);
    sforge::read(&path, None).map_err(|e| unreadable(&path, &e))
}

/// Add the commands.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "document.references",
        CommandKind::Read,
        "List the files a document references (parts of an assembly, models in drawing views, imported bodies, linked parameter files), each once, with whether it exists, when it was changed, how many places use it, and whether it changed on the disk since it was last read.",
        |s: &mut Session, i: DocInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let list = list_references(s, &id);
            let missing = list.iter().filter(|(r, _)| !r.exists).count();
            let changed = list.iter().filter(|(_, c)| *c).count();
            Ok(Output::new(json!({
                "doc": id, "folder": base_of(s, &id).display().to_string(),
                "references": list.iter().map(|(r, c)| reference_json(r, *c)).collect::<Vec<_>>(),
                "missing": missing, "changed": changed,
            })))
        },
    );
    r.add(
        MODULE,
        "document.update_references",
        CommandKind::Session,
        "Read the referenced files again: say which changed on the disk since they were last read, and make the document rebuild from them. Nothing in the document is edited.",
        |s: &mut Session, i: DocInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let list = list_references(s, &id);
            let changed: Vec<Value> = list
                .iter()
                .filter(|(_, c)| *c)
                .map(|(r, _)| reference_json(r, true))
                .collect();
            if !changed.is_empty() {
                s.refresh(&id);
            }
            take_baseline(s, &id);
            let missing = list.iter().filter(|(r, _)| !r.exists).count();
            Ok(Output::new(json!({"doc": id, "updated": changed.len(), "changed": changed,
                "checked": list.len(), "missing": missing})))
        },
    );
    r.add(
        MODULE,
        "document.replace_reference",
        CommandKind::Write,
        "Use another file wherever the document references `old` (a part swapped for another, a broken link pointed at its new place). The new file must be the same sort of file. One undo step; the document rebuilds from the new file.",
        |s: &mut Session, i: ReplaceInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let base = base_of(s, &id);
            let new = s.resolve_path(&i.new, false)?;
            if !new.is_file() {
                return Err(CommandError::new("file_not_found", format!("{} does not exist.", new.display()))
                    .with_hint("Give a path relative to the project folder, or an absolute one."));
            }
            // the old one as written, or as a path from the project folder
            let as_written = resolve(&base, &i.old);
            let from_project = s.resolve_path(&i.old, false).ok();
            let doc = &s.entry(Some(&id))?.1.doc;
            let hits: Vec<_> = slots(doc)
                .into_iter()
                .filter(|sl| {
                    let r = resolve(&base, &sl.path);
                    r == as_written || Some(&r) == from_project.as_ref()
                })
                .collect();
            if hits.is_empty() {
                let known: Vec<String> = slots(doc).into_iter().map(|sl| sl.path).collect();
                return Err(CommandError::new(
                    "no_such_reference",
                    format!("The document does not reference `{}`.", i.old),
                )
                .with_hint(if known.is_empty() {
                    "This document references no files.".to_owned()
                } else {
                    format!("It references: {}.", known.join(", "))
                }));
            }
            let old_file = resolve(&base, &hits[0].path);
            if !refs::same_class(&old_file, &new) {
                return Err(CommandError::new(
                    "different_kind",
                    format!("{} is not the same sort of file as {}.", new.display(), old_file.display()),
                )
                .with_hint("Swap a part for a part, a body for a body, a parameter file for a parameter file."));
            }
            if new.extension().is_some_and(|e| e.eq_ignore_ascii_case(sforge::EXTENSION)) {
                let kind = sforge::peek_kind(&new).map_err(|e| unreadable(&new, &e))?;
                if kind == DocKind::Drawing || kind == DocKind::Cam {
                    return Err(CommandError::new(
                        "different_kind",
                        format!("{} is a {}, which cannot be placed.", new.display(), kind.label()),
                    ));
                }
            }
            let written = paths::relative_path(&new, &base);
            let doc = s.document_mut(Some(&id))?;
            for sl in &hits {
                set_slot(&mut doc.model, sl, &written);
            }
            if doc.kind == DocKind::Assembly {
                doc.references = paths::rebase_assembly(&mut doc.model, &base, &base);
            }
            Ok(Output::new(json!({"doc": id, "replaced": hits.len(), "old": i.old, "new": written})))
        },
    );
    r.add(
        MODULE,
        "document.pack",
        CommandKind::Session,
        "Pack and Go: copy the document and every file it references (also those the referenced documents reference) into a folder inside the project folder, with the paths rewritten so the folder opens anywhere. The open document is not changed. Refuses when referenced files are missing unless allow_missing is true.",
        |s: &mut Session, i: PackInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let to = s.resolve_path(&i.to_folder, true)?;
            track::flush(s, &id);
            let base = base_of(s, &id);
            let (doc, path) = {
                let (_, e) = s.entry(Some(&id))?;
                (e.doc.clone(), e.path.clone())
            };
            let opts = pack::Options {
                to_folder: to.clone(),
                flat: i.flat,
                kinds: i.include,
                allow_missing: i.allow_missing,
                overwrite: i.overwrite,
                name: i.name,
            };
            let packed = pack::pack(&doc, path.as_deref(), &base, &opts)?;
            let mut out = Output::new(json!({
                "doc": id, "folder": to.display().to_string(),
                "document": packed.document.display().to_string(),
                "count": packed.files.len(),
                "files": packed.files.iter().map(|f| json!({
                    "source": f.source.display().to_string(), "packed": f.packed.display().to_string(), "kind": f.kind,
                })).collect::<Vec<_>>(),
                "missing": packed.missing,
            }));
            if !packed.missing.is_empty() {
                out = out.with_warning(format!(
                    "{} referenced file(s) were not found; their paths were kept as they were.",
                    packed.missing.len()
                ));
            }
            Ok(out)
        },
    );
    r.mark_writes_files("document.pack");
    r.add(
        MODULE,
        "document.save_copy",
        CommandKind::Session,
        "Write a copy of the document to another file without changing which file the document is. Works on read-only documents; the copy is not read-only. Paths to other files are carried over so the copy finds the same files.",
        |s: &mut Session, i: SaveCopyInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let target = sforge::with_extension(&s.resolve_path(&i.path, true)?);
            let current = s.entry(Some(&id))?.1.path.clone();
            if current.as_ref() == Some(&target) {
                return Err(CommandError::new("same_file", "A copy cannot be written over the document's own file.")
                    .with_hint("Choose another name."));
            }
            if target.exists() && !i.overwrite {
                return Err(CommandError::new("file_exists", format!("{} already exists.", target.display()))
                    .with_hint("Choose another name, or set overwrite: true to replace it."));
            }
            track::record(s, &id, "document.save_copy", &json!({"path": crate::commands::file_name_of(&i.path)}));
            track::flush(s, &id);
            let old_base = base_of(s, &id);
            let new_base = target.parent().map(Path::to_path_buf).unwrap_or_default();
            let mut doc = s.entry(Some(&id))?.1.doc.clone();
            refs::rebase(&mut doc, &old_base, &new_base);
            doc.set_read_only(false);
            doc.stamp_saved();
            sforge::write(&target, &doc).map_err(|e| io_error(&e))?;
            Ok(Output::new(json!({"doc": id, "copy": target.display().to_string()})))
        },
    );
    r.mark_writes_files("document.save_copy");
    r.add(
        MODULE,
        "document.recover",
        CommandKind::Session,
        "Open a copy the window's autosave wrote (after the program stopped without saving) as a document with unsaved changes. It has no file, even when it was a copy of one (`original`): Save asks for a file name, so the original file is never overwritten by accident. Paths in it are carried over (from the folder of `original`, if given) so it finds the same files.",
        |s: &mut Session, i: RecoverInput| {
            let path = s.resolve_path(&i.path, false)?;
            if !path.exists() {
                return Err(CommandError::new("file_not_found", format!("{} does not exist.", path.display())));
            }
            let mut doc = sforge::read(&path, None).map_err(|e| io_error(&e))?;
            let original = i.original.as_deref().map(|o| sforge::with_extension(Path::new(o)));
            let from = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let to = original
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .or_else(|| s.project_dir.clone())
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
            refs::rebase(&mut doc, &from, &to);
            let kind = doc.kind.as_str();
            let id = s.add_document(doc, None);
            // its changes are not in any file of the person's: it counts as changed
            s.entry_mut(Some(&id))?.saved_generation = 0;
            take_baseline(s, &id);
            Ok(Output::new(json!({
                "doc": id, "kind": kind, "copy": path.display().to_string(),
                "original": original.map(|p| p.display().to_string()),
            })))
        },
    );

    // -- revisions
    r.add(
        MODULE,
        "document.revision_save",
        CommandKind::Session,
        "Keep the document as it is now as a numbered revision, with a note, in the folder `<name>.revisions` beside its file. The document must have a file. Works on read-only documents.",
        |s: &mut Session, i: RevisionSaveInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let path = require_path(s, &id)?;
            let folder = revisions::folder_of(&path);
            s.resolve_path(&folder.display().to_string(), true)?;
            let list = revisions::list(&folder)?;
            let n = revisions::next_number(&list);
            std::fs::create_dir_all(&folder).map_err(|e| {
                CommandError::new("file_error", format!("{} could not be made: {e}.", folder.display()))
            })?;
            track::record(s, &id, "document.revision_save", &json!({"note": i.note}));
            track::flush(s, &id);
            let who = track::user_name(s);
            let mut doc = s.entry(Some(&id))?.1.doc.clone();
            refs::rebase(&mut doc, &base_of(s, &id), &folder);
            doc.stamp_saved();
            let file = revisions::file_of(&folder, n);
            sforge::write(&file, &doc).map_err(|e| io_error(&e))?;
            let revision = revisions::Revision {
                n,
                file: file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                note: i.note,
                who,
                when: sf_core::model::now_iso(),
                state: doc.lifecycle(),
            };
            revisions::add(&folder, revision.clone())?;
            Ok(Output::new(json!({"doc": id, "revision": n, "folder": folder.display().to_string(),
                "entry": rev_json(&revision)})))
        },
    );
    r.mark_writes_files("document.revision_save");
    r.add(
        MODULE,
        "document.revision_list",
        CommandKind::Read,
        "List the revisions of a document, oldest first: number, note, author, time and lifecycle state.",
        |s: &mut Session, i: DocInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let Some(path) = s.entry(Some(&id))?.1.path.clone() else {
                return Ok(Output::new(json!({"doc": id, "revisions": [], "folder": null})));
            };
            let folder = revisions::folder_of(&path);
            let list = revisions::list(&folder)?;
            Ok(Output::new(json!({"doc": id, "folder": folder.display().to_string(),
                "revisions": list.iter().map(rev_json).collect::<Vec<_>>()})))
        },
    );
    r.add(
        MODULE,
        "document.revision_open",
        CommandKind::Session,
        "Open a revision as a new, read-only document to look at it (Save a copy keeps it as a file of its own).",
        |s: &mut Session, i: RevisionInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let path = require_path(s, &id)?;
            let folder = revisions::folder_of(&path);
            let list = revisions::list(&folder)?;
            let mut doc = read_revision(&folder, &list, i.revision)?;
            doc.set_read_only(true);
            let file = folder.join(list.iter().find(|r| r.n == i.revision).map(|r| r.file.clone()).unwrap_or_default());
            let opened = s.add_document(doc, Some(file));
            Ok(Output::new(json!({"doc": opened, "revision": i.revision, "of": id, "read_only": true})))
        },
    );
    r.add(
        MODULE,
        "document.revision_restore",
        CommandKind::Write,
        "Make the document equal to one of its revisions, as one undo step. The other revisions stay; the log of changes is kept and gains this step.",
        |s: &mut Session, i: RevisionInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let path = require_path(s, &id)?;
            let folder = revisions::folder_of(&path);
            let list = revisions::list(&folder)?;
            let mut rev = read_revision(&folder, &list, i.revision)?;
            let current_kind = s.entry(Some(&id))?.1.doc.kind;
            if rev.kind != current_kind {
                return Err(CommandError::new(
                    "different_kind",
                    format!("Revision {} is a {}, this document is a {}.", i.revision, rev.kind.label(), current_kind.label()),
                ));
            }
            // its paths are valid from the revisions folder; the document lives one folder up
            refs::rebase(&mut rev, &folder, &base_of(s, &id));
            let doc = s.document_mut(Some(&id))?;
            doc.model = rev.model;
            doc.references = rev.references;
            doc.units = rev.units;
            doc.thumbnail = rev.thumbnail;
            doc.unknown_members = rev.unknown_members;
            // the log of changes is the document's own, not the revision's
            let history = doc.extra.get(track::MEMBER).cloned();
            doc.extra = rev.extra;
            doc.extra.shift_remove(track::MEMBER);
            if let Some(h) = history {
                doc.extra.insert(track::MEMBER.to_owned(), h);
            }
            Ok(Output::new(json!({"doc": id, "restored": i.revision})))
        },
    );
}
