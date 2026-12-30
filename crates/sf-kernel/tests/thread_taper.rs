#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The ridge of a tapered thread (a conical helix), checked against formulas worked out here.
//!
//! Volume: at the angle theta round the axis the profile is the first one moved out by
//! `taper * lead * theta / 2 pi` and up by `lead * theta / 2 pi`. That move is a shear of the
//! (r, z) plane with determinant 1, so the slice of the solid between theta and theta + d theta
//! has the volume `A * (r_c + taper * z(theta)) * d theta` (A the area of the trapezoid, r_c the
//! radius of its centre of area at the start). Over the whole length L that is
//! `A * 2 pi * turns * (r_c + taper * L / 2)`: the cylindrical Pappus volume at the mean radius.

use std::f64::consts::PI;

use sf_kernel::Shape;
use sf_kernel::threads::thread_ridge_tapered;

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

/// Whether a point is inside a solid: a small ball there is (almost) all inside it. A ball that
/// is cut in two by a surface fails the test, so every probe must keep clear of the surfaces.
fn inside(s: &Shape, p: [f64; 3]) -> bool {
    let r = 0.008;
    let ball = sf_kernel::sphere(r, p).unwrap();
    let full = 4.0 / 3.0 * PI * r.powi(3);
    let v = sf_kernel::boolean(s, &ball, sf_kernel::BoolOp::Intersect)
        .and_then(|b| b.properties())
        .map_or(0.0, |p| p.volume);
    assert!(
        v < 0.05 * full || v > 0.95 * full,
        "the probe at {p:?} is on a surface ({v} of {full})"
    );
    v > 0.5 * full
}

/// Area of the trapezoid and the radius of its centre of area (the moment over the area).
fn area_and_centre(r_in: f64, r_out: f64, w_in: f64, w_out: f64) -> (f64, f64) {
    let h = r_out - r_in;
    let area = (w_in + w_out) / 2.0 * h;
    // centroid of a trapezoid from its wider-or-not side at r_in: h (w_in + 2 w_out) / (3 (w_in + w_out))
    let rc = r_in + h * (w_in + 2.0 * w_out) / (3.0 * (w_in + w_out));
    (area, rc)
}

const TAPER: f64 = 1.0 / 32.0; // 1 in 16 on the diameter

#[test]
fn a_tapered_ridge_has_the_volume_of_its_profile_carried_round_at_its_mean_radius() {
    sf_kernel::init();
    let (r_in, r_out, w_in, w_out, lead, length) = (9.0, 10.0, 1.2, 0.3, 1.814, 8.0 * 1.814);
    let (area, rc) = area_and_centre(r_in, r_out, w_in, w_out);
    let turns = length / lead;
    for taper in [TAPER, -TAPER] {
        let ridge = thread_ridge_tapered(r_in, r_out, w_in, w_out, lead, length, taper).unwrap();
        assert!(ridge.is_valid(), "taper {taper}");
        let want = area * 2.0 * PI * turns * (rc + taper * length / 2.0);
        let got = volume(&ridge);
        assert!(
            (got - want).abs() < 1e-3 * want,
            "taper {taper}: {got} against {want}"
        );
    }
    // the taper changes it: grown and shrunk differ from the cylinder by the same amount
    let cyl = area * 2.0 * PI * turns * rc;
    let grown =
        volume(&thread_ridge_tapered(r_in, r_out, w_in, w_out, lead, length, TAPER).unwrap());
    assert!(grown - cyl > 0.5 * area * 2.0 * PI * turns * TAPER * length / 2.0);
    // no taper is the cylindrical ridge
    let flat = thread_ridge_tapered(r_in, r_out, w_in, w_out, lead, length, 0.0).unwrap();
    assert!((volume(&flat) - cyl).abs() < 1e-3 * cyl);
}

#[test]
fn the_radius_grows_by_the_taper_from_one_end_to_the_other_and_the_helix_winds_right_handed() {
    sf_kernel::init();
    let (r_in, r_out, w_in, w_out, lead, length) = (9.0, 10.0, 0.7, 0.3, 2.0, 12.0);
    let ridge = thread_ridge_tapered(r_in, r_out, w_in, w_out, lead, length, TAPER).unwrap();
    // a quarter turn on (+Y) the ridge's middle has climbed a quarter lead (right hand)
    for k in [0.0, 5.0] {
        let z = lead * (k + 0.25);
        let r_mid = (r_in + r_out) / 2.0 + TAPER * z;
        assert!(inside(&ridge, [0.0, r_mid, z]), "z {z}");
        // half a lead higher or lower is between the turns
        assert!(!inside(&ridge, [0.0, r_mid, z + lead / 2.0]));
        assert!(!inside(&ridge, [0.0, r_mid, z - lead / 2.0]));
        // just inside the outer radius at that height, and just past it is outside
        let r_top = r_out + TAPER * z;
        assert!(inside(&ridge, [0.0, r_top - 0.02, z]));
        assert!(!inside(&ridge, [0.0, r_top + 0.02, z]));
        let r_root = r_in + TAPER * z;
        assert!(inside(&ridge, [0.0, r_root + 0.02, z]));
        assert!(!inside(&ridge, [0.0, r_root - 0.02, z]));
    }
    // at the far end the outer radius is the start's plus the taper times the length (5.75 turns:
    // the last whole turn's quarter point is at z = 10.5)
    let z = 10.5;
    let r_top = r_out + TAPER * z;
    assert!((r_top - (10.0 + 10.5 / 32.0)).abs() < 1e-12);
    assert!(inside(&ridge, [0.0, r_top - 0.02, z]));
    assert!(!inside(&ridge, [0.0, r_top + 0.02, z]));
    // a radius past the start's crest but under the end's: outside at the start, inside at the end
    let r = r_out + 0.28;
    assert!(!inside(&ridge, [0.0, r, lead * 0.25]));
    assert!(inside(&ridge, [0.0, r, z]));
    // a narrowing ridge ends inside where it started
    let narrowing = thread_ridge_tapered(r_in, r_out, w_in, w_out, lead, length, -TAPER).unwrap();
    let z = lead * 5.25;
    assert!(inside(&narrowing, [0.0, r_out - TAPER * z - 0.02, z]));
    assert!(!inside(&narrowing, [0.0, r_out - 0.02, z]));
}

#[test]
fn a_taper_that_closes_the_thread_on_its_axis_or_is_too_steep_is_refused() {
    sf_kernel::init();
    assert!(thread_ridge_tapered(1.0, 1.5, 0.3, 0.1, 1.0, 40.0, -TAPER).is_err());
    assert!(thread_ridge_tapered(9.0, 10.0, 0.3, 0.1, 1.0, 4.0, 1.5).is_err());
    assert!(thread_ridge_tapered(9.0, 8.0, 0.3, 0.1, 1.0, 4.0, TAPER).is_err());
}
