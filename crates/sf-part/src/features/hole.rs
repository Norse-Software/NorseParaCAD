use sf_kernel::{BoolOp, Shape};
use sf_sketch::Plane;

use super::Header;
use super::extrude::through_all_reach;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, fail};
use crate::fields::{Fields, flag, int, text};
use crate::planes::distance_to;

/// Which way a hole should be drilled: into the material by default. Sketch
/// planes can sit on either side of a body - the bottom face of a box has its
/// normal pointing away from the solid - so the direction is picked from the
/// geometry, not from the plane's normal. `flip` reverses whatever that is.
pub(super) fn drill_direction(shape: &Shape, plane: &Plane, flip: bool) -> Built<[f64; 3]> {
    let n = plane.normal;
    let mut direction = n.map(|c| -c);
    if let Some(b) = shape.bounding_box()? {
        let (mut above, mut below) = (0.0, 0.0);
        for x in [b.min[0], b.max[0]] {
            for y in [b.min[1], b.max[1]] {
                for z in [b.min[2], b.max[2]] {
                    let o = distance_to(plane, [x, y, z]);
                    if o > 0.0 {
                        above += o;
                    } else if o < 0.0 {
                        below -= o;
                    }
                }
            }
        }
        if above > below {
            direction = n;
        }
    }
    Ok(if flip {
        direction.map(|c| -c)
    } else {
        direction
    })
}

/// The turn that takes the Z axis to `to`, as an axis and an angle in degrees.
fn turn_z_to(to: [f64; 3]) -> Option<([f64; 3], f64)> {
    let dot = to[2].clamp(-1.0, 1.0);
    if dot > 1.0 - 1e-12 {
        return None;
    }
    if dot < -1.0 + 1e-12 {
        return Some(([1.0, 0.0, 0.0], 180.0));
    }
    let axis = [-to[1], to[0], 0.0];
    Some((axis, dot.acos().to_degrees()))
}

/// The groove of an internal thread, along `drill` from `base`: the ridge of the thread's profile
/// carried round the hole, starting a pitch before the surface so that it begins at the surface and
/// ending `length` in. It starts a little inside the hole so that it joins the drill's cylinder.
fn thread_groove(
    thread: &sf_standards::Thread,
    hole_radius: f64,
    length: f64,
    base: [f64; 3],
    drill: [f64; 3],
) -> Built<Shape> {
    let p = thread.profile();
    let overlap = 0.05 * thread.pitch;
    let r_in = hole_radius - overlap;
    let width_at = |r: f64| p.w_in + (p.w_out - p.w_in) * (r - p.r_in) / (p.r_out - p.r_in);
    // the groove is the same trapezoid, from the inside of the hole out to the major diameter
    let r_start = r_in.min(p.r_in);
    let total = length + thread.pitch - p.w_in / 2.0;
    let mut groove = sf_kernel::thread_ridge(
        r_start,
        p.r_out,
        width_at(r_start),
        p.w_out,
        thread.pitch,
        total,
    )?;
    groove = sf_kernel::translate(&groove, [0.0, 0.0, -thread.pitch])?;
    if let Some((axis, angle)) = turn_z_to(drill) {
        groove = sf_kernel::rotate(&groove, [0.0; 3], axis, angle)?;
    }
    Ok(sf_kernel::translate(&groove, base)?)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let body = ctx.require_shape(name)?;
    let Some(sketch) = ctx.sketches.get(&int(f, "sketch_id", 0)) else {
        return fail(format!("{name}: its sketch is missing or suppressed"));
    };
    let centres: Vec<(f64, f64)> = sketch
        .entities
        .values()
        .filter(|e| e.kind == "circle" && !e.construction)
        .filter_map(|e| sketch.points.get(e.points.first()?))
        .map(|p| (p.x, p.y))
        .collect();
    if centres.is_empty() {
        return fail(format!(
            "{name}: place circles in the sketch to mark hole centres"
        ));
    }

    // a thread from the tables decides the sizes
    let designation = text(f, "standard", "");
    let thread = if designation.trim().is_empty() {
        None
    } else {
        match sf_standards::Thread::find(designation.trim()) {
            Some(t) => Some(t),
            None => {
                return fail(format!(
                    "{name}: `{designation}` is not a thread in the tables (see thread.list)"
                ));
            }
        }
    };
    let tapped = text(f, "purpose", "clearance") == "tapped";
    let mut dia = ctx.evaluate(&text(f, "diameter", "5"), &format!("{name} diameter"))?;
    let mut recess: Option<(String, f64, f64, f64)> = None;
    if let Some(t) = &thread {
        if tapped {
            dia = t.tap_drill;
        } else {
            let fit = match text(f, "fit", "medium").as_str() {
                "close" => sf_standards::Fit::Close,
                "coarse" => sf_standards::Fit::Coarse,
                _ => sf_standards::Fit::Medium,
            };
            dia = sf_standards::clearance_hole(t.major, fit);
            let head_kind = match text(f, "head", "none").as_str() {
                "socket_cap" => Some((sf_standards::Head::SocketCap, "counterbore")),
                "countersunk" => Some((sf_standards::Head::Countersunk, "countersink")),
                _ => None,
            };
            if let Some((h, kind)) = head_kind {
                let Some((d, depth, angle)) = sf_standards::head_recess(h, t.major) else {
                    return fail(format!(
                        "{name}: the tables have no recess for a screw head of {}",
                        t.designation
                    ));
                };
                recess = Some((kind.to_owned(), d, depth, angle));
            }
        }
    }
    if dia <= 0.0 {
        return fail(format!("{name}: diameter must be positive"));
    }

    let plane = sketch.plane.clone();
    let drill = drill_direction(&body, &plane, flag(f, "flip", false))?;
    let reach = through_all_reach(Some(&body), &plane)?;

    let (depth, back) = if flag(f, "through", true) {
        (reach * 2.0, reach)
    } else {
        let depth = ctx.evaluate(&text(f, "depth", "10"), &format!("{name} depth"))?;
        if depth <= 0.0 {
            return fail(format!("{name}: depth must be positive"));
        }
        (depth, 0.0)
    };

    let hole_type = recess
        .as_ref()
        .map_or_else(|| text(f, "hole_type", "simple"), |r| r.0.clone());
    let mut tools = Vec::new();
    for (x, y) in centres {
        let base = plane.to_3d(x, y);
        // a through hole starts well clear of the body on the near side
        let start = [0, 1, 2].map(|i| base[i] - drill[i] * back);
        let mut tool = sf_kernel::cylinder(dia / 2.0, depth, start, drill)?;

        // The head recess overlaps the shaft, so it is fused into one solid:
        // a compound of overlapping tools cuts unreliably.
        let head_solid = match hole_type.as_str() {
            "counterbore" => {
                let (cbd, cbz) = match &recess {
                    Some((_, d, depth, _)) => (*d, *depth),
                    None => (
                        ctx.evaluate(
                            &text(f, "cb_diameter", "10"),
                            &format!("{name} c'bore diameter"),
                        )?,
                        ctx.evaluate(&text(f, "cb_depth", "4"), &format!("{name} c'bore depth"))?,
                    ),
                };
                if cbd > dia && cbz > 0.0 {
                    Some(sf_kernel::cylinder(cbd / 2.0, cbz, base, drill)?)
                } else {
                    None
                }
            }
            "countersink" => {
                let (cbd, ang) = match &recess {
                    Some((_, d, _, angle)) => (*d, *angle),
                    None => (
                        ctx.evaluate(
                            &text(f, "cb_diameter", "10"),
                            &format!("{name} c'sink diameter"),
                        )?,
                        ctx.evaluate(&text(f, "cs_angle", "90"), &format!("{name} c'sink angle"))?,
                    ),
                };
                if cbd > dia && 0.0 < ang && ang < 180.0 {
                    let h = (cbd - dia) / 2.0 / (ang / 2.0).to_radians().tan();
                    Some(sf_kernel::cone(
                        cbd / 2.0,
                        dia / 2.0,
                        h.max(1e-3),
                        base,
                        drill,
                    )?)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(h) = head_solid {
            tool = sf_kernel::boolean(&tool, &h, BoolOp::Join)?;
        }
        if let (Some(t), true, true) = (&thread, tapped, flag(f, "modelled", false)) {
            // as far as the hole goes unless told: the whole way through a through hole
            let blank = text(f, "thread_length", "");
            let length = if blank.trim().is_empty() {
                if flag(f, "through", true) {
                    reach
                } else {
                    depth
                }
            } else {
                ctx.evaluate(&blank, &format!("{name} thread length"))?
            };
            if length <= 0.0 {
                return fail(format!("{name}: the thread length must be positive"));
            }
            let groove = thread_groove(t, dia / 2.0, length, base, drill)?;
            tool = sf_kernel::boolean(&tool, &groove, BoolOp::Join)?;
        }
        tools.push(tool);
    }

    // separate holes do not touch, so a compound is fine here
    let combined = if tools.len() > 1 {
        sf_kernel::compound(&tools.iter().collect::<Vec<_>>())
    } else {
        tools.remove(0)
    };
    ctx.apply(combined, Operation::Cut, head.id, "", "")
}
