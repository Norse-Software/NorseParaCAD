//! The bottom of a body on the plate: the quick switches against lifting corners
//! (`preslicer.md` section 4, toggles 1, 3 and 4; roadmap F16.10i and F16.10j).
//!
//! * **Chamfer with brim** ([`ChamferBrim`]): every outer edge where the body stands on the plate
//!   gets a `chamfer` (0.5 mm, 45 degrees), and a flat brim `brim_height` (0.2 mm) high and
//!   `brim_width` wide goes round the footprint. Because the brim is lower than the chamfer it
//!   fills the chamfer's wedge and meets the model `chamfer - brim_height` (0.3 mm) inside the
//!   outer wall: what is left when the brim is torn off stays inside the part's outline.
//! * **Anti-warp raft** ([`AntiWarp`]): a raft with round corners (the footprint's hull grown by
//!   `margin`) under the model, `gap` (0.2 mm) of air between raft and model, round "zipper
//!   struts" (1.0 mm across, as high as the gap) under the model's outer corners, and a cut-out
//!   in the raft's first layer from below: a circle in the middle and an X of four arms towards
//!   the edges (at 45 degrees on the plate), stopping `cut_rim` from the edge.
//! * **Velcro raft** ([`Velcro`]): a thick raft (3 to 5 mm) with thin parallel ribs (0.4 to
//!   0.5 mm wide) on top, only under the model, that meet the model (or keep `gap` from it).
//!
//! A body with a raft stands on it: [`lift`] says how far it is lifted from the plate. All of
//! it is made on the exact solid with the geometry kernel (the chamfer on the edges, the brim
//! and the raft from flat faces, offsets, extrusions and boolean operations), in plate
//! coordinates, and turned back into the body's own coordinates for the 3MF (the objects keep
//! the body's build transform). The brim and the raft are objects with the role `support`.
//!
//! With a zero-gap interface on the raft (`print.region_interface`, target `raft`), the raft
//! meets the model with the interface's `gap_mm` and its top layers under the model are an
//! object of their own in the interface's slot.

use serde::{Deserialize, Serialize};
use sf_kernel::{
    BoolOp, Kind as ShapeKind, Shape, boolean, chamfer, circle_face, cylinder, extrude,
    face_of_wire, face_outward_normal, fuse_all, offset_wire, outer_wire, place_frame,
    polygon_face, translate, unify, wire_edges,
};
use sf_sculpt::export::Mesh;

use crate::model::{MAX_SLOTS, Recipe, apply, transpose};
use crate::place::Placed;
use crate::regions::{Target, interface_on};
use crate::support::build::bed_corners;
use crate::support::geom::{self, V2};

fn yes() -> bool {
    true
}

/// One size of a bottom option: name, value, least, most, and the recommended range when there is one.
#[derive(Debug, Clone, PartialEq)]
pub struct Size {
    pub name: &'static str,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub recommended: Option<(f64, f64)>,
}

pub(crate) fn size(
    name: &'static str,
    value: f64,
    min: f64,
    max: f64,
    recommended: Option<(f64, f64)>,
) -> Size {
    Size {
        name,
        value,
        min,
        max,
        recommended,
    }
}

pub(crate) fn check_sizes(who: &str, sizes: &[Size]) -> Result<(), String> {
    for z in sizes {
        if !(z.value.is_finite() && z.value >= z.min && z.value <= z.max) {
            return Err(format!(
                "{who}: `{}` must be from {} to {}, not {}",
                z.name, z.min, z.max, z.value
            ));
        }
    }
    Ok(())
}

/// Sizes outside the recommended ranges (allowed, but said).
pub fn notes(sizes: &[Size]) -> Vec<String> {
    sizes
        .iter()
        .filter_map(|z| {
            let (lo, hi) = z.recommended?;
            (z.value < lo - 1e-9 || z.value > hi + 1e-9).then(|| {
                format!(
                    "`{}` {} is outside the recommended range {} to {}.",
                    z.name, z.value, lo, hi
                )
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// The options
// ---------------------------------------------------------------------------------------

/// The bottom chamfer with a brim of one body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChamferBrim {
    pub body: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// The chamfer on the outer bottom edges, mm (both sides: 45 degrees on an upright wall).
    pub chamfer: f64,
    /// The brim's height, mm (one layer).
    pub brim_height: f64,
    /// How far the brim reaches out from the outer wall, mm.
    pub brim_width: f64,
    /// The brim's filament slot; the body's own when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u32>,
}

impl ChamferBrim {
    /// The recommended numbers: 0.5 mm x 45 degrees, a 0.2 mm brim (5 mm wide).
    pub fn new(body: &str) -> ChamferBrim {
        ChamferBrim {
            body: body.to_owned(),
            enabled: true,
            chamfer: 0.5,
            brim_height: 0.2,
            brim_width: 5.0,
            slot: None,
        }
    }

    /// How far inside the outer wall the brim meets the model, mm.
    pub fn meets_inside(&self) -> f64 {
        self.chamfer - self.brim_height
    }

    pub fn sizes(&self) -> Vec<Size> {
        vec![
            size("chamfer", self.chamfer, 0.1, 3.0, Some((0.5, 0.5))),
            size("brim_height", self.brim_height, 0.05, 2.0, Some((0.2, 0.2))),
            size("brim_width", self.brim_width, 0.5, 50.0, None),
        ]
    }

    pub fn set(&mut self, name: &str, v: f64) -> bool {
        let slot = match name {
            "chamfer" => &mut self.chamfer,
            "brim_height" => &mut self.brim_height,
            "brim_width" => &mut self.brim_width,
            _ => return false,
        };
        *slot = v;
        true
    }

    pub fn validate(&self) -> Result<(), String> {
        let who = format!("the chamfer with brim of `{}`", self.body);
        check_sizes(&who, &self.sizes())?;
        if self.brim_height >= self.chamfer - 1e-9 {
            return Err(format!(
                "{who}: the brim ({} mm) must be lower than the chamfer ({} mm), so it meets the model inside the outer wall",
                self.brim_height, self.chamfer
            ));
        }
        check_slot(&who, self.slot)
    }
}

/// The anti-warp raft's sizes, mm (and degrees).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AntiWarp {
    pub thickness: f64,
    /// How far the raft reaches past the footprint's hull (its corners are round).
    pub margin: f64,
    /// The air between raft and model.
    pub gap: f64,
    /// The zipper struts under the outer corners (as high as the gap).
    pub strut_diameter: f64,
    /// Corners of the footprint sharper than this get a strut, degrees.
    pub corner_angle: f64,
    /// The circle of the cut-out in the first layer.
    pub cut_diameter: f64,
    /// The width of each arm of the X.
    pub cut_width: f64,
    /// How deep the cut-out goes from below.
    pub cut_depth: f64,
    /// The arms stop this far from the raft's edge.
    pub cut_rim: f64,
}

impl Default for AntiWarp {
    fn default() -> Self {
        AntiWarp {
            thickness: 1.0,
            margin: 3.0,
            gap: 0.2,
            strut_diameter: 1.0,
            corner_angle: 150.0,
            cut_diameter: 10.0,
            cut_width: 2.0,
            cut_depth: 0.2,
            cut_rim: 2.0,
        }
    }
}

/// The velcro raft's sizes, mm (and degrees).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Velcro {
    pub thickness: f64,
    pub margin: f64,
    /// The air between the ribs and the model (recommended: 0, or 0.1).
    pub gap: f64,
    pub rib_width: f64,
    pub rib_height: f64,
    /// From the middle of one rib to the next.
    pub rib_pitch: f64,
    /// The ribs' direction on the plate, degrees from +X.
    pub rib_angle: f64,
}

impl Default for Velcro {
    fn default() -> Self {
        Velcro {
            thickness: 4.0,
            margin: 3.0,
            gap: 0.0,
            rib_width: 0.45,
            rib_height: 1.0,
            rib_pitch: 2.0,
            rib_angle: 0.0,
        }
    }
}

/// The kind of raft and its sizes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RaftKind {
    AntiWarp(AntiWarp),
    Velcro(Velcro),
}

/// The names of the raft kinds as the commands take them.
pub const RAFT_KINDS: [&str; 2] = ["anti_warp", "velcro"];

impl RaftKind {
    pub fn name(&self) -> &'static str {
        match self {
            RaftKind::AntiWarp(_) => "anti_warp",
            RaftKind::Velcro(_) => "velcro",
        }
    }

    pub fn new(name: &str) -> Option<RaftKind> {
        Some(match name {
            "anti_warp" => RaftKind::AntiWarp(AntiWarp::default()),
            "velcro" => RaftKind::Velcro(Velcro::default()),
            _ => return None,
        })
    }

    /// The air between raft and model as set (an interface on the raft overrides it).
    pub fn gap(&self) -> f64 {
        match self {
            RaftKind::AntiWarp(a) => a.gap,
            RaftKind::Velcro(v) => v.gap,
        }
    }

    /// How high the raft's contact top is over the plate (the raft's top, or its ribs' top).
    pub fn contact_top(&self) -> f64 {
        match self {
            RaftKind::AntiWarp(a) => a.thickness,
            RaftKind::Velcro(v) => v.thickness + v.rib_height,
        }
    }

    pub fn sizes(&self) -> Vec<Size> {
        match self {
            RaftKind::AntiWarp(a) => vec![
                size("thickness", a.thickness, 0.4, 10.0, None),
                size("margin", a.margin, 0.0, 50.0, None),
                size("gap", a.gap, 0.0, 2.0, Some((0.2, 0.2))),
                size(
                    "strut_diameter",
                    a.strut_diameter,
                    0.4,
                    5.0,
                    Some((1.0, 1.0)),
                ),
                size("corner_angle", a.corner_angle, 10.0, 179.0, None),
                size("cut_diameter", a.cut_diameter, 1.0, 300.0, None),
                size("cut_width", a.cut_width, 0.4, 20.0, None),
                size("cut_depth", a.cut_depth, 0.1, 2.0, Some((0.2, 0.2))),
                size("cut_rim", a.cut_rim, 0.5, 50.0, None),
            ],
            RaftKind::Velcro(v) => vec![
                size("thickness", v.thickness, 1.0, 20.0, Some((3.0, 5.0))),
                size("margin", v.margin, 0.0, 50.0, None),
                size("gap", v.gap, 0.0, 2.0, Some((0.0, 0.1))),
                size("rib_width", v.rib_width, 0.2, 3.0, Some((0.4, 0.5))),
                size("rib_height", v.rib_height, 0.2, 10.0, None),
                size("rib_pitch", v.rib_pitch, 0.5, 20.0, None),
                size("rib_angle", v.rib_angle, -360.0, 360.0, None),
            ],
        }
    }

    pub fn set(&mut self, name: &str, x: f64) -> bool {
        let slot: &mut f64 = match (self, name) {
            (RaftKind::AntiWarp(a), "thickness") => &mut a.thickness,
            (RaftKind::AntiWarp(a), "margin") => &mut a.margin,
            (RaftKind::AntiWarp(a), "gap") => &mut a.gap,
            (RaftKind::AntiWarp(a), "strut_diameter") => &mut a.strut_diameter,
            (RaftKind::AntiWarp(a), "corner_angle") => &mut a.corner_angle,
            (RaftKind::AntiWarp(a), "cut_diameter") => &mut a.cut_diameter,
            (RaftKind::AntiWarp(a), "cut_width") => &mut a.cut_width,
            (RaftKind::AntiWarp(a), "cut_depth") => &mut a.cut_depth,
            (RaftKind::AntiWarp(a), "cut_rim") => &mut a.cut_rim,
            (RaftKind::Velcro(v), "thickness") => &mut v.thickness,
            (RaftKind::Velcro(v), "margin") => &mut v.margin,
            (RaftKind::Velcro(v), "gap") => &mut v.gap,
            (RaftKind::Velcro(v), "rib_width") => &mut v.rib_width,
            (RaftKind::Velcro(v), "rib_height") => &mut v.rib_height,
            (RaftKind::Velcro(v), "rib_pitch") => &mut v.rib_pitch,
            (RaftKind::Velcro(v), "rib_angle") => &mut v.rib_angle,
            _ => return false,
        };
        *slot = x;
        true
    }
}

/// A raft under one body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Raft {
    pub body: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(flatten)]
    pub kind: RaftKind,
    /// The raft's filament slot; the body's own when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u32>,
}

impl Raft {
    pub fn validate(&self) -> Result<(), String> {
        let who = format!(
            "the {} raft of `{}`",
            self.kind.name().replace('_', "-"),
            self.body
        );
        check_sizes(&who, &self.kind.sizes())?;
        match &self.kind {
            RaftKind::AntiWarp(a) => {
                if a.cut_depth > a.thickness - 0.2 + 1e-9 {
                    return Err(format!(
                        "{who}: the cut-out ({} mm deep) must leave at least 0.2 mm of the raft ({} mm) over it",
                        a.cut_depth, a.thickness
                    ));
                }
                if a.cut_diameter < 2.0 * a.cut_width - 1e-9 {
                    return Err(format!(
                        "{who}: the circle of the cut-out ({} mm) must be at least twice as wide as an arm ({} mm)",
                        a.cut_diameter, a.cut_width
                    ));
                }
            }
            RaftKind::Velcro(v) => {
                if v.rib_pitch < v.rib_width + 0.2 - 1e-9 {
                    return Err(format!(
                        "{who}: the ribs ({} mm wide) need at least 0.2 mm of air between them: `rib_pitch` {} is too small",
                        v.rib_width, v.rib_pitch
                    ));
                }
            }
        }
        check_slot(&who, self.slot)
    }
}

pub(crate) fn check_slot(who: &str, slot: Option<u32>) -> Result<(), String> {
    if let Some(k) = slot
        && (k == 0 || k > MAX_SLOTS)
    {
        return Err(format!("{who}: slot {k}: slots are 1 to {MAX_SLOTS}"));
    }
    Ok(())
}

/// What is wrong with the bottom options of a recipe, if anything.
pub fn validate(chamfers: &[ChamferBrim], rafts: &[Raft]) -> Result<(), String> {
    for (i, c) in chamfers.iter().enumerate() {
        if chamfers[..i].iter().any(|o| o.body == c.body) {
            return Err(format!(
                "the body `{}` has two chamfer with brim options",
                c.body
            ));
        }
        c.validate()?;
    }
    for (i, r) in rafts.iter().enumerate() {
        if rafts[..i].iter().any(|o| o.body == r.body) {
            return Err(format!("the body `{}` has two rafts", r.body));
        }
        r.validate()?;
        if r.enabled && chamfers.iter().any(|c| c.enabled && c.body == r.body) {
            return Err(format!(
                "the body `{}` has both a raft and a chamfer with brim: a body on a raft has no edge on the plate (switch one off)",
                r.body
            ));
        }
    }
    Ok(())
}

/// The enabled raft under a body, if any.
pub fn raft_of<'a>(r: &'a Recipe, body: &str) -> Option<&'a Raft> {
    r.rafts.iter().find(|x| x.enabled && x.body == body)
}

/// The enabled chamfer with brim of a body, if any.
pub fn chamfer_of<'a>(r: &'a Recipe, body: &str) -> Option<&'a ChamferBrim> {
    r.chamfer_brims.iter().find(|x| x.enabled && x.body == body)
}

/// The air between a raft and its model: the raft's own, or its interface's.
pub fn raft_gap(r: &Recipe, raft: &Raft) -> f64 {
    interface_on(&r.interfaces, &raft.body, Target::Raft).map_or(raft.kind.gap(), |i| i.gap_mm)
}

/// Whether a mouse ear with chamfer on this body gets its chamfer: the body is printed as its
/// CAD solid (the chamfer is cut on it), has no chamfer with brim (which chamfers every bottom
/// edge itself) and no raft.
pub fn ear_chamfer_applies(r: &Recipe, body: &str) -> bool {
    r.sculpt_printed(body).is_none() && chamfer_of(r, body).is_none() && raft_of(r, body).is_none()
}

/// The corners (on the plate) of the included mouse ears with chamfer of a body.
pub fn chamfered_ear_corners(r: &Recipe, body: &str, placed: &Placed) -> Vec<V2> {
    use crate::support::model::Kind;
    r.supports
        .iter()
        .filter(|x| x.body == body && x.include)
        .filter(|x| matches!(&x.kind, Kind::MouseEar(e) if e.chamfer))
        .map(|x| crate::support::build::plate_xy(placed, x.anchor))
        .collect()
}

/// How far a body is lifted from the plate: the raft under it and the air over the raft.
pub fn lift(r: &Recipe, body: &str) -> f64 {
    raft_of(r, body).map_or(0.0, |x| x.kind.contact_top() + raft_gap(r, x))
}

// ---------------------------------------------------------------------------------------
// The geometry
// ---------------------------------------------------------------------------------------

pub(crate) fn k(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn volume(s: &Shape) -> f64 {
    s.properties().map_or(0.0, |p| p.volume)
}

/// A shape of the body (its own coordinates) where it stands on the plate.
pub fn to_plate(shape: &Shape, p: &Placed) -> Result<Shape, String> {
    let r = &p.rotation;
    place_frame(
        shape,
        p.translation,
        [r[0][2], r[1][2], r[2][2]],
        [r[0][0], r[1][0], r[2][0]],
    )
    .map_err(k)
}

/// A shape on the plate in the body's own coordinates (the body's build transform puts it
/// back).
pub fn to_body(shape: &Shape, p: &Placed) -> Result<Shape, String> {
    let r = &p.rotation;
    let o = apply(&transpose(r), p.translation);
    place_frame(shape, [-o[0], -o[1], -o[2]], r[2], r[0]).map_err(k)
}

/// The faces of a solid on the plate that lie flat at height `z0`, facing down.
pub fn bottom_faces(shape: &Shape, z0: f64) -> Result<Vec<Shape>, String> {
    let mut out = Vec::new();
    for f in shape.faces().map_err(k)? {
        let Ok(n) = face_outward_normal(&f) else {
            continue;
        };
        if n[2] > -1.0 + 1e-7 {
            continue;
        }
        let Some(b) = f.bounding_box().map_err(k)? else {
            continue;
        };
        if (b.min[2] - z0).abs() < 1e-4 && (b.max[2] - z0).abs() < 1e-4 {
            out.push(f);
        }
    }
    Ok(out)
}

/// The shape's outer edges on the plate at `z0` cut with an equal-distance chamfer of `d`.
pub fn chamfer_bottom(shape: &Shape, z0: f64, d: f64) -> Result<Shape, String> {
    chamfer_bottom_at(shape, z0, d, None)
}

/// [`chamfer_bottom`], but only the edges that end in one of the `corners` (x, y on the plate)
/// when they are given (a mouse ear with chamfer chamfers the two edges of its corner).
pub fn chamfer_bottom_at(
    shape: &Shape,
    z0: f64,
    d: f64,
    corners: Option<&[V2]>,
) -> Result<Shape, String> {
    let faces = bottom_faces(shape, z0)?;
    if faces.is_empty() {
        return Err("nothing of the body lies flat on the plate".to_owned());
    }
    let all_faces = shape.faces().map_err(k)?;
    let bottom: Vec<usize> = all_faces
        .iter()
        .enumerate()
        .filter(|(_, f)| faces.iter().any(|b| b.same_as(f)))
        .map(|(i, _)| i)
        .collect();
    let edges = shape.edges().map_err(k)?;
    let owners = shape.edge_faces().map_err(k)?;
    // the outer wires' edges, known by their middle and length (an edge of a face's wire may
    // be the solid's edge the other way round)
    let mut outer: Vec<([f64; 3], f64)> = Vec::new();
    for f in &faces {
        for e in wire_edges(&outer_wire(f).map_err(k)?) {
            outer.push((e.centre().map_err(k)?, e.length().map_err(k)?));
        }
    }
    let mut picked: Vec<usize> = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        let fs = owners.get(i).cloned().unwrap_or_default();
        // on a bottom face and on a face that is not on the plate
        if !(fs.iter().any(|f| bottom.contains(f)) && fs.iter().any(|f| !bottom.contains(f))) {
            continue;
        }
        let (c, l) = (e.centre().map_err(k)?, e.length().map_err(k)?);
        let on_outline = outer
            .iter()
            .any(|(oc, ol)| (ol - l).abs() < 1e-7 && (0..3).all(|j| (oc[j] - c[j]).abs() < 1e-7));
        if !on_outline {
            continue;
        }
        if let Some(corners) = corners {
            let g = e.edge_geometry().map_err(k)?;
            let ends_in = |p: [f64; 3]| {
                (p[2] - z0).abs() < 1e-6
                    && corners
                        .iter()
                        .any(|q| (q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6)
            };
            if !(ends_in(g.first) || ends_in(g.last)) {
                continue;
            }
        }
        picked.push(i);
    }
    if picked.is_empty() {
        return Err("the body has no outer edge on the plate there".to_owned());
    }
    chamfer(shape, &picked, d)
        .map(|s| unify(&s))
        .map_err(|e| format!("the chamfer of {d} mm could not be made on the bottom edges: {e}"))
}

/// The face inside a flat closed wire grown outwards by `d` (round corners).
pub(crate) fn grown_face(wire: &Shape, d: f64) -> Result<Shape, String> {
    let base = face_of_wire(wire).map_err(k)?;
    if d <= 1e-9 {
        return Ok(base);
    }
    let area0 = base.properties().map_err(k)?.area;
    let mut best: Option<(f64, Shape)> = None;
    for s in [d, -d] {
        let Ok(r) = offset_wire(wire, s) else {
            continue;
        };
        let w = r
            .subs(ShapeKind::Wire)
            .ok()
            .and_then(|v| v.into_iter().next())
            .unwrap_or(r);
        let Ok(f) = face_of_wire(&w) else {
            continue;
        };
        let a = f.properties().map_or(0.0, |p| p.area);
        if a > area0 && best.as_ref().is_none_or(|b| a > b.0) {
            best = Some((a, f));
        }
    }
    best.map(|b| b.1)
        .ok_or_else(|| format!("the outline could not be grown by {d} mm"))
}

pub(crate) fn fuse(shapes: &[Shape]) -> Result<Shape, String> {
    match shapes.len() {
        0 => Err("nothing to join".to_owned()),
        1 => Ok(shapes[0].clone()),
        _ => fuse_all(&shapes.iter().collect::<Vec<_>>())
            .map(|s| unify(&s))
            .ok_or_else(|| "the pieces could not be joined".to_owned()),
    }
}

/// The brim of a chamfered body: a flat layer `h` high from `z0` over the footprint's outline
/// grown by `w`, less the body (so it fills the chamfer's wedge and meets the chamfer) and less
/// the footprint's holes.
pub fn brim_of(
    original: &Shape,
    chamfered: &Shape,
    z0: f64,
    h: f64,
    w: f64,
) -> Result<Shape, String> {
    let faces = bottom_faces(original, z0)?;
    let mut slabs = Vec::new();
    let mut holes = Vec::new();
    for f in &faces {
        let outer = outer_wire(f).map_err(k)?;
        slabs.push(extrude(&grown_face(&outer, w)?, [0.0, 0.0, 1.0], h).map_err(k)?);
        for wire in f.subs(ShapeKind::Wire).map_err(k)? {
            if !wire.same_as(&outer) {
                holes.push(
                    extrude(&face_of_wire(&wire).map_err(k)?, [0.0, 0.0, 1.0], h).map_err(k)?,
                );
            }
        }
    }
    let mut brim = fuse(&slabs)?;
    for hole in &holes {
        brim = boolean(&brim, hole, BoolOp::Cut).map_err(k)?;
    }
    boolean(&brim, chamfered, BoolOp::Cut)
        .map(|s| unify(&s))
        .map_err(k)
}

/// The points of the placed body at its lowest level, seen from above.
fn footprint_points(mesh: &Mesh, z0: f64) -> Vec<V2> {
    mesh.points
        .iter()
        .filter(|p| p[2] <= z0 + 1e-6)
        .map(|p| [p[0], p[1]])
        .collect()
}

fn distance_to_hull(p: V2, hull: &[V2]) -> f64 {
    if geom::in_convex(p, hull, 0.0) {
        return 0.0;
    }
    (0..hull.len())
        .map(|i| geom::point_segment(p, hull[i], hull[(i + 1) % hull.len()]))
        .fold(f64::INFINITY, f64::min)
}

/// How far from `c` along the unit direction `u` the hull grown by `m` reaches (exactly, by
/// halving: the hull grown by a circle is convex).
pub fn reach(c: V2, u: V2, hull: &[V2], m: f64) -> f64 {
    let (lo, hi) = hull_box(hull);
    let mut b = geom::dist(lo, hi) + m + 1.0 + geom::dist(c, lo);
    let mut a = 0.0;
    if distance_to_hull(c, hull) > m {
        return 0.0;
    }
    for _ in 0..200 {
        let mid = 0.5 * (a + b);
        if distance_to_hull(geom::add(c, geom::scale(u, mid)), hull) <= m {
            a = mid;
        } else {
            b = mid;
        }
    }
    a
}

fn hull_box(hull: &[V2]) -> (V2, V2) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for q in hull {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    (lo, hi)
}

/// The middle of the footprint's hull (of its box).
pub fn hull_centre(hull: &[V2]) -> V2 {
    let (lo, hi) = hull_box(hull);
    [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1])]
}

/// The directions of the X's arms on the plate: 45, 135, 225 and 315 degrees.
pub fn arm_directions() -> [V2; 4] {
    [45.0_f64, 135.0, 225.0, 315.0].map(|a| geom::dir(a.to_radians()))
}

/// Where the zipper strut of a corner stands: the circle of radius `r` touching both edges
/// of the corner, inside it (its middle `r / sin(angle / 2)` along the corner's bisector).
pub fn strut_at(at: V2, next: V2, prev: V2, angle_deg: f64, r: f64) -> V2 {
    let bis = geom::add(next, prev);
    let l = geom::len(bis);
    let half = 0.5 * angle_deg.to_radians();
    if l < 1e-12 || half.sin() < 1e-12 {
        return at;
    }
    geom::add(at, geom::scale(bis, r / half.sin() / l))
}

pub(crate) fn flat_prism(poly: &[V2], z: f64, h: f64) -> Result<Shape, String> {
    let pts: Vec<[f64; 3]> = poly.iter().map(|q| [q[0], q[1], z]).collect();
    let f = polygon_face(&pts).map_err(k)?;
    extrude(&f, [0.0, 0.0, 1.0], h).map_err(k)
}

/// The raft's plate: the hull grown by `margin`, from 0 to `thickness`. Also its area.
fn raft_plate(hull: &[V2], margin: f64, thickness: f64) -> Result<(Shape, f64), String> {
    let pts: Vec<[f64; 3]> = hull.iter().map(|q| [q[0], q[1], 0.0]).collect();
    let f = polygon_face(&pts).map_err(k)?;
    let outline = outer_wire(&f).map_err(k)?;
    let face = grown_face(&outline, margin)?;
    let area = face.properties().map_err(k)?.area;
    Ok((extrude(&face, [0.0, 0.0, 1.0], thickness).map_err(k)?, area))
}

/// A raft made on the plate, with what it is made of.
#[derive(Debug, Clone, Default)]
pub struct RaftMade {
    /// The raft (plate coordinates), the interface layers taken out when there is one.
    pub shape: Option<Shape>,
    /// The interface layers (plate coordinates).
    pub interface: Option<Shape>,
    /// The raft's outline area seen from above, mm2.
    pub outline_area: f64,
    /// The height of the raft's top where it meets the model (the plate or the ribs).
    pub top: f64,
    /// The air between raft and model.
    pub gap: f64,
    /// Anti-warp: the middle of the cut-out, its radius and each arm's length from the middle.
    pub cut_centre: V2,
    pub cut_radius: f64,
    pub arms: Vec<f64>,
    /// Anti-warp: where the zipper struts stand.
    pub struts: Vec<V2>,
    /// Velcro: how many ribs.
    pub ribs: usize,
    pub notes: Vec<String>,
}

/// Make the raft under a body standing on the plate (`plate`: the body's solid on the plate,
/// lifted; `mesh`: its placed mesh). `gap` is the air to use (the interface's when it has one)
/// and `band` the interface's thickness, if any.
pub fn make_raft(
    raft: &Raft,
    plate: &Shape,
    mesh: &Mesh,
    z0: f64,
    gap: f64,
    band: Option<f64>,
) -> Result<RaftMade, String> {
    let pts = footprint_points(mesh, z0);
    let hull = geom::convex_hull(&pts);
    if hull.len() < 3 {
        return Err("nothing of the body lies flat at its lowest point".to_owned());
    }
    let faces = bottom_faces(plate, z0)?;
    if faces.is_empty() {
        return Err(
            "the body has no flat face at its lowest point to stand on the raft".to_owned(),
        );
    }
    let mut out = RaftMade {
        gap,
        ..RaftMade::default()
    };
    let shape = match &raft.kind {
        RaftKind::AntiWarp(a) => {
            let (slab, area) = raft_plate(&hull, a.margin, a.thickness)?;
            out.outline_area = area;
            out.top = a.thickness;
            let c = hull_centre(&hull);
            out.cut_centre = c;
            // the circle keeps the rim to the edge everywhere
            let inner = if geom::in_convex(c, &hull, 0.0) {
                (0..hull.len())
                    .map(|i| geom::point_segment(c, hull[i], hull[(i + 1) % hull.len()]))
                    .fold(f64::INFINITY, f64::min)
                    + a.margin
            } else {
                0.0
            };
            let mut r = 0.5 * a.cut_diameter;
            if r > inner - a.cut_rim {
                r = inner - a.cut_rim;
                out.notes.push(format!(
                    "The cut-out's circle is made {:.2} mm across (not {}) to keep {} mm of raft round it.",
                    2.0 * r.max(0.0),
                    a.cut_diameter,
                    a.cut_rim
                ));
            }
            let mut raft_shape = slab;
            if r >= a.cut_width - 1e-9 {
                out.cut_radius = r;
                let mut tools = vec![
                    extrude(
                        &circle_face([c[0], c[1], 0.0], [0.0, 0.0, 1.0], r).map_err(k)?,
                        [0.0, 0.0, 1.0],
                        a.cut_depth,
                    )
                    .map_err(k)?,
                ];
                let hw = 0.5 * a.cut_width;
                for u in arm_directions() {
                    let len = reach(c, u, &hull, a.margin) - a.cut_rim;
                    let n = [-u[1], u[0]];
                    // an arm that does not reach out of the circle is left out
                    if len <= (r * r - hw * hw).max(0.0).sqrt() + 1e-6 {
                        out.arms.push(0.0);
                        continue;
                    }
                    out.arms.push(len);
                    let at = |s: f64, t: f64| {
                        geom::add(c, geom::add(geom::scale(u, s), geom::scale(n, t)))
                    };
                    tools.push(flat_prism(
                        &[at(0.0, -hw), at(len, -hw), at(len, hw), at(0.0, hw)],
                        0.0,
                        a.cut_depth,
                    )?);
                }
                let pocket = fuse(&tools)?;
                raft_shape = boolean(&raft_shape, &pocket, BoolOp::Cut).map_err(k)?;
            } else {
                out.notes.push(
                    "There is no room for the cut-out: the raft is too small for it.".to_owned(),
                );
            }
            // the zipper struts under the outer corners
            if gap > 1e-9 {
                let flat = Mesh::new(
                    mesh.points
                        .iter()
                        .map(|p| [p[0], p[1], p[2] - z0])
                        .collect(),
                    mesh.triangles.clone(),
                );
                let rs = 0.5 * a.strut_diameter;
                let mut posts = vec![raft_shape];
                for corner in bed_corners(&flat) {
                    if corner.angle >= a.corner_angle {
                        continue;
                    }
                    let p = strut_at(corner.at, corner.next, corner.prev, corner.angle, rs);
                    out.struts.push(p);
                    posts.push(
                        cylinder(rs, gap, [p[0], p[1], a.thickness], [0.0, 0.0, 1.0]).map_err(k)?,
                    );
                }
                out.struts
                    .sort_by(|p, q| p[0].total_cmp(&q[0]).then(p[1].total_cmp(&q[1])));
                fuse(&posts)?
            } else {
                raft_shape
            }
        }
        RaftKind::Velcro(v) => {
            let (slab, area) = raft_plate(&hull, v.margin, v.thickness)?;
            out.outline_area = area;
            out.top = v.thickness + v.rib_height;
            let c = hull_centre(&hull);
            let along = geom::dir(v.rib_angle.to_radians());
            let across = [-along[1], along[0]];
            let (lo_n, hi_n) = hull
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
                    let s = geom::dot(geom::sub(*q, c), across);
                    (a.min(s), b.max(s))
                });
            let (blo, bhi) = hull_box(&hull);
            let long = geom::dist(blo, bhi) + 10.0;
            let hw = 0.5 * v.rib_width;
            let first = ((lo_n + hw) / v.rib_pitch).ceil() as i64;
            let last = ((hi_n - hw) / v.rib_pitch).floor() as i64;
            let mut stripes = Vec::new();
            for j in first..=last {
                let s = j as f64 * v.rib_pitch;
                let at = |u: f64, t: f64| {
                    geom::add(
                        c,
                        geom::add(geom::scale(along, u), geom::scale(across, s + t)),
                    )
                };
                stripes.push(flat_prism(
                    &[at(-long, -hw), at(long, -hw), at(long, hw), at(-long, hw)],
                    v.thickness,
                    v.rib_height,
                )?);
            }
            out.ribs = stripes.len();
            if stripes.is_empty() {
                out.notes
                    .push("The footprint is too narrow for a rib.".to_owned());
                slab
            } else {
                // the ribs only under the model's bottom faces
                let mut under = Vec::new();
                for f in &faces {
                    let down = translate(f, [0.0, 0.0, v.thickness - z0]).map_err(k)?;
                    under.push(extrude(&down, [0.0, 0.0, 1.0], v.rib_height).map_err(k)?);
                }
                let under = fuse(&under)?;
                let stripes = fuse(&stripes)?;
                let ribs = boolean(&stripes, &under, BoolOp::Intersect).map_err(k)?;
                fuse(&[slab, ribs])?
            }
        }
    };
    // the interface: the raft's top layers under the model
    match band {
        Some(t) if t > 1e-9 => {
            let mut tools = Vec::new();
            for f in &faces {
                let down = translate(f, [0.0, 0.0, out.top - t - z0]).map_err(k)?;
                tools.push(extrude(&down, [0.0, 0.0, 1.0], t + gap + 0.5).map_err(k)?);
            }
            let tool = fuse(&tools)?;
            let layers = boolean(&shape, &tool, BoolOp::Intersect).map_err(k)?;
            let rest = boolean(&shape, &tool, BoolOp::Cut).map_err(k)?;
            out.interface = Some(unify(&layers));
            out.shape = Some(unify(&rest));
        }
        _ => out.shape = Some(shape),
    }
    Ok(out)
}

/// What a body's bottom option came to, for the answers.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub body: String,
    /// `chamfer_brim`, `ear_chamfer`, `anti_warp` or `velcro`.
    pub what: &'static str,
    pub problem: Option<String>,
    pub notes: Vec<String>,
    /// Chamfer: the body before and after, and the brim, mm3.
    pub body_mm3: f64,
    pub chamfered_mm3: f64,
    pub brim_mm3: f64,
    /// Raft: the raft and its interface layers, mm3.
    pub raft_mm3: f64,
    pub interface_mm3: f64,
    pub lift: f64,
    pub raft: Option<RaftMade>,
}

/// One solid a bottom option adds (in the body's own coordinates).
#[derive(Debug, Clone)]
pub struct Extra {
    /// `brim`, `raft` or `raft_interface`.
    pub kind: &'static str,
    pub name: String,
    pub slot: u32,
    pub shape: Shape,
}

/// What a body's bottom option makes of it: the body changed (chamfered) and the solids added.
#[derive(Debug, Clone)]
pub struct Made {
    pub body: Option<Shape>,
    pub extra: Vec<Extra>,
    pub report: Report,
}

/// Work out the bottom option of a body (`shape` and `mesh` in its own coordinates), if it
/// has one.
pub fn make(
    recipe: &Recipe,
    name: &str,
    shape: &Shape,
    mesh: &Mesh,
    placed: &Placed,
) -> Option<Made> {
    let plan_slot = recipe.plan(name).slot;
    let z0 = placed.min[2];
    let mut report = Report {
        body: name.to_owned(),
        lift: lift(recipe, name),
        body_mm3: volume(shape),
        ..Report::default()
    };
    if let Some(c) = chamfer_of(recipe, name) {
        report.what = "chamfer_brim";
        report.notes = notes(&c.sizes());
        let work = || -> Result<(Shape, Shape, f64, f64), String> {
            let plate = to_plate(shape, placed)?;
            let chamfered = chamfer_bottom(&plate, z0, c.chamfer)?;
            let brim = brim_of(&plate, &chamfered, z0, c.brim_height, c.brim_width)?;
            Ok((
                to_body(&chamfered, placed)?,
                to_body(&brim, placed)?,
                volume(&chamfered),
                volume(&brim),
            ))
        };
        return Some(match work() {
            Ok((body, brim, v_body, v_brim)) => {
                report.chamfered_mm3 = v_body;
                report.brim_mm3 = v_brim;
                Made {
                    body: Some(body),
                    extra: vec![Extra {
                        kind: "brim",
                        name: format!("{name} - Brim"),
                        slot: c.slot.unwrap_or(plan_slot),
                        shape: brim,
                    }],
                    report,
                }
            }
            Err(e) => {
                report.problem = Some(e);
                Made {
                    body: None,
                    extra: Vec::new(),
                    report,
                }
            }
        });
    }
    // mouse ears with chamfer: the two bottom edges of each ear's corner are chamfered
    let corners = if ear_chamfer_applies(recipe, name) {
        chamfered_ear_corners(recipe, name, placed)
    } else {
        Vec::new()
    };
    if !corners.is_empty() {
        report.what = "ear_chamfer";
        let d = crate::support::model::EAR_CHAMFER;
        let work = || -> Result<(Shape, f64), String> {
            let plate = to_plate(shape, placed)?;
            let chamfered = chamfer_bottom_at(&plate, z0, d, Some(&corners))?;
            let v = volume(&chamfered);
            Ok((to_body(&chamfered, placed)?, v))
        };
        return Some(match work() {
            Ok((body, v)) => {
                report.chamfered_mm3 = v;
                Made {
                    body: Some(body),
                    extra: Vec::new(),
                    report,
                }
            }
            Err(e) => {
                report.problem = Some(e);
                Made {
                    body: None,
                    extra: Vec::new(),
                    report,
                }
            }
        });
    }
    let raft = raft_of(recipe, name)?;
    report.what = raft.kind.name();
    report.notes = notes(&raft.kind.sizes());
    let interface = interface_on(&recipe.interfaces, name, Target::Raft);
    let gap = raft_gap(recipe, raft);
    let slot = raft.slot.unwrap_or(plan_slot);
    let work = || -> Result<RaftMade, String> {
        let plate = to_plate(shape, placed)?;
        make_raft(
            raft,
            &plate,
            &placed.mesh(mesh),
            z0,
            gap,
            interface.map(|i| i.thickness()),
        )
    };
    let mut extra = Vec::new();
    match work() {
        Ok(m) => {
            report.notes.extend(m.notes.iter().cloned());
            if let Some(s) = &m.shape {
                report.raft_mm3 = volume(s);
                match to_body(s, placed) {
                    Ok(b) => extra.push(Extra {
                        kind: "raft",
                        name: format!("{name} - Raft"),
                        slot,
                        shape: b,
                    }),
                    Err(e) => report.problem = Some(e),
                }
            }
            if let (Some(s), Some(i)) = (&m.interface, interface) {
                report.interface_mm3 = volume(s);
                match to_body(s, placed) {
                    Ok(b) => extra.push(Extra {
                        kind: "raft_interface",
                        name: format!("{name} - Raft interface"),
                        slot: i.slot,
                        shape: b,
                    }),
                    Err(e) => report.problem = Some(e),
                }
            }
            report.raft = Some(m);
        }
        Err(e) => report.problem = Some(e),
    }
    Some(Made {
        body: None,
        extra,
        report,
    })
}

fn r4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn p2(p: V2) -> serde_json::Value {
    serde_json::json!([r4(p[0]), r4(p[1])])
}

/// The options of a recipe as they are set (nothing worked out): for `print.get`.
pub fn options_json(recipe: &Recipe) -> serde_json::Value {
    use serde_json::json;
    let sizes = |v: Vec<Size>| -> serde_json::Map<String, serde_json::Value> {
        v.into_iter()
            .map(|z| (z.name.to_owned(), json!(z.value)))
            .collect()
    };
    json!({
        "chamfer_brims": recipe.chamfer_brims.iter().map(|c| json!({
            "body": c.body, "enabled": c.enabled, "slot": c.slot,
            "sizes": sizes(c.sizes()), "meets_inside_mm": r4(c.meets_inside()),
        })).collect::<Vec<_>>(),
        "rafts": recipe.rafts.iter().map(|r| json!({
            "body": r.body, "enabled": r.enabled, "type": r.kind.name(), "slot": r.slot,
            "sizes": sizes(r.kind.sizes()), "lift_mm": r4(lift(recipe, &r.body)),
        })).collect::<Vec<_>>(),
    })
}

/// A worked-out option, as the answers give it.
pub fn report_json(r: &Report) -> serde_json::Value {
    use serde_json::json;
    let mut v = json!({
        "body": r.body,
        "type": r.what,
        "problem": r.problem,
        "notes": r.notes,
        "lift_mm": r4(r.lift),
    });
    if r.what == "chamfer_brim" || r.what == "ear_chamfer" {
        v["body_mm3"] = json!(r4(r.body_mm3));
        v["chamfered_mm3"] = json!(r4(r.chamfered_mm3));
        v["removed_mm3"] = json!(r4(r.body_mm3 - r.chamfered_mm3));
        v["brim_mm3"] = json!(r4(r.brim_mm3));
    } else {
        v["raft_mm3"] = json!(r4(r.raft_mm3));
        v["interface_mm3"] = json!(r4(r.interface_mm3));
        if let Some(m) = &r.raft {
            v["outline_area_mm2"] = json!(r4(m.outline_area));
            v["top_mm"] = json!(r4(m.top));
            v["gap_mm"] = json!(r4(m.gap));
            if r.what == "anti_warp" {
                v["cut_centre"] = p2(m.cut_centre);
                v["cut_radius_mm"] = json!(r4(m.cut_radius));
                v["arms_mm"] = json!(m.arms.iter().map(|a| r4(*a)).collect::<Vec<_>>());
                v["struts"] = json!(m.struts.iter().map(|p| p2(*p)).collect::<Vec<_>>());
            } else {
                v["ribs"] = json!(m.ribs);
            }
        }
    }
    v
}
