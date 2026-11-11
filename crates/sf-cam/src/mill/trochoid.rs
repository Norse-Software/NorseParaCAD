//! Trochoidal slots: a slot wider than the tool cut in small loops that move along its middle,
//! so the tool never has more than a set angle of its edge in the material (never a full-width
//! cut, which buries half the tool).
//!
//! The tool's centre goes round circles of radius rho = W/2 - r (W the slot's width, r the tool's
//! radius), each starting at its back and going once round, the next centred no more than p
//! further along the slot. Every loop sweeps a full disc of radius rho + r = W/2 (rho is at most
//! r: the slot is at most twice the tool), so the slot is cut exactly and nothing beyond it.
//!
//! The engagement angle, the arc of the tool's edge in material, is worked out for a loop whose
//! centre is p on from the one before: a point of the edge is in material when it is outside the
//! disc the loop before swept and outside every place the tool has been on this loop so far.
//! Anything else cut before only takes material away, so this is the most the tool can meet; a
//! centre closer than p (round a bend) meets less. The step p is the largest whose engagement is
//! no more than the angle asked for, found by halving.

use std::f64::consts::{PI, TAU};

use super::geom::{P2, Seg};

/// The most of the tool's edge (degrees) in the material on a loop of radius `rho` whose centre
/// is `p` on from the one before, for a tool of radius `r`. Sampled every 2 degrees round the loop
/// and every degree round the tool.
pub fn engagement(r: f64, rho: f64, p: f64) -> f64 {
    let big = rho + r;
    // the centre of the loop before is at (-p, 0); this loop's centre is the origin
    let start = PI;
    let mut most: f64 = 0.0;
    for k in 0..180 {
        let theta = start + k as f64 * TAU / 180.0;
        let t = [rho * theta.cos(), rho * theta.sin()];
        let mut on = 0;
        for m in 0..360 {
            let psi = m as f64 * TAU / 360.0;
            let q = [t[0] + r * psi.cos(), t[1] + r * psi.sin()];
            if (q[0] + p).hypot(q[1]) <= big + 1e-12 {
                continue;
            }
            if covered(q, rho, r, start, theta - 1e-4) {
                continue;
            }
            on += 1;
        }
        most = most.max(on as f64);
    }
    most
}

/// Whether a point is within `r` of the tool's centre at some angle from `from` to `to` round a
/// circle of radius `rho` about the origin.
fn covered(q: P2, rho: f64, r: f64, from: f64, to: f64) -> bool {
    if to <= from {
        return false;
    }
    let m = q[0].hypot(q[1]);
    if m < 1e-12 {
        return rho <= r;
    }
    let kappa = (rho * rho + m * m - r * r) / (2.0 * rho * m);
    if kappa > 1.0 {
        return false;
    }
    if kappa <= -1.0 {
        return true;
    }
    let beta = kappa.acos();
    let alpha = from + (q[1].atan2(q[0]) - from).rem_euclid(TAU);
    [-TAU, 0.0, TAU]
        .iter()
        .any(|s| alpha + s - beta <= to && alpha + s + beta >= from)
}

/// The largest step along the slot between loops for an engagement of at most `angle` degrees
/// (and at most `2 rho`, so going from one loop's back to the next cuts nothing).
pub fn step_for(r: f64, rho: f64, angle: f64) -> f64 {
    let cap = 2.0 * rho;
    if engagement(r, rho, cap) <= angle {
        return cap;
    }
    let (mut lo, mut hi) = (0.0, cap);
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if engagement(r, rho, mid) <= angle {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Points along a run of pieces no more than `step` apart along it (so no more than that apart
/// in a straight line), the first at its start and the last at its end.
pub fn centres(path: &[Seg], step: f64) -> Vec<P2> {
    let Some(first) = path.first() else {
        return vec![];
    };
    let mut out = vec![first.start()];
    let mut carried = 0.0;
    for s in path {
        let len = s.length();
        let mut at = step - carried;
        while at < len - 1e-9 {
            out.push(s.at(at / len));
            at += step;
        }
        carried = len - (at - step);
    }
    let end = path[path.len() - 1].end();
    if out
        .last()
        .is_none_or(|p| (p[0] - end[0]).hypot(p[1] - end[1]) > 1e-9)
    {
        out.push(end);
    }
    out
}
