//! Curvature analysis: Gaussian and mean curvature and the sharpest radius at every node of
//! every face, and the smallest radius of the part.
//!
//! Sign: **convex is positive, concave negative** (see [`sf_kernel::FaceCurvature`]); a flat place
//! has zero curvature and no radius. At a node with principal curvatures `k1 >= k2`:
//! the convex radius there is `1 / k1` when `k1 > 0` and the concave radius `1 / -k2` when
//! `k2 < 0`.

use super::{Surface, V3};
use sf_kernel::SurfaceType;

/// Curvature below this (1/mm) counts as flat: a radius of a kilometre.
pub const FLAT: f64 = 1e-6;

/// Gaussian, mean and the two radii at one node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NodeCurve {
    pub k1: f64,
    pub k2: f64,
}

impl NodeCurve {
    pub fn gaussian(&self) -> f64 {
        self.k1 * self.k2
    }

    pub fn mean(&self) -> f64 {
        0.5 * (self.k1 + self.k2)
    }

    /// The radius of the convex bend here, if there is one.
    pub fn convex_radius(&self) -> Option<f64> {
        (self.k1 > FLAT).then(|| 1.0 / self.k1)
    }

    /// The radius of the concave bend here, if there is one.
    pub fn concave_radius(&self) -> Option<f64> {
        (self.k2 < -FLAT).then(|| -1.0 / self.k2)
    }

    /// The sharpest radius here, convex or concave.
    pub fn min_radius(&self) -> Option<f64> {
        match (self.convex_radius(), self.concave_radius()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

/// The curvature of one face at each of its nodes (None: it could not be worked out there, a
/// pole for instance). A flat face is zero everywhere without asking the kernel for each node.
pub fn face_curves(surface: &Surface, face: usize) -> Vec<Option<NodeCurve>> {
    let f = &surface.faces[face];
    let Some(m) = &f.uv else { return Vec::new() };
    if f.kind == SurfaceType::Plane {
        return vec![Some(NodeCurve { k1: 0.0, k2: 0.0 }); m.nodes.len()];
    }
    m.nodes
        .iter()
        .map(|n| {
            f.shape
                .face_curvature(n.u, n.v)
                .ok()
                .map(|c| NodeCurve { k1: c.k1, k2: c.k2 })
        })
        .collect()
}

/// The smallest radius found on a face and where.
#[derive(Debug, Clone, Copy)]
pub struct Sharpest {
    pub radius: f64,
    pub convex: bool,
    pub at: V3,
}

/// Summary of a face: ranges of the curvatures and its sharpest convex and concave places.
#[derive(Debug, Clone, Default)]
pub struct FaceCurve {
    pub gaussian: Option<(f64, f64)>,
    pub mean: Option<(f64, f64)>,
    pub convex: Option<Sharpest>,
    pub concave: Option<Sharpest>,
}

impl FaceCurve {
    /// The sharper of the convex and the concave bend.
    pub fn sharpest(&self) -> Option<Sharpest> {
        match (self.convex, self.concave) {
            (Some(a), Some(b)) => Some(if b.radius < a.radius { b } else { a }),
            (a, b) => a.or(b),
        }
    }
}

fn widen(r: &mut Option<(f64, f64)>, x: f64) {
    *r = Some(match *r {
        Some((lo, hi)) => (lo.min(x), hi.max(x)),
        None => (x, x),
    });
}

/// Summarise a face from the curvature at its nodes.
pub fn summarise(surface: &Surface, face: usize, curves: &[Option<NodeCurve>]) -> FaceCurve {
    let mut out = FaceCurve::default();
    let Some(m) = &surface.faces[face].uv else {
        return out;
    };
    for (n, c) in m.nodes.iter().zip(curves) {
        let Some(c) = c else { continue };
        widen(&mut out.gaussian, c.gaussian());
        widen(&mut out.mean, c.mean());
        // among equal radii the first node found stays (a cylinder is the same all over)
        if let Some(r) = c.convex_radius()
            && out.convex.is_none_or(|b| r < b.radius * (1.0 - 1e-9))
        {
            out.convex = Some(Sharpest {
                radius: r,
                convex: true,
                at: n.point,
            });
        }
        if let Some(r) = c.concave_radius()
            && out.concave.is_none_or(|b| r < b.radius * (1.0 - 1e-9))
        {
            out.concave = Some(Sharpest {
                radius: r,
                convex: false,
                at: n.point,
            });
        }
    }
    out
}

/// The stripe coordinate of the zebra overlay at a point of a surface seen from `eye`: see
/// [`zebra_coordinate_along`].
pub fn zebra_coordinate(point: V3, normal: V3, eye: V3, axis: V3, stripes: f64) -> f64 {
    let d = super::unit(super::sub(point, eye)).unwrap_or([0.0, 0.0, -1.0]);
    zebra_coordinate_along(d, normal, axis, stripes)
}

/// The stripe coordinate for a unit view ray `d` (from the eye towards the surface) and a unit
/// surface normal `n`: the reflected ray's component along the stripe direction `axis`, times
/// `stripes / 2`. The reflection is `r = d - 2 (d . n) n`. The coordinate goes through one full
/// stripe (light and dark) per 1.0, so `stripes` periods fit over the whole range of directions.
pub fn zebra_coordinate_along(d: V3, normal: V3, axis: V3, stripes: f64) -> f64 {
    let dn = super::dot(d, normal);
    let r = [
        d[0] - 2.0 * dn * normal[0],
        d[1] - 2.0 * dn * normal[1],
        d[2] - 2.0 * dn * normal[2],
    ];
    0.5 * stripes * super::dot(r, axis)
}

/// Whether a stripe coordinate is on a light stripe (the first half of each period).
pub fn zebra_light(coordinate: f64) -> bool {
    coordinate.rem_euclid(1.0) < 0.5
}
