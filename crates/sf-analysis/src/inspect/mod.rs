//! Shape analysis of the part in front (Inspect tab): **draft** (the angle of every face to a
//! pull direction), **curvature** (Gaussian, mean and the sharpest radius, and the normals a zebra
//! overlay needs), the **smallest radius** of the part and the **wall thickness** (rays cast inward
//! from the tessellated surface). None of them changes the document: they are read-only
//! commands (`inspect.draft`, `inspect.curvature`, `inspect.min_radius`, `inspect.thickness`),
//! so there is nothing to undo, and the window of the same names does exactly what an agent can.
//!
//! The work is done on the kernel's tessellation with the surface parameters of its nodes
//! ([`sf_kernel::Shape::uv_meshes`]): the normal at a node is the face's exact outward normal
//! and the curvature is the face's own ([`sf_kernel::Shape::face_curvature`]); only the wall
//! thickness is a sampling check on the triangles.
//!
//! The pure parts ([`draft`], [`ray`]) know nothing of the kernel and are tested on their own.

pub mod commands;
pub mod curve;
pub mod draft;
pub mod ray;
pub mod thickness;

use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_kernel::{Shape, SurfaceType, UvMesh};
use sf_part::commands::{PartShape, part_id, rebuilt};

pub type V3 = [f64; 3];

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// The vector scaled to length 1, or None if it has no length.
pub fn unit(a: V3) -> Option<V3> {
    let l = len(a);
    (l > 1e-12 && l.is_finite()).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// The most nodes a body may have for an analysis that asks the kernel about each one (a flat
/// face costs one question); more is refused with a message, unless the caller raises it.
pub const DEFAULT_MAX_NODES: usize = 60_000;
/// What `max_nodes` may be raised to.
pub const HARD_MAX_NODES: usize = 400_000;

pub fn kernel(e: sf_kernel::KernelError) -> CommandError {
    CommandError::new(
        "kernel_error",
        format!("The geometry kernel failed: {}", e.0),
    )
}

pub fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

pub fn round(x: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    let r = (x * k).round() / k;
    if r == 0.0 { 0.0 } else { r }
}

pub fn p3(p: V3) -> Value {
    json!([round(p[0], 4), round(p[1], 4), round(p[2], 4)])
}

/// A JSON number rounded to 6 places, or null when it is not finite.
pub fn num(x: f64) -> Value {
    if x.is_finite() {
        json!(round(x, 6))
    } else {
        Value::Null
    }
}

/// One face of the part with its tessellation.
pub struct FaceSurf {
    pub shape: Shape,
    pub kind: SurfaceType,
    /// The name of the body the face is in.
    pub body: Option<String>,
    /// None: the face would not mesh.
    pub uv: Option<UvMesh>,
}

/// The part's faces, in the numbering of `model.faces`, with their tessellation.
pub struct Surface {
    pub id: String,
    pub faces: Vec<FaceSurf>,
    /// The bodies, in order, with where their faces start and end.
    pub bodies: Vec<(String, std::ops::Range<usize>)>,
    /// The deflection of the tessellation (mm): how far a facet may stray from the surface.
    pub deflection: f64,
    pub part: PartShape,
}

/// Rebuild the part (the cached rebuild) and tessellate it.
pub fn prepare(s: &mut Session, doc: Option<&str>) -> Result<Surface, CommandError> {
    let id = part_id(s, doc)?;
    let (_, built) = rebuilt(s, Some(&id))?;
    let Some(part) = PartShape::new(&built)? else {
        return Err(
            CommandError::new("no_body", "The part has no body to analyse.")
                .with_hint("Make the part first."),
        );
    };
    let meshes = part.shape.uv_meshes(None).map_err(kernel)?;
    let deflection = sf_kernel::mesh::deflection(&part.shape);
    let ranges = part.body_ranges();
    let mut faces = Vec::new();
    for (i, (shape, uv)) in part.face_pool.iter().zip(meshes).enumerate() {
        faces.push(FaceSurf {
            kind: shape.surface_type().map_err(kernel)?,
            body: part.face_body(i).map(str::to_owned),
            shape: shape.clone(),
            uv,
        });
    }
    let bodies = match ranges {
        Some(r) => built
            .bodies
            .iter()
            .filter(|b| b.valid())
            .zip(r)
            .map(|(b, (f, _))| (b.name.clone(), f))
            .collect(),
        None => vec![("Part".to_owned(), 0..faces.len())],
    };
    Ok(Surface {
        id,
        faces,
        bodies,
        deflection,
        part,
    })
}

impl Surface {
    /// How many nodes the kernel would be asked about (flat faces count one each).
    pub fn questions(&self) -> usize {
        self.faces
            .iter()
            .map(|f| match (&f.uv, f.kind) {
                (Some(_), SurfaceType::Plane) => 1,
                (Some(m), _) => m.nodes.len(),
                _ => 0,
            })
            .sum()
    }

    /// Refuse a body that would take too long, in plain words.
    pub fn check_size(&self, max_nodes: Option<usize>) -> Result<(), CommandError> {
        let cap = max_nodes.unwrap_or(DEFAULT_MAX_NODES).min(HARD_MAX_NODES);
        let n = self.questions();
        if n > cap {
            return Err(CommandError::new(
                "too_big",
                format!(
                    "The part is too finely tessellated to analyse quickly ({n} places to look at, the limit is {cap})."
                ),
            )
            .with_hint(format!(
                "Give `max_nodes` a larger number (up to {HARD_MAX_NODES}), or analyse a simpler part."
            )));
        }
        Ok(())
    }

    pub fn body_of(&self, face: usize) -> Value {
        self.faces[face]
            .body
            .as_ref()
            .map_or(Value::Null, |b| json!(b))
    }

    pub fn triangle_count(&self) -> usize {
        self.faces
            .iter()
            .filter_map(|f| f.uv.as_ref())
            .map(|m| m.triangles.len())
            .sum()
    }
}

/// The outward unit normal of a face at its node `k`.
pub fn node_normal(face: &FaceSurf, k: usize) -> Result<V3, CommandError> {
    let m = face
        .uv
        .as_ref()
        .ok_or_else(|| invalid("face without mesh"))?;
    let n = &m.nodes[k];
    face.shape
        .face_eval(n.u, n.v)
        .map(|e| e.normal)
        .map_err(kernel)
}

/// What the colour overlay in the view needs: the triangles of the part (all faces, one after
/// another) with a value at every node or one for every triangle, and the face of every triangle.
pub struct Overlay {
    pub positions: Vec<V3>,
    pub normals: Option<Vec<V3>>,
    pub triangles: Vec<[u32; 3]>,
    pub triangle_face: Vec<u32>,
    pub node_values: Option<Vec<Option<f64>>>,
    pub triangle_values: Option<Vec<Option<f64>>>,
}

impl Overlay {
    pub fn json(&self) -> Value {
        let mut o = json!({
            "positions": self.positions.iter().map(|p| json!([round(p[0], 3), round(p[1], 3), round(p[2], 3)])).collect::<Vec<_>>(),
            "triangles": self.triangles,
            "triangle_face": self.triangle_face,
        });
        if let Some(n) = &self.normals {
            o["normals"] = json!(
                n.iter()
                    .map(|p| json!([round(p[0], 4), round(p[1], 4), round(p[2], 4)]))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(v) = &self.node_values {
            o["node_values"] = json!(
                v.iter()
                    .map(|x| x.map_or(Value::Null, num))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(v) = &self.triangle_values {
            o["triangle_values"] = json!(
                v.iter()
                    .map(|x| x.map_or(Value::Null, num))
                    .collect::<Vec<_>>()
            );
        }
        o
    }
}

/// The geometry of the overlay: every face's nodes and triangles one after another. The values
/// are filled by the caller; `with_normals` asks for the exact normal at every node.
pub fn overlay_geometry(surface: &Surface, with_normals: bool) -> Result<Overlay, CommandError> {
    let mut o = Overlay {
        positions: Vec::new(),
        normals: with_normals.then(Vec::new),
        triangles: Vec::new(),
        triangle_face: Vec::new(),
        node_values: None,
        triangle_values: None,
    };
    for (fi, f) in surface.faces.iter().enumerate() {
        let Some(m) = &f.uv else { continue };
        let base = o.positions.len() as u32;
        for (k, n) in m.nodes.iter().enumerate() {
            o.positions.push(n.point);
            if let Some(ns) = o.normals.as_mut() {
                ns.push(node_normal(f, k)?);
            }
        }
        for t in &m.triangles {
            o.triangles.push([base + t[0], base + t[1], base + t[2]]);
            o.triangle_face.push(fi as u32);
        }
    }
    Ok(o)
}

/// Add the commands, for the registry.
pub fn register(r: &mut sf_core::command::CommandRegistry) {
    commands::register(r);
}
