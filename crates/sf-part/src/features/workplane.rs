use sf_sketch::Plane;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::{Fields, flag, text};
use crate::planes::{plane_from_face, rotate_plane, standard_planes};

/// The plane the offset is measured from: a named plane, or a flat model face.
fn base_plane(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built<Plane> {
    let name = head.name;
    if let Some(r) = f.get("face_ref").filter(|v| !v.is_null()) {
        let Some(body) = ctx.shape() else {
            return fail(format!("{name}: needs a body to sit on"));
        };
        let mut reference = sf_naming::ShapeRef::from_json(r);
        let found = reference
            .rebind(&body)
            .map_err(|e| crate::FeatureError(format!("{name}: {e}")))?;
        let Some(face) = found else {
            return fail(format!("{name}: its face no longer exists"));
        };
        if reference.resolved {
            ctx.ref_updates.push(crate::RefUpdate {
                feature: head.id,
                pointer: "/face_ref".to_owned(),
                value: reference.to_json(),
            });
        } else {
            // a fallback match keeps the tree building, but a plane in the wrong place is
            // easy to miss, so say so
            ctx.log.push(format!(
                "{name}: could not find its original face, so it fell back to another one - check the plane"
            ));
        }
        return plane_from_face(&face)
            .map_or_else(|| fail(format!("{name}: that face is not flat")), Ok);
    }
    let base = text(f, "base", "XY");
    Ok(ctx
        .planes
        .get(&base)
        .cloned()
        .unwrap_or_else(|| standard_planes()["XY"].clone()))
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let kind = text(f, "kind", "offset");
    if kind != "offset" {
        return super::plane_ex::build(&kind, head, f, ctx);
    }
    let base = base_plane(head, f, ctx)?;
    let mut d = ctx.evaluate(&text(f, "offset", "10"), &format!("{} offset", head.name))?;
    let angle = ctx.evaluate(&text(f, "angle", "0"), &format!("{} angle", head.name))?;
    if flag(f, "flip", false) {
        d = -d;
    }
    let n = base.normal;
    let origin = [0, 1, 2].map(|i| base.origin[i] + n[i] * d);
    let mut plane = Plane::new(origin, base.normal, base.xdir, head.name)
        .map_err(|e| crate::FeatureError(format!("{}: {e}", head.name)))?;
    if angle.abs() > 1e-9 {
        plane = rotate_plane(&plane, base.xdir, angle).unwrap_or(plane);
    }
    ctx.planes.insert(head.name.to_owned(), plane);
    Ok(())
}
