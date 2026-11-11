//! Pack and Go: a document and everything it needs, copied into one folder, with the paths
//! inside rewritten so the folder opens anywhere.
//!
//! The walk follows references through the documents they name (an assembly of assemblies of
//! parts brings all of them), and copies pictures, bodies and parameter files as they are.
//! Documents are written again (not copied) because their paths change; everything else in them
//! is kept.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use sf_core::command::CommandError;
use sf_core::model::{DocKind, Document};

use crate::paths::{normalise, relative_path};
use crate::refs::{self, resolve, set_slot, slots};
use crate::sforge;

/// What to pack and how.
pub struct Options {
    pub to_folder: PathBuf,
    /// Every file straight into the folder (name clashes get a number), instead of the folders
    /// they came from, below their nearest common folder.
    pub flat: bool,
    /// Only references of these kinds are brought along; the others keep pointing at the
    /// original files. All kinds when `None`.
    pub kinds: Option<Vec<String>>,
    /// Pack although some referenced files are not there (their paths are kept as they were).
    pub allow_missing: bool,
    /// Write into a folder that already has files in it.
    pub overwrite: bool,
    /// The name of the packed document when it has no file of its own.
    pub name: Option<String>,
}

/// One file that went into the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct PackedFile {
    pub source: PathBuf,
    pub packed: PathBuf,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Packed {
    pub document: PathBuf,
    pub files: Vec<PackedFile>,
    pub missing: Vec<String>,
}

enum Node {
    Doc(Box<Document>),
    Raw,
}

fn file_error(what: &str, path: &Path, e: &dyn std::fmt::Display) -> CommandError {
    CommandError::new("file_error", format!("{what} {}: {e}.", path.display()))
}

fn common_folder(paths: &[PathBuf]) -> PathBuf {
    let mut common: Option<Vec<Component>> = None;
    for p in paths {
        let dir: Vec<Component> = p.parent().unwrap_or(Path::new("/")).components().collect();
        common = Some(match common {
            None => dir,
            Some(c) => {
                let n = c.iter().zip(&dir).take_while(|(a, b)| a == b).count();
                c[..n].to_vec()
            }
        });
    }
    common.unwrap_or_default().into_iter().collect()
}

fn unique(taken: &mut HashSet<PathBuf>, folder: &Path, name: &str) -> PathBuf {
    let mut candidate = folder.join(name);
    let mut n = 1;
    while !taken.insert(candidate.clone()) {
        n += 1;
        let p = Path::new(name);
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        candidate = folder.join(format!("{stem}_{n}{ext}"));
    }
    candidate
}

/// Pack `root` (the document as it is in memory; `root_path` is its file, if it has one and
/// `base` the folder its paths are relative to).
pub fn pack(
    root: &Document,
    root_path: Option<&Path>,
    base: &Path,
    opts: &Options,
) -> Result<Packed, CommandError> {
    let included = |kind: &str| {
        opts.kinds
            .as_ref()
            .is_none_or(|k| k.iter().any(|x| x.eq_ignore_ascii_case(kind)))
    };
    let root_name = root_path
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            let n = opts.name.clone().unwrap_or_else(|| "document".to_owned());
            sforge::with_extension(Path::new(&n)).display().to_string()
        });
    // where the root would be on the disk: its own file, or in `base` under its name
    let root_source = root_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| base.join(&root_name));

    // 1. the walk
    let mut nodes: Vec<(PathBuf, Node)> =
        vec![(root_source.clone(), Node::Doc(Box::new(root.clone())))];
    let mut index: HashMap<PathBuf, usize> = HashMap::from([(root_source.clone(), 0)]);
    let mut kinds_of: HashMap<PathBuf, String> = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    let mut queue: VecDeque<usize> = VecDeque::from([0]);
    while let Some(at) = queue.pop_front() {
        let (source, doc_base) = {
            let (src, _) = &nodes[at];
            let b = if at == 0 {
                base.to_path_buf()
            } else {
                src.parent().unwrap_or(Path::new("/")).to_path_buf()
            };
            (src.clone(), b)
        };
        let Node::Doc(doc) = &nodes[at].1 else {
            continue;
        };
        let wanted: Vec<(String, &'static str)> =
            slots(doc).into_iter().map(|s| (s.path, s.kind)).collect();
        let _ = source;
        for (path, kind) in wanted {
            let target = resolve(&doc_base, &path);
            if !included(kind) {
                continue;
            }
            if index.contains_key(&target) {
                continue;
            }
            if !target.is_file() {
                let shown = target.display().to_string();
                if !missing.contains(&shown) {
                    missing.push(shown);
                }
                continue;
            }
            let is_doc = target
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(sforge::EXTENSION));
            let node = if is_doc {
                let d = sforge::read(&target, None).map_err(|e| {
                    CommandError::new("unreadable_file", e.to_string())
                        .with_hint("Fix or replace that file, then pack again.")
                })?;
                Node::Doc(Box::new(d))
            } else {
                Node::Raw
            };
            kinds_of.insert(target.clone(), kind.to_owned());
            index.insert(target.clone(), nodes.len());
            queue.push_back(nodes.len());
            nodes.push((target, node));
        }
    }
    if !missing.is_empty() && !opts.allow_missing {
        return Err(CommandError::new(
            "missing_references",
            format!(
                "{} referenced file{} not found: {}.",
                missing.len(),
                if missing.len() == 1 { " is" } else { "s are" },
                missing.join(", ")
            ),
        )
        .with_hint("Replace them (document.replace_reference), or pack with allow_missing: true to keep those paths as they are.")
        .with_details(serde_json::json!({"missing": missing})));
    }

    // 2. where each file goes
    let folder = normalise(&opts.to_folder);
    let sources: Vec<PathBuf> = nodes.iter().map(|(p, _)| p.clone()).collect();
    let ancestor = common_folder(&sources);
    let mut taken: HashSet<PathBuf> = HashSet::new();
    let mut dest: Vec<PathBuf> = Vec::new();
    for (i, src) in sources.iter().enumerate() {
        let d = if i == 0 && root_path.is_none() {
            unique(&mut taken, &folder, &root_name)
        } else if opts.flat {
            let n = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            unique(&mut taken, &folder, &n)
        } else {
            let rel = relative_path(src, &ancestor);
            let d = folder.join(rel);
            taken.insert(d.clone());
            d
        };
        dest.push(d);
    }
    if let Some(i) = dest.iter().zip(&sources).position(|(d, s)| d == s) {
        return Err(CommandError::new(
            "same_folder",
            format!("Packing there would write over {}.", sources[i].display()),
        )
        .with_hint("Choose a folder that none of the files is in."));
    }
    if !opts.overwrite && std::fs::read_dir(&folder).is_ok_and(|mut d| d.next().is_some()) {
        return Err(CommandError::new(
            "folder_not_empty",
            format!("{} already has files in it.", folder.display()),
        )
        .with_hint("Choose an empty folder, or set overwrite: true."));
    }

    // 3. write
    let mut files = Vec::new();
    for (i, (source, node)) in nodes.iter().enumerate() {
        let to = &dest[i];
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| file_error("Could not make the folder for", to, &e))?;
        }
        match node {
            Node::Raw => {
                std::fs::copy(source, to).map_err(|e| file_error("Could not copy to", to, &e))?;
            }
            Node::Doc(doc) => {
                let mut doc = (**doc).clone();
                let from_base = if i == 0 {
                    base.to_path_buf()
                } else {
                    source.parent().unwrap_or(Path::new("/")).to_path_buf()
                };
                let to_base = to.parent().unwrap_or(Path::new("/")).to_path_buf();
                for slot in slots(&doc) {
                    let target = resolve(&from_base, &slot.path);
                    let written = match index.get(&target) {
                        Some(&k) => relative_path(&dest[k], &to_base),
                        // not brought along: still found where it always was
                        None => target.display().to_string(),
                    };
                    set_slot(&mut doc.model, &slot, &written);
                }
                if doc.kind == DocKind::Assembly {
                    doc.references =
                        crate::paths::rebase_assembly(&mut doc.model, &to_base, &to_base);
                }
                doc.stamp_saved();
                sforge::write(to, &doc).map_err(|e| file_error("Could not write", to, &e))?;
            }
        }
        files.push(PackedFile {
            source: source.clone(),
            packed: to.clone(),
            kind: if i == 0 {
                "document".to_owned()
            } else {
                kinds_of.get(source).cloned().unwrap_or_default()
            },
        });
    }
    Ok(Packed {
        document: dest[0].clone(),
        files,
        missing,
    })
}

/// Same as `refs::written`, for callers that only have the packed pair of paths.
pub fn relative(target: &Path, base: &Path) -> String {
    refs::written(target, base)
}
