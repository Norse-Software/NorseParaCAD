//! Bodies loaded from referenced files, kept until the file changes.
//!
//! An assembly refers to parts on disk rather than copying them, and is rebuilt often
//! enough that building each part from its features every time would make it unusable. The
//! cache is keyed on the path and the file's modification time, which is what makes the link
//! live: a part edited elsewhere comes through on the next rebuild without anything having
//! to notice that it changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use serde_json::Value;
use sf_core::model::{DocKind, Document};
use sf_core::params::ParameterTable;
use sf_io::{legacy, sforge};
use sf_kernel::Shape;

use crate::datum::WorkSet;
use crate::model::{Assembly, ComponentRef};

/// How deep assemblies may be placed in assemblies.
pub const MAX_NESTING: usize = 8;

/// Why a referenced file gave no body: said in the words a person reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentError(pub String);

impl std::fmt::Display for ComponentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub use sf_io::paths::normalise;

/// The absolute, tidied form of a path, the one two references can be compared by.
pub fn key_for(path: &Path) -> String {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    normalise(&abs).display().to_string()
}

impl ComponentRef {
    /// The file the reference means, when it is there: its path from the assembly's folder,
    /// else the name it had when it was made, next to the assembly (the folder may have
    /// been reorganised).
    pub fn resolve(&self, base_dir: &Path) -> Option<PathBuf> {
        if self.path.is_empty() {
            return None;
        }
        let candidate = normalise(&base_dir.join(&self.path));
        if candidate.exists() {
            return Some(candidate);
        }
        if !self.name.is_empty() {
            let nearby = base_dir.join(&self.name);
            if nearby.exists() {
                return Some(nearby);
            }
        }
        None
    }
}

/// A document of any kind, from a `.sforge` file or one of the old formats.
pub fn read_document(path: &Path) -> Result<Document, ComponentError> {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let read = if ext == sforge::EXTENSION {
        sforge::read(path, None).map_err(|e| e.to_string())
    } else if legacy::LEGACY_EXTENSIONS.contains(&ext.as_str()) {
        legacy::read(path)
            .map(|f| f.document)
            .map_err(|e| e.to_string())
    } else {
        Err(format!("{name} is not a Norse ParaCAD document"))
    };
    read.map_err(ComponentError)
}

fn too_deep(name: &str) -> ComponentError {
    ComponentError(format!(
        "{name} is nested more than {MAX_NESTING} assemblies deep - check for a component that places itself"
    ))
}

fn kind_label(kind: DocKind) -> &'static str {
    match kind {
        DocKind::Part => "Part",
        DocKind::Assembly => "Assembly",
        DocKind::Drawing => "Drawing",
        DocKind::Cam => "CAM Sheet",
    }
}

/// The parameters of a document as numbers, as its features and constraints see them.
pub fn scope_of(model: &serde_json::Map<String, Value>) -> HashMap<String, f64> {
    let list = model
        .get("parameters")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut table = ParameterTable::from_json(list);
    table.evaluate_all();
    table.scope()
}

/// A body kept for a flexible copy or a variant of a file.
struct Posed {
    stamp: SystemTime,
    epoch: u64,
    shape: Option<Shape>,
    /// What in the variant needs a look: a feature built on one that is off, or one that did not
    /// build.
    notes: Vec<String>,
}

#[derive(Default)]
pub struct Library {
    cache: HashMap<PathBuf, (SystemTime, u64, Option<Shape>)>,
    /// Flexible copies of sub-assemblies: by file and the joint values they stand at.
    /// And variants of files, by the variant.
    posed: HashMap<(PathBuf, String), Posed>,
    /// What needs a look in the body last given by `shape_posed` or `shape_adapted`.
    notes: Vec<String>,
    /// Every file asked for since the last `take_seen`, with the time stamp it had.
    seen: Vec<(PathBuf, SystemTime)>,
    /// The files a part's linked parameters were read from, with their time stamps when the part
    /// was built: a part is built again when one of them has changed.
    links: HashMap<PathBuf, Vec<(PathBuf, Option<SystemTime>)>>,
    /// The work planes, axes and points of each part built, by the file and what it was built as
    /// (as in `posed`; an empty text for the file as it is).
    work: HashMap<(PathBuf, String), Rc<WorkSet>>,
}

/// What a part was built as, when not as its file is: the key of `posed` and `work`.
fn adapted_key(variant: Option<&str>, params: &serde_json::Map<String, Value>) -> String {
    serde_json::json!({"variant": variant, "adapted": params}).to_string()
}

fn posed_key(variant: Option<&str>, values: &serde_json::Map<String, Value>) -> String {
    serde_json::json!({"values": values, "variant": variant}).to_string()
}

impl Library {
    pub fn new() -> Self {
        Library::default()
    }

    /// The files read since this was last asked, with their time stamps: what a rebuild
    /// depends on, so it can be told from a later one that the answer has gone stale.
    pub fn take_seen(&mut self) -> Vec<(PathBuf, SystemTime)> {
        std::mem::take(&mut self.seen)
    }

    /// What needs a look in the variant whose body was asked for last (empty for a plain file).
    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    /// The work planes, axes and points of a part whose body this has given, built with these
    /// parameters set (none: as the file, or as the variant). `None` for an assembly.
    pub(crate) fn work_geometry(
        &self,
        path: &Path,
        variant: Option<&str>,
        adapted: &serde_json::Map<String, Value>,
    ) -> Option<Rc<WorkSet>> {
        let built_as = if !adapted.is_empty() {
            adapted_key(variant, adapted)
        } else if variant.is_some() {
            posed_key(variant, adapted)
        } else {
            String::new()
        };
        self.work.get(&(normalise(path), built_as)).cloned()
    }

    /// Forget one file, or all of them.
    pub fn forget(&mut self, path: Option<&Path>) {
        match path {
            Some(p) => {
                let key = normalise(p);
                self.posed.retain(|(k, _), _| *k != key);
                self.work.retain(|(k, _), _| *k != key);
                self.cache.remove(&key);
            }
            None => {
                self.cache.clear();
                self.posed.clear();
                self.work.clear();
            }
        }
    }

    /// The body a referenced file builds to, or `None` when it has none.
    pub fn shape(&mut self, path: &Path, depth: usize) -> Result<Option<Shape>, ComponentError> {
        let key = normalise(path);
        let Ok(stamp) = std::fs::metadata(path).and_then(|m| m.modified()) else {
            self.cache.remove(&key);
            return Ok(None);
        };
        self.seen.push((key.clone(), stamp));
        // what code may run changes what a part builds to, so the answer is for that too
        let epoch = sf_part::code_epoch();
        if let Some((t, e, shape)) = self.cache.get(&key)
            && *t == stamp
            && *e == epoch
            && self.links_fresh(&key)
        {
            let shape = shape.clone();
            // the files its linked parameters came from are still files this rebuild depends on
            let linked: Vec<(PathBuf, SystemTime)> = self
                .links
                .get(&key)
                .into_iter()
                .flatten()
                .filter_map(|(f, t)| Some((normalise(f), (*t)?)))
                .collect();
            self.seen.extend(linked);
            return Ok(shape);
        }
        let shape = self.build(path, depth)?;
        self.cache.insert(key, (stamp, epoch, shape.clone()));
        Ok(shape)
    }

    /// The body of a sub-assembly with its joints at these values (a flexible copy of it).
    /// With `variant`, the file is built as that variant of its family table (F13.7).
    pub fn shape_posed(
        &mut self,
        path: &Path,
        depth: usize,
        values: &serde_json::Map<String, Value>,
        variant: Option<&str>,
    ) -> Result<Option<Shape>, ComponentError> {
        self.notes.clear();
        if values.is_empty() && variant.is_none() {
            return self.shape(path, depth);
        }
        let key = (normalise(path), posed_key(variant, values));
        let Ok(stamp) = std::fs::metadata(path).and_then(|m| m.modified()) else {
            return Ok(None);
        };
        self.seen.push((key.0.clone(), stamp));
        if let Some(shape) = self.kept(&key, stamp) {
            return Ok(shape);
        }
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        if depth > MAX_NESTING {
            return Err(too_deep(&name));
        }
        let (doc, mut notes) = crate::variants::read_noted(path, variant)?;
        match doc.kind {
            DocKind::Part if variant.is_some() => Ok(self.keep_part(key, stamp, path, &doc, notes)),
            DocKind::Assembly => {
                let mut sub = Assembly::from_model(&doc.model);
                crate::subasm::posed(&mut sub, values)
                    .map_err(|e| ComponentError(format!("{name} (flexible): {e}")))?;
                let scope = scope_of(&doc.model);
                let built = crate::rebuild::rebuild(
                    &mut sub,
                    &scope,
                    path.parent().unwrap_or(Path::new("")),
                    self,
                    depth + 1,
                );
                notes.extend(built.report.errors);
                Ok(self.keep(key, stamp, built.shape, notes))
            }
            _ => self.shape(path, depth),
        }
    }

    /// A body kept from before, when the file and what code may run are as they were.
    fn kept(&mut self, key: &(PathBuf, String), stamp: SystemTime) -> Option<Option<Shape>> {
        let p = self.posed.get(key)?;
        if p.stamp != stamp || p.epoch != sf_part::code_epoch() {
            return None;
        }
        self.notes = p.notes.clone();
        Some(p.shape.clone())
    }

    fn keep(
        &mut self,
        key: (PathBuf, String),
        stamp: SystemTime,
        shape: Option<Shape>,
        notes: Vec<String>,
    ) -> Option<Shape> {
        self.notes = notes.clone();
        self.posed.insert(
            key,
            Posed {
                stamp,
                epoch: sf_part::code_epoch(),
                shape: shape.clone(),
                notes,
            },
        );
        shape
    }

    /// Build a changed copy of a part and keep its body; a feature that did not build is noted.
    fn keep_part(
        &mut self,
        key: (PathBuf, String),
        stamp: SystemTime,
        path: &Path,
        doc: &Document,
        mut notes: Vec<String>,
    ) -> Option<Shape> {
        let base = path
            .parent()
            .map_or_else(String::new, |p| p.display().to_string());
        let who = sf_part::CodeWho {
            doc: None,
            path: Some(path.to_path_buf()),
            from_disk: true,
        };
        let built = sf_part::rebuild_as(&doc.model, &base, &who);
        notes.extend(built.errors.iter().map(|(_, m)| m.clone()));
        self.work.insert(key.clone(), Rc::new(WorkSet::of(&built)));
        self.keep(key, stamp, built.shape(), notes)
    }

    /// The body of a part built with some of its parameters set to other values (an adaptive
    /// copy, `crate::adaptive`), after its variant when it has one. The file is not changed.
    pub fn shape_adapted(
        &mut self,
        path: &Path,
        variant: Option<&str>,
        params: &serde_json::Map<String, Value>,
    ) -> Result<Option<Shape>, ComponentError> {
        let key = (normalise(path), adapted_key(variant, params));
        let Ok(stamp) = std::fs::metadata(path).and_then(|m| m.modified()) else {
            return Ok(None);
        };
        self.seen.push((key.0.clone(), stamp));
        self.notes.clear();
        if let Some(shape) = self.kept(&key, stamp) {
            return Ok(shape);
        }
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let (mut doc, notes) = crate::variants::read_noted(path, variant)?;
        if doc.kind != DocKind::Part {
            return Err(ComponentError(format!(
                "{name} is not a part: only a part can adapt"
            )));
        }
        set_parameters(&mut doc.model, params)
            .map_err(|e| ComponentError(format!("{name}: {e}")))?;
        Ok(self.keep_part(key, stamp, path, &doc, notes))
    }

    /// Whether the files a part's linked parameters came from are as they were when it was built.
    fn links_fresh(&self, key: &Path) -> bool {
        self.links.get(key).is_none_or(|files| {
            files
                .iter()
                .all(|(f, then)| std::fs::metadata(f).and_then(|m| m.modified()).ok() == *then)
        })
    }

    fn build(&mut self, path: &Path, depth: usize) -> Result<Option<Shape>, ComponentError> {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        if depth > MAX_NESTING {
            return Err(too_deep(&name));
        }
        let doc = read_document(path)?;
        let base = path
            .parent()
            .map_or_else(String::new, |p| p.display().to_string());
        match doc.kind {
            DocKind::Part => {
                // a part placed from a file is code from a file
                let who = sf_part::CodeWho {
                    doc: None,
                    path: Some(path.to_path_buf()),
                    from_disk: true,
                };
                let built = sf_part::rebuild_as(&doc.model, &base, &who);
                // the files its linked parameters came from count as files it depends on
                let stamps: Vec<(PathBuf, Option<SystemTime>)> = built
                    .link_files
                    .iter()
                    .map(|f| {
                        (
                            f.clone(),
                            std::fs::metadata(f).and_then(|m| m.modified()).ok(),
                        )
                    })
                    .collect();
                for (f, t) in &stamps {
                    if let Some(t) = t {
                        self.seen.push((normalise(f), *t));
                    }
                }
                self.links.insert(normalise(path), stamps);
                self.work.insert(
                    (normalise(path), String::new()),
                    Rc::new(WorkSet::of(&built)),
                );
                Ok(built.shape())
            }
            DocKind::Assembly => {
                let mut sub = Assembly::from_model(&doc.model);
                let scope = scope_of(&doc.model);
                let built = crate::rebuild::rebuild(
                    &mut sub,
                    &scope,
                    path.parent().unwrap_or(Path::new("")),
                    self,
                    depth + 1,
                );
                Ok(built.shape)
            }
            other => Err(ComponentError(format!(
                "{name} is a {}, which has no body to place",
                kind_label(other)
            ))),
        }
    }
}

/// Some parameters of a part's model set to numbers (the others are worked out again from them).
pub fn set_parameters(
    model: &mut serde_json::Map<String, Value>,
    params: &serde_json::Map<String, Value>,
) -> Result<(), String> {
    let list = model
        .get("parameters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut t = ParameterTable::from_json(&list);
    for (name, v) in params {
        if !t.contains(name) {
            return Err(format!("it has no parameter `{name}`"));
        }
        let x = v
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or(format!("the value of `{name}` is not a number"))?;
        t.set_expression(name, &format!("{x}"))
            .map_err(|e| format!("`{name}` = {x}: {}", e.0))?;
    }
    t.evaluate_all();
    model.insert("parameters".into(), Value::Array(t.to_json()));
    Ok(())
}
