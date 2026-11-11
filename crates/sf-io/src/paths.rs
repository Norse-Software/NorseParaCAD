//! Paths in documents: tidied without looking at the disk, made relative to a folder, and
//! carried to another folder when a document that refers to files is saved somewhere else.

use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value, json};

/// `os.path.normpath`: `.` and `..` folded away, without looking at the disk.
pub fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

fn absolute(path: &Path) -> PathBuf {
    normalise(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// The path from the folder `base` to `target`, written with `/` so a project folder can be
/// moved as a unit.
pub fn relative_path(target: &Path, base: &Path) -> String {
    let (t, b) = (absolute(target), absolute(base));
    let (tc, bc): (Vec<_>, Vec<_>) = (t.components().collect(), b.components().collect());
    let common = tc.iter().zip(&bc).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = bc[common..].iter().map(|_| "..".to_owned()).collect();
    parts.extend(
        tc[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    parts.join("/")
}

fn rebase_path(path: &str, old_base: &Path, new_base: &Path) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let p = Path::new(path);
    let target = if p.is_absolute() {
        normalise(p)
    } else {
        normalise(&absolute(old_base).join(p))
    };
    Some(relative_path(&target, new_base))
}

fn rebase_list(list: Option<&mut Value>, key_path: &[&str], old_base: &Path, new_base: &Path) {
    let Some(items) = list.and_then(Value::as_array_mut) else {
        return;
    };
    let pointer = format!("/{}", key_path.join("/"));
    for item in items {
        if let Some(slot) = item.pointer_mut(&pointer)
            && let Some(p) = slot.as_str()
            && let Some(rebased) = rebase_path(p, old_base, new_base)
        {
            *slot = json!(rebased);
        }
    }
}

/// An assembly saved in another folder: every file it places is found from there by the same
/// way, so no link is broken by saving it somewhere else. The references the manifest keeps
/// are brought up to date too.
pub fn rebase_assembly(
    model: &mut Map<String, Value>,
    old_base: &Path,
    new_base: &Path,
) -> Vec<Value> {
    if absolute(old_base) != absolute(new_base) {
        rebase_list(
            model.get_mut("occurrences"),
            &["ref", "path"],
            old_base,
            new_base,
        );
        rebase_list(model.get_mut("components"), &["path"], old_base, new_base);
    }
    model
        .get("occurrences")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|o| {
                    let r = o.get("ref");
                    let text = |k: &str| {
                        r.and_then(|r| r.get(k))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned()
                    };
                    json!({"path": text("path"), "name": text("name")})
                })
                .collect()
        })
        .unwrap_or_default()
}
