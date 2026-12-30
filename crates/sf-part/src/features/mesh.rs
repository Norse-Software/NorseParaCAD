//! A reference mesh: the feature says how the mesh stands in the part. Its triangles are kept in
//! the document and are put to it after the rebuild (`crate::meshref`), so nothing here is slow.

use sf_io::exportfmt::ThreeMfUnit;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::{Fields, text};
use crate::meshref::{MeshBody, Placing, Rest};

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    // `file` (and nothing) is what the file says; an STL or OBJ says nothing: millimetres
    let word = match text(f, "unit", "file").as_str() {
        "file" | "" => text(f, "file_unit", "mm"),
        given => given.to_owned(),
    };
    let Some(unit) = ThreeMfUnit::parse(&word) else {
        return fail(format!(
            "{name}: `{word}` is not a unit; use file, mm, cm, m, inch, foot or micron"
        ));
    };
    let scale = ctx.evaluate(&text(f, "scale", "1"), &format!("{name}: scale"))?;
    if !(scale.is_finite() && scale > 0.0) {
        return fail(format!("{name}: the scale must be above zero"));
    }
    let three = |ctx: &BuildContext, keys: [&str; 3]| -> Built<[f64; 3]> {
        let mut out = [0.0; 3];
        for (slot, key) in out.iter_mut().zip(keys) {
            let v = ctx.evaluate(&text(f, key, "0"), &format!("{name}: {key}"))?;
            if !v.is_finite() {
                return fail(format!("{name}: `{key}` is not a number"));
            }
            *slot = v;
        }
        Ok(out)
    };
    let shift = three(ctx, ["dx", "dy", "dz"])?;
    let turn_deg = three(ctx, ["rx", "ry", "rz"])?;
    let rest = match text(f, "place", "as_is").as_str() {
        "as_is" | "" => Rest::AsIs,
        "centre" => Rest::Centre,
        "ground" => Rest::Ground,
        other => {
            return fail(format!(
                "{name}: unknown place `{other}`; use as_is, centre or ground"
            ));
        }
    };
    ctx.meshes.push(MeshBody::new(
        head.id,
        name,
        text(f, "mesh", ""),
        Placing {
            factor: unit.mm() * scale,
            turn_deg,
            rest,
            shift,
        },
    ));
    Ok(())
}
