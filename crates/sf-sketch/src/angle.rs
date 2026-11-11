//! Which of the four angles between two lines an angle dimension measures.
//!
//! Two lines that cross make four corners: two of v degrees and two of 180 - v. The person picks
//! one by where the dimension is placed. It is stored as a quadrant, 0 to 3, the pair of rays
//! (from the crossing, along a line's direction or against it) that bound the corner:
//! 0 = (+d1, +d2), 1 = (-d1, +d2), 2 = (-d1, -d2), 3 = (+d1, -d2).
//! A dimension with no quadrant (older files, or a command that did not say) keeps the older
//! meaning: the turn from the first line's direction to the second's, 0 to 360.

use crate::model::Constraint;

type V = [f64; 2];

/// The pair of signs (first line, second line) of a quadrant.
pub fn signs(quadrant: u8) -> (f64, f64) {
    match quadrant % 4 {
        0 => (1.0, 1.0),
        1 => (-1.0, 1.0),
        2 => (-1.0, -1.0),
        _ => (1.0, -1.0),
    }
}

/// The quadrant of a corner by its two signs.
pub fn quadrant_of_signs(s1: f64, s2: f64) -> u8 {
    match (s1 >= 0.0, s2 >= 0.0) {
        (true, true) => 0,
        (false, true) => 1,
        (false, false) => 2,
        (true, false) => 3,
    }
}

/// The corner (quadrant) that a direction from the crossing points into, for lines with the
/// directions `d1` and `d2`. `None` when the lines are parallel.
pub fn quadrant_towards(d1: V, d2: V, dir: V) -> Option<u8> {
    let den = d1[0] * d2[1] - d1[1] * d2[0];
    if den.abs() < 1e-12 {
        return None;
    }
    // dir = alpha * d1 + beta * d2
    let alpha = (dir[0] * d2[1] - dir[1] * d2[0]) / den;
    let beta = (d1[0] * dir[1] - d1[1] * dir[0]) / den;
    Some(quadrant_of_signs(alpha, beta))
}

/// The angle in degrees, 0 to 180, between the two rays of a corner.
pub fn corner_degrees(d1: V, d2: V, quadrant: u8) -> f64 {
    let (s1, s2) = signs(quadrant);
    let (r1, r2) = ([s1 * d1[0], s1 * d1[1]], [s2 * d2[0], s2 * d2[1]]);
    let cross = r1[0] * r2[1] - r1[1] * r2[0];
    let dot = r1[0] * r2[0] + r1[1] * r2[1];
    cross.atan2(dot).abs().to_degrees()
}

/// What a dimension with this `quadrant` shows when its number is `value`: the corner's angle, or
/// for a number above 180 the rest of the turn (360 minus it).
pub fn measured_degrees(d1: V, d2: V, quadrant: u8, value: f64) -> f64 {
    let v = corner_degrees(d1, d2, quadrant);
    if value > 180.0 { 360.0 - v } else { v }
}

/// The corner with the smaller angle between the lines' direction rays (the acute one, or either
/// at a right angle): the default when nothing says which.
pub fn acute_quadrant(d1: V, d2: V) -> u8 {
    if corner_degrees(d1, d2, 0) <= 90.0 + 1e-9 {
        0
    } else {
        1
    }
}

/// The stored quadrant of an angle dimension, if it has one.
pub fn stored(c: &Constraint) -> Option<u8> {
    let q = c.extra.get("quadrant")?.as_u64()?;
    (q < 4).then_some(q as u8)
}
