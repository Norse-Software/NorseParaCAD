use super::Header;
use super::primitive::operation;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, int, text};
use crate::profiles::{ProfileSelection, resolve_profile};
use sf_kernel::sweeps::SweepGuide;

/// Drag a profile along a path drawn in another sketch, plainly, twisted evenly (`twist`, degrees)
/// or turned (and sized) by a guide curve (`guide_id`, `guide_mode`).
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
    let guide_id = int(f, "guide_id", 0);
    let twisted = f.get("twist").is_some_and(|v| !v.is_null());
    let tool = if guide_id != 0 {
        if twisted {
            return fail(format!(
                "{name}: it is turned either by a twist or by a guide curve, not both; leave one out"
            ));
        }
        if guide_id == path_id || profiles.sketch_ids().contains(&guide_id) {
            return fail(format!(
                "{name}: the guide must be a sketch of its own, not the path or the profile"
            ));
        }
        let guide = ctx.path_wire(guide_id, name)?;
        let how = match f
            .get("guide_mode")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("orient")
        {
            "orient" => SweepGuide::Orient(&guide),
            "scale" => SweepGuide::Scale(&guide),
            other => {
                return fail(format!(
                    "{name}: unknown guide_mode `{other}`; use orient or scale"
                ));
            }
        };
        sf_kernel::sweeps::guided_sweep(&profile, &path, how).map_err(wrap)?
    } else if twisted {
        let degrees = ctx.evaluate(&text(f, "twist", "0"), &format!("{name} twist"))?;
        if degrees.is_nan() || degrees.abs() > 3600.0 {
            return fail(format!(
                "{name}: the twist is {degrees} degrees; give at most 3600 (ten turns) either way"
            ));
        }
        sf_kernel::sweeps::guided_sweep(&profile, &path, SweepGuide::Twist(degrees.to_radians()))
            .map_err(wrap)?
    } else {
        sf_kernel::sweep(&profile, &path).map_err(wrap)?
    };
    ctx.apply(
        tool,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}
