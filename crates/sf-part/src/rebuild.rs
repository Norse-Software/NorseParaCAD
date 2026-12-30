//! Walking the feature list.

use serde_json::{Map, Value};
use sf_core::params::{ParameterTable, py_str};
use sf_sketch::{Plane, Sketch};

use indexmap::IndexMap;

use crate::context::{Body, BuildContext, RefUpdate};
use crate::features::{self, Header, KNOWN_TYPES};

/// What a rebuild produced.
pub struct Rebuilt {
    pub bodies: Vec<Body>,
    /// The reference meshes, which are not solids (see [`crate::meshref`]).
    pub meshes: Vec<crate::meshref::MeshBody>,
    /// The sketches as solved, by feature id.
    pub sketches: IndexMap<i64, Sketch>,
    /// The sketches in space as solved, by feature id.
    pub space_sketches: IndexMap<i64, sf_sketch::SpaceSketch>,
    pub planes: IndexMap<String, Plane>,
    /// Work axes, work points and coordinate systems, by name.
    pub work: crate::workgeo::WorkGeo,
    /// `(feature id, message)` for each feature that failed; id -1 is a
    /// parameter.
    pub errors: Vec<(i64, String)>,
    pub log: Vec<String>,
    /// What features worked out while they built, by feature id (weld volumes, a frame's cut list).
    pub reports: Vec<(i64, Value)>,
    /// What the references that were found again now say, to be written back into the
    /// features that hold them (only those found with confidence).
    pub ref_updates: Vec<RefUpdate>,
    /// The files linked parameters were read from (shared parameter files, spreadsheets).
    pub link_files: Vec<std::path::PathBuf>,
    /// Which feature made each face and which last changed it, when it was kept (see
    /// [`rebuild_with_lineage`]; a part with a pattern of faces keeps it anyway).
    pub lineage: Option<crate::context::Lineage>,
    /// What the ordinary features did to a sheet-metal part, for its flat pattern.
    pub(crate) sheet_log: features::sheet_flat::SheetLog,
}

impl Rebuilt {
    /// Everything in the part as one shape: a single body as itself, several as a
    /// compound. `None` when there is nothing.
    pub fn shape(&self) -> Option<sf_kernel::Shape> {
        let live: Vec<&Body> = self.bodies.iter().filter(|b| b.valid()).collect();
        match live.len() {
            0 => None,
            1 => Some(live[0].shape.clone()),
            _ => Some(sf_kernel::compound(
                &live.iter().map(|b| &b.shape).collect::<Vec<_>>(),
            )),
        }
    }
}

/// Rebuild a part from its model: the object a part file keeps under `model`,
/// with `parameters` and `features` in it. Features after `rollback` are not
/// built; suppressed ones are skipped.
pub fn rebuild(model: &Map<String, Value>, base_dir: &str) -> Rebuilt {
    rebuild_as(model, base_dir, &crate::CodeWho::default())
}

/// Rebuild, saying whose the code in it is.
pub fn rebuild_as(model: &Map<String, Value>, base_dir: &str, who: &crate::CodeWho) -> Rebuilt {
    rebuild_inner(model, base_dir, who, false)
}

/// Rebuild and keep, face by face, which feature made each face and which last changed it.
pub fn rebuild_with_lineage(
    model: &Map<String, Value>,
    base_dir: &str,
    who: &crate::CodeWho,
) -> Rebuilt {
    rebuild_inner(model, base_dir, who, true)
}

/// Whether a feature is a pattern of the features that made some faces: those need to know which
/// feature made each face.
fn wants_lineage(f: &Map<String, Value>) -> bool {
    f.get("type").and_then(Value::as_str) == Some("pattern")
        && f.get("refs")
            .and_then(Value::as_array)
            .is_some_and(|l| !l.is_empty())
}

fn rebuild_inner(
    model: &Map<String, Value>,
    base_dir: &str,
    who: &crate::CodeWho,
    lineage: bool,
) -> Rebuilt {
    let list = model
        .get("parameters")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut params = ParameterTable::from_json(list);
    // parameters read from a file are read again: the part follows the file
    let links = params.refresh_links(std::path::Path::new(base_dir));
    params.evaluate_all();

    let mut ctx = BuildContext::new(params.scope());
    ctx.log.extend(links.notes.iter().cloned());
    ctx.base_dir = base_dir.to_owned();
    ctx.who = who.clone();
    let mut errors: Vec<(i64, String)> = Vec::new();

    let empty = Vec::new();
    // a type this program never knew was dropped when the file was opened
    let features: Vec<&Map<String, Value>> = model
        .get("features")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .iter()
        .filter_map(Value::as_object)
        .filter(|f| {
            f.get("type")
                .and_then(Value::as_str)
                .is_some_and(|t| KNOWN_TYPES.contains(&t))
        })
        .collect();
    ctx.track_lineage = lineage || features.iter().any(|f| wants_lineage(f));
    let limit = model
        .get("rollback")
        .and_then(Value::as_i64)
        .map_or(features.len(), |n| usize::try_from(n).unwrap_or(0));

    for (i, f) in features.iter().enumerate() {
        if i >= limit
            || f.get("suppressed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            continue;
        }
        let kind = f.get("type").and_then(Value::as_str).unwrap_or("");
        let id = f.get("id").and_then(Value::as_i64).unwrap_or(0);
        let name = f.get("name").map_or_else(|| kind.to_owned(), py_str);
        let head = Header { id, name: &name };
        ctx.names.insert(id, (name.clone(), kind.to_owned()));
        let sheet_before = features::sheet_flat::before(&ctx, kind);
        if let Err(e) = features::build(kind, &head, f, &mut ctx) {
            errors.push((id, e.0));
        }
        features::sheet_flat::after(&mut ctx, id, &name, kind, sheet_before);
        if let Err(e) = ctx.note_lineage(id) {
            // from here on it would be guessed: better not known than wrong
            ctx.log.push(format!(
                "{name}: which feature made each face is not known from here on: {e}"
            ));
            ctx.track_lineage = false;
            ctx.lineage = None;
        }
    }
    for text in params.errors() {
        errors.push((-1, format!("parameter {text}")));
    }
    Rebuilt {
        bodies: ctx.bodies,
        meshes: ctx.meshes,
        sketches: ctx.sketches,
        space_sketches: ctx.space_sketches,
        planes: ctx.planes,
        work: ctx.work,
        errors,
        log: ctx.log,
        reports: ctx.reports,
        ref_updates: ctx.ref_updates,
        link_files: links.files,
        lineage: ctx.lineage,
        sheet_log: ctx.sheet_log,
    }
}
