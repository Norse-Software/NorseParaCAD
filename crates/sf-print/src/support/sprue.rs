//! The sprue mouse ear (the pre-slicer specification, section 3.5, second kind; roadmap F16.10d): for very
//! thin or sharp tips resting on the plate. The round disc (recommended 10 to 12 mm, 0.2 mm high) lies
//! **outside** the tip, and only a thin channel (the sprue, 1.5 to 2.0 mm wide) joins it to the
//! tip, so the tip is held down while printing and only the 2 mm joint is cut afterwards.
//!
//! The channel runs from the tip straight out along the corner's bisector; at the tip it ends
//! on the corner's two walls (moved out by the gap, as for a mouse ear), so it holds the tip
//! along both walls for as far as the channel is wide, and does not overlap the model.

use serde::{Deserialize, Serialize};

use super::build::{Built, Corner, ROUND_SEGMENTS, Status};
use super::geom::{self, V2};
use super::model::{Size, Support};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sprue {
    /// The disc.
    pub diameter: f64,
    pub height: f64,
    /// The channel's width, and how far the disc is from the tip (from the tip to the disc's
    /// edge).
    pub sprue_width: f64,
    pub sprue_length: f64,
}

impl Default for Sprue {
    fn default() -> Self {
        Sprue {
            diameter: 11.0,
            height: 0.2,
            sprue_width: 1.8,
            sprue_length: 3.0,
        }
    }
}

fn size(
    name: &'static str,
    value: f64,
    min: f64,
    max: f64,
    recommended: Option<(f64, f64)>,
) -> Size {
    Size {
        name,
        value,
        min,
        max,
        recommended,
    }
}

impl Sprue {
    pub fn sizes(&self) -> Vec<Size> {
        vec![
            size("diameter", self.diameter, 2.0, 50.0, Some((10.0, 12.0))),
            size("height", self.height, 0.1, 2.0, Some((0.2, 0.2))),
            size("sprue_width", self.sprue_width, 0.4, 10.0, Some((1.5, 2.0))),
            size("sprue_length", self.sprue_length, 0.5, 50.0, None),
        ]
    }

    pub fn set(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "diameter" => &mut self.diameter,
            "height" => &mut self.height,
            "sprue_width" => &mut self.sprue_width,
            "sprue_length" => &mut self.sprue_length,
            _ => return None,
        })
    }

    pub fn validate(&self, who: &str) -> Result<(), String> {
        if self.sprue_width > 0.8 * self.diameter {
            return Err(format!(
                "{who}: the channel ({} mm) must be narrower than the disc ({} mm)",
                self.sprue_width, self.diameter
            ));
        }
        Ok(())
    }

    /// How far from its tip a corner may be picked for it.
    pub fn reach(&self) -> f64 {
        self.sprue_length + self.diameter
    }
}

/// The corner's outward direction (away from the inside, along its bisector).
pub fn outward(k: &Corner) -> V2 {
    let b = geom::add(k.next, k.prev);
    let l = geom::len(b);
    if l < 1e-9 {
        // a straight edge: square to it, away from the inside (on the right of `next`)
        [k.next[1], -k.next[0]]
    } else {
        geom::scale(b, -1.0 / l)
    }
}

/// The outline of a sprue ear round the corner `k`: the channel from the tip (ending on the two
/// walls moved out by `gap`) out to a disc of `r` whose nearest edge is `length` from the tip,
/// counter-clockwise. Also the disc's middle.
pub fn outline(k: &Corner, r: f64, width: f64, length: f64, gap: f64) -> (Vec<V2>, V2) {
    let out = outward(k);
    let perp = [-out[1], out[0]];
    let a = 0.5 * width;
    let half = 0.5 * k.angle.to_radians();
    // where the two walls, moved out by the gap, meet (on the bisector)
    let apex = if half.sin() > 1e-9 {
        geom::add(k.at, geom::scale(out, gap / half.sin()))
    } else {
        k.at
    };
    let centre = geom::add(k.at, geom::scale(out, length + r));
    // on each side: where the side of the channel meets the wall (moved out) and the circle
    let side = |sigma: f64, wall: V2| -> (V2, V2) {
        let across = geom::dot(wall, perp);
        let s = if across.abs() > 1e-9 {
            sigma * a / across
        } else {
            0.0
        };
        let on_wall = geom::add(apex, geom::scale(wall, s.max(0.0)));
        let t = length + r - (r * r - a * a).max(0.0).sqrt();
        let on_circle = geom::add(
            k.at,
            geom::add(geom::scale(out, t), geom::scale(perp, sigma * a)),
        );
        (on_wall, on_circle)
    };
    let sp = if geom::dot(k.prev, perp) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let (wp, cp) = side(sp, k.prev);
    let (wn, cn) = side(-sp, k.next);
    // the arc round the far side, from the prev side to the next side
    let ang = |q: V2| (q[1] - centre[1]).atan2(q[0] - centre[0]);
    let (tp, tn, to) = (ang(cp), ang(cn), out[1].atan2(out[0]));
    let tau = std::f64::consts::TAU;
    let ccw = (tn - tp).rem_euclid(tau);
    let through = (to - tp).rem_euclid(tau) < ccw;
    let span = if through { ccw } else { -(tau - ccw) };
    let segs = ((span.abs() / (tau / ROUND_SEGMENTS as f64)).ceil() as usize).max(1);
    let mut poly = vec![apex, wp];
    for j in 0..=segs {
        let th = tp + span * j as f64 / segs as f64;
        poly.push(geom::add(centre, geom::scale(geom::dir(th), r)));
    }
    poly.push(wn);
    // drop repeated points (a wall point on the apex when the channel is as wide as the gap)
    let mut clean: Vec<V2> = Vec::new();
    for q in poly {
        if clean.last().is_none_or(|l| geom::dist(*l, q) > 1e-9) {
            clean.push(q);
        }
    }
    (geom::ccw(clean), centre)
}

pub fn build(
    s: &Support,
    e: &Sprue,
    corners: &[Corner],
    c: V2,
    flat_ok: impl Fn(&[V2], f64, f64) -> bool,
) -> Built {
    let corner = corners
        .iter()
        .filter(|k| k.angle < 180.0 - 1e-3 && geom::dist(k.at, c) <= e.reach())
        .min_by(|a, b| geom::dist(a.at, c).total_cmp(&geom::dist(b.at, c)));
    let Some(k) = corner else {
        return Built::empty(
            s.id,
            c,
            Status::NoCorner,
            "no corner of the body on the plate near the sprue ear",
        );
    };
    let (poly, centre) = outline(k, 0.5 * e.diameter, e.sprue_width, e.sprue_length, s.gap);
    if !flat_ok(&poly, e.height, s.gap) {
        return Built::empty(
            s.id,
            k.at,
            Status::Blocked,
            "the sprue ear would overlap the model: the disc is in the way of another part of it (make `sprue_length` longer or the disc smaller)",
        );
    }
    Built {
        id: s.id,
        status: Status::Built,
        detail: Some(format!(
            "disc at ({:.2}, {:.2}), channel {:.2} mm wide",
            centre[0], centre[1], e.sprue_width
        )),
        mesh: Some(super::mesh::prism(&poly, 0.0, e.height)),
        at: k.at,
        top: Some(e.height),
        contacts: vec![[k.at[0], k.at[1], 0.0]],
        over: Vec::new(),
        clearance: None,
        pieces: 1,
        span: None,
        on_model: false,
    }
}
