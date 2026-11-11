//! Split: cut the body at a plane into two bodies, or keep one side.

use sf_kernel::Shape;

use super::Header;
use crate::context::{Body, BuildContext};
use crate::error::{Built, fail};
use crate::fields::{Fields, text};

/// The solids of what is on one side of the plane. `side` is the direction the kept part lies in.
fn side(shape: &Shape, point: [f64; 3], side: [f64; 3], reach: f64) -> Vec<Shape> {
    // `behind_plane` keeps what the normal points away from
    let away = side.map(|c| -c);
    let Ok(part) = sf_kernel::behind_plane(shape, point, away, reach) else {
        return Vec::new();
    };
    part.solids()
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.properties().is_ok_and(|p| p.volume > 1e-9))
        .collect()
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let plane_name = text(f, "plane", "XY");
    let Some(plane) = ctx.planes.get(&plane_name).cloned() else {
        return fail(format!(
            "{name}: there is no plane called `{plane_name}`; use XY, XZ, YZ or the name of a work plane"
        ));
    };
    let offset = ctx.evaluate(&text(f, "offset", "0"), &format!("{name} offset"))?;
    let keep = text(f, "keep", "both");
    if !["both", "above", "below"].contains(&keep.as_str()) {
        return fail(format!(
            "{name}: unknown keep `{keep}`; use both, above or below"
        ));
    }
    let len = plane.normal.iter().map(|c| c * c).sum::<f64>().sqrt();
    if len < 1e-9 {
        return fail(format!("{name}: that plane has no direction"));
    }
    let n = plane.normal.map(|c| c / len);
    let point: [f64; 3] = std::array::from_fn(|i| plane.origin[i] + n[i] * offset);
    let below_dir = n.map(|c| -c);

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

    let mut cut_any = false;
    let mut remove: Vec<usize> = Vec::new();
    let mut extra: Vec<Shape> = Vec::new();
    for i in targets {
        let shape = ctx.bodies[i].shape.clone();
        let Ok(Some(bb)) = shape.bounding_box() else {
            continue;
        };
        let size = (0..3)
            .map(|k| bb.max[k] - bb.min[k])
            .fold(0.0_f64, f64::max);
        let centre: [f64; 3] = std::array::from_fn(|k| 0.5 * (bb.min[k] + bb.max[k]));
        let away: f64 = (0..3).map(|k| (centre[k] - point[k]).abs()).sum();
        let reach = 2.0 * (size + away) + 1.0;
        let above = if keep == "below" {
            Vec::new()
        } else {
            side(&shape, point, n, reach)
        };
        let below = if keep == "above" {
            Vec::new()
        } else {
            side(&shape, point, below_dir, reach)
        };
        let mut pieces: Vec<Shape> = Vec::new();
        match keep.as_str() {
            "both" => {
                if above.is_empty() || below.is_empty() {
                    // the plane misses this body: it stays as it is
                    continue;
                }
                pieces.extend(above);
                pieces.extend(below);
            }
            "above" => pieces.extend(above),
            _ => pieces.extend(below),
        }
        cut_any = true;
        let mut pieces = pieces.into_iter();
        match pieces.next() {
            Some(first) => ctx.bodies[i].shape = first,
            None => remove.push(i),
        }
        extra.extend(pieces);
    }
    if !cut_any {
        return fail(format!(
            "{name}: the plane {plane_name} at offset {offset} does not cut through the body"
        ));
    }
    for i in remove.into_iter().rev() {
        ctx.bodies.remove(i);
    }
    if ctx.bodies.iter().all(|b| !b.valid()) && extra.is_empty() {
        return fail(format!("{name}: nothing is left on the side that was kept"));
    }
    for shape in extra {
        let name = ctx.next_name();
        ctx.bodies.push(Body {
            name,
            shape,
            origin: head.id,
        });
    }
    Ok(())
}
