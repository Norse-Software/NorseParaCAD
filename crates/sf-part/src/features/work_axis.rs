//! A work axis: a construction line made from two points, an edge, a round face, two planes or a
//! face and a point. Later features use it by name (a plane at an angle about it, a circular
//! pattern round it, a work point where it meets a plane).

use sf_kernel::{EdgeKind, SurfaceGeometry};

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};
use crate::workgeo::{
    WorkAxis, cross, dot, named_plane, point, point_field, present, rebind, sub, unit,
};

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let axis = match text(f, "mode", "two_points").as_str() {
        "two_points" => {
            let a = point_field(ctx, f, "from", &format!("{name}: the first point"))?;
            let b = point_field(ctx, f, "to", &format!("{name}: the second point"))?;
            let Some(dir) = unit(sub(b, a)) else {
                return fail(format!(
                    "{name}: the two points are the same point, so they do not give a direction"
                ));
            };
            WorkAxis { origin: a, dir }
        }
        "edge" => {
            let edge = rebind(head, f, ctx, "edge_ref", "its edge")?;
            let g = edge
                .edge_geometry()
                .map_err(|e| FeatureError(format!("{name}: {e}")))?;
            match g.kind {
                EdgeKind::Line => {
                    let Some(dir) = unit(sub(g.last, g.first)) else {
                        return fail(format!("{name}: that edge has no length"));
                    };
                    WorkAxis {
                        origin: g.first,
                        dir,
                    }
                }
                // the axis of a circle runs through its centre, square to it
                EdgeKind::Circle => WorkAxis {
                    origin: g.centre,
                    dir: unit(g.axis).unwrap_or([0.0, 0.0, 1.0]),
                },
                EdgeKind::Other => {
                    return fail(format!(
                        "{name}: that edge is neither straight nor a circle, so it has no axis; pick a straight or a circular edge"
                    ));
                }
            }
        }
        "cylinder" => {
            let face = rebind(head, f, ctx, "face_ref", "its face")?;
            match face
                .surface_geometry()
                .map_err(|e| FeatureError(format!("{name}: {e}")))?
            {
                SurfaceGeometry::Cylinder { origin, axis, .. }
                | SurfaceGeometry::Cone { origin, axis, .. }
                | SurfaceGeometry::Torus {
                    centre: origin,
                    axis,
                    ..
                } => WorkAxis {
                    origin,
                    dir: unit(axis).unwrap_or([0.0, 0.0, 1.0]),
                },
                _ => {
                    return fail(format!(
                        "{name}: that face is not round (a cylinder, cone or torus), so it has no axis"
                    ));
                }
            }
        }
        "planes" => {
            let n1 = text(f, "plane1", "");
            let n2 = text(f, "plane2", "");
            if n1.is_empty() || n2.is_empty() {
                return fail(format!("{name}: name the two planes, plane1 and plane2"));
            }
            let p1 = named_plane(ctx, &n1, &format!("{name}: plane1"))?;
            let p2 = named_plane(ctx, &n2, &format!("{name}: plane2"))?;
            let d = cross(p1.normal, p2.normal);
            let Some(dir) = unit(d) else {
                return fail(format!(
                    "{name}: the planes {n1} and {n2} are parallel, so they do not meet in a line"
                ));
            };
            // the point of the line nearest the world origin:
            // a . n1 = c1, a . n2 = c2, a . d = 0
            let c1 = dot(p1.origin, p1.normal);
            let c2 = dot(p2.origin, p2.normal);
            let dd = dot(d, d);
            let a =
                [0, 1, 2].map(|i| (c1 * cross(p2.normal, d)[i] + c2 * cross(d, p1.normal)[i]) / dd);
            WorkAxis { origin: a, dir }
        }
        "face_normal" => {
            let face = rebind(head, f, ctx, "face_ref", "its face")?;
            let near = match present(f, "at") {
                Some(v) => point(ctx, v, &format!("{name}: the point"))?,
                None => face
                    .interior_point()
                    .map_err(|e| FeatureError(format!("{name}: {e}")))?
                    .unwrap_or([0.0; 3]),
            };
            let hit = face
                .face_project(near)
                .map_err(|e| FeatureError(format!("{name}: {e}")))?;
            let at = face
                .face_eval(hit.u, hit.v)
                .map_err(|e| FeatureError(format!("{name}: {e}")))?;
            WorkAxis {
                origin: at.point,
                dir: unit(at.normal).unwrap_or([0.0, 0.0, 1.0]),
            }
        }
        other => {
            return fail(format!(
                "{name}: `{other}` is not a way to make an axis (two_points, edge, cylinder, planes or face_normal)"
            ));
        }
    };
    ctx.work.axes.insert(name.to_owned(), axis);
    Ok(())
}
