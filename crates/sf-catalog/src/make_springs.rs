//! `catalog.make` for the springs, built with the Coil feature (a round wire carried along a
//! helix, its section in the plane through the axis) and ordinary features for the ends:
//!
//! - compression: an end coil of one turn (closed: [`generator::closed_pitch`], a twentieth more than
//!   the wire, so the turns do not touch in the model), the active coils at the pitch the free
//!   length leaves, and the other end coil; each coil starts on the +X side of the axis, so the
//!   part is turned (Move) to bring the end of the body there before the last coil, and turned
//!   back after it. Ground ends are two box cuts at z = 0 and z = free length. Where two coils
//!   meet, the second starts [`OVERLAP`] wire diameters lower than the first ends, so the two
//!   overlap and are one solid (coils that only touch would stay two);
//! - extension: the body close wound, with a full loop at each end (a coil of one turn about a
//!   line square to the axis), the loop's plane through the axis;
//! - torsion: the body close wound, with a straight leg along the coil's tangent at each end
//!   (circles on the XZ plane extruded from the coil's end faces, whose circles they share; the
//!   part is turned to bring the coil's end to +X for the second).
//!
//! The axis is the Z axis and the spring stands on z = 0. Every size is a parameter.

use serde_json::json;
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_standards::data::Generator;

use crate::generators::{self as generator, Values};
use crate::make::{Builder, num};

/// How far the start of a coil is put into the end of the one before it, in wire diameters (so
/// the two overlap and fuse).
pub const OVERLAP: f64 = 0.25;

fn param(
    b: &Builder,
    s: &mut Session,
    name: &str,
    expression: &str,
    unit: &str,
    comment: &str,
) -> Result<(), CommandError> {
    b.call(
        s,
        "param.set",
        json!({"name": name, "expression": expression, "unit": unit, "comment": comment}),
    )
    .map(|_| ())
}

/// A coil of round wire about the Z axis from height `z` (an expression), `turns` turns at
/// `pitch` (expressions).
fn coil(
    b: &Builder,
    s: &mut Session,
    name: &str,
    z: &str,
    pitch: &str,
    turns: &str,
) -> Result<(), CommandError> {
    b.call(
        s,
        "feature.add_coil",
        json!({"name": name, "shape": "round", "wire_diameter": "wire_diameter",
               "radius": "mean_diameter / 2", "pitch": pitch, "turns": turns,
               "origin": ["0", "0", z], "operation": "join"}),
    )
    .map(|_| ())
}

fn turn_part(b: &Builder, s: &mut Session, name: &str, degrees: &str) -> Result<(), CommandError> {
    b.call(s, "feature.add_move", json!({"name": name, "rz": degrees}))
        .map(|_| ())
}

/// A box cut that takes away everything below z = `at` (`below`) or above it, across the spring.
fn level(
    b: &Builder,
    s: &mut Session,
    name: &str,
    at: &str,
    below: bool,
) -> Result<(), CommandError> {
    let z = if below {
        format!("{at} - 2 * wire_diameter")
    } else {
        at.to_owned()
    };
    b.call(
        s,
        "feature.add_primitive",
        json!({"name": name, "kind": "box",
               "a": "mean_diameter + 4 * wire_diameter", "b": "mean_diameter + 4 * wire_diameter",
               "c": "2 * wire_diameter",
               "origin": ["-(mean_diameter / 2 + 2 * wire_diameter)",
                          "-(mean_diameter / 2 + 2 * wire_diameter)", z],
               "operation": "cut"}),
    )
    .map(|_| ())
}

pub(crate) fn build(
    b: &Builder,
    s: &mut Session,
    g: &Generator,
    v: &Values,
) -> Result<(), CommandError> {
    let d = v.num("wire_diameter");
    param(
        b,
        s,
        "closed_pitch",
        "wire_diameter * 1.05",
        "mm",
        "pitch of a closed coil as drawn: a twentieth more than the wire, so the turns do not touch",
    )?;
    match g.id.as_str() {
        "compression_spring" => {
            let ends = v.word("ends");
            let (pitch, z0) = match ends {
                "open" => (
                    "(free_length - wire_diameter) / active_coils",
                    "wire_diameter / 2",
                ),
                "closed" => (
                    "(free_length - wire_diameter - 2 * closed_pitch) / active_coils",
                    "wire_diameter / 2",
                ),
                _ => ("(free_length - 2 * closed_pitch) / active_coils", "0"),
            };
            param(b, s, "pitch", pitch, "mm", "pitch of the active coils")?;
            param(
                b,
                s,
                "start",
                z0,
                "mm",
                "height of the helix's start (ground ends are cut flat at 0)",
            )?;
            if ends == "open" {
                coil(b, s, "Coils", "start", "pitch", "active_coils")?;
            } else {
                param(
                    b,
                    s,
                    "overlap",
                    &format!("{} * wire_diameter", num(OVERLAP)),
                    "mm",
                    "how far a coil starts inside the end of the one before, so they are one solid",
                )?;
                coil(b, s, "Bottom end coil", "start", "closed_pitch", "1")?;
                coil(
                    b,
                    s,
                    "Active coils",
                    "start + closed_pitch - overlap",
                    "pitch",
                    "active_coils",
                )?;
                // the next coil starts on the +X side: bring the body's end there and back
                turn_part(b, s, "Turn to the body's end", "-active_coils * 360")?;
                coil(
                    b,
                    s,
                    "Top end coil",
                    "start + closed_pitch + active_coils * pitch",
                    "closed_pitch",
                    "1",
                )?;
                turn_part(b, s, "Turn back", "active_coils * 360")?;
            }
            if ends == "closed_ground" {
                level(b, s, "Ground bottom", "0", true)?;
                level(b, s, "Ground top", "free_length", false)?;
            }
        }
        "extension_spring" => {
            param(
                b,
                s,
                "start",
                "wire_diameter / 2",
                "mm",
                "height of the helix's start",
            )?;
            param(
                b,
                s,
                "body_end",
                "start + active_coils * closed_pitch",
                "mm",
                "height of the helix's end",
            )?;
            coil(b, s, "Body", "start", "closed_pitch", "active_coils")?;
            // the loops: rings of one turn about a line square to the axis (the Y axis), in the
            // plane through the axis and the coil's end (the XZ plane: the part is turned to bring
            // the body's end there and back), a little beyond the body so they meet it at the
            // ends of the wire
            for (name, z, at_end) in [
                ("Bottom loop", "start - 0.3 * mean_diameter / 2", false),
                ("Top loop", "body_end + 0.3 * mean_diameter / 2", true),
            ] {
                if at_end {
                    turn_part(b, s, "Turn to the body's end", "-active_coils * 360")?;
                }
                b.call(
                    s,
                    "feature.add_coil",
                    json!({"name": name, "shape": "round", "wire_diameter": "wire_diameter",
                           "radius": "mean_diameter / 2", "pitch": "closed_pitch", "turns": "1",
                           "origin": ["0", "-closed_pitch / 2", z], "axis": ["0", "1", "0"],
                           "operation": "join"}),
                )?;
                if at_end {
                    turn_part(b, s, "Turn back", "active_coils * 360")?;
                }
            }
        }
        "torsion_spring" => {
            param(
                b,
                s,
                "start",
                "wire_diameter / 2",
                "mm",
                "height of the helix's start",
            )?;
            param(
                b,
                s,
                "body_end",
                "start + body_coils * closed_pitch",
                "mm",
                "height of the helix's end",
            )?;
            coil(b, s, "Body", "start", "closed_pitch", "body_coils")?;
            let r = v.num("mean_diameter") / 2.0;
            // a leg leaves each end along the coil's tangent: back from the start (-Y at +X), on
            // from the end (the part turned to bring the end to +X, and back). Each is a circle on
            // the XZ plane.
            for (name, length, at_end) in [("Leg 1", "leg1", false), ("Leg 2", "leg2", true)] {
                if v.num(length) <= 0.0 {
                    continue;
                }
                if at_end {
                    turn_part(b, s, "Turn to the body's end", "-body_coils * 360")?;
                }
                let made = b.call(
                    s,
                    "sketch.new",
                    json!({"plane": "XZ", "name": format!("{name} sketch")}),
                )?;
                let sk = made["sketch"].as_i64().unwrap_or(0);
                let zv = if at_end {
                    d / 2.0 + v.num("body_coils") * generator::closed_pitch(d)
                } else {
                    d / 2.0
                };
                let c = b.call(
                    s,
                    "sketch.add_circle",
                    json!({"sketch": sk, "center": [r, zv], "radius": d / 2.0}),
                )?;
                b.call(
                    s,
                    "sketch.constrain",
                    json!({"sketch": sk, "kind": "diameter", "entities": [c["entities"][0]],
                           "expression": "wire_diameter"}),
                )?;
                // the plane XZ faces -Y: the first leg runs along its normal (back from the
                // start), the second against it; each starts on the coil's end face, whose circle
                // it shares (the tests check that the part is one solid and where each leg ends)
                b.call(
                    s,
                    "feature.add_extrude",
                    json!({"name": name, "sketch_id": sk, "distance": length,
                           "reversed": at_end, "operation": "join"}),
                )?;
                if at_end {
                    turn_part(b, s, "Turn back", "body_coils * 360")?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}
