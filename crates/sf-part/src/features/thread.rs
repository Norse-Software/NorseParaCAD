//! A thread on a round face of the part: the groove of an external thread cut between the ridges
//! of a shaft, or the groove of an internal one cut in the wall of a hole.

use crate::thread_form::{FORM_KEY, Form, resolve};
use sf_kernel::{Shape, SurfaceGeometry};
use sf_naming::ShapeRef;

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

/// The most starts a thread may have.
pub(super) const MAX_STARTS: u32 = 8;

/// The hand and the number of starts a thread feature (or a tapped hole) asks for.
pub(super) fn hand_and_starts(name: &str, f: &Fields, ctx: &BuildContext) -> Built<(bool, u32)> {
    let left = flag(f, "left_hand", false);
    let typed = text(f, "starts", "1");
    let starts = if typed.trim().is_empty() {
        1.0
    } else {
        ctx.evaluate(&typed, &format!("{name} starts"))?
    };
    if starts.fract().abs() > 1e-9 || starts < 1.0 || starts > f64::from(MAX_STARTS) {
        return fail(format!(
            "{name}: the number of starts must be a whole number from 1 to {MAX_STARTS}, not {starts}"
        ));
    }
    Ok((left, starts as u32))
}

/// The groove of a thread along +Z from z = 0, for `starts` starts and either hand: `ridge(lead)`
/// makes one right-hand ridge that climbs `lead` a turn; with more starts the lead is the pitch
/// times the starts and the ridge is laid again turned on by a whole turn shared between them, so
/// that the ridges stand a pitch apart; a left-hand groove is the right-hand one mirrored in the
/// XZ plane (which keeps it between the same heights).
pub(super) fn helical_groove(
    pitch: f64,
    starts: u32,
    left: bool,
    ridge: impl Fn(f64) -> Result<Shape, sf_kernel::KernelError>,
) -> Result<Shape, sf_kernel::KernelError> {
    let lead = pitch * f64::from(starts.max(1));
    let one = ridge(lead)?;
    let mut all = vec![one.clone()];
    for k in 1..starts.max(1) {
        let angle = 360.0 * f64::from(k) / f64::from(starts);
        all.push(sf_kernel::rotate(&one, [0.0; 3], [0.0, 0.0, 1.0], angle)?);
    }
    // the ridges of the starts lie a pitch apart and do not touch: a compound cuts them
    let groove = if all.len() > 1 {
        sf_kernel::compound(&all.iter().collect::<Vec<_>>())
    } else {
        all.remove(0)
    };
    if left {
        sf_kernel::mirror(&groove, [0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0])
    } else {
        Ok(groove)
    }
}

/// As [`helical_groove`], but a left-hand groove is made winding the other way (`ridge(lead)` gets
/// a negative lead for it) instead of mirrored: the kernel's booleans of a mirrored helical sweep
/// with a turned cylinder or cone came out wrong.
fn handed_groove(
    pitch: f64,
    starts: u32,
    left: bool,
    ridge: impl Fn(f64) -> Result<Shape, sf_kernel::KernelError>,
) -> Result<Shape, sf_kernel::KernelError> {
    let n = starts.max(1);
    let lead = pitch * f64::from(n);
    let one = ridge(if left { -lead } else { lead })?;
    let mut all = vec![one.clone()];
    for k in 1..n {
        let angle = 360.0 * f64::from(k) / f64::from(n);
        all.push(sf_kernel::rotate(&one, [0.0; 3], [0.0, 0.0, 1.0], angle)?);
    }
    Ok(if all.len() > 1 {
        sf_kernel::compound(&all.iter().collect::<Vec<_>>())
    } else {
        all.remove(0)
    })
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let designation = text(f, "standard", "");
    let Some((thread, _)) = resolve(designation.trim()) else {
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
    let form = Form::of(
        designation.trim(),
        &text(f, "tolerance_class", ""),
        internal,
    )
    .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let tapered = form.taper != 0.0;

    // the size of the face must be the thread's
    if tapered {
        // a tapered thread: the face must lie between the crests (a pipe) or the tops of the
        // ridges (a fitting) at the two ends of the thread's standard length
        let along = form.taper * form.default_length.unwrap_or(0.0);
        let (at_start, at_end) = if internal {
            (form.profile.r_in, form.profile.r_in + along)
        } else {
            (form.profile.r_out, form.profile.r_out + along)
        };
        let (small, big) = (at_start.min(at_end) * 2.0, at_start.max(at_end) * 2.0);
        let ok = if internal {
            radius * 2.0 <= big + 0.05 && radius * 2.0 >= small - 1.0
        } else {
            radius * 2.0 >= small - 0.05 && radius * 2.0 <= big + 1.0
        };
        if !ok {
            return fail(if internal {
                format!(
                    "{name}: the hole is {:.3} across; {} is tapped in a hole of {:.2} to {:.2}",
                    radius * 2.0,
                    form.callout,
                    small - 1.0,
                    big
                )
            } else {
                format!(
                    "{name}: the pipe is {:.3} across; {} is cut on a pipe of {:.2} to {:.2}",
                    radius * 2.0,
                    form.callout,
                    small,
                    big + 1.0
                )
            });
        }
    } else if internal {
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
        form.default_length.map_or(extent, |l| l.min(extent))
    } else {
        ctx.evaluate(&blank, &format!("{name} length"))?.min(extent)
    };
    if length <= 0.0 {
        return fail(format!("{name}: the length of the thread must be positive"));
    }
    let (left, starts) = hand_and_starts(name, f, ctx)?;
    let mut report = serde_json::json!({ FORM_KEY: form.to_json() });
    report[FORM_KEY]["internal"] = serde_json::json!(internal);
    report[FORM_KEY]["length"] = serde_json::json!(length);
    // the thread runs from the low end along the axis, or from the high end looking back
    let (start_t, dir) = if flag(f, "from_top", false) {
        (hi, axis.map(|c| -c))
    } else {
        (lo, axis)
    };
    if !flag(f, "modelled", false) {
        // noted only: nothing to cut (part.threads has it), and drawn as a cosmetic thread
        let cosmetic = crate::cosmetic::CosmeticThread {
            designation: form.callout.clone(),
            start: [0, 1, 2].map(|i| origin[i] + axis[i] * start_t),
            axis: dir,
            length,
            face_radius: radius,
            line_radius: if internal {
                form.diameters[0] / 2.0
            } else {
                form.diameters[2] / 2.0
            },
            internal,
            pitch: form.pitch,
            left_hand: left,
            starts,
        };
        report[crate::cosmetic::REPORT_KEY] = serde_json::json!([cosmetic.to_json()]);
        ctx.reports.push((head.id, report));
        return Ok(());
    }
    ctx.reports.push((head.id, report));

    let pitch = form.pitch;
    let p = form.profile;
    let k = form.flank_slope();
    let taper = form.taper;
    // the ridge's width at a radius (at the start of the thread)
    let width_at = |r: f64| p.w_in - (r - p.r_in) * k;
    // the groove is swept from a pitch before the start, where every radius is a pitch's taper
    // smaller (or larger)
    let back = -taper * pitch;
    let at = [0, 1, 2].map(|i| origin[i] + axis[i] * start_t);
    let turn = turn_z_to(dir);
    // from the thread's own frame (from the start along +Z) to the part
    let place = |s: Shape| -> Result<Shape, sf_kernel::KernelError> {
        let s = match turn {
            Some((a, angle)) => sf_kernel::rotate(&s, [0.0; 3], a, angle)?,
            None => s,
        };
        sf_kernel::translate(&s, at)
    };
    let kernel = |e: sf_kernel::KernelError| FeatureError(format!("{name}: {e}"));
    let (opening, groove) = if internal {
        // a hole opened to the minor diameter of the class, or to the cone of a tapered thread
        let opening = match form.bore {
            Some(bore) if bore > radius + 1e-6 => Some(
                if tapered {
                    sf_kernel::cone(
                        bore,
                        bore + taper * length,
                        length,
                        [0.0; 3],
                        [0.0, 0.0, 1.0],
                    )
                } else {
                    sf_kernel::cylinder(bore, length, [0.0; 3], [0.0, 0.0, 1.0])
                }
                .map_err(kernel)?,
            ),
            _ => None,
        };
        // cut into the wall from the inside of the hole: the ridge's own shape, from a little
        // inside the hole (never so far in that the ridge's turns would meet)
        let wall = form.bore.map_or(radius, |b| b.max(radius));
        let deepest = p.r_in - ((0.98 * pitch - p.w_in) / k).max(0.0);
        let r_start = if tapered {
            p.r_in - ((0.99 * pitch - p.w_in) / k).clamp(0.0, 0.05 * pitch)
        } else {
            (wall - 0.05 * pitch).min(p.r_in).max(deepest)
        };
        let g = handed_groove(pitch, starts, left, |lead| {
            sf_kernel::threads::thread_ridge_tapered(
                r_start + back,
                p.r_out + back,
                width_at(r_start),
                p.w_out,
                lead,
                length + pitch - p.w_in / 2.0,
                taper,
            )
        })
        .map_err(kernel)?;
        (opening, g)
    } else {
        // a shaft turned down to the crest of the class, or to the cone of a tapered thread
        let crest_end = form.crest.map(|c| c + taper * length);
        let opening = match (form.crest, crest_end) {
            (Some(c0), Some(c1)) if c0.min(c1) < radius - 1e-6 => {
                let outside = radius.max(c1) + 1.0;
                let tube = sf_kernel::cylinder(outside, length, [0.0; 3], [0.0, 0.0, 1.0])
                    .map_err(kernel)?;
                let core = if tapered {
                    sf_kernel::cone(c0, c1, length, [0.0; 3], [0.0, 0.0, 1.0])
                } else {
                    sf_kernel::cylinder(c0, length, [0.0; 3], [0.0, 0.0, 1.0])
                }
                .map_err(kernel)?;
                Some(sf_kernel::boolean(&tube, &core, sf_kernel::BoolOp::Cut).map_err(kernel)?)
            }
            _ => None,
        };
        // cut the space between the ridges: narrow at the root, wide at the outside, a tenth of a
        // pitch past the crest (or the shaft's surface) as long as a ridge is left there between
        // two turns of the groove, as on the basic profile (0.0095 P). Where the flanks are moved
        // in or the crest is turned down nothing would be left that far out, and the groove stops
        // where the ridge is down to 0.01 P. (Holding the basic profile to that limit as well
        // moved the groove's outer face 0.0005 mm in, and the kernel's cut of an M8 bolt
        // chamfered at its tip then took nothing away.)
        let top = radius.max(crest_end.unwrap_or(0.0)).max(p.r_out);
        let reach = top + 0.1 * pitch;
        let r_out = if width_at(reach) >= 0.005 * pitch {
            reach
        } else {
            p.r_in + (p.w_in - 0.01 * pitch) / k
        };
        let space = |r: f64| (pitch - width_at(r)).max(1e-3);
        let g = handed_groove(pitch, starts, left, |lead| {
            sf_kernel::threads::thread_ridge_tapered(
                p.r_in + back,
                r_out + back,
                space(p.r_in),
                space(r_out),
                lead,
                length + pitch - space(p.r_in) / 2.0,
                taper,
            )
        })
        .map_err(kernel)?;
        (opening, g)
    };
    // one tool: the groove and the turning (or the opening) joined first. Cut one after the other,
    // the kernel's second boolean on the helical faces of a left-hand thread took nothing away.
    let groove = sf_kernel::translate(&groove, [0.0, 0.0, -pitch]).map_err(kernel)?;
    let tool = match opening {
        Some(o) => sf_kernel::boolean(&groove, &o, sf_kernel::BoolOp::Join).map_err(kernel)?,
        None => groove,
    };
    let before = bodies_volume(ctx);
    ctx.apply(
        place(tool).map_err(kernel)?,
        Operation::Cut,
        head.id,
        "",
        "",
    )?;
    // a cut the kernel could not make comes back as the body unchanged: say so rather than
    // leave a part that is noted as modelled with no thread in it
    if let (Some(before), Some(after)) = (before, bodies_volume(ctx))
        && before - after <= 1e-6 * before.max(1.0)
    {
        return fail(format!(
            "{name}: the kernel could not cut the thread's groove (nothing was taken away)"
        ));
    }
    Ok(())
}

/// The volume of all the bodies of the part so far (`None` when the kernel cannot say).
fn bodies_volume(ctx: &BuildContext) -> Option<f64> {
    ctx.bodies
        .iter()
        .map(|b| b.shape.properties().ok().map(|p| p.volume))
        .sum()
}
