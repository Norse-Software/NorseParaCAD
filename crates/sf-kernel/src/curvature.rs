//! How strongly a face curves at a place: the two principal curvatures, from the way the outward
//! normal turns along the surface (the shape operator). Worked out in Rust from
//! [`Shape::face_eval`], so it needs nothing of the C++ side and follows the face's orientation:
//! **a convex place (a ball seen from outside, the outside of a rounded edge) is positive, a
//! concave place (a hole's wall, the inside of a fillet) is negative**, and a flat place is zero.

use crate::error::KernelError;
use crate::shape::Shape;

/// The principal curvatures of a face at one place, in 1/mm; `k1 >= k2`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceCurvature {
    pub k1: f64,
    pub k2: f64,
}

impl FaceCurvature {
    /// The Gaussian curvature `k1 * k2` (1/mm^2).
    pub fn gaussian(&self) -> f64 {
        self.k1 * self.k2
    }

    /// The mean curvature `(k1 + k2) / 2` (1/mm).
    pub fn mean(&self) -> f64 {
        0.5 * (self.k1 + self.k2)
    }

    /// The curvature of largest size, with its sign.
    pub fn largest(&self) -> f64 {
        if self.k1.abs() >= self.k2.abs() {
            self.k1
        } else {
            self.k2
        }
    }

    /// The radius of the sharpest bend here (1/|largest|), or `None` where the face is flat.
    pub fn min_radius(&self) -> Option<f64> {
        let k = self.largest().abs();
        (k > 1e-9).then(|| 1.0 / k)
    }
}

type V = [f64; 3];

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// The relative step of the finite differences, of the face's parameter range.
const STEP: f64 = 1e-5;

impl Shape {
    /// The curvature of a face at (u, v). Fails where the surface has no tangent plane (a pole,
    /// a cone tip) or the place is outside what the face can be evaluated at.
    pub fn face_curvature(&self, u: f64, v: f64) -> Result<FaceCurvature, KernelError> {
        let b = self.face_uv_bounds()?;
        let (hu, hv) = (
            STEP * (b[1] - b[0]).abs().max(1e-9),
            STEP * (b[3] - b[2]).abs().max(1e-9),
        );
        let here = self.face_eval(u, v)?;
        if here.singular {
            return Err(KernelError(
                "the face has no tangent plane at that place".to_owned(),
            ));
        }
        // the normal's change per unit of u and of v: central where the face allows it, else
        // one-sided
        let slope = |du: f64, dv: f64, h: f64| -> Result<V, KernelError> {
            let plus = self.face_eval(u + du, v + dv);
            let minus = self.face_eval(u - du, v - dv);
            match (plus, minus) {
                (Ok(p), Ok(m)) => Ok(scale(sub(p.normal, m.normal), 0.5 / h)),
                (Ok(p), Err(_)) => Ok(scale(sub(p.normal, here.normal), 1.0 / h)),
                (Err(_), Ok(m)) => Ok(scale(sub(here.normal, m.normal), 1.0 / h)),
                (Err(e), Err(_)) => Err(e),
            }
        };
        let nu = slope(hu, 0.0, hu)?;
        let nv = slope(0.0, hv, hv)?;
        // first fundamental form and the second one (with the outward normal, convex is +)
        let (e, f, g) = (
            dot(here.du, here.du),
            dot(here.du, here.dv),
            dot(here.dv, here.dv),
        );
        let (l, m, n) = (
            dot(nu, here.du),
            0.5 * (dot(nu, here.dv) + dot(nv, here.du)),
            dot(nv, here.dv),
        );
        let det = e * g - f * f;
        if det.abs() < 1e-18 * (e * g).abs().max(1e-300) || det <= 0.0 {
            return Err(KernelError(
                "the face has no tangent plane at that place".to_owned(),
            ));
        }
        let gaussian = (l * n - m * m) / det;
        let mean = 0.5 * (e * n - 2.0 * f * m + g * l) / det;
        let spread = (mean * mean - gaussian).max(0.0).sqrt();
        Ok(FaceCurvature {
            k1: mean + spread,
            k2: mean - spread,
        })
    }
}
