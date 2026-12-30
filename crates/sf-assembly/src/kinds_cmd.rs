//! What `assembly.constrain` asks of the kinds of F13.8b beyond two sides: the third face of a
//! symmetry, the range of a distance, a ratio that is not zero, and the pose a motion constraint
//! counts from.

use std::collections::HashMap;

use serde_json::json;
use sf_core::command::CommandError;

use crate::commands::{Built, Side, attach, invalid};
use crate::kinds_more::{DISTANCE, GEAR, RACK, SYMMETRIC, is_motion, prime};
use crate::model::{Assembly, Attachment, Constraint, PLANE};
use crate::pattern::flipped;
use crate::placement::V3;

/// Where an attachment stands in the solved assembly: its origin and direction in the world,
/// and a vector of the part (`r`) turned into the world with it.
fn world_of(b: &Built, att: &Attachment, r: V3) -> Option<(V3, V3, V3)> {
    if crate::datum::on_assembly(att) {
        return Some((att.frame.origin, att.frame.direction, r));
    }
    let o = b.solved().occurrence(att.occurrence)?;
    let f = o.reflect();
    Some((
        o.placement.apply_point(flipped(att.frame.origin, f)),
        o.placement.apply_direction(flipped(att.frame.direction, f)),
        o.placement.apply_direction(flipped(r, f)),
    ))
}

/// Remember where a motion constraint's sides stand now.
pub(crate) fn prime_on(b: &Built, c: &mut Constraint) -> Result<(), CommandError> {
    prime(c, &|att, r| world_of(b, att, r)).map_err(|e| CommandError::new("no_pose", e))
}

/// Check and fill in what a new constraint of these kinds needs.
pub(crate) fn complete(
    asm: &Assembly,
    now: &Built,
    c: &mut Constraint,
    mid: Option<&Side>,
    least: Option<f64>,
    most: Option<f64>,
    scope: &HashMap<String, f64>,
) -> Result<(), CommandError> {
    let kind = c.kind.clone();
    if (is_motion(&kind) || kind == crate::path_cam::CAM)
        && (crate::datum::on_assembly(&c.a) || crate::datum::on_assembly(&c.b))
    {
        return Err(CommandError::new(
            "cannot_pair",
            format!(
                "{} needs two components that move; the assembly itself does not.",
                crate::frames::kind_label(&kind)
            ),
        )
        .with_hint("Hold it to the same axis of a grounded component."));
    }
    if mid.is_some() != (kind == SYMMETRIC) {
        return Err(invalid(if kind == SYMMETRIC {
            "A symmetric constraint needs `mid`: the flat face of a component, or the plane (`datum`), the two pieces are mirrored in."
        } else {
            "`mid` is for symmetric constraints only."
        }));
    }
    if let Some(side) = mid {
        let m = attach(asm, now, side)?;
        if m.frame.kind != PLANE {
            return Err(CommandError::new(
                "cannot_pair",
                format!(
                    "Symmetric needs a flat face to mirror in; that is a {}.",
                    m.frame.label
                ),
            )
            .with_hint("Pick a planar face of a component for `mid`, or an origin plane or work plane by `datum`."));
        }
        c.extra.insert("mid".into(), m.to_json());
    }
    if (least.is_some() || most.is_some()) && kind != DISTANCE {
        return Err(invalid(
            "`least` and `most` are for distance constraints only.",
        ));
    }
    for (key, v) in [("min", least), ("max", most)] {
        if let Some(v) = v {
            if !v.is_finite() {
                return Err(invalid("`least` and `most` must be numbers."));
            }
            c.extra.insert(key.into(), json!(v));
        }
    }
    if let (Some(lo), Some(hi)) = (least, most)
        && lo > hi
    {
        return Err(invalid(format!(
            "The least distance ({lo}) is more than the most ({hi})."
        )));
    }
    if kind == GEAR || kind == RACK {
        let v = sf_core::expr::evaluate(if c.offset.is_empty() { "0" } else { &c.offset }, scope)
            .unwrap_or(f64::NAN);
        if !v.is_finite() || v.abs() < 1e-12 {
            return Err(invalid(if kind == GEAR {
                "A gear needs a ratio that is not zero in `offset` (2 turns the second twice as far)."
            } else {
                "A rack needs the distance it slides per turn in `offset` (mm), not zero."
            }));
        }
    }
    if kind == crate::path_cam::PATH || kind == crate::path_cam::CAM {
        let v = sf_core::expr::evaluate(if c.offset.is_empty() { "0" } else { &c.offset }, scope)
            .unwrap_or(f64::NAN);
        if kind == crate::path_cam::PATH && !(0.0..=1.0).contains(&v) {
            return Err(invalid(format!(
                "The place along the path is a share of its length, from 0 (its start) to 1 (its end); {v} is not."
            )));
        }
        if kind == crate::path_cam::CAM {
            if !v.is_finite() || v < 0.0 {
                return Err(invalid(
                    "A cam's offset is the roller's radius (mm), 0 or more.",
                ));
            }
            // which side of the profile the follower is on, kept as it turns
            if let (Some(oa), Some(ob)) = (
                now.solved().occurrence(c.a.occurrence),
                now.solved().occurrence(c.b.occurrence),
            ) {
                let pa = (oa.placement.position, oa.placement.matrix());
                let at = world_of(now, &c.b, [0.0; 3]).map_or(ob.placement.position, |w| w.0);
                c.extra.insert(
                    "cam_side".into(),
                    json!(crate::path_cam::cam_side(&c.a.frame, &pa, at)),
                );
            }
            if c.a
                .frame
                .extra
                .get("curve")
                .and_then(crate::path_cam::Curve::from_json)
                .and_then(|k| k.normal())
                .is_none()
            {
                return Err(CommandError::new(
                    "cannot_pair",
                    "A cam's profile must lie in a plane: a straight edge has none. Pick the edge round the cam.",
                ));
            }
        }
    }
    if is_motion(&kind) {
        prime_on(now, c)?;
    }
    Ok(())
}

/// What a constraint of these kinds says beyond the common fields: how far a motion
/// constraint's sides have turned, the face a symmetry mirrors in, a distance's range.
pub(crate) fn more_json(c: &Constraint, v: &mut serde_json::Value) {
    if let Some(m) = crate::kinds_more::motion_state(c) {
        v["motion"] = m;
    }
    if let Some(mid) = c.extra.get("mid") {
        v["mid"] = json!({"occurrence": mid["occurrence"], "frame": mid["frame"]["label"]});
    }
    for (key, out) in [("min", "least"), ("max", "most")] {
        if let Some(x) = c.extra.get(key) {
            v[out] = x.clone();
        }
    }
}
