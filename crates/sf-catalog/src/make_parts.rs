//! `catalog.make` for the standard parts that are not threaded fasteners: pins, ball bearings,
//! retaining rings, parallel keys, O-rings and structural profiles. Each is built from ordinary
//! features (primitives, sketches, extrusions and a pattern) whose sizes are expressions over the
//! part's parameters, so changing a parameter changes the part.
//!
//! Where things are: the axis of a round part, and the length of a long one, is the Z axis, and
//! the part stands on z = 0 (a pin, key, ring, bearing or O-ring lies on the XY plane; a profile
//! runs from z = 0 to z = length).
//!
//! What is left out, by family:
//! - pins: the chamfers and rounded ends; a slotted spring pin is a tube of its nominal diameter
//!   (not the larger one before it is driven in) with a straight slot as wide as its wall on the +X
//!   side;
//! - bearings: everything the standard does not give. The part is three bodies: the outer ring
//!   and the inner ring (plain rings without the ball grooves, each a fifth of the section
//!   (D - d) / 2 thick) and the balls (a quarter of (D - d) across, on the circle half way between
//!   bore and outside, as many as fit with room between them); no cage, no seals;
//! - retaining rings: the lugs and their holes. A ring is an annulus of the table's width b and
//!   thickness s, from its free diameter d3 (inside for a shaft ring, outside for a bore ring),
//!   with a straight gap a quarter of d1 wide cut on the +X side;
//! - keys: the chamfers of the edges;
//! - profiles: the kinds of `make_profiles` have their radii; the angle `en10056`, the channel `upn`
//!   and the round tube `chs` keep sharp corners (the tube has none), and the taper of a UPN's
//!   flanges is not modelled.

use serde_json::json;
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_standards::parts::{PartKind, Row, TAPER};

use crate::make::{Builder, finish, num};

/// How many balls a bearing gets: as many as fit on the pitch circle with their centres at least
/// 1 / 0.6 ball diameters apart along it, and never fewer than 6.
pub(crate) fn ball_count(bore: f64, outside: f64) -> u32 {
    let pitch = (bore + outside) / 2.0;
    let ball = (outside - bore) / 4.0;
    let n = (0.6 * std::f64::consts::PI * pitch / ball).floor();
    if n < 6.0 { 6 } else { n as u32 }
}

pub(crate) fn value(row: &Row, name: &str, k: &PartKind) -> Result<f64, CommandError> {
    row.get(name).ok_or_else(|| {
        CommandError::new(
            "catalog_build_failed",
            format!(
                "The table of {} has no {name} for {}.",
                k.standard, row.size
            ),
        )
    })
}

/// A parameter whose value is an expression over the others.
pub(crate) fn derived(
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

/// A primitive (`box`, `cylinder`, `cone`, `sphere`, `torus`); returns its feature id.
#[allow(clippy::too_many_arguments)]
pub(crate) fn primitive(
    b: &Builder,
    s: &mut Session,
    name: &str,
    kind: &str,
    sizes: [&str; 3],
    origin: [&str; 3],
    operation: &str,
    body: &str,
) -> Result<i64, CommandError> {
    let mut args = json!({"name": name, "kind": kind, "a": sizes[0], "b": sizes[1],
                          "c": sizes[2], "origin": origin, "operation": operation});
    if !body.is_empty() {
        args["body_name"] = json!(body);
    }
    let out = b.call(s, "feature.add_primitive", args)?;
    Ok(out["feature"].as_i64().unwrap_or(0))
}

/// A box from the corner `origin`, `x` by `y` by `z`.
pub(crate) fn block(
    b: &Builder,
    s: &mut Session,
    name: &str,
    size: [&str; 3],
    origin: [&str; 3],
    operation: &str,
) -> Result<(), CommandError> {
    primitive(b, s, name, "box", size, origin, operation, "").map(|_| ())
}

/// A ring on the XY plane between two diameters (each an expression, with its value now),
/// extruded `height` up as a body of its own.
pub(crate) fn ring_body(
    b: &Builder,
    s: &mut Session,
    name: &str,
    outer: (&str, f64),
    inner: (&str, f64),
    height: &str,
) -> Result<(), CommandError> {
    let made = b.call(
        s,
        "sketch.new",
        json!({"plane": "XY", "name": format!("{name} sketch")}),
    )?;
    let sk = made["sketch"].as_i64().unwrap_or(0);
    let origin = made["origin_point"].clone();
    for (expr, val) in [outer, inner] {
        let c = b.call(
            s,
            "sketch.add_circle",
            json!({"sketch": sk, "center": [0.0, 0.0], "radius": val / 2.0}),
        )?;
        let id = c["entities"][0].clone();
        let centre = c["points"][0].clone();
        b.call(
            s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "coincident", "points": [origin, centre]}),
        )?;
        b.call(
            s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "diameter", "entities": [id], "expression": expr}),
        )?;
    }
    b.call(
        s,
        "feature.add_extrude",
        json!({"name": name, "sketch_id": sk, "distance": height,
               "operation": "new", "body_name": name}),
    )
    .map(|_| ())
}

pub(crate) fn build(
    b: &Builder,
    s: &mut Session,
    k: &PartKind,
    row: &Row,
    length: Option<f64>,
) -> Result<(), CommandError> {
    if let Some(done) = crate::make_profiles::build(b, s, k, row, length)
        .or_else(|| crate::make_rolling::build(b, s, k, row))
    {
        return done;
    }
    let std = k.standard;
    let v = |name: &str| value(row, name, k);
    let l = length.unwrap_or(0.0);
    let mut material = "Steel, Mild";
    match k.id {
        "iso2338" | "iso8734" => {
            b.param(s, "diameter", v("d")?, &format!("d, {std}"))?;
            b.param(s, "length", l, &format!("l, {std}"))?;
            primitive(
                b,
                s,
                "Pin",
                "cylinder",
                ["diameter / 2", "length", "0"],
                ["0", "0", "0"],
                "join",
                "",
            )?;
        }
        "iso2339" => {
            b.param(
                s,
                "diameter",
                v("d")?,
                &format!("d at the small end, {std}"),
            )?;
            b.param(s, "length", l, &format!("l, {std}"))?;
            derived(
                b,
                s,
                "taper",
                &num(TAPER),
                "",
                "the diameter grows by 1 over this length (1:50)",
            )?;
            primitive(
                b,
                s,
                "Pin",
                "cone",
                ["diameter / 2", "(diameter + length / taper) / 2", "length"],
                ["0", "0", "0"],
                "join",
                "",
            )?;
        }
        "iso8752" | "iso13337" => {
            b.param(s, "diameter", v("d")?, &format!("d, {std}"))?;
            b.param(s, "wall", v("s")?, &format!("s, {std}"))?;
            b.param(s, "length", l, &format!("l, {std}"))?;
            primitive(
                b,
                s,
                "Pin",
                "cylinder",
                ["diameter / 2", "length", "0"],
                ["0", "0", "0"],
                "join",
                "",
            )?;
            primitive(
                b,
                s,
                "Bore",
                "cylinder",
                ["diameter / 2 - wall", "length + 2", "0"],
                ["0", "0", "-1"],
                "cut",
                "",
            )?;
            block(
                b,
                s,
                "Slot",
                ["diameter / 2 + 1", "wall", "length + 2"],
                ["0", "-wall / 2", "-1"],
                "cut",
            )?;
        }
        "iso15" => {
            let (d, od) = (v("d")?, v("D")?);
            b.param(s, "bore", d, &format!("d, {std}"))?;
            b.param(s, "outer_diameter", od, &format!("D, {std}"))?;
            b.param(s, "width", v("B")?, &format!("B, {std}"))?;
            derived(
                b,
                s,
                "ring_thickness",
                "(outer_diameter - bore) / 10",
                "mm",
                "drawn: a fifth of the section, not from the standard",
            )?;
            derived(
                b,
                s,
                "ball_diameter",
                "(outer_diameter - bore) / 4",
                "mm",
                "drawn: half the section, not from the standard",
            )?;
            derived(
                b,
                s,
                "pitch_diameter",
                "(outer_diameter + bore) / 2",
                "mm",
                "the circle of the ball centres",
            )?;
            derived(
                b,
                s,
                "balls",
                &ball_count(d, od).to_string(),
                "",
                "drawn: as many as fit with room between them",
            )?;
            // the balls first: a pattern makes the part one body, so it comes before the rings
            let ball = primitive(
                b,
                s,
                "Ball",
                "sphere",
                ["ball_diameter / 2", "0", "0"],
                ["pitch_diameter / 2", "0", "width / 2"],
                "new",
                "Balls",
            )?;
            b.call(
                s,
                "feature.add_pattern",
                json!({"name": "Balls", "mode": "circular", "parents": [ball],
                       "count1": "balls", "axis": "Z", "full_circle": true}),
            )?;
            let t = (od - d) / 10.0;
            ring_body(
                b,
                s,
                "Outer ring",
                ("outer_diameter", od),
                ("outer_diameter - 2 * ring_thickness", od - 2.0 * t),
                "width",
            )?;
            ring_body(
                b,
                s,
                "Inner ring",
                ("bore + 2 * ring_thickness", d + 2.0 * t),
                ("bore", d),
                "width",
            )?;
        }
        "din471" | "din472" => {
            b.param(s, "nominal_diameter", v("d1")?, &format!("d1, {std}"))?;
            b.param(s, "thickness", v("s")?, &format!("s, {std}"))?;
            b.param(s, "radial_width", v("b")?, &format!("b, {std}"))?;
            derived(
                b,
                s,
                "gap",
                "nominal_diameter / 4",
                "mm",
                "drawn: the opening, not from the standard",
            )?;
            if k.id == "din471" {
                b.param(s, "inner_diameter", v("d3")?, &format!("d3 (free), {std}"))?;
                derived(
                    b,
                    s,
                    "outer_diameter",
                    "inner_diameter + 2 * radial_width",
                    "mm",
                    "d3 + 2 b",
                )?;
            } else {
                b.param(s, "outer_diameter", v("d3")?, &format!("d3 (free), {std}"))?;
                derived(
                    b,
                    s,
                    "inner_diameter",
                    "outer_diameter - 2 * radial_width",
                    "mm",
                    "d3 - 2 b",
                )?;
            }
            primitive(
                b,
                s,
                "Ring",
                "cylinder",
                ["outer_diameter / 2", "thickness", "0"],
                ["0", "0", "0"],
                "join",
                "",
            )?;
            primitive(
                b,
                s,
                "Bore",
                "cylinder",
                ["inner_diameter / 2", "thickness + 2", "0"],
                ["0", "0", "-1"],
                "cut",
                "",
            )?;
            block(
                b,
                s,
                "Gap",
                ["outer_diameter / 2 + 1", "gap", "thickness + 2"],
                ["0", "-gap / 2", "-1"],
                "cut",
            )?;
        }
        "din6885" => {
            b.param(s, "width", v("b")?, &format!("b, {std}"))?;
            b.param(s, "height", v("h")?, &format!("h, {std}"))?;
            b.param(s, "length", l, &format!("l, {std}"))?;
            block(
                b,
                s,
                "Key",
                ["length - width", "width", "height"],
                ["-(length - width) / 2", "-width / 2", "0"],
                "join",
            )?;
            for (name, x) in [
                ("End 1", "-(length - width) / 2"),
                ("End 2", "(length - width) / 2"),
            ] {
                primitive(
                    b,
                    s,
                    name,
                    "cylinder",
                    ["width / 2", "height", "0"],
                    [x, "0", "0"],
                    "join",
                    "",
                )?;
            }
        }
        "iso3601" | "iso3601_metric" => {
            material = "Rubber, EPDM";
            b.param(s, "inside_diameter", v("d1")?, &format!("d1, {std}"))?;
            b.param(s, "cross_section", v("d2")?, &format!("d2, {std}"))?;
            primitive(
                b,
                s,
                "O-ring",
                "torus",
                [
                    "(inside_diameter + cross_section) / 2",
                    "cross_section / 2",
                    "0",
                ],
                ["0", "0", "cross_section / 2"],
                "join",
                "",
            )?;
        }
        "chs" => {
            b.param(s, "diameter", v("D")?, &format!("D, {std}"))?;
            b.param(s, "wall", v("t")?, &format!("t, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            primitive(
                b,
                s,
                "Tube",
                "cylinder",
                ["diameter / 2", "length", "0"],
                ["0", "0", "0"],
                "join",
                "",
            )?;
            primitive(
                b,
                s,
                "Bore",
                "cylinder",
                ["diameter / 2 - wall", "length + 2", "0"],
                ["0", "0", "-1"],
                "cut",
                "",
            )?;
        }
        "en10056" => {
            b.param(s, "leg", v("a")?, &format!("a, {std}"))?;
            b.param(s, "thickness", v("t")?, &format!("t, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            block(
                b,
                s,
                "Leg along X",
                ["leg", "thickness", "length"],
                ["0", "0", "0"],
                "join",
            )?;
            block(
                b,
                s,
                "Leg along Y",
                ["thickness", "leg", "length"],
                ["0", "0", "0"],
                "join",
            )?;
        }
        "en10058" => {
            b.param(s, "width", v("b")?, &format!("b, {std}"))?;
            b.param(s, "thickness", v("t")?, &format!("t, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            block(
                b,
                s,
                "Bar",
                ["width", "thickness", "length"],
                ["-width / 2", "-thickness / 2", "0"],
                "join",
            )?;
        }
        "upn" => {
            b.param(s, "height", v("h")?, &format!("h, {std}"))?;
            b.param(s, "flange_width", v("b")?, &format!("b, {std}"))?;
            b.param(s, "web_thickness", v("tw")?, &format!("tw, {std}"))?;
            b.param(s, "flange_thickness", v("tf")?, &format!("tf, {std}"))?;
            b.param(s, "length", l, "cut length")?;
            // a UPN has the back of its web on x = 0
            let (web_x, flange_x) = ("0", "0");
            block(
                b,
                s,
                "Web",
                ["web_thickness", "height", "length"],
                [web_x, "-height / 2", "0"],
                "join",
            )?;
            block(
                b,
                s,
                "Top flange",
                ["flange_width", "flange_thickness", "length"],
                [flange_x, "height / 2 - flange_thickness", "0"],
                "join",
            )?;
            block(
                b,
                s,
                "Bottom flange",
                ["flange_width", "flange_thickness", "length"],
                [flange_x, "-height / 2", "0"],
                "join",
            )?;
        }
        other => {
            return Err(CommandError::new(
                "catalog_build_failed",
                format!("The catalogue cannot make `{other}` yet."),
            ));
        }
    }
    finish(b, s, material)
}
