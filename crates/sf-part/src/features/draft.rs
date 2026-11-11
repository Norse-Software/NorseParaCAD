//! Draft: tilt chosen faces about a neutral plane so a part can leave a mould.

use serde_json::Value;
use sf_kernel::Shape;
use sf_naming::ShapeRef;

use super::Header;
use super::modify::{naming, picked_faces};
use crate::RefUpdate;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};
use crate::planes::plane_from_face;

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (len > 1e-9).then(|| v.map(|c| c / len))
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The pull direction as a unit vector: `x`, `-z` … or three numbers.
fn pull_direction(name: &str, v: Option<&Value>) -> Built<[f64; 3]> {
    let bad = || {
        FeatureError(format!(
            "{name}: the pull direction must be x, y, z, -x, -y, -z or three numbers [x, y, z] that are not all zero"
        ))
    };
    let raw = match v {
        None | Some(Value::Null) => [0.0, 0.0, 1.0],
        Some(Value::String(s)) => match s.trim().to_lowercase().trim_start_matches('+') {
            "x" => [1.0, 0.0, 0.0],
            "y" => [0.0, 1.0, 0.0],
            "z" => [0.0, 0.0, 1.0],
            "-x" => [-1.0, 0.0, 0.0],
            "-y" => [0.0, -1.0, 0.0],
            "-z" => [0.0, 0.0, -1.0],
            _ => return Err(bad()),
        },
        Some(Value::Array(a)) if a.len() == 3 => {
            let mut out = [0.0; 3];
            for (o, x) in out.iter_mut().zip(a) {
                *o = x.as_f64().ok_or_else(bad)?;
            }
            out
        }
        Some(_) => return Err(bad()),
    };
    unit(raw).ok_or_else(bad)
}

/// The neutral plane as a point on it and its normal.
fn neutral_plane(
    head: &Header,
    f: &Fields,
    ctx: &mut BuildContext,
    body: &Shape,
    pull: [f64; 3],
) -> Built<([f64; 3], [f64; 3])> {
    let name = head.name;
    if let Some(r) = f.get("neutral_ref").filter(|v| !v.is_null()) {
        let mut reference = ShapeRef::from_json(r);
        let found = reference
            .rebind(&ctx.shape().unwrap_or_else(|| body.clone()))
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        let Some(face) = found else {
            return fail(format!("{name}: its neutral face no longer exists"));
        };
        if reference.resolved {
            ctx.ref_updates.push(RefUpdate {
                feature: head.id,
                pointer: "/neutral_ref".to_owned(),
                value: reference.to_json(),
            });
        } else {
            ctx.log.push(format!(
                "{name}: could not find its original neutral face, so it fell back to another one - check the draft"
            ));
        }
        let Some(plane) = plane_from_face(&face) else {
            return fail(format!("{name}: the neutral face is not flat"));
        };
        return Ok((plane.origin, plane.normal));
    }
    let which = text(f, "neutral", "bottom");
    match which.as_str() {
        "bottom" | "top" => {
            let Some(bb) = body.bounding_box().map_err(naming)? else {
                return fail(format!("{name}: the body is empty"));
            };
            let mut at: Option<f64> = None;
            for i in 0..8 {
                let corner = [
                    if i & 1 == 0 { bb.min[0] } else { bb.max[0] },
                    if i & 2 == 0 { bb.min[1] } else { bb.max[1] },
                    if i & 4 == 0 { bb.min[2] } else { bb.max[2] },
                ];
                let d = dot(corner, pull);
                at = Some(match (at, which.as_str()) {
                    (None, _) => d,
                    (Some(a), "bottom") => a.min(d),
                    (Some(a), _) => a.max(d),
                });
            }
            let d = at.unwrap_or(0.0);
            Ok((pull.map(|c| c * d), pull))
        }
        other => {
            let Some(plane) = ctx.planes.get(other).cloned() else {
                return fail(format!(
                    "{name}: no neutral plane called `{other}`; use bottom, top, XY, XZ, YZ, a work plane's name, or a neutral face"
                ));
            };
            let offset = ctx.evaluate(
                &text(f, "neutral_offset", "0"),
                &format!("{name} neutral offset"),
            )?;
            let n = unit(plane.normal)
                .ok_or_else(|| FeatureError(format!("{name}: that plane has no direction")))?;
            let p = std::array::from_fn(|i| plane.origin[i] + n[i] * offset);
            Ok((p, n))
        }
    }
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let angle = ctx.evaluate(&text(f, "angle_deg", "5"), &format!("{name} angle"))?;
    if angle.abs() < 1e-9 || angle.abs() >= 89.0 {
        return fail(format!(
            "{name}: the draft angle must be between 0 and 89 degrees (negative to widen), not {angle}"
        ));
    }
    let pull = pull_direction(name, f.get("pull_direction"))?;
    let (owner, numbers, _) = picked_faces(head, f, ctx)?;
    let body = ctx.bodies[owner].shape.clone();
    let (point, normal) = neutral_plane(head, f, ctx, &body, pull)?;
    let made = sf_kernel::draft(&body, &numbers, pull, angle, point, normal)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = made;
    Ok(())
}
