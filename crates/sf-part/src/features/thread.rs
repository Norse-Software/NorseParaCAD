//! A thread on a round face of the part: the groove of an external thread cut between the ridges
//! of a shaft, or the groove of an internal one cut in the wall of a hole.

use sf_kernel::{Shape, SurfaceGeometry};
use sf_naming::ShapeRef;
use sf_standards::Thread;

use super::Header;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};

/// The turn that takes the Z axis to `to`, as an axis and an angle in degrees.
fn turn_z_to(to: [f64; 3]) -> Option<([f64; 3], f64)> {
    let dot = to[2].clamp(-1.0, 1.0);
    if dot > 1.0 - 1e-12 {
        return None;
    }
    if dot < -1.0 + 1e-12 {
        return Some(([1.0, 0.0, 0.0], 180.0));
    }
    Some(([-to[1], to[0], 0.0], dot.acos().to_degrees()))
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / n)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let designation = text(f, "standard", "");
    let Some(thread) = Thread::find(designation.trim()) else {
        return fail(format!(
            "{name}: `{designation}` is not a thread in the tables (see thread.list)"
        ));
    };
    let Some(r) = f.get("face_ref").filter(|v| !v.is_null()) else {
        return fail(format!("{name}: pick the round face the thread goes on"));
    };
    let Some(body) = ctx.shape() else {
        return fail(format!("{name}: needs a body to put the thread on"));
    };
    let mut reference = ShapeRef::from_json(r);
    let found = reference
        .rebind(&body)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let Some(face) = found else {
        return fail(format!("{name}: its face no longer exists"));
    };
    if reference.resolved {
        ctx.ref_updates.push(crate::RefUpdate {
            feature: head.id,
            pointer: "/face_ref".to_owned(),
            value: reference.to_json(),
        });
    } else {
        ctx.log.push(format!(
            "{name}: could not find its original face, so it fell back to another one - check the thread"
        ));
    }
    let geometry = face
        .surface_geometry()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let SurfaceGeometry::Cylinder {
        origin,
        axis,
        radius,
    } = geometry
    else {
        return fail(format!("{name}: that face is not round (a cylinder)"));
    };
    let axis = unit(axis);
    // a hole is a cylinder whose outside points in at the axis
    let internal = face.is_reversed();

    // the size of the face must be the thread's
    if internal {
        let ok = radius * 2.0 >= thread.minor_internal() - 0.05
            && radius * 2.0 <= thread.major - 0.05 * thread.pitch;
        if !ok {
            return fail(format!(
                "{name}: the hole is {:.3} across; {} is tapped in a hole of {:.2} to {:.2}",
                radius * 2.0,
                thread.designation,
                thread.minor_internal(),
                thread.major
            ));
        }
    } else if (radius * 2.0 - thread.major).abs() > 0.05 {
        return fail(format!(
            "{name}: the shaft is {:.3} across but {} is {:.3}",
            radius * 2.0,
            thread.designation,
            thread.major
        ));
    }

    // along the axis the face lies between these
    let along = |p: [f64; 3]| (0..3).map(|i| (p[i] - origin[i]) * axis[i]).sum::<f64>();
    let b = face
        .bounding_box()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?
        .ok_or_else(|| FeatureError(format!("{name}: the face has no extent")))?;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for x in [b.min[0], b.max[0]] {
        for y in [b.min[1], b.max[1]] {
            for z in [b.min[2], b.max[2]] {
                let t = along([x, y, z]);
                lo = lo.min(t);
                hi = hi.max(t);
            }
        }
    }
    let extent = hi - lo;
    let blank = text(f, "length", "");
    let length = if blank.trim().is_empty() {
        extent
    } else {
        ctx.evaluate(&blank, &format!("{name} length"))?.min(extent)
    };
    if length <= 0.0 {
        return fail(format!("{name}: the length of the thread must be positive"));
    }
    if !flag(f, "modelled", false) {
        // noted only: nothing to cut (part.threads has it)
        return Ok(());
    }

    let p = thread.profile();
    let k = 2.0 * thread.half_angle_deg().to_radians().tan();
    let width_at = |r: f64| p.w_in + (p.w_out - p.w_in) * (r - p.r_in) / (p.r_out - p.r_in);
    let overlap = 0.1 * thread.pitch;
    let (groove, base_t, dir) = if internal {
        // cut into the wall from the inside of the hole: the ridge's own shape
        let r_start = (radius - 0.05 * thread.pitch).min(p.r_in);
        let g = sf_kernel::thread_ridge(
            r_start,
            p.r_out,
            width_at(r_start),
            p.w_out,
            thread.pitch,
            length + thread.pitch - p.w_in / 2.0,
        )
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        (g, lo, axis)
    } else {
        // cut the space between the ridges of the shaft: narrow at the root, wide at the outside
        let r_out = p.r_out + overlap;
        let space = |r: f64| (thread.pitch - (p.w_in - (r - p.r_in) * k)).max(1e-3);
        let g = sf_kernel::thread_ridge(
            p.r_in,
            r_out,
            space(p.r_in),
            space(r_out),
            thread.pitch,
            length + thread.pitch - space(p.r_in) / 2.0,
        )
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        (g, lo, axis)
    };
    // the thread is cut from the low end along the axis, or from the high end looking back
    let (start, dir) = if flag(f, "from_top", false) {
        (hi, dir.map(|c| -c))
    } else {
        (base_t, dir)
    };
    let mut groove: Shape = sf_kernel::translate(&groove, [0.0, 0.0, -thread.pitch])
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    if let Some((a, angle)) = turn_z_to(dir) {
        groove = sf_kernel::rotate(&groove, [0.0; 3], a, angle)
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    }
    let at = [0, 1, 2].map(|i| origin[i] + axis[i] * start);
    let groove =
        sf_kernel::translate(&groove, at).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.apply(groove, Operation::Cut, head.id, "", "")
}
