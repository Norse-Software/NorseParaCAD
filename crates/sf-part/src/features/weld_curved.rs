//! Fillet welds along edges that are not straight: a tube standing on a plate, a round boss, a pipe
//! meeting a pipe, any curved joint between two faces (flat or curved).
//!
//! The section is the same triangle as on a straight edge: at a place on the joint edge, with the
//! edge's tangent `t` and the outward normals `n1`, `n2` of the two faces there, each leg runs
//! `leg` along its face, square to the edge, on the side the other face looks to.
//!
//! * **An arc or circle** whose two faces are round about the circle's axis (a tube or boss on a
//!   plate, a shaft against a shoulder): the section at the start is turned about the axis, which
//!   is exact. By Pappus the bead's volume is `A * R_c * angle`, `A = leg^2 / 2 * sin(corner)` and
//!   `R_c` the distance of the triangle's centroid from the axis (for a tube of radius `R` on a
//!   plate `R_c = R + leg / 3`, so a full ring is `leg^2 / 2 * 2 pi (R + leg / 3)`).
//! * **Any other curve** (an ellipse, the saddle where two pipes meet, a spline), or an arc whose
//!   faces are not round about it: the section is worked out afresh at stations along the edge,
//!   evenly by length, and a loft is made through them (closed round on itself for a whole closed
//!   edge). Its volume is checked against `integral of A(s) (dC/ds . t) ds` (the area times the
//!   speed of the centroid across the section's plane), worked out from twice as many stations;
//!   a bead off by more than 1 % is refused rather than kept.
//!
//! Each piece is checked for validity. An intermittent weld measures its pieces along the edge.
//!
//! A **weld preparation (groove)** along a curved edge uses the same section as on a straight edge
//! (the root gap set-back over the plate's thickness and the bevel triangle below the root face),
//! with `u` along the groove face away from the end and `w` along the end face into the plate,
//! worked out from the faces' normals at each place. The thickness is how far the end face runs
//! along `w` from the edge. On an arc whose faces are round about its axis (a pipe end, a hole in a
//! plate) the section is turned about the axis, which is exact: the plate taken out is
//! `A * R_c * angle` (Pappus). On any other curve the tool is lofted through sections and checked
//! against the integral as the bead is.

use sf_kernel::sweeps::{LoftOptions, edge_point_at, loft_with};
use sf_kernel::{EdgeKind, Shape};

use super::v3::{V3, add, cross, dot, len, mul, sub, unit, volume};
use crate::error::{Built, FeatureError, fail};

/// One piece of a curved weld bead and what it was meant to be.
pub(super) struct CurvedPiece {
    pub bead: Shape,
    /// Length along the joint edge.
    pub length: f64,
    /// The volume worked out from the section (Pappus for an arc, the integral for a curve).
    pub nominal: f64,
    /// The angle between the legs at the start, in degrees.
    pub angle: f64,
}

/// The outward normal of a face at the place nearest `p`, and how far `p` is from the face.
fn normal_near(face: &Shape, p: V3) -> Option<(V3, f64)> {
    let at = face.face_project(p).ok()?;
    let n = face.face_normal_at(at.u, at.v).ok()?;
    Some((unit(n)?, at.distance))
}

/// The legs at a place on the edge: (u1, u2, angle in degrees).
fn legs(name: &str, t: V3, n1: V3, n2: V3) -> Built<(V3, V3, f64)> {
    let toward = |n: V3, other: V3| {
        let c = cross(n, t);
        if dot(c, other) >= 0.0 {
            c
        } else {
            mul(c, -1.0)
        }
    };
    let (Some(u1), Some(u2)) = (unit(toward(n1, n2)), unit(toward(n2, n1))) else {
        return fail(format!(
            "{name}: along a curved edge the two faces meet at no angle (they touch side by side), so there is no corner to weld"
        ));
    };
    let angle = dot(u1, u2).clamp(-1.0, 1.0).acos().to_degrees();
    if !(1.0..=179.0).contains(&angle) {
        return fail(format!(
            "{name}: along a curved edge the faces meet at {angle:.1} degrees, too sharp for a fillet weld"
        ));
    }
    Ok((u1, u2, angle))
}

/// A station on the edge: the point, the tangent, the legs and the corner angle.
struct Station {
    p: V3,
    t: V3,
    u1: V3,
    u2: V3,
    angle: f64,
}

fn station(name: &str, edge: &Shape, faces: (&Shape, &Shape), f: f64) -> Built<Station> {
    let (p, t) = edge_point_at(edge, f).ok_or_else(|| {
        FeatureError(format!(
            "{name}: a curved edge has no direction at one place"
        ))
    })?;
    let (Some((n1, _)), Some((n2, _))) = (normal_near(faces.0, p), normal_near(faces.1, p)) else {
        return fail(format!(
            "{name}: the faces have no direction at one place along a curved edge"
        ));
    };
    let (u1, u2, angle) = legs(name, t, n1, n2)?;
    Ok(Station {
        p,
        t,
        u1,
        u2,
        angle,
    })
}

/// The two faces of the pool the curved edge lies on all along.
fn faces_of<'a>(
    name: &str,
    edge: &Shape,
    pool: &'a [Shape],
    size: f64,
) -> Built<(&'a Shape, &'a Shape)> {
    let tol = 1e-4 * size.max(1.0);
    let probes: Vec<V3> = [0.0, 0.25, 0.5, 0.75, 1.0]
        .iter()
        .filter_map(|&f| edge_point_at(edge, f).map(|(p, _)| p))
        .collect();
    let on: Vec<&Shape> = pool
        .iter()
        .filter(|face| {
            probes
                .iter()
                .all(|&p| face.distance_to(p).is_ok_and(|d| d <= tol))
        })
        .collect();
    match on.as_slice() {
        [a, b] => Ok((a, b)),
        [] | [_] => fail(format!(
            "{name}: a curved edge does not lie on both faces - pick the edge where the two faces meet or touch (for a tube on a plate: the round edge at its foot, the plate's face and the tube's outside)"
        )),
        _ => fail(format!(
            "{name}: a curved edge lies on more than two of the picked faces, so it is not clear which corner to weld"
        )),
    }
}

/// The triangle of a station as a flat face.
fn triangle(s: &Station, leg: f64) -> Built<Shape> {
    Ok(sf_kernel::polygon_face(&[
        s.p,
        add(s.p, mul(s.u1, leg)),
        add(s.p, mul(s.u2, leg)),
    ])?)
}

fn triangle_wire(s: &Station, leg: f64) -> Built<Shape> {
    Ok(sf_kernel::polyline_wire(
        &[s.p, add(s.p, mul(s.u1, leg)), add(s.p, mul(s.u2, leg))],
        true,
    )?)
}

fn area(s: &Station, leg: f64) -> f64 {
    0.5 * leg * leg * len(cross(s.u1, s.u2))
}

fn centroid(s: &Station, leg: f64) -> V3 {
    add(s.p, mul(add(s.u1, s.u2), leg / 3.0))
}

/// Rotate `v` about the unit `axis` by `a` radians.
fn turn(v: V3, axis: V3, a: f64) -> V3 {
    let (c, s) = (a.cos(), a.sin());
    add(
        add(mul(v, c), mul(cross(axis, v), s)),
        mul(axis, dot(axis, v) * (1.0 - c)),
    )
}

/// Whether the faces are round about the circle's axis: the legs at the middle and the end are the
/// start's legs turned with the circle.
fn round_about(st: &[Station; 3], axis: V3, sweep: f64) -> bool {
    [(1usize, 0.5), (2usize, 1.0)].iter().all(|&(k, f)| {
        let a = sweep * f;
        [(st[0].u1, st[k].u1), (st[0].u2, st[k].u2)]
            .iter()
            .all(|&(u0, uk)| dot(turn(u0, axis, a), uk) > 1.0 - 1e-6)
    })
}

/// The pieces (start, end) along an edge of length `length`, in millimetres from its start.
fn spans(name: &str, length: f64, seg_len: f64, pitch: f64) -> Built<Vec<(f64, f64)>> {
    if pitch > 0.0 {
        let n = ((length - seg_len) / pitch + 1e-9).floor() as i64 + 1;
        if n < 1 {
            return fail(format!(
                "{name}: an edge of length {length:.3} is shorter than one piece of the weld ({seg_len})"
            ));
        }
        Ok((0..n)
            .map(|k| (k as f64 * pitch, k as f64 * pitch + seg_len))
            .collect())
    } else if seg_len > 0.0 && seg_len < length {
        Ok(vec![(0.0, seg_len)])
    } else {
        Ok(vec![(0.0, length)])
    }
}

/// How many stations a loft along `length` gets: about one every leg, at least 24, at most 120.
fn station_count(length: f64, leg: f64) -> usize {
    ((length / leg).ceil() as usize).clamp(24, 120)
}

/// The beads along the curved edges. `pool` is every face picked for the weld; each edge must lie
/// on two of them.
pub(super) fn beads(
    name: &str,
    edges: &[Shape],
    pool: &[Shape],
    leg: f64,
    seg_len: f64,
    pitch: f64,
    log: &mut Vec<String>,
) -> Built<Vec<CurvedPiece>> {
    let mut out = Vec::new();
    for edge in edges {
        let g = edge.edge_geometry()?;
        let length = edge.length()?;
        if length < 1e-9 {
            return fail(format!("{name}: an edge has no length"));
        }
        let size = length.max(leg);
        let faces = faces_of(name, edge, pool, size)?;
        let closed = len(sub(g.first, g.last)) < 1e-7 * size;
        let pieces = spans(name, length, seg_len, pitch)?;
        let whole = pieces.len() == 1 && pieces[0].1 >= length - 1e-9;

        // an arc on faces that are round about its axis: turn the section
        let mut done = false;
        if g.kind == EdgeKind::Circle && g.radius > 1e-9 {
            let st = [
                station(name, edge, faces, 0.0)?,
                station(name, edge, faces, 0.5)?,
                station(name, edge, faces, 1.0)?,
            ];
            let axis = unit(g.axis).unwrap_or([0.0, 0.0, 1.0]);
            // the curve runs counter-clockwise about its axis; walk the same way as the tangent
            let radial = sub(st[0].p, g.centre);
            let dir = if dot(cross(axis, radial), st[0].t) >= 0.0 {
                axis
            } else {
                mul(axis, -1.0)
            };
            let sweep = length / g.radius;
            if round_about(&st, dir, sweep) {
                let area0 = area(&st[0], leg);
                let c = sub(centroid(&st[0], leg), g.centre);
                let r_c = len(sub(c, mul(dir, dot(c, dir))));
                let base = triangle(&st[0], leg)?;
                for &(s0, s1) in &pieces {
                    let a0 = s0 / g.radius;
                    let a1 = s1.min(length) / g.radius;
                    let start = if a0 > 0.0 {
                        sf_kernel::rotate(&base, g.centre, dir, a0.to_degrees())?
                    } else {
                        base.clone()
                    };
                    let bead = sf_kernel::revolve(&start, g.centre, dir, (a1 - a0).to_degrees())?;
                    let nominal = area0 * r_c * (a1 - a0);
                    check(name, &bead, nominal, 1e-6)?;
                    out.push(CurvedPiece {
                        bead,
                        length: (a1 - a0) * g.radius,
                        nominal,
                        angle: st[0].angle,
                    });
                }
                done = true;
            } else {
                log.push(format!(
                    "{name}: the faces along a round edge are not round about its axis, so the bead is lofted through sections"
                ));
            }
        }
        if done {
            continue;
        }

        // any other curve: loft through sections worked out along it
        for &(s0, s1) in &pieces {
            let s1 = s1.min(length);
            let ring = closed && whole;
            let n = station_count(s1 - s0, leg);
            let at = |k: usize, of: usize| s0 + (s1 - s0) * k as f64 / of as f64;
            let count = if ring { n } else { n + 1 };
            let mut st = Vec::with_capacity(count);
            for k in 0..count {
                st.push(station(name, edge, faces, at(k, n) / length)?);
            }
            let wires: Vec<Shape> = st
                .iter()
                .map(|s| triangle_wire(s, leg))
                .collect::<Built<_>>()?;
            let refs: Vec<&Shape> = wires.iter().collect();
            let bead = loft_with(
                &refs,
                LoftOptions {
                    solid: true,
                    closed: ring,
                    ..LoftOptions::default()
                },
            )
            .map_err(|e| {
                FeatureError(format!(
                    "{name}: the bead along a curved edge could not be made ({e}); try a smaller leg"
                ))
            })?;
            // the volume it should have: area times the speed of the centroid across the section
            let fine = 2 * n;
            let mut nominal = 0.0;
            let mut prev: Option<(V3, f64, V3)> = None;
            for k in 0..=fine {
                let s = station(name, edge, faces, at(k, fine) / length)?;
                let (c, a, t) = (centroid(&s, leg), area(&s, leg), s.t);
                if let Some((pc, pa, pt)) = prev {
                    let tm = unit(add(t, pt)).unwrap_or(t);
                    nominal += 0.5 * (a + pa) * dot(sub(c, pc), tm);
                }
                prev = Some((c, a, t));
            }
            check(name, &bead, nominal, 1e-2)?;
            out.push(CurvedPiece {
                bead,
                length: s1 - s0,
                nominal,
                angle: st[0].angle,
            });
        }
    }
    Ok(out)
}

/// A bead must be valid and have about the volume it was meant to have.
fn check(name: &str, bead: &Shape, nominal: f64, rel: f64) -> Built {
    check_as(name, "weld bead", "try a smaller leg", bead, nominal, rel)
}

/// A solid made along a curved edge must be valid and have about the volume its section says.
fn check_as(name: &str, what: &str, hint: &str, solid: &Shape, nominal: f64, rel: f64) -> Built {
    let v = volume(solid).abs();
    if !solid.is_valid() || v < 1e-12 {
        return fail(format!(
            "{name}: the {what} along a curved edge came out broken; {hint} or pick the edge again"
        ));
    }
    if nominal > 0.0 && (v - nominal).abs() > rel * nominal.max(1e-9) {
        return fail(format!(
            "{name}: the {what} along a curved edge came out {v:.3} mm3 where its section says {nominal:.3} mm3, so it is not kept; {hint}"
        ));
    }
    Ok(())
}

// ------------------------------------------------------------------ groove on a curved edge

const HINT: &str = "try a smaller bevel or root gap";

/// The size of a weld preparation: bevel angle (degrees), root face, root gap and how far the
/// cutting tool reaches past the plate.
#[derive(Clone, Copy)]
pub(super) struct GrooveSize {
    pub bevel: f64,
    pub land: f64,
    pub gap: f64,
    pub margin: f64,
}

/// The cutting tool of a groove along one curved edge and what it should take out.
pub(super) struct GroovePiece {
    pub tool: Shape,
    pub length: f64,
    /// The volume of plate inside the groove (Pappus for an arc, the integral for a curve).
    pub nominal: f64,
    /// The greatest plate thickness met along the edge.
    pub thickness: f64,
    /// Whether the section was turned about the arc's axis (exact) rather than lofted.
    pub turned: bool,
}

/// A place on the edge for a groove: the point, the tangent, `u` along the groove face away from
/// the end, `w` along the end face into the plate, and the plate's thickness along `w` there.
struct GrooveStation {
    p: V3,
    t: V3,
    u: V3,
    w: V3,
    thick: f64,
}

/// How far the end face runs from `p` along `w`: the last place the line is still on the face,
/// found by halving (the face is ruled along `w`, as the end of a plate or the wall of a hole is).
fn depth_along(end_face: &Shape, p: V3, w: V3, reach: f64, tol: f64) -> f64 {
    let on = |s: f64| {
        end_face
            .distance_to(add(p, mul(w, s)))
            .is_ok_and(|d| d <= tol)
    };
    if on(reach) {
        return reach;
    }
    let (mut lo, mut hi) = (0.0, reach);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if on(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

fn groove_station(
    name: &str,
    edge: &Shape,
    faces: (&Shape, &Shape),
    f: f64,
    reach: f64,
) -> Built<GrooveStation> {
    let (p, t) = edge_point_at(edge, f).ok_or_else(|| {
        FeatureError(format!(
            "{name}: a curved edge has no direction at one place"
        ))
    })?;
    let t = unit(t).ok_or_else(|| FeatureError(format!("{name}: a curved edge has no length")))?;
    let (Some((nf, _)), Some((ne, _))) = (normal_near(faces.0, p), normal_near(faces.1, p)) else {
        return fail(format!(
            "{name}: the faces have no direction at one place along a curved edge"
        ));
    };
    if dot(nf, ne).abs() > 1e-3 {
        return fail(format!(
            "{name}: the groove face and the end face of the plate must be square to each other all along the edge"
        ));
    }
    let into = |n: V3, away: V3| {
        let c = cross(n, t);
        if dot(c, away) <= 0.0 { c } else { mul(c, -1.0) }
    };
    let bad = || FeatureError(format!("{name}: bad frame along a curved edge"));
    let u = unit(into(nf, ne)).ok_or_else(bad)?;
    let w = unit(into(ne, nf)).ok_or_else(bad)?;
    // tight first (the end overshoots by at most the tolerance); looser for a face the distance
    // cannot be found that closely on
    let near = 1e-3 * reach.max(1.0);
    let mut thick = 0.0;
    for tol in [1e-9, 1e-6] {
        let tol = tol * reach.max(1.0);
        if faces
            .1
            .distance_to(add(p, mul(w, near)))
            .is_ok_and(|d| d <= tol)
        {
            thick = depth_along(faces.1, p, w, reach, tol);
            break;
        }
    }
    Ok(GrooveStation { p, t, u, w, thick })
}

/// The section of the cutting tool as (u, w) points, reaching `m` past the plate.
fn tool_section(size: GrooveSize, thick: f64) -> Vec<(f64, f64)> {
    let d = thick - size.land;
    let tn = size.bevel.to_radians().tan();
    let h = size.gap / 2.0;
    let m = size.margin;
    let mut pts = vec![(-m, -m), (h + (d + m) * tn, -m), (h, d)];
    if h > 1e-9 {
        pts.push((h, thick + m));
        pts.push((-m, thick + m));
    } else {
        pts.push((-m, d));
    }
    pts
}

/// The part of the plate the groove takes, as (u, w) points (the root gap set-back over the whole
/// thickness and the bevel triangle).
fn plate_section(size: GrooveSize, thick: f64) -> Vec<(f64, f64)> {
    let d = thick - size.land;
    let tn = size.bevel.to_radians().tan();
    let h = size.gap / 2.0;
    if h > 1e-9 {
        vec![
            (0.0, 0.0),
            (h + d * tn, 0.0),
            (h, d),
            (h, thick),
            (0.0, thick),
        ]
    } else {
        vec![(0.0, 0.0), (d * tn, 0.0), (0.0, d)]
    }
}

/// Area and centroid (u, w) of a polygon given as (u, w) points.
fn area_centroid(pts: &[(f64, f64)]) -> (f64, (f64, f64)) {
    let n = pts.len();
    let (mut a, mut cu, mut cw) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        let c = p.0 * q.1 - q.0 * p.1;
        a += c;
        cu += (p.0 + q.0) * c;
        cw += (p.1 + q.1) * c;
    }
    let a = a / 2.0;
    if a.abs() < 1e-300 {
        return (0.0, (0.0, 0.0));
    }
    (a.abs(), (cu / (6.0 * a), cw / (6.0 * a)))
}

fn at3(s: &GrooveStation, q: (f64, f64)) -> V3 {
    add(s.p, add(mul(s.u, q.0), mul(s.w, q.1)))
}

/// The groove along one curved edge. `faces` are the groove face (where the groove opens) and the
/// end face of the plate (square to it); the edge is where they meet.
pub(super) fn groove_piece(
    name: &str,
    edge: &Shape,
    faces: (&Shape, &Shape),
    size: GrooveSize,
) -> Built<GroovePiece> {
    let g = edge.edge_geometry()?;
    let length = edge.length()?;
    if length < 1e-9 {
        return fail(format!("{name}: an edge has no length"));
    }
    let reach = faces
        .1
        .bounding_box()?
        .map(|b| len(sub(b.max, b.min)))
        .unwrap_or(0.0)
        + 1.0;
    let thick_ok = |s: &GrooveStation| -> Built {
        if size.land >= s.thick - 1e-6 {
            return fail(format!(
                "{name}: the root face ({}) must be less than the plate thickness ({:.3})",
                size.land, s.thick
            ));
        }
        Ok(())
    };

    // an arc whose faces are round about its axis: turn the section, exactly
    if g.kind == EdgeKind::Circle && g.radius > 1e-9 {
        let st = [
            groove_station(name, edge, faces, 0.0, reach)?,
            groove_station(name, edge, faces, 0.5, reach)?,
            groove_station(name, edge, faces, 1.0, reach)?,
        ];
        let axis = unit(g.axis).unwrap_or([0.0, 0.0, 1.0]);
        let radial = sub(st[0].p, g.centre);
        let dir = if dot(cross(axis, radial), st[0].t) >= 0.0 {
            axis
        } else {
            mul(axis, -1.0)
        };
        let sweep = length / g.radius;
        let round = [(1usize, 0.5), (2usize, 1.0)].iter().all(|&(k, f)| {
            let a = sweep * f;
            dot(turn(st[0].u, dir, a), st[k].u) > 1.0 - 1e-6
                && dot(turn(st[0].w, dir, a), st[k].w) > 1.0 - 1e-6
                && (st[k].thick - st[0].thick).abs() <= 1e-6 * st[0].thick.max(1.0)
        });
        if round {
            let s0 = &st[0];
            thick_ok(s0)?;
            // the section's distance from the axis, signed along the radial direction at the start
            let out = unit(sub(radial, mul(dir, dot(radial, dir))))
                .ok_or_else(|| FeatureError(format!("{name}: the arc has no radius")))?;
            let rho = |q: (f64, f64)| dot(sub(at3(s0, q), g.centre), out);
            // the distance search ends within the kernel's tolerance past the face; a corner of
            // the end face turned into the section gives the thickness exactly
            let mut thick = s0.thick;
            for v in faces.1.vertices()? {
                let q = sub(v.centre()?, g.centre);
                let z = dot(q, dir);
                let r = len(sub(q, mul(dir, z)));
                let c = dot(
                    sub(add(g.centre, add(mul(out, r), mul(dir, z))), s0.p),
                    s0.w,
                );
                if (c - s0.thick).abs() < 1e-5 * s0.thick.max(1.0) {
                    thick = c;
                }
            }
            let tool = tool_section(size, thick);
            if tool.iter().any(|&q| rho(q) <= 1e-6 * g.radius) {
                return fail(format!(
                    "{name}: the groove would reach across the axis of the round edge; make the root gap or the bevel smaller"
                ));
            }
            let pts: Vec<V3> = tool.iter().map(|&q| at3(s0, q)).collect();
            let face = sf_kernel::polygon_face(&pts)?;
            let solid = sf_kernel::revolve(&face, g.centre, dir, sweep.to_degrees())?;
            let (a, c) = area_centroid(&plate_section(size, thick));
            let nominal = a * rho(c) * sweep;
            // the tool, by Pappus too, so a wrong solid is caught here
            let (ta, tc) = area_centroid(&tool);
            check_as(name, "groove", HINT, &solid, ta * rho(tc) * sweep, 1e-6)?;
            return Ok(GroovePiece {
                tool: solid,
                length,
                nominal,
                thickness: thick,
                turned: true,
            });
        }
    }

    // any other curve: loft through the sections along it
    let closed = len(sub(g.first, g.last)) < 1e-7 * length.max(1.0);
    // a section at least every 2 mm along the edge (between 24 and 120 of them)
    let n = station_count(length, 2.0);
    let count = if closed { n } else { n + 1 };
    let mut st = Vec::with_capacity(count);
    let mut thickest = 0.0_f64;
    for k in 0..count {
        let s = groove_station(name, edge, faces, k as f64 / n as f64, reach)?;
        thick_ok(&s)?;
        thickest = thickest.max(s.thick);
        st.push(s);
    }
    let wires: Vec<Shape> = st
        .iter()
        .map(|s| {
            let pts: Vec<V3> = tool_section(size, s.thick)
                .iter()
                .map(|&q| at3(s, q))
                .collect();
            sf_kernel::polyline_wire(&pts, true)
        })
        .collect::<Result<_, _>>()?;
    let refs: Vec<&Shape> = wires.iter().collect();
    let solid = loft_with(
        &refs,
        LoftOptions {
            solid: true,
            closed,
            ..LoftOptions::default()
        },
    )
    .map_err(|e| {
        FeatureError(format!(
            "{name}: the groove along a curved edge could not be made ({e})"
        ))
    })?;
    // area times the speed of the centroid across the section, by Simpson's rule over four times
    // as many places, the speed from a central difference along the edge
    let fine = 4 * n;
    let step = 1.0 / fine as f64;
    let eps = 0.25 * step;
    let sample = |f: f64| -> Built<(f64, V3, f64, V3, V3)> {
        let s = groove_station(name, edge, faces, f, reach)?;
        let (ta, tc) = area_centroid(&tool_section(size, s.thick));
        let (pa, pc) = area_centroid(&plate_section(size, s.thick));
        Ok((ta, at3(&s, tc), pa, at3(&s, pc), s.t))
    };
    let wrap = |f: f64| {
        if closed {
            f.rem_euclid(1.0)
        } else {
            f.clamp(0.0, 1.0)
        }
    };
    let (mut tool_v, mut plate_v) = (0.0, 0.0);
    for k in 0..=fine {
        let f = k as f64 * step;
        let weight = if k == 0 || k == fine {
            1.0
        } else if k % 2 == 1 {
            4.0
        } else {
            2.0
        };
        let (fa, fb) = (wrap(f - eps), wrap(f + eps));
        let (ta, _, pa, _, t) = sample(f)?;
        let (_, tc0, _, pc0, _) = sample(fa)?;
        let (_, tc1, _, pc1, _) = sample(fb)?;
        // the step in fractions between the two places, as a length along the edge
        let span = if closed { 2.0 * eps } else { fb - fa } * length;
        if span <= 0.0 {
            continue;
        }
        tool_v += weight * ta * dot(sub(tc1, tc0), t) / span;
        plate_v += weight * pa * dot(sub(pc1, pc0), t) / span;
    }
    let scale = step * length / 3.0;
    tool_v *= scale;
    plate_v *= scale;
    check_as(name, "groove", HINT, &solid, tool_v, 1e-2)?;
    Ok(GroovePiece {
        tool: solid,
        length,
        nominal: plate_v,
        thickness: thickest,
        turned: false,
    })
}
