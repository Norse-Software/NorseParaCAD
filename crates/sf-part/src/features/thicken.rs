//! Thicken: a slab of material on one side of a flat face, or both.

use sf_kernel::Shape;

use super::Header;
use super::modify::picked_faces;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};

/// The slab on a flat face: `from` to `to` along the face's outward normal.
fn slab(name: &str, face: &Shape, from: f64, to: f64) -> Built<Shape> {
    let flat = face
        .face_plane()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    if flat.is_none() {
        return fail(format!(
            "{name}: only flat faces can be thickened; this one is curved"
        ));
    }
    let n =
        sf_kernel::face_outward_normal(face).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let start = if from == 0.0 {
        face.clone()
    } else {
        sf_kernel::translate(face, n.map(|c| c * from))?
    };
    Ok(sf_kernel::extrude(&start, n, to - from)?)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let t = ctx.evaluate(&text(f, "thickness", "2"), &format!("{name} thickness"))?;
    if t <= 0.0 {
        return fail(format!("{name}: the thickness must be positive, not {t}"));
    }
    let (from, to) = match text(f, "direction", "outward").as_str() {
        "outward" => (0.0, t),
        "inward" => (-t, 0.0),
        "both" => (-t / 2.0, t / 2.0),
        other => {
            return fail(format!(
                "{name}: unknown direction `{other}`; use outward, inward or both"
            ));
        }
    };
    let op_text = text(f, "operation", "new");
    let Some(op) = Operation::parse(&op_text) else {
        return fail(format!(
            "{name}: unknown operation `{op_text}`; use new, join, cut or intersect"
        ));
    };
    let (owner, _, faces) = picked_faces(head, f, ctx)?;
    let target = ctx.bodies[owner].name.clone();
    // all slabs first: a face that cannot be thickened stops the feature before anything changes
    let slabs = faces
        .iter()
        .map(|face| slab(name, face, from, to))
        .collect::<Built<Vec<_>>>()?;
    for tool in slabs {
        ctx.apply(tool, op, head.id, &target, "")?;
    }
    Ok(())
}
