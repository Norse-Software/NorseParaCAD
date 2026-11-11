//! The commands that only look: list the sculpts, give the evaluated mesh (and write it to a
//! file), and check the mesh for printing.

use super::store::{
    Store, finite3, frame_json, look, mesh_of, positive, rig_for, rig_of_entry, summary,
};
use crate::export::{
    DEFAULT_MIN_WALL, ExportFormat, Material, OverhangOptions, export_all, health, overhangs,
    wall_thickness,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandResult, Output};
use sf_core::session::Session;
use std::path::Path;

/// The wall thickness check sends one ray per triangle against every triangle; above this many
/// triangles it is left out.
pub const THICKNESS_LIMIT: usize = 30_000;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
}

pub fn list(s: &mut Session, i: ListInput) -> CommandResult {
    let (id, store) = {
        let (id, entry) = s.entry(i.doc.as_deref())?;
        (id.to_owned(), Store::read(&entry.doc)?)
    };
    let mut sculpts: Vec<Value> = Vec::new();
    for e in &store.sculpts {
        let rig = rig_of_entry(s, &id, e)?;
        sculpts.push(summary(&e.name, &e.sculpt, &rig));
    }
    Ok(Output::new(
        json!({"count": sculpts.len(), "sculpts": sculpts}),
    ))
}

#[derive(Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Stl,
    #[serde(rename = "3mf")]
    ThreeMf,
    Obj,
    Glb,
}

impl Format {
    fn export(self) -> ExportFormat {
        match self {
            Format::Stl => ExportFormat::Stl,
            Format::ThreeMf => ExportFormat::ThreeMf,
            Format::Obj => ExportFormat::Obj,
            Format::Glb => ExportFormat::Glb,
        }
    }

    fn of_extension(path: &str) -> Option<Format> {
        match Path::new(path)
            .extension()?
            .to_str()?
            .to_ascii_lowercase()
            .as_str()
        {
            "stl" => Some(Format::Stl),
            "3mf" => Some(Format::ThreeMf),
            "obj" => Some(Format::Obj),
            "glb" => Some(Format::Glb),
            _ => None,
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeshInput {
    doc: Option<String>,
    /// The sculpt; the only one of the document when left out.
    sculpt: Option<String>,
    /// Write the mesh to this file (relative to the project folder; inside it). The extension
    /// is set from `format`, and an OBJ also writes a `.mtl` file beside it.
    path: Option<String>,
    /// `stl`, `3mf`, `obj` or `glb`. Taken from the extension of `path` when left out.
    format: Option<Format>,
    /// Also return the points and triangles in the answer (large for a fine skin).
    #[serde(default)]
    include_mesh: bool,
    /// Write over a file that is already there (default false: a file that exists is refused
    /// with the error `file_exists`). An OBJ also counts its `.mtl` file.
    #[serde(default)]
    overwrite: bool,
    /// The look of the surface for OBJ (its .mtl file) and GLB; STL and 3MF carry none. Needs
    /// `path`.
    material: Option<MaterialInput>,
}

/// The material of a written OBJ or GLB; every field is optional.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialInput {
    /// The material name (default `default`).
    name: Option<String>,
    /// Red, green and blue, each from 0 to 1 (default a light grey).
    colour: Option<[f64; 3]>,
    /// From 0 (a plastic or paint) to 1 (a metal); default 0.
    metallic: Option<f64>,
    /// From 0 (a mirror) to 1 (matt); default 0.5.
    roughness: Option<f64>,
}

fn material_of(m: Option<&MaterialInput>) -> Result<Material, CommandError> {
    let mut out = Material::default();
    let Some(m) = m else { return Ok(out) };
    let unit = |what: &str, v: f64| {
        if v.is_finite() && (0.0..=1.0).contains(&v) {
            Ok(v)
        } else {
            Err(CommandError::new(
                "invalid_input",
                format!("`material.{what}` must be from 0 to 1, not {v}."),
            ))
        }
    };
    if let Some(n) = &m.name {
        if n.trim().is_empty() {
            return Err(CommandError::new(
                "invalid_input",
                "`material.name` is empty.",
            ));
        }
        out.name = n.clone();
    }
    if let Some(c) = m.colour {
        for v in c {
            unit("colour", v)?;
        }
        out.base_color = [c[0], c[1], c[2], 1.0];
    }
    if let Some(v) = m.metallic {
        out.metallic = unit("metallic", v)?;
    }
    if let Some(v) = m.roughness {
        out.roughness = unit("roughness", v)?;
    }
    Ok(out)
}

pub fn mesh(s: &mut Session, i: MeshInput) -> CommandResult {
    let rig = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    let s: &Session = s;
    look(s, i.doc.as_deref(), i.sculpt.as_deref(), |e| {
        let m = mesh_of(&e.sculpt, &rig);
        let h = health(&m, tolerance(&m));
        let mut out = json!({
            "sculpt": e.name, "frame": frame_json(&e.sculpt),
            "vertices": m.points.len(), "triangles": m.triangles.len(),
            "volume": m.signed_volume(), "area": m.area(),
            "bbox": m.bounding_box().map(|(lo, hi)| json!({"min": lo, "max": hi})),
            "watertight": h.watertight,
        });
        let mut warnings = Vec::new();
        if i.format.is_some() && i.path.is_none() {
            return Err(CommandError::new(
                "invalid_input",
                "`format` is for writing a file; give a `path` too.",
            ));
        }
        if i.material.is_some() && i.path.is_none() {
            return Err(CommandError::new(
                "invalid_input",
                "`material` is for writing a file; give a `path` too.",
            ));
        }
        if let Some(path) = &i.path {
            let format = i
                .format
                .or_else(|| Format::of_extension(path))
                .ok_or_else(|| {
                    CommandError::new(
                        "invalid_input",
                        "The format of the file is not known.",
                    )
                    .with_hint("Give `format` (stl, 3mf, obj or glb) or a path that ends in .stl, .3mf, .obj or .glb.")
                })?;
            let full = s.resolve_path(path, true)?;
            let material = material_of(i.material.as_ref())?;
            if !i.overwrite {
                let mut targets = vec![full.with_extension(format.export().extension())];
                if format == Format::Obj {
                    targets.push(full.with_extension("mtl"));
                }
                if let Some(t) = targets.iter().find(|t| t.exists()) {
                    return Err(CommandError::new(
                        "file_exists",
                        format!(
                            "The file {} already exists, so it is not overwritten.",
                            t.display()
                        ),
                    )
                    .with_hint("Give `overwrite`: true to replace it, or another `path`."));
                }
            }
            if i.material.is_some() && matches!(format, Format::Stl | Format::ThreeMf) {
                warnings.push(
                    "STL and 3MF carry no material, so `material` was not written. Use obj or glb."
                        .to_owned(),
                );
            }
            if m.triangles.is_empty() {
                return Err(CommandError::new(
                    "empty_mesh",
                    "The sculpt has no triangles, so there is nothing to write.",
                ));
            }
            let written = export_all(&m, &full, format.export(), &material)
                .map_err(|er| CommandError::new("file_error", er.to_string()))?;
            out["files"] = json!(
                written
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
            );
            if !h.watertight {
                warnings.push(format!(
                    "The mesh is not watertight ({} open edges), so it is not fit to print. See sculpt.health.",
                    h.boundary_edges
                ));
            }
        }
        if i.include_mesh {
            out["points"] = json!(m.points);
            out["triangle_indices"] = json!(m.triangles);
        }
        let mut o = Output::new(out);
        o.warnings = warnings;
        Ok(o)
    })
}

fn tolerance(m: &crate::export::Mesh) -> f64 {
    let diag = m.bounding_box().map_or(0.0, |(lo, hi)| {
        (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
    });
    1e-9 * diag.max(1.0)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HealthInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// The thinnest wall that prints, in millimetres (default 1.2).
    min_wall: Option<f64>,
    /// The largest overhang that prints without support, in degrees from the vertical
    /// (default 45).
    max_overhang_angle: Option<f64>,
    /// The direction the print grows in (default `[0, 0, 1]`, Z up).
    build_direction: Option<[f64; 3]>,
}

pub fn health_report(s: &mut Session, i: HealthInput) -> CommandResult {
    let min_wall = match i.min_wall {
        Some(w) => positive("min_wall", w)?,
        None => DEFAULT_MIN_WALL,
    };
    let angle = i.max_overhang_angle.unwrap_or(45.0);
    if !(0.0..=90.0).contains(&angle) {
        return Err(CommandError::new(
            "invalid_input",
            format!("`max_overhang_angle` must be from 0 to 90 degrees, not {angle}."),
        ));
    }
    let up = match i.build_direction {
        Some(d) => {
            let d = finite3("build_direction", d)?;
            if d.iter().all(|x| *x == 0.0) {
                return Err(CommandError::new(
                    "invalid_input",
                    "`build_direction` must not be the zero vector.",
                ));
            }
            d
        }
        None => [0.0, 0.0, 1.0],
    };
    let rig = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    look(s, i.doc.as_deref(), i.sculpt.as_deref(), |e| {
        let m = mesh_of(&e.sculpt, &rig);
        let h = health(&m, tolerance(&m));
        let mut warnings = Vec::new();
        let mut thin_triangles = Value::Null;
        let thickness = if m.triangles.len() <= THICKNESS_LIMIT {
            let t = wall_thickness(&m, min_wall);
            thin_triangles = json!(t.thin);
            json!({"min": t.min, "limit": t.limit, "thin_triangles": t.thin.len()})
        } else {
            warnings.push(format!(
                "The wall thickness check was left out: {} triangles is more than {THICKNESS_LIMIT}. Remesh to a coarser skin to run it.",
                m.triangles.len()
            ));
            Value::Null
        };
        let o = overhangs(
            &m,
            &OverhangOptions {
                build_direction: up,
                max_angle_deg: angle,
                ..OverhangOptions::default()
            },
        );
        let mut out = Output::new(json!({
            "sculpt": e.name,
            "printable": h.printable(),
            "health": {
                "vertices": h.vertex_count, "triangles": h.triangle_count,
                "duplicate_vertices": h.duplicate_vertices,
                "degenerate_triangles": h.degenerate_triangles.len(),
                "boundary_edges": h.boundary_edges,
                "non_manifold_edges": h.non_manifold_edges,
                "inconsistent_edges": h.inconsistent_edges,
                "watertight": h.watertight, "consistent_winding": h.consistent_winding,
                "outward": h.outward, "self_intersections": h.self_intersections,
                "shells": h.shells, "volume": h.volume, "area": h.area,
                "bbox": h.bbox.map(|(lo, hi)| json!({"min": lo, "max": hi})),
            },
            "wall_thickness": thickness,
            "thin_triangles": thin_triangles,
            "overhang_triangles": o.triangles,
            "overhang": {
                "triangles": o.triangles.len(), "area": o.area,
                "max_angle_deg": angle, "build_direction": up,
            },
        }));
        out.warnings = warnings;
        Ok(out)
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HeatInput {
    doc: Option<String>,
    sculpt: Option<String>,
    /// The stretch ratio above which a point is listed (default 1.5). 1 means untouched, 2 means
    /// an edge at the point is twice as long (or half as long) as when the layers were made.
    threshold: Option<f64>,
    /// The most points listed, the hottest first (default 100).
    limit: Option<usize>,
}

pub fn heat(s: &mut Session, i: HeatInput) -> CommandResult {
    let threshold = match i.threshold {
        Some(t) => positive("threshold", t)?,
        None => 1.5,
    };
    let limit = i.limit.unwrap_or(100);
    let rig = rig_for(s, i.doc.as_deref(), i.sculpt.as_deref())?;
    look(s, i.doc.as_deref(), i.sculpt.as_deref(), |e| {
        let ev = crate::eval::evaluated(&e.sculpt, &rig);
        let mut max_ratio: f64 = 1.0;
        let mut sum = 0.0;
        let mut hot: Vec<usize> = Vec::new();
        for (k, &h) in ev.heat.iter().enumerate() {
            max_ratio = max_ratio.max(h);
            sum += h;
            if h > threshold {
                hot.push(k);
            }
        }
        let above = hot.len();
        hot.sort_by(|&a, &b| ev.heat[b].total_cmp(&ev.heat[a]));
        hot.truncate(limit);
        let listed: Vec<Value> = hot
            .iter()
            .map(|&k| {
                json!({
                    "anchor": ev.anchors[k], "ratio": ev.heat[k], "position": ev.points[k],
                })
            })
            .collect();
        Ok(Output::new(json!({
            "sculpt": e.name,
            "summary": {
                "anchors": ev.points.len(), "max_ratio": max_ratio,
                "mean_ratio": if ev.heat.is_empty() { 1.0 } else { sum / ev.heat.len() as f64 },
                "threshold": threshold, "anchors_above": above,
            },
            "above": listed,
            "truncated": above > listed.len(),
        })))
    })
}
