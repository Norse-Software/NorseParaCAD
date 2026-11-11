use serde_json::Value;

use super::Header;
use super::primitive::operation;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, int, text};
use sf_kernel::sweeps::{Continuity, LoftOptions};

/// Blend between two or more sketch profiles, smooth to the chosen continuity, or along one or
/// two rails (the kernel's sweep of the sections along the first rail; see `sf_kernel::sweeps`).
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let sections: Vec<i64> = f
        .get("sections")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_i64().unwrap_or(0)).collect())
        .unwrap_or_default();
    let mut profiles = Vec::new();
    for id in &sections {
        let Some(sketch) = ctx.sketches.get(id) else {
            return fail(format!("{name}: one of its sections is missing"));
        };
        // a section with nothing closed in it says so without the feature's name,
        // as the old program's message did
        profiles.push(sf_profile::sketch_profile(sketch, None)?);
    }
    if profiles.len() < 2 {
        return fail(format!("{name}: pick at least two sections"));
    }
    let refs: Vec<&sf_kernel::Shape> = profiles.iter().collect();
    let solid = flag(f, "closed", true);
    let ruled = flag(f, "ruled", false);
    let wrap = |e: sf_kernel::KernelError| FeatureError(format!("{name}: {e}"));
    let rails = text(f, "rails", "none");
    let continuity = text(f, "continuity", "c2");
    let smoothing = flag(f, "smoothing", false);
    let tool = match rails.as_str() {
        "none" if continuity == "c2" && !smoothing => {
            sf_kernel::loft(&refs, solid, ruled).map_err(wrap)?
        }
        "none" => {
            let Some(c) = Continuity::parse(&continuity) else {
                return fail(format!(
                    "{name}: unknown continuity `{continuity}`; use c2, c1 or c0"
                ));
            };
            let options = LoftOptions {
                solid,
                ruled,
                continuity: c,
                smoothing,
                ..LoftOptions::default()
            };
            sf_kernel::sweeps::loft_with(&refs, options).map_err(wrap)?
        }
        "one" | "two" => {
            if ruled {
                return fail(format!(
                    "{name}: a loft along rails follows the rails between the sections, so it cannot also be straight between them; untick straight"
                ));
            }
            let rail = |key: &str, which: &str, ctx: &BuildContext| -> Built<sf_kernel::Shape> {
                let id = int(f, key, 0);
                if id == 0 {
                    return fail(format!("{name}: pick the sketch of the {which} rail"));
                }
                if sections.contains(&id) {
                    return fail(format!(
                        "{name}: the {which} rail is one of the sections; draw the rail in a sketch of its own"
                    ));
                }
                ctx.path_wire(id, name)
            };
            let r1 = rail("rail1", "first", ctx)?;
            let r2 = if rails == "two" {
                Some(rail("rail2", "second", ctx)?)
            } else {
                None
            };
            sf_kernel::sweeps::rail_loft(&refs, &r1, r2.as_ref(), solid).map_err(wrap)?
        }
        other => {
            return fail(format!(
                "{name}: unknown rails `{other}`; use none, one or two"
            ));
        }
    };
    ctx.apply(
        tool,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}
