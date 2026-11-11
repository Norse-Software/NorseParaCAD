//! Cross-section properties of a solid cut by a plane, from its triangle mesh.
//!
//! A plane square to the axis `a` cuts each triangle that straddles it in a short segment. The
//! segment is turned to run along `a x n` (`n` the triangle's outward normal): for a closed mesh
//! wound outwards that makes every outer boundary of the section run anticlockwise and every
//! hole clockwise, seen from the tip of `a`. Green's theorem then gives the area, the first and
//! the second moments of area as sums over the segments, with no need to join them into loops:
//!
//! ```text
//! c   = x0 y1 - x1 y0                       (each segment)
//! A   = sum c / 2
//! Sx  = integral x dA  = sum (x0 + x1) c / 6
//! Sy  = integral y dA  = sum (y0 + y1) c / 6
//! Ixx = integral y^2 dA = sum (y0^2 + y0 y1 + y1^2) c / 12
//! Iyy = integral x^2 dA = sum (x0^2 + x0 x1 + x1^2) c / 12
//! Ixy = integral x y dA = sum (x0 y1 + 2 x0 y0 + 2 x1 y1 + x1 y0) c / 24
//! ```
//!
//! (the shoelace formulas of a polygon, summed edge by edge). The moments about the centroid
//! follow by the parallel axis theorem. Coordinates in the plane are `u` and `v` of a
//! right-handed frame (`u x v = a`).

use crate::geom::{V3, cross, dot, sub};

/// Where the slicing happens: a point on the axis, the unit axis, and two unit vectors across it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub axis: V3,
    pub u: V3,
    pub v: V3,
}

impl Frame {
    /// The position of a point along the axis.
    pub fn along(&self, p: V3) -> f64 {
        dot(sub(p, self.origin), self.axis)
    }

    /// The point's coordinates across the axis.
    pub fn across(&self, p: V3) -> [f64; 2] {
        let d = sub(p, self.origin);
        [dot(d, self.u), dot(d, self.v)]
    }

    /// The point at `s` along the axis and (`u`, `v`) across it.
    pub fn point(&self, s: f64, uv: [f64; 2]) -> V3 {
        [0, 1, 2].map(|k| self.origin[k] + s * self.axis[k] + uv[0] * self.u[k] + uv[1] * self.v[k])
    }
}

/// One directed segment of a section boundary, in (u, v).
pub type Segment = ([f64; 2], [f64; 2]);

/// The section of the closed mesh `tris` (wound outwards) by the plane at `s` along the axis.
/// A corner exactly on the plane counts as above it, which is the same as cutting a hair below:
/// the boundary stays closed even where a face lies in the plane.
pub fn slice(tris: &[[V3; 3]], frame: &Frame, s: f64) -> Vec<Segment> {
    let mut out = Vec::new();
    for t in tris {
        let d = t.map(|p| frame.along(p) - s);
        let below = d.map(|x| x < 0.0);
        let n_below = below.iter().filter(|b| **b).count();
        if n_below == 0 || n_below == 3 {
            continue;
        }
        let mut pts: Vec<V3> = Vec::with_capacity(2);
        for (i, j) in [(0, 1), (1, 2), (2, 0)] {
            if below[i] != below[j] {
                let f = d[i] / (d[i] - d[j]);
                pts.push([0, 1, 2].map(|k| t[i][k] + f * (t[j][k] - t[i][k])));
            }
        }
        if pts.len() != 2 {
            continue;
        }
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let along = cross(frame.axis, n);
        let (mut p, mut q) = (pts[0], pts[1]);
        if dot(sub(q, p), along) < 0.0 {
            std::mem::swap(&mut p, &mut q);
        }
        let (a, b) = (frame.across(p), frame.across(q));
        if a != b {
            out.push((a, b));
        }
    }
    out
}

/// Area properties of a section, in the (u, v) coordinates of the frame. The second moments are
/// about the centroid.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub area: f64,
    /// The centroid (u, v).
    pub centroid: [f64; 2],
    /// integral (u - cu)^2 dA.
    pub iuu: f64,
    /// integral (v - cv)^2 dA.
    pub ivv: f64,
    /// integral (u - cu)(v - cv) dA.
    pub iuv: f64,
    /// The corners of the boundary relative to the centroid: a stress that is linear over the
    /// section is largest at one of them.
    pub corners: Vec<[f64; 2]>,
    /// The extent of the section: smallest and largest u, smallest and largest v (absolute).
    pub bounds: [f64; 4],
}

impl Section {
    /// The smaller and the larger principal second moment of area.
    pub fn principal(&self) -> (f64, f64) {
        let mean = 0.5 * (self.iuu + self.ivv);
        let r = (0.25 * (self.iuu - self.ivv).powi(2) + self.iuv * self.iuv).sqrt();
        (mean - r, mean + r)
    }

    /// The larger of the two widths across the axis.
    pub fn size(&self) -> f64 {
        (self.bounds[1] - self.bounds[0]).max(self.bounds[3] - self.bounds[2])
    }
}

/// The properties of the region bounded by `segments` (directed: outer boundaries anticlockwise,
/// holes clockwise). None when the area is not positive (no section, or a mesh wound the wrong
/// way).
pub fn properties(segments: &[Segment]) -> Option<Section> {
    let (mut a2, mut sx6, mut sy6, mut ixx12, mut iyy12, mut ixy24) =
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut bounds = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for &([x0, y0], [x1, y1]) in segments {
        let c = x0 * y1 - x1 * y0;
        a2 += c;
        sx6 += (x0 + x1) * c;
        sy6 += (y0 + y1) * c;
        ixx12 += (y0 * y0 + y0 * y1 + y1 * y1) * c;
        iyy12 += (x0 * x0 + x0 * x1 + x1 * x1) * c;
        ixy24 += (x0 * y1 + 2.0 * x0 * y0 + 2.0 * x1 * y1 + x1 * y0) * c;
        for (x, y) in [(x0, y0), (x1, y1)] {
            bounds = [
                bounds[0].min(x),
                bounds[1].max(x),
                bounds[2].min(y),
                bounds[3].max(y),
            ];
        }
    }
    let area = a2 / 2.0;
    if !(area.is_finite() && area > 1e-12) {
        return None;
    }
    let cu = sx6 / 6.0 / area;
    let cv = sy6 / 6.0 / area;
    let iuu = iyy12 / 12.0 - area * cu * cu;
    let ivv = ixx12 / 12.0 - area * cv * cv;
    let iuv = ixy24 / 24.0 - area * cu * cv;
    let corners = segments
        .iter()
        .flat_map(|(p, q)| [*p, *q])
        .map(|[x, y]| [x - cu, y - cv])
        .collect();
    Some(Section {
        area,
        centroid: [cu, cv],
        iuu,
        ivv,
        iuv,
        corners,
        bounds,
    })
}

/// The properties of a closed polygon (anticlockwise), by the same sums.
pub fn polygon(points: &[[f64; 2]]) -> Option<Section> {
    let n = points.len();
    let segs: Vec<Segment> = (0..n).map(|i| (points[i], points[(i + 1) % n])).collect();
    properties(&segs)
}
