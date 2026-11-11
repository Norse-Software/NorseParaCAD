//! Holes for screws: the clearance hole of ISO 273 and the recess for a screw head.

use serde::{Deserialize, Serialize};

/// How loose a clearance hole is (ISO 273).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    Close,
    #[default]
    Medium,
    Coarse,
}

/// ISO 273: (thread size mm, close, medium, coarse).
const CLEARANCE: &[(f64, f64, f64, f64)] = &[
    (1.0, 1.1, 1.2, 1.3),
    (1.2, 1.3, 1.4, 1.5),
    (1.6, 1.7, 1.8, 2.0),
    (2.0, 2.2, 2.4, 2.6),
    (2.5, 2.7, 2.9, 3.1),
    (3.0, 3.2, 3.4, 3.6),
    (4.0, 4.3, 4.5, 4.8),
    (5.0, 5.3, 5.5, 5.8),
    (6.0, 6.4, 6.6, 7.0),
    (8.0, 8.4, 9.0, 10.0),
    (10.0, 10.5, 11.0, 12.0),
    (12.0, 13.0, 13.5, 14.5),
    (14.0, 15.0, 15.5, 16.5),
    (16.0, 17.0, 17.5, 18.5),
    (18.0, 19.0, 20.0, 21.0),
    (20.0, 21.0, 22.0, 24.0),
    (22.0, 23.0, 24.0, 26.0),
    (24.0, 25.0, 26.0, 28.0),
    (27.0, 28.0, 30.0, 32.0),
    (30.0, 31.0, 33.0, 35.0),
    (33.0, 34.0, 36.0, 38.0),
    (36.0, 37.0, 39.0, 42.0),
    (39.0, 40.0, 42.0, 45.0),
    (42.0, 43.0, 45.0, 48.0),
    (48.0, 50.0, 52.0, 56.0),
    (56.0, 58.0, 62.0, 66.0),
    (64.0, 66.0, 70.0, 74.0),
];

/// The clearance hole for a bolt of the thread size `major` (mm). Sizes between the rows of the
/// table (the inch sizes) take the next size up.
pub fn clearance_hole(major: f64, fit: Fit) -> f64 {
    let row = CLEARANCE
        .iter()
        .find(|r| r.0 + 1e-9 >= major)
        .unwrap_or(&CLEARANCE[CLEARANCE.len() - 1]);
    match fit {
        Fit::Close => row.1,
        Fit::Medium => row.2,
        Fit::Coarse => row.3,
    }
}

/// The head of a screw a hole is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Head {
    /// A cylinder head with a hexagon socket (ISO 4762): needs a counterbore.
    SocketCap,
    /// A flat countersunk head (ISO 10642): needs a 90 degree countersink.
    Countersunk,
}

/// ISO 4762 and its counterbore: (thread size, head diameter dk, head height k, counterbore
/// diameter, counterbore depth) in mm.
const SOCKET_CAP: &[(f64, f64, f64, f64, f64)] = &[
    (3.0, 5.5, 3.0, 6.5, 3.4),
    (4.0, 7.0, 4.0, 8.0, 4.4),
    (5.0, 8.5, 5.0, 10.0, 5.4),
    (6.0, 10.0, 6.0, 11.0, 6.5),
    (8.0, 13.0, 8.0, 15.0, 8.6),
    (10.0, 16.0, 10.0, 18.0, 10.8),
    (12.0, 18.0, 12.0, 20.0, 12.8),
    (14.0, 21.0, 14.0, 24.0, 14.5),
    (16.0, 24.0, 16.0, 26.0, 16.5),
    (20.0, 30.0, 20.0, 33.0, 21.0),
    (24.0, 36.0, 24.0, 40.0, 25.5),
    (30.0, 45.0, 30.0, 50.0, 32.0),
    (36.0, 54.0, 36.0, 58.0, 38.0),
];

/// ISO 10642: (thread size, head diameter dk) in mm; the angle is 90 degrees.
const COUNTERSUNK: &[(f64, f64)] = &[
    (3.0, 6.72),
    (4.0, 8.96),
    (5.0, 11.2),
    (6.0, 13.44),
    (8.0, 17.92),
    (10.0, 22.4),
    (12.0, 26.88),
    (14.0, 30.8),
    (16.0, 33.6),
    (20.0, 40.32),
];

/// What a head asks of the hole: the diameter of the recess, the depth of a counterbore (0 for a
/// countersink) and the angle of a countersink (0 for a counterbore). `None` when no row fits
/// the size.
pub fn head_recess(head: Head, major: f64) -> Option<(f64, f64, f64)> {
    match head {
        Head::SocketCap => SOCKET_CAP
            .iter()
            .find(|r| (r.0 - major).abs() < 1e-6)
            .map(|r| (r.3, r.4, 0.0)),
        Head::Countersunk => COUNTERSUNK
            .iter()
            .find(|r| (r.0 - major).abs() < 1e-6)
            // a little over the head, so the head sits just below the surface
            .map(|r| (r.1 + 0.2, 0.0, 90.0)),
    }
}
