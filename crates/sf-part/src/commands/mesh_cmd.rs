//! `feature.add_mesh` brings an STL, 3MF or OBJ in as a reference mesh; `part.meshes` measures
//! the meshes of a part.

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_io::meshfile;

use super::add::{AddInput, add};
use super::fields::FeatureFields;
use super::state::{feature_id, features, part_id, rebuilt};
use super::types::Expr;
use crate::meshref::{self, MeshBody, MeshData};

/// The unit the numbers of a mesh file are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum MeshUnit {
    /// What the file says. An STL or OBJ does not say: millimetres.
    #[default]
    File,
    Mm,
    Cm,
    M,
    Inch,
    Foot,
    Micron,
}

/// Where the mesh is put before it is shifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeshPlace {
    /// Where the file has it.
    #[default]
    AsIs,
    /// The middle of its box on the origin.
    Centre,
    /// The middle of its box over the origin and its lowest point at Z = 0.
    Ground,
}

/// A triangle mesh from an STL, 3MF or OBJ file, kept in the part as a reference: shown, picked,
/// measured, cut in the section view and exported, but not a solid. It is made larger (`unit`,
/// `scale`), turned about X, Y and Z, put to rest (`place`) and shifted, in that order.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshFields {
    /// The file (.stl, .3mf or .obj), relative to the project folder. Its triangles are kept in
    /// the part, so the file is not needed afterwards; the part remembers only its name.
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub unit: MeshUnit,
    /// Times as large, besides the unit. Above zero.
    #[serde(default = "one")]
    pub scale: Expr,
    #[serde(default)]
    pub place: MeshPlace,
    /// Shift along X, in millimetres, after everything else.
    #[serde(default = "zero")]
    pub dx: Expr,
    /// Shift along Y.
    #[serde(default = "zero")]
    pub dy: Expr,
    /// Shift along Z.
    #[serde(default = "zero")]
    pub dz: Expr,
    /// Turn about the X axis, in degrees. A mesh made with Y up stands up with 90.
    #[serde(default = "zero")]
    pub rx: Expr,
    /// Turn about the Y axis, after X.
    #[serde(default = "zero")]
    pub ry: Expr,
    /// Turn about the Z axis, after X and Y.
    #[serde(default = "zero")]
    pub rz: Expr,
    /// Put there by the reader: the key of the triangles, and the unit the file says.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    mesh: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    file_unit: Option<String>,
}

fn one() -> Expr {
    Expr::of("1")
}

fn zero() -> Expr {
    Expr::of("0")
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

impl FeatureFields for MeshFields {
    const TYPE: &'static str = "mesh";
    const NAME: &'static str = "Mesh";

    /// The file's name without its extension.
    fn base_name(&self) -> String {
        let stem: String = Path::new(&self.path)
            .file_stem()
            .map(|s| s.to_string_lossy().trim().chars().take(60).collect())
            .unwrap_or_default();
        if stem.is_empty() {
            Self::NAME.to_owned()
        } else {
            stem
        }
    }
}

/// What a file gave: the key its triangles are kept by, its unit, and what the reader had to say.
struct Brought {
    key: String,
    unit: &'static str,
    warnings: Vec<String>,
}

/// Read a file and keep its triangles in the document.
fn bring_in(s: &mut Session, doc: &str, path: &str) -> Result<Brought, CommandError> {
    let full = s.resolve_path(path, false)?;
    let mut file = meshfile::read(&full).map_err(|e| e.command_error(&full))?;
    let warnings = std::mem::take(&mut file.warnings);
    let unit = file.unit.map_or("mm", |u| u.attribute());
    let key = meshref::keep(s.document_mut(Some(doc))?, MeshData::of(file)).map_err(|e| {
        CommandError::new("bad_mesh_data", format!("The mesh cannot be kept: {e}."))
            .with_hint("The member `extra/meshes.json` of the part file is damaged, or was written by a newer version.")
    })?;
    Ok(Brought {
        key,
        unit,
        warnings,
    })
}

fn add_mesh(s: &mut Session, mut i: AddInput<MeshFields>) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    // (before the document changes: the rebuild that is remembered is of the document as it was)
    let (_, before) = rebuilt(s, Some(&doc))?;
    let brought = bring_in(s, &doc, &i.fields.path)?;
    if i.name.is_none() {
        // a mesh is called what its feature is, and a name should mean one thing in the part
        let base = i.fields.base_name();
        if before.bodies.iter().any(|b| b.name == base) {
            i.name = Some(format!("{base} mesh"));
        }
    }
    let unit = i.fields.unit;
    i.fields.path = file_name(&i.fields.path);
    i.fields.mesh = Some(brought.key);
    i.fields.file_unit = Some(brought.unit.to_owned());
    let mut out = add(s, i)?;
    let id = out.value["feature"].as_i64().unwrap_or(0);
    let built = super::state::rebuilt_now(s, &doc)?;
    let Some(m) = built.meshes.iter().find(|m| m.feature == id) else {
        let why = super::state::feature_error(&built, id).unwrap_or_else(|| {
            "The mesh would come after the point the part is rolled back to.".to_owned()
        });
        return Err(CommandError::new("mesh_not_placed", why)
            .with_hint("Nothing was added. Give another unit, scale, place or index."));
    };
    out.value["mesh"] = m.summary();
    out.value["file_unit"] = json!(brought.unit);
    for w in brought.warnings.into_iter().chain(doubts(m, unit)) {
        out = out.with_warning(w);
    }
    Ok(out)
}

/// What a person should know about a mesh that was let in.
fn doubts(m: &MeshBody, unit: MeshUnit) -> Vec<String> {
    let mut out = Vec::new();
    let Some(p) = m.placed() else { return out };
    let c = p.data.check();
    if !c.closed() {
        out.push(format!(
            "{} is not closed ({} open and {} badly joined edge(s)), so it has no volume; it can still be shown, measured by box and area, and exported.",
            m.name, c.open_edges, c.bad_edges
        ));
    } else if c.inside_out() {
        out.push(format!(
            "{} is inside out: its triangles face inwards. The volume is given as if they did not.",
            m.name
        ));
    }
    let size = (0..3).map(|k| p.max[k] - p.min[k]).fold(0.0, f64::max);
    if unit == MeshUnit::File && !(0.5..=20_000.0).contains(&size) {
        out.push(format!(
            "{} is {size:.4} mm across: check that `unit` is the one the file was made in.",
            m.name
        ));
    }
    out
}

/// `feature.update` on a mesh with a `path`: the file is read in place of the one before. Gives
/// what the feature is to remember, and what the reader had to say.
pub(super) fn replace(
    s: &mut Session,
    doc: &str,
    set: &mut Map<String, Value>,
) -> Result<(Map<String, Value>, Vec<String>), CommandError> {
    let mut remember = Map::new();
    let path = match set.remove("path") {
        None => return Ok((remember, Vec::new())),
        Some(Value::String(path)) => path,
        Some(_) => return Err(CommandError::new("invalid_input", "`path` must be text.")),
    };
    let brought = bring_in(s, doc, &path)?;
    remember.insert("path".into(), json!(file_name(&path)));
    remember.insert("mesh".into(), json!(brought.key));
    remember.insert("file_unit".into(), json!(brought.unit));
    Ok((remember, brought.warnings))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MeshesInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

fn meshes(s: &mut Session, i: MeshesInput) -> CommandResult {
    let (id, built) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let list: Vec<Value> = built
        .meshes
        .iter()
        .map(|m| {
            let mut v = m.summary();
            if let Some(f) = features(&entry.doc.model)
                .iter()
                .find(|f| feature_id(f) == m.feature)
            {
                for key in ["path", "unit", "file_unit", "scale", "place"] {
                    v[key] = f.get(key).cloned().unwrap_or(Value::Null);
                }
            }
            v
        })
        .collect();
    let errors: Vec<Value> = features(&entry.doc.model)
        .iter()
        .filter(|f| f["type"] == "mesh")
        .filter_map(|f| {
            let e = super::state::feature_error(&built, feature_id(f))?;
            Some(json!({"feature": feature_id(f), "message": e}))
        })
        .collect();
    Ok(Output::new(
        json!({"doc": id, "length_unit": "mm", "meshes": list, "errors": errors}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        "part",
        "feature.add_mesh",
        CommandKind::Write,
        &format!(
            "Bring an STL (binary or text), 3MF or OBJ file in as a reference mesh: triangles to look at, pick, measure (box, area, and volume when the mesh is closed), cut in the section view and write out again with part.export_mesh. It is not a solid: fillets, booleans and other features cannot use it, STEP does not hold it, and holes in it are not mended. `unit` says what the numbers of the file are (file: what a 3MF says, millimetres for STL and OBJ), `scale` makes it larger or smaller, `rx`, `ry`, `rz` turn it, `place` as_is, centre or ground puts it to rest, and `dx`, `dy`, `dz` shift it. A 3MF comes in with all the objects of its build where they stand; colours and materials are not read. The triangles are kept in the part, so the file may be moved or deleted. Limits: {} triangles, files of {} MB, 3MF contents of {} MB. Example: {{\"path\": \"scan.stl\", \"unit\": \"inch\", \"place\": \"ground\"}}",
            meshfile::MAX_TRIANGLES,
            meshfile::MAX_FILE_BYTES / (1024 * 1024),
            meshfile::MAX_UNPACKED_BYTES / (1024 * 1024),
        ),
        add_mesh,
    );
    r.add(
        "part",
        "part.meshes",
        CommandKind::Read,
        "List the reference meshes of a part (feature.add_mesh): the file each came from, triangles and points, the objects in it, box (mm), area (mm2), whether it is closed, how many edges are open or badly joined, and the volume (mm3) when it is closed.",
        meshes,
    );
}
