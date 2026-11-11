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
    for i in targets {
        let made = sf_kernel::surface::scale_axes(&ctx.bodies[i].shape, factors, about)
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        if made.is_null() || made.properties().map_or(true, |p| p.volume < 1e-12) {
            return fail(format!("{name}: scaling left nothing"));
        }
        ctx.bodies[i].shape = made;
    }
    Ok(())
}
