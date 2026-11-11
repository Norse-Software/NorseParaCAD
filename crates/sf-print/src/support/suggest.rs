//! Half-automatic support (F16.6): Norse ParaCAD proposes supports for a body as it stands on the
//! plate, and the person keeps, moves, resizes or removes them (the `print.support_*`
//! commands). The proposal is made from:
//!
//! * the **overhangs** of the placed body (the print check's rule, `sf_sculpt::export::overhangs`,
//!   with the angle as a parameter), grouped into connected areas. Per area, by its size seen
//!   from above: a small one (a point or a tip, up to 3 mm across) gets a thumbtack under its
//!   lowest point, a roundish one up to 12 mm a cluster of thumbtacks, a longer or larger one
//!   shark fins along its long axis (one per `spacing` across it), each fin as long as the area
//!   is under its line less room for the foot and the gap. With `pillars: true` an area gets
//!   plain pillars on a grid of `spacing` instead.
//! * the **sharp corners** of what rests on the plate (less than `corner_angle`, recommended: 100
//!   degrees), which get a mouse ear each.
//!
//! Every proposal is made against the model before it is given; one that cannot be made, or
//! that would touch a support proposed before it or one that stays, is left out with a note.

use std::collections::BTreeMap;

use sf_sculpt::export::{Mesh, OverhangOptions, overhangs};

use super::build::{self, Built, bed_corners, model_point};
use super::clearance::Model;
use super::geom::{self, V2};
use super::model::{Comb, Ear, Fin, Kind, Pillar, Support, Tack, Tree, Tunnel};
use crate::check::BED_TOLERANCE;
use crate::model::{V3, apply, transpose};
use crate::place::Placed;

/// An overhang lower than this over the plate is too low for a support (mm); a curved flank that
/// rolls off the plate (a cylinder lying on its side) is supported from this height up.
pub const MIN_SUPPORT_HEIGHT: f64 = 1.5;

/// The most supports one suggestion makes.
pub const MAX_PROPOSALS: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Faces steeper than this from the vertical need support, degrees (default 45).
    pub max_overhang_deg: f64,
    /// Smaller overhang areas are left alone, mm2.
    pub min_area: f64,
    /// Between the fins (and pillars) across a wide area, mm.
    pub spacing: f64,
    /// The gap of the supports under the model; each kind's own default when None.
    pub gap: Option<f64>,
    /// Mouse ears on sharp corners resting on the plate.
    pub mouse_ears: bool,
    /// Corners sharper than this get an ear, degrees (recommended: 100).
    pub corner_angle: f64,
    /// Pillars instead of fins and thumbtacks.
    pub pillars: bool,
    /// A brim round the body.
    pub brim: bool,
    /// Combs under domes and arches, and tunnel blocks under level bridges with walls on both
    /// sides (instead of fins).
    pub combs: bool,
    pub tunnels: bool,
    /// Sprue ears instead of mouse ears on the sharp corners.
    pub sprue_ears: bool,
    /// Mouse ears with a chamfer on the model's corner edges (not for sprue ears).
    pub chamfer: bool,
    /// Trees instead of everything else under the overhang (F16.8, F16.10f).
    pub tree: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            max_overhang_deg: 45.0,
            min_area: 1.0,
            spacing: 8.0,
            gap: None,
            mouse_ears: true,
            corner_angle: 100.0,
            pillars: false,
            brim: false,
            combs: true,
            tunnels: true,
            sprue_ears: false,
            chamfer: false,
            tree: false,
        }
    }
}

/// One area of overhang: its triangles (of the placed mesh).
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub triangles: Vec<usize>,
    pub area: f64,
    pub lowest: V3,
}

/// The overhang of the placed mesh, grouped into areas that share edges (in the order of
/// their first triangle).
pub fn overhang_areas(mesh: &Mesh, max_overhang_deg: f64) -> Vec<Area> {
    let o = overhangs(
        mesh,
        &OverhangOptions {
            build_direction: [0.0, 0.0, 1.0],
            max_angle_deg: max_overhang_deg,
            // the body's lowest point: the plate, or its raft
            bed_height: Some(mesh.bounding_box().map_or(0.0, |b| b.0[2])),
            bed_tolerance: BED_TOLERANCE,
        },
    );
    let tris: Vec<usize> = o.triangles.iter().map(|&t| t as usize).collect();
    group_areas(mesh, &tris)
}

/// Triangles grouped into areas that share edges (in the order of their first triangle).
pub fn group_areas(mesh: &Mesh, tris: &[usize]) -> Vec<Area> {
    let mut parent: Vec<usize> = (0..tris.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_edge: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (k, &t) in tris.iter().enumerate() {
        let tr = mesh.triangles[t];
        for i in 0..3 {
            let (a, b) = (tr[i], tr[(i + 1) % 3]);
            let key = (a.min(b), a.max(b));
            if let Some(&other) = by_edge.get(&key) {
                let (ra, rb) = (root(&mut parent, k), root(&mut parent, other));
                if ra != rb {
                    parent[ra.max(rb)] = ra.min(rb);
                }
            } else {
                by_edge.insert(key, k);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (k, &t) in tris.iter().enumerate() {
        let r = root(&mut parent, k);
        groups.entry(r).or_default().push(t);
    }
    groups
        .into_values()
        .map(|triangles| {
            let area = triangles.iter().map(|&t| mesh.triangle_area(t)).sum();
            let lowest = triangles
                .iter()
                .flat_map(|&t| mesh.corners(t))
                .min_by(|a, b| a[2].total_cmp(&b[2]).then(a[0].total_cmp(&b[0])))
                .unwrap_or([0.0; 3]);
            Area {
                triangles,
                area,
                lowest,
            }
        })
        .collect()
}

/// Where along `dir` the line through `origin` runs under the area's triangles (seen from
/// above): each stretch of it that is under the area, first to last, in order. A line across a
/// ring or past a hole gives one stretch per side of the opening, not one over the opening.
fn along_line(mesh: &Mesh, area: &Area, origin: V2, dir: V2, reach: f64) -> Vec<(f64, f64)> {
    let seg = vec![
        geom::add(origin, geom::scale(dir, -reach)),
        geom::add(origin, geom::scale(dir, reach)),
    ];
    let mut pieces: Vec<(f64, f64)> = Vec::new();
    for &t in &area.triangles {
        let c = mesh.corners(t);
        let shadow = geom::ccw(c.iter().map(|p| [p[0], p[1]]).collect());
        if geom::area(&shadow).abs() < 1e-12 {
            continue;
        }
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for q in geom::clip_convex(&seg, &shadow) {
            let u = geom::dot(geom::sub(q, origin), dir);
            lo = lo.min(u);
            hi = hi.max(u);
        }
        if lo <= hi {
            pieces.push((lo, hi));
        }
    }
    pieces.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in pieces {
        match out.last_mut() {
            // triangles that meet along the line make one stretch
            Some(last) if lo <= last.1 + 1e-3 => last.1 = last.1.max(hi),
            _ => out.push((lo, hi)),
        }
    }
    out
}

/// Whether the point is under one of the area's triangles (seen from above).
fn under_area(mesh: &Mesh, area: &Area, p: V2) -> bool {
    area.triangles.iter().any(|&t| {
        let c = mesh.corners(t);
        let shadow = geom::ccw(c.iter().map(|q| [q[0], q[1]]).collect());
        geom::area(&shadow).abs() > 1e-12 && geom::in_convex(p, &shadow, 1e-9)
    })
}

/// A new support of `kind` for `body` touching the model over `xy`: its anchor is the model's
/// lowest face over that point (as a point of the body as modelled). None when nothing is over
/// it.
pub fn anchored(
    body: &str,
    kind: Kind,
    gap: f64,
    xy: V2,
    placed: &Placed,
    model: &Model,
) -> Option<Support> {
    let z = model.underside_over(&geom::circle(xy, 0.05, 8, 0.0), 1e-3)?;
    Some(Support {
        id: 0,
        body: body.to_owned(),
        kind,
        anchor: model_point(placed, [xy[0], xy[1], z]),
        gap,
        slot: None,
        include: true,
        suggested: true,
        interface: None,
    })
}

/// A direction on the plate as a direction of the body as modelled.
pub fn model_direction(placed: &Placed, d: V2) -> V3 {
    apply(&transpose(&placed.rotation), [d[0], d[1], 0.0])
}

/// Points under the area on a grid `spacing` apart in the frame (`centre`, `a`, `b`), each
/// under one of its triangles, nearest the middle first.
fn grid_under(
    mesh: &Mesh,
    area: &Area,
    centre: V2,
    a: V2,
    ext: [(f64, f64); 2],
    spacing: f64,
) -> Vec<V2> {
    let b = [-a[1], a[0]];
    let ((a0, a1), (b0, b1)) = (ext[0], ext[1]);
    let na = (((a1 - a0) / spacing).ceil() as usize).max(1);
    let nb = (((b1 - b0) / spacing).ceil() as usize).max(1);
    let mut out: Vec<V2> = Vec::new();
    for i in 0..na {
        for j in 0..nb {
            let ua = a0 + (a1 - a0) * (i as f64 + 0.5) / na as f64;
            let ub = b0 + (b1 - b0) * (j as f64 + 0.5) / nb as f64;
            let p = geom::add(centre, geom::add(geom::scale(a, ua), geom::scale(b, ub)));
            if under_area(mesh, area, p) {
                out.push(p);
            }
        }
    }
    out.sort_by(|p, q| {
        geom::dist(*p, centre)
            .total_cmp(&geom::dist(*q, centre))
            .then(p[0].total_cmp(&q[0]))
            .then(p[1].total_cmp(&q[1]))
    });
    out
}

/// The middle (weighted by area, seen from above), long axis and extents along it and across
/// of an area.
fn shape(mesh: &Mesh, area: &Area) -> (V2, V2, [(f64, f64); 2]) {
    let (mut sw, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for &t in &area.triangles {
        let k = mesh.corners(t);
        let w =
            0.5 * geom::orient([k[0][0], k[0][1]], [k[1][0], k[1][1]], [k[2][0], k[2][1]]).abs();
        let c = mesh.centroid(t);
        sw += w;
        cx += w * c[0];
        cy += w * c[1];
    }
    let centre = [cx / sw.max(1e-300), cy / sw.max(1e-300)];
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for &t in &area.triangles {
        let c = mesh.corners(t);
        let v: Vec<V2> = c.iter().map(|p| geom::sub([p[0], p[1]], centre)).collect();
        let a = 0.5 * geom::orient(v[0], v[1], v[2]).abs();
        let sum = geom::add(geom::add(v[0], v[1]), v[2]);
        let k = a / 12.0;
        sxx += k * (v.iter().map(|q| q[0] * q[0]).sum::<f64>() + sum[0] * sum[0]);
        syy += k * (v.iter().map(|q| q[1] * q[1]).sum::<f64>() + sum[1] * sum[1]);
        sxy += k * (v.iter().map(|q| q[0] * q[1]).sum::<f64>() + sum[0] * sum[1]);
    }
    let phi = if (sxx - syy).abs() + sxy.abs() <= 1e-9 * (sxx + syy).max(1e-300) {
        0.0
    } else {
        0.5 * (2.0 * sxy).atan2(sxx - syy)
    };
    let a = geom::dir(phi);
    let b = [-a[1], a[0]];
    let proj = |d: V2| {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &t in &area.triangles {
            for p in mesh.corners(t) {
                let u = geom::dot(geom::sub([p[0], p[1]], centre), d);
                lo = lo.min(u);
                hi = hi.max(u);
            }
        }
        (lo, hi)
    };
    (centre, a, [proj(a), proj(b)])
}

/// The largest angle between the faces of an area and their mean direction, degrees: 0 for a
/// flat underside, large for a dome or an arch.
pub fn spread(mesh: &Mesh, area: &Area) -> f64 {
    let mut m = [0.0; 3];
    let normals: Vec<V3> = area
        .triangles
        .iter()
        .map(|&t| {
            let n = mesh.raw_normal(t);
            let l = crate::model::norm(n).max(1e-300);
            [n[0] / l, n[1] / l, n[2] / l]
        })
        .collect();
    for (n, &t) in normals.iter().zip(&area.triangles) {
        let w = mesh.triangle_area(t);
        for k in 0..3 {
            m[k] += w * n[k];
        }
    }
    let l = crate::model::norm(m).max(1e-300);
    let m = [m[0] / l, m[1] / l, m[2] / l];
    normals
        .iter()
        .map(|n| {
            crate::model::dot(*n, m)
                .clamp(-1.0, 1.0)
                .acos()
                .to_degrees()
        })
        .fold(0.0, f64::max)
}

/// The contacts of a tree put by hand at `xy`: points `spacing` apart under the overhang area
/// that is over `xy` (the faces steeper than `angle`), nearest first and at most a tree's
/// number, within 12 mm; just `xy` when no overhang is over it.
pub fn tree_contacts(placed: &Placed, mesh: &Mesh, xy: V2, angle: f64, spacing: f64) -> Vec<V2> {
    let _ = placed;
    let Some(area) = overhang_areas(mesh, angle)
        .into_iter()
        .find(|a| under_area(mesh, a, xy))
    else {
        return vec![xy];
    };
    let (centre, a, ext) = shape(mesh, &area);
    let mut pts = grid_under(mesh, &area, centre, a, ext, spacing);
    pts.retain(|p| geom::dist(*p, xy) <= 12.0 && geom::dist(*p, xy) > 0.5 * spacing);
    pts.sort_by(|p, q| geom::dist(*p, xy).total_cmp(&geom::dist(*q, xy)));
    let mut out = vec![xy];
    out.extend(pts.into_iter().take(super::tree::MAX_CONTACTS - 1));
    out
}

/// Contacts grouped into trees: each group within `reach` of its first point, at most
/// `most` points, in the order given.
pub fn group(points: &[V2], reach: f64, most: usize) -> Vec<Vec<V2>> {
    let mut used = vec![false; points.len()];
    let mut out = Vec::new();
    for i in 0..points.len() {
        if used[i] {
            continue;
        }
        let mut g = vec![points[i]];
        used[i] = true;
        for j in i + 1..points.len() {
            if !used[j] && g.len() < most && geom::dist(points[i], points[j]) <= reach {
                g.push(points[j]);
                used[j] = true;
            }
        }
        out.push(g);
    }
    out
}

/// Put a support that was anchored under the model on the list; say so when nothing is over
/// the place it was meant for.
fn hold(
    wanted: &mut Vec<Support>,
    notes: &mut Vec<String>,
    label: &str,
    found: Option<Support>,
    at: V2,
) {
    match found {
        Some(sp) => wanted.push(sp),
        None => notes.push(format!(
            "{label}: nothing of the model is over ({:.1}, {:.1}), so no support was put there.",
            at[0], at[1]
        )),
    }
}

/// What a suggestion proposes, made against the model, and notes on what it left out.
pub fn suggest(
    body: &str,
    placed: &Placed,
    mesh: &Mesh,
    opt: &Options,
    staying: &[Mesh],
) -> (Vec<(Support, Built)>, Vec<String>) {
    let model = Model::new(mesh);
    let mut notes: Vec<String> = Vec::new();
    let mut wanted: Vec<Support> = Vec::new();
    let gap_of = |k: &Kind| opt.gap.unwrap_or_else(|| k.default_gap());
    // The areas to hold up. One that starts at the plate (a flank that rolls off it, like a
    // cylinder lying on its side) is held where it is high enough for a support: the faces
    // whose lowest corner is MIN_SUPPORT_HEIGHT over the plate or more, each connected piece
    // of them as an area of its own (the supports go under the flank, along the contact line,
    // not at the corners); the part below stays for the first layers and is said.
    let mut work: Vec<(String, Area)> = Vec::new();
    for (n, area) in overhang_areas(mesh, opt.max_overhang_deg)
        .into_iter()
        .enumerate()
    {
        let label = format!("overhang {} ({:.1} mm2)", n + 1, area.area);
        if area.area < opt.min_area {
            notes.push(format!(
                "{label}: smaller than {} mm2, left alone.",
                opt.min_area
            ));
            continue;
        }
        if area.lowest[2] >= MIN_SUPPORT_HEIGHT {
            work.push((label, area));
            continue;
        }
        let high: Vec<usize> = area
            .triangles
            .iter()
            .copied()
            .filter(|&t| mesh.corners(t).iter().all(|p| p[2] >= MIN_SUPPORT_HEIGHT))
            .collect();
        let pieces: Vec<Area> = group_areas(mesh, &high)
            .into_iter()
            .filter(|a| a.area >= opt.min_area)
            .collect();
        if pieces.is_empty() {
            notes.push(format!(
                "{label}: its lowest point is {:.2} mm over the plate, too low for a support.",
                area.lowest[2]
            ));
            continue;
        }
        let held: f64 = pieces.iter().map(|a| a.area).sum();
        notes.push(format!(
            "{label}: it starts at the plate; {held:.1} mm2 of it higher than {MIN_SUPPORT_HEIGHT} mm is held, the {:.1} mm2 nearest the plate is too low for a support.",
            area.area - held
        ));
        for (k, a) in pieces.into_iter().enumerate() {
            work.push((format!("{label}, flank part {}", k + 1), a));
        }
    }
    for (label, area) in work {
        // the area seen from above: its middle and long axis (weighted by area)
        let (mut sw, mut cx, mut cy) = (0.0, 0.0, 0.0);
        for &t in &area.triangles {
            let k = mesh.corners(t);
            let w = 0.5
                * geom::orient([k[0][0], k[0][1]], [k[1][0], k[1][1]], [k[2][0], k[2][1]]).abs();
            let c = mesh.centroid(t);
            sw += w;
            cx += w * c[0];
            cy += w * c[1];
        }
        let centre = [cx / sw.max(1e-300), cy / sw.max(1e-300)];
        let pts: Vec<V2> = area
            .triangles
            .iter()
            .flat_map(|&t| mesh.corners(t))
            .map(|p| [p[0], p[1]])
            .collect();
        // the second moments of the area seen from above (exact per triangle:
        // A / 12 (sum of v v' + s s'), corners v about the middle, s their sum)
        let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
        for &t in &area.triangles {
            let c = mesh.corners(t);
            let v: Vec<V2> = c.iter().map(|p| geom::sub([p[0], p[1]], centre)).collect();
            let a = 0.5 * geom::orient(v[0], v[1], v[2]).abs();
            let sum = geom::add(geom::add(v[0], v[1]), v[2]);
            let k = a / 12.0;
            sxx += k * (v.iter().map(|q| q[0] * q[0]).sum::<f64>() + sum[0] * sum[0]);
            syy += k * (v.iter().map(|q| q[1] * q[1]).sum::<f64>() + sum[1] * sum[1]);
            sxy += k * (v.iter().map(|q| q[0] * q[1]).sum::<f64>() + sum[0] * sum[1]);
        }
        let phi = if (sxx - syy).abs() + sxy.abs() <= 1e-9 * (sxx + syy).max(1e-300) {
            0.0
        } else {
            0.5 * (2.0 * sxy).atan2(sxx - syy)
        };
        let a = geom::dir(phi);
        let b = [-a[1], a[0]];
        let proj = |d: V2| {
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for q in &pts {
                let u = geom::dot(geom::sub(*q, centre), d);
                lo = lo.min(u);
                hi = hi.max(u);
            }
            (lo, hi)
        };
        let ((a0, a1), (b0, b1)) = (proj(a), proj(b));
        let (ea, eb) = (a1 - a0, b1 - b0);
        let reach = ea + eb + 10.0;
        if opt.pillars {
            let s = opt.spacing;
            let na = ((ea / s).ceil() as usize).max(1);
            let nb = ((eb / s).ceil() as usize).max(1);
            for i in 0..na {
                for j in 0..nb {
                    let ua = a0 + ea * (i as f64 + 0.5) / na as f64;
                    let ub = b0 + eb * (j as f64 + 0.5) / nb as f64;
                    let p = geom::add(centre, geom::add(geom::scale(a, ua), geom::scale(b, ub)));
                    if !under_area(mesh, &area, p) {
                        continue;
                    }
                    let k = Kind::Pillar(Pillar::default());
                    hold(
                        &mut wanted,
                        &mut notes,
                        &label,
                        anchored(body, k.clone(), gap_of(&k), p, placed, &model),
                        p,
                    );
                }
            }
            continue;
        }
        if opt.tree {
            let pts = grid_under(
                mesh,
                &area,
                centre,
                a,
                [(a0, a1), (b0, b1)],
                0.6 * opt.spacing,
            );
            let pts = if pts.is_empty() {
                vec![[area.lowest[0], area.lowest[1]]]
            } else {
                pts
            };
            for g in group(&pts, 1.5 * opt.spacing, 8) {
                let mut contacts: Vec<V3> = Vec::new();
                for p in &g {
                    if let Some(sp) =
                        anchored(body, Kind::Tree(Tree::default()), 0.2, *p, placed, &model)
                    {
                        contacts.push(sp.anchor);
                    }
                }
                if contacts.is_empty() {
                    continue;
                }
                let k = Kind::Tree(Tree {
                    contacts: contacts.clone(),
                    ..Tree::default()
                });
                wanted.push(Support {
                    id: 0,
                    body: body.to_owned(),
                    gap: gap_of(&k),
                    kind: k,
                    anchor: contacts[0],
                    slot: None,
                    include: true,
                    suggested: true,
                    interface: None,
                });
            }
            continue;
        }
        if (opt.combs || opt.tunnels) && ea.max(eb) > 12.0 {
            // a level bridge with walls on both sides at the plate: a tunnel block
            let level = spread(mesh, &area) < 5.0;
            let probe = (area.lowest[2] - 0.6).min(1.0);
            // walls on both sides of the opening, along or across it
            let walled = |d: V2, half: f64| {
                let most = half + 3.0;
                let hit = |d: V2| {
                    super::tunnel::reach(&model, centre, d, most, 0.3, probe)
                        .is_some_and(|x| x < most - 1e-6)
                };
                hit(d) && hit(geom::scale(d, -1.0))
            };
            // a bridge is a solid piece: not a ring or an area round a hole, whose middle is
            // open air (a block there would have nothing over it)
            let solid = under_area(mesh, &area, centre);
            let walls = opt.tunnels
                && solid
                && level
                && probe >= 0.3
                && (walled(a, 0.5 * ea) || walled(b, 0.5 * eb));
            if walls {
                let k = Kind::Tunnel(Tunnel {
                    length: ea + 6.0,
                    width: eb + 6.0,
                    along: model_direction(placed, a),
                    ..Tunnel::default()
                });
                if let Some(sp) = anchored(body, k.clone(), gap_of(&k), centre, placed, &model) {
                    wanted.push(sp);
                    continue;
                }
            }
            if opt.combs && spread(mesh, &area) >= 20.0 && solid {
                // a dome or an arch: a comb under its middle, along its long axis
                let mid = geom::add(
                    centre,
                    geom::add(
                        geom::scale(a, 0.5 * (a0 + a1)),
                        geom::scale(b, 0.5 * (b0 + b1)),
                    ),
                );
                let k = Kind::Comb(Comb {
                    length: (ea - 1.0).max(2.0),
                    width: (eb - 1.0).max(2.0),
                    along: model_direction(placed, a),
                    ..Comb::default()
                });
                if let Some(sp) = anchored(body, k.clone(), gap_of(&k), mid, placed, &model) {
                    wanted.push(sp);
                    continue;
                }
            }
        }
        if ea.max(eb) <= 3.0 {
            let k = Kind::Thumbtack(Tack::default());
            let at = [area.lowest[0], area.lowest[1]];
            hold(
                &mut wanted,
                &mut notes,
                &label,
                anchored(body, k.clone(), gap_of(&k), at, placed, &model),
                at,
            );
            continue;
        }
        if ea <= 12.0 && eb >= 0.5 * ea {
            let spacing = Tack::default().spacing;
            let count = ((area.area / (spacing * spacing)).round() as u32).clamp(1, 9);
            let k = Kind::Thumbtack(Tack {
                count,
                ..Tack::default()
            });
            hold(
                &mut wanted,
                &mut notes,
                &label,
                anchored(body, k.clone(), gap_of(&k), centre, placed, &model),
                centre,
            );
            continue;
        }
        // fins `spacing` apart, but never so close that their feet meet
        let foot = Fin::default().foot_width + 0.5;
        let lines = ((eb / opt.spacing).ceil() as usize)
            .min((eb / foot).floor() as usize)
            .max(1);
        for j in 0..lines {
            let ub = b0 + eb * (j as f64 + 0.5) / lines as f64;
            let origin = geom::add(centre, geom::scale(b, ub));
            for (t0, t1) in along_line(mesh, &area, origin, a, reach) {
                let base = Fin::default();
                let gap = opt.gap.unwrap_or(0.2);
                let length = (t1 - t0) - 2.0 * (base.foot_margin + gap + 0.5);
                let mid = geom::add(origin, geom::scale(a, 0.5 * (t0 + t1)));
                if length < 4.0 {
                    let k = Kind::Thumbtack(Tack::default());
                    hold(
                        &mut wanted,
                        &mut notes,
                        &label,
                        anchored(body, k.clone(), gap_of(&k), mid, placed, &model),
                        mid,
                    );
                    continue;
                }
                let k = Kind::SharkFin(Fin {
                    length,
                    along: model_direction(placed, a),
                    ..base
                });
                hold(
                    &mut wanted,
                    &mut notes,
                    &label,
                    anchored(body, k.clone(), gap_of(&k), mid, placed, &model),
                    mid,
                );
            }
        }
    }
    if opt.mouse_ears {
        let r = 0.5 * Ear::default().diameter;
        let mut used: Vec<V2> = Vec::new();
        for k in bed_corners(mesh) {
            if k.angle >= opt.corner_angle {
                continue;
            }
            if used.iter().any(|u| geom::dist(*u, k.at) < 2.0 * r) {
                notes.push(format!(
                    "the corner at ({:.1}, {:.1}) is closer than an ear's width to another ear: left without one.",
                    k.at[0], k.at[1]
                ));
                continue;
            }
            used.push(k.at);
            let kind = if opt.sprue_ears {
                Kind::SprueEar(super::model::Sprue::default())
            } else {
                Kind::MouseEar(Ear {
                    chamfer: opt.chamfer,
                    ..Ear::default()
                })
            };
            wanted.push(Support {
                id: 0,
                body: body.to_owned(),
                gap: kind.default_gap(),
                kind,
                anchor: model_point(placed, [k.at[0], k.at[1], 0.0]),
                slot: None,
                include: true,
                suggested: true,
                interface: None,
            });
        }
    }
    if opt.brim {
        let kind = Kind::Brim(super::model::Brim::default());
        wanted.push(Support {
            id: 0,
            body: body.to_owned(),
            gap: kind.default_gap(),
            kind,
            anchor: [0.0; 3],
            slot: None,
            include: true,
            suggested: true,
            interface: None,
        });
    }
    // make each, keep what is made and apart from the ones before it
    let mut out: Vec<(Support, Built)> = Vec::new();
    for mut sp in wanted {
        if out.len() >= MAX_PROPOSALS {
            notes.push(format!(
                "more than {MAX_PROPOSALS} supports: the rest are left out."
            ));
            break;
        }
        if sp.validate().is_err() {
            continue;
        }
        let mut b = build::build(&sp, placed, mesh);
        // an ear whose corner cannot take the chamfer is made without it
        if b.mesh.is_none()
            && let Kind::MouseEar(e) = &mut sp.kind
            && e.chamfer
        {
            e.chamfer = false;
            let plain = build::build(&sp, placed, mesh);
            if plain.mesh.is_some() {
                notes.push(format!(
                    "the mouse ear at ({:.1}, {:.1}) has no chamfer: {}.",
                    plain.at[0],
                    plain.at[1],
                    b.detail.clone().unwrap_or_default()
                ));
                b = plain;
            } else if let Kind::MouseEar(e) = &mut sp.kind {
                e.chamfer = true;
            }
        }
        let Some(m) = &b.mesh else {
            notes.push(format!(
                "a {} at ({:.1}, {:.1}) could not be made: {}.",
                sp.kind.name().replace('_', " "),
                b.at[0],
                b.at[1],
                b.detail.clone().unwrap_or_default()
            ));
            continue;
        };
        let touches = out
            .iter()
            .filter_map(|(_, o)| o.mesh.as_ref())
            .chain(staying)
            .any(|om| Model::new(om).distance(m, 0.1) < 0.1);
        if touches {
            notes.push(format!(
                "a {} at ({:.1}, {:.1}) would touch another support: left out.",
                sp.kind.name().replace('_', " "),
                b.at[0],
                b.at[1]
            ));
            continue;
        }
        out.push((sp, b));
    }
    (out, notes)
}
