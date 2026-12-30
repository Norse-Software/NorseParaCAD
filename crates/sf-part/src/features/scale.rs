//! Scale and stretch: the bodies of the part made bigger or smaller about a point, by one factor
//! all round, by a factor on each axis, or along one axis only (stretch).

use sf_kernel::BBox;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};

fn factor(ctx: &BuildContext, f: &Fields, key: &str, what: &str, name: &str) -> Built<f64> {
    let v = ctx.evaluate(&text(f, key, "1"), &format!("{name} {what}"))?;
    if !(v > 0.0 && v.is_finite()) {
        return fail(format!(
            "{name}: the {what} must be above zero (a negative factor would mirror the part - use Mirror for that)"
        ));
    }
    Ok(v)
}

fn union_box(boxes: &[BBox]) -> Option<BBox> {
    let first = boxes.first()?;
    let mut out = *first;
    for b in boxes {
        for k in 0..3 {
            out.min[k] = out.min[k].min(b.min[k]);
            out.max[k] = out.max[k].max(b.max[k]);
        }
    }
    Some(out)
}

/// A stretch with a limit: `(axis index, limit coordinate, stretch the side above it)`.
type Limit = (usize, f64, bool);

/// The `limit` of a stretch: the plane (at this coordinate along the stretch axis) that stays put,
/// with only the material on one side of it stretched. `limit_side` is `above` (default) or `below`.
fn stretch_limit(head: &Header, f: &Fields, ctx: &BuildContext) -> Built<Option<Limit>> {
    let name = head.name;
    // (a limit that was cleared in a window is null, not missing)
    let src = match f.get("limit") {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(_) => text(f, "limit", ""),
    };
    if src.trim().is_empty() {
        return Ok(None);
    }
    if text(f, "mode", "uniform") != "stretch" {
        return fail(format!("{name}: a limit goes with the stretch mode only"));
    }
    let axis = match text(f, "axis", "Z").to_uppercase().as_str() {
        "X" => 0,
        "Y" => 1,
        _ => 2,
    };
    let at = ctx.evaluate(&src, &format!("{name} limit"))?;
    let above = match text(f, "limit_side", "above").as_str() {
        "above" => true,
        "below" => false,
        other => {
            return fail(format!(
                "{name}: unknown limit side `{other}`; use above or below"
            ));
        }
    };
    Ok(Some((axis, at, above)))
}

/// The body with the part on one side of the plane `axis = limit` stretched by the factor along
/// the axis, about that plane: the cut face keeps its size and place, so the two halves fit.
fn stretch_beyond(
    name: &str,
    shape: &sf_kernel::Shape,
    factors: [f64; 3],
    (axis, at, above): Limit,
) -> Built<sf_kernel::Shape> {
    let bb = shape
        .bounding_box()
        .ok()
        .flatten()
        .ok_or_else(|| FeatureError(format!("{name}: the body is empty")))?;
    let (lo, hi) = (bb.min[axis], bb.max[axis]);
    let reaches = if above {
        at < hi - 1e-5
    } else {
        at > lo + 1e-5
    };
    if !reaches {
        return fail(format!(
            "{name}: the limit {at} is not inside the body ({lo} to {hi}) on the stretched side, so nothing would be stretched"
        ));
    }
    let pad = 1.0 + (0..3).map(|k| bb.max[k] - bb.min[k]).fold(0.0, f64::max);
    let size = |k: usize| bb.max[k] - bb.min[k] + 2.0 * pad;
    let mut dims = [size(0), size(1), size(2)];
    let mut origin = [bb.min[0] - pad, bb.min[1] - pad, bb.min[2] - pad];
    // the half-space on the stretched side, then the other one
    let (far_lo, far_hi) = if above {
        (at, hi + pad)
    } else {
        (lo - pad, at)
    };
    dims[axis] = far_hi - far_lo;
    origin[axis] = far_lo;
    let far_box = sf_kernel::box_shape(dims[0], dims[1], dims[2], origin, false)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let (near_lo, near_hi) = if above {
        (lo - pad, at)
    } else {
        (at, hi + pad)
    };
    dims[axis] = near_hi - near_lo;
    origin[axis] = near_lo;
    let near_box = sf_kernel::box_shape(dims[0], dims[1], dims[2], origin, false)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let cut = |b: &sf_kernel::Shape| {
        sf_kernel::boolean(shape, b, sf_kernel::BoolOp::Intersect)
            .map_err(|e| FeatureError(format!("{name}: {e}")))
    };
    let (far, near) = (cut(&far_box)?, cut(&near_box)?);
    let mut about = [0.0; 3];
    about[axis] = at;
    let far = sf_kernel::surface::scale_axes(&far, factors, about)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let joined = sf_kernel::boolean(&near, &far, sf_kernel::BoolOp::Join)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    Ok(sf_kernel::unify(&joined))
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let factors: [f64; 3] = match text(f, "mode", "uniform").as_str() {
        "uniform" => [factor(ctx, f, "factor", "scale factor", name)?; 3],
        "axes" => [
            factor(ctx, f, "sx", "factor along X", name)?,
            factor(ctx, f, "sy", "factor along Y", name)?,
            factor(ctx, f, "sz", "factor along Z", name)?,
        ],
        "stretch" => {
            let k = factor(ctx, f, "factor", "stretch factor", name)?;
            match text(f, "axis", "Z").to_uppercase().as_str() {
                "X" => [k, 1.0, 1.0],
                "Y" => [1.0, k, 1.0],
                "Z" => [1.0, 1.0, k],
                other => {
                    return fail(format!("{name}: unknown axis `{other}`; use X, Y or Z"));
                }
            }
        }
        other => {
            return fail(format!(
                "{name}: unknown mode `{other}`; use uniform, axes or stretch"
            ));
        }
    };
    let wanted = text(f, "body_name", "");
    let targets: Vec<usize> = if wanted.is_empty() {
        (0..ctx.bodies.len())
            .filter(|&i| ctx.bodies[i].valid())
            .collect()
    } else {
        match ctx.body_named(&wanted) {
            Some(i) if ctx.bodies[i].valid() => vec![i],
            _ => return fail(format!("{name}: there is no body called `{wanted}`")),
        }
    };
    let about = match text(f, "about", "origin").as_str() {
        "origin" => [0.0; 3],
        "centre" | "center" => {
            let boxes: Vec<BBox> = targets
                .iter()
                .filter_map(|&i| ctx.bodies[i].shape.bounding_box().ok().flatten())
                .collect();
            let b = union_box(&boxes)
                .ok_or_else(|| FeatureError(format!("{name}: the body is empty")))?;
            std::array::from_fn(|k| 0.5 * (b.min[k] + b.max[k]))
        }
        "point" => {
            let given = f.get("point").and_then(|v| v.as_array());
            let mut p = [0.0; 3];
            for (k, slot) in p.iter_mut().enumerate() {
                let src = given
                    .and_then(|a| a.get(k))
                    .map_or_else(|| "0".to_owned(), sf_core::params::py_str);
                *slot = ctx.evaluate(&src, &format!("{name} point"))?;
            }
            p
        }
        other => {
            return fail(format!(
                "{name}: unknown `about` `{other}`; use origin, centre or point"
            ));
        }
    };
    let limit = stretch_limit(head, f, ctx)?;
    for i in targets {
        let made = match limit {
            Some(l) => stretch_beyond(name, &ctx.bodies[i].shape, factors, l)?,
            None => sf_kernel::surface::scale_axes(&ctx.bodies[i].shape, factors, about)
                .map_err(|e| FeatureError(format!("{name}: {e}")))?,
        };
        if made.is_null() || made.properties().map_or(true, |p| p.volume < 1e-12) {
            return fail(format!("{name}: scaling left nothing"));
        }
        ctx.bodies[i].shape = made;
    }
    Ok(())
}
