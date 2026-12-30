//! Files of the solids for other programs, from the File tab: a part as a mesh
//! (`part.export_mesh`: STL, binary or text, or 3MF) at a quality the person picks, checked
//! closed before it is said to be; and an assembly as STEP (`assembly.export_step`): a product
//! structure, each distinct part once and every instance a placement of it.
//!
//! Both live here because this crate already sees the part rebuild, the assembly rebuild and
//! the mesh writers of the sculpt crate.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_core::units::LengthUnit;
use sf_kernel::Shape;
use sf_kernel::products::{StepUnit, StepWriter, Transform};
use sf_sculpt::export::{
    Mesh, drop_degenerate, stl_ascii, stl_bytes, three_mf_bytes, weld_vertices,
};

use crate::commands::built;

// ------------------------------------------------------------------ quality

/// How closely the triangles follow the surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// 0.1 mm from the surface (at least a thousandth of the largest side): small files.
    Coarse,
    /// 0.025 mm (at least a quarter of a thousandth of the largest side).
    #[default]
    Normal,
    /// 0.005 mm (at least five hundred-thousandths of the largest side): large files.
    Fine,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Coarse, Quality::Normal, Quality::Fine];

    pub fn key(self) -> &'static str {
        match self {
            Quality::Coarse => "coarse",
            Quality::Normal => "normal",
            Quality::Fine => "fine",
        }
    }

    /// As the dialog names it.
    pub fn name(self) -> &'static str {
        match self {
            Quality::Coarse => "Coarse",
            Quality::Normal => "Normal",
            Quality::Fine => "Fine",
        }
    }

    /// The largest distance from the surface, in millimetres, for a body whose largest side is
    /// `size` millimetres. A floor relative to the size keeps a big part from millions of
    /// triangles nobody asked for.
    pub fn deflection(self, size: f64) -> f64 {
        let (mm, rel) = match self {
            Quality::Coarse => (0.1, 1e-3),
            Quality::Normal => (0.025, 2.5e-4),
            Quality::Fine => (0.005, 5e-5),
        };
        f64::max(mm, rel * size.max(0.0))
    }
}

/// The mesh formats a part is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MeshFormat {
    /// STL: binary unless `ascii` is set. STL has no unit; the numbers are millimetres.
    #[default]
    Stl,
    /// 3MF: one mesh object, in millimetres (the file says so).
    #[serde(rename = "3mf")]
    ThreeMf,
}

impl MeshFormat {
    pub fn extension(self) -> &'static str {
        match self {
            MeshFormat::Stl => "stl",
            MeshFormat::ThreeMf => "3mf",
        }
    }
}

// ------------------------------------------------------------------ meshes

/// Whether every edge of a welded mesh is used by exactly two triangles, once each way: a
/// closed, consistently wound surface. Returns the open (one triangle) and the bad (three or
/// more, or twice the same way) edge counts.
pub fn closed_check(m: &Mesh) -> (usize, usize) {
    let mut uses: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
    for t in &m.triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let e = uses.entry((a.min(b), a.max(b))).or_default();
            if a < b {
                e.0 += 1;
            } else {
                e.1 += 1;
            }
        }
    }
    let mut open = 0;
    let mut bad = 0;
    for &(f, r) in uses.values() {
        match (f, r) {
            (1, 1) => {}
            (1, 0) | (0, 1) => open += 1,
            _ => bad += 1,
        }
    }
    (open, bad)
}

/// A body as a closed triangle mesh at `deflection` millimetres. The body is copied first, so
/// the mesh is made at exactly that quality (the shape drawn in the window keeps its own) and
/// the corners the faces share are welded into one point.
pub fn body_mesh(shape: &Shape, deflection: f64) -> Result<Mesh, CommandError> {
    let fail = |e: sf_kernel::KernelError| CommandError::new("mesh_failed", e.to_string());
    let fresh = sf_kernel::products::mirrored_copy(shape, &Transform::IDENTITY).map_err(fail)?;
    let data = sf_kernel::mesh::mesh_data(&fresh, Some(deflection)).map_err(fail)?;
    if let Some(i) = data.faces.iter().position(Option::is_none) {
        return Err(CommandError::new(
            "mesh_failed",
            format!("Face {} would not make triangles.", i + 1),
        )
        .with_hint("Try another quality, or check the part with Inspect > Check Geometry."));
    }
    let mut raw = Mesh::default();
    for f in data.faces.iter().flatten() {
        let base = raw.points.len() as u32;
        raw.points
            .extend(f.positions.as_chunks::<3>().0.iter().copied());
        raw.triangles.extend(
            f.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| [base + t[0], base + t[1], base + t[2]]),
        );
    }
    let diag = raw.bounding_box().map_or(0.0, |(lo, hi)| {
        (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
    });
    let w = weld_vertices(&raw, 1e-7 * diag.max(1.0));
    Ok(drop_degenerate(&w, 0.0))
}

fn largest_side(shape: &Shape) -> f64 {
    shape.bounding_box().ok().flatten().map_or(0.0, |bb| {
        (0..3).map(|k| bb.max[k] - bb.min[k]).fold(0.0, f64::max)
    })
}

fn with_extension(mut p: PathBuf, wanted: &[&str]) -> PathBuf {
    let ok = p
        .extension()
        .is_some_and(|e| wanted.iter().any(|w| e.eq_ignore_ascii_case(w)));
    if !ok {
        let mut t = p.into_os_string();
        t.push(".");
        t.push(wanted[0]);
        p = t.into();
    }
    p
}

fn target(s: &Session, path: &str, ext: &[&str], overwrite: bool) -> Result<PathBuf, CommandError> {
    let p = with_extension(s.resolve_path(path, true)?, ext);
    if p.exists() && !overwrite {
        return Err(
            CommandError::new("file_exists", format!("{} already exists.", p.display()))
                .with_hint("Choose another name, or set overwrite: true."),
        );
    }
    Ok(p)
}

/// A file that could not be written: what failed, which file, what to do (`sf_io::exportfmt`).
fn file_error(what: &str, path: &std::path::Path, e: &std::io::Error) -> CommandError {
    sf_io::exportfmt::write_failure(what, path, e)
}

/// What a document is called: its file's name, else its title, else its id.
fn doc_name(s: &Session, id: &str) -> String {
    let Ok((_, entry)) = s.entry(Some(id)) else {
        return id.to_owned();
    };
    if let Some(p) = &entry.path {
        let stem = sf_kernel::products::stem(&p.display().to_string());
        if !stem.is_empty() {
            return stem;
        }
    }
    entry
        .doc
        .model
        .get("title")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty())
        .map_or_else(|| id.to_owned(), str::to_owned)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MeshInput {
    /// The part. The active document when left out.
    doc: Option<String>,
    /// Only this body, by name. All the bodies, in one file, when left out.
    body: Option<String>,
    /// Where to write it. The extension of the format is added when the name has none.
    path: String,
    /// `stl` (default) or `3mf`.
    format: Option<MeshFormat>,
    /// STL as text instead of binary (bigger files; some older programs want it).
    #[serde(default)]
    ascii: bool,
    /// `coarse`, `normal` (default) or `fine`.
    quality: Option<Quality>,
    /// The largest distance, in millimetres, the triangles may stray from the surface, 0.001 to
    /// 5. Takes the place of `quality` when given.
    tolerance: Option<f64>,
    /// 3MF only: the unit the file says its numbers are in (`mm` default, `cm`, `m`, `inch`,
    /// `ft`, `micron`). The part is the same size; only the numbers and the unit word change.
    units: Option<String>,
    /// 3MF only: the colour of the object, `#rrggbb`. STL cannot hold a colour.
    colour: Option<String>,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

fn export_mesh(s: &mut Session, i: MeshInput) -> CommandResult {
    let format = i.format.unwrap_or_default();
    let quality = i.quality.unwrap_or_default();
    let path = target(s, &i.path, &[format.extension()], i.overwrite)?;
    let what = match format {
        MeshFormat::Stl => "STL",
        MeshFormat::ThreeMf => "3MF",
    };
    sf_io::exportfmt::check_destination(what, &path)?;
    let unit3 = match i.units.as_deref() {
        None => sf_io::exportfmt::ThreeMfUnit::Millimeter,
        Some(t) => {
            let u = sf_io::exportfmt::ThreeMfUnit::parse(t).ok_or_else(|| {
                CommandError::new("invalid_input", format!("`{t}` is not a unit."))
                    .with_hint("Use mm, cm, m, inch, ft or micron.")
            })?;
            if format == MeshFormat::Stl && u != sf_io::exportfmt::ThreeMfUnit::Millimeter {
                return Err(CommandError::new(
                    "unsupported_option",
                    "STL has no unit, so `units` cannot be set for it: the numbers are millimetres.",
                )
                .with_hint("Write a 3MF (format: 3mf) to give the file a unit."));
            }
            u
        }
    };
    if i.colour.is_some() && format == MeshFormat::Stl {
        return Err(
            CommandError::new("unsupported_option", "STL cannot hold a colour.")
                .with_hint("Write a 3MF (format: 3mf) to give the file a colour."),
        );
    }
    if let Some(t) = i.tolerance
        && !(0.001..=5.0).contains(&t)
    {
        return Err(CommandError::new(
            "invalid_input",
            format!("`tolerance` {t} mm is outside 0.001 to 5 mm."),
        )
        .with_hint("A smaller number gives more triangles. Use quality coarse, normal or fine for the usual choices."));
    }
    let (id, r) = sf_part::commands::rebuilt(s, i.doc.as_deref())?;
    let bodies: Vec<&sf_part::Body> = r
        .bodies
        .iter()
        .filter(|b| b.valid() && i.body.as_deref().is_none_or(|n| n == b.name))
        .collect();
    // the reference meshes go out as they came in: their own triangles, where they stand
    let meshes: Vec<(&str, &sf_part::meshref::Placed)> = r
        .meshes
        .iter()
        .filter(|m| i.body.as_deref().is_none_or(|n| n == m.name))
        .filter_map(|m| Some((m.name.as_str(), &**m.placed()?)))
        .collect();
    if bodies.is_empty() && meshes.is_empty() {
        return Err(sf_io::exportfmt::nothing_to_write(
            what,
            &match i.body.as_deref() {
                Some(n) => format!("the part has no body named `{n}` with a solid."),
                None => "the part has no body with a solid.".to_owned(),
            },
            "Add a feature that makes a solid first, or name a body that exists.",
        ));
    }
    let mut all = Mesh::default();
    let (mut open, mut bad) = (0, 0);
    let (mut solid_volume, mut deflection) = (0.0, 0.0f64);
    let mut per_body = Vec::new();
    for b in &bodies {
        let d = i
            .tolerance
            .unwrap_or_else(|| quality.deflection(largest_side(&b.shape)));
        deflection = deflection.max(d);
        let m = body_mesh(&b.shape, d)?;
        let (o, x) = closed_check(&m);
        open += o;
        bad += x;
        let v = b.shape.properties().map_or(0.0, |p| p.volume);
        solid_volume += v;
        per_body.push(json!({"name": b.name, "triangles": m.triangles.len(),
            "closed": o == 0 && x == 0, "volume_mesh": m.signed_volume(), "volume_solid": v}));
        let base = all.points.len() as u32;
        all.points.extend(m.points.iter().copied());
        all.triangles.extend(
            m.triangles
                .iter()
                .map(|t| [base + t[0], base + t[1], base + t[2]]),
        );
    }
    for (mesh_name, p) in meshes {
        let c = p.data.check();
        open += c.open_edges;
        bad += c.bad_edges;
        per_body.push(
            json!({"name": mesh_name, "kind": "reference_mesh", "triangles": p.triangles().len(),
            "closed": c.closed(), "volume_mesh": p.volume()}),
        );
        let base = all.points.len() as u32;
        all.points.extend(p.points.iter().copied());
        all.triangles
            .extend(p.triangles().iter().map(|t| t.map(|i| base + i)));
    }
    let name = doc_name(s, &id);
    let failed = |e: sf_sculpt::export::ExportError| {
        CommandError::new(
            "export_failed",
            format!("Could not make the {what} file: {e}"),
        )
        .with_hint("Check the part with Inspect > Check Geometry, or try another quality.")
    };
    let bytes = match format {
        MeshFormat::Stl if i.ascii => stl_ascii(&all, &name)
            .map(String::into_bytes)
            .map_err(failed)?,
        MeshFormat::Stl => stl_bytes(&all).map_err(failed)?,
        MeshFormat::ThreeMf if i.units.is_some() || i.colour.is_some() => {
            sf_io::exportfmt::three_mf(
                &all.points,
                &all.triangles,
                unit3,
                i.colour.as_deref(),
                &name,
            )?
        }
        MeshFormat::ThreeMf => three_mf_bytes(&all).map_err(failed)?,
    };
    std::fs::write(&path, bytes).map_err(|e| file_error(what, &path, &e))?;
    Ok(Output::new(json!({
        "doc": id, "path": path.display().to_string(), "format": format.extension(),
        "ascii": i.ascii && format == MeshFormat::Stl, "quality": quality.key(),
        "deflection_mm": deflection, "triangles": all.triangles.len(),
        "bodies": per_body, "watertight": open == 0 && bad == 0,
        "open_edges": open, "bad_edges": bad,
        "volume_mesh": all.signed_volume(), "volume_solid": solid_volume,
        "unit": if format == MeshFormat::ThreeMf { unit3.attribute() } else { "mm" },
        "colour": i.colour,
    })))
}

// ------------------------------------------------------------------ STEP of an assembly

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StepInput {
    /// The assembly. The active document when left out.
    doc: Option<String>,
    /// Where to write it. `.step` is added if the name has no `.step` or `.stp`.
    path: String,
    /// `mm` or `inch`. The document's own unit when left out.
    units: Option<String>,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

/// The rotation of a placement (axis times angle, radians) as a 3 x 3 matrix, row by row.
fn rotation_matrix(r: [f64; 3]) -> [f64; 9] {
    let theta = r.iter().map(|c| c * c).sum::<f64>().sqrt();
    if theta < 1e-12 {
        return Transform::IDENTITY.matrix;
    }
    let [x, y, z] = r.map(|c| c / theta);
    let (s, c) = theta.sin_cos();
    let t = 1.0 - c;
    [
        t * x * x + c,
        t * x * y - s * z,
        t * x * z + s * y,
        t * x * y + s * z,
        t * y * y + c,
        t * y * z - s * x,
        t * x * z - s * y,
        t * y * z + s * x,
        t * z * z + c,
    ]
}

fn hex(c: Option<[u8; 3]>) -> String {
    c.map_or_else(String::new, |[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
}

/// The unit a STEP file of this document is written in, by the `units` asked for, else the
/// document's own.
pub fn step_unit(asked: Option<&str>, document: &str) -> Result<StepUnit, CommandError> {
    let unit = match asked {
        Some(t) => LengthUnit::parse(t).ok_or_else(|| {
            CommandError::new("invalid_input", format!("`{t}` is not a unit."))
                .with_hint("Use mm or inch.")
        })?,
        None => LengthUnit::of(document),
    };
    // a STEP file is written in millimetres or inches (a foot document gets inches)
    Ok(if unit.export_inch() {
        StepUnit::Inch
    } else {
        StepUnit::Millimetre
    })
}

fn export_step(s: &mut Session, i: StepInput) -> CommandResult {
    let path = target(s, &i.path, &["step", "stp"], i.overwrite)?;
    sf_io::exportfmt::check_destination("STEP", &path)?;
    let (id, b) = built(s, i.doc.as_deref())?;
    let unit = step_unit(i.units.as_deref(), &s.entry(Some(&id))?.1.doc.units)?;
    let colours: HashMap<String, Option<[u8; 3]>> = crate::commands::placed_colours(s, Some(&id))?
        .into_iter()
        .collect();
    let kernel = |e: sf_kernel::KernelError| CommandError::new("export_failed", e.to_string());
    let mut w = StepWriter::new().map_err(kernel)?;
    let top = w.assembly(&doc_name(s, &id)).map_err(kernel)?;
    // one product for each distinct shape: the same file placed twice is written once
    let mut products: HashMap<u64, usize> = HashMap::new();
    let (mut instances, mut solids, mut volume) = (0usize, 0usize, 0.0);
    let mut left_out = Vec::new();
    let mut mirrored = 0usize;
    for o in b
        .assembly
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
    {
        let Some(shape) = b.rebuild.state(o.id).and_then(|st| st.shape.as_ref()) else {
            left_out.push(o.name.clone());
            continue;
        };
        // a mirrored instance is a mirrored copy: a part of its own (STEP places rigidly)
        let mask = o.reflect();
        let mut body = shape.clone();
        for (k, flip) in mask.iter().enumerate() {
            if *flip {
                let mut normal = [0.0; 3];
                normal[k] = 1.0;
                let mut xdir = [0.0; 3];
                xdir[(k + 1) % 3] = 1.0;
                body = sf_kernel::mirror(&body, [0.0; 3], normal, xdir).map_err(kernel)?;
            }
        }
        if mask.iter().any(|f| *f) {
            mirrored += 1;
        }
        let colour = hex(colours.get(&o.name).copied().flatten());
        let file = crate::rebuild::component_path(o, &b.base)
            .map_or_else(|| o.reference.path.clone(), |p| p.display().to_string());
        let variant = crate::variants::variant_of(o);
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            body.to_brep().map_err(kernel)?.hash(&mut h);
            colour.hash(&mut h);
            variant.hash(&mut h);
            h.finish()
        };
        let product = match products.get(&key) {
            Some(&p) => p,
            None => {
                let mut name = sf_kernel::products::stem(&file);
                if name.is_empty() {
                    name = o.name.clone();
                }
                if let Some(v) = &variant {
                    name.push_str(&format!(" [{v}]"));
                }
                if mask.iter().any(|f| *f) {
                    name.push_str(" (mirrored)");
                }
                let p = w.part(&body, &name, &colour).map_err(kernel)?;
                products.insert(key, p);
                p
            }
        };
        let placement = Transform {
            matrix: rotation_matrix(o.placement.rotation),
            translation: o.placement.position,
            ..Transform::IDENTITY
        };
        w.component(top, product, &placement, &o.name)
            .map_err(kernel)?;
        instances += 1;
        solids += body.count(sf_kernel::Kind::Solid);
        volume += body.properties().map_or(0.0, |p| p.volume);
    }
    if instances == 0 {
        return Err(sf_io::exportfmt::nothing_to_write(
            "STEP",
            "the assembly has no component with a solid.",
            "Place a part first, and make sure it is not suppressed or hidden.",
        ));
    }
    w.write(&path, unit).map_err(|e| {
        sf_io::exportfmt::write_failure("STEP", &path, &std::io::Error::other(e.to_string()))
    })?;
    Ok(Output::new(json!({
        "doc": id, "path": path.display().to_string(), "structure": "assembly",
        "products": products.len(), "instances": instances, "solids": solids,
        "volume": volume, "mirrored": mirrored, "left_out": left_out,
        "units": match unit { StepUnit::Inch => "inch", StepUnit::Millimetre => "mm" },
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add("part", "part.export_mesh", CommandKind::Session,
        "Write the part's solids, and its reference meshes (feature.add_mesh) as they stand, as a mesh for printing or another program: STL (binary, or text with ascii: true) or 3MF, at quality coarse, normal or fine. Each body is meshed on its own and checked closed; the answer gives the triangle count, whether the mesh is watertight, and its volume beside the solid's. STL has no unit: the numbers are millimetres.",
        export_mesh);
    r.mark_writes_files("part.export_mesh");
    r.add("assembly", "assembly.export_step", CommandKind::Session,
        "Write the assembly as a STEP file with its product structure: each distinct part once (with its name and colour), every visible component an instance of it with its placement (NEXT_ASSEMBLY_USAGE_OCCURRENCE). A sub-assembly is written as one part holding its solids; a mirrored component as a mirrored copy. In the document's unit unless units is given.",
        export_step);
    r.mark_writes_files("assembly.export_step");
}
