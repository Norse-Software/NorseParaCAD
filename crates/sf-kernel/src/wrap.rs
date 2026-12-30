//! Wrapping a flat profile round a cylinder: the face is rolled onto the cylinder without
//! stretching, so a length across the axis becomes the same length of arc and the area stays the
//! same (see `cpp/wrap.cpp`).

use crate::error::KernelError;
use crate::ffi;
use crate::shape::Shape;

/// The cylinder a profile is wrapped onto: a point of its axis, the axis, its radius, and the
/// direction from the axis to the line where the profile's plane faces it (square to the axis).
#[derive(Debug, Clone, Copy)]
pub struct Cylinder {
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub radius: f64,
    pub toward: [f64; 3],
}

fn unit(v: [f64; 3]) -> Result<[f64; 3], KernelError> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n < 1e-12 {
        return Err(KernelError(
            "a direction of the cylinder is zero".to_owned(),
        ));
    }
    Ok(v.map(|c| c / n))
}

/// A flat `face` lying in a plane parallel to the cylinder's axis rolled onto the cylinder: a
/// point of the plane at distance `u` across the axis from the line where the plane faces the
/// cylinder (measured along `axis x toward`) and `v` along the axis goes to the angle `u / radius`
/// from that line at height `v`. The new face lies on the cylinder; its area is the flat face's.
/// `reverse` turns the new face over (for a flat face that looks away from `toward`). Refused when
/// the face reaches half a turn or more either way from the facing line.
pub fn wrap_on_cylinder(
    face: &Shape,
    cylinder: &Cylinder,
    reverse: bool,
) -> Result<Shape, KernelError> {
    let axis = unit(cylinder.axis)?;
    // only the part of `toward` square to the axis counts
    let t = cylinder.toward;
    let along = t[0] * axis[0] + t[1] * axis[1] + t[2] * axis[2];
    let toward = unit([0, 1, 2].map(|i| t[i] - axis[i] * along))?;
    let o = cylinder.origin;
    let frame = [
        o[0], o[1], o[2], axis[0], axis[1], axis[2], toward[0], toward[1], toward[2],
    ];
    Ok(Shape::from_ptr(ffi::wrap_on_cylinder(
        face.raw(),
        &frame,
        cylinder.radius,
        reverse,
    )?))
}
