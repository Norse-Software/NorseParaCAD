#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sweeps with a twist and with a guide curve, against numbers worked out here (Cavalieri for the
//! straight path, Pappus for the bent one, the frustum for a guide that sizes the profile, and the
//! corner of a turned square from cos and sin).

use std::f64::consts::PI;

use sf_kernel::sweeps::{SweepGuide, guided_sweep};
use sf_kernel::{BoolOp, Shape, arc_edge, boolean, box_shape, line_edge, polygon_face, wire_of};

fn volume(s: &Shape) -> f64 {
    s.properties().expect("properties").volume
}

fn centre(s: &Shape) -> [f64; 3] {
    s.properties().expect("properties").centre
}

/// The part of `s` inside the box from `lo` to `hi`.
fn slab(s: &Shape, lo: [f64; 3], hi: [f64; 3]) -> Shape {
    let b = box_shape(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2], lo, false).unwrap();
    boolean(s, &b, BoolOp::Intersect).expect("slab")
}

/// How far `s` reaches: the least and greatest x, y and z, measured as the distance to a wall
/// 500 away (exact, not the loose box of the surfaces' control points).
fn extent(s: &Shape) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
    for axis in 0..3 {
        for sign in [-1.0, 1.0] {
            let mut origin = [-1000.0; 3];
            let mut size = [2000.0; 3];
            origin[axis] = if sign > 0.0 { 500.0 } else { -501.0 };
            size[axis] = 1.0;
            let wall = box_shape(size[0], size[1], size[2], origin, false).unwrap();
            let d = sf_kernel::distance_between(s, &wall).unwrap();
            if sign > 0.0 {
                hi[axis] = 500.0 - d;
            } else {
                lo[axis] = d - 500.0;
            }
        }
    }
    (lo, hi)
}

fn straight(h: f64) -> Shape {
    wire_of(&[&line_edge([0.0, 0.0, 0.0], [0.0, 0.0, h]).unwrap()]).unwrap()
}

/// A rectangle in the plane z = 0.
fn rect(x0: f64, x1: f64, y0: f64, y1: f64) -> Shape {
    polygon_face(&[[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]]).unwrap()
}

const H: f64 = 60.0;

#[test]
fn a_twisted_square_keeps_its_volume_and_is_turned_by_the_share_of_the_twist() {
    let square = rect(-10.0, 10.0, -10.0, 10.0);
    let s = guided_sweep(&square, &straight(H), SweepGuide::Twist(PI / 2.0)).expect("twist");
    // every level is the same square, turned: 20 x 20 x 60
    let v = volume(&s);
    assert!((v - 24_000.0).abs() < 1e-3 * 24_000.0, "{v}");
    // halfway up it is turned 45 degrees: its corners reach 10 sqrt 2 out along x
    let mid = slab(&s, [-50.0, -50.0, 29.5], [50.0, 50.0, 30.5]);
    let (_, hi) = extent(&mid);
    assert!((hi[0] - 10.0 * 2f64.sqrt()).abs() < 0.03, "{hi:?}");
    // with no twist it stays 10 out
    let plain = guided_sweep(&square, &straight(H), SweepGuide::Twist(0.0)).unwrap();
    let (_, hi0) = extent(&slab(&plain, [-50.0, -50.0, 29.5], [50.0, 50.0, 30.5]));
    assert!((hi0[0] - 10.0).abs() < 1e-3, "{hi0:?}");
}

#[test]
fn a_twist_turns_counter_clockwise_about_the_path_and_carries_a_region_off_the_path_round() {
    // a 10 x 10 square centred at (15, 0), turned 90 degrees on the way up
    let s = guided_sweep(
        &rect(10.0, 20.0, -5.0, 5.0),
        &straight(H),
        SweepGuide::Twist(PI / 2.0),
    )
    .expect("twist");
    let v = volume(&s);
    assert!((v - 6000.0).abs() < 1e-3 * 6000.0, "{v}");
    // the top millimetre: the centre is turned from 88.5 to 90 degrees; its mean is
    // 15 (mean cos, mean sin) over that range, the integral of cos and sin divided by the range
    let (a0, a1) = (88.5f64.to_radians(), 90f64.to_radians());
    let want_x = 15.0 * (a1.sin() - a0.sin()) / (a1 - a0);
    let want_y = 15.0 * (a0.cos() - a1.cos()) / (a1 - a0);
    let c = centre(&slab(&s, [-50.0, -50.0, H - 1.0], [50.0, 50.0, H]));
    assert!(
        (c[0] - want_x).abs() < 0.02 && (c[1] - want_y).abs() < 0.02,
        "{c:?} against ({want_x}, {want_y})"
    );
    // the other way round the centre ends at -y
    let back = guided_sweep(
        &rect(10.0, 20.0, -5.0, 5.0),
        &straight(H),
        SweepGuide::Twist(-PI / 2.0),
    )
    .unwrap();
    let c = centre(&slab(&back, [-50.0, -50.0, H - 1.0], [50.0, 50.0, H]));
    assert!((c[1] + want_y).abs() < 0.02, "{c:?}");
}

#[test]
fn a_twist_along_a_bent_path_keeps_pappus_and_turns_the_end_square() {
    // a quarter circle of radius 40 in the plane z = 0, from (40, 0, 0) to (0, 40, 0); the
    // profile is a 10 x 10 square square to it at the start (in the plane y = 0)
    let r = 40.0;
    let k = r / 2f64.sqrt();
    let path = wire_of(&[&arc_edge([r, 0.0, 0.0], [k, k, 0.0], [0.0, r, 0.0]).unwrap()]).unwrap();
    let square = polygon_face(&[
        [r - 5.0, 0.0, -5.0],
        [r + 5.0, 0.0, -5.0],
        [r + 5.0, 0.0, 5.0],
        [r - 5.0, 0.0, 5.0],
    ])
    .unwrap();
    let want = 100.0 * r * PI / 2.0;
    for (twist, reach) in [(0.0, 5.0), (PI / 4.0, 5.0 * 2f64.sqrt())] {
        let s = guided_sweep(&square, &path, SweepGuide::Twist(twist)).expect("bent twist");
        let v = volume(&s);
        assert!((v - want).abs() < 2e-3 * want, "{twist}: {v} {want}");
        // the last half millimetre before the end face (x = 0): its height is the square's,
        // turned by the twist (the path stays flat, so nothing else turns it)
        let (lo, hi) = extent(&slab(&s, [0.0, 0.0, -50.0], [0.5, 60.0, 50.0]));
        assert!(
            (hi[2] - reach).abs() < 0.03 && (lo[2] + reach).abs() < 0.03,
            "{twist}: {lo:?} {hi:?}"
        );
    }
}

/// Two quarter circles of radius 40 in planes square to each other, joined smoothly: up the XZ
/// plane from the origin to (40, 0, 40), then round in the plane z = 40 to (80, 40, 40). A 4 x 4
/// square starts 6 out along +y, square to the first plane. Carried without turning about the
/// path, +y stays the normal of the first plane; in the second plane it points at the centre
/// (40, 40, 40) and turns with the path, so at the end it points along -x. The volume is the area
/// times the length of the path, less the share of the second arc the offset towards its centre
/// takes away: 16 (pi R / 2) (1 + (1 - 6 / R)).
#[test]
fn a_path_that_leaves_its_plane_does_not_turn_the_profile_by_itself() {
    let r = 40.0;
    let k = 1.0 - 1.0 / 2f64.sqrt();
    let a = arc_edge([0.0, 0.0, 0.0], [r * k, 0.0, r / 2f64.sqrt()], [r, 0.0, r]).unwrap();
    let b = arc_edge(
        [r, 0.0, r],
        [r + r / 2f64.sqrt(), r * k, r],
        [2.0 * r, r, r],
    )
    .unwrap();
    let path = wire_of(&[&a, &b]).unwrap();
    let square = rect(-2.0, 2.0, 4.0, 8.0);
    let s = guided_sweep(&square, &path, SweepGuide::Twist(0.0)).expect("two planes");
    let want = 16.0 * (PI * r / 2.0) * (2.0 - 6.0 / r);
    let v = volume(&s);
    assert!((v - want).abs() < 2e-3 * want, "{v} {want}");
    // the last 0.3 of the way: the square sits 6 before the end point along x
    let end = slab(&s, [0.0, r - 0.3, -100.0], [200.0, r + 1.0, 100.0]);
    let c = centre(&end);
    assert!(
        (c[0] - (2.0 * r - 6.0)).abs() < 0.1 && (c[2] - r).abs() < 0.1,
        "{c:?}"
    );
    // a quarter turn on top: about the last direction (+y) -x goes to +z
    let s = guided_sweep(&square, &path, SweepGuide::Twist(PI / 2.0)).expect("twisted");
    let c = centre(&slab(&s, [0.0, r - 0.3, -100.0], [200.0, r + 1.0, 100.0]));
    assert!(
        (c[0] - 2.0 * r).abs() < 0.15 && (c[2] - (r + 6.0)).abs() < 0.15,
        "{c:?}"
    );
}

#[test]
fn a_guide_curve_turns_the_profile_to_keep_pointing_at_it() {
    // the guide runs from (30, 0, 0) to (0, 30, 60); halfway it is at (15, 15), 45 degrees round
    let guide = wire_of(&[&line_edge([30.0, 0.0, 0.0], [0.0, 30.0, H]).unwrap()]).unwrap();
    let square = rect(-10.0, 10.0, -10.0, 10.0);
    let s = guided_sweep(&square, &straight(H), SweepGuide::Orient(&guide)).expect("guided");
    let v = volume(&s);
    assert!((v - 24_000.0).abs() < 1e-3 * 24_000.0, "{v}");
    let (_, hi) = extent(&slab(&s, [-50.0, -50.0, 29.5], [50.0, 50.0, 30.5]));
    assert!((hi[0] - 10.0 * 2f64.sqrt()).abs() < 0.03, "{hi:?}");
    // at the top the guide is at (0, 30): turned 90 degrees, the square is back to 10 out
    let (_, top) = extent(&slab(&s, [-50.0, -50.0, H - 0.2], [50.0, 50.0, H]));
    assert!((top[0] - 10.0).abs() < 0.05, "{top:?}");
}

#[test]
fn a_guide_that_sizes_the_profile_makes_a_frustum() {
    // the guide leaves the corner (10, 10, 0) and ends at (20, 20, 60): the square grows from
    // 20 to 40 across, a square frustum h/3 (A1 + A2 + sqrt(A1 A2))
    let guide = wire_of(&[&line_edge([10.0, 10.0, 0.0], [20.0, 20.0, H]).unwrap()]).unwrap();
    let s = guided_sweep(
        &rect(-10.0, 10.0, -10.0, 10.0),
        &straight(H),
        SweepGuide::Scale(&guide),
    )
    .expect("scaled");
    let (a1, a2) = (400.0, 1600.0);
    let want = H / 3.0 * (a1 + a2 + f64::sqrt(a1 * a2));
    let v = volume(&s);
    assert!((v - want).abs() < 1e-2 * want, "{v} {want}");
    let (lo, hi) = extent(&s);
    assert!(
        (hi[0] - 20.0).abs() < 0.05 && (lo[1] + 20.0).abs() < 0.05,
        "{lo:?} {hi:?}"
    );
    // a hole is sized with it: every level keeps 400 - 36 of every 400
    let outer = [
        [-10.0, -10.0, 0.0],
        [10.0, -10.0, 0.0],
        [10.0, 10.0, 0.0],
        [-10.0, 10.0, 0.0],
    ];
    let hole = [
        [-3.0, -3.0, 0.0],
        [3.0, -3.0, 0.0],
        [3.0, 3.0, 0.0],
        [-3.0, 3.0, 0.0],
    ];
    let face = sf_kernel::polygon_face_with_holes(&outer, &[&hole]).unwrap();
    let holed = guided_sweep(&face, &straight(H), SweepGuide::Scale(&guide)).expect("with a hole");
    let want = want * 364.0 / 400.0;
    let v = volume(&holed);
    assert!((v - want).abs() < 1e-2 * want, "{v} {want}");
}

#[test]
fn a_hole_is_carried_along_the_twist() {
    let outer = [
        [-10.0, -10.0, 0.0],
        [10.0, -10.0, 0.0],
        [10.0, 10.0, 0.0],
        [-10.0, 10.0, 0.0],
    ];
    let hole = [
        [-3.0, -3.0, 0.0],
        [3.0, -3.0, 0.0],
        [3.0, 3.0, 0.0],
        [-3.0, 3.0, 0.0],
    ];
    let face = sf_kernel::polygon_face_with_holes(&outer, &[&hole]).unwrap();
    let s = guided_sweep(&face, &straight(H), SweepGuide::Twist(PI / 3.0)).expect("with a hole");
    let want = (400.0 - 36.0) * H;
    let v = volume(&s);
    assert!((v - want).abs() < 1e-3 * want, "{v} {want}");
}

#[test]
fn what_cannot_be_swept_this_way_is_refused_with_the_reason() {
    let square = rect(-10.0, 10.0, -10.0, 10.0);
    // a path with a sharp corner cannot be twisted
    let a = line_edge([0.0, 0.0, 0.0], [0.0, 0.0, 30.0]).unwrap();
    let b = line_edge([0.0, 0.0, 30.0], [30.0, 0.0, 30.0]).unwrap();
    let corner = wire_of(&[&a, &b]).unwrap();
    let e = guided_sweep(&square, &corner, SweepGuide::Twist(1.0)).unwrap_err();
    assert!(e.to_string().contains("sharp corner"), "{e}");
    // a guide on the path says nothing about turning
    let on = straight(H);
    let e = guided_sweep(&square, &straight(H), SweepGuide::Orient(&on)).unwrap_err();
    assert!(e.to_string().contains("touches the path"), "{e}");
    // a sizing guide must start on the rim
    let off = wire_of(&[&line_edge([15.0, 0.0, 0.0], [20.0, 0.0, H]).unwrap()]).unwrap();
    let e = guided_sweep(&square, &straight(H), SweepGuide::Scale(&off)).unwrap_err();
    assert!(e.to_string().contains("rim"), "{e}");
}
