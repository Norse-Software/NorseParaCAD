//! A work point: a construction point at the end or the middle of an edge, on an edge at a
//! distance from its start, where an axis meets a plane, or at typed coordinates. Later
//! features use it by name (the corner of a plane through three points, the end of an axis).

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::{Fields, flag, text};
use crate::workgeo::{
    add, dot, edge_path, named_axis, named_plane, number, present, rebind, scale, sub, vector,
};

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let at = match text(f, "mode", "vertex").as_str() {
        "vertex" => {
            let edge = rebind(head, f, ctx, "edge_ref", "its edge")?;
            let path = edge_path(&edge, name)?;
            match text(f, "end", "start").as_str() {
                "start" => path.start(),
                "end" => path.at(path.length()).0,
                other => {
                    return fail(format!(
                        "{name}: `{other}` is not an end of an edge (start or end)"
                    ));
                }
            }
        }
        "midpoint" => {
            let edge = rebind(head, f, ctx, "edge_ref", "its edge")?;
            let path = edge_path(&edge, name)?;
            path.at(path.length() / 2.0).0
        }
        "on_edge" => {
            let edge = rebind(head, f, ctx, "edge_ref", "its edge")?;
            let path = edge_path(&edge, name)?;
            let d = match present(f, "distance") {
                Some(v) => number(ctx, v, &format!("{name} distance"))?,
                None => 0.0,
            };
            let length = path.length();
            if d < -1e-9 || d > length + 1e-9 {
                return fail(format!(
                    "{name}: a distance of {d:.3} does not fit on the edge, which is {length:.3} long"
                ));
            }
            let s = if flag(f, "from_end", false) {
                length - d
            } else {
                d
            };
            path.at(s).0
        }
        "axis_plane" => {
            let axis = named_axis(ctx, &text(f, "axis", "Z"), &format!("{name}: the axis"))?;
            let plane = named_plane(ctx, &text(f, "plane", "XY"), &format!("{name}: the plane"))?;
            let along = dot(axis.dir, plane.normal);
            if along.abs() < 1e-9 {
                return fail(format!(
                    "{name}: the axis is parallel to the plane, so it never meets it"
                ));
            }
            let t = dot(sub(plane.origin, axis.origin), plane.normal) / along;
            add(axis.origin, scale(axis.dir, t))
        }
        "xyz" => match present(f, "xyz") {
            Some(v) => vector(ctx, v, &format!("{name} position"))?,
            None => return fail(format!("{name}: give the position, x, y and z")),
        },
        other => {
            return fail(format!(
                "{name}: `{other}` is not a way to make a point (vertex, midpoint, on_edge, axis_plane or xyz)"
            ));
        }
    };
    ctx.work.points.insert(name.to_owned(), at);
    Ok(())
}
