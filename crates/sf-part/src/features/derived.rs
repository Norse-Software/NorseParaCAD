//! Derived part: the bodies of another part file, scaled and mirrored, kept up to date with that
//! file. The feature keeps the path of the source, a fingerprint of the file (hash and time) and
//! the last result it read (the bodies as BREP text), so a source that has gone missing, or that
//! is only to be read on demand, leaves the part as it was.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sf_core::model::DocKind;

use super::Header;
use super::import_shape::resolved;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};
use crate::planes::standard_planes;

/// How deep parts may be derived from parts that are derived from parts.
const MAX_DEPTH: usize = 6;

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// What was read of a source file.
pub(crate) struct Stamp {
    pub hash: String,
    pub mtime: u64,
}

/// FNV-1a over the bytes: a fingerprint to tell a changed file from an unchanged one.
fn fingerprint(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The hash and the time of a file, or why it cannot be read.
pub(crate) fn stamp(path: &Path) -> Result<Stamp, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mtime = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    Ok(Stamp {
        hash: fingerprint(&bytes),
        mtime,
    })
}

fn read_document(path: &Path) -> Result<sf_core::model::Document, String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == sf_io::sforge::EXTENSION {
        sf_io::sforge::read(path, None).map_err(|e| e.to_string())
    } else if sf_io::legacy::LEGACY_EXTENSIONS.contains(&ext.as_str()) {
        sf_io::legacy::read(path)
            .map(|f| f.document)
            .map_err(|e| e.to_string())
    } else {
        Err(format!(
            "{} is not a Norse ParaCAD part file",
            path.display()
        ))
    }
}

/// What a source part says about itself, for the commands.
pub(crate) struct SourceRead {
    /// Name and BREP text of each body.
    pub bodies: Vec<(String, String)>,
    /// Name, value (as text) and unit of each parameter.
    pub parameters: Vec<(String, String, String)>,
}

/// The source part built: its bodies as BREP text.
pub(crate) fn read_source(path: &Path) -> Result<SourceRead, String> {
    let depth = DEPTH.with(Cell::get);
    if depth >= MAX_DEPTH {
        return Err(format!(
            "parts are derived from parts more than {MAX_DEPTH} deep - check for a part that is derived from itself"
        ));
    }
    let doc = read_document(path)?;
    if doc.kind != DocKind::Part {
        return Err(format!(
            "{} is a {}, not a part",
            path.display(),
            doc.kind.as_str()
        ));
    }
    let base = path
        .parent()
        .map_or_else(String::new, |p| p.display().to_string());
    let who = crate::CodeWho {
        doc: None,
        path: Some(path.to_path_buf()),
        from_disk: true,
    };
    DEPTH.with(|d| d.set(depth + 1));
    let built = crate::rebuild_as(&doc.model, &base, &who);
    DEPTH.with(|d| d.set(depth));
    let mut bodies = Vec::new();
    for b in built.bodies.iter().filter(|b| b.valid()) {
        let brep = b.shape.to_brep().map_err(|e| e.to_string())?;
        bodies.push((b.name.clone(), brep));
    }
    if bodies.is_empty() {
        return Err(format!("{} has no body", path.display()));
    }
    let mut table = doc.parameters();
    table.evaluate_all();
    let parameters = table
        .iter()
        .map(|p| {
            (
                p.name.clone(),
                sf_core::params::py_float_repr(p.value),
                p.unit.clone(),
            )
        })
        .collect();
    Ok(SourceRead { bodies, parameters })
}

/// The cache as the feature keeps it.
pub(crate) fn cache_json(bodies: &[(String, String)]) -> Value {
    Value::Array(
        bodies
            .iter()
            .map(|(n, b)| json!({"name": n, "brep": b}))
            .collect(),
    )
}

fn cached(f: &Fields) -> Vec<(String, String)> {
    f.get("cache")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    Some((
                        e.get("name")?.as_str()?.to_owned(),
                        e.get("brep")?.as_str()?.to_owned(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn source_path(f: &Fields, base_dir: &str) -> PathBuf {
    resolved(&text(f, "source", ""), base_dir)
}

/// The file a source path means, relative paths from the folder the part is saved in.
pub(crate) fn resolve(given: &str, base_dir: &str) -> PathBuf {
    resolved(given, base_dir)
}

fn factor(ctx: &BuildContext, f: &Fields, key: &str, fallback: f64, name: &str) -> Built<f64> {
    let t = text(f, key, "");
    let v = if t.is_empty() {
        fallback
    } else {
        ctx.evaluate(&t, &format!("{name} {key}"))?
    };
    if !(v > 0.0 && v.is_finite()) {
        return fail(format!(
            "{name}: the scale must be above zero (use the mirror setting to flip a part)"
        ));
    }
    Ok(v)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let given = text(f, "source", "");
    if given.is_empty() {
        return fail(format!("{name}: no source part"));
    }
    let path = source_path(f, &ctx.base_dir);
    let have = cached(f);
    let stored_hash = text(f, "source_hash", "");
    let auto = flag(f, "auto_refresh", true);

    // the source as the file says now, or the last result when the file is not there
    let bodies: Vec<(String, String)> = match stamp(&path) {
        Err(why) => {
            if have.is_empty() {
                return fail(format!("{name}: the source part cannot be read: {why}"));
            }
            ctx.log.push(format!(
                "{name}: the source part {given} is missing - keeping the last result"
            ));
            have
        }
        Ok(now) => {
            let unchanged = now.hash == stored_hash && !have.is_empty();
            if unchanged {
                have
            } else if !auto && !have.is_empty() {
                ctx.log.push(format!(
                    "{name}: the source part {given} has changed - use Refresh to read it again"
                ));
                have
            } else {
                match read_source(&path) {
                    Ok(src) => {
                        for (pointer, value) in [
                            ("/source_hash", json!(now.hash)),
                            ("/source_mtime", json!(now.mtime)),
                            ("/cache", cache_json(&src.bodies)),
                        ] {
                            ctx.ref_updates.push(crate::RefUpdate {
                                feature: head.id,
                                pointer: pointer.to_owned(),
                                value,
                            });
                        }
                        src.bodies
                    }
                    Err(why) if !have.is_empty() => {
                        ctx.log.push(format!(
                            "{name}: the source part cannot be built ({why}) - keeping the last result"
                        ));
                        have
                    }
                    Err(why) => return fail(format!("{name}: {why}")),
                }
            }
        }
    };

    let uniform = factor(ctx, f, "scale", 1.0, name)?;
    let factors = [
        factor(ctx, f, "scale_x", uniform, name)?,
        factor(ctx, f, "scale_y", uniform, name)?,
        factor(ctx, f, "scale_z", uniform, name)?,
    ];
    let mirror = text(f, "mirror", "none");
    let plane = match mirror.as_str() {
        "none" | "" => None,
        other => Some(
            standard_planes()
                .get(other)
                .cloned()
                .filter(|_| matches!(other, "XY" | "XZ" | "YZ"))
                .ok_or_else(|| {
                    FeatureError(format!(
                        "{name}: unknown mirror plane `{other}`; use none, XY, XZ or YZ"
                    ))
                })?,
        ),
    };
    let many = bodies.len() > 1;
    for (i, (_, brep)) in bodies.iter().enumerate() {
        let mut shape =
            sf_kernel::Shape::from_brep(brep).map_err(|e| FeatureError(format!("{name}: {e}")))?;
        if factors.iter().any(|k| (k - 1.0).abs() > 1e-12) {
            shape = sf_kernel::surface::scale_axes(&shape, factors, [0.0; 3])
                .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        }
        if let Some(p) = &plane {
            shape = sf_kernel::mirror(&shape, p.origin, p.normal, p.xdir)
                .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        }
        let body_name = if many {
            format!("{name} {}", i + 1)
        } else {
            name.to_owned()
        };
        ctx.apply(shape, Operation::NewBody, head.id, "", &body_name)?;
    }
    Ok(())
}
