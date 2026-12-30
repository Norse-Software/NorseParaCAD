//! Motion studies: joints driven by laws of time, the assembly solved at every step, and what a
//! person wants to read off it (where a point is and how fast it goes, where every joint stands).
//!
//! This file holds the parts that need no session: the laws, the study as stored in the
//! assembly, the way a joint's turn and slide are measured from where its two components stand,
//! rates by differences, and the table written out as CSV. `motion_commands` runs them.

use std::f64::consts::PI;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::placement::{M3, V3};

/// The most a driven joint turns between two solves, degrees. A loop (a four-bar, a slider and
/// crank) has more than one way to close; small steps keep the solver on the one it is on.
pub const SUBSTEP_DEG: f64 = 10.0;
/// The most samples a study takes.
pub const MAX_SAMPLES: usize = 2000;

/// How a driven value changes with time (seconds). Turns are in degrees, slides in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Law {
    /// At a steady rate: value = start + rate x t.
    Constant {
        #[serde(default)]
        start: f64,
        /// Per second (degrees per second for a turn, mm per second for a slide).
        rate: f64,
    },
    /// Back and forth: value = centre + amplitude x sin(360 x frequency x t + phase).
    Harmonic {
        #[serde(default)]
        centre: f64,
        amplitude: f64,
        /// Cycles per second.
        frequency: f64,
        /// Degrees.
        #[serde(default)]
        phase: f64,
    },
    /// From one value to another between two times, at a steady rate; held before and after.
    Ramp {
        from: f64,
        to: f64,
        #[serde(default)]
        start: f64,
        end: f64,
    },
    /// The same move with no jerk at the ends (cycloidal: speed and acceleration are zero at
    /// both ends): value = from + (to - from) (u - sin(2 pi u) / (2 pi)), u the share of the time.
    Smooth {
        from: f64,
        to: f64,
        #[serde(default)]
        start: f64,
        end: f64,
    },
    /// Straight lines between given points [time, value]; held before the first and after the last.
    Table { points: Vec<[f64; 2]> },
}

fn share(t: f64, start: f64, end: f64) -> f64 {
    if end <= start {
        return if t < start { 0.0 } else { 1.0 };
    }
    ((t - start) / (end - start)).clamp(0.0, 1.0)
}

impl Law {
    /// The value at time `t`.
    pub fn value(&self, t: f64) -> f64 {
        match self {
            Law::Constant { start, rate } => start + rate * t,
            Law::Harmonic {
                centre,
                amplitude,
                frequency,
                phase,
            } => centre + amplitude * (2.0 * PI * frequency * t + phase.to_radians()).sin(),
            Law::Ramp {
                from,
                to,
                start,
                end,
            } => from + (to - from) * share(t, *start, *end),
            Law::Smooth {
                from,
                to,
                start,
                end,
            } => {
                let u = share(t, *start, *end);
                from + (to - from) * (u - (2.0 * PI * u).sin() / (2.0 * PI))
            }
            Law::Table { points } => {
                let Some(first) = points.first() else {
                    return 0.0;
                };
                if t <= first[0] {
                    return first[1];
                }
                for w in points.windows(2) {
                    let ([t0, v0], [t1, v1]) = (w[0], w[1]);
                    if t <= t1 {
                        if t1 <= t0 {
                            return v1;
                        }
                        return v0 + (v1 - v0) * (t - t0) / (t1 - t0);
                    }
                }
                points.last().map_or(0.0, |p| p[1])
            }
        }
    }

    /// What is wrong with it, if anything.
    pub fn check(&self) -> Result<(), String> {
        let finite = |xs: &[f64]| xs.iter().all(|x| x.is_finite());
        let ok = match self {
            Law::Constant { start, rate } => finite(&[*start, *rate]),
            Law::Harmonic {
                centre,
                amplitude,
                frequency,
                phase,
            } => finite(&[*centre, *amplitude, *frequency, *phase]),
            Law::Ramp {
                from,
                to,
                start,
                end,
            }
            | Law::Smooth {
                from,
                to,
                start,
                end,
            } => {
                if !finite(&[*from, *to, *start, *end]) {
                    false
                } else if end <= start {
                    return Err(format!(
                        "A ramp ends after it starts: `end` ({end}) must be later than `start` ({start})."
                    ));
                } else {
                    true
                }
            }
            Law::Table { points } => {
                if points.is_empty() {
                    return Err("A table needs at least one point [time, value].".into());
                }
                if points.windows(2).any(|w| w[1][0] < w[0][0]) {
                    return Err("The times of a table must not go backwards.".into());
                }
                points.iter().all(|p| finite(p))
            }
        };
        if ok {
            Ok(())
        } else {
            Err("Every number of a law must be a number.".into())
        }
    }
}

/// Which of a joint's values a driver moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Quantity {
    /// The turn, degrees (revolute and cylindrical).
    Turn,
    /// The slide, millimetres (slider and cylindrical).
    Slide,
}

/// One joint moved by a law.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Driver {
    /// The joint, by name.
    pub joint: String,
    /// What is moved: the turn of a revolute joint and the slide of a slider when left out; a
    /// cylindrical joint takes either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<Quantity>,
    pub law: Law,
}

/// A point of a component followed through the motion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tracked {
    /// The component, by name.
    pub occurrence: String,
    /// The point in the part's own coordinates, millimetres.
    pub point: [f64; 3],
    /// What the table calls it. `P1`, `P2` ... when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A motion study, as an assembly keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Study {
    pub drivers: Vec<Driver>,
    /// How long, seconds.
    pub duration: f64,
    /// How many steps the time is cut into (the table has one row more).
    pub steps: usize,
    #[serde(default)]
    pub points: Vec<Tracked>,
}

impl Study {
    /// The times of the rows of the table.
    pub fn times(&self) -> Vec<f64> {
        let n = self.steps.max(1);
        (0..=n)
            .map(|k| self.duration * k as f64 / n as f64)
            .collect()
    }

    /// What the table calls point `k`.
    pub fn point_name(&self, k: usize) -> String {
        self.points[k]
            .name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| format!("P{}", k + 1))
    }

    /// What is wrong with it, if anything (the joints and components are checked against the
    /// assembly elsewhere).
    pub fn check(&self) -> Result<(), String> {
        if !(self.duration.is_finite() && self.duration > 0.0) {
            return Err("`duration` must be more than 0 seconds.".into());
        }
        if self.steps == 0 || self.steps + 1 > MAX_SAMPLES {
            return Err(format!("`steps` must be 1 to {}.", MAX_SAMPLES - 1));
        }
        if self.drivers.is_empty() {
            return Err("A motion study needs at least one driver: a joint and its law.".into());
        }
        for (k, d) in self.drivers.iter().enumerate() {
            if self.drivers[..k].iter().any(|e| e.joint == d.joint) {
                return Err(format!("The joint `{}` is driven twice.", d.joint));
            }
            d.law.check().map_err(|e| format!("{}: {e}", d.joint))?;
        }
        for p in &self.points {
            if !p.point.iter().all(|x| x.is_finite()) {
                return Err("A tracked point must be three numbers.".into());
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ measuring

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    if n < 1e-15 { a } else { a.map(|c| c / n) }
}

/// The transpose of a rotation, which is its inverse.
pub fn transpose(m: &M3) -> M3 {
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| m[j][i]))
}

/// A unit vector square to `axis`.
pub fn square_to(axis: V3) -> V3 {
    let a = unit(axis);
    let other = if a[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit(cross(a, other))
}

/// The angle, radians, that turns `from` onto `to` about `axis` (counter-clockwise looking
/// down the axis), both square to it: -pi to pi.
pub fn turn_about(axis: V3, from: V3, to: V3) -> f64 {
    dot(unit(axis), cross(from, to)).atan2(dot(from, to))
}

/// `raw` moved by whole turns to be nearest `last` (degrees): a turn measured past half a turn
/// keeps counting instead of jumping back.
pub fn unwrap_deg(last: f64, raw: f64) -> f64 {
    raw + 360.0 * ((last - raw) / 360.0).round()
}

// ------------------------------------------------------------------ rates

/// The rate of change of `values` sampled at even `step`: central differences inside, the
/// three-point one-sided difference at the ends (both second order).
pub fn rate(values: &[f64], step: f64) -> Vec<f64> {
    let n = values.len();
    if n < 2 || step <= 0.0 {
        return vec![0.0; n];
    }
    if n == 2 {
        let r = (values[1] - values[0]) / step;
        return vec![r, r];
    }
    (0..n)
        .map(|k| {
            if k == 0 {
                (-3.0 * values[0] + 4.0 * values[1] - values[2]) / (2.0 * step)
            } else if k == n - 1 {
                (3.0 * values[n - 1] - 4.0 * values[n - 2] + values[n - 3]) / (2.0 * step)
            } else {
                (values[k + 1] - values[k - 1]) / (2.0 * step)
            }
        })
        .collect()
}

/// A number for the table: plain, up to nine decimals, no trailing zeros.
pub fn cell(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let t = format!("{v:.9}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laws_give_their_values() {
        let c = Law::Constant {
            start: 10.0,
            rate: 90.0,
        };
        assert!((c.value(2.0) - 190.0).abs() < 1e-12);
        let h = Law::Harmonic {
            centre: 5.0,
            amplitude: 2.0,
            frequency: 0.25,
            phase: 0.0,
        };
        assert!((h.value(1.0) - 7.0).abs() < 1e-12);
        let s = Law::Smooth {
            from: 0.0,
            to: 10.0,
            start: 0.0,
            end: 2.0,
        };
        assert!((s.value(1.0) - 5.0).abs() < 1e-12);
        assert!((s.value(3.0) - 10.0).abs() < 1e-12);
        let t = Law::Table {
            points: vec![[0.0, 0.0], [1.0, 10.0], [3.0, 0.0]],
        };
        assert!((t.value(2.0) - 5.0).abs() < 1e-12);
        assert!((t.value(-1.0)).abs() < 1e-12);
    }

    #[test]
    fn rates_of_a_square_are_exact() {
        let v: Vec<f64> = (0..5).map(|k| (k as f64 * 0.5).powi(2)).collect();
        let r = rate(&v, 0.5);
        for (k, x) in r.iter().enumerate() {
            assert!((x - 2.0 * k as f64 * 0.5).abs() < 1e-12, "{r:?}");
        }
    }

    #[test]
    fn turns_unwrap() {
        assert!((unwrap_deg(179.0, -179.0) - 181.0).abs() < 1e-12);
        assert!((unwrap_deg(-350.0, 5.0) + 355.0).abs() < 1e-12);
    }
}
