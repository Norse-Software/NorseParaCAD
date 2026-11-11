use serde_json::Value;
use sf_kernel::{BoolOp, Shape};
use sf_sketch::Plane;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::{Fields, text};
use crate::planes::standard_planes;

fn reflect(shape: &Shape, plane: &Plane) -> Built<Shape> {
    Ok(sf_kernel::mirror(
        shape,
        plane.origin,
        plane.normal,
        plane.xdir,
    )?)
}

/// Copy the whole body, or the solids of chosen features, across a plane.
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let plane = ctx
        .planes
        .get(&text(f, "plane", "XY"))
        .cloned()
        .unwrap_or_else(|| standard_planes()["XY"].clone());

    if text(f, "scope", "body") == "body" {
        let joined = sf_kernel::boolean(&body, &reflect(&body, &plane)?, BoolOp::Join)?;
        ctx.set_shape(Some(joined));
        return Ok(());
    }

    let parents: Vec<i64> = f
        .get("parents")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_i64().unwrap_or(0)).collect())
        .unwrap_or_default();
    let mut applied = false;
    for id in parents {
        let Some((tool, op)) = ctx.tools.get(&id).cloned() else {
            continue;
        };
        let op = op.replay_op();
        let current = ctx.shape();
        let Some(current) = current else { break };
        let result = sf_kernel::boolean(&current, &reflect(&tool, &plane)?, op)?;
        ctx.set_shape(Some(result));
        applied = true;
    }
    if !applied {
        return fail(format!("{name}: no source features to mirror"));
    }
    Ok(())
}
