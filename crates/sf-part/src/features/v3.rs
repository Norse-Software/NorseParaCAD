//! Small vector helpers and the half-space trim shared by the welding, frame and mould features.

use sf_kernel::{BoolOp, KernelError, Shape};

pub(crate) type V3 = [f64; 3];

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub(crate) fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn unit(a: V3) -> Option<V3> {
    let n = len(a);
    (n > 1e-9).then(|| mul(a, 1.0 / n))
}

/// A unit vector at right angles to `n` (which is a unit vector).
pub(crate) fn any_perp(n: V3) -> V3 {
    let helper = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit(cross(n, helper)).unwrap_or([0.0, 0.0, 1.0])
}

/// What is left of `shape` on the side `keep` points to from the plane through `point`.
pub(crate) fn keep_side(
    shape: &Shape,
    point: V3,
    keep: V3,
    size: f64,
) -> Result<Shape, KernelError> {
    let n = unit(keep).ok_or_else(|| KernelError("a trim plane has no direction".into()))?;
    // a slab on the far side of the plane, in a frame whose Z is the kept direction
    let slab = sf_kernel::box_shape(2.0 * size, 2.0 * size, size, [-size, -size, -size], false)?;
    let slab = sf_kernel::place_frame(&slab, point, n, any_perp(n))?;
    sf_kernel::combine(shape, &slab, BoolOp::Cut)
}

/// The volume of a shape (0 when it has none).
pub(crate) fn volume(s: &Shape) -> f64 {
    s.properties().map_or(0.0, |p| p.volume)
}
