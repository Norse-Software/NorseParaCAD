use serde_json::Value;
use sf_kernel::Shape;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, fail};
use crate::fields::{Fields, flag, text};

fn axis(name: &str, default: [f64; 3]) -> [f64; 3] {
    match name {
        "X" => [1.0, 0.0, 0.0],
        "Y" => [0.0, 1.0, 0.0],
        "Z" => [0.0, 0.0, 1.0],
        _ => default,
    }
}

/// `max(1, int(round(x)))`: halves go to the even number, as in Python.
pub(super) fn count(x: f64) -> usize {
    let n = x.round_ties_even();
    if n < 1.0 { 1 } else { n as usize }
}

/// How each copy is made from the original.
pub(super) enum Placement {
    Shift([f64; 3]),
    /// Turned about the line through `about` along `axis`.
    Turn {
        about: [f64; 3],
        axis: [f64; 3],
        angle: f64,
    },
    /// Turned about `pivot`, then shifted: a copy carried along a path and turned with it.
    Carry {
        pivot: [f64; 3],
        axis: [f64; 3],
        angle: f64,
        shift: [f64; 3],
    },
}

impl Placement {
    fn apply(&self, shape: &Shape) -> Built<Shape> {
        Ok(match self {
            Placement::Shift(d) => sf_kernel::translate(shape, *d)?,
            Placement::Turn { about, axis, angle } => {
                sf_kernel::rotate(shape, *about, *axis, *angle)?
            }
            Placement::Carry {
                pivot,
                axis,
                angle,
                shift,
            } => {
                let turned = if angle.abs() > 1e-9 {
                    sf_kernel::rotate(shape, *pivot, *axis, *angle)?
                } else {
                    shape.clone()
                };
                sf_kernel::translate(&turned, *shift)?
            }
        })
    }
}

/// A named direction of the pattern (`X`, `Y`, `Z`), in the world or in the coordinate system the
/// pattern is placed in.
fn direction(name: &str, default: [f64; 3], frame: Option<&crate::workgeo::Ucs>) -> [f64; 3] {
    let local = axis(name, default);
    frame.map_or(local, |u| u.dir(local))
}

fn rectangular(name: &str, f: &Fields, ctx: &BuildContext) -> Built<Vec<Placement>> {
    let n1 = count(ctx.evaluate(&text(f, "count1", "3"), &format!("{name} count"))?);
    let n2 = count(ctx.evaluate(&text(f, "count2", "1"), &format!("{name} count"))?);
    let s1 = ctx.evaluate(&text(f, "spacing1", "20"), &format!("{name} spacing"))?;
    let s2 = ctx.evaluate(&text(f, "spacing2", "20"), &format!("{name} spacing"))?;
    let frame = super::pattern_ext::frame(f, ctx, name)?;
    let d1 = direction(&text(f, "dir1", "X"), [1.0, 0.0, 0.0], frame.as_ref());
    let d2 = direction(&text(f, "dir2", "Y"), [0.0, 1.0, 0.0], frame.as_ref());
    let mut out = Vec::new();
    for i in 0..n1 {
        for j in 0..n2 {
            out.push(Placement::Shift(
                [0, 1, 2].map(|k| d1[k] * s1 * i as f64 + d2[k] * s2 * j as f64),
            ));
        }
    }
    Ok(out)
}

fn circular(name: &str, f: &Fields, ctx: &BuildContext) -> Built<Vec<Placement>> {
    let n = count(ctx.evaluate(&text(f, "count1", "3"), &format!("{name} count"))?);
    let full = flag(f, "full_circle", true);
    let total = if full {
        360.0
    } else {
        ctx.evaluate(&text(f, "angle", "360"), &format!("{name} angle"))?
    };
    let frame = super::pattern_ext::frame(f, ctx, name)?;
    let (centre, about) = super::pattern_ext::turn_axis(f, ctx, name, frame.as_ref())?;
    let step = if full {
        total / n as f64
    } else {
        total / (n.max(2) - 1) as f64
    };
    Ok((0..n)
        .map(|i| Placement::Turn {
            about: centre,
            axis: about,
            angle: step * i as f64,
        })
        .collect())
}

/// Rectangular or circular copies of what earlier features made.
pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    ctx.require_shape(name)?;
    let mut parents: Vec<i64> = f
        .get("parents")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_i64().unwrap_or(0)).collect())
        .unwrap_or_default();
    for id in makers_of_faces(head, f, ctx)? {
        if !parents.contains(&id) {
            parents.push(id);
        }
    }
    let sources: Vec<(Shape, _)> = parents
        .iter()
        .filter_map(|id| ctx.tools.get(id).cloned())
        .collect();
    if sources.is_empty() {
        return fail(format!("{name}: select one or more features to pattern"));
    }

    let placements = match text(f, "mode", "rectangular").as_str() {
        "rectangular" => rectangular(name, f, ctx)?,
        "path" => super::pattern_ext::along_path(head, f, ctx)?,
        "points" => super::pattern_ext::from_points(head, f, ctx)?,
        _ => circular(name, f, ctx)?,
    };
    // the first placement is the original
    for placement in placements.iter().skip(1) {
        for (tool, op) in &sources {
            let moved = placement.apply(tool)?;
            let Some(current) = ctx.shape() else { break };
            let result = sf_kernel::boolean(&current, &moved, op.replay_op())?;
            ctx.set_shape(Some(result));
        }
    }
    Ok(())
}

/// The features that made the picked faces (`refs`): a pattern of a face is a pattern of the
/// feature that made it. A face whose maker added or cut no solid of its own (a fillet, a shell, a
/// moved or scaled body) has no single feature to copy, and that is said.
fn makers_of_faces(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built<Vec<i64>> {
    let name = head.name;
    let mut refs = super::modify::refs_of(f);
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let body = ctx.require_shape(name)?;
    let (faces, lost) = super::modify::find(ctx, head.id, name, &mut refs, &body, "face")?;
    if faces.is_empty() {
        return fail(if lost > 0 {
            format!("{name}: the faces it copies no longer exist")
        } else {
            format!("{name}: no faces selected")
        });
    }
    let mut out = Vec::new();
    for face in &faces {
        let Some((made, _)) = ctx.made_by(face) else {
            return fail(format!(
                "{name}: which feature made the picked face is not known; pick the feature in the list instead"
            ));
        };
        if !ctx.tools.contains_key(&made) {
            let (maker, kind) = ctx
                .names
                .get(&made)
                .cloned()
                .unwrap_or_else(|| (format!("feature {made}"), String::new()));
            let kind = if kind.is_empty() {
                String::new()
            } else {
                format!(" (a {})", kind.replace('_', " "))
            };
            return fail(format!(
                "{name}: the picked face was made by {maker}{kind}, which does not add or cut a solid of its own, so there is no single feature to copy; pick a face made by an extrude, revolve, hole or other solid feature"
            ));
        }
        if !out.contains(&made) {
            out.push(made);
        }
    }
    Ok(out)
}
