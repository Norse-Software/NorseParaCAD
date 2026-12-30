//! Reference meshes in the window: the Import Mesh dialog (an STL, 3MF or OBJ chosen with Import
//! opens it; it is also the dialog that changes a mesh afterwards), the eye of a mesh in the Model
//! tree, and what the window says about a mesh, which is no solid: a feature is never pointed at
//! one.

use std::path::Path;

use eframe::egui;
use serde_json::{Value, json};
use sf_bridge::meshes::{is_mesh, mesh_id};
use sf_core::units::UnitSystem;

use crate::docs::{Doc, Sel};
use crate::featuredlg::{FieldKind, FieldSpec, Spec, Target};
use crate::shell::Shell;

/// The title of the dialog, and the name its tip is found by.
pub const DIALOG: &str = "Import Mesh";

/// The tips of the dialog, its fields and the eye.
pub const TIP_KEYS: [&str; 6] = [
    DIALOG,
    EYE,
    "field:mesh.path",
    "field:mesh.unit",
    "field:mesh.scale",
    "field:mesh.place",
];

const EYE: &str = "tree:Mesh eye";

const UNIT: &[(&str, &str)] = &[
    ("file", "As the file says (STL and OBJ: mm)"),
    ("mm", "Millimetres"),
    ("cm", "Centimetres"),
    ("m", "Metres"),
    ("inch", "Inches"),
    ("foot", "Feet"),
    ("micron", "Microns"),
];

const PLACE: &[(&str, &str)] = &[
    ("as_is", "Where the file has it"),
    ("centre", "Its middle on the origin"),
    ("ground", "Standing on the XY plane, in the middle"),
];

const fn f(key: &'static str, label: &'static str, kind: FieldKind) -> FieldSpec {
    FieldSpec {
        key,
        label,
        kind,
        when: None,
        and: None,
        required: false,
    }
}

pub const MESH_SPECS: &[Spec] = &[Spec {
    button: DIALOG,
    feature_type: "mesh",
    command: "feature.add_mesh",
    fixed: &[],
    fields: &[
        FieldSpec {
            required: true,
            ..f("path", "Mesh file", FieldKind::Text)
        },
        f("unit", "Unit of the file", FieldKind::Choice(UNIT)),
        f("scale", "Scale", FieldKind::Expr("1")),
        f("place", "Place", FieldKind::Choice(PLACE)),
        f("rx", "Turn about X (degrees)", FieldKind::Expr("0")),
        f("ry", "Turn about Y (degrees)", FieldKind::Expr("0")),
        f("rz", "Turn about Z (degrees)", FieldKind::Expr("0")),
        f("dx", "Shift in X (mm)", FieldKind::Expr("0")),
        f("dy", "Shift in Y (mm)", FieldKind::Expr("0")),
        f("dz", "Shift in Z (mm)", FieldKind::Expr("0")),
    ],
    target: Target::Part,
}];

impl Shell {
    /// A file was chosen with Import: a mesh opens the dialog, as its unit and place are to be
    /// chosen. False for any other file.
    pub(crate) fn mesh_file_picked(&mut self, path: &Path) -> bool {
        if sf_io::meshfile::MeshKind::of(path).is_none() {
            return false;
        }
        if self.feature_dialog_open(DIALOG)
            && let Some(d) = &mut self.dialog
        {
            d.values
                .insert("path".to_owned(), json!(path.display().to_string()));
            self.status = format!("{DIALOG}: choose the unit and the place, then OK");
        }
        true
    }
}

/// The body of the view that draws the mesh of a feature. None while it draws nothing (it is
/// suppressed, or does not build).
pub fn body_of(doc: &Doc, feature: &sf_bridge::FeatureRow) -> Option<u32> {
    (feature.kind == "mesh")
        .then(|| mesh_id(feature.id))
        .flatten()
        .filter(|id| doc.body(*id).is_some())
}

/// The eye of a mesh in the tree: whether it was clicked.
pub fn eye(ui: &mut egui::Ui, doc: &Doc, name: &str, body: u32) -> bool {
    crate::treeeyes::eye(ui, EYE, "mesh", name, !doc.hidden.contains(&body)).clicked()
}

/// What a click on a mesh says besides its name.
pub fn selected_words(sel: &Sel) -> &'static str {
    if is_mesh(sel.0) {
        " (a reference mesh, not a solid: features cannot use it)"
    } else {
        ""
    }
}

/// What the bridge said about the mesh a body of the view draws (`MeshBody::summary`).
fn facts(doc: &Doc, body: u32) -> Option<&Value> {
    doc.features
        .iter()
        .find(|f| f.kind == "mesh" && mesh_id(f.id) == Some(body))
        .and_then(|f| f.outline.as_ref()?.get("mesh"))
}

/// The rows of the Properties panel for a selected mesh, after its size. None for a solid.
pub fn rows(doc: &Doc, body: u32) -> Vec<(String, String)> {
    let Some(m) = facts(doc, body) else {
        return Vec::new();
    };
    let system = doc.system();
    let mut out = vec![("Kind".to_owned(), "reference mesh, not a solid".to_owned())];
    if let Some(a) = m["area"].as_f64() {
        out.push(("Area".to_owned(), system.area(a)));
    }
    out.push((
        "Volume".to_owned(),
        match m["volume"].as_f64() {
            Some(v) => system.volume(v, 1),
            None => format!(
                "none: the mesh is not closed ({} open edges)",
                m["open_edges"].as_u64().unwrap_or(0) + m["bad_edges"].as_u64().unwrap_or(0)
            ),
        },
    ));
    out
}

/// The status line after a mesh was brought in.
pub fn brought_in(r: &Value) -> String {
    let m = &r["mesh"];
    let size: Vec<String> = (0..3)
        .filter_map(|k| {
            let d = m["bbox"]["max"][k].as_f64()? - m["bbox"]["min"][k].as_f64()?;
            Some(format!("{d:.2}"))
        })
        .collect();
    format!(
        "Brought in the mesh {}: {} triangles, {} mm",
        r["name"].as_str().unwrap_or(""),
        m["triangles"].as_u64().unwrap_or(0),
        size.join(" x ")
    )
}

/// The first mesh in an answer of `part.measure` for a part without solids.
pub fn measured(r: &Value, system: UnitSystem) -> Option<String> {
    let m = r["meshes"].get(0)?;
    let name = m["name"].as_str().unwrap_or("Mesh");
    let area = system.area(m["area"].as_f64()?);
    Some(match m["volume"].as_f64() {
        Some(v) => format!(
            "{name} (reference mesh): volume {}, area {area}",
            system.volume(v, 1)
        ),
        None => format!("{name} (reference mesh): area {area}, no volume: it is not closed"),
    })
}
