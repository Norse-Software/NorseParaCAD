//! Mesh files of an assembly that draw the sculpts: `assembly.export_mesh`.
//!
//! Every visible component is written as it is drawn: the skin of each of its sculpts where the
//! component sits, plus the bodies of the part that no skin covers; a component without sculpts
//! is its solid, meshed. STL and 3MF hold one mesh (their writers know no colours); OBJ and GLB
//! keep each component as an object of its own with a material in its colour.
//!
//! The mass properties and the interference check of an assembly are the solids' and are not
//! touched by any of this.

use std::rc::Rc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_sculpt::export::{ExportError, Material, Mesh, mtl_text, stl_bytes, three_mf_bytes};

use crate::commands::{built, skin_displays};
use crate::rebuild::placed_occurrence;
use crate::skins::ComponentDisplay;

/// The colours bodies get when their part says nothing (the window's palette).
const PALETTE: [[u8; 3]; 6] = [
    [214, 164, 40],
    [60, 140, 200],
    [90, 170, 90],
    [190, 80, 120],
    [150, 150, 60],
    [120, 90, 190],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Format {
    /// Binary STL: one mesh, no colours.
    Stl,
    /// 3MF: one mesh, no colours.
    #[serde(rename = "3mf")]
    ThreeMf,
    /// OBJ and a MTL file next to it: one object and one material for each component.
    Obj,
    /// Binary glTF: one mesh primitive and one material for each component.
    Glb,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    /// The assembly. The active document when left out.
    doc: Option<String>,
    /// The file to write, inside the project folder. The extension is set from `format`.
    path: String,
    /// `stl` (default), `3mf`, `obj` or `glb`.
    format: Option<Format>,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

/// One component as a mesh with its material.
pub struct ComponentMesh {
    pub name: String,
    pub colour: [u8; 3],
    pub mesh: Mesh,
    /// Whether it is drawn from sculpt skins (else from its solid).
    pub skinned: bool,
}

fn push_faces(mesh: &mut Mesh, shape: &Shape) -> Result<(), CommandError> {
    let data = sf_kernel::mesh::mesh_data(shape, None)
        .map_err(|e| CommandError::new("export_failed", e.to_string()))?;
    for f in data.faces.iter().flatten() {
        let base = mesh.points.len() as u32;
        mesh.points
            .extend(f.positions.as_chunks::<3>().0.iter().copied());
        mesh.triangles.extend(
            f.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| [base + t[0], base + t[1], base + t[2]]),
        );
    }
    Ok(())
}

fn push_display(mesh: &mut Mesh, d: &ComponentDisplay) -> Result<(), CommandError> {
    for s in &d.skins {
        let base = mesh.points.len() as u32;
        mesh.points.extend(s.points.iter().copied());
        mesh.triangles.extend(
            s.triangles
                .iter()
                .map(|t| [base + t[0], base + t[1], base + t[2]]),
        );
    }
    if let Some(rest) = &d.rest {
        push_faces(mesh, rest)?;
    }
    Ok(())
}

/// The visible components of an assembly as meshes, each in its colour: the skins where the part
/// has sculpts, the solid where it has none.
pub fn component_meshes(
    session: &mut Session,
    doc: Option<&str>,
) -> Result<Vec<ComponentMesh>, CommandError> {
    let (_, b) = built(session, doc)?;
    let displays: Vec<Rc<ComponentDisplay>> = skin_displays(session, doc)?;
    let mut out = Vec::new();
    for (i, o) in b
        .assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
        .enumerate()
    {
        let Some(shape) = b.rebuild.state(o.id).and_then(|s| s.shape.as_ref()) else {
            continue;
        };
        let mut mesh = Mesh::default();
        let shown = displays.iter().find(|d| d.occurrence == o.id);
        let mut colour = PALETTE[i % PALETTE.len()];
        match shown {
            Some(d) => {
                push_display(&mut mesh, d)?;
                colour = d.colour.unwrap_or(colour);
            }
            None => {
                if let Ok(placed) = placed_occurrence(shape, o) {
                    push_faces(&mut mesh, &placed)?;
                }
            }
        }
        if mesh.triangles.is_empty() {
            continue;
        }
        out.push(ComponentMesh {
            name: o.name.clone(),
            colour,
            mesh,
            skinned: shown.is_some(),
        });
    }
    Ok(out)
}

/// All components in one mesh.
pub fn merged(parts: &[ComponentMesh]) -> Mesh {
    let mut all = Mesh::default();
    for p in parts {
        let base = all.points.len() as u32;
        all.points.extend(p.mesh.points.iter().copied());
        all.triangles.extend(
            p.mesh
                .triangles
                .iter()
                .map(|t| [base + t[0], base + t[1], base + t[2]]),
        );
    }
    all
}

fn material_of(p: &ComponentMesh) -> Material {
    Material {
        name: p
            .name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect(),
        base_color: [
            f64::from(p.colour[0]) / 255.0,
            f64::from(p.colour[1]) / 255.0,
            f64::from(p.colour[2]) / 255.0,
            1.0,
        ],
        metallic: 0.0,
        roughness: 0.6,
    }
}

fn unit_normal(mesh: &Mesh, t: usize) -> [f64; 3] {
    mesh.unit_normal(t).unwrap_or([0.0; 3])
}

/// OBJ text with an object and a material for each component, and the MTL that goes with it.
pub fn obj_files(parts: &[ComponentMesh], mtl_name: &str) -> (String, String) {
    let mut obj = format!("# Norse ParaCAD assembly, millimetres\nmtllib {mtl_name}\n");
    let mut mtl = String::new();
    let (mut v_base, mut n_base) = (1usize, 1usize);
    for p in parts {
        let m = material_of(p);
        mtl.push_str(&mtl_text(&m));
        mtl.push('\n');
        obj.push_str(&format!("o {}\nusemtl {}\n", m.name, m.name));
        for q in &p.mesh.points {
            obj.push_str(&format!("v {} {} {}\n", q[0], q[1], q[2]));
        }
        for t in 0..p.mesh.triangles.len() {
            let n = unit_normal(&p.mesh, t);
            obj.push_str(&format!("vn {} {} {}\n", n[0], n[1], n[2]));
        }
        for (t, tri) in p.mesh.triangles.iter().enumerate() {
            let nn = n_base + t;
            obj.push_str(&format!(
                "f {}//{nn} {}//{nn} {}//{nn}\n",
                tri[0] as usize + v_base,
                tri[1] as usize + v_base,
                tri[2] as usize + v_base,
            ));
        }
        v_base += p.mesh.points.len();
        n_base += p.mesh.triangles.len();
    }
    (obj, mtl)
}

/// Binary glTF with one primitive and one material for each component. Z up in the file's
/// source becomes Y up in glTF and millimetres become metres, as the sculpt writer does.
pub fn glb_components(parts: &[ComponentMesh]) -> Result<Vec<u8>, ExportError> {
    const SCALE: f64 = 0.001;
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut primitives = Vec::new();
    let mut materials = Vec::new();
    for (k, p) in parts.iter().enumerate() {
        if let Err(triangle) = p.mesh.check_indices() {
            return Err(ExportError::BadIndex { triangle });
        }
        let nt = p.mesh.triangles.len();
        let (mut pos, mut nor, mut idx) = (Vec::new(), Vec::new(), Vec::new());
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for t in 0..nt {
            let n = unit_normal(&p.mesh, t);
            let nn = [n[0] as f32, n[2] as f32, (-n[1]) as f32];
            for (c, q) in p.mesh.corners(t).into_iter().enumerate() {
                let g = [
                    (q[0] * SCALE) as f32,
                    (q[2] * SCALE) as f32,
                    (-q[1] * SCALE) as f32,
                ];
                for a in 0..3 {
                    lo[a] = lo[a].min(g[a]);
                    hi[a] = hi[a].max(g[a]);
                    pos.extend_from_slice(&g[a].to_le_bytes());
                    nor.extend_from_slice(&nn[a].to_le_bytes());
                }
                idx.extend_from_slice(&((t * 3 + c) as u32).to_le_bytes());
            }
        }
        let first = views.len();
        for (data, target) in [(&pos, 34962), (&nor, 34962), (&idx, 34963)] {
            views.push(
                json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len(),
                              "target": target}),
            );
            bin.extend_from_slice(data);
        }
        let a = accessors.len();
        accessors.push(
            json!({"bufferView": first, "componentType": 5126, "count": nt * 3,
                              "type": "VEC3", "min": lo, "max": hi}),
        );
        accessors.push(
            json!({"bufferView": first + 1, "componentType": 5126, "count": nt * 3,
                              "type": "VEC3"}),
        );
        accessors.push(
            json!({"bufferView": first + 2, "componentType": 5125, "count": nt * 3,
                              "type": "SCALAR"}),
        );
        let m = material_of(p);
        materials.push(json!({"name": m.name, "pbrMetallicRoughness": {
            "baseColorFactor": m.base_color, "metallicFactor": m.metallic,
            "roughnessFactor": m.roughness}}));
        primitives.push(
            json!({"attributes": {"POSITION": a, "NORMAL": a + 1}, "indices": a + 2,
                               "material": k, "mode": 4}),
        );
    }
    let doc = json!({
        "asset": {"version": "2.0", "generator": "Norse ParaCAD"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": "assembly"}],
        "meshes": [{"primitives": primitives}],
        "materials": materials,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}]
    });
    let mut text = serde_json::to_vec(&doc).map_err(|e| ExportError::Archive(e.to_string()))?;
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = 12 + 8 + text.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&text);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin);
    Ok(out)
}

fn export_error(e: ExportError) -> CommandError {
    CommandError::new("export_failed", format!("{e:?}"))
}

fn file_error(path: &std::path::Path, e: std::io::Error) -> CommandError {
    CommandError::new(
        "file_error",
        format!("could not write {}: {e}", path.display()),
    )
}

fn export_mesh(session: &mut Session, i: ExportInput) -> CommandResult {
    let format = i.format.unwrap_or(Format::Stl);
    let ext = match format {
        Format::Stl => "stl",
        Format::ThreeMf => "3mf",
        Format::Obj => "obj",
        Format::Glb => "glb",
    };
    let target = session.resolve_path(&i.path, true)?.with_extension(ext);
    if target.exists() && !i.overwrite {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", target.display()),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    let parts = component_meshes(session, i.doc.as_deref())?;
    if parts.is_empty() {
        return Err(CommandError::new(
            "nothing_to_export",
            "There is nothing to export: no component is placed, visible and built.",
        )
        .with_hint("Place a component with assembly.place."));
    }
    let mut files = vec![target.clone()];
    match format {
        Format::Stl => {
            let bytes = stl_bytes(&merged(&parts)).map_err(export_error)?;
            std::fs::write(&target, bytes).map_err(|e| file_error(&target, e))?;
        }
        Format::ThreeMf => {
            let bytes = three_mf_bytes(&merged(&parts)).map_err(export_error)?;
            std::fs::write(&target, bytes).map_err(|e| file_error(&target, e))?;
        }
        Format::Glb => {
            let bytes = glb_components(&parts).map_err(export_error)?;
            std::fs::write(&target, bytes).map_err(|e| file_error(&target, e))?;
        }
        Format::Obj => {
            let mtl = target.with_extension("mtl");
            let name = mtl.file_name().map_or_else(
                || "assembly.mtl".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            let (obj, mtl_text) = obj_files(&parts, &name);
            std::fs::write(&target, obj).map_err(|e| file_error(&target, e))?;
            std::fs::write(&mtl, mtl_text).map_err(|e| file_error(&mtl, e))?;
            files.push(mtl);
        }
    }
    let all = merged(&parts);
    let listed: Vec<Value> = parts
        .iter()
        .map(|p| {
            json!({"component": p.name, "vertices": p.mesh.points.len(),
                   "triangles": p.mesh.triangles.len(), "from_sculpt": p.skinned,
                   "colour": p.colour})
        })
        .collect();
    Ok(Output::new(json!({
        "files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>(),
        "format": ext,
        "vertices": all.points.len(),
        "triangles": all.triangles.len(),
        "components": listed,
        "colours_in_file": matches!(format, Format::Obj | Format::Glb),
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add("assembly", "assembly.export_mesh", CommandKind::Session,
        "Write the assembly as a mesh file for printing or other programs: STL, 3MF, OBJ (with a MTL) or GLB. Each visible component is its sculpt skins where its part has sculpts (placed, mirrored copies included), else its solid; OBJ and GLB keep every component as an object with a material in its colour, STL and 3MF are one mesh without colours. Mass and interference checks still use the solids, not the skins. Example: {\"path\":\"dragon.glb\",\"format\":\"glb\"}.",
        export_mesh);
    r.mark_writes_files("assembly.export_mesh");
}
