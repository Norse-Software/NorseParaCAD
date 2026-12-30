//! The unit a document shows its lengths in, and numbers written in it.
//!
//! Geometry is always kept in millimetres and degrees (`part.measure` says `length_unit: mm`);
//! [`crate::model::Document::units`] only says how lengths are shown to the person: millimetres
//! or inches. Angles are shown in degrees in both. Every value the window shows of a length, an
//! area or an angle is written with [`length`], [`area`] and [`angle`], so the unit is always in
//! the text and never assumed.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use crate::command::{CommandError, CommandKind, CommandRegistry, Output};
use crate::session::Session;

/// Millimetres in an inch.
pub const MM_PER_INCH: f64 = 25.4;

/// Millimetres in a foot (twelve inches).
pub const MM_PER_FOOT: f64 = 304.8;

/// What lengths are shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LengthUnit {
    #[default]
    Mm,
    Inch,
    Cm,
    M,
    Foot,
}

impl LengthUnit {
    /// All of them, in the order a menu lists them.
    pub const ALL: [LengthUnit; 5] = [
        LengthUnit::Mm,
        LengthUnit::Cm,
        LengthUnit::M,
        LengthUnit::Inch,
        LengthUnit::Foot,
    ];

    /// The unit a text names (`mm`, `inch`, `in`, `"`, `cm`, `m`, `ft`), if it names one.
    pub fn parse(text: &str) -> Option<LengthUnit> {
        match text.trim().to_lowercase().as_str() {
            "mm" | "millimetre" | "millimetres" | "millimeter" | "millimeters" => {
                Some(LengthUnit::Mm)
            }
            "cm" | "centimetre" | "centimetres" | "centimeter" | "centimeters" => {
                Some(LengthUnit::Cm)
            }
            "m" | "metre" | "metres" | "meter" | "meters" => Some(LengthUnit::M),
            "in" | "inch" | "inches" | "\"" => Some(LengthUnit::Inch),
            "ft" | "foot" | "feet" | "'" => Some(LengthUnit::Foot),
            _ => None,
        }
    }

    /// The unit of a document's `units` text: millimetres for anything that is not a unit. The
    /// text may carry an angle unit after a comma (`inch,rad`, see [`UnitSystem`]); it is not
    /// looked at here.
    pub fn of(text: &str) -> LengthUnit {
        let first = text.split(',').next().unwrap_or("");
        LengthUnit::parse(first).unwrap_or_default()
    }

    /// As the document keeps it.
    pub fn key(self) -> &'static str {
        match self {
            LengthUnit::Mm => "mm",
            LengthUnit::Inch => "inch",
            LengthUnit::Cm => "cm",
            LengthUnit::M => "m",
            LengthUnit::Foot => "ft",
        }
    }

    /// As it is written after a number.
    pub fn symbol(self) -> &'static str {
        match self {
            LengthUnit::Inch => "in",
            other => other.key(),
        }
    }

    /// As a menu names it.
    pub fn name(self) -> &'static str {
        match self {
            LengthUnit::Mm => "Millimetres",
            LengthUnit::Inch => "Inches",
            LengthUnit::Cm => "Centimetres",
            LengthUnit::M => "Metres",
            LengthUnit::Foot => "Feet",
        }
    }

    /// Millimetres in one of this unit.
    pub fn mm_per(self) -> f64 {
        match self {
            LengthUnit::Mm => 1.0,
            LengthUnit::Cm => 10.0,
            LengthUnit::M => 1000.0,
            LengthUnit::Inch => MM_PER_INCH,
            LengthUnit::Foot => MM_PER_FOOT,
        }
    }

    /// A length in millimetres in this unit.
    pub fn from_mm(self, mm: f64) -> f64 {
        mm / self.mm_per()
    }

    /// A length in this unit in millimetres.
    pub fn to_mm(self, x: f64) -> f64 {
        x * self.mm_per()
    }

    /// The decimals a length is written with (a thousandth of a millimetre, a ten-thousandth
    /// of an inch).
    pub fn decimals(self) -> usize {
        match self {
            LengthUnit::Mm => 3,
            LengthUnit::Cm | LengthUnit::Inch => 4,
            LengthUnit::Foot => 5,
            LengthUnit::M => 6,
        }
    }

    /// The unit a STEP file can be written in for a document shown in this one: inches for the
    /// inch and the foot, else millimetres.
    pub fn export_inch(self) -> bool {
        matches!(self, LengthUnit::Inch | LengthUnit::Foot)
    }
}

/// What angles are shown in. Geometry is always kept in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AngleUnit {
    #[default]
    Degree,
    Radian,
    /// A hundredth of a right angle (400 in a turn).
    Gradian,
}

impl AngleUnit {
    pub const ALL: [AngleUnit; 3] = [AngleUnit::Degree, AngleUnit::Radian, AngleUnit::Gradian];

    pub fn parse(text: &str) -> Option<AngleUnit> {
        match text.trim().to_lowercase().as_str() {
            "deg" | "degree" | "degrees" | "\u{b0}" => Some(AngleUnit::Degree),
            "rad" | "radian" | "radians" => Some(AngleUnit::Radian),
            "gon" | "grad" | "gradian" | "gradians" => Some(AngleUnit::Gradian),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            AngleUnit::Degree => "deg",
            AngleUnit::Radian => "rad",
            AngleUnit::Gradian => "gon",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AngleUnit::Degree => "Degrees",
            AngleUnit::Radian => "Radians",
            AngleUnit::Gradian => "Gradians",
        }
    }

    /// An angle in degrees in this unit.
    pub fn from_deg(self, deg: f64) -> f64 {
        match self {
            AngleUnit::Degree => deg,
            AngleUnit::Radian => deg.to_radians(),
            AngleUnit::Gradian => deg * 10.0 / 9.0,
        }
    }

    /// An angle in this unit in degrees.
    pub fn to_deg(self, x: f64) -> f64 {
        match self {
            AngleUnit::Degree => x,
            AngleUnit::Radian => x.to_degrees(),
            AngleUnit::Gradian => x * 0.9,
        }
    }

    fn decimals(self) -> usize {
        if self == AngleUnit::Radian { 4 } else { 2 }
    }
}

/// The unit system a document shows its values in: one unit for lengths (areas and volumes
/// follow), one for angles. Kept in the document as the text of `units`: the length unit alone
/// (`mm`, `inch`) when angles are in degrees, as older files have it, else the two after each
/// other (`inch,rad`). Older programs read the first part and ignore the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UnitSystem {
    pub length: LengthUnit,
    pub angle: AngleUnit,
}

impl UnitSystem {
    pub const fn new(length: LengthUnit, angle: AngleUnit) -> Self {
        Self { length, angle }
    }

    /// The system a `units` text of a document names: millimetres and degrees for what is not
    /// understood (so every older file opens as mm).
    pub fn of(text: &str) -> UnitSystem {
        let angle = text
            .split(',')
            .nth(1)
            .and_then(AngleUnit::parse)
            .unwrap_or_default();
        UnitSystem {
            length: LengthUnit::of(text),
            angle,
        }
    }

    /// As the document keeps it.
    pub fn key(self) -> String {
        if self.angle == AngleUnit::Degree {
            self.length.key().to_owned()
        } else {
            format!("{},{}", self.length.key(), self.angle.key())
        }
    }

    pub fn length(self, mm: f64) -> String {
        length(mm, self.length)
    }

    pub fn area(self, mm2: f64) -> String {
        area(mm2, self.length)
    }

    pub fn volume(self, mm3: f64, decimals: usize) -> String {
        volume(mm3, self.length, decimals)
    }

    pub fn angle(self, deg: f64) -> String {
        angle_in(deg, self.angle)
    }
}

/// The system new documents start with (what the person chose as the default; millimetres and
/// degrees until then).
static DEFAULT: std::sync::Mutex<UnitSystem> = std::sync::Mutex::new(UnitSystem {
    length: LengthUnit::Mm,
    angle: AngleUnit::Degree,
});

/// The system a new document starts with.
pub fn default_system() -> UnitSystem {
    *DEFAULT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Choose the system new documents start with. Open documents keep theirs.
pub fn set_default_system(system: UnitSystem) {
    *DEFAULT.lock().unwrap_or_else(|e| e.into_inner()) = system;
}

/// Read the default from a small JSON file (`{"units": "inch,rad"}`) and make it the default.
/// A missing or damaged file leaves it as it is. True when it was read.
pub fn load_default(path: &std::path::Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Some(units) = serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v["units"].as_str().map(UnitSystem::of))
    else {
        return false;
    };
    set_default_system(units);
    true
}

/// Write the default to `path`. True when it was written.
pub fn save_default(path: &std::path::Path) -> bool {
    let body = json!({"units": default_system().key()}).to_string();
    path.parent()
        .is_none_or(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(path, body).is_ok()
}

/// A length a person typed, in millimetres: a number with a unit (`12.5 mm`, `0.5in`, `2 ft`) or a bare number, which is in `default`. A comma is a decimal
/// point. `None` when it is not a length.
pub fn parse_length(text: &str, default: LengthUnit) -> Option<f64> {
    let (x, unit) = split_number(text)?;
    let unit = if unit.is_empty() {
        default
    } else {
        LengthUnit::parse(unit)?
    };
    Some(unit.to_mm(x))
}

/// An angle a person typed, in degrees: a number with `deg`, `°`, `rad` or `gon`, or a bare
/// number in `default`.
pub fn parse_angle(text: &str, default: AngleUnit) -> Option<f64> {
    let (x, unit) = split_number(text)?;
    let unit = if unit.is_empty() {
        default
    } else {
        AngleUnit::parse(unit)?
    };
    Some(unit.to_deg(x))
}

/// A number at the start of `text` and the rest after it (trimmed).
fn split_number(text: &str) -> Option<(f64, &str)> {
    let t = text.trim();
    let mut end = 0;
    let mut seen_digit = false;
    for (i, c) in t.char_indices() {
        let ok = c.is_ascii_digit()
            || c == '.'
            || c == ','
            || ((c == '-' || c == '+') && (i == 0 || matches!(&t[i - 1..i], "e" | "E")))
            || ((c == 'e' || c == 'E')
                && seen_digit
                && t[i + 1..]
                    .chars()
                    .next()
                    .is_some_and(|n| n.is_ascii_digit() || n == '-' || n == '+'));
        if !ok {
            break;
        }
        seen_digit |= c.is_ascii_digit();
        end = i + c.len_utf8();
    }
    let x: f64 = t[..end].replace(',', ".").parse().ok()?;
    x.is_finite().then(|| (x, t[end..].trim()))
}

/// `-0.000` reads as a mistake: a value that rounds to zero is written as zero.
fn tidy(text: String) -> String {
    if text.starts_with('-') && text[1..].chars().all(|c| c == '0' || c == '.') {
        text[1..].to_owned()
    } else {
        text
    }
}

/// The number of a length (millimetres) in `unit`, without the unit: `12.700`, `0.5000`.
pub fn length_number(mm: f64, unit: LengthUnit) -> String {
    let d = unit.decimals();
    tidy(format!("{:.d$}", unit.from_mm(mm)))
}

/// A length (millimetres) as the person reads it in `unit`: `12.700 mm`, `0.5000 in`.
pub fn length(mm: f64, unit: LengthUnit) -> String {
    format!("{} {}", length_number(mm, unit), unit.symbol())
}

/// An area (square millimetres) in `unit`: `200.000 mm²`, `0.3100 in²`.
pub fn area(mm2: f64, unit: LengthUnit) -> String {
    let d = unit.decimals();
    let v = mm2 / (unit.mm_per() * unit.mm_per());
    format!("{} {}²", tidy(format!("{v:.d$}")), unit.symbol())
}

/// A length (millimetres) in `unit` without the zeros at the end: `30 mm`, `12.7 mm`, `0.5 in`.
/// For lines of text where a sum or a size reads better short.
pub fn plain_length(mm: f64, unit: LengthUnit) -> String {
    format!("{} {}", plain_number(unit.from_mm(mm), unit), unit.symbol())
}

/// A number already in `unit` (a length, or an area in square units) with the unit's decimals
/// and no zeros at the end: `30`, `12.7`, `0.5`.
pub fn plain_number(x: f64, unit: LengthUnit) -> String {
    if !x.is_finite() {
        return "?".to_owned();
    }
    let d = unit.decimals();
    let s = format!("{x:.d$}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// A volume (cubic millimetres) in `unit`, with as many decimals as `decimals`: `12.5 mm³`.
pub fn volume(mm3: f64, unit: LengthUnit, decimals: usize) -> String {
    let v = mm3 / unit.mm_per().powi(3);
    // an inch is large: a cubic inch is 16387 mm³, so it takes three more decimals
    let d = decimals
        + match unit {
            LengthUnit::Mm | LengthUnit::Cm => 0,
            LengthUnit::Inch => 3,
            LengthUnit::Foot => 5,
            LengthUnit::M => 6,
        };
    format!("{} {}³", tidy(format!("{v:.d$}")), unit.symbol())
}

/// An angle (degrees): `90.00°`, whatever the length unit.
pub fn angle(deg: f64) -> String {
    angle_in(deg, AngleUnit::Degree)
}

/// An angle (degrees) in `unit`: `90.00°`, `1.5708 rad`, `100.00 gon`.
pub fn angle_in(deg: f64, unit: AngleUnit) -> String {
    let d = unit.decimals();
    let n = tidy(format!("{:.d$}", unit.from_deg(deg)));
    match unit {
        AngleUnit::Degree => format!("{n}°"),
        other => format!("{n} {}", other.key()),
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UnitsInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// The length unit: `mm`, `cm`, `m`, `inch` (`in`) or `ft`. May carry the angle unit after
    /// a comma (`inch,rad`). Left out: the length unit stays.
    units: Option<String>,
    /// The angle unit: `deg`, `rad` or `gon`. Left out: the angle unit stays.
    angle: Option<String>,
    /// Also make this the system new documents start with (kept between runs by the window).
    #[serde(default)]
    make_default: bool,
}

/// Add `document.set_units`.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        "document",
        "document.set_units",
        CommandKind::Write,
        "Set the units the document shows its values in: lengths in mm, cm, m, inch or ft, angles in deg, rad or gon. Only how values are shown changes (measurements, labels, exports without their own unit); the geometry and the numbers of the features stay in millimetres and degrees. Older files without a unit are in mm and degrees. One undo step. `make_default` also sets what new documents start with.",
        |s: &mut Session, i: UnitsInput| {
            let id = s.resolve(i.doc.as_deref())?;
            let mut system = UnitSystem::of(&s.entry(Some(&id))?.1.doc.units);
            if i.units.is_none() && i.angle.is_none() {
                return Err(CommandError::new(
                    "invalid_units",
                    "Say a length unit, an angle unit or both.",
                ));
            }
            if let Some(t) = &i.units {
                let (l, a) = t.split_once(',').map_or((t.as_str(), None), |(l, a)| (l, Some(a)));
                system.length = LengthUnit::parse(l).ok_or_else(|| {
                    CommandError::new(
                        "invalid_units",
                        format!("`{l}` is not a unit a document can show."),
                    )
                    .with_hint("Use mm, cm, m, inch or ft.")
                })?;
                if let Some(a) = a {
                    system.angle = AngleUnit::parse(a).ok_or_else(|| {
                        CommandError::new("invalid_units", format!("`{a}` is not an angle unit."))
                            .with_hint("Use deg, rad or gon.")
                    })?;
                }
            }
            if let Some(a) = &i.angle {
                system.angle = AngleUnit::parse(a).ok_or_else(|| {
                    CommandError::new("invalid_units", format!("`{a}` is not an angle unit."))
                        .with_hint("Use deg, rad or gon.")
                })?;
            }
            s.document_mut(Some(&id))?.units = system.key();
            if i.make_default {
                set_default_system(system);
            }
            Ok(Output::new(json!({
                "doc": id, "units": system.key(), "length": system.length.key(),
                "angle": system.angle.key(), "default": i.make_default,
            })))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_areas_and_angles_carry_their_unit() {
        assert_eq!(length(12.7, LengthUnit::Mm), "12.700 mm");
        assert_eq!(length(12.7, LengthUnit::Inch), "0.5000 in");
        assert_eq!(area(645.16, LengthUnit::Inch), "1.0000 in²");
        assert_eq!(area(200.0, LengthUnit::Mm), "200.000 mm²");
        assert_eq!(angle(90.0), "90.00°");
        assert_eq!(length(-0.0001, LengthUnit::Mm), "0.000 mm");
        assert_eq!(LengthUnit::of("in"), LengthUnit::Inch);
        assert_eq!(LengthUnit::of(""), LengthUnit::Mm);
        assert_eq!(LengthUnit::parse("furlong"), None);
        assert_eq!(plain_length(30.0, LengthUnit::Mm), "30 mm");
        assert_eq!(plain_length(12.7, LengthUnit::Inch), "0.5 in");
        assert_eq!(plain_length(-0.0001, LengthUnit::Mm), "0 mm");
        assert_eq!(volume(16387.064, LengthUnit::Inch, 1), "1.0000 in³");
        assert_eq!(volume(12.5, LengthUnit::Mm, 1), "12.5 mm³");
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9 * (1.0 + a.abs())
    }

    #[test]
    fn every_length_unit_converts_exactly_both_ways() {
        // the definitions: 1 in = 25.4 mm, 1 ft = 12 in, 1 cm = 10 mm, 1 m = 1000 mm
        assert!(near(LengthUnit::Inch.to_mm(1.0), 25.4));
        assert!(near(LengthUnit::Foot.to_mm(1.0), 12.0 * 25.4));
        assert!(near(LengthUnit::Cm.to_mm(1.0), 10.0));
        assert!(near(LengthUnit::M.to_mm(1.0), 1000.0));
        for u in LengthUnit::ALL {
            for x in [0.0, 1.0, -3.25, 1234.5678] {
                assert!(near(u.from_mm(u.to_mm(x)), x), "{u:?} {x}");
            }
        }
        assert_eq!(length(25.4, LengthUnit::Inch), "1.0000 in");
        assert_eq!(length(304.8, LengthUnit::Foot), "1.00000 ft");
        assert_eq!(length(1500.0, LengthUnit::M), "1.500000 m");
        assert_eq!(length(25.0, LengthUnit::Cm), "2.5000 cm");
        // areas go with the square, volumes with the cube
        assert_eq!(area(100.0, LengthUnit::Cm), "1.0000 cm²");
        assert_eq!(area(1_000_000.0, LengthUnit::M), "1.000000 m²");
        assert_eq!(volume(1000.0, LengthUnit::Cm, 1), "1.0 cm³");
        assert_eq!(volume(1e9, LengthUnit::M, 1), "1.0000000 m³");
        assert_eq!(volume(28_316_846.592, LengthUnit::Foot, 1), "1.000000 ft³");
    }

    #[test]
    fn angles_convert_exactly_between_degrees_radians_and_gradians() {
        assert!(near(
            AngleUnit::Radian.from_deg(180.0),
            std::f64::consts::PI
        ));
        assert!(near(AngleUnit::Gradian.from_deg(90.0), 100.0));
        assert!(near(AngleUnit::Gradian.to_deg(400.0), 360.0));
        for u in AngleUnit::ALL {
            for x in [0.0, 30.0, -45.5, 359.9] {
                assert!(near(u.to_deg(u.from_deg(x)), x), "{u:?} {x}");
            }
        }
        assert_eq!(angle_in(90.0, AngleUnit::Degree), "90.00°");
        assert_eq!(angle_in(90.0, AngleUnit::Radian), "1.5708 rad");
        assert_eq!(angle_in(90.0, AngleUnit::Gradian), "100.00 gon");
        assert_eq!(angle_in(-0.0001, AngleUnit::Gradian), "0.00 gon");
    }

    #[test]
    fn the_unit_system_text_reads_old_files_as_mm_and_round_trips() {
        assert_eq!(UnitSystem::of("mm"), UnitSystem::default());
        assert_eq!(UnitSystem::of(""), UnitSystem::default());
        assert_eq!(UnitSystem::of("in").length, LengthUnit::Inch);
        assert_eq!(UnitSystem::of("in").angle, AngleUnit::Degree);
        let s = UnitSystem::new(LengthUnit::Inch, AngleUnit::Radian);
        assert_eq!(s.key(), "inch,rad");
        assert_eq!(UnitSystem::of(&s.key()), s);
        // a program that knows only the length reads the first part
        assert_eq!(LengthUnit::of("inch,rad"), LengthUnit::Inch);
        for l in LengthUnit::ALL {
            for a in AngleUnit::ALL {
                let s = UnitSystem::new(l, a);
                assert_eq!(UnitSystem::of(&s.key()), s);
            }
        }
        // degrees are left out, so the text is what older files have
        assert_eq!(
            UnitSystem::new(LengthUnit::Mm, AngleUnit::Degree).key(),
            "mm"
        );
    }

    #[test]
    fn typed_lengths_and_angles_are_read_with_their_unit() {
        let mm = |t: &str, d| parse_length(t, d).unwrap();
        assert!(near(mm("12.5", LengthUnit::Mm), 12.5));
        assert!(near(mm("0.5 in", LengthUnit::Mm), 12.7));
        assert!(near(mm("0.5in", LengthUnit::Mm), 12.7));
        assert!(near(mm("0,5", LengthUnit::Inch), 12.7));
        assert!(near(mm("2 ft", LengthUnit::Mm), 609.6));
        assert!(near(mm("-1.5 cm", LengthUnit::Inch), -15.0));
        assert!(near(mm("1e3 mm", LengthUnit::Inch), 1000.0));
        assert_eq!(parse_length("12 parsecs", LengthUnit::Mm), None);
        assert_eq!(parse_length("mm", LengthUnit::Mm), None);
        assert!(near(parse_angle("90", AngleUnit::Degree).unwrap(), 90.0));
        assert!(near(
            parse_angle("3.141592653589793 rad", AngleUnit::Degree).unwrap(),
            180.0
        ));
        assert!(near(
            parse_angle("100 gon", AngleUnit::Degree).unwrap(),
            90.0
        ));
        assert!(near(
            parse_angle("1", AngleUnit::Radian).unwrap(),
            57.29577951308232
        ));
        assert_eq!(parse_angle("1 furlong", AngleUnit::Degree), None);
    }
}
