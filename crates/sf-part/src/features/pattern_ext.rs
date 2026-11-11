//! More ways to place the copies of a pattern: along a path (a curve of a sketch or an edge of
//! the part), at the points of a sketch, and in a user coordinate system or round a work axis.

use serde_json::Value;

use super::Header;
use super::pattern::{Placement, count};
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::{Fields, flag, text};
use crate::workgeo::{
    Ucs, cross, dot, edge_path, named_axis, norm, number, present, rebind, sub, unit, wire_path,
};

/// The coordinate system a pattern is placed in (`placement`), if it has one.
pub(super) fn frame(f: &Fields, ctx: &BuildContext, name: &str) -> Built<Option<Ucs>> {
    let wanted = text(f, "placement", "");
    if wanted.is_empty() {
        return Ok(None);
    }
    ctx.work.ucs.get(&wanted).cloned().map(Some).map_or_else(
        || {
            let known: Vec<&str> = ctx.work.ucs.keys().map(String::as_str).collect();
            fail(format!(
                "{name}: there is no coordinate system called `{wanted}` before this pattern (coordinate systems so far: {})",
                if known.is_empty() { "none".to_owned() } else { known.join(", ") }
            ))
        },
        Ok,
    )
}

/// The line a circular pattern turns about: a work axis (`about`), else the axis `axis` of the
/// world or of the coordinate system the pattern is placed in. Returns a point on it and its
/// direction.
pub(super) fn turn_axis(
    f: &Fields,
    ctx: &BuildContext,
    name: &str,
    frame: Option<&Ucs>,
) -> Built<([f64; 3], [f64; 3])> {
    let about = text(f, "about", "");
    if !about.is_empty() {
        let a = named_axis(ctx, &about, &format!("{name}: the axis to turn about"))?;
        return Ok((a.origin, a.dir));
    }
    let local = match text(f, "axis", "Z").as_str() {
        "X" => [1.0, 0.0, 0.0],
        "Y" => [0.0, 1.0, 0.0],
        _ => [0.0, 0.0, 1.0],
    };
    Ok(match frame {
        Some(u) => (u.origin, u.dir(local)),
        None => ([0.0; 3], local),
    })
}

/// Copies along a path, `count1` of them (the original counted), `spacing1` apart measured along
/// the path, or spread over the whole path with `spread`. With `orientation` `follow` each copy is
/// turned the way the path has turned; with `keep` it is only moved.
pub(super) fn along_path(
    head: &Header,
    f: &Fields,
    ctx: &mut BuildContext,
) -> Built<Vec<Placement>> {
    let name = head.name;
    let path = if present(f, "path_ref").is_some() {
        let edge = rebind(head, f, ctx, "path_ref", "its path edge")?;
        edge_path(&edge, name)?
    } else if let Some(id) = f.get("path_id").and_then(Value::as_i64).filter(|i| *i != 0) {
        let wire = ctx.path_wire(id, name)?;
        wire_path(&wire, name)?
    } else {
        return fail(format!(
            "{name}: name the path: a sketch with a curve (path_id) or an edge of the part (path)"
        ));
    };
    let n = count(number(
        ctx,
        &f.get("count1").cloned().unwrap_or_else(|| "3".into()),
        &format!("{name} count"),
    )?);
    let length = path.length();
    let step = if flag(f, "spread", false) {
        match (n, path.closed()) {
            (1, _) => 0.0,
            (_, true) => length / n as f64,
            (_, false) => length / (n - 1) as f64,
        }
    } else {
        let s = number(
            ctx,
            &f.get("spacing1").cloned().unwrap_or_else(|| "20".into()),
            &format!("{name} spacing"),
        )?;
        if s <= 0.0 {
            return fail(format!("{name}: the spacing must be more than zero"));
        }
        let needed = s * (n - 1) as f64;
        if needed > length + 1e-6 {
            return fail(format!(
                "{name}: {n} copies {s:.3} apart need a path {needed:.3} long, but the path is only {length:.3} long; use fewer copies or a smaller spacing"
            ));
        }
        s
    };
    let follow = match text(f, "orientation", "keep").as_str() {
        "keep" => false,
        "follow" => true,
        other => {
            return fail(format!(
                "{name}: `{other}` is not an orientation (keep or follow)"
            ));
        }
    };
    let (p0, t0) = path.at(0.0);
    Ok((0..n)
        .map(|i| {
            let (p, t) = path.at(step * i as f64);
            let (axis, angle) = if follow {
                turn_between(t0, t)
            } else {
                ([0.0, 0.0, 1.0], 0.0)
            };
            Placement::Carry {
                pivot: p0,
                axis,
                angle,
                shift: sub(p, p0),
            }
        })
        .collect())
}

/// The turn that takes direction `a` to direction `b`: an axis and an angle in degrees.
fn turn_between(a: [f64; 3], b: [f64; 3]) -> ([f64; 3], f64) {
    let c = cross(a, b);
    let angle = norm(c).atan2(dot(a, b)).to_degrees();
    match unit(c) {
        Some(axis) => (axis, angle),
        None if dot(a, b) < 0.0 => {
            // turned right round: any line square to it will do
            let any = if a[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let axis = unit(cross(a, any)).unwrap_or([0.0, 0.0, 1.0]);
            (axis, 180.0)
        }
        None => ([0.0, 0.0, 1.0], 0.0),
    }
}

/// Copies at the points of a sketch. The first point is where the original is (`reference`
/// `first_point`, the default), so there is one copy for every point; or the original is at the
/// sketch's origin (`origin`), and every point gets a copy besides the original.
pub(super) fn from_points(
    head: &Header,
    f: &Fields,
    ctx: &mut BuildContext,
) -> Built<Vec<Placement>> {
    let name = head.name;
    let id = f.get("points_id").and_then(Value::as_i64).unwrap_or(0);
    let Some(sketch) = ctx.sketches.get(&id) else {
        return fail(format!(
            "{name}: name the sketch with the points (points_id); the sketch is missing"
        ));
    };
    let points: Vec<[f64; 3]> = sketch
        .entities
        .values()
        .filter(|e| e.kind == "point")
        .filter_map(|e| e.points.first().and_then(|p| sketch.points.get(p)))
        .map(|p| sketch.plane.to_3d(p.x, p.y))
        .collect();
    if points.is_empty() {
        return fail(format!(
            "{name}: the sketch `{}` has no points; draw points in it (sketch.add_point)",
            sketch.name
        ));
    }
    let from = match text(f, "reference", "first_point").as_str() {
        "first_point" => points[0],
        "origin" => sketch.plane.origin,
        other => {
            return fail(format!(
                "{name}: `{other}` is not a reference (first_point or origin)"
            ));
        }
    };
    let mut out = Vec::new();
    if text(f, "reference", "first_point") == "origin" {
        out.push(Placement::Shift([0.0; 3]));
    }
    out.extend(points.iter().map(|p| Placement::Shift(sub(*p, from))));
    Ok(out)
}
