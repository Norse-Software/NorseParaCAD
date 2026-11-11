//! Finding the round things in a view: the circles and arcs a drawing's lines were flattened
//! from. A view keeps its edges as straight pieces, so a hole is a closed run of points; here a
//! circle is fitted through each run and kept only if the points really lie on it.

use crate::projection::{HIDDEN, OUTLINE, Polyline, Projection, VISIBLE};

type Pt = (f64, f64);

/// A circle or arc in a view, in the view's millimetres (the paper's, at the view's scale).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Round {
    pub centre: Pt,
    pub radius: f64,
    /// How much of the circle there is, in degrees: 360 for a whole circle.
    pub sweep: f64,
}

impl Round {
    pub fn full(&self) -> bool {
        self.sweep >= 359.0
    }
}

/// How far a point may be off the fitted circle, as a share of its radius, and still be on it.
const FIT: f64 = 0.01;

/// The circle through a run of points (least squares), when every point lies on it: its centre,
/// radius and how far round it goes.
fn fit(points: &[Pt]) -> Option<Round> {
    let closed = points.len() > 2 && dist(points[0], points[points.len() - 1]) < 1e-6;
    let pts = if closed {
        &points[..points.len() - 1]
    } else {
        points
    };
    let n = pts.len();
    if n < if closed { 8 } else { 4 } {
        return None;
    }
    let nf = n as f64;
    let (mx, my) = (
        pts.iter().map(|p| p.0).sum::<f64>() / nf,
        pts.iter().map(|p| p.1).sum::<f64>() / nf,
    );
    let (mut suu, mut suv, mut svv, mut suuu, mut svvv, mut suvv, mut svuu) =
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in pts {
        let (u, v) = (p.0 - mx, p.1 - my);
        suu += u * u;
        suv += u * v;
        svv += v * v;
        suuu += u * u * u;
        svvv += v * v * v;
        suvv += u * v * v;
        svuu += v * u * u;
    }
    let det = suu * svv - suv * suv;
    if det.abs() < 1e-12 * (suu + svv).powi(2).max(1e-30) {
        return None; // the points are in a line
    }
    let (b1, b2) = ((suuu + suvv) / 2.0, (svvv + svuu) / 2.0);
    let (uc, vc) = ((b1 * svv - b2 * suv) / det, (suu * b2 - suv * b1) / det);
    let centre = (mx + uc, my + vc);
    let radius = (uc * uc + vc * vc + (suu + svv) / nf).sqrt();
    if !radius.is_finite() || radius < 1e-6 || radius > 1e5 {
        return None;
    }
    if pts
        .iter()
        .any(|p| (dist(*p, centre) - radius).abs() > FIT * radius + 1e-6)
    {
        return None;
    }
    // the steps round the circle are about even, as a flattened curve's are; a corner or two
    // of a box that happen to lie on a circle are not
    let steps: Vec<f64> = points.windows(2).map(|w| dist(w[0], w[1])).collect();
    let (lo, hi) = steps
        .iter()
        .fold((f64::MAX, 0.0_f64), |(l, h), s| (l.min(*s), h.max(*s)));
    if lo < 1e-9 || hi > 3.0 * lo {
        return None;
    }
    // how far round it goes: the turning from one point to the next, added up
    let mut sweep = 0.0;
    let mut last = (points[0].1 - centre.1).atan2(points[0].0 - centre.0);
    let mut direction = 0.0;
    for p in &points[1..] {
        let a = (p.1 - centre.1).atan2(p.0 - centre.0);
        let mut d = a - last;
        while d > std::f64::consts::PI {
            d -= 2.0 * std::f64::consts::PI;
        }
        while d < -std::f64::consts::PI {
            d += 2.0 * std::f64::consts::PI;
        }
        if direction == 0.0 {
            direction = d.signum();
        } else if d.signum() != direction {
            return None; // it doubles back: not an arc of a circle
        }
        sweep += d.abs();
        last = a;
    }
    Some(Round {
        centre,
        radius,
        sweep: sweep.to_degrees().min(360.0),
    })
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Every circle and arc in a view's visible lines. Pieces of the same circle (an edge the kernel
/// split in two) are put together, and a circle drawn twice is one circle.
pub fn rounds_of(projection: &Projection) -> Vec<Round> {
    let mut out: Vec<Round> = Vec::new();
    for line in &projection.lines {
        if line.kind != VISIBLE && line.kind != OUTLINE {
            continue;
        }
        let Some(r) = fit(&line.points) else { continue };
        let same = out.iter_mut().find(|o| {
            dist(o.centre, r.centre) <= 1e-3 * r.radius + 1e-4
                && (o.radius - r.radius).abs() <= 1e-3 * r.radius + 1e-4
        });
        match same {
            Some(o) => o.sweep = (o.sweep + r.sweep).min(360.0),
            None => out.push(r),
        }
    }
    out
}

/// The straight pieces a view is drawn from that can be pointed at (hidden ones too), as pairs of
/// end points.
pub fn pieces_of(projection: &Projection) -> Vec<(Pt, Pt)> {
    let mut out = Vec::new();
    for Polyline { points, kind } in &projection.lines {
        if kind != VISIBLE && kind != OUTLINE && kind != HIDDEN {
            continue;
        }
        for w in points.windows(2) {
            if dist(w[0], w[1]) > 1e-6 {
                out.push((w[0], w[1]));
            }
        }
    }
    out
}

/// How far a point is from a straight piece.
pub fn distance_to_piece(p: Pt, piece: (Pt, Pt)) -> f64 {
    let (a, b) = piece;
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length2).clamp(0.0, 1.0);
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// The circle or arc a point on the sheet's view means: the one whose edge it is on, or whose
/// middle it is at, within `reach`. The nearer wins; the smaller of two on the same spot.
pub fn pick_round(rounds: &[Round], at: Pt, reach: f64) -> Option<Round> {
    let mut best: Option<(f64, Round)> = None;
    for r in rounds {
        let d = dist(at, r.centre);
        let score = (d - r.radius).abs().min(d);
        let better = match &best {
            None => true,
            Some((s, b)) => {
                score < *s - 1e-9 || ((score - *s).abs() <= 1e-9 && r.radius < b.radius)
            }
        };
        if score <= reach && better {
            best = Some((score, *r));
        }
    }
    best.map(|(_, r)| r)
}
