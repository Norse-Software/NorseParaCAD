//! Threads on a cone: the ridge of a tapered thread (`cpp/threads.cpp`). The cylindrical ridge is
//! [`crate::thread_ridge`].

use crate::error::KernelError;
use crate::ffi;
use crate::shape::Shape;

/// A thread ridge round Z from z = 0, straight or tapered: a trapezoid in the plane through the
/// axis, `w_in` wide at radius `r_in` and `w_out` wide at `r_out` (both at z = 0), carried round
/// and up `pitch` (the lead) for each turn, `length` in all, while its radii change by `taper` for
/// every unit of length along Z (1/32 for a pipe thread's 1 in 16 on the diameter; negative to
/// narrow; 0 for a straight thread). The flanks stay square to the axis. A negative `pitch` winds
/// the other way (a left-hand thread: clockwise going up, seen from the tip of +Z), made as such
/// and not mirrored.
pub fn thread_ridge_tapered(
    r_in: f64,
    r_out: f64,
    w_in: f64,
    w_out: f64,
    pitch: f64,
    length: f64,
    taper: f64,
) -> Result<Shape, KernelError> {
    Ok(Shape::from_ptr(ffi::thread_ridge_tapered(
        r_in, r_out, w_in, w_out, pitch, length, taper,
    )?))
}
