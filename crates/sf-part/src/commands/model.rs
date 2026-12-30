//! Looking at the faces and edges of the part, and choosing some of them.
//!
//! Features that work on particular faces or edges (a fillet, a shell) are told
//! which with a [`Pick`]: by the number a listing gave, by a point near it, or by a
//! description. The numbers are those of the part as it stands (or as it stood before
//! a feature), so they are good for one rebuild only: what a feature keeps is a
//! reference that finds the thing again, not the number.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::{EdgeKind, Kind, Shape, SurfaceGeometry, SurfaceType};

use super::state::rebuilt_before;
use super::types::FeatureRef;

const MODULE: &str = "model";

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn kernel_error(e: sf_kernel::KernelError) -> CommandError {
    CommandError::new("kernel_error", e.to_string())
}

/// A number with the noise taken off, and no negative zero.
fn clean(x: f64) -> f64 {
    let r = (x * 1e9).round() / 1e9;
    if r == 0.0 { 0.0 } else { r }
}

fn clean3(v: [f64; 3]) -> [f64; 3] {
    v.map(clean)
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n < 1e-12 {
        v
    } else {
        [v[0] / n, v[1] / n, v[2] / n]
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

// ------------------------------------------------------------------ filters

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn index(self) -> usize {
        self as usize
    }

    fn vector(self) -> [f64; 3] {
        let mut v = [0.0; 3];
        v[self.index()] = 1.0;
        v
    }
}

/// Where along an axis: the face's or edge's centre has this coordinate.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct At {
    pub axis: Axis,
    /// The coordinate, in millimetres.
    pub value: f64,
    /// How far off it may be. 0.01 when left out.
    #[serde(default = "d_tolerance")]
    pub tolerance: f64,
}

fn d_tolerance() -> f64 {
    0.01
}
fn d_angle() -> f64 {
    5.0
}
fn d_within() -> f64 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FaceKind {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    /// Any other surface: freeform, swept or offset.
    Other,
}

impl FaceKind {
    fn matches(self, t: SurfaceType) -> bool {
        match self {
            FaceKind::Plane => t == SurfaceType::Plane,
            FaceKind::Cylinder => t == SurfaceType::Cylinder,
            FaceKind::Cone => t == SurfaceType::Cone,
            FaceKind::Sphere => t == SurfaceType::Sphere,
            FaceKind::Torus => t == SurfaceType::Torus,
            FaceKind::Other => !matches!(
                t,
                SurfaceType::Plane
                    | SurfaceType::Cylinder
                    | SurfaceType::Cone
                    | SurfaceType::Sphere
                    | SurfaceType::Torus
            ),
        }
    }
}

/// A side of the part, by where it faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Facing {
    /// Looking up, +Z.
    Top,
    /// Looking down, -Z.
    Bottom,
    /// Looking towards -Y.
    Front,
    /// Looking towards +Y.
    Back,
    /// Looking towards -X.
    Left,
    /// Looking towards +X.
    Right,
}

impl Facing {
    fn vector(self) -> [f64; 3] {
        match self {
            Facing::Top => [0.0, 0.0, 1.0],
            Facing::Bottom => [0.0, 0.0, -1.0],
            Facing::Front => [0.0, -1.0, 0.0],
            Facing::Back => [0.0, 1.0, 0.0],
            Facing::Left => [-1.0, 0.0, 0.0],
            Facing::Right => [1.0, 0.0, 0.0],
        }
    }
}

/// Which faces. Everything given must hold.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceFilter {
    /// The kind of surface.
    #[serde(rename = "type")]
    pub kind: Option<FaceKind>,
    /// A flat face looking this way (outwards from the part).
    pub facing: Option<Facing>,
    /// A flat face whose outward normal is this direction, within `angle_deg`.
    pub normal: Option<[f64; 3]>,
    /// How far, in degrees, a normal may be off. 5 when left out.
    #[serde(default = "d_angle")]
    pub angle_deg: f64,
    /// The face's centre has this coordinate on an axis.
    pub at: Option<At>,
    pub area_min: Option<f64>,
    pub area_max: Option<f64>,
    /// Within `within` millimetres of this point.
    pub near: Option<[f64; 3]>,
    /// 1 when left out.
    #[serde(default = "d_within")]
    pub within: f64,
    /// A cylinder or sphere of this radius (or a torus with this tube radius), within 0.01 mm.
    pub radius: Option<f64>,
    /// Only faces of this body, by name.
    pub body: Option<String>,
    /// Only the faces this edge (by number) bounds.
    pub edge: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum EdgeType {
    Line,
    Circle,
    Ellipse,
    Bspline,
    /// Any other curve.
    Other,
}

/// A direction for edges to run in.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Direction {
    /// Along one of the axes.
    Axis(Axis),
    /// Along this vector.
    Vector([f64; 3]),
}

/// Which edges. Everything given must hold.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeFilter {
    /// The kind of curve.
    #[serde(rename = "type")]
    pub kind: Option<EdgeType>,
    /// A straight edge running along `x`, `y` or `z` or a vector, either way round, within `angle_deg`.
    pub direction: Option<Direction>,
    /// 5 when left out.
    #[serde(default = "d_angle")]
    pub angle_deg: f64,
    pub length_min: Option<f64>,
    pub length_max: Option<f64>,
    /// The edge's centre has this coordinate on an axis.
    pub at: Option<At>,
    /// Within `within` millimetres of this point.
    pub near: Option<[f64; 3]>,
    /// 1 when left out.
    #[serde(default = "d_within")]
    pub within: f64,
    /// A circle or arc of this radius, within 0.01 mm.
    pub radius: Option<f64>,
    /// Only the edges that bound this face (by number).
    pub of_face: Option<usize>,
    /// Only the edge where these two faces (by number) meet.
    pub between: Option<[usize; 2]>,
    /// Only edges of this body, by name.
    pub body: Option<String>,
}

// ------------------------------------------------------------------ the part

/// The part as one shape, with what is needed to say which body a face or edge is in.
pub struct PartShape {
    pub shape: Shape,
    faces: Vec<usize>,
    edges: Vec<usize>,
    names: Vec<String>,
    pub edge_faces: Vec<Vec<usize>>,
    pub face_pool: Vec<Shape>,
    pub edge_pool: Vec<Shape>,
}

impl PartShape {
    pub fn new(built: &crate::Rebuilt) -> Result<Option<PartShape>, CommandError> {
        let Some(shape) = built.shape() else {
            return Ok(None);
        };
        let (mut faces, mut edges, mut names) = (Vec::new(), Vec::new(), Vec::new());
        for b in built.bodies.iter().filter(|b| b.valid()) {
            faces.push(b.shape.count(Kind::Face));
            edges.push(b.shape.count(Kind::Edge));
            names.push(b.name.clone());
        }
        let face_pool = shape.faces().map_err(kernel_error)?;
        let edge_pool = shape.edges().map_err(kernel_error)?;
        // bodies share no faces, so the part's faces are its bodies' faces one body after another
        if faces.iter().sum::<usize>() != face_pool.len()
            || edges.iter().sum::<usize>() != edge_pool.len()
        {
            faces.clear();
            edges.clear();
            names.clear();
        }
        let edge_faces = shape.edge_faces().map_err(kernel_error)?;
        Ok(Some(PartShape {
            shape,
            faces,
            edges,
            names,
            edge_faces,
            face_pool,
            edge_pool,
        }))
    }

    /// One shape as it is, with no bodies to say which a face is in (an assembly's
    /// component, as it stands in its own coordinates).
    pub fn from_shape(shape: Shape) -> Result<PartShape, CommandError> {
        let face_pool = shape.faces().map_err(kernel_error)?;
        let edge_pool = shape.edges().map_err(kernel_error)?;
        let edge_faces = shape.edge_faces().map_err(kernel_error)?;
        Ok(PartShape {
            shape,
            faces: Vec::new(),
            edges: Vec::new(),
            names: Vec::new(),
            edge_faces,
            face_pool,
            edge_pool,
        })
    }

    fn body_of(&self, counts: &[usize], index: usize) -> Option<&str> {
        let mut start = 0;
        for (n, c) in counts.iter().enumerate() {
            if index < start + c {
                return Some(&self.names[n]);
            }
            start += c;
        }
        None
    }

    /// For each body, in order: where its faces and its edges start and end in the
    /// part's lists. `None` when that cannot be told (the bodies share parts).
    pub fn body_ranges(&self) -> Option<Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>> {
        if self.names.is_empty() {
            return None;
        }
        let (mut f, mut e) = (0, 0);
        Some(
            self.faces
                .iter()
                .zip(&self.edges)
                .map(|(nf, ne)| {
                    let r = (f..f + nf, e..e + ne);
                    (f, e) = (f + nf, e + ne);
                    r
                })
                .collect(),
        )
    }

    pub fn face_body(&self, index: usize) -> Option<&str> {
        self.body_of(&self.faces, index)
    }

    pub fn edge_body(&self, index: usize) -> Option<&str> {
        self.body_of(&self.edges, index)
    }

    /// The edges that bound each face.
    pub(super) fn face_edges(&self) -> Vec<Vec<usize>> {
        let mut out = vec![Vec::new(); self.face_pool.len()];
        for (e, faces) in self.edge_faces.iter().enumerate() {
            for f in faces {
                out[*f].push(e);
            }
        }
        out
    }
}

// ------------------------------------------------------------------ describing

#[derive(Debug, Clone)]
pub struct FaceInfo {
    pub index: usize,
    pub body: Option<String>,
    pub kind: SurfaceType,
    pub area: f64,
    pub centre: [f64; 3],
    pub normal: Option<[f64; 3]>,
    pub radius: Option<f64>,
    pub axis: Option<[f64; 3]>,
    pub bbox: Option<([f64; 3], [f64; 3])>,
    pub edges: Vec<usize>,
}

impl FaceInfo {
    fn json(&self) -> Value {
        let mut v = json!({
            "index": self.index, "type": self.kind.as_str(), "area": clean(self.area),
            "centre": clean3(self.centre), "edges": self.edges,
        });
        if let Some(b) = &self.body {
            v["body"] = json!(b);
        }
        if let Some(n) = self.normal {
            v["normal"] = json!(clean3(n));
        }
        if let Some(r) = self.radius {
            v["radius"] = json!(clean(r));
        }
        if let Some(a) = self.axis {
            v["axis"] = json!(clean3(a));
        }
        if let Some((lo, hi)) = self.bbox {
            v["bbox"] = json!({"min": clean3(lo), "max": clean3(hi)});
        }
        v
    }
}

pub(super) fn describe_face(
    part: &PartShape,
    face_edges: &[Vec<usize>],
    index: usize,
) -> Result<FaceInfo, CommandError> {
    let f = &part.face_pool[index];
    let geometry = f.surface_geometry().map_err(kernel_error)?;
    let kind = f.surface_type().map_err(kernel_error)?;
    let outward = if f.is_reversed() { -1.0 } else { 1.0 };
    let (mut normal, mut radius, mut axis) = (None, None, None);
    match geometry {
        SurfaceGeometry::Plane { normal: n, .. } => normal = Some(n.map(|c| c * outward)),
        SurfaceGeometry::Cylinder {
            axis: a, radius: r, ..
        } => (axis, radius) = (Some(a), Some(r)),
        SurfaceGeometry::Cone {
            axis: a,
            ref_radius,
            ..
        } => (axis, radius) = (Some(a), Some(ref_radius)),
        SurfaceGeometry::Sphere { radius: r, .. } => radius = Some(r),
        SurfaceGeometry::Torus { axis: a, minor, .. } => (axis, radius) = (Some(a), Some(minor)),
        SurfaceGeometry::Other => {}
    }
    Ok(FaceInfo {
        index,
        body: part.face_body(index).map(str::to_owned),
        kind,
        area: f.area().map_err(kernel_error)?,
        centre: f.centre().map_err(kernel_error)?,
        normal,
        radius,
        axis,
        bbox: f
            .bounding_box()
            .map_err(kernel_error)?
            .map(|b| (b.min, b.max)),
        edges: face_edges[index].clone(),
    })
}

#[derive(Debug, Clone)]
pub struct EdgeInfo {
    pub index: usize,
    pub body: Option<String>,
    pub kind: sf_kernel::CurveType,
    pub length: f64,
    pub centre: [f64; 3],
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub direction: Option<[f64; 3]>,
    pub radius: Option<f64>,
    pub circle_centre: Option<[f64; 3]>,
    pub axis: Option<[f64; 3]>,
    pub faces: Vec<usize>,
}

impl EdgeInfo {
    fn json(&self) -> Value {
        let mut v = json!({
            "index": self.index, "type": self.kind.as_str(), "length": clean(self.length),
            "centre": clean3(self.centre), "start": clean3(self.start), "end": clean3(self.end),
            "faces": self.faces,
        });
        if let Some(b) = &self.body {
            v["body"] = json!(b);
        }
        if let Some(d) = self.direction {
            v["direction"] = json!(clean3(d));
        }
        if let Some(r) = self.radius {
            v["radius"] = json!(clean(r));
        }
        if let Some(c) = self.circle_centre {
            v["circle_centre"] = json!(clean3(c));
        }
        if let Some(a) = self.axis {
            v["axis"] = json!(clean3(a));
        }
        v
    }
}

pub(super) fn describe_edge(part: &PartShape, index: usize) -> Result<EdgeInfo, CommandError> {
    let e = &part.edge_pool[index];
    let g = e.edge_geometry().map_err(kernel_error)?;
    let (mut direction, mut radius, mut circle_centre, mut axis) = (None, None, None, None);
    match g.kind {
        EdgeKind::Line => {
            direction = Some(unit([
                g.last[0] - g.first[0],
                g.last[1] - g.first[1],
                g.last[2] - g.first[2],
            ]));
        }
        EdgeKind::Circle => {
            (radius, circle_centre, axis) = (Some(g.radius), Some(g.centre), Some(g.axis))
        }
        EdgeKind::Other => {}
    }
    Ok(EdgeInfo {
        index,
        body: part.edge_body(index).map(str::to_owned),
        kind: e.curve_type().map_err(kernel_error)?,
        length: e.length().map_err(kernel_error)?,
        centre: e.centre().map_err(kernel_error)?,
        start: g.first,
        end: g.last,
        direction,
        radius,
        circle_centre,
        axis,
        faces: part.edge_faces[index].clone(),
    })
}

// ------------------------------------------------------------------ matching

fn at_matches(at: &At, centre: [f64; 3]) -> bool {
    (centre[at.axis.index()] - at.value).abs() <= at.tolerance
}

fn angle_ok(a: [f64; 3], b: [f64; 3], degrees: f64) -> bool {
    dot(unit(a), unit(b)) >= degrees.to_radians().cos() - 1e-12
}

fn face_matches(f: &FaceFilter, info: &FaceInfo, part: &PartShape) -> Result<bool, CommandError> {
    if f.kind.is_some_and(|k| !k.matches(info.kind)) {
        return Ok(false);
    }
    let want_normal = f.normal.or_else(|| f.facing.map(Facing::vector));
    if let Some(want) = want_normal {
        match info.normal {
            Some(n) if angle_ok(n, want, f.angle_deg) => {}
            _ => return Ok(false),
        }
    }
    if f.at.is_some_and(|a| !at_matches(&a, info.centre))
        || f.area_min.is_some_and(|m| info.area < m)
        || f.area_max.is_some_and(|m| info.area > m)
        || f.body
            .as_deref()
            .is_some_and(|b| info.body.as_deref() != Some(b))
        || f.edge.is_some_and(|e| {
            !part
                .edge_faces
                .get(e)
                .is_some_and(|fs| fs.contains(&info.index))
        })
    {
        return Ok(false);
    }
    if let Some(r) = f.radius
        && !info.radius.is_some_and(|x| {
            (x - r).abs() <= 0.01
                && matches!(
                    info.kind,
                    SurfaceType::Cylinder | SurfaceType::Sphere | SurfaceType::Torus
                )
        })
    {
        return Ok(false);
    }
    if let Some(p) = f.near
        && part.face_pool[info.index]
            .distance_to(p)
            .map_err(kernel_error)?
            > f.within
    {
        return Ok(false);
    }
    Ok(true)
}

fn edge_matches(f: &EdgeFilter, info: &EdgeInfo, part: &PartShape) -> Result<bool, CommandError> {
    let kind_ok = |k: EdgeType| match k {
        EdgeType::Line => info.kind == sf_kernel::CurveType::Line,
        EdgeType::Circle => info.kind == sf_kernel::CurveType::Circle,
        EdgeType::Ellipse => info.kind == sf_kernel::CurveType::Ellipse,
        EdgeType::Bspline => info.kind == sf_kernel::CurveType::BSpline,
        EdgeType::Other => !matches!(
            info.kind,
            sf_kernel::CurveType::Line
                | sf_kernel::CurveType::Circle
                | sf_kernel::CurveType::Ellipse
                | sf_kernel::CurveType::BSpline
        ),
    };
    if f.kind.is_some_and(|k| !kind_ok(k)) {
        return Ok(false);
    }
    if let Some(d) = f.direction {
        let want = match d {
            Direction::Axis(a) => a.vector(),
            Direction::Vector(v) => v,
        };
        // either way round
        match info.direction {
            Some(have)
                if angle_ok(have, want, f.angle_deg)
                    || angle_ok(have.map(|c| -c), want, f.angle_deg) => {}
            _ => return Ok(false),
        }
    }
    if f.length_min.is_some_and(|m| info.length < m)
        || f.length_max.is_some_and(|m| info.length > m)
        || f.at.is_some_and(|a| !at_matches(&a, info.centre))
        || f.body
            .as_deref()
            .is_some_and(|b| info.body.as_deref() != Some(b))
        || f.of_face.is_some_and(|face| !info.faces.contains(&face))
        || f.between
            .is_some_and(|[a, b]| !(info.faces.contains(&a) && info.faces.contains(&b) && a != b))
    {
        return Ok(false);
    }
    if let Some(r) = f.radius
        && !info.radius.is_some_and(|x| (x - r).abs() <= 0.01)
    {
        return Ok(false);
    }
    if let Some(p) = f.near
        && part.edge_pool[info.index]
            .distance_to(p)
            .map_err(kernel_error)?
            > f.within
    {
        return Ok(false);
    }
    Ok(true)
}

// ------------------------------------------------------------------ picks

/// The face or edge with this number in the listing.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct IndexPick {
    pub index: usize,
}

/// The one nearest this point (in millimetres).
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NearPick {
    pub near: [f64; 3],
}

/// Every one the description fits.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WherePick<F> {
    #[serde(rename = "where")]
    pub filter: F,
}

/// How a command is told which faces or edges: by number, by a point near it, or by a
/// description that may fit several.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Pick<F> {
    Index(IndexPick),
    Near(NearPick),
    Where(WherePick<F>),
}

/// The numbers of all the faces a description fits.
pub fn matching_faces(part: &PartShape, filter: &FaceFilter) -> Result<Vec<usize>, CommandError> {
    let edges_of = part.face_edges();
    let mut out = Vec::new();
    for i in 0..part.face_pool.len() {
        if face_matches(filter, &describe_face(part, &edges_of, i)?, part)? {
            out.push(i);
        }
    }
    Ok(out)
}

/// The numbers of all the edges a description fits.
pub fn matching_edges(part: &PartShape, filter: &EdgeFilter) -> Result<Vec<usize>, CommandError> {
    let mut out = Vec::new();
    for i in 0..part.edge_pool.len() {
        if edge_matches(filter, &describe_edge(part, i)?, part)? {
            out.push(i);
        }
    }
    Ok(out)
}

/// Resolve face picks to numbers in the part's list of faces.
pub fn resolve_faces(
    part: &PartShape,
    picks: &[Pick<FaceFilter>],
) -> Result<Vec<usize>, CommandError> {
    let edges_of = part.face_edges();
    let n = part.face_pool.len();
    let mut out: Vec<usize> = Vec::new();
    for pick in picks {
        let found: Vec<usize> = match pick {
            Pick::Index(IndexPick { index }) => {
                if *index >= n {
                    return Err(invalid(format!(
                        "There is no face {index}: the part has {n} faces."
                    ))
                    .with_hint("List them with model.faces."));
                }
                vec![*index]
            }
            Pick::Near(NearPick { near }) => vec![nearest(&part.face_pool, *near, "face")?],
            Pick::Where(WherePick { filter }) => {
                let mut v = Vec::new();
                for i in 0..n {
                    if face_matches(filter, &describe_face(part, &edges_of, i)?, part)? {
                        v.push(i);
                    }
                }
                if v.is_empty() {
                    return Err(CommandError::new("no_match", "No face fits that description.")
                        .with_hint("List the faces with model.faces and look at what is there, or loosen the description."));
                }
                v
            }
        };
        for i in found {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
    Ok(out)
}

/// Resolve edge picks to numbers in the part's list of edges.
pub fn resolve_edges(
    part: &PartShape,
    picks: &[Pick<EdgeFilter>],
) -> Result<Vec<usize>, CommandError> {
    let n = part.edge_pool.len();
    let mut out: Vec<usize> = Vec::new();
    for pick in picks {
        let found: Vec<usize> = match pick {
            Pick::Index(IndexPick { index }) => {
                if *index >= n {
                    return Err(invalid(format!(
                        "There is no edge {index}: the part has {n} edges."
                    ))
                    .with_hint("List them with model.edges."));
                }
                vec![*index]
            }
            Pick::Near(NearPick { near }) => vec![nearest(&part.edge_pool, *near, "edge")?],
            Pick::Where(WherePick { filter }) => {
                let mut v = Vec::new();
                for i in 0..n {
                    if edge_matches(filter, &describe_edge(part, i)?, part)? {
                        v.push(i);
                    }
                }
                if v.is_empty() {
                    return Err(CommandError::new("no_match", "No edge fits that description.")
                        .with_hint("List the edges with model.edges and look at what is there, or loosen the description."));
                }
                v
            }
        };
        for i in found {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
    Ok(out)
}

/// The sub-shape nearest a point; the lowest number when two are as near.
fn nearest(pool: &[Shape], point: [f64; 3], what: &str) -> Result<usize, CommandError> {
    let mut best: Option<(usize, f64)> = None;
    for (i, s) in pool.iter().enumerate() {
        let d = s.distance_to(point).map_err(kernel_error)?;
        if best.is_none_or(|(_, b)| d < b - 1e-9) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
        .ok_or_else(|| CommandError::new("no_match", format!("The part has no {what}s.")))
}

// ------------------------------------------------------------------ commands

fn d_limit() -> usize {
    500
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FacesInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The part as it stood before this feature was built (by id or name), so the
    /// numbers fit a feature about to be placed there. The part as it is now when left out.
    before: Option<FeatureRef>,
    #[serde(rename = "where")]
    filter: Option<FaceFilter>,
    /// The most to list. 500 when left out.
    #[serde(default = "d_limit")]
    limit: usize,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EdgesInput {
    doc: Option<String>,
    before: Option<FeatureRef>,
    #[serde(rename = "where")]
    filter: Option<EdgeFilter>,
    #[serde(default = "d_limit")]
    limit: usize,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PickInput {
    doc: Option<String>,
    before: Option<FeatureRef>,
    /// Faces to look up, each by `{"index": n}`, `{"near": [x, y, z]}` or `{"where": {…}}`.
    #[serde(default)]
    faces: Vec<Pick<FaceFilter>>,
    /// Edges to look up the same ways.
    #[serde(default)]
    edges: Vec<Pick<EdgeFilter>>,
}

fn part_of(
    session: &mut Session,
    doc: Option<&str>,
    before: Option<&FeatureRef>,
) -> Result<(String, PartShape), CommandError> {
    let (id, built) = rebuilt_before(session, doc, before)?;
    let Some(part) = PartShape::new(&built)? else {
        return Err(CommandError::new(
            "no_shape",
            "The part has no body yet, so it has no faces or edges.",
        )
        .with_hint("Add a feature that makes a solid first."));
    };
    Ok((id, part))
}

fn clamp(limit: usize) -> usize {
    limit.clamp(1, 5000)
}

fn faces_command(s: &mut Session, i: FacesInput) -> CommandResult {
    let (doc, part) = part_of(s, i.doc.as_deref(), i.before.as_ref())?;
    let filter = i.filter.unwrap_or_default();
    let edges_of = part.face_edges();
    let (mut shown, mut total) = (Vec::new(), 0);
    for n in 0..part.face_pool.len() {
        let info = describe_face(&part, &edges_of, n)?;
        if face_matches(&filter, &info, &part)? {
            total += 1;
            if shown.len() < clamp(i.limit) {
                shown.push(info.json());
            }
        }
    }
    let mut out = Output::new(json!({
        "doc": doc, "total_faces": part.face_pool.len(), "matching": total, "faces": shown,
        "truncated": total > shown.len(),
        "note": "These numbers belong to this rebuild; features keep references that find the face again, not the number.",
    }));
    if total > shown.len() {
        out = out.with_warning(format!(
            "{} faces fit; the first {} are listed. Narrow it with `where`.",
            total,
            shown.len()
        ));
    }
    Ok(out)
}

fn edges_command(s: &mut Session, i: EdgesInput) -> CommandResult {
    let (doc, part) = part_of(s, i.doc.as_deref(), i.before.as_ref())?;
    let filter = i.filter.unwrap_or_default();
    let (mut shown, mut total) = (Vec::new(), 0);
    for n in 0..part.edge_pool.len() {
        let info = describe_edge(&part, n)?;
        if edge_matches(&filter, &info, &part)? {
            total += 1;
            if shown.len() < clamp(i.limit) {
                shown.push(info.json());
            }
        }
    }
    let mut out = Output::new(json!({
        "doc": doc, "total_edges": part.edge_pool.len(), "matching": total, "edges": shown,
        "truncated": total > shown.len(),
        "note": "These numbers belong to this rebuild; features keep references that find the edge again, not the number.",
    }));
    if total > shown.len() {
        out = out.with_warning(format!(
            "{} edges fit; the first {} are listed. Narrow it with `where`.",
            total,
            shown.len()
        ));
    }
    Ok(out)
}

fn pick_command(s: &mut Session, i: PickInput) -> CommandResult {
    if i.faces.is_empty() && i.edges.is_empty() {
        return Err(invalid("Give `faces` or `edges` to look up."));
    }
    let (doc, part) = part_of(s, i.doc.as_deref(), i.before.as_ref())?;
    let edges_of = part.face_edges();
    let mut faces = Vec::new();
    for n in resolve_faces(&part, &i.faces)? {
        faces.push(describe_face(&part, &edges_of, n)?.json());
    }
    let mut edges = Vec::new();
    for n in resolve_edges(&part, &i.edges)? {
        edges.push(describe_edge(&part, n)?.json());
    }
    Ok(Output::new(
        json!({"doc": doc, "faces": faces, "edges": edges}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FaceOwnerInput {
    doc: Option<String>,
    /// Look at the part as it stood before this feature (its id or name).
    before: Option<FeatureRef>,
    /// The faces to ask about, each by `{"index": n}`, `{"near": [x, y, z]}` or `{"where": {…}}`.
    faces: Vec<Pick<FaceFilter>>,
}

/// Which feature made each face, and which last changed it.
fn face_owner_command(s: &mut Session, i: FaceOwnerInput) -> CommandResult {
    if i.faces.is_empty() {
        return Err(invalid("Give `faces` to ask about.")
            .with_hint("Each is {\"index\": n}, {\"near\": [x, y, z]} or {\"where\": {...}}."));
    }
    let (doc, built) = super::state::rebuilt_with_lineage(s, i.doc.as_deref(), i.before.as_ref())?;
    let Some(part) = PartShape::new(&built)? else {
        return Err(
            CommandError::new("no_shape", "The part has no body yet, so it has no faces.")
                .with_hint("Add a feature that makes a solid first."),
        );
    };
    let (_, entry) = s.entry(Some(&doc))?;
    let list = super::state::features(&entry.doc.model);
    let describe = |id: i64| {
        list.iter()
            .find(|f| super::state::feature_id(f) == id)
            .map_or(Value::Null, |f| {
                json!({"id": id, "name": super::state::feature_name(f), "type": super::state::feature_type(f)})
            })
    };
    let mut faces = Vec::new();
    for n in resolve_faces(&part, &i.faces)? {
        let face = &part.face_pool[n];
        let (made, changed) = built
            .lineage
            .as_ref()
            .and_then(|l| l.of(face))
            .ok_or_else(|| {
                CommandError::new(
                    "unknown",
                    "Which feature made that face is not known (the part could not keep track of it).",
                )
            })?;
        let can_pattern = matches!(
            describe(made)["type"].as_str(),
            Some(
                "extrude"
                    | "revolve"
                    | "sweep"
                    | "loft"
                    | "hole"
                    | "primitive"
                    | "import"
                    | "code"
                    | "thread"
                    | "coil"
                    | "rib"
                    | "thicken"
            )
        );
        faces.push(json!({
            "index": n,
            "made_by": describe(made),
            "changed_by": describe(changed),
            "can_pattern": can_pattern,
        }));
    }
    Ok(Output::new(json!({
        "doc": doc,
        "faces": faces,
        "note": "A pattern with `faces` copies the feature in made_by; it must add or cut a solid of its own.",
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "model.faces", CommandKind::Read,
        "List the faces of the part, numbered, with kind of surface (plane, cylinder …), area, centre, outward normal for flat faces, radius and axis for round ones, bounding box, the body and the edges around each. `where` narrows the list: by `facing` (top, bottom, front, back, left, right), `normal`, `type`, `at` a coordinate, `area_min`/`area_max`, `near` a point, `radius`, `body`, or the faces an `edge` bounds. `before` shows the part as it stood before a feature. The numbers are good for this rebuild only.",
        faces_command);
    r.add(MODULE, "model.edges", CommandKind::Read,
        "List the edges of the part, numbered, with kind of curve (line, circle …), length, centre, ends, direction for lines, radius and centre for circles, the body, and the numbers of the faces each lies between. `where` narrows the list: by `type`, `direction` (x, y, z or a vector), `length_min`/`length_max`, `at` a coordinate, `near` a point, `radius`, `of_face` (the edges around a face), `between` two faces, or `body`. The numbers are good for this rebuild only.",
        edges_command);
    r.add(MODULE, "model.face_owner", CommandKind::Read,
        "Which feature made each of `faces` and which feature last changed it (cut it smaller, grew it, trimmed it). A face made by an extrude, revolve, hole or other solid feature can be patterned by picking it: feature.add_pattern with `faces` copies the feature that made it. `before` asks about the part as it stood before a feature.",
        face_owner_command);
    r.add(MODULE, "model.pick", CommandKind::Read,
        "Show which faces and edges a way of choosing them gives, before using it in a feature: each pick is `{\"index\": n}`, `{\"near\": [x, y, z]}` (the nearest one) or `{\"where\": {…}}` (all that fit, as in model.faces and model.edges). Returns the same description as the listings.",
        pick_command);
}

/// The words for a part without a solid to point at. With a reference mesh in it they say why
/// that is not one.
fn no_body(built: &crate::Rebuilt, what: &str) -> String {
    format!(
        "The part has no body at this point, so there is {what}{}",
        built.meshes.first().map_or_else(String::new, |m| format!(
            " {}.",
            crate::meshref::not_a_solid(&m.name)
        ))
    )
}

/// References to the faces or edges that are picked, relative to the part as it is in
/// `built`: what a feature stores so it can find them again after the part is rebuilt.
pub fn capture_refs(
    built: &crate::Rebuilt,
    picks: &super::fields::Picks<'_>,
) -> Result<Vec<Value>, CommandError> {
    use super::fields::Picks;
    use sf_naming::{RefKind, RefSet};
    let (kind, numbers, empty) = match picks {
        Picks::Edges { picks, all } => (RefKind::Edge, picks.len(), *all),
        Picks::Faces(picks) => (RefKind::Face, picks.len(), true),
    };
    if numbers == 0 {
        return if empty {
            Ok(Vec::new())
        } else {
            Err(
                invalid("Say which edges, with `edges`, or use `all_edges`.").with_hint(
                    "Find the numbers with model.edges, or describe them: {\"where\": {...}}.",
                ),
            )
        };
    }
    let Some(part) = PartShape::new(built)? else {
        return Err(
            CommandError::new("no_body", no_body(built, "nothing to point at.")).with_hint(
                "Add the feature that makes the body first, or give an `index` that is after it.",
            ),
        );
    };
    let (pool, chosen) = match picks {
        Picks::Edges { picks, .. } => (&part.edge_pool, resolve_edges(&part, picks)?),
        Picks::Faces(picks) => (&part.face_pool, resolve_faces(&part, picks)?),
    };
    let shapes: Vec<Shape> = chosen.iter().map(|&i| pool[i].clone()).collect();
    let mut set = RefSet::new();
    set.capture_from(&part.shape, kind, &shapes)
        .map_err(kernel_error)?;
    Ok(set.to_json())
}

/// One flat or curved face, picked, as a reference to keep and the face itself. A pick
/// that fits several faces is refused: a feature needs to know which.
pub fn capture_face(
    built: &crate::Rebuilt,
    pick: &Pick<FaceFilter>,
) -> Result<(Value, Shape), CommandError> {
    use sf_naming::{RefKind, RefSet};
    let Some(part) = PartShape::new(built)? else {
        return Err(
            CommandError::new("no_body", no_body(built, "no face to point at.")).with_hint(
                "Add the feature that makes the body first, or give an `index` that is after it.",
            ),
        );
    };
    let chosen = resolve_faces(&part, std::slice::from_ref(pick))?;
    if chosen.len() != 1 {
        return Err(CommandError::new(
            "ambiguous_pick",
            format!(
                "That description fits {} faces; one is needed.",
                chosen.len()
            ),
        )
        .with_hint("Add to the description, or use {\"index\": n} from model.faces."));
    }
    let face = part.face_pool[chosen[0]].clone();
    let mut set = RefSet::new();
    set.capture_from(&part.shape, RefKind::Face, std::slice::from_ref(&face))
        .map_err(kernel_error)?;
    let json = set.to_json().into_iter().next().unwrap_or(Value::Null);
    Ok((json, face))
}

/// One straight edge, picked, as a reference to keep and the edge itself: what a revolve
/// turns about. A pick that fits several edges or a curved edge is refused.
pub fn capture_edge(
    built: &crate::Rebuilt,
    pick: &Pick<EdgeFilter>,
) -> Result<(Value, Shape), CommandError> {
    use sf_naming::{RefKind, RefSet};
    let Some(part) = PartShape::new(built)? else {
        return Err(
            CommandError::new("no_body", no_body(built, "no edge to point at.")).with_hint(
                "Add the feature that makes the body first, or give an `index` that is after it.",
            ),
        );
    };
    let chosen = resolve_edges(&part, std::slice::from_ref(pick))?;
    if chosen.len() != 1 {
        return Err(CommandError::new(
            "ambiguous_pick",
            format!(
                "That description fits {} edges; one is needed.",
                chosen.len()
            ),
        )
        .with_hint("Add to the description, or use {\"index\": n} from model.edges."));
    }
    let edge = part.edge_pool[chosen[0]].clone();
    if edge.curve_type().map_err(kernel_error)? != sf_kernel::CurveType::Line {
        return Err(CommandError::new(
            "invalid_input",
            "The axis edge is not straight: a revolve turns about a straight edge.",
        )
        .with_hint("Pick a straight edge, for example {\"where\": {\"type\": \"line\"}}."));
    }
    let mut set = RefSet::new();
    set.capture_from(&part.shape, RefKind::Edge, std::slice::from_ref(&edge))
        .map_err(kernel_error)?;
    let json = set.to_json().into_iter().next().unwrap_or(Value::Null);
    Ok((json, edge))
}
