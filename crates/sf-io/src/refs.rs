//! The files a document depends on, found in its model without building anything.
//!
//! * an assembly places parts and other assemblies (`occurrences[].ref.path`; older files list
//!   `components[].path`),
//! * a drawing shows models in its views (`sheets[].views[].ref.path`),
//! * a cutting sheet places parts (`parts[].ref.path`),
//! * a part can bring in a STEP, IGES or BREP body (`import` features) and read parameters from
//!   a shared parameter file or a spreadsheet (`parameters[].link.file`).
//!
//! Pictures under a sketch are kept inside the sketch, so they are not references.
//!
//! A reference is found as a *slot*: where it sits in the model and the path as it is written.
//! Paths are written relative to the folder of the document that holds them.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use sf_core::model::{DocKind, Document};

use crate::paths::{normalise, relative_path};

/// One step of the way to a path inside the model.
#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    Key(&'static str),
    Index(usize),
}

/// A place in a document that names a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    /// `part`, `drawing model`, `cutting part`, `import` or `parameter file`.
    pub kind: &'static str,
    pub at: Vec<Seg>,
    /// The path as written in the document.
    pub path: String,
}

fn objects<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = (usize, &'a Value)> {
    v.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flat_map(|a| a.iter().enumerate())
}

fn text(v: &Value, keys: &[&str]) -> Option<String> {
    let mut at = v;
    for k in keys {
        at = at.get(k)?;
    }
    at.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Every file the document names, in the order the document lists them.
pub fn slots(doc: &Document) -> Vec<Slot> {
    let model = Value::Object(doc.model.clone());
    let mut out = Vec::new();
    let mut add = |kind: &'static str, at: Vec<Seg>, path: Option<String>| {
        if let Some(path) = path {
            out.push(Slot { kind, at, path });
        }
    };
    match doc.kind {
        DocKind::Assembly => {
            if model.get("occurrences").is_some() {
                for (i, o) in objects(&model, "occurrences") {
                    add(
                        "part",
                        vec![
                            Seg::Key("occurrences"),
                            Seg::Index(i),
                            Seg::Key("ref"),
                            Seg::Key("path"),
                        ],
                        text(o, &["ref", "path"]),
                    );
                }
            } else {
                for (i, c) in objects(&model, "components") {
                    add(
                        "part",
                        vec![Seg::Key("components"), Seg::Index(i), Seg::Key("path")],
                        text(c, &["path"]),
                    );
                }
            }
        }
        DocKind::Drawing => {
            for (s, sheet) in objects(&model, "sheets") {
                for (v, view) in objects(sheet, "views") {
                    add(
                        "drawing model",
                        vec![
                            Seg::Key("sheets"),
                            Seg::Index(s),
                            Seg::Key("views"),
                            Seg::Index(v),
                            Seg::Key("ref"),
                            Seg::Key("path"),
                        ],
                        text(view, &["ref", "path"]),
                    );
                }
            }
        }
        DocKind::Cam => {
            for (i, p) in objects(&model, "parts") {
                add(
                    "cutting part",
                    vec![
                        Seg::Key("parts"),
                        Seg::Index(i),
                        Seg::Key("ref"),
                        Seg::Key("path"),
                    ],
                    text(p, &["ref", "path"]),
                );
            }
        }
        DocKind::Part => {
            for (i, f) in objects(&model, "features") {
                if f.get("type").and_then(Value::as_str) == Some("import") {
                    add(
                        "import",
                        vec![Seg::Key("features"), Seg::Index(i), Seg::Key("path")],
                        text(f, &["path"]),
                    );
                }
            }
            for (i, p) in objects(&model, "parameters") {
                add(
                    "parameter file",
                    vec![
                        Seg::Key("parameters"),
                        Seg::Index(i),
                        Seg::Key("link"),
                        Seg::Key("file"),
                    ],
                    text(p, &["link", "file"]),
                );
            }
        }
    }
    out
}

fn walk_mut<'a>(model: &'a mut Map<String, Value>, at: &[Seg]) -> Option<&'a mut Value> {
    let (Seg::Key(first), rest) = at.split_first()? else {
        return None;
    };
    let mut node = model.get_mut(*first)?;
    for seg in rest {
        node = match seg {
            Seg::Key(k) => node.get_mut(*k)?,
            Seg::Index(i) => node.get_mut(*i)?,
        };
    }
    Some(node)
}

/// Write a new path into a slot.
pub fn set_slot(model: &mut Map<String, Value>, slot: &Slot, path: &str) {
    if let Some(node) = walk_mut(model, &slot.at) {
        *node = Value::String(path.to_owned());
    }
    // the file name kept beside a placed model follows its file
    if matches!(slot.kind, "part" | "drawing model" | "cutting part") {
        let mut at = slot.at.clone();
        if let Some(last) = at.last_mut() {
            *last = Seg::Key("name");
        }
        if let Some(node) = walk_mut(model, &at)
            && node.is_string()
        {
            *node = Value::String(file_name(path));
        }
    }
}

/// Where a path written in a document is on the disk. `base` is the document's folder.
pub fn resolve(base: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        normalise(p)
    } else {
        normalise(&base.join(p))
    }
}

/// The `name` that goes with a path in an assembly's references: the file's name.
pub fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A reference as listed to a person: one line per file, however many places use it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    pub path: String,
    pub resolved: PathBuf,
    pub kinds: Vec<&'static str>,
    pub uses: usize,
    pub exists: bool,
    pub modified: Option<String>,
    pub bytes: u64,
    /// The modification time as a number, for comparing with what was seen before.
    pub stamp: Option<(u64, u64)>,
}

fn stamp_of(path: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let t = meta.modified().ok()?;
    let nanos = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64;
    Some((nanos, meta.len()))
}

/// The files a document names, each once, with whether it is there and when it was changed.
pub fn list(doc: &Document, base: &Path) -> Vec<Reference> {
    let mut out: Vec<Reference> = Vec::new();
    for slot in slots(doc) {
        let resolved = resolve(base, &slot.path);
        if let Some(r) = out.iter_mut().find(|r| r.resolved == resolved) {
            r.uses += 1;
            if !r.kinds.contains(&slot.kind) {
                r.kinds.push(slot.kind);
            }
            continue;
        }
        let stamp = stamp_of(&resolved);
        out.push(Reference {
            path: slot.path,
            exists: resolved.is_file(),
            modified: stamp.map(|(n, _)| sf_core::model::iso_from_unix(n / 1_000_000_000)),
            bytes: stamp.map_or(0, |(_, b)| b),
            stamp,
            resolved,
            kinds: vec![slot.kind],
            uses: 1,
        });
    }
    out
}

/// Whether two files are the same sort of thing to swap: documents with documents, bodies with
/// bodies, parameter files with parameter files.
pub fn same_class(a: &Path, b: &Path) -> bool {
    fn class(p: &Path) -> &'static str {
        match p
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("sforge") => "document",
            Some("step" | "stp" | "iges" | "igs" | "brep" | "brp") => "body",
            Some("sfparams" | "csv") => "parameters",
            _ => "other",
        }
    }
    class(a) == class(b)
}

/// The path written the way a document keeps it: relative to its folder.
pub fn written(target: &Path, base: &Path) -> String {
    relative_path(target, base)
}

/// Carry every path a document holds from the folder `old` to the folder `new`, so the same
/// files are found from there. An assembly's list of what it needs follows.
pub fn rebase(doc: &mut Document, old: &Path, new: &Path) {
    for slot in slots(doc) {
        let target = resolve(old, &slot.path);
        let path = relative_path(&target, new);
        set_slot(&mut doc.model, &slot, &path);
    }
    if doc.kind == DocKind::Assembly {
        doc.references = crate::paths::rebase_assembly(&mut doc.model, new, new);
    }
}
