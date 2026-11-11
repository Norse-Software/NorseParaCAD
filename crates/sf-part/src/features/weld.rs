//! Welds. A fillet weld is a bead of triangular section laid along the joint edges between two
//! flat faces: the legs of the triangle lie on the two faces, each `leg` long. It is made as a
//! body of its own (or joined to the part), continuous or in pieces of a given length at a given
//! pitch (intermittent). A weld preparation (V or bevel groove) cuts the joining edge of a plate
//! back: the root face stays, the bevel is cut at its angle and the end is set back by half the
//! root gap; the cut-away wedge can be kept as the weld bead that fills the groove.
//!
//! The nominal volume of a fillet bead is `leg^2 / 2 * sin(angle between the legs) * length`
//! (a^2/2 * L for faces at right angles). The symbol data (side, all round, field weld, tail) is
//! kept on the feature for the drawing. A fillet weld along an edge that is not straight (a tube or
//! boss on a plate, pipe to pipe) is made in `weld_curved`; there the faces may be curved too. So
//! is a groove along a curved edge (the rim of a hole, a pipe end, a rounded corner).

use serde_json::{Value, json};
use sf_kernel::{BoolOp, EdgeKind, Shape, SurfaceType};

use super::Header;
use super::extrude::face_of;
use super::modify::{find, refs_of};
use super::v3::{V3, add, cross, dot, keep_side, len, mul, sub, unit, volume};
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};

/// Steel, in kilograms per cubic millimetre.
const STEEL: f64 = 7.85e-6;

/// The most a mitre may reach past the corner, in leg lengths.
const MITRE_REACH: f64 = 20.0;

/// The nominal volume of a fillet bead of this leg, angle between the legs (degrees) and length.
pub fn fillet_volume(leg: f64, angle_deg: f64, length: f64) -> f64 {
    0.5 * leg * leg * angle_deg.to_radians().sin() * length
}

/// The throat of a fillet weld: the height of the triangle over its face-to-face side.
pub fn fillet_throat(leg: f64, angle_deg: f64) -> f64 {
    leg * (angle_deg.to_radians() / 2.0).sin()
}

/// The volume a V or bevel groove takes out of a plate of thickness `thickness` per unit length:
/// the root gap setback `gap / 2` over the whole thickness plus the bevel triangle over the depth
/// `thickness - root_face`.
pub fn groove_area(thickness: f64, root_face: f64, bevel_deg: f64, gap: f64) -> f64 {
    let d = thickness - root_face;
    gap / 2.0 * thickness + 0.5 * d * d * bevel_deg.to_radians().tan()
}

fn straight(name: &str, e: &Shape) -> Built<(V3, V3)> {
    let g = e.edge_geometry()?;
    if g.kind != EdgeKind::Line {
        return fail(format!(
            "{name}: only straight edges can be welded or prepared for now - pick the straight edges of the joint"
        ));
    }
    Ok((g.first, g.last))
}

/// The outward unit normal of a flat face and a point on it.
fn flat(name: &str, face: &Shape, what: &str) -> Built<(V3, V3)> {
    if face.surface_type()? != SurfaceType::Plane {
        return fail(format!("{name}: the {what} must be a flat face"));
    }
    let n = unit(sf_kernel::face_outward_normal(face)?)
        .ok_or_else(|| FeatureError(format!("{name}: the {what} has no direction")))?;
    let o = face
        .face_plane()?
        .map(|p| p.origin)
        .ok_or_else(|| FeatureError(format!("{name}: the {what} must be a flat face")))?;
    Ok((n, o))
}

fn on_plane(p: V3, n: V3, o: V3, size: f64) -> bool {
    dot(sub(p, o), n).abs() <= 1e-4 * size.max(1.0)
}

fn symbol_side(name: &str, f: &Fields) -> Built<String> {
    let side = text(f, "symbol_side", "arrow");
    if !["arrow", "other", "both"].contains(&side.as_str()) {
        return fail(format!(
            "{name}: unknown symbol side `{side}`; use arrow, other or both"
        ));
    }
    Ok(side)
}

fn operation(name: &str, f: &Fields) -> Built<Operation> {
    match text(f, "operation", "new").as_str() {
        "new" => Ok(Operation::NewBody),
        "join" => Ok(Operation::Join),
        other => fail(format!(
            "{name}: unknown operation `{other}`; use new or join"
        )),
    }
}

struct Run {
    first: V3,
    last: V3,
    t: V3,
    u1: V3,
    u2: V3,
    length: f64,
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    match text(f, "kind", "fillet").as_str() {
        "fillet" => fillet(head, f, ctx),
        "groove" => groove(head, f, ctx),
        other => fail(format!(
            "{}: unknown weld kind `{other}`; use fillet or groove",
            head.name
        )),
    }
}

fn pick_edges(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built<Vec<Shape>> {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let mut refs = refs_of(f);
    let (edges, lost) = find(ctx, head.id, name, &mut refs, &body, "edge")?;
    if edges.is_empty() {
        return fail(format!(
            "{name}: {}",
            if lost > 0 {
                "its edges no longer exist - pick them again"
            } else {
                "pick the joint edges to work on"
            }
        ));
    }
    Ok(edges)
}

fn fillet(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let leg = ctx.evaluate(&text(f, "leg", "3"), &format!("{name} leg"))?;
    if leg <= 0.0 {
        return fail(format!("{name}: the leg size must be positive"));
    }
    let seg_len = ctx.evaluate(&text(f, "length", "0"), &format!("{name} length"))?;
    let pitch = ctx.evaluate(&text(f, "pitch", "0"), &format!("{name} pitch"))?;
    if seg_len < 0.0 || pitch < 0.0 {
        return fail(format!(
            "{name}: the length and the pitch cannot be negative"
        ));
    }
    if pitch > 0.0 && seg_len <= 0.0 {
        return fail(format!(
            "{name}: an intermittent weld needs the length of each piece (`length`) as well as the pitch"
        ));
    }
    if pitch > 0.0 && pitch < seg_len {
        return fail(format!(
            "{name}: the pitch ({pitch}) is the distance from the start of one piece to the start of the next, so it cannot be less than the length of a piece ({seg_len})"
        ));
    }
    let side = symbol_side(name, f)?;
    let op = operation(name, f)?;
    let edges = pick_edges(head, f, ctx)?;
    let face1 = face_of(head, f, ctx, "face1_ref", "first face of the joint")?;
    let face2 = face_of(head, f, ctx, "face2_ref", "second face of the joint")?;
    // the faces on the first side: the first, and the others of a chain that runs round a plate
    let mut first_side = vec![face1];
    if let Some(list) = f.get("more_faces_refs").and_then(Value::as_array)
        && !list.is_empty()
    {
        let body = ctx.require_shape(name)?;
        let mut set = sf_naming::RefSet::from_json(list);
        let (found, lost) = set.resolve_all(&body)?;
        if !lost.is_empty() {
            ctx.log.push(format!(
                "{name}: {} of the further faces could not be found",
                lost.len()
            ));
        }
        first_side.extend(found);
    }
    // straight edges are welded between flat faces as before; any other edge goes to the
    // curved-edge welds, which take the faces as they are (flat or curved)
    let mut line_edges = Vec::new();
    let mut curve_edges = Vec::new();
    for e in edges {
        if e.edge_geometry()?.kind == EdgeKind::Line {
            line_edges.push(e);
        } else {
            curve_edges.push(e);
        }
    }
    let mut pool: Vec<Shape> = first_side.clone();
    pool.push(face2.clone());
    let mut planes1 = Vec::new();
    let mut n2 = [0.0; 3];
    let mut o2 = [0.0; 3];
    if !line_edges.is_empty() {
        for face in &first_side {
            planes1.push(flat(name, face, "first face")?);
        }
        (n2, o2) = flat(name, &face2, "second face")?;
    }

    struct Placed {
        run: Run,
        angle: f64,
    }
    let mut placed: Vec<Placed> = Vec::new();
    for e in &line_edges {
        let (a, b) = straight(name, e)?;
        let size = len(sub(b, a));
        if !(on_plane(a, n2, o2, size) && on_plane(b, n2, o2, size)) {
            return fail(format!(
                "{name}: an edge does not lie on the second face - pick edges where the two faces meet or touch"
            ));
        }
        let Some(&(n1, _)) = planes1
            .iter()
            .find(|(n1, o1)| on_plane(a, *n1, *o1, size) && on_plane(b, *n1, *o1, size))
        else {
            return fail(format!(
                "{name}: an edge does not lie on the first face - pick edges where the two faces meet or touch, and add the faces of the other edges as further faces"
            ));
        };
        if cross(n1, n2).iter().all(|c| c.abs() < 1e-6) {
            return fail(format!(
                "{name}: the two faces are parallel, so there is no corner to lay a fillet weld in"
            ));
        }
        let t = unit(sub(b, a))
            .ok_or_else(|| FeatureError(format!("{name}: an edge has no length")))?;
        // along each face, away from the joint, on the side the other face faces
        let toward = |n: V3, other: V3| {
            let c = cross(n, t);
            if dot(c, other) >= 0.0 {
                c
            } else {
                mul(c, -1.0)
            }
        };
        let (u1, u2) = (unit(toward(n1, n2)), unit(toward(n2, n1)));
        let (Some(u1), Some(u2)) = (u1, u2) else {
            return fail(format!(
                "{name}: the edge lies along the line where the faces meet at no angle"
            ));
        };
        let angle = dot(u1, u2).clamp(-1.0, 1.0).acos().to_degrees();
        if !(1.0..=179.0).contains(&angle) {
            return fail(format!(
                "{name}: the faces meet at {angle:.1} degrees, too sharp for a fillet weld"
            ));
        }
        placed.push(Placed {
            run: Run {
                first: a,
                last: b,
                t,
                u1,
                u2,
                length: size,
            },
            angle,
        });
    }
    let angles: Vec<f64> = placed.iter().map(|p| p.angle).collect();
    let runs: Vec<Run> = placed.into_iter().map(|p| p.run).collect();
    let curved =
        super::weld_curved::beads(name, &curve_edges, &pool, leg, seg_len, pitch, &mut ctx.log)?;
    let angle = angles
        .first()
        .copied()
        .or_else(|| curved.first().map(|c| c.angle))
        .unwrap_or(90.0);
    let section = |r: &Run, at: V3| -> Built<Shape> {
        Ok(sf_kernel::polygon_face(&[
            at,
            add(at, mul(r.u1, leg)),
            add(at, mul(r.u2, leg)),
        ])?)
    };

    // which end of which run meets which: a corner of two runs is mitred in a continuous weld
    let intermittent = pitch > 0.0
        || (seg_len > 0.0 && runs.iter().any(|r| seg_len < r.length))
        || (seg_len > 0.0
            && curve_edges
                .iter()
                .any(|e| e.length().is_ok_and(|l| seg_len < l)));
    let mut ext = vec![[0.0_f64; 2]; runs.len()];
    let mut cuts: Vec<Vec<(V3, V3)>> = vec![Vec::new(); runs.len()];
    if !intermittent {
        let tol = 1e-5 * runs.iter().map(|r| r.length).fold(1.0, f64::max);
        let mut seen: Vec<(V3, Vec<(usize, usize)>)> = Vec::new();
        for (i, r) in runs.iter().enumerate() {
            for (k, p) in [r.first, r.last].into_iter().enumerate() {
                match seen.iter_mut().find(|(q, _)| len(sub(*q, p)) < tol) {
                    Some(entry) => entry.1.push((i, k)),
                    None => seen.push((p, vec![(i, k)])),
                }
            }
        }
        for (p, ends) in seen {
            match ends.as_slice() {
                [(i, ki), (j, kj)] if i != j => {
                    let away = |r: &Run, k: usize| if k == 0 { r.t } else { mul(r.t, -1.0) };
                    let (di, dj) = (away(&runs[*i], *ki), away(&runs[*j], *kj));
                    let c = dot(di, dj).clamp(-1.0, 1.0);
                    let phi = c.acos();
                    if phi > std::f64::consts::PI - 1e-3 {
                        continue; // in line: nothing to mitre
                    }
                    if phi < 5.0_f64.to_radians() {
                        ctx.log.push(format!(
                            "{name}: two welds meet at a very sharp corner and are left square"
                        ));
                        continue;
                    }
                    let reach = (leg * (1.0 + 1.0 / (phi / 2.0).tan())).min(MITRE_REACH * leg);
                    let n = sub(di, dj);
                    ext[*i][*ki] = reach;
                    ext[*j][*kj] = reach;
                    cuts[*i].push((p, n));
                    cuts[*j].push((p, mul(n, -1.0)));
                }
                [_, _, _, ..] => ctx.log.push(format!(
                    "{name}: three or more weld edges meet at one corner - their ends are left square"
                )),
                _ => {}
            }
        }
    }

    let mut beads: Vec<Shape> = Vec::new();
    let mut total = 0.0;
    let mut nominal = 0.0;
    let mut pieces = 0usize;
    let reach = 4.0 * (leg + runs.iter().map(|r| r.length).fold(0.0, f64::max));
    for (i, r) in runs.iter().enumerate() {
        let spans: Vec<(f64, f64)> = if pitch > 0.0 {
            let n = ((r.length - seg_len) / pitch + 1e-9).floor() as i64 + 1;
            if n < 1 {
                return fail(format!(
                    "{name}: an edge of length {:.3} is shorter than one piece of the weld ({seg_len})",
                    r.length
                ));
            }
            (0..n)
                .map(|k| (k as f64 * pitch, k as f64 * pitch + seg_len))
                .collect()
        } else if seg_len > 0.0 && seg_len < r.length {
            vec![(0.0, seg_len)]
        } else {
            vec![(-ext[i][0], r.length + ext[i][1])]
        };
        for (s0, s1) in spans {
            let at = add(r.first, mul(r.t, s0));
            let mut bead = sf_kernel::extrude(&section(r, at)?, r.t, s1 - s0)?;
            if pitch == 0.0 {
                for (p, n) in &cuts[i] {
                    bead = keep_side(&bead, *p, *n, reach)?;
                }
            }
            let v = volume(&bead);
            if v < 1e-12 {
                return fail(format!("{name}: a piece of the weld came out empty"));
            }
            let piece = if pitch == 0.0 { r.length } else { s1 - s0 };
            total += piece;
            nominal += fillet_volume(leg, angles[i], piece);
            pieces += 1;
            beads.push(bead);
        }
    }
    for c in curved {
        total += c.length;
        nominal += c.nominal;
        pieces += 1;
        beads.push(c.bead);
    }
    let refs: Vec<&Shape> = beads.iter().collect();
    let tool = sf_kernel::fuse_all(&refs)
        .ok_or_else(|| FeatureError(format!("{name}: the weld made nothing")))?;
    let measured = volume(&tool);
    ctx.reports.push((
        head.id,
        json!({
            "kind": "fillet",
            "leg": leg,
            "throat": fillet_throat(leg, angle),
            "angle": angle,
            "edges": runs.len() + curve_edges.len(),
            "curved_edges": curve_edges.len(),
            "pieces": pieces,
            "length": total,
            "nominal_volume": nominal,
            "volume": measured,
            "mass": measured * STEEL,
            "symbol": {
                "type": "fillet",
                "side": side,
                "size": leg,
                "length": if intermittent { json!(seg_len) } else { Value::Null },
                "pitch": if pitch > 0.0 { json!(pitch) } else { Value::Null },
                "all_around": flag(f, "all_around", false),
                "field_weld": flag(f, "field_weld", false),
                "tail": text(f, "tail", ""),
            },
        }),
    ));
    ctx.apply(tool, op, head.id, "", head.name)
}

fn groove(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let bevel = ctx.evaluate(
        &text(f, "bevel_angle", "30"),
        &format!("{name} bevel angle"),
    )?;
    let land = ctx.evaluate(&text(f, "root_face", "1.5"), &format!("{name} root face"))?;
    let gap = ctx.evaluate(&text(f, "root_gap", "2"), &format!("{name} root gap"))?;
    if !(0.0..=80.0).contains(&bevel) || bevel <= 0.0 {
        return fail(format!(
            "{name}: the bevel angle must be between 0 and 80 degrees (30 makes a 60 degree V with two plates)"
        ));
    }
    if land < 0.0 || gap < 0.0 {
        return fail(format!(
            "{name}: the root face and the root gap cannot be negative"
        ));
    }
    let side = symbol_side(name, f)?;
    let keep_bead = flag(f, "bead", false);
    let edges = pick_edges(head, f, ctx)?;
    let face = face_of(
        head,
        f,
        ctx,
        "face_ref",
        "groove face (the face the groove opens in)",
    )?;
    // a flat groove face is needed for straight edges only; a curved edge takes the faces as they are
    let plane = flat(name, &face, "groove face");

    // one cut tool for each body, made on the bodies as they are now
    let mut tools: Vec<(usize, Vec<Shape>)> = Vec::new();
    let mut thickness_seen = 0.0_f64;
    let mut nominal = 0.0;
    let mut length = 0.0;
    let mut curved_edges = 0usize;
    let m = 1.0;
    for e in &edges {
        let owner = ctx
            .owner_of(e)
            .ok_or_else(|| FeatureError(format!("{name}: an edge does not belong to a body")))?;
        let shape = ctx.bodies[owner].shape.clone();
        let at = shape
            .edges()?
            .iter()
            .position(|c| c.same_as(e))
            .ok_or_else(|| FeatureError(format!("{name}: an edge was not found on its body")))?;
        let faces = shape.faces()?;
        let around = shape.edge_faces()?;
        let mine: Vec<usize> = around.get(at).cloned().unwrap_or_default();
        let on_face = mine.iter().any(|&k| faces[k].same_as(&face));
        let end = mine.iter().find(|&&k| !faces[k].same_as(&face));
        let (true, Some(&end)) = (on_face, end) else {
            return fail(format!(
                "{name}: an edge is not on the groove face - pick the edge where the groove face meets the end face of the plate"
            ));
        };
        let end_face = &faces[end];
        if e.edge_geometry()?.kind != EdgeKind::Line {
            let piece = super::weld_curved::groove_piece(
                name,
                e,
                (&face, end_face),
                super::weld_curved::GrooveSize {
                    bevel,
                    land,
                    gap,
                    margin: m,
                },
            )?;
            thickness_seen = thickness_seen.max(piece.thickness);
            nominal += piece.nominal;
            length += piece.length;
            curved_edges += 1;
            if !piece.turned {
                ctx.log.push(format!(
                    "{name}: the groove along a curved edge is lofted through sections"
                ));
            }
            match tools.iter_mut().find(|(o, _)| *o == owner) {
                Some((_, list)) => list.push(piece.tool),
                None => tools.push((owner, vec![piece.tool])),
            }
            continue;
        }
        let (a, b) = straight(name, e)?;
        let (nf, of) = match &plane {
            Ok(p) => *p,
            Err(e) => return Err(FeatureError(e.0.clone())),
        };
        let (ne, oe) = flat(name, end_face, "end face of the plate")?;
        if dot(nf, ne).abs() > 1e-3 {
            return fail(format!(
                "{name}: the groove face and the end face of the plate must be square to each other"
            ));
        }
        let size = len(sub(b, a));
        if !(on_plane(a, nf, of, size) && on_plane(b, nf, of, size) && on_plane(a, ne, oe, size)) {
            return fail(format!("{name}: an edge does not lie on both faces"));
        }
        let t = unit(sub(b, a))
            .ok_or_else(|| FeatureError(format!("{name}: an edge has no length")))?;
        let into = |n: V3, away: V3| {
            let c = cross(n, t);
            if dot(c, away) <= 0.0 { c } else { mul(c, -1.0) }
        };
        // u: along the groove face, away from the end; w: along the end face, into the plate
        let u = unit(into(nf, ne)).ok_or_else(|| FeatureError(format!("{name}: bad frame")))?;
        let w = unit(into(ne, nf)).ok_or_else(|| FeatureError(format!("{name}: bad frame")))?;
        let mut thick = 0.0_f64;
        for v in end_face.vertices()? {
            thick = thick.max(dot(sub(v.centre()?, a), w));
        }
        thickness_seen = thickness_seen.max(thick);
        nominal += groove_area(thick, land, bevel, gap) * size;
        length += size;
        if land >= thick - 1e-6 {
            return fail(format!(
                "{name}: the root face ({land}) must be less than the plate thickness ({thick:.3})"
            ));
        }
        let d = thick - land;
        let tn = bevel.to_radians().tan();
        let h = gap / 2.0;
        let p = |pu: f64, pw: f64| add(a, add(mul(u, pu), mul(w, pw)));
        let mut pts = vec![p(-m, -m), p(h + (d + m) * tn, -m), p(h, d)];
        if h > 1e-9 {
            pts.push(p(h, thick + m));
            pts.push(p(-m, thick + m));
        } else {
            pts.push(p(-m, d));
        }
        let start = sub(pts[0], mul(t, m));
        let shift = sub(start, pts[0]);
        let pts: Vec<V3> = pts.into_iter().map(|q| add(q, shift)).collect();
        let prism = sf_kernel::extrude(&sf_kernel::polygon_face(&pts)?, t, size + 2.0 * m)?;
        match tools.iter_mut().find(|(o, _)| *o == owner) {
            Some((_, list)) => list.push(prism),
            None => tools.push((owner, vec![prism])),
        }
    }

    let plates = tools.len();
    let mut removed = 0.0;
    let mut filler: Vec<Shape> = Vec::new();
    for (owner, list) in tools {
        let refs: Vec<&Shape> = list.iter().collect();
        let tool = sf_kernel::fuse_all(&refs)
            .ok_or_else(|| FeatureError(format!("{name}: the groove made nothing")))?;
        let before = ctx.bodies[owner].shape.clone();
        if keep_bead {
            let wedge = sf_kernel::combine(&before, &tool, BoolOp::Intersect)?;
            if volume(&wedge) > 1e-9 {
                filler.push(wedge);
            }
        }
        let after = sf_kernel::combine(&before, &tool, BoolOp::Cut)?;
        if after.is_null() || volume(&after) < 1e-9 {
            return fail(format!("{name}: nothing is left of the plate"));
        }
        removed += volume(&before) - volume(&after);
        ctx.bodies[owner].shape = after;
    }
    ctx.reports.push((
        head.id,
        json!({
            "kind": "groove",
            "bevel_angle": bevel,
            "root_face": land,
            "root_gap": gap,
            "edges": edges.len(),
            "curved_edges": curved_edges,
            "length": length,
            "thickness": thickness_seen,
            "nominal_volume": nominal,
            "volume": removed,
            "mass": removed * STEEL,
            "symbol": {
                "type": if plates > 1 { "v_groove" } else { "bevel" },
                "side": side,
                "bevel_angle": bevel,
                "root_opening": gap,
                "root_face": land,
                "all_around": flag(f, "all_around", false),
                "field_weld": flag(f, "field_weld", false),
                "tail": text(f, "tail", ""),
            },
        }),
    ));
    if !filler.is_empty() {
        let refs: Vec<&Shape> = filler.iter().collect();
        if let Some(bead) = sf_kernel::fuse_all(&refs) {
            ctx.apply(bead, Operation::NewBody, head.id, "", head.name)?;
        }
    }
    Ok(())
}
