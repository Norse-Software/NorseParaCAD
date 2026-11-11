use serde_json::Value;
use sf_sketch::{Plane, Sketch, SolveOptions};

use sf_profile::Projected;

use super::Header;
use crate::context::BuildContext;
use crate::error::Built;
use crate::fields::{Fields, flag};
use crate::planes::{plane_from_face, reversed_plane, upright_plane};

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let data = f
        .get("sketch")
        .cloned()
        .unwrap_or_else(|| Value::Object(Default::default()));
    let mut sketch =
        Sketch::from_json(&data).map_err(|e| crate::FeatureError(format!("{}: {e}", head.name)))?;

    let face_ref = f.get("face_ref").filter(|v| !v.is_null());
    if let (Some(r), Some(body)) = (face_ref, ctx.shape()) {
        // a sketch placed on a model face follows it: the plane is taken from the face
        // as it is now, found again by what it is like
        let mut reference = sf_naming::ShapeRef::from_json(r);
        let face = reference
            .rebind(&body)
            .map_err(|e| crate::FeatureError(format!("{}: {e}", head.name)))?;
        if face.is_some() && reference.resolved {
            ctx.ref_updates.push(crate::RefUpdate {
                feature: head.id,
                pointer: "/face_ref".to_owned(),
                value: reference.to_json(),
            });
        }
        if let Some(mut plane) = face.as_ref().and_then(plane_from_face) {
            if flag(f, "reverse_face", false) {
                plane = reversed_plane(&plane);
            }
            if flag(f, "upright_frame", false) {
                plane = upright_plane(&plane);
            }
            plane.name = sketch.plane.name.clone();
            sketch.plane = plane;
        }
    } else if let Some(base) = ctx.planes.get(&sketch.plane.name) {
        // a sketch named for a plane sits on that plane as it is now: the plane
        // may have moved since the sketch was drawn
        sketch.plane = Plane {
            origin: base.origin,
            normal: base.normal,
            xdir: base.xdir,
            name: base.name.clone(),
        };
    }
    for (n, source) in refresh_projections(&mut sketch, ctx.shape().as_ref()) {
        ctx.ref_updates.push(crate::RefUpdate {
            feature: head.id,
            pointer: format!("/sketch/projections/{n}/source"),
            value: source,
        });
    }
    sketch.solve(&SolveOptions {
        scope: ctx.scope.clone(),
        ..SolveOptions::default()
    });
    ctx.sketches.insert(head.id, sketch);
    Ok(())
}

/// Re-cast every projected entity on a sketch from the body it came from, and say
/// how many were. Projected geometry is a shadow, and a shadow has to move when the
/// thing casting it does. The entities are moved rather than deleted and remade, so a
/// dimension drawn to a projected edge survives. When the source cannot be found, or
/// now casts a different number of pieces, the record is marked stale and the old
/// geometry is left alone: showing something out of date and saying so beats silently
/// throwing away work built on top of it.
pub(crate) fn refresh_projections(
    sketch: &mut Sketch,
    shape: Option<&sf_kernel::Shape>,
) -> Vec<(usize, Value)> {
    let mut refreshed = Vec::new();
    for n in 0..sketch.projections.len() {
        if sketch.projections[n].source.is_empty() || sketch.projections[n].entities.is_empty() {
            continue;
        }
        let Some(shape) = shape else {
            sketch.projections[n].stale = true;
            continue;
        };
        let mut reference =
            sf_naming::ShapeRef::from_json(&Value::Object(sketch.projections[n].source.clone()));
        let Ok(Some(found)) = reference.rebind(shape) else {
            sketch.projections[n].stale = true;
            continue;
        };
        let cast = sf_profile::project_for_sketch(&found, &sketch.plane);
        let entities = sketch.projections[n].entities.clone();
        sketch.projections[n].stale = !reshape(sketch, &entities, &cast);
        if !sketch.projections[n].stale && reference.resolved {
            refreshed.push((n, reference.to_json()));
        }
    }
    refreshed
}

/// Move a projection's entities onto their new positions. False means the source now
/// casts a different set of pieces, which the caller reports rather than papering over.
fn reshape(sketch: &mut Sketch, entities: &[u64], cast: &[Projected]) -> bool {
    enum Piece {
        Line([f64; 2], [f64; 2]),
        Circle([f64; 2], f64),
        Arc([f64; 2], f64, f64, f64),
    }
    let mut wanted = Vec::new();
    for piece in cast {
        match piece {
            Projected::Line(a, b) => wanted.push(Piece::Line(*a, *b)),
            Projected::Circle { centre, radius } => wanted.push(Piece::Circle(*centre, *radius)),
            Projected::Arc {
                centre,
                radius,
                start,
                end,
            } => wanted.push(Piece::Arc(*centre, *radius, *start, *end)),
            Projected::Polyline(points) => {
                for w in points.windows(2) {
                    if (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) > 1e-7 {
                        wanted.push(Piece::Line(w[0], w[1]));
                    }
                }
            }
        }
    }
    let living: Vec<u64> = entities
        .iter()
        .copied()
        .filter(|e| sketch.entities.contains_key(e))
        .collect();
    if living.len() != wanted.len() || wanted.is_empty() {
        return false;
    }
    for (id, piece) in living.into_iter().zip(wanted) {
        let (kind, points) = {
            let e = &sketch.entities[&id];
            (e.kind.clone(), e.points.clone())
        };
        match (piece, kind.as_str()) {
            (Piece::Line(a, b), "line") => {
                place(sketch, points[0], a);
                place(sketch, points[1], b);
            }
            (Piece::Circle(c, r), "circle") => {
                place(sketch, points[0], c);
                sketch.entities[&id].radius = r;
            }
            (Piece::Arc(c, r, a0, a1), "arc") => {
                place(sketch, points[0], c);
                sketch.entities[&id].radius = r;
                for (index, angle) in [(1, a0), (2, a1)] {
                    if let Some(&p) = points.get(index) {
                        place(sketch, p, [c[0] + r * angle.cos(), c[1] + r * angle.sin()]);
                    }
                }
            }
            _ => return false,
        }
    }
    true
}

fn place(sketch: &mut Sketch, point: u64, at: [f64; 2]) {
    if let Some(p) = sketch.points.get_mut(&point) {
        p.x = at[0];
        p.y = at[1];
        // projected geometry is reference geometry: the solver is told where it is
        // rather than asked to work it out
        p.fixed = true;
    }
}
