//! Fillets that are not "these edges": a full round across a face between two opposite faces,
//! and a fillet between two chosen faces. Plain edge fillets stay in `modify`.

use sf_kernel::{BoolOp, Shape};

use super::Header;
use super::extrude::face_of;
use super::modify::{naming, numbers_in};
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn add(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}
fn unit(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    a.map(|c| c / n)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    match text(f, "kind", "edges").as_str() {
        "edges" => super::modify::fillet(head, f, ctx),
        "full_round" => full_round(head, f, ctx),
        "face" => between_faces(head, f, ctx),
        other => fail(format!(
            "{}: unknown fillet kind `{other}`; use edges, full_round or face",
            head.name
        )),
    }
}

struct Plane {
    origin: V3,
    /// Outward, out of the material.
    normal: V3,
}

fn planar(name: &str, what: &str, face: &Shape) -> Built<Plane> {
    let Some(p) = face.face_plane().map_err(naming)? else {
        return fail(format!("{name}: the {what} must be a flat face"));
    };
    let normal = unit(sf_kernel::face_outward_normal(face).map_err(naming)?);
    Ok(Plane {
        origin: p.origin,
        normal,
    })
}

/// The face between two opposite faces is rounded away: a half round whose radius is half
/// the gap. Done by taking the two corner pieces a half round leaves out of the strip (or
/// putting them in, when the faces face each other and the round is a groove).
fn full_round(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let side1 = face_of(head, f, ctx, "side1_ref", "first side face")?;
    let middle = face_of(head, f, ctx, "middle_ref", "middle face")?;
    let side2 = face_of(head, f, ctx, "side2_ref", "second side face")?;
    let (s1, s2, m) = (
        planar(name, "first side face", &side1)?,
        planar(name, "second side face", &side2)?,
        planar(name, "middle face", &middle)?,
    );
    if (dot(s1.normal, s2.normal) + 1.0).abs() > 1e-6 {
        return fail(format!(
            "{name}: the two side faces must be parallel planes that look in opposite directions"
        ));
    }
    let gap_vec = dot(add(s2.origin, s1.origin, -1.0), s1.normal);
    let w = gap_vec.abs();
    if w < 1e-6 {
        return fail(format!("{name}: the two side faces lie in the same plane"));
    }
    // from the first side face towards the second
    let x = s1.normal.map(|c| c * gap_vec.signum());
    let convex = dot(s2.normal, x) > 0.0;
    let y = m.normal;
    if dot(y, x).abs() > 1e-6 {
        return fail(format!(
            "{name}: the middle face must stand square across the two side faces"
        ));
    }
    let e = unit(cross(x, y));
    // how far the middle face reaches along the edges
    let Some(b) = middle.bounding_box().map_err(naming)? else {
        return fail(format!("{name}: the middle face has no size"));
    };
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for px in [b.min[0], b.max[0]] {
        for py in [b.min[1], b.max[1]] {
            for pz in [b.min[2], b.max[2]] {
                let t = dot([px, py, pz], e);
                lo = lo.min(t);
                hi = hi.max(t);
            }
        }
    }
    let length = hi - lo;
    // the corner of the strip on the first side face, at the height of the middle face
    let p0 = add(s1.origin, y, dot(add(m.origin, s1.origin, -1.0), y));
    let p0 = add(p0, e, lo - dot(p0, e));
    let (down, up) = if convex {
        (-w / 2.0, 0.0)
    } else {
        (0.0, w / 2.0)
    };
    let corner = |a: f64, h: f64| add(add(p0, x, a), y, h);
    let strip = sf_kernel::polygon_face(&[
        corner(0.0, down),
        corner(w, down),
        corner(w, up),
        corner(0.0, up),
    ])
    .map_err(naming)?;
    let strip = sf_kernel::extrude(&strip, e, length).map_err(naming)?;
    let centre = if convex {
        corner(w / 2.0, -w / 2.0)
    } else {
        corner(w / 2.0, w / 2.0)
    };
    let rod = sf_kernel::cylinder(w / 2.0, length, centre, e).map_err(naming)?;
    let corners = sf_kernel::boolean(&strip, &rod, BoolOp::Cut).map_err(naming)?;
    let owner = ctx.require_body(name, Some(&middle))?;
    let op = if convex { BoolOp::Cut } else { BoolOp::Join };
    let made = sf_kernel::combine(&ctx.bodies[owner].shape, &corners, op)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = made;
    Ok(())
}

/// The edges two faces share are rounded. Two faces that do not meet but have faces between them
/// that touch both (a chamfer, a narrow step) are rounded across: see [`apart`].
fn between_faces(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let radius = ctx.evaluate(
        &crate::fields::text(f, "radius", "2"),
        &format!("{name} radius"),
    )?;
    let a = face_of(head, f, ctx, "face1_ref", "first face")?;
    let b = face_of(head, f, ctx, "face2_ref", "second face")?;
    let owner = ctx.require_body(name, Some(&a))?;
    // an edge shared by two faces is met with opposite orientations, so the two cannot be told
    // apart by identity: compare where they are (centre and box)
    let key = |e: &Shape| -> Option<[f64; 9]> {
        let c = e.centre().ok()?;
        let b = e.bounding_box().ok()??;
        Some([
            c[0], c[1], c[2], b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2],
        ])
    };
    let same = |x: &[f64; 9], y: &[f64; 9]| x.iter().zip(y).all(|(p, q)| (p - q).abs() < 1e-6);
    let theirs: Vec<[f64; 9]> = b.edges().map_err(naming)?.iter().filter_map(key).collect();
    let pool = ctx.bodies[owner].shape.edges().map_err(naming)?;
    let shared: Vec<Shape> = a
        .edges()
        .map_err(naming)?
        .iter()
        .filter_map(|e| key(e).map(|k| (e, k)))
        .filter(|(_, k)| theirs.iter().any(|t| same(k, t)))
        .filter_map(|(e, _)| {
            let k = key(e)?;
            pool.iter()
                .find(|p| key(p).is_some_and(|q| same(&k, &q)))
                .cloned()
        })
        .collect();
    if shared.is_empty() {
        return apart(name, ctx, owner, &a, &b, radius);
    }
    let numbers = numbers_in(ctx, name, owner, &shared, false)?;
    if numbers.is_empty() {
        return fail(format!("{name}: no edges selected"));
    }
    let made = sf_kernel::fillet(&ctx.bodies[owner].shape, &numbers, radius)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = made;
    Ok(())
}

/// Two faces that do not touch, with one or more faces between them that each touch both (a
/// chamfer or a narrow step between a top and a side): the faces between are taken away, the two
/// faces grown until they meet (as Delete Face does), and the edge where they meet is rounded. The
/// round then rolls between the two faces whatever was between them. Faces with nothing between
/// them that touches both are refused.
fn apart(
    name: &str,
    ctx: &mut BuildContext,
    owner: usize,
    a: &Shape,
    b: &Shape,
    radius: f64,
) -> Built {
    let body = ctx.bodies[owner].shape.clone();
    let faces = body.faces().map_err(naming)?;
    let index = |f: &Shape| faces.iter().position(|g| g.same_as(f));
    let (Some(ia), Some(ib)) = (index(a), index(b)) else {
        return fail(format!("{name}: both faces must belong to the same body"));
    };
    let table = body.edge_faces().map_err(naming)?;
    let touching = |i: usize| -> Vec<usize> {
        let mut out = Vec::new();
        for pair in &table {
            if pair.contains(&i) {
                for &g in pair {
                    if g != i && !out.contains(&g) {
                        out.push(g);
                    }
                }
            }
        }
        out
    };
    let near_b = touching(ib);
    let between: Vec<usize> = touching(ia)
        .into_iter()
        .filter(|g| near_b.contains(g))
        .collect();
    if between.is_empty() {
        return fail(format!(
            "{name}: the two faces do not meet along an edge, and no face between them touches both; a round between faces that far apart is not supported - pick two faces that touch or that have one face (a chamfer, a land) between them"
        ));
    }
    // the two faces, grown: the faces of `healed` that hold a point of each and are of its kind
    let grown = |healed: &Shape, f: &Shape| -> Built<Option<Shape>> {
        let Some(p) = f.interior_point().map_err(naming)? else {
            return Ok(None);
        };
        let kind = f.surface_type().map_err(naming)?;
        for g in healed.faces().map_err(naming)? {
            if g.surface_type().map_err(naming)? == kind && g.distance_to(p).map_err(naming)? < 1e-6
            {
                return Ok(Some(g));
            }
        }
        Ok(None)
    };
    // the edges the two grown faces share in `healed`, by number
    let meeting = |healed: &Shape| -> Built<Vec<usize>> {
        let (Some(ga), Some(gb)) = (grown(healed, a)?, grown(healed, b)?) else {
            return Ok(Vec::new());
        };
        // a shared edge is met with opposite orientations in the two faces: compare places
        let key = |e: &Shape| -> Option<[f64; 9]> {
            let c = e.centre().ok()?;
            let b = e.bounding_box().ok()??;
            Some([
                c[0], c[1], c[2], b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2],
            ])
        };
        let same = |x: &[f64; 9], y: &[f64; 9]| x.iter().zip(y).all(|(p, q)| (p - q).abs() < 1e-6);
        let keys = |f: &Shape| -> Built<Vec<[f64; 9]>> {
            Ok(f.edges().map_err(naming)?.iter().filter_map(key).collect())
        };
        let (ka, kb) = (keys(&ga)?, keys(&gb)?);
        Ok(healed
            .edges()
            .map_err(naming)?
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                key(e).is_some_and(|k| {
                    ka.iter().any(|x| same(x, &k)) && kb.iter().any(|x| same(x, &k))
                })
            })
            .map(|(i, _)| i)
            .collect())
    };
    // a face that touches both (the front of a box touches its top and its side too): the one
    // whose removal lets the two meet
    let mut why = String::new();
    let mut found = None;
    for g in between {
        match sf_kernel::surface::delete_faces(&body, &[g]) {
            Ok(healed) => {
                let numbers = meeting(&healed)?;
                if !numbers.is_empty() {
                    found = Some((healed, numbers));
                    break;
                }
            }
            Err(e) => why = e.0,
        }
    }
    let Some((healed, numbers)) = found else {
        return fail(format!(
            "{name}: the two faces do not meet along an edge, and no single face between them can be taken away to let them meet{}; pick two faces that touch or that have one face (a chamfer, a land) between them",
            if why.is_empty() {
                String::new()
            } else {
                format!(" ({why})")
            }
        ));
    };
    let made = sf_kernel::fillet(&healed, &numbers, radius)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = made;
    Ok(())
}
