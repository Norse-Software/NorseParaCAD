//! Cavities cut into the printed body (F16.10k): the three internal-cavity switches
//! (`preslicer.md`, toggles 2, 5 and 6), built as **experimental** until a print has shown that
//! they work. The model stays as modelled; the cavities exist only in the printed object (the
//! 3MF), so they are made the way the chamfer and the rafts are: on the exact solid with the
//! geometry kernel, in plate coordinates, and turned back into the body's own coordinates.
//!
//! * **Sub-Surface Checkerboard Relief** ([`Checkerboard`]): a grid of thin slits (recommended 0.4 to
//!   0.8 mm wide, 0.5 mm high) cut inside the body from `start_z` (0.5 mm) over the bottom, so
//!   the first layers stay whole against the plate and the slicer must divide the layers over
//!   them into separate squares (at most `pitch`, recommended 20 to 25 mm, across). The footprint is
//!   divided evenly: `ceil(width / pitch)` squares along X, likewise along Y. The slits stop
//!   `wall` short of the outer wall (and of holes) and keep `wall` of material over them.
//! * **Infill Stress Breakers** ([`StressBreakers`]): `count` (recommended 4) closed vertical cylinders
//!   of diameter 1 to 2 mm, evenly spread over the footprint (or at the given `positions`),
//!   starting `bottom_margin` (1.5 mm) over the bottom and ending `top_margin` (1.5 mm) under the
//!   top of the body where they stand, with `wall` of material round them; so they cannot be
//!   seen from outside. A place without room is left out (said in the answer).
//! * **Corrugated / Indented Sidewalls** ([`Corrugated`]): vertical grooves (recommended 0.5 to 1.0 mm
//!   deep, 1.0 mm wide or less) every `pitch` along long straight vertical walls (flat,
//!   rectangular faces at least `min_length` long); on the outside of the body, the inside
//!   (walls of pockets and holes) or both. A groove that would leave less than `wall` of material
//!   behind it is left out.
//!
//! Every number is a parameter. The recommended ranges only warn; the hard limits refuse nonsense. The
//! measure of strength lost is geometric: the part of the cross-section left at the weakest
//! layer ([`Strength`]); the print check warns under [`WARN_BELOW`].

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_kernel::{BoolOp, Kind as ShapeKind, Shape, SurfaceType, boolean, box_shape, cylinder};
use sf_kernel::{extrude, face_outward_normal, outer_wire, translate, unify};
use sf_sculpt::export::Mesh;

use crate::bottom::{Size, check_sizes, flat_prism, fuse, grown_face, k, size, to_body, to_plate};
use crate::bottom::{bottom_faces, volume};
use crate::model::Recipe;
use crate::place::Placed;

fn yes() -> bool {
    true
}

type R<T> = Result<T, String>;

/// The remaining cross-section under this share of the whole at the weakest layer is a warning.
pub const WARN_BELOW: f64 = 0.8;

/// The names of the cavity kinds as the commands take them, in the order they are applied.
pub const KINDS: [&str; 3] = ["checkerboard", "stress_breakers", "corrugated"];

/// A cylinder cavity shorter than this is not made, mm.
pub const MIN_CYLINDER: f64 = 1.0;

/// The thickness of the slice a cross-section is measured over, mm.
const SLICE: f64 = 0.05;

// ---------------------------------------------------------------------------------------
// The options
// ---------------------------------------------------------------------------------------

/// The slits of the checkerboard relief, mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Checkerboard {
    /// The slits' width (recommended 0.4 to 0.8).
    pub slit_width: f64,
    /// The slits' height (recommended 0.5).
    pub height: f64,
    /// How far over the bottom the slits start (recommended 0.5).
    pub start_z: f64,
    /// The most a square between the slits measures across (recommended 20 to 25).
    pub pitch: f64,
    /// The material left to the outer wall, to holes and over the slits.
    pub wall: f64,
}

impl Default for Checkerboard {
    fn default() -> Self {
        Checkerboard {
            slit_width: 0.6,
            height: 0.5,
            start_z: 0.5,
            pitch: 25.0,
            wall: 1.2,
        }
    }
}

/// The hidden cylinders of the infill stress breakers, mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StressBreakers {
    /// The cylinders' diameter (recommended 1 to 2).
    pub diameter: f64,
    /// How many (recommended 4); a whole number.
    pub count: f64,
    /// How far over the bottom they start (recommended 1.5).
    pub bottom_margin: f64,
    /// How far under the top they end (recommended 1.5).
    pub top_margin: f64,
    /// The material left round them.
    pub wall: f64,
    /// Where they stand, as offsets (x, y) from the middle of the footprint on the plate; empty:
    /// spread evenly over the footprint.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<[f64; 2]>,
}

impl Default for StressBreakers {
    fn default() -> Self {
        StressBreakers {
            diameter: 1.5,
            count: 4.0,
            bottom_margin: 1.5,
            top_margin: 1.5,
            wall: 1.2,
            positions: Vec::new(),
        }
    }
}

/// Which walls get grooves.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The outside of the body.
    #[default]
    Outside,
    /// The walls of pockets and holes (the outside stays smooth).
    Inside,
    Both,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Outside => "outside",
            Side::Inside => "inside",
            Side::Both => "both",
        }
    }

    pub fn parse(text: &str) -> Option<Side> {
        Some(match text {
            "outside" => Side::Outside,
            "inside" => Side::Inside,
            "both" => Side::Both,
            _ => return None,
        })
    }
}

/// The grooves of the corrugated sidewalls, mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Corrugated {
    /// How deep a groove goes into the wall (recommended 0.5 to 1.0).
    pub depth: f64,
    /// How wide a groove is (recommended 1.0 or less).
    pub width: f64,
    /// From the middle of one groove to the next.
    pub pitch: f64,
    /// A wall counts as long from this length.
    pub min_length: f64,
    /// The first and last groove stand at least this far from the wall's ends.
    pub end_margin: f64,
    /// How far over the bottom the grooves start (0: from the plate).
    pub start_z: f64,
    /// How far under the top they end (0: to the top).
    pub top_margin: f64,
    /// The material that must be left behind a groove.
    pub wall: f64,
    pub side: Side,
}

impl Default for Corrugated {
    fn default() -> Self {
        Corrugated {
            depth: 0.6,
            width: 0.8,
            pitch: 10.0,
            min_length: 30.0,
            end_margin: 5.0,
            start_z: 0.0,
            top_margin: 0.0,
            wall: 1.2,
            side: Side::Outside,
        }
    }
}

/// The kind of cavity and its numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CavityKind {
    Checkerboard(Checkerboard),
    StressBreakers(StressBreakers),
    Corrugated(Corrugated),
}

impl CavityKind {
    pub fn name(&self) -> &'static str {
        match self {
            CavityKind::Checkerboard(_) => "checkerboard",
            CavityKind::StressBreakers(_) => "stress_breakers",
            CavityKind::Corrugated(_) => "corrugated",
        }
    }

    pub fn new(name: &str) -> Option<CavityKind> {
        Some(match name {
            "checkerboard" => CavityKind::Checkerboard(Checkerboard::default()),
            "stress_breakers" => CavityKind::StressBreakers(StressBreakers::default()),
            "corrugated" => CavityKind::Corrugated(Corrugated::default()),
            _ => return None,
        })
    }

    /// The order the kinds are cut in.
    pub fn order(&self) -> usize {
        KINDS.iter().position(|n| *n == self.name()).unwrap_or(0)
    }

    pub fn sizes(&self) -> Vec<Size> {
        match self {
            CavityKind::Checkerboard(c) => vec![
                size("slit_width", c.slit_width, 0.2, 3.0, Some((0.4, 0.8))),
                size("height", c.height, 0.1, 2.0, Some((0.5, 0.5))),
                size("start_z", c.start_z, 0.2, 5.0, Some((0.5, 0.5))),
                size("pitch", c.pitch, 5.0, 200.0, Some((20.0, 25.0))),
                size("wall", c.wall, 0.4, 10.0, None),
            ],
            CavityKind::StressBreakers(c) => vec![
                size("diameter", c.diameter, 0.4, 10.0, Some((1.0, 2.0))),
                size("count", c.count, 1.0, 25.0, Some((4.0, 4.0))),
                size(
                    "bottom_margin",
                    c.bottom_margin,
                    0.2,
                    20.0,
                    Some((1.5, 1.5)),
                ),
                size("top_margin", c.top_margin, 0.2, 20.0, Some((1.5, 1.5))),
                size("wall", c.wall, 0.4, 10.0, None),
            ],
            CavityKind::Corrugated(c) => vec![
                size("depth", c.depth, 0.1, 5.0, Some((0.5, 1.0))),
                size("width", c.width, 0.2, 5.0, Some((0.2, 1.0))),
                size("pitch", c.pitch, 2.0, 500.0, None),
                size("min_length", c.min_length, 5.0, 2000.0, None),
                size("end_margin", c.end_margin, 0.0, 200.0, None),
                size("start_z", c.start_z, 0.0, 100.0, None),
                size("top_margin", c.top_margin, 0.0, 100.0, None),
                size("wall", c.wall, 0.4, 10.0, None),
            ],
        }
    }

    /// Set a size by name (false: this kind has no such size).
    pub fn set(&mut self, name: &str, x: f64) -> bool {
        let slot: &mut f64 = match (self, name) {
            (CavityKind::Checkerboard(c), "slit_width") => &mut c.slit_width,
            (CavityKind::Checkerboard(c), "height") => &mut c.height,
            (CavityKind::Checkerboard(c), "start_z") => &mut c.start_z,
            (CavityKind::Checkerboard(c), "pitch") => &mut c.pitch,
            (CavityKind::Checkerboard(c), "wall") => &mut c.wall,
            (CavityKind::StressBreakers(c), "diameter") => &mut c.diameter,
            (CavityKind::StressBreakers(c), "count") => &mut c.count,
            (CavityKind::StressBreakers(c), "bottom_margin") => &mut c.bottom_margin,
            (CavityKind::StressBreakers(c), "top_margin") => &mut c.top_margin,
            (CavityKind::StressBreakers(c), "wall") => &mut c.wall,
            (CavityKind::Corrugated(c), "depth") => &mut c.depth,
            (CavityKind::Corrugated(c), "width") => &mut c.width,
            (CavityKind::Corrugated(c), "pitch") => &mut c.pitch,
            (CavityKind::Corrugated(c), "min_length") => &mut c.min_length,
            (CavityKind::Corrugated(c), "end_margin") => &mut c.end_margin,
            (CavityKind::Corrugated(c), "start_z") => &mut c.start_z,
            (CavityKind::Corrugated(c), "top_margin") => &mut c.top_margin,
            (CavityKind::Corrugated(c), "wall") => &mut c.wall,
            _ => return false,
        };
        *slot = x;
        true
    }
}

/// One cavity option of one body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cavity {
    pub body: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(flatten)]
    pub kind: CavityKind,
}

impl Cavity {
    pub fn validate(&self) -> Result<(), String> {
        let who = format!(
            "the {} cavity of `{}`",
            self.kind.name().replace('_', " "),
            self.body
        );
        check_sizes(&who, &self.kind.sizes())?;
        match &self.kind {
            CavityKind::Checkerboard(c) => {
                if c.pitch < 2.0 * c.slit_width + 1.0 {
                    return Err(format!(
                        "{who}: the squares ({} mm) must be much wider than a slit ({} mm)",
                        c.pitch, c.slit_width
                    ));
                }
            }
            CavityKind::StressBreakers(c) => {
                if c.count.fract() != 0.0 {
                    return Err(format!(
                        "{who}: `count` must be a whole number, not {}",
                        c.count
                    ));
                }
                for (i, p) in c.positions.iter().enumerate() {
                    if !(p[0].is_finite() && p[1].is_finite()) {
                        return Err(format!("{who}: position {} is not a number", i + 1));
                    }
                }
                if !c.positions.is_empty() && c.positions.len() > 25 {
                    return Err(format!("{who}: at most 25 positions"));
                }
            }
            CavityKind::Corrugated(c) => {
                if c.pitch < 2.0 * c.width {
                    return Err(format!(
                        "{who}: the grooves ({} mm wide) need at least their own width of wall between them: `pitch` {} is too small",
                        c.width, c.pitch
                    ));
                }
                if c.min_length < 2.0 * c.end_margin + c.width {
                    return Err(format!(
                        "{who}: a wall of `min_length` {} mm must have room for one groove between the end margins ({} mm each)",
                        c.min_length, c.end_margin
                    ));
                }
            }
        }
        Ok(())
    }
}

/// What is wrong with the cavity options of a recipe, if anything.
pub fn validate(list: &[Cavity]) -> Result<(), String> {
    for (i, c) in list.iter().enumerate() {
        if list[..i]
            .iter()
            .any(|o| o.body == c.body && o.kind.name() == c.kind.name())
        {
            return Err(format!(
                "the body `{}` has two {} cavity options",
                c.body,
                c.kind.name().replace('_', " ")
            ));
        }
        c.validate()?;
    }
    Ok(())
}

/// The enabled cavity options of a body, in the order they are cut.
pub fn of_body<'a>(r: &'a Recipe, body: &str) -> Vec<&'a Cavity> {
    let mut v: Vec<&Cavity> = r
        .cavities
        .iter()
        .filter(|c| c.enabled && c.body == body)
        .collect();
    v.sort_by_key(|c| c.kind.order());
    v
}

fn r4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

/// The options of a recipe as they are set (nothing worked out): for `print.get` and
/// `print.cavity_list`.
pub fn options_json(recipe: &Recipe) -> Value {
    Value::Array(
        recipe
            .cavities
            .iter()
            .map(|c| {
                let sizes: serde_json::Map<String, Value> = c
                    .kind
                    .sizes()
                    .into_iter()
                    .map(|z| (z.name.to_owned(), json!(z.value)))
                    .collect();
                // the hard limits, the recommended range and the default of every number (for the window)
                let fresh = CavityKind::new(c.kind.name()).map(|k| k.sizes()).unwrap_or_default();
                let limits: serde_json::Map<String, Value> = c
                    .kind
                    .sizes()
                    .into_iter()
                    .map(|z| {
                        let default = fresh.iter().find(|f| f.name == z.name).map(|f| f.value);
                        (
                            z.name.to_owned(),
                            json!({"min": z.min, "max": z.max, "recommended": z.recommended.map(|m| [m.0, m.1]), "default": default}),
                        )
                    })
                    .collect();
                let mut v = json!({
                    "body": c.body, "enabled": c.enabled, "type": c.kind.name(),
                    "experimental": true, "sizes": sizes, "limits": limits,
                });
                match &c.kind {
                    CavityKind::StressBreakers(s) => v["positions"] = json!(s.positions),
                    CavityKind::Corrugated(g) => v["side"] = json!(g.side.as_str()),
                    CavityKind::Checkerboard(_) => {}
                }
                v
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------------------
// What was made
// ---------------------------------------------------------------------------------------

/// What one cavity option came to.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub body: String,
    pub kind: &'static str,
    pub problem: Option<String>,
    pub notes: Vec<String>,
    /// Sizes outside the recommended ranges (allowed, but said).
    pub ranges: Vec<String>,
    /// How many slits (lines), cylinders or grooves were made.
    pub count: usize,
    /// What was taken out of the body, mm3 (from the exact solids).
    pub removed_mm3: f64,
    /// Kind-specific numbers (positions, lines, lengths).
    pub details: Value,
    /// The heights (mm over the bottom of the body) the cavities occupy.
    pub band: Option<(f64, f64)>,
}

impl Report {
    /// Whether it changed the body.
    pub fn applied(&self) -> bool {
        self.problem.is_none() && self.count > 0
    }
}

/// How much of the cross-section is left at the weakest layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Strength {
    /// 1.0: nothing taken out.
    pub remaining: f64,
    /// The height of that layer over the bottom of the body, mm.
    pub weakest_z: f64,
    /// Every layer measured: (height over the bottom, remaining share).
    pub samples: Vec<(f64, f64)>,
}

/// The cavities of one body, as worked out.
#[derive(Debug, Clone, Default)]
pub struct BodyCavities {
    pub body: String,
    pub reports: Vec<Report>,
    pub strength: Option<Strength>,
    pub before_mm3: f64,
    pub after_mm3: f64,
    /// The solids taken out by each applied kind, and the body before any cut, both in plate
    /// coordinates (for [`BodyCavities::removed_solids`]).
    pub(crate) tools: Vec<(&'static str, Shape)>,
    pub(crate) plate_before: Option<Shape>,
}

impl BodyCavities {
    /// What was taken out, per applied kind, in plate coordinates: the slits, the cylinders, the
    /// grooves (a groove tool reaches out of the wall, so it is cut to the body). Worked out on
    /// request; the view's x-ray uses it.
    pub fn removed_solids(&self) -> Vec<(&'static str, Shape)> {
        let mut out = Vec::new();
        for (kind, tool) in &self.tools {
            let solid = match (&self.plate_before, *kind) {
                (Some(whole), "corrugated") => match boolean(tool, whole, BoolOp::Intersect) {
                    Ok(s) => s,
                    Err(_) => continue,
                },
                _ => tool.clone(),
            };
            out.push((*kind, solid));
        }
        out
    }

    /// The kinds that changed the body.
    pub fn applied_kinds(&self) -> Vec<&'static str> {
        self.reports
            .iter()
            .filter(|r| r.applied())
            .map(|r| r.kind)
            .collect()
    }

    /// The remaining share of the weakest layer, 1.0 when nothing was cut.
    pub fn remaining(&self) -> f64 {
        self.strength.as_ref().map_or(1.0, |s| s.remaining)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "body": self.body,
            "experimental": true,
            "volume_before_mm3": r4(self.before_mm3),
            "volume_after_mm3": r4(self.after_mm3),
            "removed_mm3": r4(self.before_mm3 - self.after_mm3),
            "cavities": self.reports.iter().map(report_json).collect::<Vec<_>>(),
            "strength": self.strength.as_ref().map(|s| json!({
                "remaining_fraction": r4(s.remaining),
                "weakest_z_mm": r4(s.weakest_z),
                "warn_below": WARN_BELOW,
                "samples": s.samples.iter().map(|(z, f)| json!([r4(*z), r4(*f)])).collect::<Vec<_>>(),
            })),
        })
    }
}

/// One worked-out cavity, as the answers give it.
pub fn report_json(r: &Report) -> Value {
    json!({
        "body": r.body,
        "type": r.kind,
        "experimental": true,
        "applied": r.applied(),
        "problem": r.problem,
        "notes": r.notes,
        "outside_recommended_range": r.ranges,
        "count": r.count,
        "removed_mm3": r4(r.removed_mm3),
        "band_mm": r.band.map(|(a, b)| json!([r4(a), r4(b)])),
        "details": r.details,
    })
}

struct Done {
    shape: Shape,
    /// The solid that was taken out (plate coordinates), for the x-ray view.
    tool: Shape,
    count: usize,
    notes: Vec<String>,
    details: Value,
    /// Absolute heights on the plate.
    band: Option<(f64, f64)>,
}

// ---------------------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------------------

fn prism(poly: &[[f64; 2]], z: f64, h: f64) -> R<Shape> {
    flat_prism(poly, z, h)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> [[f64; 2]; 4] {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The faces of a solid that lie flat at height `z`, facing up.
fn top_faces(shape: &Shape, z: f64) -> R<Vec<Shape>> {
    let mut out = Vec::new();
    for f in shape.faces().map_err(k)? {
        let Ok(n) = face_outward_normal(&f) else {
            continue;
        };
        if n[2] < 1.0 - 1e-7 {
            continue;
        }
        let Some(b) = f.bounding_box().map_err(k)? else {
            continue;
        };
        if (b.min[2] - z).abs() < 1e-4 && (b.max[2] - z).abs() < 1e-4 {
            out.push(f);
        }
    }
    Ok(out)
}

/// The face inside a closed flat wire shrunk by `d` (the smaller of the two offsets).
fn shrunk_face(wire: &Shape, d: f64) -> R<Shape> {
    let base = sf_kernel::face_of_wire(wire).map_err(k)?;
    let area0 = base.properties().map_err(k)?.area;
    let mut best: Option<(f64, Shape)> = None;
    for s in [d, -d] {
        let Ok(r) = sf_kernel::offset_wire(wire, s) else {
            continue;
        };
        let w = r
            .subs(ShapeKind::Wire)
            .ok()
            .and_then(|v| v.into_iter().next())
            .unwrap_or(r);
        let Ok(f) = sf_kernel::face_of_wire(&w) else {
            continue;
        };
        let a = f.properties().map_or(f64::INFINITY, |p| p.area);
        if a < area0 && best.as_ref().is_none_or(|b| a < b.0) {
            best = Some((a, f));
        }
    }
    best.map(|b| b.1).ok_or_else(|| {
        format!("the outline could not be shrunk by {d} mm (the section is too narrow)")
    })
}

/// The prism `h` high of a flat section face (moved by `shift` along Z first), shrunk by `wall`
/// at its outline and grown by `wall` at its holes: where a cavity may be.
fn inset_prism(face: &Shape, wall: f64, shift: f64, h: f64) -> R<Shape> {
    let up = [0.0, 0.0, 1.0];
    let outer = outer_wire(face).map_err(k)?;
    let small = shrunk_face(&outer, wall)?;
    let small = translate(&small, [0.0, 0.0, shift]).map_err(k)?;
    let mut region = extrude(&small, up, h).map_err(k)?;
    for wire in face.subs(ShapeKind::Wire).map_err(k)? {
        if wire.same_as(&outer) {
            continue;
        }
        let big = grown_face(&wire, wall)?;
        let big = translate(&big, [0.0, 0.0, shift]).map_err(k)?;
        let hole = extrude(&big, up, h).map_err(k)?;
        region = boolean(&region, &hole, BoolOp::Cut).map_err(k)?;
    }
    Ok(region)
}

/// The places along a vertical line through (x, y) where it is inside the mesh: pairs of
/// heights. None when the crossings do not pair up (the line grazes an edge or the mesh is
/// open).
fn column(m: &Mesh, x: f64, y: f64) -> Option<Vec<(f64, f64)>> {
    // a tiny fixed nudge, so a line through a shared edge does not count twice
    let (x, y) = (x + 1.2345e-7, y + 0.7654e-7);
    let mut zs: Vec<f64> = Vec::new();
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.points[i as usize]);
        if x < a[0].min(b[0]).min(c[0])
            || x > a[0].max(b[0]).max(c[0])
            || y < a[1].min(b[1]).min(c[1])
            || y > a[1].max(b[1]).max(c[1])
        {
            continue;
        }
        let (e1x, e1y, e2x, e2y) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
        let d = e1x * e2y - e2x * e1y;
        if d.abs() < 1e-14 {
            continue;
        }
        let u = ((x - a[0]) * e2y - e2x * (y - a[1])) / d;
        let v = (e1x * (y - a[1]) - (x - a[0]) * e1y) / d;
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
            zs.push(a[2] + u * (b[2] - a[2]) + v * (c[2] - a[2]));
        }
    }
    zs.sort_by(f64::total_cmp);
    if zs.len() % 2 == 1 {
        return None;
    }
    Some(zs.chunks(2).map(|p| (p[0], p[1])).collect())
}

/// Whether a ray from `from` along the unit horizontal `dir` meets the mesh.
fn ray_hits(m: &Mesh, from: [f64; 3], dir: [f64; 3]) -> bool {
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.points[i as usize]);
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let p = [
            dir[1] * e2[2] - dir[2] * e2[1],
            dir[2] * e2[0] - dir[0] * e2[2],
            dir[0] * e2[1] - dir[1] * e2[0],
        ];
        let det = e1[0] * p[0] + e1[1] * p[1] + e1[2] * p[2];
        if det.abs() < 1e-12 {
            continue;
        }
        let s = [from[0] - a[0], from[1] - a[1], from[2] - a[2]];
        let u = (s[0] * p[0] + s[1] * p[1] + s[2] * p[2]) / det;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = [
            s[1] * e1[2] - s[2] * e1[1],
            s[2] * e1[0] - s[0] * e1[2],
            s[0] * e1[1] - s[1] * e1[0],
        ];
        let v = (dir[0] * q[0] + dir[1] * q[1] + dir[2] * q[2]) / det;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = (e2[0] * q[0] + e2[1] * q[1] + e2[2] * q[2]) / det;
        if t > 1e-6 {
            return true;
        }
    }
    false
}

/// The footprint of the body on the plate (x min, y min, x max, y max): the solid's own box, so
/// a round body is not measured by its tessellation.
#[derive(Clone, Copy)]
struct Foot(f64, f64, f64, f64);

// ---------------------------------------------------------------------------------------
// 1. Checkerboard relief
// ---------------------------------------------------------------------------------------

fn checkerboard(c: &Checkerboard, cur: &Shape, p: &Placed, z0: f64, foot: Foot) -> R<Done> {
    let Foot(xmin, ymin, xmax, ymax) = foot;
    let (w, d) = (xmax - xmin, ymax - ymin);
    let zs = z0 + c.start_z;
    let zt = zs + c.height + c.wall;
    if p.max[2] < zt - 1e-9 {
        return Err(format!(
            "the body is {:.2} mm high, but slits {} to {} mm over the bottom with {} mm of material over them need {:.2} mm",
            p.max[2] - z0,
            c.start_z,
            c.start_z + c.height,
            c.wall,
            zt - z0
        ));
    }
    let n = |len: f64| ((len / c.pitch - 1e-6).ceil().max(1.0)) as usize;
    let (nx, ny) = (n(w), n(d));
    let xs: Vec<f64> = (1..nx).map(|i| xmin + w * i as f64 / nx as f64).collect();
    let ys: Vec<f64> = (1..ny).map(|i| ymin + d * i as f64 / ny as f64).collect();
    let mut details = json!({
        "squares": [nx, ny],
        "lines_x": xs.iter().map(|x| r4(*x)).collect::<Vec<_>>(),
        "lines_y": ys.iter().map(|y| r4(*y)).collect::<Vec<_>>(),
        "square_mm": [r4(w / nx as f64), r4(d / ny as f64)],
        "z_from_mm": c.start_z, "z_to_mm": r4(c.start_z + c.height),
    });
    if xs.is_empty() && ys.is_empty() {
        return Ok(Done {
            shape: cur.clone(),
            tool: cur.clone(),
            count: 0,
            notes: vec![format!(
                "The footprint ({w:.1} x {d:.1} mm) is not larger than one square ({} mm): there is nothing to divide, so no slits were made.",
                c.pitch
            )],
            details,
            band: None,
        });
    }
    // where the slits may be: the section of the body at the slits' bottom and at the top of the
    // material over them, shrunk by `wall` (holes grown by it)
    let band = box_shape(
        w + 2.0,
        d + 2.0,
        zt - zs,
        [xmin - 1.0, ymin - 1.0, zs],
        false,
    )
    .map_err(k)?;
    let section = boolean(cur, &band, BoolOp::Intersect).map_err(k)?;
    let low = bottom_faces(&section, zs)?;
    let high = top_faces(&section, zt)?;
    if low.is_empty() || high.is_empty() {
        return Err("the body has no material across the whole height of the slits".to_owned());
    }
    let mut region: Option<Shape> = None;
    for (faces, shift) in [(&low, 0.0), (&high, zs - zt)] {
        let parts = faces
            .iter()
            .map(|f| inset_prism(f, c.wall, shift, c.height))
            .collect::<R<Vec<_>>>()?;
        let all = fuse(&parts)?;
        region = Some(match region {
            None => all,
            Some(r) => boolean(&r, &all, BoolOp::Intersect).map_err(k)?,
        });
    }
    let region = region.ok_or("no room")?;
    let mut slits = Vec::new();
    let hw = 0.5 * c.slit_width;
    for x in &xs {
        slits.push(prism(
            &rect(x - hw, ymin - 1.0, x + hw, ymax + 1.0),
            zs,
            c.height,
        )?);
    }
    for y in &ys {
        slits.push(prism(
            &rect(xmin - 1.0, y - hw, xmax + 1.0, y + hw),
            zs,
            c.height,
        )?);
    }
    let grid = fuse(&slits)?;
    let tool = boolean(&grid, &region, BoolOp::Intersect).map_err(k)?;
    if volume(&tool) < 1e-9 {
        return Err(format!(
            "there is no room for slits: {} mm of material is kept round them and over them",
            c.wall
        ));
    }
    let cut = unify(&boolean(cur, &tool, BoolOp::Cut).map_err(k)?);
    details["tool_mm3"] = json!(r4(volume(&tool)));
    Ok(Done {
        shape: cut,
        tool,
        count: xs.len() + ys.len(),
        notes: Vec::new(),
        details,
        band: Some((zs, zs + c.height)),
    })
}

// ---------------------------------------------------------------------------------------
// 2. Infill stress breakers
// ---------------------------------------------------------------------------------------

/// Where the cylinders try to stand: the offsets from the footprint's middle, or an even
/// pattern (`g x g` cells with the first `count` of them, row by row).
fn wanted_positions(c: &StressBreakers, foot: Foot) -> Vec<[f64; 2]> {
    let Foot(xmin, ymin, xmax, ymax) = foot;
    let centre = [0.5 * (xmin + xmax), 0.5 * (ymin + ymax)];
    if !c.positions.is_empty() {
        return c
            .positions
            .iter()
            .map(|o| [centre[0] + o[0], centre[1] + o[1]])
            .collect();
    }
    let n = c.count.round().max(1.0) as usize;
    let g = (n as f64).sqrt().ceil() as usize;
    let (w, d) = (xmax - xmin, ymax - ymin);
    (0..n)
        .map(|i| {
            let (col, row) = (i % g, i / g);
            [
                xmin + w * (col as f64 + 0.5) / g as f64,
                ymin + d * (row as f64 + 0.5) / g as f64,
            ]
        })
        .collect()
}

fn stress_breakers(c: &StressBreakers, cur: &Shape, mesh: &Mesh, foot: Foot, z0: f64) -> R<Done> {
    let r = 0.5 * c.diameter;
    let reach = r + c.wall;
    let mut notes = Vec::new();
    let mut tools: Vec<Shape> = Vec::new();
    let mut made: Vec<Value> = Vec::new();
    let (mut lo_all, mut hi_all) = (f64::INFINITY, f64::NEG_INFINITY);
    for (i, at) in wanted_positions(c, foot).iter().enumerate() {
        let skip = |why: &str| {
            format!(
                "Cylinder {} at ({:.1}, {:.1}) was left out: {why}.",
                i + 1,
                at[0],
                at[1]
            )
        };
        // the material above and below the position, over its whole round
        let Some(col) = column(mesh, at[0], at[1]) else {
            notes.push(skip("the body could not be read there"));
            continue;
        };
        let Some(&(mut lo, mut hi)) = col
            .iter()
            .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        else {
            notes.push(skip("there is no material there"));
            continue;
        };
        let mut ok = true;
        for a in 0..8 {
            let ang = std::f64::consts::FRAC_PI_4 * a as f64;
            let (x, y) = (at[0] + reach * ang.cos(), at[1] + reach * ang.sin());
            let Some(col) = column(mesh, x, y) else {
                ok = false;
                break;
            };
            let best = col
                .iter()
                .map(|&(a, b)| (a.max(lo), b.min(hi)))
                .filter(|(a, b)| b > a)
                .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)));
            match best {
                Some((a, b)) => {
                    lo = a;
                    hi = b;
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            notes.push(skip(
                "the body is too thin round it (less than the cylinder and its wall)",
            ));
            continue;
        }
        let (z_lo, z_hi) = (lo.max(z0) + c.bottom_margin, hi - c.top_margin);
        if z_hi - z_lo < MIN_CYLINDER {
            notes.push(skip(&format!(
                "only {:.2} mm of height is left between the margins",
                (z_hi - z_lo).max(0.0)
            )));
            continue;
        }
        let len = z_hi - z_lo;
        let wide = cylinder(reach, len, [at[0], at[1], z_lo], [0.0, 0.0, 1.0]).map_err(k)?;
        let inside = boolean(cur, &wide, BoolOp::Intersect).map_err(k)?;
        let (vw, vi) = (volume(&wide), volume(&inside));
        if vw - vi > 1e-6 * vw {
            notes.push(skip("the body does not enclose it with the wall round it"));
            continue;
        }
        tools.push(cylinder(r, len, [at[0], at[1], z_lo], [0.0, 0.0, 1.0]).map_err(k)?);
        made.push(json!({"x": r4(at[0]), "y": r4(at[1]), "z_from_mm": r4(z_lo - z0), "z_to_mm": r4(z_hi - z0), "length_mm": r4(len)}));
        lo_all = lo_all.min(z_lo);
        hi_all = hi_all.max(z_hi);
    }
    let details = json!({"cylinders": made, "diameter_mm": c.diameter});
    if tools.is_empty() {
        return Err(format!(
            "none of the {} place(s) has room for a cylinder ({})",
            wanted_positions(c, foot).len(),
            notes.join(" ")
        ));
    }
    let tool = fuse(&tools)?;
    let cut = unify(&boolean(cur, &tool, BoolOp::Cut).map_err(k)?);
    Ok(Done {
        shape: cut,
        tool,
        count: tools.len(),
        notes,
        details,
        band: Some((lo_all, hi_all)),
    })
}

// ---------------------------------------------------------------------------------------
// 3. Corrugated sidewalls
// ---------------------------------------------------------------------------------------

fn corrugated(c: &Corrugated, cur: &Shape, mesh: &Mesh, p: &Placed, z0: f64) -> R<Done> {
    let mut notes = Vec::new();
    let mut tools: Vec<Shape> = Vec::new();
    let mut walls: Vec<Value> = Vec::new();
    let (mut lo_all, mut hi_all) = (f64::INFINITY, f64::NEG_INFINITY);
    let top_body = p.max[2];
    let (mut too_short, mut not_plain, mut skipped) = (0usize, 0usize, 0usize);
    for f in cur.faces().map_err(k)? {
        if f.surface_type().map_err(k)? != SurfaceType::Plane {
            continue;
        }
        let Ok(n) = face_outward_normal(&f) else {
            continue;
        };
        if n[2].abs() > 1e-7 {
            continue;
        }
        let Some(b) = f.bounding_box().map_err(k)? else {
            continue;
        };
        let (dx, dy) = (b.max[0] - b.min[0], b.max[1] - b.min[1]);
        let length = dx.hypot(dy);
        let (zmin, zmax) = (b.min[2], b.max[2]);
        if length < c.min_length - 1e-9 {
            too_short += 1;
            continue;
        }
        let area = f.properties().map_err(k)?.area;
        if (area - length * (zmax - zmin)).abs() > 1e-6 * area.max(1.0) {
            not_plain += 1;
            continue;
        }
        // which side of the body this wall is on: a ray out of it meets the body again when the
        // wall belongs to a pocket or a hole
        let nn = [n[0], n[1], 0.0];
        let mid = [
            0.5 * (b.min[0] + b.max[0]) + 1e-4 * nn[0],
            0.5 * (b.min[1] + b.max[1]) + 1e-4 * nn[1],
            0.5 * (zmin + zmax),
        ];
        let inner = ray_hits(mesh, mid, nn);
        let wanted = match c.side {
            Side::Outside => !inner,
            Side::Inside => inner,
            Side::Both => true,
        };
        if !wanted {
            continue;
        }
        // along the wall (towards +X, or +Y when it runs along Y), from its start
        let mut t = [-n[1], n[0]];
        if t[0] < -1e-9 || (t[0].abs() <= 1e-9 && t[1] < 0.0) {
            t = [-t[0], -t[1]];
        }
        let start = [b.min[0], if t[1] >= 0.0 { b.min[1] } else { b.max[1] }];
        let usable = length - 2.0 * c.end_margin;
        if usable < 0.0 {
            continue;
        }
        let count = (usable / c.pitch + 1e-9).floor() as usize + 1;
        let first = 0.5 * (length - (count - 1) as f64 * c.pitch);
        let z_lo = zmin + c.start_z;
        let z_hi = zmax - c.top_margin;
        if z_hi - z_lo < 1.0 {
            skipped += count;
            continue;
        }
        let ext = 0.2;
        let low = if zmin <= z0 + 1e-6 && c.start_z <= 1e-9 {
            z_lo - ext
        } else {
            z_lo
        };
        let high = if zmax >= top_body - 1e-6 && c.top_margin <= 1e-9 {
            z_hi + ext
        } else {
            z_hi
        };
        let mut here = 0usize;
        for j in 0..count {
            let s = first + j as f64 * c.pitch;
            let m = [start[0] + t[0] * s, start[1] + t[1] * s];
            let corner = |along: f64, out: f64| {
                [
                    m[0] + t[0] * along + n[0] * out,
                    m[1] + t[1] * along + n[1] * out,
                ]
            };
            let hw = 0.5 * c.width;
            let wide = prism(
                &[
                    corner(-hw, 0.0),
                    corner(hw, 0.0),
                    corner(hw, -(c.depth + c.wall)),
                    corner(-hw, -(c.depth + c.wall)),
                ],
                z_lo,
                z_hi - z_lo,
            )?;
            let (vw, vi) = (
                volume(&wide),
                volume(&boolean(cur, &wide, BoolOp::Intersect).map_err(k)?),
            );
            if vw - vi > 1e-6 * vw {
                skipped += 1;
                continue;
            }
            tools.push(prism(
                &[
                    corner(-hw, ext),
                    corner(hw, ext),
                    corner(hw, -c.depth),
                    corner(-hw, -c.depth),
                ],
                low,
                high - low,
            )?);
            here += 1;
        }
        if here > 0 {
            lo_all = lo_all.min(z_lo);
            hi_all = hi_all.max(z_hi);
            walls.push(json!({
                "side": if inner { "inside" } else { "outside" },
                "normal": [r4(n[0]), r4(n[1])], "length_mm": r4(length),
                "height_mm": r4(zmax - zmin), "grooves": here,
            }));
        }
    }
    if too_short > 0 {
        notes.push(format!(
            "{too_short} flat wall(s) shorter than {} mm were left alone.",
            c.min_length
        ));
    }
    if not_plain > 0 {
        notes.push(format!(
            "{not_plain} long wall(s) are not plain rectangles (holes, steps or cut corners) and were left alone."
        ));
    }
    if skipped > 0 {
        notes.push(format!(
            "{skipped} groove(s) were left out: less than {} mm of material would be left behind them, or the wall is too low.",
            c.wall
        ));
    }
    let details = json!({"walls": walls, "side": c.side.as_str()});
    if tools.is_empty() {
        return Err(format!(
            "no long straight vertical wall (flat, at least {} mm long, on the {} of the body) has room for a groove",
            c.min_length,
            c.side.as_str()
        ));
    }
    let tool = fuse(&tools)?;
    let cut = unify(&boolean(cur, &tool, BoolOp::Cut).map_err(k)?);
    Ok(Done {
        shape: cut,
        tool,
        count: tools.len(),
        notes,
        details,
        band: Some((lo_all, hi_all)),
    })
}

// ---------------------------------------------------------------------------------------
// Strength
// ---------------------------------------------------------------------------------------

/// The area of a solid's cross-section at height `z` (the volume of a thin slice over its
/// thickness).
fn section_area(shape: &Shape, p: &Placed, z: f64) -> f64 {
    let (w, d) = (p.max[0] - p.min[0] + 2.0, p.max[1] - p.min[1] + 2.0);
    let Ok(slab) = box_shape(
        w,
        d,
        SLICE,
        [p.min[0] - 1.0, p.min[1] - 1.0, z - 0.5 * SLICE],
        false,
    ) else {
        return 0.0;
    };
    boolean(shape, &slab, BoolOp::Intersect).map_or(0.0, |s| volume(&s)) / SLICE
}

/// The share of the cross-section left at the weakest layer: the layers between the heights where
/// a cavity starts or ends are each measured in the middle (a cavity is a prism along Z, so the
/// section is the same all through such a layer).
fn strength(
    before: &Shape,
    after: &Shape,
    p: &Placed,
    z0: f64,
    bands: &[(f64, f64)],
) -> Option<Strength> {
    let mut cuts: Vec<f64> = bands.iter().flat_map(|b| [b.0, b.1]).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut samples = Vec::new();
    for w in cuts.windows(2) {
        if w[1] - w[0] < 1e-6 {
            continue;
        }
        let z = 0.5 * (w[0] + w[1]);
        let whole = section_area(before, p, z);
        if whole < 1e-9 {
            continue;
        }
        samples.push((z - z0, (section_area(after, p, z) / whole).clamp(0.0, 1.0)));
    }
    let weakest = samples.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(Strength {
        remaining: weakest.1,
        weakest_z: weakest.0,
        samples,
    })
}

// ---------------------------------------------------------------------------------------
// One body
// ---------------------------------------------------------------------------------------

/// Cut the enabled cavities of a body (`shape` and `mesh` in its own coordinates) when it has
/// any: the body as it is printed (None when none of them could be made) and what came of each.
pub fn make(
    recipe: &Recipe,
    name: &str,
    shape: &Shape,
    mesh: &Mesh,
    placed: &Placed,
) -> Option<(Option<Shape>, BodyCavities)> {
    let list = of_body(recipe, name);
    if list.is_empty() {
        return None;
    }
    let z0 = placed.min[2];
    let before = volume(shape);
    let mut out = BodyCavities {
        body: name.to_owned(),
        before_mm3: before,
        after_mm3: before,
        ..BodyCavities::default()
    };
    let fail_all = |out: &mut BodyCavities, why: String| {
        for c in &list {
            out.reports.push(Report {
                body: name.to_owned(),
                kind: c.kind.name(),
                problem: Some(why.clone()),
                details: Value::Null,
                ..Report::default()
            });
        }
    };
    let plate = match to_plate(shape, placed) {
        Ok(s) => s,
        Err(e) => {
            fail_all(&mut out, e);
            return Some((None, out));
        }
    };
    let pmesh = placed.mesh(mesh);
    let foot = match plate.bounding_box() {
        // the kernel grows a box by the shape's tolerance (1e-7): rounded off
        Ok(Some(b)) => {
            let r = |x: f64| (x * 1e5).round() / 1e5;
            Foot(r(b.min[0]), r(b.min[1]), r(b.max[0]), r(b.max[1]))
        }
        _ => Foot(placed.min[0], placed.min[1], placed.max[0], placed.max[1]),
    };
    out.plate_before = Some(plate.clone());
    let mut cur = plate.clone();
    let mut bands: Vec<(f64, f64)> = Vec::new();
    for c in list {
        let mut rep = Report {
            body: name.to_owned(),
            kind: c.kind.name(),
            ranges: crate::bottom::notes(&c.kind.sizes()),
            details: Value::Null,
            ..Report::default()
        };
        let before_cut = volume(&cur);
        let done = match &c.kind {
            CavityKind::Checkerboard(x) => checkerboard(x, &cur, placed, z0, foot),
            CavityKind::StressBreakers(x) => stress_breakers(x, &cur, &pmesh, foot, z0),
            CavityKind::Corrugated(x) => corrugated(x, &cur, &pmesh, placed, z0),
        };
        match done {
            Ok(d) => {
                rep.notes.extend(d.notes);
                rep.count = d.count;
                rep.details = d.details;
                if d.count > 0 {
                    rep.removed_mm3 = before_cut - volume(&d.shape);
                    rep.band = d.band.map(|(a, b)| (a - z0, b - z0));
                    bands.extend(d.band);
                    out.tools.push((c.kind.name(), d.tool));
                    cur = d.shape;
                }
            }
            Err(e) => rep.problem = Some(e),
        }
        out.reports.push(rep);
    }
    if !out.reports.iter().any(Report::applied) {
        return Some((None, out));
    }
    out.strength = strength(&plate, &cur, placed, z0, &bands);
    let body = match to_body(&cur, placed) {
        Ok(b) => b,
        Err(e) => {
            for r in out.reports.iter_mut().filter(|r| r.applied()) {
                r.problem = Some(e.clone());
            }
            return Some((None, out));
        }
    };
    out.after_mm3 = volume(&body);
    Some((Some(body), out))
}
