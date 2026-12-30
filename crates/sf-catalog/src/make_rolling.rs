//! `catalog.make` for the roller bearings (cylindrical `iso15_nu`, tapered `iso355`) and the radial
//! shaft seal `iso6194`.
//!
//! What is left out, as for the ball bearing of `make_parts`: everything the standard does not
//! give. A roller bearing is three bodies: the outer ring and the inner ring (plain rings without
//! raceways or ribs, each (D - d) / 10 thick, as for the ball
//! bearing) and the rollers, straight cylinders 0.28 of (D - d) across and 0.7 of the width long on
//! the circle half way between bore and outside, as many as fit with room between them. The
//! rollers of a tapered bearing are conical in the real part and its rings are sloped; here they
//! are straight. A shaft seal is one plain ring of the three sizes of the table: no lip, spring or
//! metal case.

use serde_json::json;
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_standards::parts::{PartKind, Row};

use crate::make::{Builder, finish};
use crate::make_parts::{derived, primitive, ring_body, value};

/// The share of the section (D - d) a roller is across.
pub(crate) const ROLLER_SHARE: f64 = 0.28;
/// The share of the width a roller is long.
pub(crate) const ROLLER_LENGTH_SHARE: f64 = 0.7;

/// How many rollers a roller bearing gets: as many as fit on the pitch circle with their centres at
/// least 1 / 0.6 roller diameters apart along it, and never fewer than 6.
pub(crate) fn roller_count(bore: f64, outside: f64) -> u32 {
    let pitch = (bore + outside) / 2.0;
    let roller = ROLLER_SHARE * (outside - bore);
    let n = (0.6 * std::f64::consts::PI * pitch / roller).floor();
    if n < 6.0 { 6 } else { n as u32 }
}

/// Make a roller bearing or shaft seal, or `None` for any other kind.
pub(crate) fn build(
    b: &Builder,
    s: &mut Session,
    k: &PartKind,
    row: &Row,
) -> Option<Result<(), CommandError>> {
    match k.id {
        "iso15_nu" | "iso355" => Some(roller_bearing(b, s, k, row)),
        "iso6194" => Some(shaft_seal(b, s, k, row)),
        _ => None,
    }
}

fn roller_bearing(
    b: &Builder,
    s: &mut Session,
    k: &PartKind,
    row: &Row,
) -> Result<(), CommandError> {
    let std = k.standard;
    let (d, od) = (value(row, "d", k)?, value(row, "D", k)?);
    let (wname, w) = if k.id == "iso355" {
        ("T", value(row, "T", k)?)
    } else {
        ("B", value(row, "B", k)?)
    };
    b.param(s, "bore", d, &format!("d, {std}"))?;
    b.param(s, "outer_diameter", od, &format!("D, {std}"))?;
    b.param(s, "width", w, &format!("{wname}, {std}"))?;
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
        "roller_diameter",
        &format!("(outer_diameter - bore) * {ROLLER_SHARE}"),
        "mm",
        "drawn: not from the standard",
    )?;
    derived(
        b,
        s,
        "roller_length",
        &format!("width * {ROLLER_LENGTH_SHARE}"),
        "mm",
        "drawn: not from the standard",
    )?;
    derived(
        b,
        s,
        "pitch_diameter",
        "(outer_diameter + bore) / 2",
        "mm",
        "the circle of the roller centres",
    )?;
    derived(
        b,
        s,
        "rollers",
        &roller_count(d, od).to_string(),
        "",
        "drawn: as many as fit with room between them",
    )?;
    let roller = primitive(
        b,
        s,
        "Roller",
        "cylinder",
        ["roller_diameter / 2", "roller_length", "0"],
        ["pitch_diameter / 2", "0", "(width - roller_length) / 2"],
        "new",
        "Rollers",
    )?;
    b.call(
        s,
        "feature.add_pattern",
        json!({"name": "Rollers", "mode": "circular", "parents": [roller],
               "count1": "rollers", "axis": "Z", "full_circle": true}),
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
    finish(b, s, "Steel, Mild")
}

fn shaft_seal(b: &Builder, s: &mut Session, k: &PartKind, row: &Row) -> Result<(), CommandError> {
    let std = k.standard;
    let (d1, d2) = (value(row, "d1", k)?, value(row, "d2", k)?);
    b.param(s, "shaft_diameter", d1, &format!("d1, {std}"))?;
    b.param(s, "outer_diameter", d2, &format!("d2, {std}"))?;
    b.param(s, "width", value(row, "b", k)?, &format!("b, {std}"))?;
    ring_body(
        b,
        s,
        "Seal",
        ("outer_diameter", d2),
        ("shaft_diameter", d1),
        "width",
    )?;
    finish(b, s, "Rubber, EPDM")
}
