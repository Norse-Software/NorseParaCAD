//! A print file beside the model: a choice kept in a part or an assembly to write an STL, 3MF or
//! STEP file next to the `.sforge` at each save (`document.set_print_file`).
//!
//! The choice is one extra member of the project file, `extra/printfile.json`, so undo, redo and
//! save carry it, and a file without it (every older file) writes nothing. The files themselves
//! are written by the export commands that already exist, called after the document is on disk:
//! they keep the same rules for where a file may be written, and whatever goes wrong in them is
//! a warning of the save and never its failure. An autosave does not go through `document.save`,
//! so it writes no print file.
//!
//! A file is only replaced when this program wrote it as a print file and nobody has changed it
//! since: the path and a digest of the content are noted in the program's state folder (not in
//! the document, which is on disk by then). Without such a note a file is somebody else's and is
//! left as it is, until the person says in the window that it may be replaced
//! ([`allow_replacing`], which no command reaches). The new file is written in a folder of its
//! own beside the target and renamed into place, so a failed export leaves the old file whole.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, Output};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

/// The name of the member in the document's extra map.
pub const MEMBER: &str = "printfile.json";

const MODULE: &str = "io";

/// What is written beside the model at each save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum PrintFile {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "stl")]
    Stl,
    #[serde(rename = "3mf")]
    ThreeMf,
    #[serde(rename = "step")]
    Step,
}

impl PrintFile {
    /// The word the commands take, which is also the extension of the file.
    pub fn word(self) -> &'static str {
        match self {
            PrintFile::Off => "off",
            PrintFile::Stl => "stl",
            PrintFile::ThreeMf => "3mf",
            PrintFile::Step => "step",
        }
    }

    /// The file written when the document is saved as `saved`: the same name, another extension.
    pub fn beside(self, saved: &Path) -> Option<PathBuf> {
        (self != PrintFile::Off).then(|| saved.with_extension(self.word()))
    }
}

/// The choice a document holds. A document without one has `Off`; a member this build cannot
/// read is an error (a newer version may have written it).
pub fn choice(doc: &Document) -> Result<PrintFile, String> {
    match doc.extra.get(MEMBER) {
        None => Ok(PrintFile::Off),
        Some(v) => serde_json::from_value(v["format"].clone())
            .map_err(|e| format!("`extra/{MEMBER}` cannot be read: {e}")),
    }
}

/// Where the notes of the print files written are kept. None: the program's state folder
/// (`XDG_STATE_HOME`, else `~/.local/state`); a test gives its own.
#[derive(Debug, Default)]
pub struct NotesAt(pub Option<PathBuf>);

fn notes_file(s: &mut Session) -> Option<PathBuf> {
    let folder = s.ext::<NotesAt>().0.clone().or_else(|| {
        let set = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty());
        let base = set("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
        Some(base.join(sf_core::names::CONFIG_FOLDER))
    })?;
    Some(folder.join("print-files.json"))
}

/// What a file is noted as: its folder resolved, so one file has one name.
fn note_key(file: &Path) -> Option<String> {
    let folder = file.parent()?.canonicalize().ok()?;
    Some(folder.join(file.file_name()?).to_str()?.to_owned())
}

/// The length and the FNV-1a digest (128 bits) of a file's content.
fn digest(file: &Path) -> Option<String> {
    let bytes = std::fs::read(file).ok()?;
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for b in &bytes {
        h ^= u128::from(*b);
        h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    Some(format!("{}:{h:032x}", bytes.len()))
}

/// The notes; a missing or unreadable list is an empty one, so nothing counts as ours.
fn notes(list: &Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(list)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Whether `file` is, byte for byte, what this program last noted at that path.
fn is_ours(s: &mut Session, file: &Path) -> bool {
    let (Some(list), Some(key), Some(now)) = (notes_file(s), note_key(file), digest(file)) else {
        return false;
    };
    notes(&list).get(&key).and_then(Value::as_str) == Some(now.as_str())
}

/// Note the content of `file` as this program's.
fn note(s: &mut Session, file: &Path) -> std::io::Result<()> {
    let (Some(list), Some(key), Some(now)) = (notes_file(s), note_key(file), digest(file)) else {
        return Err(std::io::Error::other("there is no place to note it"));
    };
    let mut all = notes(&list);
    all.insert(key, json!(now));
    if let Some(folder) = list.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = list.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&part, Value::Object(all).to_string())?;
    std::fs::rename(&part, &list)
}

/// A link or a folder is never a print file.
fn plain_file_or_nothing(file: &Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
        Ok(m) if m.is_file() => Ok(true),
        Ok(m) if m.is_dir() => Err("there is a folder in its place.".to_owned()),
        Ok(_) => Err("there is a link in its place, which is left as it is.".to_owned()),
    }
}

/// The person's own word, from the window, that the file at `file` may be replaced: its content
/// as it is now is noted as this program's, so the next save writes over it (and only as long as
/// nobody changes it first). Deliberately not a command: an agent, a script or a macro cannot
/// give this.
pub fn allow_replacing(s: &mut Session, file: &Path) -> Result<(), String> {
    if !plain_file_or_nothing(file)? {
        return Ok(());
    }
    note(s, file).map_err(|e| e.to_string())
}

fn wrong_kind() -> CommandError {
    CommandError::new(
        "wrong_document_kind",
        "Only a part or an assembly has a print file: a drawing or a cutting sheet has no solids.",
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    /// The part or assembly. The active document when left out.
    doc: Option<String>,
    /// `stl`, `3mf`, `step`, or `off` to write nothing.
    format: PrintFile,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetInput {
    /// The part or assembly. The active document when left out.
    doc: Option<String>,
}

fn answer(s: &mut Session, id: &str) -> Result<Output, CommandError> {
    let saved = s.entry(Some(id))?.1.path.clone();
    let mut in_the_way = Vec::new();
    for format in [PrintFile::Stl, PrintFile::ThreeMf, PrintFile::Step] {
        if let Some(file) = saved.as_deref().and_then(|p| format.beside(p))
            && plain_file_or_nothing(&file) == Ok(true)
            && !is_ours(s, &file)
        {
            in_the_way.push(json!({"format": format.word(), "file": file.display().to_string()}));
        }
    }
    let entry = s.entry(Some(id))?.1;
    let format = choice(&entry.doc).map_err(|e| CommandError::new("bad_print_file_data", e))?;
    let file = entry
        .path
        .as_deref()
        .and_then(|p| format.beside(p))
        .map(|p| p.display().to_string());
    Ok(Output::new(json!({
        "doc": id, "format": format.word(), "file": file, "in_the_way": in_the_way,
    })))
}

fn part_or_assembly(s: &Session, doc: Option<&str>) -> Result<String, CommandError> {
    let id = s.resolve(doc)?;
    match s.entry(Some(&id))?.1.doc.kind {
        DocKind::Part | DocKind::Assembly => Ok(id),
        _ => Err(wrong_kind()),
    }
}

fn set(s: &mut Session, i: SetInput) -> Result<Output, CommandError> {
    let id = part_or_assembly(s, i.doc.as_deref())?;
    let extra = &mut s.document_mut(Some(&id))?.extra;
    if i.format == PrintFile::Off {
        // (only when there is one: nothing changes, so nothing to undo)
        if extra.get(MEMBER).is_some() {
            extra.shift_remove(MEMBER);
        }
    } else {
        extra.insert(MEMBER.to_owned(), json!({"format": i.format.word()}));
    }
    answer(s, &id)
}

/// Called by `document.save` once the document is on disk at `saved`: write the chosen file
/// beside it. What goes wrong is put in the warnings of `out`; the save stays a success.
pub(crate) fn after_save(s: &mut Session, id: &str, saved: &Path, out: &mut Output) {
    let Ok((_, entry)) = s.entry(Some(id)) else {
        return;
    };
    let kind = entry.doc.kind;
    if !matches!(kind, DocKind::Part | DocKind::Assembly) {
        return;
    }
    let format = match choice(&entry.doc) {
        Ok(f) => f,
        Err(e) => {
            out.warnings.push(format!(
                "Saved, but no print file was written: {e}. Choose it again with document.set_print_file."
            ));
            return;
        }
    };
    let Some(file) = format.beside(saved) else {
        return;
    };
    match write_beside(s, id, kind, format, &file) {
        Ok(notes) => {
            out.value["print_file"] = json!(file.display().to_string());
            out.warnings
                .extend(notes.into_iter().map(|w| format!("Print file: {w}")));
        }
        Err(why) => out.warnings.push(format!(
            "Saved, but the print file {} was not written: {why}",
            file.display()
        )),
    }
}

fn write_beside(
    s: &mut Session,
    id: &str,
    kind: DocKind,
    format: PrintFile,
    file: &Path,
) -> Result<Vec<String>, String> {
    let in_the_way = "a file this program did not write, or that was changed since, is there \
        and is left as it is. Move or rename it, or open File > Print File and tick Replace.";
    if plain_file_or_nothing(file)? && !is_ours(s, file) {
        return Err(in_the_way.to_owned());
    }
    // the export is written in a folder of its own beside the target (the same name, so nothing
    // in the file differs) and renamed into place
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return Err("it has no folder or no name.".to_owned());
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let staging = folder.join(format!(".paracad-print-{}-{nanos}", std::process::id()));
    std::fs::create_dir(&staging).map_err(|e| format!("the folder cannot be written: {e}"))?;
    let staged = staging.join(name);
    let result = export_to(s, id, kind, format, &staged).and_then(|mut warnings| {
        // (looked at again: the export took a while)
        if plain_file_or_nothing(file)? && !is_ours(s, file) {
            return Err(in_the_way.to_owned());
        }
        std::fs::rename(&staged, file).map_err(|e| e.to_string())?;
        if let Err(e) = note(s, file) {
            warnings.push(format!(
                "{} was written but could not be noted as ours ({e}): the next save leaves it as it is.",
                file.display()
            ));
        }
        Ok(warnings)
    });
    let _ = std::fs::remove_dir_all(&staging);
    // (an error of the export names the file it was asked to write)
    let (from, to) = (staged.display().to_string(), file.display().to_string());
    result.map_err(|e| e.replace(&from, &to))
}

fn export_to(
    s: &mut Session,
    id: &str,
    kind: DocKind,
    format: PrintFile,
    file: &Path,
) -> Result<Vec<String>, String> {
    let path = file.display().to_string();
    let mut args: Value = json!({"doc": id, "path": path});
    let command = match (kind, format) {
        (DocKind::Part, PrintFile::Step) => "part.export_step",
        (DocKind::Assembly, PrintFile::Step) => "assembly.export_step",
        (kind, _) => {
            args["format"] = json!(format.word());
            if kind == DocKind::Part {
                "part.export_mesh"
            } else {
                "assembly.export_mesh"
            }
        }
    };
    let registry = s
        .registry()
        .ok_or_else(|| "this program has no export commands here.".to_owned())?;
    // quiet: the export is part of the save, not a step of its own in a macro or the history
    s.set_quiet(true);
    let result = registry.run(s, command, args);
    s.set_quiet(false);
    result.map(|o| o.warnings).map_err(|e| e.message.clone())
}

/// Add the print file commands.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "document.set_print_file",
        CommandKind::Write,
        "Choose a file to be written beside a part or an assembly at each save: `stl`, `3mf`, `step` or `off` (the default). The choice is kept in the document and can be undone. Each document.save then writes the file with the document's name and that extension in the same folder (the solids, as part.export_mesh, part.export_step, assembly.export_mesh or assembly.export_step write them). A file of that name is replaced only when this program wrote it and nobody has changed it since; any other is left as it is, and only the person can allow replacing it, in the window (File > Print File): no command does. If the file is not written, the save still succeeds and says so in its warnings. Autosave and document.save_copy write no print file. Example: {\"format\": \"stl\"}.",
        set,
    );
    r.add(
        MODULE,
        "document.get_print_file",
        CommandKind::Read,
        "Say what is written beside a part or an assembly at each save: `format` (`off`, `stl`, `3mf` or `step`) `file`, the path it is written to (null when off or when the document has no file yet) and `in_the_way`, the formats whose file name is taken by a file this program did not write (a save leaves those as they are). Example: {}.",
        |s: &mut Session, i: GetInput| {
            let id = part_or_assembly(s, i.doc.as_deref())?;
            answer(s, &id)
        },
    );
}
