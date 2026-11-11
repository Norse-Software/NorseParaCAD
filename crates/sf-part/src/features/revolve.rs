use sf_naming::ShapeRef;
use sf_sketch::Sketch;

use super::Header;
use super::primitive::operation;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, int, text};
use crate::profiles::{ProfileSelection, resolve_profile};

type Axis = ([f64; 3], [f64; 3]);

fn line_of(sketch: &Sketch, id: u64, name: &str) -> Built<Axis> {
    let Some(e) = sketch.entities.get(&id) else {
        return fail(format!(
            "{name}: the sketch has no line {id} to turn about (see sketch.get for the ids)"
        ));
    };
    if e.kind != "line" || e.points.len() < 2 {
        return fail(format!(
            "{name}: entity {id} of the sketch is a {}, not a straight line, so it cannot be the axis",
            e.kind
        ));
    }
    let (Some(a), Some(b)) = (
        sketch.points.get(&e.points[0]),
        sketch.points.get(&e.points[1]),
    ) else {
        return fail(format!("{name}: line {id} of the sketch has lost an end"));
    };
    let p1 = sketch.plane.to_3d(a.x, a.y);
    let p2 = sketch.plane.to_3d(b.x, b.y);
    let d = [0, 1, 2].map(|i| p2[i] - p1[i]);
    if norm(d) <= 1e-9 {
        return fail(format!(
            "{name}: line {id} of the sketch has no length, so it cannot be the axis"
        ));
    }
    Ok((p1, d))
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

fn present<'a>(f: &'a Fields, key: &str) -> Option<&'a serde_json::Value> {
    f.get(key).filter(|v| !v.is_null())
}

/// The axis to turn about, with the sketch the profile came from (when there is one).
/// Names, in the order they are looked at: `axis_line`, `axis_ref` (a picked edge), `axis`.
/// With none of them the sketch's one construction line, else its X axis.
fn axis(
    head: &Header,
    f: &Fields,
    sketch: Option<&Sketch>,
    plane: &sf_sketch::Plane,
    ctx: &mut BuildContext,
) -> Built<Axis> {
    let name = head.name;
    let named = text(f, "axis", "");
    // `axis` "X" is what a feature saved before the other ways existed keeps in the file, so it
    // does not count as a second way
    let named_axis = !named.is_empty() && named != "X";
    let ways = [
        present(f, "axis_line").is_some(),
        present(f, "axis_ref").is_some(),
        named_axis,
    ];
    if ways.iter().filter(|w| **w).count() > 1 {
        return fail(format!(
            "{name}: the axis is named in more than one way (axis, axis_line, axis_edge): keep one"
        ));
    }
    if let Some(v) = present(f, "axis_line") {
        let Some(sketch) = sketch else {
            return fail(format!("{name}: axis_line needs the sketch of the profile"));
        };
        let id = v.as_u64().ok_or_else(|| {
            FeatureError(format!(
                "{name}: axis_line is the id of a line of the sketch"
            ))
        })?;
        return line_of(sketch, id, name);
    }
    if let Some(r) = present(f, "axis_ref") {
        let Some(body) = ctx.shape() else {
            return fail(format!(
                "{name}: the axis edge needs the part to have a body"
            ));
        };
        let mut reference = ShapeRef::from_json(r);
        let found = reference
            .rebind(&body)
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        let Some(edge) = found else {
            return fail(format!("{name}: its axis edge no longer exists"));
        };
        if reference.resolved {
            ctx.ref_updates.push(crate::RefUpdate {
                feature: head.id,
                pointer: "/axis_ref".to_owned(),
                value: reference.to_json(),
            });
        } else {
            ctx.log.push(format!(
                "{name}: could not find its original axis edge, so it fell back to another one - check the revolve"
            ));
        }
        let g = edge
            .edge_geometry()
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        if g.kind != sf_kernel::EdgeKind::Line {
            return fail(format!(
                "{name}: the axis edge is not straight: a revolve turns about a straight edge"
            ));
        }
        let d = [0, 1, 2].map(|i| g.last[i] - g.first[i]);
        if norm(d) <= 1e-9 {
            return fail(format!("{name}: the axis edge has no length"));
        }
        return Ok((g.first, d));
    }
    match named.as_str() {
        "world_x" => return Ok(([0.0; 3], [1.0, 0.0, 0.0])),
        "world_y" => return Ok(([0.0; 3], [0.0, 1.0, 0.0])),
        "world_z" => return Ok(([0.0; 3], [0.0, 0.0, 1.0])),
        "Y" => return Ok((plane.origin, plane.ydir())),
        "entity" => {
            if let Some(sketch) = sketch {
                match line_of(
                    sketch,
                    u64::try_from(int(f, "axis_entity", 0)).unwrap_or(0),
                    name,
                ) {
                    Ok(found) => return Ok(found),
                    // a file from the old program turned about X here, and still does
                    Err(e) => ctx
                        .log
                        .push(format!("{} - turned about the sketch X axis instead", e.0)),
                }
            }
            return Ok((plane.origin, plane.xdir));
        }
        "" => {}
        _ => return Ok((plane.origin, plane.xdir)),
    }
    // nothing said: the sketch's construction line, if it has one
    if let Some(sketch) = sketch {
        let lines: Vec<u64> = sketch
            .entities
            .values()
            .filter(|e| e.kind == "line" && e.construction)
            .map(|e| e.id)
            .collect();
        match lines.as_slice() {
            [] => {}
            [one] => {
                ctx.log.push(format!(
                    "{name}: no axis was given, so it turns about the construction line {one} of the sketch"
                ));
                return line_of(sketch, *one, name);
            }
            many => {
                return fail(format!(
                    "{name}: the sketch has {} construction lines ({}) and no axis was given: say which with axis_line",
                    many.len(),
                    many.iter()
                        .map(u64::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
    }
    Ok((plane.origin, plane.xdir))
}

/// A profile that lies on both sides of the axis would sweep through itself. Judged on the
/// corners of the profile's own triangles: how far each lies to either side of the axis, in
/// the plane of the profile. Returns the depth on each side when it does.
fn straddle(profile: &sf_kernel::Shape, origin: [f64; 3], dir: [f64; 3]) -> Option<(f64, f64)> {
    let mesh = sf_kernel::mesh::mesh_data(profile, None).ok()?;
    let d = dir.map(|c| c / norm(dir));
    let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
    let mut across: Option<[f64; 3]> = None;
    for face in mesh.faces.iter().flatten() {
        // the in-plane direction at right angles to the axis, from the face's own normal
        let n = [face.normals[0], face.normals[1], face.normals[2]];
        let side = cross(n, d);
        if norm(side) < 1e-6 {
            // the axis is at right angles to the profile: it cannot lie on both sides
            return None;
        }
        let side = side.map(|c| c / norm(side));
        if *across.get_or_insert(side) != side {
            continue;
        }
        for p in face.positions.as_chunks::<3>().0 {
            let r = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
            let t = side[0] * r[0] + side[1] * r[1] + side[2] * r[2];
            lo = lo.min(t);
            hi = hi.max(t);
        }
    }
    (lo < -1e-6 && hi > 1e-6).then_some((-lo, hi))
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn boxes_meet(a: &sf_kernel::BBox, b: &sf_kernel::BBox, margin: f64) -> bool {
    !(0..3).any(|i| a.max[i] + margin < b.min[i] || b.max[i] + margin < a.min[i])
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let sketch_id = int(f, "sketch_id", 0);
    let profiles = ProfileSelection::from_json(f.get("profiles"));
    let (mut profile, plane) = resolve_profile(ctx, &profiles, name, sketch_id)?;
    let mut angle = ctx.evaluate(&text(f, "angle", "360"), &format!("{name} angle"))?;
    let both = flag(f, "both", false);
    if flag(f, "reversed", false) && !both {
        angle = -angle;
    }

    // the axis is expressed in the sketch the profile came from
    let mut ids = profiles.sketch_ids();
    if ids.is_empty() && sketch_id != 0 {
        ids.push(sketch_id);
    }
    let sketch = ids.first().and_then(|id| ctx.sketches.get(id)).cloned();
    let (origin, axis_dir) = axis(head, f, sketch.as_ref(), &plane, ctx)?;

    let unit_dir = axis_dir.map(|c| c / norm(axis_dir));
    let n = plane.normal;
    if (unit_dir[0] * n[0] + unit_dir[1] * n[1] + unit_dir[2] * n[2]).abs() > 1e-6 {
        return fail(format!(
            "{name}: the axis runs across the plane of the sketch, so the profile would only spin flat; use an axis that lies in the sketch plane or is parallel to it"
        ));
    }
    if let Some((one, other)) = straddle(&profile, origin, axis_dir) {
        return fail(format!(
            "{name}: the profile lies on both sides of the axis ({one:.3} mm on one side, {other:.3} mm on the other) and would cut through itself; keep the profile on one side, or draw only the half you want to turn"
        ));
    }

    let wrap = |e: sf_kernel::KernelError| {
        FeatureError(format!("{name}: {e} (does the profile cross the axis?)"))
    };
    if both && angle.abs() < 359.9 {
        // half the angle on each side of the sketch plane
        profile = sf_kernel::rotate(&profile, origin, axis_dir, -angle / 2.0).map_err(wrap)?;
    }
    let mut tool = sf_kernel::revolve(&profile, origin, axis_dir, angle).map_err(wrap)?;

    // A feature saved before direction was explicit keeps the old behaviour: a
    // cut of less than a full turn that misses the body is turned round.
    let op = operation(head, f)?;
    let legacy = !f.contains_key("explicit_direction");
    if legacy && op == Operation::Cut && angle.abs() < 359.9 && !ctx.live().is_empty() {
        let target = crate::features::body_to_cut(ctx, f, &tool);
        if let Some(base) = target.and_then(|i| ctx.bodies[i].shape.bounding_box().ok().flatten())
            && let Ok(Some(reach)) = tool.bounding_box()
            && !boxes_meet(&reach, &base, 1e-4)
            && let Ok(turned) = sf_kernel::revolve(&profile, origin, axis_dir, -angle)
            && let Ok(Some(back)) = turned.bounding_box()
            && boxes_meet(&back, &base, 1e-4)
        {
            tool = turned;
        }
    }
    ctx.apply(tool, op, head.id, "", &text(f, "body_name", ""))
}
