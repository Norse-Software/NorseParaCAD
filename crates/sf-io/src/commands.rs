//! Commands that read and write documents.

use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use sf_core::command::{CommandError, CommandKind, CommandRegistry, Output};
use sf_core::session::Session;
use sf_core::track;

use sf_core::model::DocKind;

use crate::{IoError, legacy, paths, sforge};

const MODULE: &str = "io";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpenInput {
    /// The file to open: a `.sforge` document, or a document from the old program
    /// (`.pdat`, `.adat`, `.cdat`, `.ddat`, `.forge`). Relative to the project folder.
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// Where to save. The file it was opened from or last saved to when left out.
    /// `.sforge` is added if the name has no extension of its own.
    path: Option<String>,
    /// Allow replacing a different file that already exists.
    #[serde(default)]
    overwrite: bool,
}

pub(crate) fn io_error(e: &IoError) -> CommandError {
    let code = match e {
        IoError::Io { .. } | IoError::Write { .. } => "file_error",
        IoError::NewerSchema { .. } => "newer_file",
        _ => "unreadable_file",
    };
    CommandError::new(code, e.to_string())
}

/// The name of the file a path points to, without its folders: what the history of a document
/// keeps of a save (a folder structure carries the home folder, and so the user's login name).
pub(crate) fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|p| !p.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn is_legacy(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        legacy::LEGACY_EXTENSIONS.contains(&e.as_str()) || e == legacy::OLDEST_EXTENSION
    })
}

/// Add the document commands that touch files.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "document.open",
        CommandKind::Session,
        "Open a document from a file and make it the active one. Documents written by the old program are converted; they have no file until saved.",
        |s: &mut Session, i: OpenInput| {
            let path = s.resolve_path(&i.path, false)?;
            if !path.exists() {
                return Err(CommandError::new("file_not_found", format!("{} does not exist.", path.display()))
                    .with_hint("Give a path relative to the project folder, or an absolute one."));
            }
            let sforge_file = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(sforge::EXTENSION));
            let (doc, converted) = if sforge_file {
                (sforge::read(&path, None).map_err(|e| io_error(&e))?, false)
            } else if is_legacy(&path) {
                let mut doc = legacy::read(&path).map_err(|e| io_error(&e))?.document;
                if doc.kind == DocKind::Assembly {
                    // the old file has no new home yet: its parts are found from where the
                    // project folder is, by the same ways they were found from where it was
                    let from = path.parent().map(Path::to_path_buf).unwrap_or_default();
                    let to = s.project_dir.clone().unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
                    doc.references = paths::rebase_assembly(&mut doc.model, &from, &to);
                }
                (doc, true)
            } else {
                return Err(CommandError::new(
                    "unsupported_format",
                    format!("{} is not a Norse ParaCAD document.", path.display()),
                )
                .with_hint("Documents are .sforge files, or .pdat/.adat/.cdat/.ddat/.forge from the old program. For STEP, IGES or BREP, add an import feature."));
            };
            let kind = doc.kind.as_str();
            let features = doc.features().len();
            // a converted document has no Norse ParaCAD file yet, so it counts as changed
            let id = s.add_document(doc, (!converted).then(|| path.clone()));
            if converted {
                s.entry_mut(Some(&id))?.saved_generation = 0;
            }
            // a file the disk keeps read-only is opened read-only
            let locked = !converted
                && std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly());
            s.set_locked(&id, locked);
            crate::doccmds::take_baseline(s, &id);
            // a file inside a project folder brings its project along
            let project = crate::project::pick_up(s, &path);
            let mut out = json!({
                "doc": id, "kind": kind, "features": features,
                "converted_from_old_format": converted,
            });
            if let Some(p) = project {
                out["project"] = json!(p.display().to_string());
            }
            Ok(Output::new(out))
        },
    );
    r.add(
        MODULE,
        "document.save",
        CommandKind::Session,
        "Save a document as a .sforge file. Saves to the file it came from when no path is given; refuses to replace a different existing file unless `overwrite` is true. Files are only written inside the project folder. A part or assembly with a print file chosen (document.set_print_file) also gets that file written beside it (never over a file it did not write).",
        |s: &mut Session, i: SaveInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let own_file = s.entry(Some(&id))?.1.path.clone();
            let flag_only = track::flag_is_only_change(s, &id)
                && !s.is_locked_on_disk(&id)
                && (i.path.is_none() || own_file.as_deref() == s.resolve_path(i.path.as_deref().unwrap_or(""), true).ok().map(|p| sforge::with_extension(&p)).as_deref());
            if s.is_read_only(&id) && !flag_only {
                return Err(CommandError::new(
                    "read_only",
                    format!("`{id}` is read-only, so it cannot be saved."),
                )
                .with_hint("Use Save a copy (document.save_copy) to keep it in a file of its own, or turn read-only off (document.set_read_only)."));
            }
            let current = s.entry(Some(&id))?.1.path.clone();
            let target = match (&i.path, &current) {
                (Some(p), _) => sforge::with_extension(&s.resolve_path(p, true)?),
                (None, Some(p)) => {
                    // the same file again: still has to be somewhere it may be written
                    s.resolve_path(&p.display().to_string(), true)?;
                    p.clone()
                }
                (None, None) => {
                    return Err(CommandError::new("no_path", "This document has no file yet.")
                        .with_hint("Give a `path` to save it to."));
                }
            };
            if target.exists() && Some(&target) != current.as_ref() && !i.overwrite {
                return Err(CommandError::new("file_exists", format!("{} already exists.", target.display()))
                    .with_hint("Choose another name, or set overwrite: true to replace it."));
            }
            // an assembly saved in another folder still finds its parts
            let old_base = current
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .or_else(|| s.project_dir.clone())
                .unwrap_or_default();
            let new_base = target.parent().map(Path::to_path_buf).unwrap_or_default();
            let entry = s.entry_mut(Some(&id))?;
            if entry.doc.kind == DocKind::Assembly {
                entry.doc.references = paths::rebase_assembly(&mut entry.doc.model, &old_base, &new_base);
            }
            track::record(s, &id, "document.save", &json!({"path": i.path.as_deref().map(file_name_of)}));
            track::flush(s, &id);
            let entry = s.entry_mut(Some(&id))?;
            entry.doc.stamp_saved();
            sforge::write(&target, &entry.doc).map_err(|e| io_error(&e))?;
            s.touch(&id);
            s.mark_saved(&id, target.clone());
            track::saved(s, &id);
            crate::doccmds::take_baseline(s, &id);
            let mut out = Output::new(json!({"doc": id, "path": target.display().to_string()}));
            // the print file the document asks for (the save itself is done)
            crate::printfile::after_save(s, &id, &target, &mut out);
            Ok(out)
        },
    );
    r.mark_destructive("document.save");
    r.mark_writes_files("document.save");
    crate::doccmds::register(r);
    crate::printfile::register(r);
    crate::project::register(r);
    crate::examples::register(r);
}
