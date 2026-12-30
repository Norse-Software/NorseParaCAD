//! The threads a placed component's file says it has: those that are noted on a plain round face
//! (a cosmetic thread, with its place), and those that are cut as geometry (their size only). Read
//! once and kept until the file changes. `crate::bolt_hole` reads holes with it, and
//! `crate::interference` tells a thread in its hole from a collision with it.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use serde_json::{Map, Value};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;
use sf_part::cosmetic::CosmeticThread;

use crate::library::MAX_NESTING;
use crate::model::{Assembly, Occurrence};
use crate::pattern::flipped;

/// A thread cut as geometry: its size, and whether it is in a hole when the file says so.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CutThread {
    pub designation: String,
    /// `None`: a thread feature on a face, which may be a shaft or a hole.
    pub internal: Option<bool>,
    pub left_hand: bool,
    pub starts: u32,
}

/// What a file says about its threads, in its own coordinates, and the material it names.
#[derive(Debug, Clone, Default)]
pub(crate) struct PartThreads {
    pub noted: Vec<CosmeticThread>,
    pub cut: Vec<CutThread>,
    pub material: String,
    /// The files of the components of a sub-assembly it was read from too.
    files: Vec<(std::path::PathBuf, SystemTime)>,
}

/// What was read, by the file and what it is built as, with the file's time stamp and what code
/// might run then.
#[derive(Default)]
struct Cache(HashMap<String, (SystemTime, u64, Rc<PartThreads>)>);

fn stamp_of(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The threads of a component's file, built as the component is placed.
pub(crate) fn of(session: &mut Session, o: &Occurrence, path: &Path) -> Rc<PartThreads> {
    read(session, o, path, 0)
}

fn read(session: &mut Session, o: &Occurrence, path: &Path, depth: usize) -> Rc<PartThreads> {
    let variant = crate::variants::variant_of(o);
    let adapted = crate::adaptive::values_of(o);
    let key = format!(
        "{}|{}|{}",
        path.display(),
        variant.as_deref().unwrap_or(""),
        Value::Object(adapted.clone())
    );
    let Some(stamp) = stamp_of(path) else {
        return Rc::default();
    };
    let epoch = sf_part::code_epoch();
    if let Some((s, e, t)) = session.ext::<Cache>().0.get(&key)
        && *s == stamp
        && *e == epoch
        && t.files.iter().all(|(f, then)| stamp_of(f) == Some(*then))
    {
        return Rc::clone(t);
    }
    let mut out = PartThreads::default();
    if let Ok(mut doc) = crate::variants::read_variant(path, variant.as_deref()) {
        match doc.kind {
            DocKind::Part => {
                if !adapted.is_empty() {
                    let _ = crate::library::set_parameters(&mut doc.model, &adapted);
                }
                of_part(&doc, path, &mut out);
            }
            DocKind::Assembly if depth < MAX_NESTING => {
                of_assembly(session, &doc, path, depth, &mut out);
            }
            _ => {}
        }
    }
    let out = Rc::new(out);
    session
        .ext::<Cache>()
        .0
        .insert(key, (stamp, epoch, Rc::clone(&out)));
    out
}

fn of_part(doc: &Document, path: &Path, out: &mut PartThreads) {
    out.material = doc
        .model
        .get("material")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    out.cut = cut_threads(&doc.model);
    if !sf_part::cosmetic::may_have(&doc.model) {
        return;
    }
    let base = path
        .parent()
        .map_or_else(String::new, |p| p.display().to_string());
    let who = sf_part::CodeWho {
        doc: None,
        path: Some(path.to_path_buf()),
        from_disk: true,
    };
    let built = sf_part::rebuild_as(&doc.model, &base, &who);
    out.noted = sf_part::cosmetic::of_rebuilt(&built)
        .into_iter()
        .map(|(_, t)| t)
        .filter(|t| t.length > 0.0)
        .collect();
}

/// The threads of a sub-assembly are those of its components, where they stand in it.
fn of_assembly(
    session: &mut Session,
    doc: &Document,
    path: &Path,
    depth: usize,
    out: &mut PartThreads,
) {
    let sub = Assembly::from_model(&doc.model);
    let base = path.parent().unwrap_or(Path::new("")).to_path_buf();
    for o in sub
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
    {
        let Some(file) = crate::rebuild::component_path(o, &base) else {
            continue;
        };
        if let Some(t) = stamp_of(&file) {
            out.files.push((file.clone(), t));
        }
        let inner = read(session, o, &file, depth + 1);
        out.files.extend(inner.files.iter().cloned());
        for c in &inner.cut {
            if !out.cut.contains(c) {
                out.cut.push(c.clone());
            }
        }
        out.noted.extend(inner.noted.iter().map(|t| CosmeticThread {
            start: o.placement.apply_point(flipped(t.start, o.reflect())),
            axis: o.placement.apply_direction(flipped(t.axis, o.reflect())),
            ..t.clone()
        }));
    }
}

/// The threads the features of a part cut as geometry.
fn cut_threads(model: &Map<String, Value>) -> Vec<CutThread> {
    let mut out: Vec<CutThread> = Vec::new();
    for f in model
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let internal = match f["type"].as_str().unwrap_or("") {
            "thread" => None,
            "hole" if f["purpose"] == "tapped" => Some(true),
            _ => continue,
        };
        let size = f["standard"].as_str().unwrap_or("").trim();
        if f["suppressed"] == true || f["modelled"] != true || size.is_empty() {
            continue;
        }
        let t = CutThread {
            designation: size.to_owned(),
            internal,
            left_hand: f["left_hand"] == true,
            starts: starts_of(&f["starts"]),
        };
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The number of starts as a feature keeps it (a number, or the text of one).
fn starts_of(v: &Value) -> u32 {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .map_or(1, |n: f64| n.max(1.0) as u32)
}
