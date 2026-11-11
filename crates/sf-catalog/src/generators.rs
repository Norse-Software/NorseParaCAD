//! The generator kinds of the catalogue (gears, springs, sprockets): parts made from parameters
//! by the formulas of `sf_standards::{gears, springs, drives}`, not picked from a table of sizes.
//!
//! What a kind is and which parameters it takes is data (`sf_standards::data::generators`, from
//! `data/generators.toml`). Here: the parameters a command was given, checked against that schema
//! (an error names the parameter), the numbers the formulas give for them (the read-out of the
//! window and of `catalog.dimensions`), and the outline of the teeth as curves a sketch draws.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use serde_json::{Map, Value, json};
use sf_core::command::CommandError;
use sf_standards::data::{self, Generator, ParamValue};
use sf_standards::drives::Sprocket;
use sf_standards::gears::{self, Gear, Helical, Rack};
use sf_standards::springs::{self, Compression, Ends, Extension, Torsion};

/// Kinds that are asked for often but not made yet, and why: an answer in words instead of
/// "there is no such kind".
pub const NOT_YET: &[(&str, &str)] = &[
    (
        "bevel_gear",
        "Straight bevel gears are not made yet: their teeth lie on a cone and need sections on the back cone, which the loft of the catalogue does not draw. The pitch cone sizes are given by the formulas of sf_standards::gears::Bevel.",
    ),
    (
        "worm",
        "Worms and worm wheels are not made yet: the worm thread needs a sweep of a trapezoid along a helix and the wheel a throated rim, which the catalogue does not build. The sizes are given by the formulas of sf_standards::gears::Worm.",
    ),
    (
        "worm_wheel",
        "Worms and worm wheels are not made yet: the worm thread needs a sweep of a trapezoid along a helix and the wheel a throated rim, which the catalogue does not build. The sizes are given by the formulas of sf_standards::gears::Worm.",
    ),
];

/// The generator kind called this: its id (`spur_gear`) or its name (`Spur gear`).
pub fn find(name: &str) -> Option<&'static Generator> {
    let key = |s: &str| s.to_lowercase().replace([' ', '_', '-'], "");
    data::generators()
        .iter()
        .find(|g| key(&g.id) == key(name) || key(&g.name) == key(name))
}

/// Why a kind that is not made yet is not, for a name that asks for one.
pub fn not_yet(name: &str) -> Option<&'static str> {
    let key = |s: &str| s.to_lowercase().replace([' ', '_', '-'], "");
    let k = key(name);
    NOT_YET
        .iter()
        .find(|(id, _)| key(id) == k || k == format!("straight{}", key(id)))
        .map(|(_, why)| *why)
}

/// The parameters of a part, every one with a value (the defaults for those not given).
#[derive(Debug, Clone, PartialEq)]
pub struct Values(pub BTreeMap<String, ParamValue>);

impl Values {
    pub fn num(&self, name: &str) -> f64 {
        self.0.get(name).and_then(ParamValue::number).unwrap_or(0.0)
    }

    pub fn whole(&self, name: &str) -> u32 {
        self.num(name).round().max(0.0) as u32
    }

    pub fn word(&self, name: &str) -> &str {
        self.0.get(name).and_then(ParamValue::word).unwrap_or("")
    }

    pub fn to_json(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(k, v)| {
                    let v = match v {
                        ParamValue::Number(x) => json!(x),
                        ParamValue::Word(w) => json!(w),
                    };
                    (k.clone(), v)
                })
                .collect(),
        )
    }
}

fn bad(name: &str, message: String, hint: String) -> CommandError {
    CommandError::new("invalid_param", message)
        .with_hint(hint)
        .with_details(json!({"param": name}))
}

/// A number written the way a person writes it.
fn n(x: f64) -> String {
    crate::make::num(x)
}

/// The parameters given, checked against the kind's schema, with the defaults for the rest. An
/// unknown name, a value of the wrong kind or one outside its limits is refused with the name of
/// the parameter, and then the checks between parameters (see [`check`]).
pub fn values(g: &Generator, given: Option<&Map<String, Value>>) -> Result<Values, CommandError> {
    let mut out = BTreeMap::new();
    for p in &g.params {
        out.insert(p.name.clone(), p.default.clone());
    }
    let names = || {
        g.params
            .iter()
            .map(|p| format!("`{}`", p.name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    for (key, v) in given.into_iter().flatten() {
        let Some(p) = g.param(key) else {
            return Err(CommandError::new(
                "unknown_param",
                format!("`{key}` is not a parameter of a {}.", g.name.to_lowercase()),
            )
            .with_hint(format!("The parameters are: {}.", names()))
            .with_details(json!({"param": key})));
        };
        let value = match p.kind.as_str() {
            "choice" => match v.as_str() {
                Some(w) if p.choices.iter().any(|c| c == w) => ParamValue::Word(w.to_owned()),
                _ => {
                    return Err(bad(
                        key,
                        format!(
                            "`{key}` of a {} is one of {}, not {v}.",
                            g.name.to_lowercase(),
                            p.choices.join(", ")
                        ),
                        format!("`{key}`: {}.", p.what),
                    ));
                }
            },
            _ => {
                let x = v.as_f64().filter(|x| x.is_finite());
                let (lo, hi) = (p.min.unwrap_or(f64::MIN), p.max.unwrap_or(f64::MAX));
                let whole = p.kind == "whole";
                match x {
                    Some(x) if (lo..=hi).contains(&x) && (!whole || x.fract() == 0.0) => {
                        ParamValue::Number(x)
                    }
                    _ => {
                        let unit = if p.unit.is_empty() {
                            String::new()
                        } else {
                            format!(" {}", p.unit)
                        };
                        return Err(bad(
                            key,
                            format!(
                                "`{key}` of a {} must be {} from {} to {}{unit}, not {v}.",
                                g.name.to_lowercase(),
                                if whole { "a whole number" } else { "a number" },
                                n(lo),
                                n(hi),
                            ),
                            format!("`{key}`: {}.", p.what),
                        ));
                    }
                }
            }
        };
        out.insert(key.clone(), value);
    }
    let v = Values(out);
    check(g, &v)?;
    Ok(v)
}

/// The module of a gear, held to the ISO 54 series when `module_series` says so.
fn check_module(v: &Values) -> Result<(), CommandError> {
    let m = v.num("module");
    if v.word("module_series") == "iso54" && gears::module_series(m).is_none() {
        let near = gears::nearest_module(m).unwrap_or(m);
        return Err(bad(
            "module",
            format!("A module of {} mm is not in the ISO 54 series.", n(m)),
            format!(
                "The nearest module of the series is {} mm; or set `module_series` to free.",
                n(near)
            ),
        ));
    }
    Ok(())
}

/// A bore, hub and keyway that fit inside the teeth, whose root is at `root` (diameter).
fn check_bore(v: &Values, root: f64, what: &str) -> Result<(), CommandError> {
    let bore = v.num("bore");
    let hub =
        v.0.contains_key("hub_diameter")
            .then(|| v.num("hub_diameter"));
    let wall = |d: f64| d + 2.0 * keyway_depth(v).unwrap_or(0.0);
    if bore > 0.0 && wall(bore) >= root - 1e-6 {
        return Err(bad(
            "bore",
            format!(
                "A bore of {} mm{} leaves nothing of the {what}, whose root diameter is {} mm.",
                n(bore),
                if keyway_depth(v).is_some() {
                    " with its keyway"
                } else {
                    ""
                },
                n(root)
            ),
            "Make the bore smaller.".into(),
        ));
    }
    if v.word("keyway") == "din6885" && key_for(bore).is_none() {
        return Err(bad(
            "keyway",
            format!(
                "DIN 6885-1 has no key for a bore of {} mm.",
                if bore > 0.0 { n(bore) } else { "0".into() }
            ),
            "Give a bore the table has a key for (above 6 mm), or set `keyway` to none.".into(),
        ));
    }
    if let Some(h) = hub.filter(|h| *h > 0.0) {
        if v.num("hub_length") <= 0.0 {
            return Err(bad(
                "hub_length",
                "A hub needs a length: `hub_length` is 0.".into(),
                "Give `hub_length`, or set `hub_diameter` to 0 for no hub.".into(),
            ));
        }
        if h <= wall(bore) {
            return Err(bad(
                "hub_diameter",
                format!(
                    "A hub of {} mm is not larger than the bore{}.",
                    n(h),
                    if keyway_depth(v).is_some() {
                        " with its keyway"
                    } else {
                        ""
                    }
                ),
                "Make the hub larger than the bore, or 0 for no hub.".into(),
            ));
        }
        if h >= root {
            return Err(bad(
                "hub_diameter",
                format!(
                    "A hub of {} mm reaches into the teeth (root diameter {} mm).",
                    n(h),
                    n(root)
                ),
                "Make the hub smaller than the root diameter.".into(),
            ));
        }
    }
    Ok(())
}

/// The row of DIN 6885-1 for a shaft (or bore) of diameter `d`: width and height of the key.
pub fn key_for(d: f64) -> Option<(String, f64, f64)> {
    let t = data::table("din6885")?;
    t.rows.iter().find_map(|r| {
        let (from, to) = (r.get("shaft_from")?, r.get("shaft_to")?);
        if d > from && d <= to {
            Some((r.size.clone(), r.get("b")?, r.get("h")?))
        } else {
            None
        }
    })
}

/// The depth of the keyway in the hub, from the bore's edge: drawn as half the key's height plus
/// a tenth of a millimetre for clearance (the hub depth t2 of DIN 6885-1 is not in the table yet).
pub fn keyway_depth(v: &Values) -> Option<f64> {
    if v.word("keyway") != "din6885" {
        return None;
    }
    key_for(v.num("bore")).map(|(_, _, h)| h / 2.0 + 0.1)
}

fn gear_error(e: String, param: &str) -> CommandError {
    bad(
        param,
        format!("These teeth cannot be made: {e}."),
        format!("Change `{param}` (or the number of teeth)."),
    )
}

/// The spur gear (or the transverse section of a helical gear) of the parameters.
pub fn spur(v: &Values) -> Result<Gear, CommandError> {
    Gear::custom(
        v.num("module"),
        v.whole("teeth"),
        v.num("pressure_angle"),
        v.num("shift"),
        gears::ADDENDUM,
        gears::DEDENDUM,
        false,
    )
    .map_err(|e| gear_error(e, "shift"))
}

pub fn helical(v: &Values) -> Result<Helical, CommandError> {
    Helical::new(
        v.num("module"),
        v.whole("teeth"),
        v.num("helix_angle"),
        v.num("pressure_angle"),
        v.num("shift"),
    )
    .map_err(|e| gear_error(e, "shift"))
}

pub fn ring(v: &Values) -> Result<Gear, CommandError> {
    Gear::custom(
        v.num("module"),
        v.whole("teeth"),
        v.num("pressure_angle"),
        v.num("shift"),
        gears::ADDENDUM,
        gears::DEDENDUM,
        true,
    )
    .map_err(|e| gear_error(e, "shift"))
}

/// The outside diameter of a ring gear: as given, or the root diameter plus six modules.
pub fn rim_diameter(v: &Values, g: &Gear) -> f64 {
    match v.num("rim_diameter") {
        x if x > 0.0 => x,
        _ => g.root_diameter() + 6.0 * g.module(),
    }
}

pub fn rack(v: &Values) -> Result<Rack, CommandError> {
    Rack::custom(
        v.num("module"),
        v.num("pressure_angle"),
        gears::ADDENDUM,
        gears::DEDENDUM,
    )
    .map_err(|e| gear_error(e, "pressure_angle"))
}

pub fn sprocket(v: &Values) -> Result<Sprocket, CommandError> {
    Sprocket::new(
        v.num("chain_pitch"),
        v.num("roller_diameter"),
        v.whole("teeth"),
    )
    .map_err(|e| {
        bad(
            "roller_diameter",
            format!("This sprocket cannot be made: {e}."),
            "The roller diameter must be smaller than the chain pitch.".into(),
        )
    })
}

/// The tip diameter of a sprocket: as given (inside the ISO 606 range), or the middle of it.
pub fn sprocket_tip(v: &Values, s: &Sprocket) -> f64 {
    match v.num("tip_diameter") {
        x if x > 0.0 => x,
        _ => (s.tip_diameter_min() + s.tip_diameter_max()) / 2.0,
    }
}

/// The body pitch of a compression spring: what the free length leaves for each active coil,
/// with one closed coil (pitch [`closed_pitch`]) at each end unless the ends are open.
pub fn spring_pitch(v: &Values) -> f64 {
    let (d, n, l0) = (
        v.num("wire_diameter"),
        v.num("active_coils"),
        v.num("free_length"),
    );
    let e = closed_pitch(d);
    match v.word("ends") {
        "open" => (l0 - d) / n,
        "closed" => (l0 - d - 2.0 * e) / n,
        _ => (l0 - 2.0 * e) / n,
    }
}

/// The pitch of a closed (touching) coil as it is drawn: a twentieth more than the wire, so the
/// turns do not touch in the model (they would make the solid fall apart into faces that touch).
pub fn closed_pitch(d: f64) -> f64 {
    1.05 * d
}

/// The checks between parameters of a kind, after each was checked on its own.
fn check(g: &Generator, v: &Values) -> Result<(), CommandError> {
    match g.id.as_str() {
        "spur_gear" => {
            check_module(v)?;
            let gear = spur(v)?;
            outline_external(&gear)?;
            check_bore(v, gear.root_diameter(), "gear")?;
        }
        "helical_gear" => {
            check_module(v)?;
            let h = helical(v)?;
            outline_external(&h.transverse().map_err(|e| gear_error(e, "shift"))?)?;
            check_bore(v, h.transverse().map_or(0.0, |t| t.root_diameter()), "gear")?;
        }
        "internal_gear" => {
            check_module(v)?;
            let r = ring(v)?;
            outline_internal(&r)?;
            let rim = rim_diameter(v, &r);
            if rim <= r.root_diameter() + 1e-6 {
                return Err(bad(
                    "rim_diameter",
                    format!(
                        "A rim of {} mm is inside the root of the teeth ({} mm).",
                        n(rim),
                        n(r.root_diameter())
                    ),
                    "Make the rim larger than the root diameter, or 0 for the root plus six modules."
                        .into(),
                ));
            }
        }
        "rack" => {
            check_module(v)?;
            rack(v)?;
        }
        "compression_spring" | "extension_spring" | "torsion_spring" => {
            let (d, dm) = (v.num("wire_diameter"), v.num("mean_diameter"));
            if dm <= d * 1.5 {
                return Err(bad(
                    "mean_diameter",
                    format!(
                        "A mean diameter of {} mm is too small for wire of {} mm: the coil would close on its axis.",
                        n(dm),
                        n(d)
                    ),
                    "Make the mean diameter at least twice the wire (EN 13906 is written for 4 to 12 times)."
                        .into(),
                ));
            }
            if g.id == "compression_spring" {
                let p = spring_pitch(v);
                if p <= d * 1.02 {
                    let e = closed_pitch(d);
                    let shortest = match v.word("ends") {
                        "open" => d + v.num("active_coils") * 1.02 * d,
                        "closed" => d + 2.0 * e + v.num("active_coils") * 1.02 * d,
                        _ => 2.0 * e + v.num("active_coils") * 1.02 * d,
                    };
                    return Err(bad(
                        "free_length",
                        format!(
                            "A free length of {} mm is too short for {} active coils of {} mm wire: the coils would touch.",
                            n(v.num("free_length")),
                            n(v.num("active_coils")),
                            n(d)
                        ),
                        format!(
                            "Make it longer than {} mm, or use fewer coils.",
                            n(shortest)
                        ),
                    ));
                }
            }
        }
        "sprocket" => {
            let sp = sprocket(v)?;
            let tip = sprocket_tip(v, &sp);
            if v.num("tip_diameter") > 0.0
                && !(sp.tip_diameter_min() - 1e-9..=sp.tip_diameter_max() + 1e-9).contains(&tip)
            {
                return Err(bad(
                    "tip_diameter",
                    format!(
                        "A tip diameter of {} mm is outside the ISO 606 range for these teeth.",
                        n(tip)
                    ),
                    format!(
                        "Give one from {} to {} mm, or 0 for the middle.",
                        n(round3(sp.tip_diameter_min())),
                        n(round3(sp.tip_diameter_max()))
                    ),
                ));
            }
            let outline = sprocket_outline(&sp, tip)?;
            check_bore(v, outline.inner_radius * 2.0, "sprocket")?;
        }
        _ => {}
    }
    Ok(())
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// One number the formulas give, for the read-out.
#[derive(Debug, Clone, PartialEq)]
pub struct Result_ {
    pub name: &'static str,
    pub value: f64,
    pub unit: &'static str,
    pub what: &'static str,
}

fn r(name: &'static str, value: f64, unit: &'static str, what: &'static str) -> Result_ {
    Result_ {
        name,
        value,
        unit,
        what,
    }
}

/// The numbers the formulas give for the parameters (checked already by [`values`]).
pub fn results(g: &Generator, v: &Values) -> Result<Vec<Result_>, CommandError> {
    let mut out = Vec::new();
    match g.id.as_str() {
        "spur_gear" => {
            let gear = spur(v)?;
            gear_results(&gear, &mut out);
        }
        "helical_gear" => {
            let h = helical(v)?;
            let t = h.transverse().map_err(|e| gear_error(e, "shift"))?;
            gear_results(&t, &mut out);
            out.push(r(
                "transverse_module",
                h.transverse_module(),
                "mm",
                "transverse module m_n / cos beta",
            ));
            out.push(r(
                "lead",
                h.lead(),
                "mm",
                "lead: how far a tooth climbs in one turn",
            ));
            out.push(r(
                "twist",
                twist_deg(v, &h),
                "deg",
                "how far the teeth turn from one face to the other",
            ));
            out.push(r(
                "overlap_ratio",
                h.overlap_ratio(v.num("face_width")).unwrap_or(0.0),
                "",
                "overlap ratio b sin beta / (pi m_n)",
            ));
        }
        "internal_gear" => {
            let ring = ring(v)?;
            out.push(r(
                "pitch_diameter",
                ring.pitch_diameter(),
                "mm",
                "pitch diameter d = m z",
            ));
            out.push(r(
                "base_diameter",
                ring.base_diameter(),
                "mm",
                "base diameter d cos alpha",
            ));
            out.push(r(
                "tip_diameter",
                ring.tip_diameter(),
                "mm",
                "tip diameter (inside): d - 2 m (1 + x)",
            ));
            out.push(r(
                "root_diameter",
                ring.root_diameter(),
                "mm",
                "root diameter (outside the teeth): d + 2 m (1.25 - x)",
            ));
            out.push(r(
                "rim_diameter",
                rim_diameter(v, &ring),
                "mm",
                "outside diameter of the ring",
            ));
        }
        "rack" => {
            let rk = rack(v)?;
            out.push(r("pitch", rk.pitch(), "mm", "pitch pi m"));
            out.push(r(
                "length",
                rk.pitch() * f64::from(v.whole("teeth")),
                "mm",
                "length of the rack, teeth times pitch",
            ));
            out.push(r("addendum", rk.addendum(), "mm", "addendum 1.0 m"));
            out.push(r("dedendum", rk.dedendum(), "mm", "dedendum 1.25 m"));
            out.push(r(
                "tooth_thickness",
                rk.tooth_thickness(),
                "mm",
                "tooth thickness on the pitch line, pi m / 2",
            ));
        }
        "compression_spring" => {
            let (d, dm, n_) = (
                v.num("wire_diameter"),
                v.num("mean_diameter"),
                v.num("active_coils"),
            );
            let (ends, total) = match v.word("ends") {
                "open" => (Ends::ClosedNotGround, n_),
                "closed" => (Ends::ClosedNotGround, n_ + 2.0),
                _ => (Ends::ClosedGround, n_ + 2.0),
            };
            let c = Compression::new(d, dm, n_, total, v.num("shear_modulus"), ends)
                .map_err(spring_error)?;
            out.push(r("rate", c.rate(), "N/mm", "rate R = G d^4 / (8 D^3 n)"));
            out.push(r(
                "outer_diameter",
                c.outer_diameter(),
                "mm",
                "outside diameter D + d",
            ));
            out.push(r(
                "inner_diameter",
                c.inner_diameter(),
                "mm",
                "inside diameter D - d",
            ));
            out.push(r("index", c.index(), "", "spring index D / d"));
            out.push(r(
                "pitch",
                spring_pitch(v),
                "mm",
                "pitch of the active coils",
            ));
            out.push(r(
                "solid_length",
                c.solid_length(),
                "mm",
                "solid length (EN 13906-1)",
            ));
            out.push(r(
                "wire_length",
                compression_wire_length(v),
                "mm",
                "length of the wire along the helix",
            ));
        }
        "extension_spring" => {
            let e = Extension::new(
                v.num("wire_diameter"),
                v.num("mean_diameter"),
                v.num("active_coils"),
                v.num("shear_modulus"),
                v.num("initial_tension"),
            )
            .map_err(spring_error)?;
            out.push(r("rate", e.rate(), "N/mm", "rate R = G d^4 / (8 D^3 n)"));
            out.push(r(
                "body_length",
                e.body_length(),
                "mm",
                "body length (n + 1) d",
            ));
            out.push(r(
                "outer_diameter",
                v.num("mean_diameter") + v.num("wire_diameter"),
                "mm",
                "outside diameter D + d",
            ));
            out.push(r(
                "length_inside_loops",
                e.body_length() + 2.0 * (v.num("mean_diameter") - v.num("wire_diameter")),
                "mm",
                "length over the insides of the two loops",
            ));
        }
        "torsion_spring" => {
            let (d, dm) = (v.num("wire_diameter"), v.num("mean_diameter"));
            let n_ = springs::torsion_active_coils(
                v.num("body_coils"),
                v.num("leg1"),
                v.num("leg2"),
                dm,
            )
            .map_err(spring_error)?;
            let t = Torsion::new(d, dm, n_, v.num("youngs_modulus")).map_err(spring_error)?;
            out.push(r(
                "rate",
                t.rate_per_degree(),
                "N mm/deg",
                "rate per degree, E d^4 / (64 D n) in N mm per radian",
            ));
            out.push(r(
                "active_coils",
                n_,
                "",
                "active coils, the legs counted in",
            ));
            out.push(r(
                "body_length",
                (v.num("body_coils") + 1.0) * closed_pitch(d),
                "mm",
                "length of the close-wound body",
            ));
            out.push(r("outer_diameter", dm + d, "mm", "outside diameter D + d"));
        }
        "sprocket" => {
            let sp = sprocket(v)?;
            out.push(r(
                "pitch_diameter",
                sp.pitch_diameter(),
                "mm",
                "pitch diameter p / sin(180 / z)",
            ));
            out.push(r(
                "root_diameter",
                sp.root_diameter(),
                "mm",
                "root diameter d - d1",
            ));
            out.push(r(
                "tip_diameter",
                sprocket_tip(v, &sp),
                "mm",
                "tip diameter as made",
            ));
            out.push(r(
                "tip_diameter_min",
                sp.tip_diameter_min(),
                "mm",
                "smallest tip diameter of ISO 606",
            ));
            out.push(r(
                "tip_diameter_max",
                sp.tip_diameter_max(),
                "mm",
                "largest tip diameter of ISO 606",
            ));
            let o = sprocket_outline(&sp, sprocket_tip(v, &sp))?;
            out.push(r(
                "seat_radius",
                o.seat_radius,
                "mm",
                "roller seat radius, the middle of the ISO 606 range",
            ));
            out.push(r(
                "seating_angle",
                o.seating_angle_deg,
                "deg",
                "roller seating angle, the middle of the ISO 606 range",
            ));
            out.push(r(
                "flank_radius",
                o.flank_radius,
                "mm",
                "tooth flank radius, the middle of the ISO 606 range",
            ));
        }
        _ => {}
    }
    if let Some((size, b, h)) = (v.word("keyway") == "din6885")
        .then(|| key_for(v.num("bore")))
        .flatten()
    {
        out.push(r(
            "keyway_width",
            b,
            "mm",
            "keyway width b, DIN 6885-1 for the bore",
        ));
        out.push(r(
            "keyway_depth",
            keyway_depth(v).unwrap_or(h / 2.0),
            "mm",
            "keyway depth from the bore, drawn as h / 2 + 0.1",
        ));
        let _ = size;
    }
    Ok(out)
}

fn spring_error(e: String) -> CommandError {
    bad(
        "mean_diameter",
        format!("This spring cannot be made: {e}."),
        "Check the wire and mean diameters.".into(),
    )
}

fn gear_results(g: &Gear, out: &mut Vec<Result_>) {
    out.push(r(
        "pitch_diameter",
        g.pitch_diameter(),
        "mm",
        "pitch diameter d = m z",
    ));
    out.push(r(
        "base_diameter",
        g.base_diameter(),
        "mm",
        "base diameter d cos alpha",
    ));
    out.push(r(
        "tip_diameter",
        g.tip_diameter(),
        "mm",
        "tip diameter d + 2 m (1 + x)",
    ));
    out.push(r(
        "root_diameter",
        g.root_diameter(),
        "mm",
        "root diameter d - 2 m (1.25 - x)",
    ));
    out.push(r(
        "circular_pitch",
        g.circular_pitch(),
        "mm",
        "circular pitch pi m",
    ));
    out.push(r(
        "tooth_thickness",
        g.pitch_thickness(),
        "mm",
        "tooth thickness on the pitch circle",
    ));
    out.push(r(
        "tip_thickness",
        g.tip_thickness(),
        "mm",
        "tooth thickness on the tip circle",
    ));
    out.push(r(
        "min_shift",
        g.min_shift(),
        "",
        "smallest shift that avoids undercut",
    ));
}

/// How far the teeth of a helical gear turn over the face width, in degrees:
/// b tan(beta) / r, r the pitch radius (positive for a right hand: counter-clockwise going up).
pub fn twist_deg(v: &Values, h: &Helical) -> f64 {
    let t =
        v.num("face_width") * v.num("helix_angle").to_radians().tan() / (h.pitch_diameter() / 2.0);
    let sign = if v.word("hand") == "left" { -1.0 } else { 1.0 };
    sign * t.to_degrees()
}

/// The length of the wire of a compression spring as it is drawn, along the helix of every coil.
pub fn compression_wire_length(v: &Values) -> f64 {
    let (d, dm, n_) = (
        v.num("wire_diameter"),
        v.num("mean_diameter"),
        v.num("active_coils"),
    );
    let turn = |pitch: f64| (PI * dm).hypot(pitch);
    let ends = if v.word("ends") == "open" { 0.0 } else { 2.0 };
    n_ * turn(spring_pitch(v)) + ends * turn(closed_pitch(d))
}

/// The schema and the numbers of a kind, for the commands.
pub fn kind_json(g: &Generator) -> Value {
    json!({
        "id": g.id,
        "name": g.name,
        "standard": g.standard,
        "group": g.group,
        "generator": true,
        "has_length": false,
        "free_length": false,
        "sizes": [],
        "params": g.params,
        "aliases": g.aliases,
        "sources": g.provenance.source,
        "verified": g.provenance.status().as_str(),
    })
}

pub fn results_json(rs: &[Result_]) -> Value {
    Value::Object(
        rs.iter()
            .map(|x| {
                (
                    x.name.to_owned(),
                    json!({"value": x.value, "unit": x.unit, "what": x.what}),
                )
            })
            .collect(),
    )
}

// ---------------------------------------------------------------- the outline of the teeth

/// A curve of an outline in the sketch plane: a smooth curve through points, an arc about a centre
/// counter-clockwise from `a0` to `a1` (radians), or a straight line.
#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    Spline(Vec<[f64; 2]>),
    Arc {
        c: [f64; 2],
        r: f64,
        a0: f64,
        a1: f64,
    },
    Line([f64; 2], [f64; 2]),
}

impl Seg {
    /// The curve turned by `angle` (radians) about the origin.
    pub fn turned(&self, angle: f64) -> Seg {
        let rot = |p: [f64; 2]| {
            let (s, c) = angle.sin_cos();
            [c * p[0] - s * p[1], s * p[0] + c * p[1]]
        };
        match self {
            Seg::Spline(p) => Seg::Spline(p.iter().map(|q| rot(*q)).collect()),
            Seg::Arc { c, r, a0, a1 } => Seg::Arc {
                c: rot(*c),
                r: *r,
                a0: a0 + angle,
                a1: a1 + angle,
            },
            Seg::Line(a, b) => Seg::Line(rot(*a), rot(*b)),
        }
    }
}

/// The most a straight chord between two points of a flank may stray from the involute, as a
/// multiple of the module. The flank is a spline through those points, which keeps far closer.
pub const FLANK_TOLERANCE: f64 = 0.001;

/// Points of a flank of `g` from radius `r0` to `r1` (`side` +1 or -1), in equal steps of the
/// roll angle, as many as keep every chord within [`FLANK_TOLERANCE`] m of the curve.
pub fn flank_points(g: &Gear, r0: f64, r1: f64, side: i8) -> Result<Vec<[f64; 2]>, CommandError> {
    let rb = g.base_diameter() / 2.0;
    let roll = |r: f64| ((r / rb).powi(2) - 1.0).max(0.0).sqrt();
    let (t0, t1) = (roll(r0), roll(r1));
    let at = |t: f64| -> Result<[f64; 2], CommandError> {
        let r = (rb * (1.0 + t * t).sqrt()).clamp(r0.min(r1), r0.max(r1));
        let (x, y) = g.flank_point(r, side).map_err(|e| gear_error(e, "shift"))?;
        Ok([x, y])
    };
    let tol = FLANK_TOLERANCE * g.module();
    let mut n = 4;
    loop {
        let pts: Vec<[f64; 2]> = (0..=n)
            .map(|i| at(t0 + (t1 - t0) * i as f64 / n as f64))
            .collect::<Result<_, _>>()?;
        let worst = (0..n)
            .map(|i| {
                let mid = at(t0 + (t1 - t0) * (i as f64 + 0.5) / n as f64).unwrap_or(pts[i]);
                chord_distance(pts[i], pts[i + 1], mid)
            })
            .fold(0.0, f64::max);
        if worst <= tol || n >= 64 {
            return Ok(pts);
        }
        n *= 2;
    }
}

/// How far `p` is from the line through `a` and `b`.
pub fn chord_distance(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len < 1e-15 {
        return (p[0] - a[0]).hypot(p[1] - a[1]);
    }
    ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len
}

fn polar(p: [f64; 2]) -> f64 {
    p[1].atan2(p[0])
}

fn teeth_error(message: String) -> CommandError {
    bad(
        "shift",
        message,
        "Change the profile shift `shift` or the number of teeth.".into(),
    )
}

/// One tooth of an external gear and the root land after it, centred on the +x axis: the two
/// flanks (splines through points of the involute), the tip arc, the radial lines from the root
/// circle up to the base circle where the root is inside it (there is no trochoidal fillet), and
/// the root arc to where the next tooth starts. Turned `z` times round the origin, it closes.
pub fn outline_external(g: &Gear) -> Result<Vec<Seg>, CommandError> {
    let (rb, ra, rf) = (
        g.base_diameter() / 2.0,
        g.tip_diameter() / 2.0,
        g.root_diameter() / 2.0,
    );
    let z = f64::from(g.teeth());
    if g.tip_thickness() <= 1e-6 * g.module() {
        return Err(teeth_error(format!(
            "The teeth come to a point below the tip circle (tip thickness {} mm).",
            n(round3(g.tip_thickness()))
        )));
    }
    let rs = rb.max(rf);
    let lower = flank_points(g, rs, ra, -1)?;
    let upper = flank_points(g, rs, ra, 1)?;
    let (start_lo, start_hi) = (lower[0], upper[0]);
    let tip = polar(*upper.last().unwrap_or(&[ra, 0.0]));
    let root_hi = polar(start_hi);
    let land = 2.0 * PI / z - 2.0 * root_hi;
    if land <= 1e-6 {
        return Err(teeth_error(
            "The teeth meet each other below the root circle: there is no room for a root land."
                .into(),
        ));
    }
    let mut segs = vec![
        Seg::Spline(lower),
        Seg::Spline(upper),
        Seg::Arc {
            c: [0.0, 0.0],
            r: ra,
            a0: -tip,
            a1: tip,
        },
    ];
    if rf < rb - 1e-9 {
        let k = rf / rb;
        segs.push(Seg::Line([start_hi[0] * k, start_hi[1] * k], start_hi));
        segs.push(Seg::Line([start_lo[0] * k, start_lo[1] * k], start_lo));
    }
    segs.push(Seg::Arc {
        c: [0.0, 0.0],
        r: rf,
        a0: root_hi,
        a1: 2.0 * PI / z - root_hi,
    });
    Ok(segs)
}

/// One tooth of a ring gear and the space after it, the tooth centred on the +x axis: the two
/// flanks from the tip circle (inside) out to the root circle, the tip arc, and the root arc of the
/// space to where the next tooth starts.
pub fn outline_internal(g: &Gear) -> Result<Vec<Seg>, CommandError> {
    let (ra, rf) = (g.tip_diameter() / 2.0, g.root_diameter() / 2.0);
    let z = f64::from(g.teeth());
    let lower = flank_points(g, ra, rf, -1)?;
    let upper = flank_points(g, ra, rf, 1)?;
    let tip = polar(upper[0]);
    if tip <= 1e-9 {
        return Err(teeth_error(
            "The teeth of the ring come to a point at their tip circle.".into(),
        ));
    }
    let root = polar(*upper.last().unwrap_or(&[rf, 0.0]));
    if 2.0 * PI / z - 2.0 * root <= 1e-6 {
        return Err(teeth_error(
            "The teeth of the ring meet each other at the root: there is no space between them."
                .into(),
        ));
    }
    Ok(vec![
        Seg::Spline(lower),
        Seg::Spline(upper),
        Seg::Arc {
            c: [0.0, 0.0],
            r: ra,
            a0: -tip,
            a1: tip,
        },
        Seg::Arc {
            c: [0.0, 0.0],
            r: rf,
            a0: root,
            a1: 2.0 * PI / z - root,
        },
    ])
}

/// The outline of a sprocket's tooth space and the tooth after it (the space centred on the +x
/// axis), and the sizes chosen for it.
#[derive(Debug, Clone, PartialEq)]
pub struct SprocketOutline {
    pub segs: Vec<Seg>,
    pub seat_radius: f64,
    pub seating_angle_deg: f64,
    pub flank_radius: f64,
    /// The radius nearest the axis (the bottom of the seat).
    pub inner_radius: f64,
}

/// One tooth space of a roller-chain sprocket and the tooth after it: the roller seat (an arc
/// about the roller's centre on the pitch circle, as wide as the seating angle), the two flanks
/// (arcs that leave the seat's ends along its tangent, convex), and the tip arc. The seat radius,
/// seating angle and flank radius are the middle of the ISO 606 limits.
pub fn sprocket_outline(s: &Sprocket, tip_diameter: f64) -> Result<SprocketOutline, CommandError> {
    let z = 2.0 * PI / s.tooth_angle_deg().to_radians();
    let rp = s.pitch_diameter() / 2.0;
    let ri = (s.seat_radius_min() + s.seat_radius_max()) / 2.0;
    let alpha = ((s.seating_angle_min_deg() + s.seating_angle_max_deg()) / 2.0).to_radians();
    let re = (s.flank_radius_min() + s.flank_radius_max()) / 2.0;
    let ra = tip_diameter / 2.0;
    let o = [rp, 0.0];
    // the seat's upper end, and the centre of the flank that leaves it along its tangent
    let a_hi = PI - alpha / 2.0;
    let s_hi = [o[0] + ri * a_hi.cos(), o[1] + ri * a_hi.sin()];
    let u = [(s_hi[0] - o[0]) / ri, (s_hi[1] - o[1]) / ri];
    let c_hi = [s_hi[0] + re * u[0], s_hi[1] + re * u[1]];
    // where that flank meets the tip circle: the meeting nearer the seat
    let p_hi = circle_meet(c_hi, re, ra, s_hi).ok_or_else(|| {
        bad(
            "tip_diameter",
            "The flank of the teeth does not reach the tip circle.".into(),
            "Give a smaller tip diameter, or 0 for the middle of the ISO 606 range.".into(),
        )
    })?;
    let half_tooth = PI / z;
    if polar(p_hi) >= half_tooth - 1e-9 {
        return Err(bad(
            "tip_diameter",
            "The teeth come to a point below the tip circle.".into(),
            "Give a smaller tip diameter.".into(),
        ));
    }
    let mirror = |p: [f64; 2]| [p[0], -p[1]];
    let (s_lo, c_lo, p_lo) = (mirror(s_hi), mirror(c_hi), mirror(p_hi));
    let ang = |c: [f64; 2], p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
    // counter-clockwise from a0 to a1, the short way
    let short = |a0: f64, a1: f64| {
        let mut d = a1 - a0;
        while d <= -PI {
            d += 2.0 * PI;
        }
        while d > PI {
            d -= 2.0 * PI;
        }
        if d >= 0.0 { (a0, a0 + d) } else { (a0 + d, a0) }
    };
    let (f0, f1) = short(ang(c_hi, s_hi), ang(c_hi, p_hi));
    let (g0, g1) = short(ang(c_lo, s_lo), ang(c_lo, p_lo));
    let segs = vec![
        Seg::Arc {
            c: o,
            r: ri,
            a0: a_hi,
            a1: 2.0 * PI - a_hi,
        },
        Seg::Arc {
            c: c_hi,
            r: re,
            a0: f0,
            a1: f1,
        },
        Seg::Arc {
            c: c_lo,
            r: re,
            a0: g0,
            a1: g1,
        },
        Seg::Arc {
            c: [0.0, 0.0],
            r: ra,
            a0: polar(p_hi),
            a1: 2.0 * PI / z - polar(p_hi),
        },
    ];
    Ok(SprocketOutline {
        segs,
        seat_radius: ri,
        seating_angle_deg: alpha.to_degrees(),
        flank_radius: re,
        inner_radius: rp - ri,
    })
}

/// Where the circle about `c` of radius `r` meets the circle about the origin of radius `ra`: the
/// meeting nearer `near`, or `None` when they do not meet.
fn circle_meet(c: [f64; 2], r: f64, ra: f64, near: [f64; 2]) -> Option<[f64; 2]> {
    let d = c[0].hypot(c[1]);
    if d < 1e-12 || d > r + ra || d < (r - ra).abs() {
        return None;
    }
    // along the line from the origin to c, at distance a; then h off it either way
    let a = (ra * ra - r * r + d * d) / (2.0 * d);
    let h = (ra * ra - a * a).max(0.0).sqrt();
    let (ux, uy) = (c[0] / d, c[1] / d);
    let p = [a * ux, a * uy];
    let one = [p[0] - h * uy, p[1] + h * ux];
    let two = [p[0] + h * uy, p[1] - h * ux];
    let dist = |q: [f64; 2]| (q[0] - near[0]).hypot(q[1] - near[1]);
    Some(if dist(one) <= dist(two) { one } else { two })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn values_of(id: &str, given: Value) -> Result<Values, CommandError> {
        values(find(id).unwrap(), given.as_object())
    }

    #[test]
    fn the_defaults_of_every_kind_pass_their_own_checks() {
        for g in data::generators() {
            let v = values(g, None).unwrap_or_else(|e| panic!("{}: {e:?}", g.id));
            let rs = results(g, &v).unwrap();
            assert!(!rs.is_empty(), "{}", g.id);
        }
    }

    #[test]
    fn a_bad_parameter_is_refused_with_its_name() {
        let e = values_of("spur_gear", json!({"teeth": 3})).unwrap_err();
        let j = e.to_json();
        assert_eq!(j["code"], "invalid_param");
        assert_eq!(j["details"]["param"], "teeth", "{j}");
        assert!(j["message"].as_str().unwrap().contains("`teeth`"), "{j}");
        let e = values_of("spur_gear", json!({"teeth": 20.5})).unwrap_err();
        assert!(e.to_json()["message"].as_str().unwrap().contains("whole"));
        let e = values_of("spur_gear", json!({"tooth": 20})).unwrap_err();
        assert_eq!(e.to_json()["code"], "unknown_param");
        assert!(e.to_json()["hint"].as_str().unwrap().contains("`teeth`"));
        // a module off the ISO 54 series names the nearest, and is let through when free
        let e = values_of("spur_gear", json!({"module": 2.2})).unwrap_err();
        let j = e.to_json();
        assert_eq!(j["details"]["param"], "module");
        assert!(j["hint"].as_str().unwrap().contains("2.25"), "{j}");
        assert!(values_of("spur_gear", json!({"module": 2.2, "module_series": "free"})).is_ok());
        let e = values_of("spur_gear", json!({"keyway": "woodruff"})).unwrap_err();
        assert_eq!(e.to_json()["details"]["param"], "keyway");
        // a bore too big for the teeth, a hub without a length
        let e = values_of("spur_gear", json!({"bore": 36})).unwrap_err();
        assert_eq!(e.to_json()["details"]["param"], "bore");
        let e = values_of("spur_gear", json!({"hub_diameter": 25})).unwrap_err();
        assert_eq!(e.to_json()["details"]["param"], "hub_length");
        let e = values_of(
            "compression_spring",
            json!({"free_length": 10, "active_coils": 8}),
        )
        .unwrap_err();
        assert_eq!(e.to_json()["details"]["param"], "free_length");
    }

    #[test]
    fn a_flank_keeps_within_its_tolerance_of_the_involute() {
        let g = Gear::spur(2.0, 20, 0.0).unwrap();
        let rb = g.base_diameter() / 2.0;
        let ra = g.tip_diameter() / 2.0;
        let pts = flank_points(&g, rb, ra, 1).unwrap();
        // every point on the involute: its angle from the tooth centre is the half thickness there
        for p in &pts {
            let r = p[0].hypot(p[1]);
            let (x, y) = g.flank_point(r, 1).unwrap();
            assert!((x - p[0]).hypot(y - p[1]) < 1e-9);
        }
        // and between them the curve is never further than the tolerance from a chord: sampled
        // densely here (the involute in polar form written out in the test)
        let inv = |a: f64| a.tan() - a;
        let half = |r: f64| {
            let alpha = 20f64.to_radians();
            PI / 2.0 / 20.0 + inv(alpha) - inv((rb / r).acos())
        };
        let mut worst = 0.0f64;
        for w in pts.windows(2) {
            let (r0, r1) = (w[0][0].hypot(w[0][1]), w[1][0].hypot(w[1][1]));
            for k in 1..20 {
                let r = r0 + (r1 - r0) * f64::from(k) / 20.0;
                let p = [r * half(r).cos(), r * half(r).sin()];
                worst = worst.max(chord_distance(w[0], w[1], p));
            }
        }
        assert!(worst <= FLANK_TOLERANCE * 2.0, "{worst}");
    }

    #[test]
    fn the_outline_of_a_tooth_closes_on_its_turned_copy() {
        for (z, x) in [(20, 0.0), (12, 0.4), (40, -0.3)] {
            let g = Gear::spur(3.0, z, x).unwrap();
            let segs = outline_external(&g).unwrap();
            let Seg::Arc { a1, r, .. } = segs.last().unwrap() else {
                panic!()
            };
            // the end of the root land is where the next tooth's first flank starts
            let Seg::Spline(lower) = &segs[0] else {
                panic!()
            };
            let next = Seg::Spline(lower.clone()).turned(2.0 * PI / f64::from(z));
            let Seg::Spline(next) = next else { panic!() };
            let start = if segs.len() == 6 {
                let Seg::Line(a, _) = segs[4] else { panic!() };
                Seg::Line(a, a).turned(2.0 * PI / f64::from(z))
            } else {
                Seg::Line(next[0], next[0])
            };
            let Seg::Line(p, _) = start else { panic!() };
            let end = [r * a1.cos(), r * a1.sin()];
            assert!((p[0] - end[0]).hypot(p[1] - end[1]) < 1e-9, "z {z}");
        }
    }
}
