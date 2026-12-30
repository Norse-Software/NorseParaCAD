//! Tolerance classes of metric screw threads (ISO 965-1 type): the fundamental deviations and
//! the tolerance formulas, and the limits of size they give for a thread of this crate.
//!
//! Provenance (docs/CATALOGUE-DATA.md): the public formulas of the standard's method, keyed in
//! again as facts (all lengths in micrometres, the pitch P in mm). Nothing is copied from the
//! text of a standard. The standard rounds the tolerances to a preferred series, so a value worked
//! here can differ from a tabulated one by a few percent (M6: 110.6 against 112 for the pitch
//! diameter of 6g, 176.9 against 180 for its major diameter). A person has not compared this with
//! the documents: [`VERIFIED`] is `false`. The medium length of engagement (N) is assumed.
//!
//! Use: [`ToleranceClass::parse`] for `"6g"` or `"6H"`, then [`external_limits`] (bolt) or
//! [`internal_limits`] (nut) for a [`crate::Thread`] of the metric families.

use crate::thread::{Family, Thread};

pub const SOURCE: &str = "public formulas of the ISO 965-1 method (fundamental deviations e, f, g, h and G, H; tolerance grades), re-keyed facts";
pub const VERIFIED: bool = false;

/// The classes usually met: medium (6g, 6H), fine (4h, 5H) and coarse (8g, 7H) and the
/// allowances e, f and G.
pub const COMMON_EXTERNAL: &[&str] = &["6g", "6e", "6f", "6h", "4h", "8g", "5g6g"];
pub const COMMON_INTERNAL: &[&str] = &["6H", "5H", "7H", "6G"];

/// The position of the tolerance zone: a letter, lower case for a bolt and upper for a nut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// e, f, g: the bolt's zone lies below the basic size by the fundamental deviation es.
    E,
    F,
    G,
    /// h: no deviation.
    H,
    /// G (nut): the zone lies above the basic size by EI.
    NutG,
    /// H (nut): no deviation.
    NutH,
}

impl Position {
    pub fn is_external(self) -> bool {
        matches!(self, Position::E | Position::F | Position::G | Position::H)
    }

    pub fn letter(self) -> char {
        match self {
            Position::E => 'e',
            Position::F => 'f',
            Position::G => 'g',
            Position::H => 'h',
            Position::NutG => 'G',
            Position::NutH => 'H',
        }
    }
}

/// A class such as `6g` (one grade for the pitch diameter and the crest diameter) or `5g6g`
/// (grade 5 for the pitch diameter, 6 for the crest diameter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToleranceClass {
    /// The grade of the pitch diameter.
    pub grade_pitch: u8,
    /// The grade of the major diameter of a bolt or the minor diameter of a nut.
    pub grade_crest: u8,
    pub position: Position,
}

impl ToleranceClass {
    /// `6g`, `6H`, `5g6g`, `5H`. The grades must be ones the standard has: pitch diameter 3 to 9
    /// for a bolt and 4 to 8 for a nut; crest of a bolt 4, 6 or 8; minor of a nut 4 to 8.
    pub fn parse(s: &str) -> Option<ToleranceClass> {
        let s = s.trim();
        let b = s.as_bytes();
        let pos = |c: u8| match c {
            b'e' => Some(Position::E),
            b'f' => Some(Position::F),
            b'g' => Some(Position::G),
            b'h' => Some(Position::H),
            b'G' => Some(Position::NutG),
            b'H' => Some(Position::NutH),
            _ => None,
        };
        let (gp, p1, gc, p2) = match b.len() {
            2 => (b[0], b[1], b[0], b[1]),
            4 => (b[0], b[1], b[2], b[3]),
            _ => return None,
        };
        if !gp.is_ascii_digit() || !gc.is_ascii_digit() || p1 != p2 {
            return None;
        }
        let position = pos(p1)?;
        let grade_pitch = gp - b'0';
        let grade_crest = gc - b'0';
        let ok = if position.is_external() {
            (3..=9).contains(&grade_pitch) && matches!(grade_crest, 4 | 6 | 8)
        } else {
            (4..=8).contains(&grade_pitch) && (4..=8).contains(&grade_crest)
        };
        ok.then_some(ToleranceClass {
            grade_pitch,
            grade_crest,
            position,
        })
    }

    /// The name: `6g` when the two grades agree, else `5g6g`.
    pub fn name(&self) -> String {
        let l = self.position.letter();
        if self.grade_pitch == self.grade_crest {
            format!("{}{l}", self.grade_pitch)
        } else {
            format!("{}{l}{}{l}", self.grade_pitch, self.grade_crest)
        }
    }
}

/// The fundamental deviation in micrometres for the pitch P (mm): es (negative) for e, f and g,
/// EI (positive) for G, and 0 for h and H. es(e) = -(50 + 11 P), es(f) = -(30 + 11 P),
/// es(g) = -(15 + 11 P), EI(G) = 15 + 11 P.
pub fn fundamental_deviation_um(position: Position, pitch: f64) -> f64 {
    match position {
        Position::E => -(50.0 + 11.0 * pitch),
        Position::F => -(30.0 + 11.0 * pitch),
        Position::G => -(15.0 + 11.0 * pitch),
        Position::NutG => 15.0 + 11.0 * pitch,
        Position::H | Position::NutH => 0.0,
    }
}

/// The ratio of grade `g` to grade 6 for the pitch diameter of a bolt (grades 3 to 9).
fn pitch_factor(grade: u8) -> f64 {
    match grade {
        3 => 0.50,
        4 => 0.63,
        5 => 0.80,
        6 => 1.00,
        7 => 1.25,
        8 => 1.60,
        _ => 2.00,
    }
}

/// The ranges of nominal diameter (mm) the pitch-diameter tolerance is worked for; the diameter
/// that goes into the formula is the geometric mean of the ends of the range.
const RANGES: &[(f64, f64)] = &[
    (0.99, 1.4),
    (1.4, 2.8),
    (2.8, 5.6),
    (5.6, 11.2),
    (11.2, 22.4),
    (22.4, 45.0),
    (45.0, 90.0),
    (90.0, 180.0),
];

/// The diameter for the formulas: the geometric mean of the range that holds `major` (a size on
/// the limit between two ranges belongs to the lower one).
pub fn range_diameter(major: f64) -> f64 {
    let r = RANGES
        .iter()
        .find(|r| major > r.0 && major <= r.1)
        .unwrap_or(&RANGES[RANGES.len() - 1]);
    (r.0 * r.1).sqrt()
}

/// The tolerance Td2 of the pitch diameter of a bolt, in micrometres:
/// grade 6 is 90 P^0.4 d^0.1, the other grades are factors of it.
pub fn bolt_pitch_tolerance_um(grade: u8, pitch: f64, major: f64) -> f64 {
    pitch_factor(grade) * 90.0 * pitch.powf(0.4) * range_diameter(major).powf(0.1)
}

/// The tolerance TD2 of the pitch diameter of a nut: 1.32 times the bolt's of the same grade
/// (grades 4 to 8).
pub fn nut_pitch_tolerance_um(grade: u8, pitch: f64, major: f64) -> f64 {
    1.32 * bolt_pitch_tolerance_um(grade, pitch, major)
}

/// The tolerance Td of the major diameter of a bolt, micrometres: grade 6 is
/// 180 P^(2/3) - 3.15 / sqrt(P); grades 4 and 8 are 0.63 and 1.6 times it.
pub fn bolt_major_tolerance_um(grade: u8, pitch: f64) -> f64 {
    let f = match grade {
        4 => 0.63,
        8 => 1.6,
        _ => 1.0,
    };
    f * (180.0 * pitch.powf(2.0 / 3.0) - 3.15 / pitch.sqrt())
}

/// The tolerance TD1 of the minor diameter of a nut, micrometres: grade 6 is 230 P^0.7
/// for P of 1 mm and over and 433 P - 190 P^1.22 below that; grades 4, 5, 7 and 8 are 0.63, 0.8, 1.25
/// and 1.6 times it.
pub fn nut_minor_tolerance_um(grade: u8, pitch: f64) -> f64 {
    let f = match grade {
        4 => 0.63,
        5 => 0.80,
        7 => 1.25,
        8 => 1.60,
        _ => 1.00,
    };
    let g6 = if pitch >= 1.0 {
        230.0 * pitch.powf(0.7)
    } else {
        433.0 * pitch - 190.0 * pitch.powf(1.22)
    };
    f * g6
}

/// The limits of size of a bolt, in mm. The minor diameter has only a greatest value (the
/// standard does not limit it below, the form of the root does).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExternalLimits {
    pub major_max: f64,
    pub major_min: f64,
    pub pitch_max: f64,
    pub pitch_min: f64,
    /// d3 (the minor diameter of the bolt) at most.
    pub minor_max: f64,
}

/// The limits of size of a nut, in mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InternalLimits {
    pub minor_min: f64,
    pub minor_max: f64,
    pub pitch_min: f64,
    pub pitch_max: f64,
    /// The major diameter D of the nut at least.
    pub major_min: f64,
}

fn metric(thread: &Thread) -> bool {
    matches!(thread.family, Family::MetricCoarse | Family::MetricFine)
}

/// The limits of a bolt of a metric thread in a class (`None` if the thread is not metric or the
/// class is the class of a nut).
pub fn external_limits(thread: &Thread, class: ToleranceClass) -> Option<ExternalLimits> {
    if !metric(thread) || !class.position.is_external() {
        return None;
    }
    let es = fundamental_deviation_um(class.position, thread.pitch) / 1000.0;
    let td = bolt_major_tolerance_um(class.grade_crest, thread.pitch) / 1000.0;
    let td2 = bolt_pitch_tolerance_um(class.grade_pitch, thread.pitch, thread.major) / 1000.0;
    let major_max = thread.major + es;
    let pitch_max = thread.pitch_diameter() + es;
    // d3 = d - 1.22687 P, the basic minor diameter of the bolt (h3 = 17/24 H)
    let d3 = thread.major - 2.0 * (17.0 / 24.0) * thread.sharp_height();
    Some(ExternalLimits {
        major_max,
        major_min: major_max - td,
        pitch_max,
        pitch_min: pitch_max - td2,
        minor_max: d3 + es,
    })
}

/// The limits of a nut of a metric thread in a class (`None` if the thread is not metric or the
/// class is the class of a bolt).
pub fn internal_limits(thread: &Thread, class: ToleranceClass) -> Option<InternalLimits> {
    if !metric(thread) || class.position.is_external() {
        return None;
    }
    let ei = fundamental_deviation_um(class.position, thread.pitch) / 1000.0;
    let td1 = nut_minor_tolerance_um(class.grade_crest, thread.pitch) / 1000.0;
    let td2 = nut_pitch_tolerance_um(class.grade_pitch, thread.pitch, thread.major) / 1000.0;
    let minor_min = thread.minor_internal() + ei;
    let pitch_min = thread.pitch_diameter() + ei;
    Some(InternalLimits {
        minor_min,
        minor_max: minor_min + td1,
        pitch_min,
        pitch_max: pitch_min + td2,
        major_min: thread.major + ei,
    })
}
