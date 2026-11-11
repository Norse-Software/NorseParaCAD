use super::Header;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, fail};
use crate::fields::{Fields, flag, text};

pub(super) fn operation(head: &Header, f: &Fields) -> Built<Operation> {
    let text = text(f, "operation", "join");
    Operation::parse(&text)
        .ok_or_else(|| crate::FeatureError(format!("{}: unknown operation '{text}'", head.name)))
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let size = format!("{} size", head.name);
    let a = ctx.evaluate(&text(f, "a", "40"), &size)?;
    let b = ctx.evaluate(&text(f, "b", "30"), &size)?;
    let c = ctx.evaluate(&text(f, "c", "20"), &size)?;
    let mut o = [0.0; 3];
    let origin = f.get("origin").and_then(|v| v.as_array());
    for (i, slot) in o.iter_mut().enumerate() {
        let source = origin
            .and_then(|a| a.get(i))
            .map_or_else(|| "0".to_owned(), sf_core::params::py_str);
        *slot = ctx.evaluate(&source, &format!("{} origin", head.name))?;
    }
    let centred = flag(f, "centred", false);
    let z = [0.0, 0.0, 1.0];

    let kind = text(f, "kind", "box");
    let tool = match kind.as_str() {
        "box" => sf_kernel::box_shape(a, b, c, o, centred)?,
        "cylinder" => {
            let org = [o[0], o[1], o[2] - if centred { b / 2.0 } else { 0.0 }];
            sf_kernel::cylinder(a, b, org, z)?
        }
        "sphere" => sf_kernel::sphere(a, o)?,
        "cone" => sf_kernel::cone(a, b, c, o, z)?,
        "torus" => sf_kernel::torus(a, b, o, z)?,
        other => return fail(format!("{}: unknown primitive '{other}'", head.name)),
    };
    ctx.apply(
        tool,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}
