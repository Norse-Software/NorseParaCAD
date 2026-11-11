//! Bend part: a body bent about a line drawn in a sketch. The sketch plane is the neutral
//! surface (it keeps its length through the bend); the stretch `radius x angle` long past the line
//! is turned about an axis parallel to the line, `radius` away from the sketch plane, and the rest
//! of the body is carried round with it. In that stretch the body must keep one plain outline: the
//! same section all along (a bar or a plate) is turned exactly, and a section that changes smoothly
//! (a taper, a loft) is lofted through its sections turned to their places, checked against the
//! integral of area x centroid radius over the angle. The kernel has no general deformation of a
//! solid, so holes, steps and sections that fall apart there are refused with the reason.

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, int, text};

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(v, v).sqrt();
    (l > 1e-12).then(|| v.map(|c| c / l))
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let id = int(f, "sketch_id", 0);
    let Some(sketch) = ctx.sketches.get(&id) else {
        return fail(format!(
            "{name}: pick the sketch with the bend line (one straight line)"
        ));
    };
    let lines: Vec<_> = sketch
        .entities
        .values()
        .filter(|e| e.kind == "line" && !e.construction)
        .collect();
    let [line] = lines.as_slice() else {
        return fail(format!(
            "{name}: the sketch `{}` must hold exactly one line (the bend line); it has {}",
            sketch.name,
            lines.len()
        ));
    };
    let ends: Vec<[f64; 3]> = line
        .points
        .iter()
        .filter_map(|p| sketch.points.get(p))
        .map(|p| sketch.plane.to_3d(p.x, p.y))
        .collect();
    let [a, b] = ends.as_slice() else {
        return fail(format!("{name}: the bend line has no ends"));
    };
    let Some(t) = unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]) else {
        return fail(format!("{name}: the bend line has no length"));
    };
    let Some(n) = unit(sketch.plane.normal) else {
        return fail(format!("{name}: the sketch plane has no direction"));
    };
    let mut across = cross(t, n);
    if flag(f, "other_side", false) {
        across = across.map(|c| -c);
    }
    let up = if flag(f, "flip", false) {
        n.map(|c| -c)
    } else {
        n
    };
    let radius = ctx.evaluate(&text(f, "radius", "10"), &format!("{name} radius"))?;
    let angle = ctx.evaluate(&text(f, "angle", "90"), &format!("{name} angle"))?;
    if radius.is_nan() || radius <= 0.0 {
        return fail(format!("{name}: the bend radius must be above zero"));
    }
    if angle.is_nan() || angle <= 0.0 || angle >= 360.0 {
        return fail(format!(
            "{name}: the bend angle must be above 0 and below 360 degrees"
        ));
    }
    let wanted = text(f, "body_name", "");
    let owner = if wanted.is_empty() {
        ctx.require_body(name, None)?
    } else {
        ctx.body_named(&wanted)
            .ok_or_else(|| FeatureError(format!("{name}: there is no body called `{wanted}`")))?
    };
    let frame = sf_kernel::surface::BendFrame {
        origin: *a,
        line: t,
        across,
        up,
    };
    let bent =
        sf_kernel::surface::bend_body(&ctx.bodies[owner].shape, &frame, radius, angle.to_radians())
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = bent;
    Ok(())
}
