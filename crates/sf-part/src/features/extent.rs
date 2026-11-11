//! Extrusions that go both ways from the sketch plane: a distance shared half each way
//! (symmetric) or two distances, one on each side, each side with its own taper.

use sf_kernel::{BoolOp, Shape};

use crate::error::{Built, fail};

/// One side of the plane is a tapered prism of `d1` along `dir`, the other `d2` against it.
/// Each side leans by its own taper (positive opens the walls out as they go away from the
/// plane). With no taper on either side it is a single prism, so the faces stay whole.
pub(super) fn two_sided(
    name: &str,
    profile: &Shape,
    dir: [f64; 3],
    d1: f64,
    d2: f64,
    taper1: f64,
    taper2: f64,
) -> Built<Shape> {
    if d1 < 0.0 || d2 < 0.0 || d1 + d2 <= 0.0 {
        return fail(format!(
            "{name}: the distances must not be negative and not both zero"
        ));
    }
    let plain = taper1.abs() < 1e-9 && taper2.abs() < 1e-9;
    if plain {
        let moved = sf_kernel::translate(profile, dir.map(|c| -c * d2))?;
        return Ok(sf_kernel::extrude(&moved, dir, d1 + d2)?);
    }
    let side = |d: f64, taper: f64, sign: f64| -> Built<Option<Shape>> {
        if d < 1e-9 {
            return Ok(None);
        }
        Ok(Some(sf_kernel::extrude_tapered(
            profile,
            dir,
            d * sign,
            taper,
        )?))
    };
    let first = side(d1, taper1, 1.0)?;
    let second = side(d2, taper2, -1.0)?;
    match (first, second) {
        (Some(a), Some(b)) => Ok(sf_kernel::combine(&a, &b, BoolOp::Join)?),
        (Some(a), None) | (None, Some(a)) => Ok(a),
        (None, None) => fail(format!("{name}: both distances are zero")),
    }
}
