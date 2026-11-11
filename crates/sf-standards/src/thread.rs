//! Threads: the designation, the sizes, the basic profile and the tap drill.

use serde::{Deserialize, Serialize};

/// Which standard a thread belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// ISO 261 / 262: metric, the coarse pitch of each size.
    MetricCoarse,
    /// ISO 261: metric, a finer pitch.
    MetricFine,
    /// Unified coarse (UNC), sizes in inches.
    Unc,
    /// Unified fine (UNF).
    Unf,
    /// ISO 228 pipe thread, not sealing on the thread (G).
    PipeG,
    /// Tapered pipe thread (NPT), 1 in 16 on the diameter.
    Npt,
    /// ISO 2904 trapezoidal (Tr), 30 degrees between the flanks.
    Trapezoidal,
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::MetricCoarse => "Metric, coarse",
            Family::MetricFine => "Metric, fine",
            Family::Unc => "Unified, coarse (UNC)",
            Family::Unf => "Unified, fine (UNF)",
            Family::PipeG => "Pipe (G)",
            Family::Npt => "Pipe, tapered (NPT)",
            Family::Trapezoidal => "Trapezoidal (Tr)",
        }
    }
}

/// A thread of a standard size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    /// What it is called: `M6`, `M8x1`, `1/4-20 UNC`, `G1/2`, `Tr16x4`.
    pub designation: String,
    pub family: Family,
    /// The major diameter in mm (the outside of a bolt).
    pub major: f64,
    /// The distance between two ridges in mm.
    pub pitch: f64,
    /// The drill for the hole that is tapped, in mm.
    pub tap_drill: f64,
}

/// The ridge of a thread as a trapezoid in the plane through the axis. For an external thread it
/// stands on a core of radius `r_in`; for an internal one it is the groove cut from the wall of a
/// hole of radius `r_in`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    /// Where the ridge starts (the minor radius).
    pub r_in: f64,
    /// Where it ends (the major radius).
    pub r_out: f64,
    /// The width of the ridge at `r_in`, along the axis.
    pub w_in: f64,
    /// The width at `r_out`.
    pub w_out: f64,
}

/// Metric coarse: (size, pitch, tap drill) from ISO 261 and ISO 2306.
const METRIC_COARSE: &[(f64, f64, f64)] = &[
    (1.0, 0.25, 0.75),
    (1.2, 0.25, 0.95),
    (1.6, 0.35, 1.25),
    (2.0, 0.4, 1.6),
    (2.5, 0.45, 2.05),
    (3.0, 0.5, 2.5),
    (4.0, 0.7, 3.3),
    (5.0, 0.8, 4.2),
    (6.0, 1.0, 5.0),
    (8.0, 1.25, 6.8),
    (10.0, 1.5, 8.5),
    (12.0, 1.75, 10.2),
    (14.0, 2.0, 12.0),
    (16.0, 2.0, 14.0),
    (18.0, 2.5, 15.5),
    (20.0, 2.5, 17.5),
    (22.0, 2.5, 19.5),
    (24.0, 3.0, 21.0),
    (27.0, 3.0, 24.0),
    (30.0, 3.5, 26.5),
    (33.0, 3.5, 29.5),
    (36.0, 4.0, 32.0),
    (39.0, 4.0, 35.0),
    (42.0, 4.5, 37.5),
    (48.0, 5.0, 43.0),
    (56.0, 5.5, 50.5),
    (64.0, 6.0, 58.0),
];

/// Metric fine: (size, pitch, tap drill).
const METRIC_FINE: &[(f64, f64, f64)] = &[
    (8.0, 1.0, 7.0),
    (10.0, 1.0, 9.0),
    (10.0, 1.25, 8.8),
    (12.0, 1.25, 10.8),
    (12.0, 1.5, 10.5),
    (14.0, 1.5, 12.5),
    (16.0, 1.5, 14.5),
    (18.0, 1.5, 16.5),
    (20.0, 1.5, 18.5),
    (20.0, 2.0, 18.0),
    (22.0, 1.5, 20.5),
    (24.0, 2.0, 22.0),
    (27.0, 2.0, 25.0),
    (30.0, 2.0, 28.0),
    (33.0, 2.0, 31.0),
    (36.0, 3.0, 33.0),
    (42.0, 3.0, 39.0),
    (48.0, 3.0, 45.0),
];

/// Unified: (name, major diameter in inches, threads per inch UNC, per inch UNF, drills in mm).
/// Sizes with no fine or no coarse thread have 0.
#[allow(clippy::type_complexity)]
const UNIFIED: &[(&str, f64, u32, f64, u32, f64)] = &[
    ("#4", 0.1120, 40, 2.35, 48, 2.40),
    ("#6", 0.1380, 32, 2.85, 40, 2.95),
    ("#8", 0.1640, 32, 3.50, 36, 3.50),
    ("#10", 0.1900, 24, 3.90, 32, 4.10),
    ("1/4", 0.2500, 20, 5.10, 28, 5.50),
    ("5/16", 0.3125, 18, 6.50, 24, 6.90),
    ("3/8", 0.3750, 16, 7.90, 24, 8.50),
    ("7/16", 0.4375, 14, 9.30, 20, 9.90),
    ("1/2", 0.5000, 13, 10.80, 20, 11.50),
    ("9/16", 0.5625, 12, 12.20, 18, 12.90),
    ("5/8", 0.6250, 11, 13.50, 18, 14.50),
    ("3/4", 0.7500, 10, 16.50, 16, 17.50),
    ("7/8", 0.8750, 9, 19.50, 14, 20.40),
    ("1", 1.0000, 8, 22.25, 12, 23.25),
];

/// Pipe thread G (ISO 228): (name, major diameter mm, threads per inch).
const PIPE_G: &[(&str, f64, u32)] = &[
    ("1/8", 9.728, 28),
    ("1/4", 13.157, 19),
    ("3/8", 16.662, 19),
    ("1/2", 20.955, 14),
    ("3/4", 26.441, 14),
    ("1", 33.249, 11),
    ("1 1/4", 41.910, 11),
    ("1 1/2", 47.803, 11),
    ("2", 59.614, 11),
];

/// Tapered pipe thread NPT: (name, outside diameter at the small end mm, threads per inch, tap
/// drill mm). The sizes from 1 inch up have 11.5 threads to the inch.
const NPT: &[(&str, f64, f64, f64)] = &[
    ("1/8", 10.287, 27.0, 8.73),
    ("1/4", 13.716, 18.0, 11.11),
    ("3/8", 17.145, 18.0, 14.68),
    ("1/2", 21.336, 14.0, 18.26),
    ("3/4", 26.670, 14.0, 23.42),
    ("1", 33.401, 11.5, 29.37),
    ("1 1/4", 42.164, 11.5, 38.10),
    ("1 1/2", 48.260, 11.5, 43.66),
    ("2", 60.325, 11.5, 56.39),
];

/// Trapezoidal Tr (ISO 2904): (major diameter, pitch).
const TRAPEZOIDAL: &[(f64, f64)] = &[
    (8.0, 1.5),
    (10.0, 2.0),
    (12.0, 3.0),
    (14.0, 3.0),
    (16.0, 4.0),
    (18.0, 4.0),
    (20.0, 4.0),
    (24.0, 5.0),
    (28.0, 5.0),
    (32.0, 6.0),
    (36.0, 6.0),
    (40.0, 7.0),
    (44.0, 7.0),
    (48.0, 8.0),
    (60.0, 9.0),
];

const INCH: f64 = 25.4;

fn num(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 {
        format!("{}", x.round() as i64)
    } else {
        format!("{x}")
    }
}

impl Thread {
    /// Every thread there is a table row for, in the order of size.
    pub fn all() -> Vec<Thread> {
        let mut out = Vec::new();
        for &(d, p, drill) in METRIC_COARSE {
            out.push(Thread {
                designation: format!("M{}", num(d)),
                family: Family::MetricCoarse,
                major: d,
                pitch: p,
                tap_drill: drill,
            });
        }
        for &(d, p, drill) in METRIC_FINE {
            out.push(Thread {
                designation: format!("M{}x{}", num(d), num(p)),
                family: Family::MetricFine,
                major: d,
                pitch: p,
                tap_drill: drill,
            });
        }
        for &(name, d_in, coarse, drill_c, fine, drill_f) in UNIFIED {
            out.push(Thread {
                designation: format!("{name}-{coarse} UNC"),
                family: Family::Unc,
                major: d_in * INCH,
                pitch: INCH / f64::from(coarse),
                tap_drill: drill_c,
            });
            out.push(Thread {
                designation: format!("{name}-{fine} UNF"),
                family: Family::Unf,
                major: d_in * INCH,
                pitch: INCH / f64::from(fine),
                tap_drill: drill_f,
            });
        }
        for &(name, d, tpi) in PIPE_G {
            let p = INCH / f64::from(tpi);
            out.push(Thread {
                designation: format!("G{name}"),
                family: Family::PipeG,
                major: d,
                pitch: p,
                // the minor diameter of the Whitworth form, 1.28 P under the major
                tap_drill: round_to(d - 1.28 * p, 0.1),
            });
        }
        for &(name, d, tpi, drill) in NPT {
            out.push(Thread {
                designation: format!("NPT {name}"),
                family: Family::Npt,
                major: d,
                pitch: INCH / tpi,
                tap_drill: drill,
            });
        }
        for &(d, p) in TRAPEZOIDAL {
            out.push(Thread {
                designation: format!("Tr{}x{}", num(d), num(p)),
                family: Family::Trapezoidal,
                major: d,
                pitch: p,
                // the minor diameter of the nut, d - 2 H1 = d - P (ISO 2904)
                tap_drill: d - p,
            });
        }
        out
    }

    /// The thread called this: `M6`, `m8x1`, `1/4-20 UNC`, `G1/2` (spaces and case do not matter).
    pub fn find(designation: &str) -> Option<Thread> {
        let key = |s: &str| s.to_lowercase().replace(' ', "");
        let want = key(designation);
        Thread::all()
            .into_iter()
            .find(|t| key(&t.designation) == want)
    }

    /// The threads of one family.
    pub fn of(family: Family) -> Vec<Thread> {
        Thread::all()
            .into_iter()
            .filter(|t| t.family == family)
            .collect()
    }

    /// Half the angle between the flanks: 30 degrees for metric and unified, 27.5 for pipe
    /// threads, 15 for trapezoidal.
    pub fn half_angle_deg(&self) -> f64 {
        match self.family {
            Family::PipeG | Family::Npt => 27.5,
            Family::Trapezoidal => 15.0,
            _ => 30.0,
        }
    }

    /// The height of the sharp triangle the profile is cut from: H = 0.866 P for 60 degrees.
    pub fn sharp_height(&self) -> f64 {
        self.pitch / (2.0 * self.half_angle_deg().to_radians().tan())
    }

    /// The pitch diameter d2, where the ridge and the groove are as wide as each other.
    pub fn pitch_diameter(&self) -> f64 {
        match self.family {
            Family::Trapezoidal => self.major - 0.5 * self.pitch,
            Family::PipeG | Family::Npt => self.major - 0.640327 * self.pitch,
            _ => self.major - 0.75 * self.sharp_height(),
        }
    }

    /// The minor diameter of the nut, D1 (the tops of the nut's ridges).
    pub fn minor_internal(&self) -> f64 {
        match self.family {
            Family::Trapezoidal => self.major - self.pitch,
            Family::PipeG | Family::Npt => self.major - 2.0 * 0.640327 * self.pitch,
            _ => self.major - 1.25 * self.sharp_height(),
        }
    }

    /// The ridge of this thread (see [`Profile`]). Metric and unified threads have the basic
    /// profile of ISO 68-1: a crest flat of P/8 at the major diameter, a root flat of P/4 at the
    /// minor, flanks at 30 degrees. Pipe and trapezoidal threads are modelled with flat crests of
    /// the width their standards give at the major diameter, and the flanks of their angle.
    pub fn profile(&self) -> Profile {
        let r_out = self.major / 2.0;
        let r_in = self.minor_internal() / 2.0;
        let (crest, root) = match self.family {
            // ISO 2904: flat of 0.366 P at the crest of the nut and 0.366 P at the bottom
            Family::Trapezoidal => (0.366 * self.pitch, 0.366 * self.pitch),
            // Whitworth: rounded, here a flat of 0.1 P at the crest
            Family::PipeG | Family::Npt => (0.1 * self.pitch, 0.0),
            _ => (self.pitch / 8.0, self.pitch / 4.0),
        };
        let h = r_out - r_in;
        let k = self.half_angle_deg().to_radians().tan();
        // the ridge is as wide at the inside as the pitch leaves after the root flat; a thread with
        // no root flat is the width its flanks give
        let w_out = crest;
        let w_in = if root > 0.0 {
            self.pitch - root
        } else {
            w_out + 2.0 * h * k
        };
        Profile {
            r_in,
            r_out,
            w_in,
            w_out,
        }
    }
}

fn round_to(x: f64, step: f64) -> f64 {
    (x / step).round() * step
}
