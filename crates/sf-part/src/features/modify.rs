//! Features that change a body where it was pointed at: round or cut its edges,
//! hollow it out. They find their edges and faces again after every rebuild by the
//! references they keep (see `sf-naming`), so an earlier change that moves or
//! resizes the part does not send them to other edges.

use serde_json::Value;
use sf_kernel::Shape;
use sf_naming::RefSet;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};

pub(super) fn refs_of(f: &Fields) -> RefSet {
    let list = f.get("refs").and_then(Value::as_array);
    RefSet::from_json(list.map_or(&[][..], Vec::as_slice))
}

pub(super) fn naming(e: sf_kernel::KernelError) -> FeatureError {
    FeatureError(e.0)
}

/// The numbers, in the list of the body's own faces or edges, of the picked ones.
/// Those in another body are left out and counted in the log.
pub(super) fn numbers_in(
    ctx: &mut BuildContext,
    what: &str,
    owner: usize,
    picked: &[Shape],
    faces: bool,
) -> Built<Vec<usize>> {
    let shape = &ctx.bodies[owner].shape;
    let pool = if faces { shape.faces() } else { shape.edges() }.map_err(naming)?;
    let numbers: Vec<usize> = picked
        .iter()
        .filter_map(|p| pool.iter().position(|c| c.same_as(p)))
        .collect();
    let left_out = picked.len() - numbers.len();
    if left_out > 0 {
        let noun = if faces { "face" } else { "edge" };
        ctx.log.push(format!(
            "{what}: {left_out} {noun}(s) belong to another body and were left out"
        ));
    }
    Ok(numbers)
}

/// Find the edges or faces a feature points at. The references that were lost or
/// not sure are noted in the log.
pub(super) fn find(
    ctx: &mut BuildContext,
    id: i64,
    what: &str,
    refs: &mut RefSet,
    body: &Shape,
    noun: &str,
) -> Built<(Vec<Shape>, usize)> {
    let (found, lost) = refs.resolve_all(body).map_err(naming)?;
    if lost.is_empty() && !refs.is_empty() {
        // found with confidence: remember where they are now, so the next change starts there
        ctx.ref_updates.push(crate::RefUpdate {
            feature: id,
            pointer: "/refs".to_owned(),
            value: Value::Array(refs.to_json()),
        });
    }
    if !lost.is_empty() {
        ctx.log.push(format!(
            "{what}: {} {noun}(s) could not be found",
            lost.len()
        ));
    }
    Ok((found, lost.len()))
}

/// Rounds or cuts the edges (by number) of a body by an amount.
type MakeEdges<'a> = dyn Fn(&Shape, &[usize], f64) -> Result<Shape, sf_kernel::KernelError> + 'a;

/// What differs between a fillet and a chamfer.
struct EdgeWork<'a> {
    /// The field holding the size, its default, and what it is called in a message.
    key: &'static str,
    default: &'static str,
    word: &'static str,
    make: &'a MakeEdges<'a>,
    /// A fillet whose edges are all gone says so; a chamfer says no edges were selected.
    says_gone: bool,
}

fn edges_feature(head: &Header, f: &Fields, ctx: &mut BuildContext, work: &EdgeWork<'_>) -> Built {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let amount = ctx.evaluate(
        &text(f, work.key, work.default),
        &format!("{name} {}", work.word),
    )?;

    let (owner, numbers) = if flag(f, "all_edges", false) {
        let owner = ctx.require_body(name, None)?;
        let n = ctx.bodies[owner].shape.edges().map_err(naming)?.len();
        (owner, (0..n).collect::<Vec<_>>())
    } else {
        let mut refs = refs_of(f);
        let (targets, lost) = find(ctx, head.id, name, &mut refs, &body, "edge")?;
        if lost > 0 && targets.is_empty() && work.says_gone {
            return fail(format!("{name}: its edges no longer exist"));
        }
        if targets.is_empty() {
            return fail(format!("{name}: no edges selected"));
        }
        let owner = ctx.require_body(name, Some(&targets[0]))?;
        let numbers = numbers_in(ctx, name, owner, &targets, false)?;
        (owner, numbers)
    };
    if numbers.is_empty() {
        return fail(format!("{name}: no edges selected"));
    }
    let made = (work.make)(&ctx.bodies[owner].shape, &numbers, amount)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.bodies[owner].shape = made;
    Ok(())
}

/// A size given as an optional field: `None` when it is left out or null.
fn optional(f: &Fields, ctx: &BuildContext, key: &str, what: &str) -> Built<Option<f64>> {
    match f.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => ctx.evaluate(&text(f, key, "0"), what).map(Some),
    }
}

pub(super) fn fillet(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let end = optional(f, ctx, "radius_end", &format!("{name} end radius"))?;
    let constant = |s: &Shape, e: &[usize], r: f64| sf_kernel::fillet(s, e, r);
    let variable =
        |s: &Shape, e: &[usize], r: f64| sf_kernel::fillet_variable(s, e, r, end.unwrap_or(r));
    let work = EdgeWork {
        key: "radius",
        default: "2",
        word: "radius",
        make: if end.is_some() { &variable } else { &constant },
        says_gone: true,
    };
    edges_feature(head, f, ctx, &work)
}

pub(super) fn chamfer(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let mode = text(f, "mode", "equal");
    let flip = flag(f, "flip", false);
    let second = optional(f, ctx, "distance2", &format!("{name} second distance"))?;
    let angle = optional(f, ctx, "angle", &format!("{name} angle"))?;
    let equal = |s: &Shape, e: &[usize], d: f64| sf_kernel::chamfer(s, e, d);
    let two = |s: &Shape, e: &[usize], d: f64| {
        let sides = sf_kernel::ChamferSides::TwoDistances {
            first: d,
            second: second.unwrap_or(d),
        };
        sf_kernel::chamfer_sides(s, e, sides, flip)
    };
    let with_angle = |s: &Shape, e: &[usize], d: f64| {
        let sides = sf_kernel::ChamferSides::DistanceAngle {
            distance: d,
            angle_deg: angle.unwrap_or(45.0),
        };
        sf_kernel::chamfer_sides(s, e, sides, flip)
    };
    let make: &MakeEdges<'_> = match mode.as_str() {
        "equal" => &equal,
        "two_distances" => {
            if second.is_none() {
                return fail(format!("{name}: mode two_distances needs `distance2`"));
            }
            &two
        }
        "distance_angle" => {
            if angle.is_none() {
                return fail(format!("{name}: mode distance_angle needs `angle`"));
            }
            &with_angle
        }
        other => {
            return fail(format!(
                "{name}: unknown chamfer mode `{other}`; use equal, two_distances or distance_angle"
            ));
        }
    };
    let work = EdgeWork {
        key: "distance",
        default: "1",
        word: "distance",
        make,
        says_gone: false,
    };
    edges_feature(head, f, ctx, &work)
}

/// The body that holds the picked faces, the faces' numbers in it and the faces themselves.
/// With none found it says so, so a feature never works on nothing.
pub(super) fn picked_faces(
    head: &Header,
    f: &Fields,
    ctx: &mut BuildContext,
) -> Built<(usize, Vec<usize>, Vec<Shape>)> {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let mut refs = refs_of(f);
    let (targets, lost) = find(ctx, head.id, name, &mut refs, &body, "face")?;
    if targets.is_empty() {
        return if lost > 0 {
            fail(format!("{name}: its faces no longer exist"))
        } else {
            fail(format!("{name}: no faces selected"))
        };
    }
    let owner = ctx.require_body(name, targets.first())?;
    let numbers = numbers_in(ctx, name, owner, &targets, true)?;
    if numbers.is_empty() {
        return fail(format!("{name}: no faces selected"));
    }
    let pool = ctx.bodies[owner].shape.faces().map_err(naming)?;
    let faces = numbers.iter().map(|&i| pool[i].clone()).collect();
    Ok((owner, numbers, faces))
}
