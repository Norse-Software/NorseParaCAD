use sf_kernel::Shape;
use sf_sketch::Plane;

use super::Header;
use super::primitive::operation;
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::{Fields, int, text};
use crate::planes::distance_to;
use crate::profiles::{ProfileSelection, resolve_profile};

/// A distance guaranteed to clear the whole body in either direction.
pub(super) fn through_all_reach(shape: Option<&Shape>, plane: &Plane) -> Built<f64> {
    let Some(shape) = shape else { return Ok(100.0) };
    let Some(b) = shape.bounding_box()? else {
        return Ok(10.0);
    };
    let mut reach = 0.0_f64;
    for x in [b.min[0], b.max[0]] {
        for y in [b.min[1], b.max[1]] {
            for z in [b.min[2], b.max[2]] {
                reach = reach.max(distance_to(plane, [x, y, z]).abs());
            }
        }
    }
    Ok((reach * 1.5 + 10.0).max(10.0))
}

fn shifted(profile: &Shape, normal: [f64; 3], by: f64) -> Built<Shape> {
    Ok(sf_kernel::translate(profile, normal.map(|c| -c * by))?)
}

/// The face a reference points at on the part as it is now.
pub(super) fn face_of(
    head: &Header,
    f: &Fields,
    ctx: &mut BuildContext,
    key: &str,
    what: &str,
) -> Built<Shape> {
    let Some(r) = f.get(key).filter(|v| !v.is_null()) else {
        return fail(format!("{}: pick the {what}", head.name));
    };
    let mut reference = sf_naming::ShapeRef::from_json(r);
    let found = match ctx.shape() {
        Some(body) => reference.rebind(&body)?,
        None => None,
    };
    if found.is_some() && reference.resolved {
        ctx.ref_updates.push(crate::RefUpdate {
            feature: head.id,
            pointer: format!("/{key}"),
            value: reference.to_json(),
        });
    }
    found.map_or_else(
        || {
            fail(format!(
                "{}: the {what} could not be found on the model any more - pick it again",
                head.name
            ))
        },
        Ok,
    )
}

/// Extrude up to one face, or between two. Each face is carried on as the surface it
/// lies on, so it does not matter that the profile reaches past its edges.
fn to_faces(
    head: &Header,
    f: &Fields,
    ctx: &mut BuildContext,
    profile: &Shape,
    plane: &Plane,
    between: bool,
) -> Built<Shape> {
    let name = head.name;
    let normal = plane.normal;
    let end = face_of(head, f, ctx, "end_ref", "end face")?;
    let start = if between {
        Some(face_of(head, f, ctx, "start_ref", "start face")?)
    } else {
        None
    };
    let shape = ctx.shape();
    let mut reach = through_all_reach(shape.as_ref(), plane)?;
    for face in std::iter::once(&end).chain(start.as_ref()) {
        // the farthest the face reaches from the sketch plane, taken from its box: the
        // centre of a closed surface lies on its axis, in the empty middle, and says
        // nothing
        if let Some(b) = face.bounding_box()? {
            let mut far = 0.0_f64;
            for x in [b.min[0], b.max[0]] {
                for y in [b.min[1], b.max[1]] {
                    for z in [b.min[2], b.max[2]] {
                        far = far.max(distance_to(plane, [x, y, z]).abs());
                    }
                }
            }
            reach = reach.max(1.5 * far + 10.0);
        }
    }
    let tool = if let Some(start) = &start {
        let moved = shifted(profile, normal, reach)?;
        let tool = sf_kernel::extrude(&moved, normal, 2.0 * reach)?;
        // a face that does not lie over or under the profile gives the kernel an empty cut
        let apart = |e: sf_kernel::KernelError| {
            crate::FeatureError(format!(
                "{name}: the two faces do not enclose the profile ({e}) - each face has to lie over or under the profile"
            ))
        };
        let tool = sf_kernel::limit_to_face(&tool, start, end.centre()?).map_err(apart)?;
        sf_kernel::limit_to_face(&tool, &end, start.centre()?).map_err(apart)?
    } else {
        let sign = if crate::fields::flag(f, "reversed", false) {
            -1.0
        } else {
            1.0
        };
        if sf_kernel::shapes_touch(profile, &end, 1e-6) {
            return fail(format!("{name}: the profile already lies on the end face"));
        }
        let tool = sf_kernel::extrude(profile, normal, reach * sign)?;
        sf_kernel::first_hit(&tool, &end, profile, reach).map_err(|_| {
            crate::FeatureError(format!(
                "{name}: that face is behind the profile - try Flip direction"
            ))
        })?
    };
    if tool.properties()?.volume < 1e-6 {
        return fail(if between {
            format!("{name}: the two faces do not enclose the profile")
        } else {
            format!(
                "{name}: nothing lies between the profile and that face - it may be behind the profile (try Flip direction)"
            )
        });
    }
    Ok(tool)
}

/// The taper of the second side: its own field, or the first side's when left out.
fn optional_taper(f: &Fields, ctx: &BuildContext, name: &str, first: f64) -> Built<f64> {
    match f.get("taper2") {
        None | Some(serde_json::Value::Null) => Ok(first),
        Some(_) => ctx.evaluate(&text(f, "taper2", "0"), &format!("{name} second taper")),
    }
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let profiles = ProfileSelection::from_json(f.get("profiles"));
    let (profile, plane) = resolve_profile(ctx, &profiles, name, int(f, "sketch_id", 0))?;
    let normal = plane.normal;
    let taper = ctx.evaluate(&text(f, "taper", "0"), &format!("{name} taper"))?;
    let extent = text(f, "extent", "distance");
    let reversed = crate::fields::flag(f, "reversed", false);
    let sign = if reversed { -1.0 } else { 1.0 };
    let shape = ctx.shape();

    let has_end = f.get("end_ref").is_some_and(|v| !v.is_null());

    let tool = if extent == "between" || (extent == "to_face" && has_end) {
        to_faces(head, f, ctx, &profile, &plane, extent == "between")?
    } else if extent == "through_all" {
        // sweep from well behind the body to well in front of it, so the cut
        // clears the solid no matter which side the sketch sits on
        let reach = through_all_reach(shape.as_ref(), &plane)?;
        let moved = shifted(&profile, normal, reach)?;
        sf_kernel::extrude(&moved, normal, 2.0 * reach)?
    } else if extent == "to_next" || extent == "to_face" {
        let reach = through_all_reach(shape.as_ref(), &plane)?;
        let mut dist = reach * 0.5;
        if let Some(body) = &shape {
            let step = normal.map(|c| c * sign);
            let mut found: Option<f64> = None;
            for face in body.faces()? {
                let Ok(Some(p)) = face.face_plane() else {
                    continue;
                };
                let denom: f64 = (0..3).map(|i| p.normal[i] * step[i]).sum();
                if denom.abs() > 1e-4 {
                    let num: f64 = (0..3)
                        .map(|i| p.normal[i] * (p.origin[i] - plane.origin[i]))
                        .sum();
                    let t = num / denom;
                    if t > 1e-3 && found.is_none_or(|d| t < d) {
                        found = Some(t);
                    }
                }
            }
            if let Some(d) = found {
                dist = d;
            }
        }
        sf_kernel::extrude_tapered(&profile, normal, dist * sign, taper)?
    } else {
        let d = ctx.evaluate(&text(f, "distance", "10"), &format!("{name} distance"))?;
        if d <= 0.0 {
            return fail(format!("{name}: distance must be positive"));
        }
        let step = normal.map(|c| c * sign);
        match extent.as_str() {
            "symmetric" => {
                let t2 = optional_taper(f, ctx, name, taper)?;
                super::extent::two_sided(name, &profile, step, d / 2.0, d / 2.0, taper, t2)?
            }
            "two_distances" => {
                let d2 = ctx.evaluate(&text(f, "distance2", "5"), &format!("{name} distance 2"))?;
                if d2 <= 0.0 {
                    return fail(format!("{name}: the second distance must be positive"));
                }
                let t2 = optional_taper(f, ctx, name, taper)?;
                super::extent::two_sided(name, &profile, step, d, d2, taper, t2)?
            }
            _ => sf_kernel::extrude_tapered(&profile, normal, d * sign, taper)?,
        }
    };

    ctx.apply(
        tool,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}
