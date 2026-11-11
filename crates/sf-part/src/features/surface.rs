//! Surface features (F13.6): bodies that are surfaces, not solids, and the ways to make and
//! change them. One feature type, `surface`, with a `kind`:
//!
//! | kind | from | makes |
//! |---|---|---|
//! | `patch` | a closed loop of edges (`refs`) | a new surface body filling the loop |
//! | `copy` | faces of a body (`refs`) | a new surface body of copies of them |
//! | `extend` | a surface body (`body`) | the body grown `length` past its edges |
//! | `trim` | a surface body and a `tool` body | the body cut by the tool (`keep` outside or inside) |
//! | `stitch` | surface bodies (`bodies`) | one body sewn along shared edges, a solid when closed (`solid`) |
//! | `thicken` | a surface body | the body made a solid `thickness` thick (`direction` outward or inward) |
//! | `sweep` | a profile sketch (`sketch_id`) and a path sketch (`path_id`) | a new surface body: the profile's rim dragged along the path |
//!
//! A lofted surface is `feature.add_loft` with `closed: false`, which was there already.
//!
//! Every result is checked by the kernel; an open stitch asked to be a solid says how many
//! edges are left open.

use serde_json::Value;
use sf_kernel::Shape;

use super::Header;
use super::modify::{find, naming, refs_of};
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};

fn names(f: &Fields, key: &str) -> Vec<String> {
    f.get(key)
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn body_at(ctx: &BuildContext, name: &str, wanted: &str, what: &str) -> Built<usize> {
    if wanted.is_empty() {
        return fail(format!("{name}: choose the {what} (a body name)"));
    }
    ctx.body_named(wanted)
        .filter(|&i| ctx.bodies[i].valid())
        .ok_or_else(|| {
            let have: Vec<String> = ctx.live().iter().map(|b| b.name.clone()).collect();
            FeatureError(format!(
                "{name}: there is no body called `{wanted}`; the bodies are {}",
                have.join(", ")
            ))
        })
}

fn is_solid(s: &Shape) -> bool {
    s.properties().is_ok_and(|p| p.solids > 0)
}

fn kernel(name: &str) -> impl Fn(sf_kernel::KernelError) -> FeatureError + '_ {
    move |e| FeatureError(format!("{name}: {e}"))
}

/// The edges or faces the feature points at, found again on the part as it stands.
fn picked(head: &Header, f: &Fields, ctx: &mut BuildContext, noun: &str) -> Built<Vec<Shape>> {
    let name = head.name;
    let part = ctx.require_shape(name)?;
    let mut refs = refs_of(f);
    let (found, lost) = find(ctx, head.id, name, &mut refs, &part, noun)?;
    if found.is_empty() {
        return if lost > 0 {
            fail(format!("{name}: its {noun}s no longer exist"))
        } else {
            fail(format!("{name}: no {noun}s selected"))
        };
    }
    Ok(found)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let new_name = text(f, "body_name", "");
    match text(f, "kind", "patch").as_str() {
        "patch" => {
            let edges = picked(head, f, ctx, "edge")?;
            let face =
                sf_kernel::surface::patch(&sf_kernel::compound(&edges.iter().collect::<Vec<_>>()))
                    .map_err(kernel(name))?;
            ctx.apply(face, Operation::NewBody, head.id, "", &new_name)
        }
        "copy" => {
            let faces = picked(head, f, ctx, "face")?;
            let copies = faces
                .iter()
                .map(|x| sf_kernel::translate(x, [0.0; 3]))
                .collect::<Result<Vec<_>, _>>()
                .map_err(naming)?;
            let made = if copies.len() == 1 {
                copies[0].clone()
            } else {
                sf_kernel::compound(&copies.iter().collect::<Vec<_>>())
            };
            ctx.apply(made, Operation::NewBody, head.id, "", &new_name)
        }
        "extend" => {
            let at = body_at(ctx, name, &text(f, "body", ""), "surface to extend")?;
            let length = ctx.evaluate(&text(f, "length", "5"), &format!("{name} length"))?;
            if length <= 0.0 {
                return fail(format!("{name}: the length must be positive, not {length}"));
            }
            if is_solid(&ctx.bodies[at].shape) {
                return fail(format!(
                    "{name}: `{}` is a solid; only a surface can be extended",
                    ctx.bodies[at].name
                ));
            }
            let grown =
                sf_kernel::surface::extend(&ctx.bodies[at].shape, length).map_err(kernel(name))?;
            ctx.bodies[at].shape = grown;
            Ok(())
        }
        "trim" => {
            let at = body_at(ctx, name, &text(f, "body", ""), "surface to trim")?;
            let tool = body_at(ctx, name, &text(f, "tool", ""), "tool that trims it")?;
            if at == tool {
                return fail(format!("{name}: a surface cannot trim itself"));
            }
            if is_solid(&ctx.bodies[at].shape) {
                return fail(format!(
                    "{name}: `{}` is a solid; use Split or Combine for a solid",
                    ctx.bodies[at].name
                ));
            }
            let inside = match text(f, "keep", "outside").as_str() {
                "outside" => false,
                "inside" => true,
                other => {
                    return fail(format!(
                        "{name}: unknown `keep` `{other}`; use outside or inside"
                    ));
                }
            };
            let cut =
                sf_kernel::surface::trim(&ctx.bodies[at].shape, &ctx.bodies[tool].shape, inside)
                    .map_err(kernel(name))?;
            ctx.bodies[at].shape = cut;
            Ok(())
        }
        "stitch" => {
            let wanted = names(f, "bodies");
            if wanted.is_empty() {
                return fail(format!("{name}: choose the surfaces to stitch (`bodies`)"));
            }
            let mut at = Vec::new();
            for w in &wanted {
                let i = body_at(ctx, name, w, "surface")?;
                if is_solid(&ctx.bodies[i].shape) {
                    return fail(format!("{name}: `{w}` is a solid, not a surface"));
                }
                if !at.contains(&i) {
                    at.push(i);
                }
            }
            let tolerance =
                ctx.evaluate(&text(f, "tolerance", "0.01"), &format!("{name} tolerance"))?;
            if tolerance <= 0.0 {
                return fail(format!("{name}: the tolerance must be positive"));
            }
            let all: Vec<&Shape> = at.iter().map(|&i| &ctx.bodies[i].shape).collect();
            let sewn = sf_kernel::surface::stitch(&sf_kernel::compound(&all), tolerance)
                .map_err(kernel(name))?;
            let made = if flag(f, "solid", true) {
                sf_kernel::surface::solid_of(&sewn).map_err(kernel(name))?
            } else {
                sewn
            };
            // the first surface takes the result; the others are used up
            let first = at[0];
            ctx.bodies[first].shape = made;
            let mut rest: Vec<usize> = at[1..].to_vec();
            rest.sort_unstable_by(|a, b| b.cmp(a));
            for i in rest {
                ctx.bodies.remove(i);
            }
            Ok(())
        }
        "thicken" => {
            let at = body_at(ctx, name, &text(f, "body", ""), "surface to thicken")?;
            let t = ctx.evaluate(&text(f, "thickness", "2"), &format!("{name} thickness"))?;
            if t <= 0.0 {
                return fail(format!("{name}: the thickness must be positive, not {t}"));
            }
            let offset = match text(f, "direction", "outward").as_str() {
                "outward" => t,
                "inward" => -t,
                other => {
                    return fail(format!(
                        "{name}: unknown direction `{other}`; use outward or inward"
                    ));
                }
            };
            let solid =
                sf_kernel::surface::thicken(&ctx.bodies[at].shape, offset).map_err(kernel(name))?;
            ctx.bodies[at].shape = solid;
            Ok(())
        }
        "sweep" => {
            let wrap = kernel(name);
            let sketch_id = f.get("sketch_id").and_then(Value::as_i64).unwrap_or(0);
            let path_id = f.get("path_id").and_then(Value::as_i64).unwrap_or(0);
            if sketch_id == path_id {
                return fail(format!(
                    "{name}: the path must be a different sketch from the profile"
                ));
            }
            let Some(profile) = ctx.sketches.get(&sketch_id) else {
                return fail(format!("{name}: its profile sketch is missing"));
            };
            let face = sf_profile::sketch_profile(profile, None)?;
            let rim = sf_kernel::outer_wire(&face).map_err(&wrap)?;
            let path = ctx.path_wire(path_id, name)?;
            // the profile's rim dragged along the path: a skin, open at both ends
            let skin = sf_kernel::surface::sweep_surface(&rim, &path).map_err(&wrap)?;
            ctx.apply(skin, Operation::NewBody, head.id, "", &new_name)
        }
        other => fail(format!(
            "{name}: unknown surface kind `{other}`; use patch, copy, extend, trim, stitch, thicken or sweep"
        )),
    }
}
