#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A coil, checked against what the sweep is worked out to hold. A profile kept in the plane
//! through the axis fills, at each angle round the axis, just that profile, so in cylindrical
//! coordinates the volume is the sum over the angle of the integral of rho over the profile:
//! for a profile symmetric about its centre at radius R that is area * R per radian (Pappus).
//! Nothing here is shared with the kernel.

use std::f64::consts::PI;

use sf_kernel::{BBox, CoilProfile, Shape, coil_solid, mesh};

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

fn near(got: f64, want: f64, tol: f64, what: &str) {
    assert!(
        (got - want).abs() <= tol * want.abs().max(1e-9),
        "{what}: {got} against {want}"
    );
}

/// The box round the mesh's corners (the kernel's own box is loose on swept surfaces).
fn tight(s: &Shape) -> BBox {
    let m = mesh::mesh_data(s, Some(0.005)).unwrap();
    let mut b = BBox {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };
    for f in m.faces.iter().flatten() {
        for p in f.positions.chunks(3) {
            for (i, &c) in p.iter().enumerate() {
                b.min[i] = b.min[i].min(c);
                b.max[i] = b.max[i].max(c);
            }
        }
    }
    b
}

const R: f64 = 10.0;
const P: f64 = 4.0;
const WIRE: f64 = 1.0;

fn round() -> CoilProfile {
    CoilProfile::Round { wire_radius: WIRE }
}

fn rect() -> CoilProfile {
    CoilProfile::Rectangular {
        width: 2.0,
        height: 1.5,
    }
}

#[test]
fn whole_turns_of_a_round_wire_hold_area_times_the_way_round() {
    sf_kernel::init();
    for turns in [1.0, 5.0] {
        let c = coil_solid(round(), R, P, turns, false, false).unwrap();
        assert!(c.is_valid());
        near(
            volume(&c),
            PI * WIRE * WIRE * 2.0 * PI * R * turns,
            3e-3,
            &format!("{turns} turns"),
        );
    }
}

#[test]
fn whole_turns_of_a_rectangular_wire_hold_area_times_the_way_round() {
    sf_kernel::init();
    let c = coil_solid(rect(), R, P, 4.0, false, false).unwrap();
    assert!(c.is_valid());
    near(
        volume(&c),
        2.0 * 1.5 * 2.0 * PI * R * 4.0,
        3e-3,
        "rectangular",
    );
}

#[test]
fn a_rectangular_wire_may_be_taller_than_half_the_pitch() {
    sf_kernel::init();
    // 3 tall in a pitch of 4: the turns clear each other by 1
    let c = coil_solid(
        CoilProfile::Rectangular {
            width: 2.0,
            height: 3.0,
        },
        R,
        P,
        3.0,
        false,
        false,
    )
    .unwrap();
    near(
        volume(&c),
        2.0 * 3.0 * 2.0 * PI * R * 3.0,
        3e-3,
        "tall rectangle",
    );
}

#[test]
fn fractional_turns_scale_the_volume() {
    sf_kernel::init();
    let c = coil_solid(round(), R, P, 2.5, false, false).unwrap();
    near(
        volume(&c),
        PI * WIRE * WIRE * 2.0 * PI * R * 2.5,
        3e-3,
        "round 2.5",
    );
    let c = coil_solid(rect(), R, P, 0.75, false, false).unwrap();
    near(volume(&c), 3.0 * 2.0 * PI * R * 0.75, 3e-3, "rect 0.75");
}

#[test]
fn the_coil_spans_the_helix_plus_the_wire_in_z_and_the_radius_in_x_and_y() {
    sf_kernel::init();
    let c = coil_solid(round(), R, P, 3.0, false, false).unwrap();
    let b = tight(&c);
    // the centre line runs from z = 0 to 3 P; the wire adds its radius at both ends
    assert!((b.min[2] + WIRE).abs() < 0.05, "{b:?}");
    assert!((b.max[2] - (3.0 * P + WIRE)).abs() < 0.05, "{b:?}");
    assert!((b.max[0] - (R + WIRE)).abs() < 0.05, "{b:?}");
    assert!((b.min[0] + (R + WIRE)).abs() < 0.05, "{b:?}");
}

#[test]
fn a_left_handed_coil_is_the_right_handed_one_mirrored_in_y() {
    sf_kernel::init();
    let right = coil_solid(round(), R, P, 0.75, false, false).unwrap();
    let left = coil_solid(round(), R, P, 0.75, true, false).unwrap();
    near(volume(&left), volume(&right), 1e-6, "volume");
    let (cr, cl) = (
        right.properties().unwrap().centre,
        left.properties().unwrap().centre,
    );
    // y = (R^2 + r^2/4) / (R * angle): the integral of sin over 0..1.5 pi is 1
    let want = (R * R + WIRE * WIRE / 4.0) / (R * 1.5 * PI);
    near(cr[1], want, 5e-3, "right-handed y centre");
    near(cl[1], -want, 5e-3, "left-handed y centre");
    near(cl[0], cr[0], 1e-3, "x centre");
    near(cl[2], cr[2], 1e-3, "z centre");
    // the bounding boxes are mirrored: three quarters of a turn reach -y but not much +y
    let (br, bl) = (tight(&right), tight(&left));
    assert!((br.min[1] + bl.max[1]).abs() < 0.05, "{br:?} {bl:?}");
    assert!((br.max[1] + bl.min[1]).abs() < 0.05, "{br:?} {bl:?}");
    assert!(br.max[1] > R && bl.min[1] < -R, "{br:?} {bl:?}");
}

/// Area of the part of a disc of radius `r`, centre `d` above a line, that is below it.
fn segment_below(r: f64, d: f64) -> f64 {
    if d >= r {
        0.0
    } else {
        r * r * (d / r).acos() - d * (r * r - d * d).sqrt()
    }
}

#[test]
fn flat_ends_remove_what_sticks_out_of_the_first_and_last_planes() {
    sf_kernel::init();
    let turns = 3.0;
    let height = P * turns;
    // the centre of the profile is at height P phi / 2 pi; the profile reaches below z = 0
    // while that is under WIRE, that is for phi up to 2 pi WIRE / P; the end is the same
    let steps = 200_000;
    let phi_end = 2.0 * PI * WIRE / P;
    let dphi = phi_end / f64::from(steps);
    let mut one_end = 0.0;
    for i in 0..steps {
        let phi = (f64::from(i) + 0.5) * dphi;
        one_end += segment_below(WIRE, P * phi / (2.0 * PI)) * R * dphi;
    }
    let free = PI * WIRE * WIRE * 2.0 * PI * R * turns;
    let want = free - 2.0 * one_end;
    assert!(2.0 * one_end > 0.01 * free, "a case with something to cut");
    let c = coil_solid(round(), R, P, turns, false, true).unwrap();
    assert!(c.is_valid());
    near(volume(&c), want, 3e-3, "ground round");
    let b = tight(&c);
    assert!(b.min[2] > -0.01 && b.max[2] < height + 0.01, "{b:?}");
}

#[test]
fn flat_ends_of_a_rectangular_wire_remove_a_closed_form_amount() {
    sf_kernel::init();
    let turns = 4.0;
    let (w, h) = (2.0, 1.5);
    // each end: R w times the integral over phi of (h/2 - P phi / 2 pi), which is (h/2)^2 pi / P
    let end = R * w * (h / 2.0) * (h / 2.0) * PI / P;
    let want = w * h * 2.0 * PI * R * turns - 2.0 * end;
    let c = coil_solid(rect(), R, P, turns, false, true).unwrap();
    assert!(c.is_valid());
    near(volume(&c), want, 3e-3, "ground rectangular");
}

#[test]
fn a_ground_left_handed_coil_has_the_same_volume() {
    sf_kernel::init();
    let a = coil_solid(round(), R, P, 3.0, false, true).unwrap();
    let b = coil_solid(round(), R, P, 3.0, true, true).unwrap();
    near(volume(&b), volume(&a), 1e-6, "volume");
}

#[test]
fn a_coil_that_cannot_exist_is_refused() {
    sf_kernel::init();
    let r = |p, radius, pitch, turns| coil_solid(p, radius, pitch, turns, false, false);
    assert!(
        r(round(), R, 2.0, 3.0).is_err(),
        "wire as thick as the pitch"
    );
    assert!(
        r(round(), R, 1.5, 3.0).is_err(),
        "wire thicker than the pitch"
    );
    assert!(r(round(), 0.5, P, 3.0).is_err(), "radius under the wire's");
    assert!(r(round(), R, P, 0.0).is_err(), "no turns");
    assert!(r(round(), R, 0.0, 3.0).is_err(), "no pitch");
    assert!(
        r(CoilProfile::Round { wire_radius: 0.0 }, R, P, 3.0).is_err(),
        "no wire"
    );
    assert!(
        r(
            CoilProfile::Rectangular {
                width: 2.0,
                height: 4.0
            },
            R,
            P,
            3.0
        )
        .is_err(),
        "rectangle as tall as the pitch"
    );
    assert!(
        r(
            CoilProfile::Rectangular {
                width: 30.0,
                height: 1.0
            },
            R,
            P,
            3.0
        )
        .is_err(),
        "rectangle wider than the radius"
    );
}
