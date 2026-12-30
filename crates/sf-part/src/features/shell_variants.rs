//! Shell: hollow a body out on the inside, the outside or both sides of its surface, with
//! some faces open and some given a wall of their own thickness.

use serde_json::Value;
use sf_kernel::ShellSide;
use sf_naming::RefSet;

use super::Header;
use super::modify::{find, naming, numbers_in, refs_of};
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, text};

fn thick_refs_of(f: &Fields) -> RefSet {
    let list = f.get("thick_refs").and_then(Value::as_array);
    RefSet::from_json(list.map_or(&[][..], Vec::as_slice))
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let thickness = ctx.evaluate(&text(f, "thickness", "2"), &format!("{name} thickness"))?;
    // a negative thickness has always meant the same as its size
    let thickness = thickness.abs();
    let side = match text(f, "direction", "inward").as_str() {
        "inward" => ShellSide::Inward,
        "outward" => ShellSide::Outward,
        "both" => ShellSide::Both,
        other => {
            return fail(format!(
                "{name}: unknown direction `{other}`; use inward, outward or both"
            ));
        }
    };
    let mut refs = refs_of(f);
    let picked = refs.clone();
    let (mut targets, lost) = find(ctx, head.id, name, &mut refs, &body, "face")?;
    // a face that only has the old number of one that is gone is not opened in its place, and
    // openings that are all gone do not quietly turn into a closed hollow
    if lost > 0 {
        let mut fits = Vec::new();
        for t in targets {
            for r in &picked.refs {
                if r.could_be(&t).map_err(naming)? {
                    fits.push(t);
                    break;
                }
            }
        }
        targets = fits;
        if targets.is_empty() {
            return fail(format!(
                "{name}: its open faces no longer exist - pick them again"
            ));
        }
    }
    let owner = ctx.require_body(name, targets.first())?;
    let open = numbers_in(ctx, name, owner, &targets, true)?;

    let mut own = Vec::new();
    let mut own_thickness = thickness;
    let mut thick_refs = thick_refs_of(f);
    if !thick_refs.is_empty() {
        own_thickness = ctx.evaluate(
            &text(f, "thick_thickness", "4"),
            &format!("{name} thickness of the chosen faces"),
        )?;
        if own_thickness <= 0.0 {
            return fail(format!(
                "{name}: the thickness of the chosen faces must be positive"
            ));
        }
        let (found, lost) = thick_refs.resolve_all(&body).map_err(naming)?;
        if lost.is_empty() {
            ctx.ref_updates.push(crate::RefUpdate {
                feature: head.id,
                pointer: "/thick_refs".to_owned(),
                value: Value::Array(thick_refs.to_json()),
            });
        } else {
            ctx.log.push(format!(
                "{name}: {} face(s) with their own thickness could not be found",
                lost.len()
            ));
        }
        own = numbers_in(ctx, name, owner, &found, true)?;
        if let Some(both) = own.iter().find(|n| open.contains(n)) {
            return fail(format!(
                "{name}: face {both} is both open and given a thickness - leave it in one list"
            ));
        }
    }
    let made = sf_kernel::shell_sided(
        &ctx.bodies[owner].shape,
        &open,
        thickness,
        side,
        &own,
        own_thickness,
    )
    .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = made;
    Ok(())
}
