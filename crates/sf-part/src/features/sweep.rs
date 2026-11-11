use super::Header;
use super::primitive::operation;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, int, text};
use crate::profiles::{ProfileSelection, resolve_profile};

/// Drag a profile along a path drawn in another sketch.
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let path_id = int(f, "path_id", 0);
    let profiles = ProfileSelection::from_json(f.get("profiles"));
    if profiles.sketch_ids().contains(&path_id) {
        return fail(format!(
            "{name}: the path must be a different sketch from the profile"
        ));
    }
    let (profile, _plane) = resolve_profile(ctx, &profiles, name, int(f, "sketch_id", 0))?;
    let wrap = |e: sf_kernel::KernelError| FeatureError(format!("{name}: {e}"));
    let path = ctx.path_wire(path_id, name)?;
    let tool = sf_kernel::sweep(&profile, &path).map_err(wrap)?;
    ctx.apply(
        tool,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}
