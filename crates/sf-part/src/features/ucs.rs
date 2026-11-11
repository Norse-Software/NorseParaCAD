//! A user coordinate system: an origin and the directions of X and Y. It is kept with its three
//! planes (`<name> XY`, `<name> XZ`, `<name> YZ`), so a sketch can be drawn on them, and a
//! pattern can take its directions and its centre from it.

use serde_json::json;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::Fields;
use crate::workgeo::{Ucs, point, present, vector};

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let origin = match present(f, "origin") {
        Some(v) => point(ctx, v, &format!("{name} origin"))?,
        None => [0.0; 3],
    };
    let x = vector(
        ctx,
        present(f, "x_dir").unwrap_or(&json!(["1", "0", "0"])),
        &format!("{name} X direction"),
    )?;
    let y = vector(
        ctx,
        present(f, "y_dir").unwrap_or(&json!(["0", "1", "0"])),
        &format!("{name} Y direction"),
    )?;
    let Some(ucs) = Ucs::from_dirs(origin, x, y) else {
        return fail(format!(
            "{name}: the X and Y directions are zero or point along the same line, so they do not make a coordinate system"
        ));
    };
    for plane in ucs.planes(name) {
        ctx.planes.insert(plane.name.clone(), plane);
    }
    ctx.work.ucs.insert(name.to_owned(), ucs);
    Ok(())
}
