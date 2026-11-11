//! More ways to make a work plane than an offset: through three points, at an angle to another
//! plane about an axis or an edge, tangent to a round face, and halfway between two planes.
//! They are the `kind` of the same Work Plane feature.

use sf_kernel::{EdgeKind, SurfaceGeometry};
use sf_sketch::Plane;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};
use crate::planes::plane_from_face;
use crate::workgeo::{
    add, cross, dot, named_axis, named_plane, number, point, point_field, present, rebind, scale,
    sub, turn, unit,
};

fn wrap(name: &str, e: impl std::fmt::Display) -> FeatureError {
    FeatureError(format!("{name}: {e}"))
}

pub(super) fn build(kind: &str, head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let plane = match kind {
        "three_points" => three_points(head, f, ctx)?,
        "angle" => angled(head, f, ctx)?,
        "tangent" => tangent(head, f, ctx)?,
        "midplane" => midplane(head, f, ctx)?,
        other => {
            return fail(format!(
                "{name}: `{other}` is not a kind of plane (offset, three_points, angle, tangent or midplane)"
            ));
        }
    };
    ctx.planes.insert(name.to_owned(), plane);
    Ok(())
}

fn three_points(head: &Header, f: &Fields, ctx: &BuildContext) -> Built<Plane> {
    let name = head.name;
    let a = point_field(ctx, f, "p1", &format!("{name}: the first point"))?;
    let b = point_field(ctx, f, "p2", &format!("{name}: the second point"))?;
    let c = point_field(ctx, f, "p3", &format!("{name}: the third point"))?;
    let n = cross(sub(b, a), sub(c, a));
    if unit(n).is_none() {
        return fail(format!(
            "{name}: the three points lie on one line (or two are the same), so they do not make a plane"
        ));
    }
    Plane::new(a, n, sub(b, a), name).map_err(|e| wrap(name, e))
}

/// The plane it is turned from: a named plane, or a flat face.
fn start_plane(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built<Plane> {
    let name = head.name;
    if present(f, "face_ref").is_some() {
        let face = rebind(head, f, ctx, "face_ref", "its face")?;
        return plane_from_face(&face)
            .map_or_else(|| fail(format!("{name}: that face is not flat")), Ok);
    }
    named_plane(
        ctx,
        &text(f, "base", "XY"),
        &format!("{name}: the plane to turn"),
    )
}

fn angled(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built<Plane> {
    let name = head.name;
    let base = start_plane(head, f, ctx)?;
    let angle = match present(f, "angle") {
        Some(v) => number(ctx, v, &format!("{name} angle"))?,
        None => 0.0,
    };
    // the line it is turned about: an edge, a named axis, else the base plane's own X axis
    let (pivot, dir) = if present(f, "about_ref").is_some() {
        let edge = rebind(head, f, ctx, "about_ref", "its edge")?;
        let g = edge.edge_geometry().map_err(|e| wrap(name, e))?;
        match g.kind {
            EdgeKind::Line => (g.first, unit(sub(g.last, g.first))),
            EdgeKind::Circle => (g.centre, unit(g.axis)),
            EdgeKind::Other => {
                return fail(format!(
                    "{name}: the edge to turn about is neither straight nor a circle"
                ));
            }
        }
    } else if !text(f, "about_axis", "").is_empty() {
        let a = named_axis(
            ctx,
            &text(f, "about_axis", ""),
            &format!("{name}: the axis"),
        )?;
        (a.origin, Some(a.dir))
    } else {
        (base.origin, Some(base.xdir))
    };
    let Some(dir) = dir else {
        return fail(format!("{name}: the axis to turn about has no direction"));
    };
    let moved = add(pivot, turn(sub(base.origin, pivot), dir, angle));
    let sign = if flag(f, "flip", false) { -1.0 } else { 1.0 };
    Plane::new(
        moved,
        scale(turn(base.normal, dir, angle), sign),
        turn(base.xdir, dir, angle),
        name,
    )
    .map_err(|e| wrap(name, e))
}

fn tangent(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built<Plane> {
    let name = head.name;
    let face = rebind(head, f, ctx, "face_ref", "its face")?;
    let SurfaceGeometry::Cylinder {
        origin,
        axis,
        radius,
    } = face.surface_geometry().map_err(|e| wrap(name, e))?
    else {
        return fail(format!(
            "{name}: that face is not a cylinder, so no plane can touch it along a line; pick a round face"
        ));
    };
    let Some(axis) = unit(axis) else {
        return fail(format!("{name}: the cylinder has no axis"));
    };
    let near = match present(f, "at") {
        Some(v) => point(ctx, v, &format!("{name}: the place"))?,
        None => face
            .interior_point()
            .map_err(|e| wrap(name, e))?
            .unwrap_or(origin),
    };
    let rel = sub(near, origin);
    let along = dot(rel, axis);
    let radial = sub(rel, scale(axis, along));
    let Some(out) = unit(radial) else {
        return fail(format!(
            "{name}: the place is on the axis of the cylinder, so there is no side to touch; give a place off the axis"
        ));
    };
    let touch = add(add(origin, scale(axis, along)), scale(out, radius));
    Plane::new(touch, out, axis, name).map_err(|e| wrap(name, e))
}

fn midplane(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built<Plane> {
    let name = head.name;
    let first = if present(f, "face_ref").is_some() {
        let face = rebind(head, f, ctx, "face_ref", "its first face")?;
        plane_from_face(&face)
            .map_or_else(|| fail(format!("{name}: the first face is not flat")), Ok)?
    } else {
        named_plane(
            ctx,
            &text(f, "plane1", ""),
            &format!("{name}: the first plane"),
        )?
    };
    let second = if present(f, "face2_ref").is_some() {
        let face = rebind(head, f, ctx, "face2_ref", "its second face")?;
        plane_from_face(&face)
            .map_or_else(|| fail(format!("{name}: the second face is not flat")), Ok)?
    } else {
        named_plane(
            ctx,
            &text(f, "plane2", ""),
            &format!("{name}: the second plane"),
        )?
    };
    let (n1, n2) = (first.normal, second.normal);
    let along = dot(n1, n2);
    if along.abs() > 1.0 - 1e-9 {
        // parallel: halfway between them
        let gap = dot(sub(second.origin, first.origin), n1);
        if gap.abs() < 1e-9 {
            return fail(format!(
                "{name}: the two planes are the same plane, so there is no plane between them"
            ));
        }
        return Plane::new(
            add(first.origin, scale(n1, gap / 2.0)),
            n1,
            first.xdir,
            name,
        )
        .map_err(|e| wrap(name, e));
    }
    // they meet in a line: the plane that splits the angle between the sides the normals point to
    let d = cross(n1, n2);
    let dd = dot(d, d);
    let c1 = dot(first.origin, n1);
    let c2 = dot(second.origin, n2);
    let on_line = [0, 1, 2].map(|i| (c1 * cross(n2, d)[i] + c2 * cross(d, n1)[i]) / dd);
    let Some(bisector) = unit(add(n1, n2)) else {
        return fail(format!(
            "{name}: the planes face opposite ways along one line"
        ));
    };
    Plane::new(on_line, bisector, d, name).map_err(|e| wrap(name, e))
}
