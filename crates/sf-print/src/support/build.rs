//! The geometry of a support, made from its parameters against the model as it stands on the
//! plate (turned, dropped, placed). Nothing of it is stored: it is made again whenever it is
//! needed, so it follows the model.
//!
//! The rule for every support under the model: it keeps at least `gap` of air from the model,
//! measured in space (triangle to triangle, [`Model::distance`]), not only straight up. Each
//! piece that reaches up to the model (a fin's tine with the wall under it, a thumbtack, a
//! pillar) starts as high as the model's lowest face over it allows (`underside - gap`) and is
//! lowered, by halving the step, until it keeps the gap. On a level face that is exactly
//! `underside - gap`; under a sloping face it is lower. The flat kinds (mouse ear, brim, the
//! feet) are checked against the model as seen from above within a thin layer over the plate
//! ([`flat_clearance`]).

use sf_sculpt::export::Mesh;

use super::clearance::{Model, flat_clearance};
use super::geom::{self, V2};
use super::mesh::{self, Builder};
use super::model::{Brim, EAR_CHAMFER, Ear, Fin, Kind, Pillar, Support, Tack};
use crate::model::{V3, apply};
use crate::place::Placed;

/// Points round a post (stem, cone, pillar).
pub const POST_SEGMENTS: usize = 24;
/// Points round a full turn of a foot, an ear or a brim corner.
pub const ROUND_SEGMENTS: usize = 48;
/// A support is not made for a body with more triangles than this (the search measures the
/// support against the model's triangles near it many times).
pub const MODEL_TRIANGLE_CAP: usize = 100_000;
/// The steps of the search for a height (each halves what is left).
const SEARCH_STEPS: usize = 48;
/// Faces lower than this rest on the plate (they are the bed, not something over a support).
const BED: f64 = 1e-3;
/// A sliver of overlap seen from above that does not count, mm2.
const AREA_TOL: f64 = 1e-6;

/// What became of a support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Made as asked.
    Built,
    /// Made, but shorter or with fewer pieces than asked (the rest had no room or nothing
    /// over it).
    Trimmed,
    /// Nothing of the model is over it.
    NoModelAbove,
    /// The model is in the way (too low over the plate, or beside it closer than the gap).
    Blocked,
    /// A mouse ear whose corner is no longer there.
    NoCorner,
    /// The body has more triangles than [`MODEL_TRIANGLE_CAP`].
    TooManyTriangles,
    /// The body is left off the plate, or the support is left out.
    LeftOut,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Built => "built",
            Status::Trimmed => "trimmed",
            Status::NoModelAbove => "no_model_above",
            Status::Blocked => "blocked",
            Status::NoCorner => "no_corner",
            Status::TooManyTriangles => "too_many_triangles",
            Status::LeftOut => "left_out",
        }
    }

    pub fn made(self) -> bool {
        matches!(self, Status::Built | Status::Trimmed)
    }
}

/// A support made against the model.
#[derive(Debug, Clone)]
pub struct Built {
    pub id: u32,
    pub status: Status,
    /// Why it was not made, or what was cut.
    pub detail: Option<String>,
    /// The closed mesh on the plate (plate coordinates), when made.
    pub mesh: Option<Mesh>,
    /// Where it stands on the plate (x, y).
    pub at: V2,
    /// Its highest point.
    pub top: Option<f64>,
    /// The tops of the pieces that hold the model up (tine middles, tips).
    pub contacts: Vec<V3>,
    /// Per contact: the model's lowest face straight over it, so `that - top` is the air.
    pub over: Vec<f64>,
    /// The shortest distance to the model, measured on the mesh (cut off at gap + 10 mm).
    pub clearance: Option<f64>,
    /// Tines of a fin, thumbtacks of a cluster.
    pub pieces: usize,
    /// For a fin: from where to where along it (mm from its middle) it was made.
    pub span: Option<(f64, f64)>,
    /// A pillar: it stands on the model (not the plate).
    pub on_model: bool,
}

impl Built {
    pub fn empty(id: u32, at: V2, status: Status, detail: impl Into<String>) -> Built {
        Built {
            id,
            status,
            detail: Some(detail.into()),
            mesh: None,
            at,
            top: None,
            contacts: Vec::new(),
            over: Vec::new(),
            clearance: None,
            pieces: 0,
            span: None,
            on_model: false,
        }
    }
}

/// Where a point of the body as modelled is on the plate.
pub fn plate_xy(placed: &Placed, p: V3) -> V2 {
    let q = placed.point(p);
    [q[0], q[1]]
}

/// A point of the plate as a point of the body as modelled.
pub fn model_point(placed: &Placed, q: V3) -> V3 {
    let d = [
        q[0] - placed.translation[0],
        q[1] - placed.translation[1],
        q[2] - placed.translation[2],
    ];
    apply(&crate::model::transpose(&placed.rotation), d)
}

/// The largest `z` from `lo` to `hi` for which `ok(z)` holds (`ok` holds below a height and
/// not above it); None when it does not hold at `lo`.
pub fn search(lo: f64, hi: f64, mut ok: impl FnMut(f64) -> bool) -> Option<f64> {
    if hi < lo || !ok(lo) {
        return None;
    }
    if ok(hi) {
        return Some(hi);
    }
    let (mut a, mut b) = (lo, hi);
    for _ in 0..SEARCH_STEPS {
        let m = 0.5 * (a + b);
        if ok(m) {
            a = m;
        } else {
            b = m;
        }
    }
    Some(a)
}

/// Make one support against the placed model (`mesh`: the body as it stands on the plate).
pub fn build(s: &Support, placed: &Placed, mesh: &Mesh) -> Built {
    let at = match &s.kind {
        Kind::Brim(_) => {
            let c = placed.centre();
            [c[0], c[1]]
        }
        _ => plate_xy(placed, s.anchor),
    };
    if !s.include || !placed.plan.include {
        return Built::empty(s.id, at, Status::LeftOut, "left out of the plate");
    }
    if mesh.triangles.len() > MODEL_TRIANGLE_CAP {
        return Built::empty(
            s.id,
            at,
            Status::TooManyTriangles,
            format!(
                "the body has {} triangles, more than {MODEL_TRIANGLE_CAP}",
                mesh.triangles.len()
            ),
        );
    }
    let model = Model::new(mesh);
    let mut b = match &s.kind {
        Kind::SharkFin(f) => fin(s, f, placed, &model, at),
        Kind::Thumbtack(t) => tack(s, t, &model, at),
        Kind::MouseEar(e) => ear(s, e, placed, &model, at),
        Kind::Pillar(p) => pillar(s, p, &model, at),
        Kind::Brim(r) => brim(s, r, &model),
        Kind::Comb(c) => super::comb::build(s, c, placed, &model),
        Kind::Tunnel(t) => super::tunnel::build(s, t, placed, &model),
        Kind::SprueEar(e) => super::sprue::build(s, e, &bed_corners(model.mesh), at, |p, h, g| {
            flat_ok(p, h, g, &model)
        }),
        Kind::Tree(t) => super::tree::build(s, t, placed, &model),
    };
    // a mouse ear with chamfer measures itself (its fill lies inside the model as modelled)
    let own = matches!(&s.kind, Kind::MouseEar(e) if e.chamfer) && b.clearance.is_some();
    if let Some(m) = b.mesh.as_ref().filter(|_| !own) {
        b.clearance = Some(if s.kind.flat() {
            flat_of(m, &model, s.gap + 10.0)
        } else {
            model.distance(m, s.gap + 10.0)
        });
    }
    b
}

/// The flat clearance of a mesh lying on the plate: its top faces seen from above against the
/// model's layer up to its height and the gap.
fn flat_of(m: &Mesh, model: &Model, limit: f64) -> f64 {
    let Some((lo, hi)) = m.bounding_box() else {
        return limit;
    };
    let polys: Vec<Vec<V2>> = (0..m.triangles.len())
        .filter(|&t| m.raw_normal(t)[2] > 0.0)
        .map(|t| {
            let c = m.corners(t);
            geom::ccw(c.iter().map(|p| [p[0], p[1]]).collect())
        })
        .collect();
    let slab = model.slab(hi[2] + limit, [lo[0], lo[1]], [hi[0], hi[1]], limit);
    flat_clearance(&polys, &slab, limit, AREA_TOL)
}

/// Whether a flat piece on the plate (a counter-clockwise polygon, `height` high) keeps `gap`
/// beside the model.
pub(super) fn flat_ok(poly: &[V2], height: f64, gap: f64, model: &Model) -> bool {
    flat_ok_with(poly, &[], height, gap, model)
}

/// [`flat_ok`] for a polygon with holes (clockwise polygons).
pub(super) fn flat_ok_with(
    poly: &[V2],
    holes: &[Vec<V2>],
    height: f64,
    gap: f64,
    model: &Model,
) -> bool {
    let mut all: Vec<V2> = poly.to_vec();
    for h in holes {
        all.extend_from_slice(h);
    }
    let tris: Vec<Vec<V2>> = geom::triangulate(poly, holes)
        .into_iter()
        .map(|t| vec![all[t[0]], all[t[1]], all[t[2]]])
        .collect();
    let (lo, hi) = bounds(poly);
    let slab = model.slab(height + gap, lo, hi, gap + 1.0);
    flat_clearance(&tris, &slab, gap + 1.0, AREA_TOL) >= gap - 1e-9
}

fn bounds(p: &[V2]) -> (V2, V2) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for q in p {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    (lo, hi)
}

// ---------------------------------------------------------------------------------------
// Shark fin
// ---------------------------------------------------------------------------------------

/// Where the tines of a fin of `length` go: per tine its start along the fin (from the
/// middle), and per tine the stretch of fin under it (`[start, end]` of its column; the
/// columns meet half-way across the air between two tines).
pub fn fin_layout(length: f64, tine_width: f64, tine_gap: f64) -> Vec<(f64, f64, f64)> {
    let pitch = tine_width + tine_gap;
    let n = (((length - tine_width) / pitch).floor().max(0.0) as usize) + 1;
    let span = n as f64 * tine_width + (n - 1) as f64 * tine_gap;
    let margin = 0.5 * (length - span);
    (0..n)
        .map(|k| {
            let u = -0.5 * length + margin + k as f64 * pitch;
            let start = if k == 0 {
                -0.5 * length
            } else {
                u - 0.5 * tine_gap
            };
            let end = if k + 1 == n {
                0.5 * length
            } else {
                u + tine_width + 0.5 * tine_gap
            };
            (u, start, end)
        })
        .collect()
}

/// The fin's direction on the plate.
pub fn fin_direction(placed: &Placed, along: V3) -> V2 {
    let d = apply(&placed.rotation, along);
    let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if l < 1e-6 {
        [1.0, 0.0]
    } else {
        [d[0] / l, d[1] / l]
    }
}

/// The elliptical foot of a fin: `n` points, counter-clockwise, round the middle of
/// `[u0, u1]` along `d` from `c`.
pub fn fin_foot(c: V2, d: V2, u0: f64, u1: f64, half_long: f64, half_wide: f64) -> Vec<V2> {
    let left = [-d[1], d[0]];
    let mid = 0.5 * (u0 + u1);
    (0..ROUND_SEGMENTS)
        .map(|j| {
            let a = std::f64::consts::TAU * j as f64 / ROUND_SEGMENTS as f64;
            geom::add(
                c,
                geom::add(
                    geom::scale(d, mid + half_long * a.cos()),
                    geom::scale(left, half_wide * a.sin()),
                ),
            )
        })
        .collect()
}

fn fin(s: &Support, f: &Fin, placed: &Placed, model: &Model, c: V2) -> Built {
    let d = fin_direction(placed, f.along);
    let (fh, th, w, t_wall) = (f.foot_height, f.tine_height, f.tine_width, f.thickness);
    let gap = s.gap;
    let layout = fin_layout(f.length, w, f.tine_gap);
    // per column: Some((tine top)) or why not
    #[derive(Clone, Copy, PartialEq)]
    enum Col {
        Top(f64),
        Nothing,
        InTheWay,
    }
    let cols: Vec<Col> = layout
        .iter()
        .map(|&(u, a, b)| {
            let rect = mesh::strip(c, d, a, b, t_wall);
            let tine = mesh::strip(c, d, u, u + w, t_wall);
            // the tine is the top: it starts as high as the model over it allows
            let Some(under) = model.underside_over(&tine, BED) else {
                return Col::Nothing;
            };
            let lo = fh + th + 0.2;
            let hi = under - gap;
            let ok = |t: f64| {
                model.clear(&mesh::prism(&rect, fh, t - th), gap)
                    && model.clear(&mesh::prism(&tine, t - th, t), gap)
            };
            match search(lo, hi, ok) {
                Some(t) => Col::Top(t),
                None => Col::InTheWay,
            }
        })
        .collect();
    // the longest run of columns that were made (nearest the middle on a tie)
    let mut best: Option<(usize, usize)> = None;
    let mut k = 0;
    while k < cols.len() {
        if !matches!(cols[k], Col::Top(_)) {
            k += 1;
            continue;
        }
        let start = k;
        while k < cols.len() && matches!(cols[k], Col::Top(_)) {
            k += 1;
        }
        let run = (start, k - 1);
        let mid = |r: (usize, usize)| (0.5 * (layout[r.0].1 + layout[r.1].2)).abs();
        best = match best {
            None => Some(run),
            Some(o) => {
                let (lo_, ln) = (o.1 - o.0, run.1 - run.0);
                if ln > lo_ || (ln == lo_ && mid(run) < mid(o)) {
                    Some(run)
                } else {
                    Some(o)
                }
            }
        };
    }
    let Some((r0, r1)) = best else {
        return if cols.iter().all(|x| *x == Col::Nothing) {
            Built::empty(
                s.id,
                c,
                Status::NoModelAbove,
                "nothing of the model is over the fin",
            )
        } else {
            Built::empty(
                s.id,
                c,
                Status::Blocked,
                "the model is too low over the fin, or closer beside it than the gap",
            )
        };
    };
    let tops: Vec<f64> = cols[r0..=r1]
        .iter()
        .map(|x| match x {
            Col::Top(t) => *t,
            _ => 0.0,
        })
        .collect();
    let (u0, u1) = (layout[r0].1, layout[r1].2);
    // the foot: as asked, else narrower, else blocked
    let corners = mesh::strip(c, d, u0, u1, t_wall);
    let mut foot: Option<Vec<V2>> = None;
    for (margin, width) in [
        (f.foot_margin, f.foot_width),
        (0.5, f.foot_width),
        (0.5, t_wall + 1.0),
    ] {
        let mut half_long = 0.5 * (u1 - u0) + margin;
        let half_wide = 0.5 * width;
        let mut poly = fin_foot(c, d, u0, u1, half_long, half_wide);
        let mut tries = 0;
        while !corners.iter().all(|&q| geom::in_convex(q, &poly, -1e-6)) && tries < 40 {
            half_long *= 1.05;
            poly = fin_foot(c, d, u0, u1, half_long, half_wide);
            tries += 1;
        }
        if flat_ok(&poly, fh, gap, model) {
            foot = Some(poly);
            break;
        }
    }
    let Some(foot) = foot else {
        return Built::empty(
            s.id,
            c,
            Status::Blocked,
            "the fin's foot would touch the model: move the fin or make it shorter",
        );
    };
    // the profile: bottom from left to right, then the tines from right to left
    let mut top: Vec<V2> = Vec::new();
    for (i, k) in (r0..=r1).enumerate() {
        let (u, a, b) = layout[k];
        let t = tops[i];
        let low = t - th;
        top.extend([
            [a, low],
            [u, low],
            [u, t],
            [u + w, t],
            [u + w, low],
            [b, low],
        ]);
    }
    let mut profile: Vec<V2> = vec![[u0, fh], [u1, fh]];
    profile.extend(top.into_iter().rev());
    let profile = clean(profile);
    let mut m = Builder::default();
    let foot_ring = m.wall(c, d, t_wall, &profile, true);
    m.slab(&foot, &[], &[foot_ring], 0.0, fh);
    let mesh = m.finish();
    let contacts: Vec<V3> = (r0..=r1)
        .zip(&tops)
        .map(|(k, &t)| {
            let q = geom::add(c, geom::scale(d, layout[k].0 + 0.5 * w));
            [q[0], q[1], t]
        })
        .collect();
    let over: Vec<f64> = (r0..=r1)
        .map(|k| {
            let (u, _, _) = layout[k];
            model
                .underside_over(&mesh::strip(c, d, u, u + w, t_wall), BED)
                .unwrap_or(f64::NAN)
        })
        .collect();
    let trimmed = r0 > 0 || r1 + 1 < layout.len();
    Built {
        id: s.id,
        status: if trimmed {
            Status::Trimmed
        } else {
            Status::Built
        },
        detail: trimmed.then(|| {
            format!(
                "made from {:.2} to {:.2} mm along the fin (of {:.2} to {:.2}): the rest has nothing over it or no room",
                u0,
                u1,
                -0.5 * f.length,
                0.5 * f.length
            )
        }),
        mesh: Some(mesh),
        at: c,
        top: tops.iter().copied().reduce(f64::max),
        contacts,
        over,
        clearance: None,
        pieces: r1 - r0 + 1,
        span: Some((u0, u1)),
        on_model: false,
    }
}

/// The polygon without repeated points and without points in the middle of a straight edge
/// (the first two, the bottom, are kept).
fn clean(p: Vec<V2>) -> Vec<V2> {
    let mut q: Vec<V2> = Vec::with_capacity(p.len());
    for x in p {
        if q.last().is_none_or(|l| geom::dist(*l, x) > 1e-9) {
            q.push(x);
        }
    }
    while q.len() > 3 && geom::dist(q[0], q[q.len() - 1]) <= 1e-9 {
        q.pop();
    }
    let mut changed = true;
    while changed && q.len() > 3 {
        changed = false;
        let n = q.len();
        for i in 2..n {
            let (a, b, c) = (q[i - 1], q[i], q[(i + 1) % n]);
            if geom::orient(a, b, c).abs() <= 1e-12 {
                q.remove(i);
                changed = true;
                break;
            }
        }
    }
    q
}

// ---------------------------------------------------------------------------------------
// Thumbtack
// ---------------------------------------------------------------------------------------

/// Where the thumbtacks of a cluster of `count` stand, from its middle: the nearest points
/// of a square grid `spacing` apart (the middle first, then by distance and angle).
pub fn cluster(count: u32, spacing: f64) -> Vec<V2> {
    let k = (count as f64).sqrt().ceil() as i64 + 1;
    let mut cells: Vec<(i64, f64, V2)> = Vec::new();
    for i in -k..=k {
        for j in -k..=k {
            let a = (j as f64).atan2(i as f64).rem_euclid(std::f64::consts::TAU);
            cells.push((i * i + j * j, a, [i as f64 * spacing, j as f64 * spacing]));
        }
    }
    cells.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
    cells
        .into_iter()
        .take(count.max(1) as usize)
        .map(|c| c.2)
        .collect()
}

/// The (radius, height) rings of a thumbtack's stem and cone with its tip at `z`.
pub fn tack_profile(t: &Tack, z: f64) -> Vec<(f64, f64)> {
    let (rs, rt) = (0.5 * t.stem_diameter, 0.5 * t.tip_diameter);
    let tl = t.tip_length.min(0.6 * (z - t.foot_height)).max(0.0);
    let mut p = vec![(rs, t.foot_height)];
    if z - tl > t.foot_height + 1e-9 {
        p.push((rs, z - tl));
    }
    p.push((rt, z));
    p
}

fn tack(s: &Support, t: &Tack, model: &Model, c: V2) -> Built {
    let gap = s.gap;
    let fh = t.foot_height;
    let rt = 0.5 * t.tip_diameter;
    let mut pins: Vec<(V2, f64, f64)> = Vec::new();
    let mut nothing = 0usize;
    let offsets = cluster(t.count, t.spacing);
    for o in &offsets {
        let p = geom::add(c, *o);
        let tip = geom::circle(p, rt, POST_SEGMENTS, 0.0);
        let Some(under) = model.underside_over(&tip, BED) else {
            nothing += 1;
            continue;
        };
        let ok = |z: f64| {
            let mut b = Builder::default();
            b.post(p, &tack_profile(t, z), POST_SEGMENTS, true);
            model.clear(&b.finish(), gap)
        };
        if let Some(z) = search(fh + 0.6, under - gap, ok) {
            pins.push((p, z, under));
        }
    }
    if pins.is_empty() {
        return if nothing == offsets.len() {
            Built::empty(
                s.id,
                c,
                Status::NoModelAbove,
                "nothing of the model is over the thumbtack",
            )
        } else {
            Built::empty(
                s.id,
                c,
                Status::Blocked,
                "the model is too low over the thumbtack, or closer beside it than the gap",
            )
        };
    }
    let centres: Vec<V2> = pins.iter().map(|p| p.0).collect();
    let rs = 0.5 * t.stem_diameter;
    let mut r = 0.5 * t.foot_diameter;
    let foot = loop {
        let poly = geom::rounded_hull(&centres, r, ROUND_SEGMENTS);
        if flat_ok(&poly, fh, gap, model) {
            break Some(poly);
        }
        if r <= rs + 0.5 + 1e-9 {
            break None;
        }
        r = (r * 0.85).max(rs + 0.5);
    };
    let Some(foot) = foot else {
        return Built::empty(
            s.id,
            c,
            Status::Blocked,
            "the thumbtack's foot would touch the model: move it",
        );
    };
    let mut m = Builder::default();
    let feet: Vec<_> = pins
        .iter()
        .map(|&(p, z, _)| m.post(p, &tack_profile(t, z), POST_SEGMENTS, false))
        .collect();
    m.slab(&foot, &[], &feet, 0.0, fh);
    let trimmed = pins.len() < offsets.len() || r < 0.5 * t.foot_diameter - 1e-9;
    Built {
        id: s.id,
        status: if trimmed {
            Status::Trimmed
        } else {
            Status::Built
        },
        detail: trimmed.then(|| {
            format!(
                "{} of {} thumbtacks made, foot diameter {:.2} mm",
                pins.len(),
                offsets.len(),
                2.0 * r
            )
        }),
        mesh: Some(m.finish()),
        at: c,
        top: pins.iter().map(|p| p.1).reduce(f64::max),
        contacts: pins.iter().map(|&(p, z, _)| [p[0], p[1], z]).collect(),
        over: pins.iter().map(|p| p.2).collect(),
        clearance: None,
        pieces: pins.len(),
        span: None,
        on_model: false,
    }
}

// ---------------------------------------------------------------------------------------
// Mouse ear
// ---------------------------------------------------------------------------------------

/// A corner of what rests on the plate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub at: V2,
    /// Along the outline to the next point (the outline goes round counter-clockwise, the
    /// inside on its left) and back to the one before.
    pub next: V2,
    pub prev: V2,
    /// The angle inside the outline, degrees.
    pub angle: f64,
}

/// The corners of the outlines of what rests on the plate (faces lying on Z = 0), skipping
/// points in the middle of a straight edge.
pub fn bed_corners(mesh: &Mesh) -> Vec<Corner> {
    use std::collections::BTreeMap;
    let bed: Vec<usize> = (0..mesh.triangles.len())
        .filter(|&t| {
            mesh.corners(t).iter().all(|p| p[2].abs() <= 1e-4) && mesh.raw_normal(t)[2] < 0.0
        })
        .collect();
    let mut count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for &t in &bed {
        let tr = mesh.triangles[t];
        for i in 0..3 {
            let (a, b) = (tr[i], tr[(i + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    // outline edges, turned to go counter-clockwise seen from above
    let mut next: BTreeMap<u32, u32> = BTreeMap::new();
    for &t in &bed {
        let tr = mesh.triangles[t];
        for i in 0..3 {
            let (a, b) = (tr[i], tr[(i + 1) % 3]);
            if count[&(a.min(b), a.max(b))] == 1 {
                next.entry(b).or_insert(a);
            }
        }
    }
    let xy = |i: u32| {
        let p = mesh.points[i as usize];
        [p[0], p[1]]
    };
    let mut prev: BTreeMap<u32, u32> = BTreeMap::new();
    for (&a, &b) in &next {
        prev.entry(b).or_insert(a);
    }
    let mut out = Vec::new();
    for (&v, &n) in &next {
        let Some(&p) = prev.get(&v) else {
            continue;
        };
        let c = xy(v);
        let dn = geom::sub(xy(n), c);
        let dp = geom::sub(xy(p), c);
        let (ln, lp) = (geom::len(dn), geom::len(dp));
        if ln < 1e-9 || lp < 1e-9 {
            continue;
        }
        let dn = geom::scale(dn, 1.0 / ln);
        let dp = geom::scale(dp, 1.0 / lp);
        let angle = geom::cross(dn, dp)
            .atan2(geom::dot(dn, dp))
            .rem_euclid(std::f64::consts::TAU)
            .to_degrees();
        if (angle - 180.0).abs() < 1e-3 {
            continue;
        }
        out.push(Corner {
            at: c,
            next: dn,
            prev: dp,
            angle,
        });
    }
    out
}

/// The outlines of what rests on the plate (faces lying on Z = 0), as closed loops with
/// collinear points left out: the outer ones counter-clockwise, the holes clockwise.
pub fn bed_loops(mesh: &Mesh) -> Vec<Vec<V2>> {
    use std::collections::BTreeMap;
    let bed: Vec<usize> = (0..mesh.triangles.len())
        .filter(|&t| {
            mesh.corners(t).iter().all(|p| p[2].abs() <= 1e-4) && mesh.raw_normal(t)[2] < 0.0
        })
        .collect();
    let mut count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for &t in &bed {
        let tr = mesh.triangles[t];
        for i in 0..3 {
            let (a, b) = (tr[i], tr[(i + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut next: BTreeMap<u32, u32> = BTreeMap::new();
    for &t in &bed {
        let tr = mesh.triangles[t];
        for i in 0..3 {
            let (a, b) = (tr[i], tr[(i + 1) % 3]);
            if count[&(a.min(b), a.max(b))] == 1 {
                next.entry(b).or_insert(a);
            }
        }
    }
    let xy = |i: u32| {
        let p = mesh.points[i as usize];
        [p[0], p[1]]
    };
    let mut seen: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for &start in next.keys() {
        if seen.contains(&start) {
            continue;
        }
        let mut ring = vec![start];
        seen.insert(start);
        let mut v = next[&start];
        let mut closed = true;
        while v != start {
            if !seen.insert(v) {
                closed = false;
                break;
            }
            ring.push(v);
            match next.get(&v) {
                Some(&n) => v = n,
                None => {
                    closed = false;
                    break;
                }
            }
        }
        if !closed || ring.len() < 3 {
            continue;
        }
        let pts: Vec<V2> = ring.iter().map(|&i| xy(i)).collect();
        // collinear points out
        let n = pts.len();
        let keep: Vec<V2> = (0..n)
            .filter(|&i| {
                let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
                let cr = geom::cross(geom::sub(b, a), geom::sub(c, b));
                let scale = geom::len(geom::sub(b, a)) * geom::len(geom::sub(c, b));
                scale < 1e-18 || (cr / scale).abs() > 1e-9
            })
            .map(|i| pts[i])
            .collect();
        if keep.len() >= 3 {
            out.push(keep);
        }
    }
    out
}

/// The outline of a mouse ear round a corner: a disc of radius `r` about the corner without
/// the corner's inside, `gap` away from both edges, counter-clockwise.
pub fn ear_outline(k: &Corner, r: f64, gap: f64) -> Vec<V2> {
    let a_prev = k.prev[1].atan2(k.prev[0]);
    let a_next = k.next[1].atan2(k.next[0]);
    let delta = (gap / r).clamp(0.0, 1.0).asin();
    let start = a_prev + delta;
    let span = ((a_next - delta) - start).rem_euclid(std::f64::consts::TAU);
    let segs = ((span / (std::f64::consts::TAU / ROUND_SEGMENTS as f64)).ceil() as usize).max(1);
    let mut out: Vec<V2> = (0..=segs)
        .map(|j| {
            geom::add(
                k.at,
                geom::scale(geom::dir(start + span * j as f64 / segs as f64), r),
            )
        })
        .collect();
    // the point where the two edges, moved out by the gap, meet
    let half = 0.5 * k.angle.to_radians();
    let bis = geom::add(k.next, k.prev);
    let apex = match (geom::len(bis) > 1e-9, half.sin() > 1e-9) {
        (true, true) => geom::sub(k.at, geom::scale(bis, gap / half.sin() / geom::len(bis))),
        _ => k.at,
    };
    out.push(apex);
    out
}

fn ear(s: &Support, e: &Ear, placed: &Placed, model: &Model, c: V2) -> Built {
    let r = 0.5 * e.diameter;
    let corner = bed_corners(model.mesh)
        .into_iter()
        .filter(|k| k.angle < 180.0 - 1e-3 && geom::dist(k.at, c) <= r)
        .min_by(|a, b| geom::dist(a.at, c).total_cmp(&geom::dist(b.at, c)));
    let _ = placed;
    let Some(k) = corner else {
        return Built::empty(
            s.id,
            c,
            Status::NoCorner,
            "no corner of the body on the plate near the mouse ear",
        );
    };
    let poly = ear_outline(&k, r, s.gap);
    if !flat_ok(&poly, e.height, s.gap, model) {
        return Built::empty(
            s.id,
            k.at,
            Status::Blocked,
            "the mouse ear would overlap the model (the corner's edges are shorter than the ear, or the model is over it)",
        );
    }
    if e.chamfer {
        return chamfered_ear(s, e, &k, &poly, model);
    }
    Built {
        id: s.id,
        status: Status::Built,
        detail: None,
        mesh: Some(mesh::prism(&poly, 0.0, e.height)),
        at: k.at,
        top: Some(e.height),
        contacts: vec![[k.at[0], k.at[1], 0.0]],
        over: Vec::new(),
        clearance: None,
        pieces: 1,
        span: None,
        on_model: false,
    }
}

/// The inward normals of the two walls of a corner: along `next` and along `prev`.
pub fn wall_normals(k: &Corner) -> (V2, V2) {
    ([-k.next[1], k.next[0]], [k.prev[1], -k.prev[0]])
}

/// The outline of a mouse ear with chamfer at the height where the chamfer has cut `w` into the
/// model (the chamfer cuts `EAR_CHAMFER - z` into the wall at height z): the ear's disc without
/// the corner, and, inside the model, the strip `w` wide along each wall for the radius `r`
/// round the corner, with the corner between them cut by the chamfer's two planes.
pub fn chamfered_ear_outline(k: &Corner, arc: &[V2], w: f64) -> Vec<V2> {
    let (n_next, n_prev) = wall_normals(k);
    let mut out: Vec<V2> = arc.to_vec();
    let b = *arc.last().expect("an arc has points");
    let a = arc[0];
    // the point inside the model that is `w` from both walls
    let apex = geom::add(
        k.at,
        geom::scale(
            geom::add(n_next, n_prev),
            w / (1.0 + geom::dot(n_next, n_prev)),
        ),
    );
    out.push(geom::add(b, geom::scale(n_next, w)));
    out.push(apex);
    out.push(geom::add(a, geom::scale(n_prev, w)));
    out
}

/// Whether the model has upright straight walls along both edges of a corner for the radius of
/// the ear, solid behind them up to the chamfer's height (probed at points along the walls).
fn walls_are_upright(k: &Corner, r: f64, model: &Model) -> bool {
    let (n_next, n_prev) = wall_normals(k);
    for (d, n) in [(k.next, n_next), (k.prev, n_prev)] {
        for t in [0.2 * r, 0.5 * r, 0.8 * r] {
            let base = geom::add(k.at, geom::scale(d, t));
            for z in [0.05, 0.5 * EAR_CHAMFER, EAR_CHAMFER - 0.05] {
                let at = |inset: f64| {
                    let q = geom::add(base, geom::scale(n, inset));
                    [q[0], q[1], z]
                };
                // solid just inside the wall and just inside the chamfer's plane, and beyond it;
                // nothing just outside the wall
                let plane = EAR_CHAMFER - z;
                if !(model.inside(at(0.02))
                    && model.inside(at(plane + 0.02))
                    && model.inside(at(plane + 0.3)))
                    || model.inside(at(-0.02))
                {
                    return false;
                }
            }
        }
    }
    true
}

/// A mouse ear with chamfer: the model's two bottom edges at the corner are chamfered
/// [`EAR_CHAMFER`] x 45 degrees when the print is split (`bottom::make`), and the ear fills that
/// chamfer up to its height as well as lying round the corner, so it meets the chamfer and
/// the model's outline is not reached outside it. A loft between the outline at the plate
/// (the chamfer cut `EAR_CHAMFER` deep) and at the ear's top (`EAR_CHAMFER - height` deep).
fn chamfered_ear(s: &Support, e: &Ear, k: &Corner, poly: &[V2], model: &Model) -> Built {
    let r = 0.5 * e.diameter;
    if !walls_are_upright(k, r, model) {
        return Built::empty(
            s.id,
            k.at,
            Status::Blocked,
            "the chamfer needs straight upright walls along both edges of the corner (and solid behind them) for the ear's radius",
        );
    }
    let arc = &poly[..poly.len() - 1];
    let low = chamfered_ear_outline(k, arc, EAR_CHAMFER);
    let high = chamfered_ear_outline(k, arc, EAR_CHAMFER - e.height);
    let mut m = mesh::Builder::default();
    m.loft(&low, 0.0, &high, e.height);
    // its clearance is that of the ear without the strips, which lie in the chamfer
    let plain = mesh::prism(poly, 0.0, e.height);
    let clearance = flat_of(&plain, model, s.gap + 10.0);
    Built {
        id: s.id,
        status: Status::Built,
        detail: Some(format!(
            "with a chamfer of {EAR_CHAMFER} mm x 45 degrees on the model's two corner edges"
        )),
        mesh: Some(m.finish()),
        at: k.at,
        top: Some(e.height),
        contacts: vec![[k.at[0], k.at[1], 0.0]],
        over: Vec::new(),
        clearance: Some(clearance),
        pieces: 1,
        span: None,
        on_model: false,
    }
}

// ---------------------------------------------------------------------------------------
// Pillar
// ---------------------------------------------------------------------------------------

/// The (radius, height) rings of a pillar from `base` to `top`, the cone measured from `mid`.
pub fn pillar_profile(p: &Pillar, base: f64, mid: f64, top: f64) -> Vec<(f64, f64)> {
    let (r, rt) = (0.5 * p.diameter, 0.5 * p.tip_diameter);
    let tl = p.tip_length.min(0.5 * (top - mid)).max(0.0);
    if tl <= 1e-9 || rt >= r - 1e-12 {
        return vec![(r, base), (r, top)];
    }
    let mut v = vec![(r, base)];
    if top - tl > base + 1e-9 {
        v.push((r, top - tl));
    }
    v.push((rt, top));
    v
}

fn post_mesh(c: V2, profile: &[(f64, f64)]) -> Mesh {
    let mut b = Builder::default();
    b.post(c, profile, POST_SEGMENTS, true);
    b.finish()
}

fn pillar(s: &Support, p: &Pillar, model: &Model, c: V2) -> Built {
    let gap = s.gap;
    let r = 0.5 * p.diameter;
    let tip = geom::circle(c, 0.5 * p.tip_diameter, POST_SEGMENTS, 0.0);
    let Some(under) = model.underside_over(&tip, BED) else {
        return Built::empty(
            s.id,
            c,
            Status::NoModelAbove,
            "nothing of the model is over the pillar",
        );
    };
    let disc = geom::circle(c, r, POST_SEGMENTS, 0.0);
    let floor = model
        .topside_below(&disc, under - 1e-6)
        .filter(|z| *z > BED);
    let base_v = floor.map_or(0.0, |z| z + gap);
    let top_v = under - gap;
    if top_v - base_v < 1.0 {
        return Built::empty(
            s.id,
            c,
            Status::Blocked,
            "there is not 1 mm of room for the pillar",
        );
    }
    let mid = 0.5 * (base_v + top_v);
    let Some(top) = search(mid + 0.2, top_v, |z| {
        model.clear(&post_mesh(c, &pillar_profile(p, mid, mid, z)), gap)
    }) else {
        return Built::empty(
            s.id,
            c,
            Status::Blocked,
            "the model is closer beside the pillar than the gap",
        );
    };
    let lower_ok = |b: f64| model.clear(&post_mesh(c, &[(r, b), (r, mid)]), gap);
    let base = if floor.is_none() {
        if !lower_ok(0.0) {
            return Built::empty(
                s.id,
                c,
                Status::Blocked,
                "the model is closer beside the pillar than the gap",
            );
        }
        0.0
    } else if lower_ok(base_v) {
        base_v
    } else {
        // the lowest base that keeps the gap (higher bases are shorter, so they keep it)
        let (mut lo, mut hi) = (base_v, mid - 0.2);
        if !lower_ok(hi) {
            return Built::empty(
                s.id,
                c,
                Status::Blocked,
                "the model is closer under the pillar than the gap",
            );
        }
        for _ in 0..SEARCH_STEPS {
            let m = 0.5 * (lo + hi);
            if lower_ok(m) {
                hi = m;
            } else {
                lo = m;
            }
        }
        hi
    };
    let mesh = post_mesh(c, &pillar_profile(p, base, mid, top));
    Built {
        id: s.id,
        status: Status::Built,
        detail: None,
        mesh: Some(mesh),
        at: c,
        top: Some(top),
        contacts: vec![[c[0], c[1], top]],
        over: vec![under],
        clearance: None,
        pieces: 1,
        span: None,
        on_model: floor.is_some(),
    }
}

// ---------------------------------------------------------------------------------------
// Brim
// ---------------------------------------------------------------------------------------

fn brim(s: &Support, b: &Brim, model: &Model) -> Built {
    match b.mode {
        super::model::BrimMode::Ring => {}
        super::model::BrimMode::SinglePad => return super::pad::pad(s, b, model),
        super::model::BrimMode::MouseEars => return super::pad::ears(s, b, model),
    }
    let pts = model.slab_points(b.height + s.gap);
    let hull = geom::convex_hull(&pts);
    let at = if hull.is_empty() {
        [0.0, 0.0]
    } else {
        let n = hull.len() as f64;
        [
            hull.iter().map(|q| q[0]).sum::<f64>() / n,
            hull.iter().map(|q| q[1]).sum::<f64>() / n,
        ]
    };
    if hull.len() < 3 {
        return Built::empty(
            s.id,
            at,
            Status::NoModelAbove,
            "nothing of the body rests on the plate",
        );
    }
    // the inner edge keeps the gap everywhere (its corners lie outside the circle of the gap)
    let inner = if s.gap > 1e-9 {
        geom::rounded_hull_outside(&pts, s.gap, ROUND_SEGMENTS)
    } else {
        hull
    };
    let outer = geom::rounded_hull(&pts, s.gap + b.width, ROUND_SEGMENTS);
    let mut m = Builder::default();
    m.slab(&outer, &[inner], &[], 0.0, b.height);
    Built {
        id: s.id,
        status: Status::Built,
        detail: None,
        mesh: Some(m.finish()),
        at,
        top: Some(b.height),
        contacts: Vec::new(),
        over: Vec::new(),
        clearance: None,
        pieces: 1,
        span: None,
        on_model: false,
    }
}
