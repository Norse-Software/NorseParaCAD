//! What ordinary features (a hole, a cut by extrude, a pattern or a mirror of them, a chamfer) do
//! to a sheet-metal part, carried into its flat pattern.
//!
//! The sheet-metal features keep their own tree (`sf_sheet::Tree`) and the flat pattern comes out
//! of it. An ordinary feature knows nothing of the tree: it changes the folded solid. So while the
//! part is rebuilt a [`SheetLog`] notes the sheet's body before and after every ordinary feature,
//! and when the flat pattern is asked for the material each of them took is found by subtracting
//! the two, and laid flat:
//!
//! * a piece that lies in the plate or in one leg and goes square through the sheet is a hole in the
//!   blank (or a notch, when it reaches the edge): the plate and the legs are flat, so the piece
//!   is only moved, and its circles stay circles;
//! * a hole that is wider at one face (a countersink, a counterbore) is in the blank with the opening
//!   that goes right through, and a note says so;
//! * anything else (a cut across a bend, a slanted hole, a pocket, added material) is not in the
//!   blank, and a note says which feature it was and why.
//!
//! A bend about a line builds the strip it folds again. The holes that were in the strip are then
//! cut in the folded part as well ([`carry`]); one that cannot follow is named in a note.

use std::collections::HashMap;

use sf_kernel::{BoolOp, EdgeKind, Kind, Shape, SurfaceGeometry};
use sf_sheet::{
    BendCut, CUT_ARC_SEGMENTS, CutRegion, Direction, FlatPattern, Frame, Layout, P2, Placed, Tree,
};

use crate::context::BuildContext;
use crate::error::{Built, FeatureError};

type P3 = [f64; 3];
/// The centre and radius of an outline that is a full circle.
type Round = Option<(P2, f64)>;
/// A closed outline as points, and the circle it is.
type Ring = (Vec<P2>, Round);

/// One ordinary feature that changed the sheet's body.
#[derive(Clone)]
struct Step {
    feature: i64,
    name: String,
    before: Shape,
    /// Null when the body is gone.
    after: Shape,
    /// The volume of the other bodies that were melted into this one (a pattern leaves one body).
    melted: f64,
    /// The sheet as it was then.
    tree: Tree,
}

/// Material an ordinary feature took that lies in one flat place of the sheet and goes square
/// through it, in the flat pattern's place.
#[derive(Clone)]
struct Piece {
    feature: i64,
    name: String,
    /// The flange whose leg it is in, 0 for the plate.
    flange: i64,
    /// Its faces on the top of the blank.
    caps: Vec<Shape>,
    area: f64,
    /// All it took, when that is more than the opening right through the sheet.
    whole: Option<Shape>,
}

/// Material an ordinary feature took or added that the flat pattern does not have.
#[derive(Clone)]
struct Loose {
    feature: i64,
    name: String,
    solid: Shape,
    /// Whether `solid` is laid flat (it lies in one flat place), or is where the feature left it.
    laid_flat: bool,
}

/// Why a feature is not, or not wholly, in the flat pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatNote {
    pub feature: i64,
    pub name: String,
    /// `left_out` (it is not in the flat pattern), `partly` (only the opening right through the
    /// sheet is) or `check` (it is, but something about it needs a look).
    pub kind: &'static str,
    /// The whole sentence, starting with the feature's name.
    pub text: String,
}

/// What ordinary features did to the sheet's body, noted while the part is rebuilt.
#[derive(Clone, Default)]
pub struct SheetLog {
    /// The body the sheet is, by the feature that made it.
    body: Option<i64>,
    names: HashMap<i64, String>,
    steps: Vec<Step>,
    pieces: Vec<Piece>,
    loose: Vec<Loose>,
    notes: Vec<FlatNote>,
}

/// The bodies before a feature is built.
pub(crate) struct Before(Vec<(i64, Shape)>);

pub(crate) fn is_sheet_kind(kind: &str) -> bool {
    kind.starts_with("sheet_")
}

fn snapshot(ctx: &BuildContext) -> Vec<(i64, Shape)> {
    ctx.live()
        .iter()
        .map(|b| (b.origin, b.shape.clone()))
        .collect()
}

/// Look at the bodies before a feature is built. `None` when the part has no sheet.
pub(crate) fn before(ctx: &BuildContext, kind: &str) -> Option<Before> {
    (ctx.sheet.is_some() || kind == "sheet_base").then(|| Before(snapshot(ctx)))
}

/// Note what a feature did to the sheet's body.
pub(crate) fn after(
    ctx: &mut BuildContext,
    id: i64,
    name: &str,
    kind: &str,
    before: Option<Before>,
) {
    let Some(Before(before)) = before else {
        return;
    };
    let now = snapshot(ctx);
    if is_sheet_kind(kind) {
        ctx.sheet_log.names.insert(id, name.to_owned());
        if kind == "sheet_base" && ctx.sheet_log.body.is_none() {
            let new = now
                .iter()
                .find(|(o, s)| !before.iter().any(|(bo, bs)| bo == o && bs.same_as(s)));
            ctx.sheet_log.body = new.map(|(o, _)| *o);
            if new.is_some_and(|(o, _)| *o != id) {
                ctx.sheet_log.notes.push(FlatNote {
                    feature: id,
                    name: name.to_owned(),
                    kind: "left_out",
                    text: format!(
                        "{name} was joined to a body that was there before it: that body is not in the flat pattern"
                    ),
                });
            }
        }
        return;
    }
    let (Some(body), Some(tree)) = (ctx.sheet_log.body, ctx.sheet.as_ref()) else {
        return;
    };
    let of = |list: &[(i64, Shape)]| -> Vec<Shape> {
        list.iter()
            .filter(|(o, _)| *o == body)
            .map(|(_, s)| s.clone())
            .collect()
    };
    let (was, is) = (of(&before), of(&now));
    if was.is_empty() || (was.len() == is.len() && was.iter().zip(&is).all(|(a, b)| a.same_as(b))) {
        return;
    }
    let one = |list: &[Shape]| match list {
        [] => Shape::null(),
        [s] => s.clone(),
        many => sf_kernel::compound(&many.iter().collect::<Vec<_>>()),
    };
    let gone: f64 = before
        .iter()
        .filter(|(o, _)| *o != body && !now.iter().any(|(n, _)| n == o))
        .map(|(_, s)| volume(s))
        .sum();
    ctx.sheet_log.steps.push(Step {
        feature: id,
        name: name.to_owned(),
        before: one(&was),
        after: one(&is),
        melted: gone,
        tree: tree.clone(),
    });
}

// ------------------------------------------------------------------ small geometry

fn kernel(e: sf_kernel::KernelError) -> FeatureError {
    FeatureError(e.to_string())
}

fn volume(s: &Shape) -> f64 {
    if s.is_null() {
        return 0.0;
    }
    s.properties().map_or(0.0, |p| p.volume)
}

fn dot3(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A shape given in a frame's own coordinates, put where the frame is.
fn into_frame(s: &Shape, f: &Frame) -> Built<Shape> {
    sf_kernel::place_frame(s, f.origin, f.w, f.u).map_err(kernel)
}

/// The way back: a shape of the part in the frame's own coordinates.
fn out_of_frame(s: &Shape, f: &Frame) -> Built<Shape> {
    let o = f.origin;
    sf_kernel::place_frame(
        s,
        [-dot3(o, f.u), -dot3(o, f.v), -dot3(o, f.w)],
        [f.u[2], f.v[2], f.w[2]],
        [f.u[0], f.v[0], f.w[0]],
    )
    .map_err(kernel)
}

/// `a` less `b`; `None` when nothing is left.
fn less(a: &Shape, b: &Shape) -> Built<Option<Shape>> {
    match sf_kernel::boolean(a, b, BoolOp::Cut) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.0.contains("removed all material") => Ok(None),
        Err(e) => Err(kernel(e)),
    }
}

/// What two solids have in common; `None` when that is nothing.
fn common(a: &Shape, b: &Shape) -> Built<Option<Shape>> {
    if let (Ok(Some(x)), Ok(Some(y))) = (a.bounding_box(), b.bounding_box())
        && (0..3).any(|i| x.max[i] < y.min[i] || y.max[i] < x.min[i])
    {
        return Ok(None);
    }
    match sf_kernel::boolean(a, b, BoolOp::Intersect) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.0.contains("removed all material") => Ok(None),
        Err(e) => Err(kernel(e)),
    }
}

/// What two volumes may differ by and still be the same.
fn slack(v: f64) -> f64 {
    1e-5 * v.abs() + 1e-6
}

/// The flat faces of a shape that lie in the plane `z`, square to it.
fn faces_at(s: &Shape, z: f64) -> Built<Vec<Shape>> {
    let mut out = Vec::new();
    for f in s.faces().map_err(kernel)? {
        if let Some(p) = f.face_plane().map_err(kernel)?
            && p.normal[2].abs() > 1.0 - 1e-9
            && (p.origin[2] - z).abs() < 1e-5
        {
            out.push(f);
        }
    }
    Ok(out)
}

fn area_of(faces: &[Shape]) -> f64 {
    faces.iter().map(|f| f.area().unwrap_or(0.0)).sum()
}

/// Faces at the top of the sheet, run down through it, `ext` past both of its sides.
fn through(caps: &[Shape], t: f64, ext: f64) -> Built<Shape> {
    let mut solids = Vec::with_capacity(caps.len());
    for c in caps {
        let up = sf_kernel::translate(c, [0.0, 0.0, ext]).map_err(kernel)?;
        solids.push(sf_kernel::extrude(&up, [0.0, 0.0, -1.0], t + 2.0 * ext).map_err(kernel)?);
    }
    sf_kernel::fuse_all(&solids.iter().collect::<Vec<_>>())
        .ok_or_else(|| FeatureError("the cut has no size".to_owned()))
}

/// A closed wire of a flat face as points, a full circle in [`CUT_ARC_SEGMENTS`] pieces, and the
/// circle it is (centre and radius) when it is one.
fn wire_points(wire: &Shape) -> Built<Ring> {
    let mut out: Vec<P2> = Vec::new();
    let mut round: Round = None;
    let (mut turned, mut all_round) = (0.0, true);
    for e in sf_kernel::wire_edges(wire) {
        let g = e.edge_geometry_within(0.005).map_err(kernel)?;
        let mut pts: Vec<P2> = match g.kind {
            EdgeKind::Line => {
                all_round = false;
                vec![[g.first[0], g.first[1]], [g.last[0], g.last[1]]]
            }
            EdgeKind::Circle => {
                let c = [g.centre[0], g.centre[1]];
                let sweep = g.last_parameter - g.first_parameter;
                turned += sweep.abs();
                match round {
                    None => round = Some((c, g.radius)),
                    Some((q, r)) => {
                        all_round &=
                            (q[0] - c[0]).hypot(q[1] - c[1]) < 1e-6 && (r - g.radius).abs() < 1e-6;
                    }
                }
                // the curve runs the right-handed way about its own axis
                let way = if g.axis[2] < 0.0 { -1.0 } else { 1.0 };
                let from = (g.first[1] - c[1]).atan2(g.first[0] - c[0]);
                let n = ((sweep.abs() / std::f64::consts::TAU * CUT_ARC_SEGMENTS as f64) - 1e-6)
                    .ceil()
                    .max(1.0) as usize;
                (0..=n)
                    .map(|k| {
                        let a = from + way * sweep * k as f64 / n as f64;
                        [c[0] + g.radius * a.cos(), c[1] + g.radius * a.sin()]
                    })
                    .collect()
            }
            EdgeKind::Other => {
                all_round = false;
                if g.samples.len() >= 2 {
                    g.samples.iter().map(|p| [p[0], p[1]]).collect()
                } else {
                    vec![[g.first[0], g.first[1]], [g.last[0], g.last[1]]]
                }
            }
        };
        // the way the edge is walked in the wire
        if let Some((start, _)) = sf_kernel::edge_start(&e) {
            let far = |p: P2| (p[0] - start[0]).hypot(p[1] - start[1]);
            let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else {
                continue;
            };
            let closed = (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
            if (closed && e.is_reversed()) || (!closed && far(b) < far(a)) {
                pts.reverse();
            }
        }
        pts.pop();
        out.extend(pts);
    }
    let whole = all_round && (turned - std::f64::consts::TAU).abs() < 1e-6;
    Ok((
        sf_sheet::ccw(&sf_sheet::tidy(&out)),
        round.filter(|_| whole),
    ))
}

/// The outer wire of a flat face as points, and its inner wires.
fn face_wires(face: &Shape) -> Built<(Vec<P2>, Round, Vec<Shape>)> {
    let outer = sf_kernel::outer_wire(face).map_err(kernel)?;
    let (points, circle) = wire_points(&outer)?;
    let inner = face
        .subs(Kind::Wire)
        .map_err(kernel)?
        .into_iter()
        .filter(|w| !w.same_as(&outer))
        .collect();
    Ok((points, circle, inner))
}

fn box_of(p: &[P2]) -> [f64; 4] {
    p.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, q| {
            [
                b[0].min(q[0]),
                b[1].min(q[1]),
                b[2].max(q[0]),
                b[3].max(q[1]),
            ]
        },
    )
}

fn inside(p: &[P2], q: P2) -> bool {
    let n = p.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1])
            && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}

fn point_to_side(p: P2, a: P2, b: P2) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l = ab[0] * ab[0] + ab[1] * ab[1];
    let s = if l == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - s * ab[0]).hypot(p[1] - a[1] - s * ab[1])
}

/// Whether the borders of two polygons come within `gap` of each other.
fn borders_meet(a: &[P2], b: &[P2], gap: f64) -> bool {
    let cross = |o: P2, p: P2, q: P2| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
    let (n, m) = (a.len(), b.len());
    (0..n).any(|i| {
        let (a0, a1) = (a[i], a[(i + 1) % n]);
        (0..m).any(|j| {
            let (b0, b1) = (b[j], b[(j + 1) % m]);
            (cross(a0, a1, b0) * cross(a0, a1, b1) < 0.0
                && cross(b0, b1, a0) * cross(b0, b1, a1) < 0.0)
                || point_to_side(a0, b0, b1) < gap
                || point_to_side(b0, a0, a1) < gap
        })
    })
}

/// Whether two outlines are clear of each other: neither touches, crosses or holds the other.
fn apart(a: &[P2], b: &[P2]) -> bool {
    let gap = 1e-2;
    let (x, y) = (box_of(a), box_of(b));
    if x[2] + gap < y[0] || y[2] + gap < x[0] || x[3] + gap < y[1] || y[3] + gap < x[1] {
        return true;
    }
    !borders_meet(a, b, gap) && !inside(a, b[0]) && !inside(b, a[0])
}

// ------------------------------------------------------------------ the places of the sheet

/// A place of the folded sheet: the plate, the leg of a flange, or a bend.
struct Place {
    region: CutRegion,
    solid: Shape,
    /// On its top face, folded and flat (not for a bend).
    folded: Frame,
    flat: Frame,
}

fn plate_frame(tree: &Tree) -> Frame {
    Frame {
        origin: [0.0, 0.0, tree.base.z0 + tree.def.thickness],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
        w: [0.0, 0.0, 1.0],
    }
}

/// Where the leg of a flange lies in the flat pattern, in the same coordinates as its folded frame
/// `bend_end` has: x along the edge, y out from the end of the bend.
fn leg_flat_frame(p: &Placed, top: f64) -> Frame {
    let o = p.flat_point(0.0, p.allowance);
    Frame {
        origin: [o[0], o[1], top],
        u: [p.sigma * p.flat_d[0], p.sigma * p.flat_d[1], 0.0],
        v: [p.flat_n[0], p.flat_n[1], 0.0],
        w: [0.0, 0.0, 1.0],
    }
}

fn places(tree: &Tree, layout: &Layout) -> Built<Vec<Place>> {
    let t = tree.def.thickness;
    let plate = plate_frame(tree);
    let ring: Vec<P3> = sf_sheet::ccw(&tree.base.points)
        .iter()
        .map(|p| [p[0], p[1], tree.base.z0])
        .collect();
    let face = sf_kernel::polygon_face(&ring).map_err(kernel)?;
    let mut out = vec![Place {
        region: CutRegion::Plate,
        solid: sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t).map_err(kernel)?,
        folded: plate,
        flat: plate,
    }];
    for p in &layout.placed {
        let [xa, xb] = p.x_range;
        let (axis_z, angle) = match p.direction {
            Direction::Up => (p.radius, p.angle),
            Direction::Down => (-t - p.radius, -p.angle),
        };
        let section = sf_kernel::polygon_face(&[
            [xa, 0.0, -t],
            [xb, 0.0, -t],
            [xb, 0.0, 0.0],
            [xa, 0.0, 0.0],
        ])
        .map_err(kernel)?;
        let bend = sf_kernel::revolve(&section, [0.0, 0.0, axis_z], [1.0, 0.0, 0.0], angle)
            .map_err(kernel)?;
        out.push(Place {
            region: CutRegion::Bend(p.id),
            solid: into_frame(&bend, &p.start)?,
            folded: p.start,
            flat: p.start,
        });
        // the leg, with the tabs an overlapping corner put on its ends
        let (mut x0, mut x1) = (xa, xb);
        for tab in layout.corner_tabs.iter().filter(|c| c.flange == p.id) {
            for s in tab.s_range {
                x0 = x0.min(p.sigma * s);
                x1 = x1.max(p.sigma * s);
            }
        }
        let leg =
            sf_kernel::box_shape(x1 - x0, p.length, t, [x0, 0.0, -t], false).map_err(kernel)?;
        out.push(Place {
            region: CutRegion::Leg(p.id),
            solid: into_frame(&leg, &p.bend_end)?,
            folded: p.bend_end,
            flat: leg_flat_frame(p, tree.base.z0 + t),
        });
    }
    Ok(out)
}

// ------------------------------------------------------------------ laying flat

/// What a solid that lies in one flat place is, in that place's own coordinates (the sheet between
/// `z = -t` and `z = 0`).
enum Opening {
    /// It goes through the sheet with these faces on top; `more` when it also took material beside
    /// that opening.
    Through { caps: Vec<Shape>, more: bool },
    /// It reaches only one face of the sheet, or none.
    Blind,
    /// It reaches both, but not straight through.
    Slanted,
}

/// Whether every wall of a solid in the sheet stands square to it, from face to face.
fn straight(local: &Shape, t: f64) -> Built<bool> {
    for f in local.faces().map_err(kernel)? {
        if let Some(p) = f.face_plane().map_err(kernel)? {
            let level = p.normal[2].abs() > 1.0 - 1e-9;
            let at_a_face = p.origin[2].abs() < 1e-5 || (p.origin[2] + t).abs() < 1e-5;
            if p.normal[2].abs() > 1e-7 && !(level && at_a_face) {
                return Ok(false);
            }
            continue;
        }
        let [u0, u1, v0, v1] = f.face_uv_bounds().map_err(kernel)?;
        for i in 0..5 {
            for j in 0..5 {
                let (a, b) = ((f64::from(i) + 0.5) / 5.0, (f64::from(j) + 0.5) / 5.0);
                let n = f
                    .face_normal_at(u0 + a * (u1 - u0), v0 + b * (v1 - v0))
                    .map_err(kernel)?;
                if n[2].abs() > 1e-6 {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

fn opening(local: &Shape, t: f64) -> Built<Opening> {
    let (top, bottom) = (faces_at(local, 0.0)?, faces_at(local, -t)?);
    if top.is_empty() || bottom.is_empty() {
        return Ok(Opening::Blind);
    }
    let (a_top, a_bottom) = (area_of(&top), area_of(&bottom));
    // the smaller of the two is the opening right through, if there is one
    let (mut caps, area) = if a_bottom < a_top - slack(a_top) {
        let mut up = Vec::with_capacity(bottom.len());
        for f in &bottom {
            up.push(sf_kernel::translate(f, [0.0, 0.0, t]).map_err(kernel)?);
        }
        (up, a_bottom)
    } else {
        (top, a_top)
    };
    if straight(local, t)? {
        return Ok(Opening::Through { caps, more: false });
    }
    let full = volume(local);
    let holds = |tool: &Shape, v: f64| -> Built<bool> {
        let shared = common(tool, local)?.map_or(0.0, |s| volume(&s));
        Ok(shared >= v - slack(v))
    };
    let mut open = area * t;
    // (a wall that leans or winds makes the solid more than its opening, or the opening is not one:
    // a slanted hole and a thread have the volume of a straight one)
    if full <= open + slack(full) || !holds(&through(&caps, t, 0.0)?, open)? {
        // a modelled thread opens the faces unevenly: its core is a round hole all the same
        let mut best: Option<(f64, Shape)> = None;
        for f in local.faces().map_err(kernel)? {
            if let SurfaceGeometry::Cylinder {
                origin,
                axis,
                radius,
            } = f.surface_geometry().map_err(kernel)?
                && axis[2].abs() > 1.0 - 1e-9
                && best.as_ref().is_none_or(|(r, _)| radius > *r)
            {
                let at = [origin[0], origin[1], -t];
                let core = sf_kernel::cylinder(radius, t, at, [0.0, 0.0, 1.0]).map_err(kernel)?;
                if holds(&core, std::f64::consts::PI * radius * radius * t)? {
                    best = Some((radius, core));
                }
            }
        }
        let Some((r, core)) = best else {
            return Ok(Opening::Slanted);
        };
        caps = faces_at(&core, 0.0)?;
        open = std::f64::consts::PI * r * r * t;
    }
    Ok(Opening::Through {
        caps,
        more: full > open + slack(full),
    })
}

impl SheetLog {
    fn flange_name(&self, id: i64) -> String {
        // the links of a contour flange have numbers made from the feature's
        let own = if id < 0 { -id / 1000 } else { id };
        self.names
            .get(&own)
            .cloned()
            .unwrap_or_else(|| format!("flange {id}"))
    }

    fn say(&mut self, feature: i64, name: &str, kind: &'static str, text: String) {
        let note = FlatNote {
            feature,
            name: name.to_owned(),
            kind,
            text,
        };
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// Work out what the features noted so far took, and lay it flat.
    pub(crate) fn settle(&mut self) {
        for step in std::mem::take(&mut self.steps) {
            if let Err(e) = self.settle_step(&step) {
                self.say(
                    step.feature,
                    &step.name,
                    "left_out",
                    format!(
                        "{} could not be laid flat ({e}): it is not in the flat pattern",
                        step.name
                    ),
                );
            }
        }
    }

    fn settle_step(&mut self, step: &Step) -> Built {
        let (id, name) = (step.feature, step.name.as_str());
        if step.after.is_null() {
            self.say(
                id,
                name,
                "left_out",
                format!("{name} takes the whole sheet away: the flat pattern still shows it"),
            );
            return Ok(());
        }
        let (was, is) = (volume(&step.before), volume(&step.after));
        let taken = less(&step.before, &step.after)?;
        let gone = taken.as_ref().map_or(0.0, volume);
        let tol = 1e-7 * was + 1e-6;
        let added = is - step.melted - (was - gone);
        if added > tol {
            let what = if gone > tol {
                "moves or reshapes the folded part"
            } else {
                "adds material to the folded part"
            };
            self.say(
                id,
                name,
                "left_out",
                format!("{name} {what}: that is not in the flat pattern"),
            );
            if let Some(more) = less(&step.after, &step.before)? {
                self.loose.push(Loose {
                    feature: id,
                    name: name.to_owned(),
                    solid: more,
                    laid_flat: false,
                });
            }
            return Ok(());
        }
        let Some(taken) = taken.filter(|_| gone > tol) else {
            if step.after.count(Kind::Solid) > step.before.count(Kind::Solid) {
                self.say(
                    id,
                    name,
                    "check",
                    format!(
                        "{name} splits the folded part: the flat pattern shows it in one piece"
                    ),
                );
            }
            return Ok(());
        };
        let layout = step.tree.layout().map_err(|e| FeatureError(e.0))?;
        let all = places(&step.tree, &layout)?;
        for solid in taken.solids().map_err(kernel)? {
            self.lay(step, &all, &solid)?;
        }
        Ok(())
    }

    /// One solid a feature took: in which places of the sheet it lies, and its opening there.
    fn lay(&mut self, step: &Step, all: &[Place], solid: &Shape) -> Built {
        let (id, name) = (step.feature, step.name.as_str());
        let full = volume(solid);
        let tol = slack(full);
        let mut flat: Vec<(&Place, Shape)> = Vec::new();
        let mut bends: Vec<i64> = Vec::new();
        let (mut found, mut in_bends) = (0.0, 0.0);
        for place in all {
            let Some(part) = common(solid, &place.solid)? else {
                continue;
            };
            let v = volume(&part);
            if v <= tol {
                continue;
            }
            found += v;
            if let CutRegion::Bend(f) = place.region {
                bends.push(f);
                in_bends += v;
            } else {
                flat.push((place, part));
            }
        }
        if !bends.is_empty() || (found - full).abs() > tol {
            let text = if bends.is_empty() {
                format!(
                    "{name} cuts where the sheet is stamped or has material added: that cut is not in the flat pattern"
                )
            } else {
                let mut names: Vec<String> = bends.iter().map(|f| self.flange_name(*f)).collect();
                names.dedup();
                let how = if in_bends >= full - tol {
                    "lies in"
                } else {
                    "crosses"
                };
                format!(
                    "{name} {how} the bend of {}: that cut is not in the flat pattern (use Sheet Cut to cut across a bend)",
                    names.join(" and ")
                )
            };
            self.say(id, name, "left_out", text);
            self.loose.push(Loose {
                feature: id,
                name: name.to_owned(),
                solid: solid.clone(),
                laid_flat: false,
            });
            return Ok(());
        }
        let t = step.tree.def.thickness;
        // two layers that lie on each other (a closed hem) are cut in one go: each is its own hole
        let whole = flat.len() == 1;
        for (place, part) in flat {
            let part = if whole { solid.clone() } else { part };
            for s in part.solids().map_err(kernel)? {
                let local = out_of_frame(&s, &place.folded)?;
                let (why, caps, more) = match opening(&local, t)? {
                    Opening::Through { caps, more } => (None, caps, more),
                    Opening::Blind => (
                        Some("does not go right through the sheet"),
                        Vec::new(),
                        true,
                    ),
                    Opening::Slanted => (Some("is not square to the sheet"), Vec::new(), true),
                };
                if let Some(why) = why {
                    self.say(
                        id,
                        name,
                        "left_out",
                        format!("{name} {why}: that cut is not in the flat pattern"),
                    );
                    self.loose.push(Loose {
                        feature: id,
                        name: name.to_owned(),
                        solid: into_frame(&local, &place.flat)?,
                        laid_flat: true,
                    });
                    continue;
                }
                if more {
                    self.say(
                        id,
                        name,
                        "partly",
                        format!(
                            "{name} takes more than a straight opening (a countersink, a counterbore or a thread): the flat pattern has only the opening that goes right through"
                        ),
                    );
                }
                let mut laid = Vec::with_capacity(caps.len());
                for c in &caps {
                    laid.push(into_frame(c, &place.flat)?);
                }
                self.pieces.push(Piece {
                    feature: id,
                    name: name.to_owned(),
                    flange: match place.region {
                        CutRegion::Leg(f) | CutRegion::Bend(f) => f,
                        CutRegion::Plate => 0,
                    },
                    area: area_of(&laid),
                    caps: laid,
                    whole: more.then(|| into_frame(&local, &place.flat)).transpose()?,
                });
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ a bend after a hole

/// A bend about a line has built the strip it folds, and the flanges on it, again and whole. Cut
/// what ordinary features had taken there out of the folded part, where it is now. What cannot
/// follow is said in the log of the rebuild and in the notes of the flat pattern.
pub(super) fn carry(ctx: &mut BuildContext, bend: &str, id: i64, cut: &BendCut) -> Built {
    let Some(tree) = ctx.sheet.clone() else {
        return Ok(());
    };
    let layout = tree
        .layout()
        .map_err(|e| FeatureError(format!("{bend}: {e}")))?;
    let moved: Vec<&Placed> = layout
        .placed
        .iter()
        .filter(|p| p.id == id || cut.riding.iter().any(|r| r.id == p.id))
        .collect();
    let mut log = std::mem::take(&mut ctx.sheet_log);
    let mut lost: Vec<(i64, String)> = Vec::new();
    let mut tools: Vec<Shape> = Vec::new();
    let mut kept = Vec::new();
    for piece in std::mem::take(&mut log.pieces) {
        match follow(&tree, &layout, &moved, &piece) {
            Ok(more) => {
                tools.extend(more);
                kept.push(piece);
            }
            Err(_) => lost.push((piece.feature, piece.name)),
        }
    }
    log.pieces = kept;
    // the material that is not in the flat pattern: a pocket moves with the leg it is in
    let folding = old_strip(&tree, cut)?;
    let mut loose = Vec::new();
    for l in std::mem::take(&mut log.loose) {
        if l.laid_flat {
            match follow_solid(&tree, &layout, &moved, &l.solid) {
                Ok(more) => {
                    tools.extend(more);
                    loose.push(l);
                }
                Err(_) => lost.push((l.feature, l.name)),
            }
        } else if folding
            .iter()
            .any(|f| common(f, &l.solid).map_or(true, |c| c.is_some_and(|s| volume(&s) > 1e-6)))
        {
            lost.push((l.feature, l.name));
        } else {
            loose.push(l);
        }
    }
    log.loose = loose;
    lost.sort();
    lost.dedup();
    for (feature, name) in lost {
        let text = format!(
            "{name} lies on the part that {bend} folds and cannot follow the bend: it is not on the folded part any more. Put {bend} before {name}"
        );
        ctx.log.push(format!("{bend}: {text}"));
        log.say(feature, &name, "left_out", text);
    }
    let body = log.body;
    ctx.sheet_log = log;
    if tools.is_empty() {
        return Ok(());
    }
    let tool = sf_kernel::fuse_all(&tools.iter().collect::<Vec<_>>())
        .ok_or_else(|| FeatureError(format!("{bend}: the holes on it could not be made")))?;
    let Some(b) = ctx
        .bodies
        .iter_mut()
        .find(|b| b.valid() && Some(b.origin) == body)
    else {
        return Ok(());
    };
    b.shape = sf_kernel::combine(&b.shape, &tool, BoolOp::Cut)
        .map_err(|e| FeatureError(format!("{bend}: {e}")))?;
    Ok(())
}

/// The strip of the plate that folded and the flanges that rode on it, where they were.
fn old_strip(tree: &Tree, cut: &BendCut) -> Built<Vec<Shape>> {
    let t = tree.def.thickness;
    let ring: Vec<P3> = sf_sheet::ccw(&cut.strip)
        .iter()
        .map(|p| [p[0], p[1], tree.base.z0 - 1.0])
        .collect();
    let face = sf_kernel::polygon_face(&ring).map_err(kernel)?;
    let mut out = vec![sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t + 2.0).map_err(kernel)?];
    for p in &cut.riding {
        out.push(super::sheetmetal::flange_solid(p, t, "flange")?);
    }
    Ok(out)
}

/// How far a tool reaches past the faces of the sheet, short of a hem lying on it.
fn reach(t: f64) -> f64 {
    (0.25 * t).min(0.5)
}

/// The tools that cut a hole of the flat pattern out of the flanges that moved: none when it is not
/// on them.
fn follow(tree: &Tree, layout: &Layout, moved: &[&Placed], piece: &Piece) -> Built<Vec<Shape>> {
    let mut outlines = Vec::new();
    for c in &piece.caps {
        outlines.push(face_wires(c)?);
    }
    let total: f64 = outlines
        .iter()
        .map(|(p, _, _)| sf_sheet::signed_area(p).abs())
        .sum();
    let on = |rect: &[P2]| -> f64 {
        outlines
            .iter()
            .map(|(p, _, _)| sf_sheet::overlap_area(p, rect))
            .sum()
    };
    let tol = 1e-6 * total + 1e-7;
    if moved.iter().all(|p| on(&p.flat_rect()) <= tol) {
        return Ok(Vec::new());
    }
    let t = tree.def.thickness;
    for p in moved {
        let h = p.allowance + p.length;
        let [s0, s1] = p.s_range;
        let leg = [
            p.flat_point(s0, p.allowance),
            p.flat_point(s0, h),
            p.flat_point(s1, h),
            p.flat_point(s1, p.allowance),
        ];
        if on(&leg) >= total - tol {
            // it lies in one leg: it is only moved, and round holes stay round
            let tool = match &piece.whole {
                Some(w) => w.clone(),
                None => through(&piece.caps, t, reach(t))?,
            };
            let local = out_of_frame(&tool, &leg_flat_frame(p, tree.base.z0 + t))?;
            return Ok(vec![into_frame(&local, &p.bend_end)?]);
        }
    }
    // it crosses a bend: it follows as a sheet cut does
    if piece.whole.is_some() || outlines.iter().any(|(_, _, inner)| !inner.is_empty()) {
        return Err(FeatureError("it is not one plain hole".to_owned()));
    }
    let mut tools = Vec::new();
    for (p, _, _) in &outlines {
        let split = tree
            .split_outline(layout, piece.feature, p)
            .map_err(|e| FeatureError(e.0))?;
        for part in &split.pieces {
            // what stays on the plate is cut there already
            if part.region != CutRegion::Plate {
                tools.push(super::sheet_cut::piece_tool(
                    tree,
                    &layout.placed,
                    part.region,
                    &part.polygon,
                    &piece.name,
                )?);
            }
        }
    }
    Ok(tools)
}

/// The same for a solid laid flat: it can follow when it lies wholly in one leg.
fn follow_solid(
    tree: &Tree,
    layout: &Layout,
    moved: &[&Placed],
    solid: &Shape,
) -> Built<Vec<Shape>> {
    let top = tree.base.z0 + tree.def.thickness;
    let full = volume(solid);
    let mut left = full;
    for place in places(tree, layout)? {
        let (CutRegion::Plate | CutRegion::Leg(_)) = place.region else {
            continue;
        };
        // the place laid flat
        let flat = into_frame(&out_of_frame(&place.solid, &place.folded)?, &place.flat)?;
        let v = common(solid, &flat)?.map_or(0.0, |s| volume(&s));
        if v >= full - slack(full) {
            let CutRegion::Leg(f) = place.region else {
                return Ok(Vec::new());
            };
            let Some(p) = moved.iter().find(|p| p.id == f) else {
                return Ok(Vec::new());
            };
            let local = out_of_frame(solid, &leg_flat_frame(p, top))?;
            return Ok(vec![into_frame(&local, &p.bend_end)?]);
        }
        left -= v;
    }
    Err(FeatureError(format!("{left:.3} mm3 of it is in a bend")))
}

// ------------------------------------------------------------------ the flat pattern

/// A hole an ordinary feature made in the blank.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OrdinaryHole {
    pub feature: i64,
    pub name: String,
    /// The flange whose leg it is in, 0 for the plate.
    pub flange: i64,
    pub polygon: Vec<P2>,
    pub area: f64,
    /// Centre and radius, when it is a round hole.
    pub circle: Option<(P2, f64)>,
}

/// The flat pattern of the sheet with what ordinary features did to it.
pub(crate) struct FlatSheet {
    /// Its outline, holes (those of the sheet-metal features), size and area.
    pub pattern: FlatPattern,
    /// The outlines of the other pieces, when the cuts divide the blank.
    pub others: Vec<Vec<P2>>,
    pub holes: Vec<OrdinaryHole>,
    pub notes: Vec<FlatNote>,
}

impl SheetLog {
    /// The flat pattern of `tree` with the holes and notches of the ordinary features.
    pub(crate) fn flat_pattern(&self, tree: &Tree) -> Result<FlatSheet, String> {
        let mut log = self.clone();
        log.settle();
        let mut pattern = tree.flat_pattern().map_err(|e| e.0)?;
        let mut holes: Vec<OrdinaryHole> = Vec::new();
        let mut others: Vec<Vec<P2>> = Vec::new();
        if !log.pieces.is_empty() {
            log.stamped_holes(tree);
            let pieces = std::mem::take(&mut log.pieces);
            let rest = plain_holes(&pattern, &pieces, &mut holes).map_err(|e| e.0)?;
            pattern.area -= holes.iter().map(|h| h.area).sum::<f64>();
            if !rest.is_empty() {
                let n =
                    cut_blank(tree, &mut pattern, &rest, &mut holes, &mut others).map_err(|e| {
                        format!("the cuts could not be laid out in the flat blank: {e}")
                    })?;
                if n > 1 {
                    let (id, name) = (rest[0].feature, rest[0].name.clone());
                    log.say(
                        id,
                        &name,
                        "check",
                        format!(
                            "The cuts divide the flat blank into {n} pieces: {name} is one of them"
                        ),
                    );
                }
            }
        }
        Ok(FlatSheet {
            pattern,
            others,
            holes,
            notes: log.notes,
        })
    }

    /// A hole under a form that was stamped after it.
    fn stamped_holes(&mut self, tree: &Tree) {
        let Ok(layout) = tree.layout() else { return };
        let mut found = Vec::new();
        for piece in &self.pieces {
            for form in &layout.forms {
                let hit = piece
                    .caps
                    .iter()
                    .any(|c| face_wires(c).is_ok_and(|(p, _, _)| !apart(&p, &form.footprint)));
                if hit {
                    found.push((piece.feature, piece.name.clone(), form.id));
                }
            }
        }
        for (id, name, form) in found {
            let form = self.flange_name(form);
            self.say(
                id,
                &name,
                "check",
                format!("{name} meets {form}: the flat pattern has the hole as it was before the stamping"),
            );
        }
    }
}

/// The pieces that are holes on their own, clear of the outline and of every other hole, are put in
/// `holes`; the others come back.
fn plain_holes<'a>(
    pattern: &FlatPattern,
    pieces: &'a [Piece],
    holes: &mut Vec<OrdinaryHole>,
) -> Built<Vec<&'a Piece>> {
    let mut outlines: Vec<Vec<Ring>> = Vec::with_capacity(pieces.len());
    let mut single = Vec::with_capacity(pieces.len());
    for p in pieces {
        let mut list = Vec::new();
        let mut plain = p.caps.len() == 1;
        for c in &p.caps {
            let (points, circle, inner) = face_wires(c)?;
            plain &= inner.is_empty();
            list.push((points, circle));
        }
        outlines.push(list);
        single.push(plain);
    }
    let mut rest = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        let (points, circle) = &outlines[i][0];
        let free = single[i]
            && !borders_meet(points, &pattern.outline, 1e-2)
            && inside(&pattern.outline, points[0])
            && pattern.holes.iter().all(|h| apart(points, &h.polygon))
            && outlines
                .iter()
                .enumerate()
                .all(|(j, l)| j == i || l.iter().all(|(q, _)| apart(points, q)));
        if free {
            holes.push(OrdinaryHole {
                feature: p.feature,
                name: p.name.clone(),
                flange: p.flange,
                polygon: points.clone(),
                area: p.area,
                circle: *circle,
            });
        } else {
            rest.push(p);
        }
    }
    Ok(rest)
}

/// Cut the pieces that reach the outline or another hole out of the blank, and read the outline and
/// the holes of what is left. Gives the number of pieces it is in.
fn cut_blank(
    tree: &Tree,
    pattern: &mut FlatPattern,
    rest: &[&Piece],
    holes: &mut Vec<OrdinaryHole>,
    others: &mut Vec<Vec<P2>>,
) -> Built<usize> {
    let (t, z0) = (tree.def.thickness, tree.base.z0);
    let lift = |p: &[P2]| -> Vec<P3> { p.iter().map(|q| [q[0], q[1], z0]).collect() };
    let outline = lift(&pattern.outline);
    let inner: Vec<Vec<P3>> = pattern.holes.iter().map(|h| lift(&h.polygon)).collect();
    let face = if inner.is_empty() {
        sf_kernel::polygon_face(&outline)
    } else {
        sf_kernel::polygon_face_with_holes(
            &outline,
            &inner.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        )
    }
    .map_err(kernel)?;
    let blank = sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t).map_err(kernel)?;
    let mut tools = Vec::new();
    for p in rest {
        tools.push(through(&p.caps, t, reach(t))?);
    }
    let tool = sf_kernel::fuse_all(&tools.iter().collect::<Vec<_>>())
        .ok_or_else(|| FeatureError("they have no size".to_owned()))?;
    let left = sf_kernel::combine(&blank, &tool, BoolOp::Cut).map_err(kernel)?;
    pattern.area -= (volume(&blank) - volume(&left)) / t;

    let mut found: Vec<(f64, Vec<P2>)> = Vec::new();
    let mut inside_wires: Vec<(Ring, f64)> = Vec::new();
    let solids = left.solids().map_err(kernel)?;
    for s in &solids {
        for f in faces_at(s, z0 + t)? {
            let (points, _, wires) = face_wires(&f)?;
            found.push((sf_sheet::signed_area(&points).abs(), points));
            for w in &wires {
                let (points, circle) = wire_points(w)?;
                let area = sf_kernel::face_of_wire(w)
                    .and_then(|f| f.area())
                    .map_err(kernel)?;
                inside_wires.push(((points, circle), area));
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut found = found.into_iter();
    let Some((a, points)) = found.next() else {
        return Err(FeatureError("nothing is left of it".to_owned()));
    };
    if (a - sf_sheet::signed_area(&pattern.outline).abs()).abs() > 1e-7 * a {
        pattern.outline = points;
    }
    others.extend(found.map(|(_, p)| p));

    // the holes of the sheet-metal features that are as they were stay theirs
    let middle = |p: &[P2]| {
        let b = box_of(p);
        [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
    };
    let before = std::mem::take(&mut pattern.holes);
    let near = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
    for ((points, circle), area) in inside_wires {
        if let Some(h) = before.iter().find(|h| {
            (h.area - area).abs() <= 1e-6 * (1.0 + area)
                && near(middle(&h.polygon), middle(&points)) < 1e-5
        }) {
            pattern.holes.push(h.clone());
            continue;
        }
        // whose it is: the piece that has a point of its border
        let mut whose = rest[0];
        let mut best = f64::INFINITY;
        for p in rest {
            for c in &p.caps {
                let (own, _, _) = face_wires(c)?;
                for q in &own {
                    for k in &points {
                        let d = near(*q, *k);
                        if d < best {
                            best = d;
                            whose = p;
                        }
                    }
                }
            }
        }
        holes.push(OrdinaryHole {
            feature: whose.feature,
            name: whose.name.clone(),
            flange: whose.flange,
            area,
            polygon: points,
            circle,
        });
    }
    let b = std::iter::once(&pattern.outline).chain(others.iter()).fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            let c = box_of(p);
            [
                b[0].min(c[0]),
                b[1].min(c[1]),
                b[2].max(c[2]),
                b[3].max(c[3]),
            ]
        },
    );
    (pattern.min, pattern.max) = ([b[0], b[1]], [b[2], b[3]]);
    Ok(1 + others.len())
}
