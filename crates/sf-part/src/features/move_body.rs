use super::Header;
use crate::context::BuildContext;
use crate::error::Built;
use crate::fields::{Fields, text};

/// Turn about the world axes, then shift: the whole part, as one body.
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let body = ctx.require_shape(head.name)?;
    let read = |keys: [&str; 3]| -> Built<[f64; 3]> {
        let mut out = [0.0; 3];
        for (slot, key) in out.iter_mut().zip(keys) {
            *slot = ctx.evaluate(&text(f, key, "0"), head.name)?;
        }
        Ok(out)
    };
    let d = read(["dx", "dy", "dz"])?;
    let r = read(["rx", "ry", "rz"])?;

    let mut shape = body;
    for (angle, axis) in r
        .into_iter()
        .zip([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    {
        if angle.abs() > 1e-9 {
            shape = sf_kernel::rotate(&shape, [0.0; 3], axis, angle)?;
        }
    }
    if d.iter().any(|v| v.abs() > 1e-9) {
        shape = sf_kernel::translate(&shape, d)?;
    }
    ctx.set_shape(Some(shape));
    Ok(())
}
