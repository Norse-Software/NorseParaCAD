//! Holes for unified (inch) screws: the clearance (through) hole in three fits, and the recess for
//! a socket head cap screw (counterbore) and a flat countersunk head (countersink), per size.
//!
//! Provenance (docs/CATALOGUE-DATA.md): the drill sizes are the common shop-practice clearance
//! drills for the unified sizes (numbered, letter and fractional twist drills), keyed in again as
//! facts; the head diameters are the dimensions of the inch socket head cap screw and the flat
//! countersunk socket screw of ASME B18.3, again as numbers only. No text of a standard is copied.
//! Nothing here has been compared with the documents by a person: [`VERIFIED`] is `false`, and the
//! row text in docs/parity.md keeps the caveat. The counterbore is not typed: it is worked from the
//! head by a stated rule ([`counterbore_diameter`]).

use crate::heads::Fit;
use crate::thread::Thread;

/// Where the numbers come from (see the module text).
pub const SOURCE: &str = "shop-practice clearance drills for unified screws; head diameters as numbers from ASME B18.3 (re-keyed facts)";
/// Not yet compared with the standards by a person.
pub const VERIFIED: bool = false;

const INCH: f64 = 25.4;

/// A twist drill: its name (`#25`, `H`, `29/64`) and its diameter in inches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drill {
    pub label: &'static str,
    pub inches: f64,
}

impl Drill {
    pub fn mm(&self) -> f64 {
        self.inches * INCH
    }
}

const fn d(label: &'static str, inches: f64) -> Drill {
    Drill { label, inches }
}

/// One size of the clearance table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InchClearance {
    /// `#4`, `1/4`, `3/8` ... as in the designation of the unified thread.
    pub size: &'static str,
    /// The nominal (major) diameter in inches.
    pub major_in: f64,
    pub close: Drill,
    pub normal: Drill,
    pub loose: Drill,
}

impl InchClearance {
    pub fn drill(&self, fit: Fit) -> Drill {
        match fit {
            Fit::Close => self.close,
            Fit::Medium => self.normal,
            Fit::Coarse => self.loose,
        }
    }
}

/// Clearance drills for #4 to 1 in, close, normal and loose.
pub const CLEARANCE: &[InchClearance] = &[
    InchClearance {
        size: "#4",
        major_in: 0.1120,
        close: d("#32", 0.1160),
        normal: d("#30", 0.1285),
        loose: d("9/64", 9.0 / 64.0),
    },
    InchClearance {
        size: "#6",
        major_in: 0.1380,
        close: d("#27", 0.1440),
        normal: d("#25", 0.1495),
        loose: d("#18", 0.1695),
    },
    InchClearance {
        size: "#8",
        major_in: 0.1640,
        close: d("#18", 0.1695),
        normal: d("#16", 0.1770),
        loose: d("#9", 0.1960),
    },
    InchClearance {
        size: "#10",
        major_in: 0.1900,
        close: d("#9", 0.1960),
        normal: d("#7", 0.2010),
        loose: d("7/32", 7.0 / 32.0),
    },
    InchClearance {
        size: "1/4",
        major_in: 0.2500,
        close: d("F", 0.2570),
        normal: d("H", 0.2660),
        loose: d("9/32", 9.0 / 32.0),
    },
    InchClearance {
        size: "5/16",
        major_in: 0.3125,
        close: d("P", 0.3230),
        normal: d("Q", 0.3320),
        loose: d("11/32", 11.0 / 32.0),
    },
    InchClearance {
        size: "3/8",
        major_in: 0.3750,
        close: d("W", 0.3860),
        normal: d("X", 0.3970),
        loose: d("13/32", 13.0 / 32.0),
    },
    InchClearance {
        size: "7/16",
        major_in: 0.4375,
        close: d("29/64", 29.0 / 64.0),
        normal: d("15/32", 15.0 / 32.0),
        loose: d("31/64", 31.0 / 64.0),
    },
    InchClearance {
        size: "1/2",
        major_in: 0.5000,
        close: d("33/64", 33.0 / 64.0),
        normal: d("17/32", 17.0 / 32.0),
        loose: d("35/64", 35.0 / 64.0),
    },
    InchClearance {
        size: "9/16",
        major_in: 0.5625,
        close: d("37/64", 37.0 / 64.0),
        normal: d("19/32", 19.0 / 32.0),
        loose: d("39/64", 39.0 / 64.0),
    },
    InchClearance {
        size: "5/8",
        major_in: 0.6250,
        close: d("41/64", 41.0 / 64.0),
        normal: d("21/32", 21.0 / 32.0),
        loose: d("43/64", 43.0 / 64.0),
    },
    InchClearance {
        size: "3/4",
        major_in: 0.7500,
        close: d("49/64", 49.0 / 64.0),
        normal: d("25/32", 25.0 / 32.0),
        loose: d("51/64", 51.0 / 64.0),
    },
    InchClearance {
        size: "7/8",
        major_in: 0.8750,
        close: d("57/64", 57.0 / 64.0),
        normal: d("29/32", 29.0 / 32.0),
        loose: d("59/64", 59.0 / 64.0),
    },
    InchClearance {
        size: "1",
        major_in: 1.0000,
        close: d("1 1/64", 65.0 / 64.0),
        normal: d("1 1/32", 33.0 / 32.0),
        loose: d("1 3/64", 67.0 / 64.0),
    },
];

/// The size part of a unified designation: `1/4-20 UNC` gives `1/4`, `#10-24 UNC` gives `#10`.
pub fn size_of(designation: &str) -> &str {
    designation.split('-').next().unwrap_or(designation).trim()
}

/// The clearance row of a size (`#10`, `1/4`).
pub fn clearance_row(size: &str) -> Option<&'static InchClearance> {
    CLEARANCE.iter().find(|r| r.size == size.trim())
}

/// The clearance hole in mm for a unified thread (UNC or UNF; `None` for any other thread or a
/// size the table does not have).
pub fn clearance_hole_inch(thread: &Thread, fit: Fit) -> Option<f64> {
    use crate::thread::Family;
    if !matches!(thread.family, Family::Unc | Family::Unf) {
        return None;
    }
    clearance_row(size_of(&thread.designation)).map(|r| r.drill(fit).mm())
}

/// One size of the socket head cap screw (ASME B18.3 dimensions) with its counterbore.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InchCounterbore {
    pub size: &'static str,
    pub major_in: f64,
    /// The head diameter in inches.
    pub head_dia_in: f64,
    /// The head height in inches (equal to the nominal diameter).
    pub head_height_in: f64,
    /// The counterbore diameter in inches: see [`counterbore_diameter`].
    pub bore_dia_in: f64,
    /// The depth in inches: the head sits flush.
    pub bore_depth_in: f64,
}

/// The rule for the counterbore: the head diameter plus 0.03 in, up to the next 1/64 in.
pub fn counterbore_diameter(head_dia_in: f64) -> f64 {
    ((head_dia_in + 0.03) * 64.0 - 1e-9).ceil() / 64.0
}

const fn cb(size: &'static str, major_in: f64, head: f64, bore_64ths: f64) -> InchCounterbore {
    InchCounterbore {
        size,
        major_in,
        head_dia_in: head,
        head_height_in: major_in,
        bore_dia_in: bore_64ths / 64.0,
        bore_depth_in: major_in,
    }
}

/// Socket head cap screws, #4 to 1 in, with the counterbore (diameter in 64ths of an inch).
pub const COUNTERBORE: &[InchCounterbore] = &[
    cb("#4", 0.1120, 0.183, 14.0),
    cb("#6", 0.1380, 0.226, 17.0),
    cb("#8", 0.1640, 0.270, 20.0),
    cb("#10", 0.1900, 0.312, 22.0),
    cb("1/4", 0.2500, 0.375, 26.0),
    cb("5/16", 0.3125, 0.46875, 32.0),
    cb("3/8", 0.3750, 0.5625, 38.0),
    cb("7/16", 0.4375, 0.65625, 44.0),
    cb("1/2", 0.5000, 0.75, 50.0),
    cb("9/16", 0.5625, 0.84375, 56.0),
    cb("5/8", 0.6250, 0.9375, 62.0),
    cb("3/4", 0.7500, 1.125, 74.0),
    cb("7/8", 0.8750, 1.3125, 86.0),
    cb("1", 1.0000, 1.5, 98.0),
];

/// The angle of the head of an inch flat countersunk screw, in degrees.
pub const COUNTERSINK_ANGLE_DEG: f64 = 82.0;

/// One size of the flat countersunk socket screw with its countersink.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InchCountersink {
    pub size: &'static str,
    pub major_in: f64,
    /// The diameter of the head (and of the countersink at the surface) in inches.
    pub head_dia_in: f64,
}

/// Flat countersunk socket screws (82 degrees). 9/16 in has no row: no value was keyed for it.
pub const COUNTERSINK: &[InchCountersink] = &[
    InchCountersink {
        size: "#4",
        major_in: 0.1120,
        head_dia_in: 0.225,
    },
    InchCountersink {
        size: "#6",
        major_in: 0.1380,
        head_dia_in: 0.279,
    },
    InchCountersink {
        size: "#8",
        major_in: 0.1640,
        head_dia_in: 0.332,
    },
    InchCountersink {
        size: "#10",
        major_in: 0.1900,
        head_dia_in: 0.385,
    },
    InchCountersink {
        size: "1/4",
        major_in: 0.2500,
        head_dia_in: 0.507,
    },
    InchCountersink {
        size: "5/16",
        major_in: 0.3125,
        head_dia_in: 0.635,
    },
    InchCountersink {
        size: "3/8",
        major_in: 0.3750,
        head_dia_in: 0.762,
    },
    InchCountersink {
        size: "7/16",
        major_in: 0.4375,
        head_dia_in: 0.812,
    },
    InchCountersink {
        size: "1/2",
        major_in: 0.5000,
        head_dia_in: 0.875,
    },
    InchCountersink {
        size: "5/8",
        major_in: 0.6250,
        head_dia_in: 1.000,
    },
    InchCountersink {
        size: "3/4",
        major_in: 0.7500,
        head_dia_in: 1.125,
    },
    InchCountersink {
        size: "7/8",
        major_in: 0.8750,
        head_dia_in: 1.375,
    },
    InchCountersink {
        size: "1",
        major_in: 1.0000,
        head_dia_in: 1.625,
    },
];

/// What an inch head asks of the hole, in mm, like [`crate::head_recess`]: (diameter, depth of a
/// counterbore or 0, angle of a countersink or 0). `None` for a thread that is not unified or a
/// size with no row.
pub fn head_recess_inch(head: crate::Head, thread: &Thread) -> Option<(f64, f64, f64)> {
    use crate::thread::Family;
    if !matches!(thread.family, Family::Unc | Family::Unf) {
        return None;
    }
    let size = size_of(&thread.designation);
    match head {
        crate::Head::SocketCap => COUNTERBORE
            .iter()
            .find(|r| r.size == size)
            .map(|r| (r.bore_dia_in * INCH, r.bore_depth_in * INCH, 0.0)),
        crate::Head::Countersunk => COUNTERSINK
            .iter()
            .find(|r| r.size == size)
            .map(|r| (r.head_dia_in * INCH, 0.0, COUNTERSINK_ANGLE_DEG)),
    }
}

/// The depth of a countersink of diameter `dia` (mm) down to a through hole of diameter `hole`
/// (mm), for a head of `angle_deg` between the flanks.
pub fn countersink_depth(dia: f64, hole: f64, angle_deg: f64) -> f64 {
    (dia - hole) / 2.0 / (angle_deg / 2.0).to_radians().tan()
}
