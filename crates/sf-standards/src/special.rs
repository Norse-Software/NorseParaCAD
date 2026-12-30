//! Thread kinds that [`crate::thread::Thread`] does not hold: the buttress thread (sawtooth form) and
//! the self-tapping and thread-forming screws (self-tapping, thread-forming).
//!
//! Provenance (docs/CATALOGUE-DATA.md): the buttress profile is worked from its public geometry
//! (flank angles 3 and 30 degrees, thread height 0.75 P) and its pitch series is keyed in as
//! facts; the sizes of tapping screws (ST) and their pilot holes are shop-practice numbers keyed in
//! as facts; the hole of a thread-forming screw is worked from the cold-forming tap formula. No
//! text of a standard is copied. A person has not compared any of it with the documents:
//! [`VERIFIED`] is `false`.
//!
//! These are separate types and not new [`crate::Family`] values on purpose: other code matches
//! on `Family` exhaustively.

use crate::thread::Thread;

pub const SOURCE: &str = "public geometry of the 3/30 degree buttress profile (DIN 513 type) and shop-practice sizes of tapping screws (ISO 1478 type), re-keyed facts";
pub const VERIFIED: bool = false;

/// Flank angle of the load flank of the buttress thread, degrees.
pub const BUTTRESS_LOAD_FLANK_DEG: f64 = 3.0;
/// Flank angle of the other flank, degrees.
pub const BUTTRESS_BACK_FLANK_DEG: f64 = 30.0;

/// A buttress thread (sawtooth form), `S40x7`.
#[derive(Debug, Clone, PartialEq)]
pub struct Buttress {
    pub designation: String,
    /// The major diameter in mm.
    pub major: f64,
    /// The pitch in mm.
    pub pitch: f64,
}

/// (major diameter, pitch) in mm, the coarse series.
const BUTTRESS: &[(f64, f64)] = &[
    (10.0, 2.0),
    (12.0, 3.0),
    (16.0, 4.0),
    (20.0, 4.0),
    (24.0, 5.0),
    (28.0, 5.0),
    (32.0, 6.0),
    (36.0, 6.0),
    (40.0, 7.0),
    (44.0, 7.0),
    (48.0, 8.0),
    (52.0, 8.0),
    (60.0, 9.0),
    (70.0, 10.0),
    (80.0, 10.0),
];

fn num(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x}")
    }
}

impl Buttress {
    /// Every size, in the order of size.
    pub fn all() -> Vec<Buttress> {
        BUTTRESS
            .iter()
            .map(|&(d, p)| Buttress {
                designation: format!("S{}x{}", num(d), num(p)),
                major: d,
                pitch: p,
            })
            .collect()
    }

    /// The size called this (`S40x7`; case and spaces do not matter).
    pub fn find(designation: &str) -> Option<Buttress> {
        let key = |s: &str| s.to_lowercase().replace(' ', "");
        let want = key(designation);
        Buttress::all()
            .into_iter()
            .find(|b| key(&b.designation) == want)
    }

    /// The height of the sharp profile: H = P / (tan 3 + tan 30) = 1.588 P.
    pub fn sharp_height(&self) -> f64 {
        self.pitch
            / (BUTTRESS_LOAD_FLANK_DEG.to_radians().tan()
                + BUTTRESS_BACK_FLANK_DEG.to_radians().tan())
    }

    /// The working height of the thread, H1 = 0.75 P.
    pub fn thread_height(&self) -> f64 {
        0.75 * self.pitch
    }

    /// The minor diameter of the nut, D1 = d - 2 H1 = d - 1.5 P, which is also the tap drill.
    pub fn minor_internal(&self) -> f64 {
        self.major - 2.0 * self.thread_height()
    }

    /// The tap drill in mm.
    pub fn tap_drill(&self) -> f64 {
        self.minor_internal()
    }

    /// The pitch (flank) diameter, d - H1, taken half way down the working height.
    pub fn pitch_diameter(&self) -> f64 {
        self.major - self.thread_height()
    }
}

/// A tapping screw of the ST series (ISO 1478 type): cuts its own thread in thin sheet metal.
#[derive(Debug, Clone, PartialEq)]
pub struct SelfTapping {
    /// `ST4.2`.
    pub designation: String,
    /// The nominal (major) diameter in mm.
    pub major: f64,
    /// The pitch in mm.
    pub pitch: f64,
    /// The recommended pilot hole in thin sheet steel, mm.
    pub pilot_hole: f64,
}

/// (name, major diameter, pitch, pilot hole) in mm.
const SELF_TAPPING: &[(&str, f64, f64, f64)] = &[
    ("ST2.2", 2.2, 0.8, 1.7),
    ("ST2.9", 2.9, 1.1, 2.2),
    ("ST3.5", 3.5, 1.3, 2.7),
    ("ST3.9", 3.9, 1.3, 3.0),
    ("ST4.2", 4.2, 1.4, 3.2),
    ("ST4.8", 4.8, 1.6, 3.5),
    ("ST5.5", 5.5, 1.8, 4.1),
    ("ST6.3", 6.3, 1.8, 4.8),
    ("ST8", 8.0, 2.1, 6.2),
    ("ST9.5", 9.5, 2.1, 7.5),
];

impl SelfTapping {
    pub fn all() -> Vec<SelfTapping> {
        SELF_TAPPING
            .iter()
            .map(|&(n, d, p, h)| SelfTapping {
                designation: n.to_string(),
                major: d,
                pitch: p,
                pilot_hole: h,
            })
            .collect()
    }

    pub fn find(designation: &str) -> Option<SelfTapping> {
        let key = |s: &str| s.to_lowercase().replace(' ', "");
        let want = key(designation);
        SelfTapping::all()
            .into_iter()
            .find(|t| key(&t.designation) == want)
    }
}

/// The hole for a thread-forming screw (or a cold-forming tap) in a metric thread, in mm:
/// d - 0.0068 P x percent, the usual formula for a thread formed to `percent` of full height
/// (70 gives M6 5.5 mm, M8 7.4 mm). Not rounded.
pub fn thread_forming_hole(thread: &Thread, percent: f64) -> f64 {
    thread.major - 0.0068 * thread.pitch * percent
}

/// The same, rounded to 0.1 mm as drills are sold, at 70 percent.
pub fn thread_forming_drill(thread: &Thread) -> f64 {
    (thread_forming_hole(thread, 70.0) * 10.0).round() / 10.0
}
