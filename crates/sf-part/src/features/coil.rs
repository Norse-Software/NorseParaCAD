//! A coil: a wire carried along a helix, as a spring, a worm or a helical rib.

use sf_kernel::CoilProfile;

use super::Header;
use super::primitive::operation;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};

/// The turn that takes the Z axis to `to` (a unit vector), as an axis and an angle in degrees.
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

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let value =
        |key: &str, default: &str| ctx.evaluate(&text(f, key, default), &format!("{name} {key}"));
    let radius = value("radius", "10")?;
    let pitch = value("pitch", "5")?;
    let turns = value("turns", "5")?;
    let shape = text(f, "shape", "round");
    let (profile, wire_width, wire_height) = match shape.as_str() {
        "round" => {
            let d = value("wire_diameter", "2")?;
            if d <= 0.0 {
                return fail(format!(
                    "{name}: the wire diameter must be positive, not {d}"
                ));
            }
            (
                CoilProfile::Round {
                    wire_radius: d / 2.0,
                },
                d,
                d,
            )
        }
        "rectangular" => {
            let w = value("width", "3")?;
            let h = value("height", "2")?;
            if w <= 0.0 || h <= 0.0 {
                return fail(format!(
                    "{name}: the wire's width and height must be positive, not {w} and {h}"
                ));
            }
            (
                CoilProfile::Rectangular {
                    width: w,
                    height: h,
                },
                w,
                h,
            )
        }
        other => {
            return fail(format!(
                "{name}: the wire is `round` or `rectangular`, not `{other}`"
            ));
        }
    };
    let left = match text(f, "handedness", "right").as_str() {
        "right" => false,
        "left" => true,
        other => {
            return fail(format!(
                "{name}: the handedness is `right` or `left`, not `{other}`"
            ));
        }
    };
    if pitch <= 0.0 {
        return fail(format!("{name}: the pitch must be positive, not {pitch}"));
    }
    if wire_height >= pitch {
        let what = if shape == "round" {
            "wire diameter"
        } else {
            "wire height"
        };
        return fail(format!(
            "{name}: the {what} {wire_height} must be below the pitch {pitch}, or the turns would overlap"
        ));
    }
    if radius <= wire_width / 2.0 {
        return fail(format!(
            "{name}: the radius {radius} must exceed half the wire's {} ({})",
            if shape == "round" {
                "diameter"
            } else {
                "width"
            },
            wire_width / 2.0
        ));
    }
    if !(turns > 0.0 && turns < 200.0) {
        return fail(format!(
            "{name}: the number of turns must be above 0 and below 200, not {turns}"
        ));
    }

    let vector = |key: &str, default: [&str; 3]| -> Built<[f64; 3]> {
        let given = f.get(key).and_then(|v| v.as_array());
        let mut out = [0.0; 3];
        for (i, slot) in out.iter_mut().enumerate() {
            let source = given
                .and_then(|a| a.get(i))
                .map_or_else(|| default[i].to_owned(), sf_core::params::py_str);
            *slot = ctx.evaluate(&source, &format!("{name} {key}"))?;
        }
        Ok(out)
    };
    let origin = vector("origin", ["0", "0", "0"])?;
    let axis = vector("axis", ["0", "0", "1"])?;
    let length = axis.iter().map(|c| c * c).sum::<f64>().sqrt();
    if length < 1e-9 {
        return fail(format!("{name}: the axis needs a direction, not [0, 0, 0]"));
    }
    let axis = axis.map(|c| c / length);

    let mut coil = sf_kernel::coil_solid(
        profile,
        radius,
        pitch,
        turns,
        left,
        flag(f, "ground_ends", false),
    )
    .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    if let Some((a, angle)) = turn_z_to(axis) {
        coil = sf_kernel::rotate(&coil, [0.0; 3], a, angle)
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    }
    let coil =
        sf_kernel::translate(&coil, origin).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    ctx.apply(
        coil,
        operation(head, f)?,
        head.id,
        "",
        &text(f, "body_name", ""),
    )
}
