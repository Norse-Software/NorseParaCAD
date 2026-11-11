use std::path::{Component, Path, PathBuf};

use super::Header;
use super::primitive::operation;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};

/// The path as the old program's `os.path.normpath` wrote it: `.` dropped and
/// `..` folded into the part before it, without looking at the disk.
fn normalise(path: &Path) -> PathBuf {
    let mut out: Vec<Component> = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match out.last() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir) => {}
                _ => out.push(c),
            },
            other => out.push(other),
        }
    }
    if out.is_empty() {
        return PathBuf::from(".");
    }
    out.into_iter().collect()
}

/// The file, found beside the part when its path is relative. A STEP file opened
/// as an assembly writes each part's geometry next to the part and names it from
/// there, so the whole folder can be moved or sent without parts losing bodies.
pub(super) fn resolved(path: &str, base_dir: &str) -> PathBuf {
    if path.is_empty() || Path::new(path).is_absolute() || base_dir.is_empty() {
        return PathBuf::from(path);
    }
    normalise(&Path::new(base_dir).join(path))
}

/// A STEP, IGES or BREP body brought in as the base of the model.
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let path = text(f, "path", "");
    if path.is_empty() {
        return fail(format!("{}: no file path", head.name));
    }
    let shape = sf_kernel::io::read_shape(&resolved(&path, &ctx.base_dir))
        .map_err(|e| FeatureError(format!("{}: {e}", head.name)))?;
    ctx.apply(
        shape,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}
