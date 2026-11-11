//! Bodies loaded from referenced files, kept until the file changes.
//!
//! An assembly refers to parts on disk rather than copying them, and is rebuilt often
//! enough that building each part from its features every time would make it unusable. The
//! cache is keyed on the path and the file's modification time, which is what makes the link
//! live: a part edited elsewhere comes through on the next rebuild without anything having
//! to notice that it changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;
use sf_core::model::{DocKind, Document};
use sf_core::params::ParameterTable;
use sf_io::{legacy, sforge};
use sf_kernel::Shape;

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

#[derive(Default)]
pub struct Library {
    cache: HashMap<PathBuf, (SystemTime, u64, Option<Shape>)>,
    /// Flexible copies of sub-assemblies: by file and the joint values they stand at.
    posed: HashMap<(PathBuf, String), (SystemTime, u64, Option<Shape>)>,
    /// Every file asked for since the last `take_seen`, with the time stamp it had.
    seen: Vec<(PathBuf, SystemTime)>,
    /// The files a part's linked parameters were read from, with their time stamps when the part
    /// was built: a part is built again when one of them has changed.
    links: HashMap<PathBuf, Vec<(PathBuf, Option<SystemTime>)>>,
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

    /// Forget one file, or all of them.
    pub fn forget(&mut self, path: Option<&Path>) {
        match path {
            Some(p) => {
                let key = normalise(p);
                self.posed.retain(|(k, _), _| *k != key);
                self.cache.remove(&key);
            }
            None => {
                self.cache.clear();
                self.posed.clear();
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
    /// Or, with `variant`, the body of a part built as that variant of its family table (F13.7).
    pub fn shape_posed(
        &mut self,
        path: &Path,
        depth: usize,
        values: &serde_json::Map<String, Value>,
        variant: Option<&str>,
    ) -> Result<Option<Shape>, ComponentError> {
        if values.is_empty() && variant.is_none() {
            return self.shape(path, depth);
        }
        let key = (
            normalise(path),
            serde_json::json!({"values": values, "variant": variant}).to_string(),
        );
        let Ok(stamp) = std::fs::metadata(path).and_then(|m| m.modified()) else {
            return Ok(None);
        };
        self.seen.push((key.0.clone(), stamp));
        let epoch = sf_part::code_epoch();
        if let Some((t, e, shape)) = self.posed.get(&key)
            && *t == stamp
            && *e == epoch
        {
            return Ok(shape.clone());
        }
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut doc = read_document(path)?;
        if let Some(v) = variant {
            if doc.kind != DocKind::Part {
                return Err(ComponentError(format!(
                    "{name} is not a part: only a part has variants"
                )));
            }
            sf_part::commands::family::apply_variant(&mut doc.model, v)
                .map_err(|e| ComponentError(format!("{name}: {e}")))?;
            let base = path
                .parent()
                .map_or_else(String::new, |p| p.display().to_string());
            let who = sf_part::CodeWho {
                doc: None,
                path: Some(path.to_path_buf()),
                from_disk: true,
            };
            let shape = sf_part::rebuild_as(&doc.model, &base, &who).shape();
            self.posed.insert(key, (stamp, epoch, shape.clone()));
            return Ok(shape);
        }
        if doc.kind != DocKind::Assembly {
            return self.shape(path, depth);
        }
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
        self.posed.insert(key, (stamp, epoch, built.shape.clone()));
        Ok(built.shape)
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
            return Err(ComponentError(format!(
                "{name} is nested more than {MAX_NESTING} assemblies deep - check for a component that places itself"
            )));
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
