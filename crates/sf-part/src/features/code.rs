use super::Header;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, fail};
use crate::fields::{Fields, text};

/// A feature whose solid is what a script builds, rebuilt with the part whenever a parameter
/// moves. The script is in Rhai (`language`); code the old program wrote is in Python, which
/// is kept in the file and not run.
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    if text(f, "language", "") != "rhai" {
        return fail(format!(
            "{name} is code written in Python, which Norse ParaCAD does not run. Write it again in Rhai (feature.update with the new source), or ask script.legacy for the old one."
        ));
    }
    let Some(host) = crate::code_host() else {
        return fail(format!(
            "{name} is code, and there is nothing here to run it."
        ));
    };
    if !host.allows(&ctx.who) {
        return fail(format!(
            "{name} is code, and code does not run until this document is allowed (script.allow, or start the server with --allow-scripts)."
        ));
    }
    let operation = text(f, "operation", "new");
    let operation = Operation::parse(&operation)
        .ok_or_else(|| crate::FeatureError(format!("{name}: unknown operation '{operation}'")))?;
    let source = text(f, "source", "");
    let out = host
        .run(name, &source, &ctx.scope)
        .map_err(|e| crate::FeatureError(format!("{name}: {e}")))?;
    ctx.log
        .extend(out.log.into_iter().map(|l| format!("{name}: {l}")));
    let Some(shape) = out.shape else {
        return fail(format!(
            "{name} built nothing: call result(solid), or leave the solid in a variable called body"
        ));
    };
    ctx.apply(shape, operation, head.id, "", &text(f, "body_name", ""))
}
