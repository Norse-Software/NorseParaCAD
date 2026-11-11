#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Chamfers with unequal sides, a fillet whose radius changes along the edge, a draft about a
//! neutral plane, and the outward direction of a face. Every volume is worked out here from
//! the formulas of the shapes, not taken from the kernel.

use std::f64::consts::PI;

use sf_kernel::{
    BoolOp, ChamferSides, Shape, boolean, box_shape, chamfer_sides, draft, face_outward_normal,
    fillet_variable, rotate,
};

const A: f64 = 40.0; // x
const B: f64 = 30.0; // y
const H: f64 = 20.0; // z

fn block() -> Shape {
    sf_kernel::init();
    box_shape(A, B, H, [0.0; 3], false).unwrap()
}

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
}

/// The edge that runs along x at the front (y = 0) and the top (z = H).
fn top_front(s: &Shape) -> usize {
    s.edges()
        .unwrap()
        .iter()
        .position(|e| {
            let b = e.bounding_box().unwrap().unwrap();
            b.max[0] - b.min[0] > 1.0 && b.max[1] < 1e-6 && b.min[2] > H - 1e-6
        })
        .unwrap()
}

/// The vertical edge at the origin.
fn upright_at_origin(s: &Shape) -> usize {
    s.edges()
        .unwrap()
        .iter()
        .position(|e| {
            let b = e.bounding_box().unwrap().unwrap();
            b.max[2] - b.min[2] > 1.0 && b.max[0] < 1e-6 && b.max[1] < 1e-6
        })
        .unwrap()
}

/// Area of the face at the top: the flat face whose highest point is the body's highest.
fn top_area(s: &Shape) -> f64 {
    s.faces()
        .unwrap()
        .iter()
        .filter(|f| {
            let b = f.bounding_box().unwrap().unwrap();
            (b.max[2] - b.min[2]).abs() < 1e-6 && b.min[2] > H - 1e-6
        })
        .map(|f| f.area().unwrap())
        .sum()
}

fn two(first: f64, second: f64) -> ChamferSides {
    ChamferSides::TwoDistances { first, second }
}

#[test]
fn two_distances_cut_a_triangle_prism_and_the_first_is_on_the_upper_face() {
    let b = block();
    let e = top_front(&b);
    let c = chamfer_sides(&b, &[e], two(5.0, 3.0), false).unwrap();
    // triangle with legs 5 and 3 along the whole edge
    assert!(close(volume(&c), A * B * H - 0.5 * 5.0 * 3.0 * A, 1e-9));
    // the first distance runs back along the top, so the top lost 5 of its 30 width
    assert!(close(top_area(&c), A * (B - 5.0), 1e-9), "{}", top_area(&c));
}

#[test]
fn flip_puts_the_first_distance_on_the_other_face() {
    let b = block();
    let e = top_front(&b);
    let c = chamfer_sides(&b, &[e], two(5.0, 3.0), true).unwrap();
    assert!(close(volume(&c), A * B * H - 7.5 * A, 1e-9));
    assert!(close(top_area(&c), A * (B - 3.0), 1e-9), "{}", top_area(&c));
}

#[test]
fn distance_and_angle_cut_the_other_leg_by_the_tangent() {
    let b = block();
    let e = top_front(&b);
    // 6 along the top, the cut leaning 30 degrees to the top: the other leg is 6 tan 30
    let c = chamfer_sides(
        &b,
        &[e],
        ChamferSides::DistanceAngle {
            distance: 6.0,
            angle_deg: 30.0,
        },
        false,
    )
    .unwrap();
    let leg = 6.0 * (30.0_f64).to_radians().tan();
    assert!(close(volume(&c), A * B * H - 0.5 * 6.0 * leg * A, 1e-6));
    assert!(close(top_area(&c), A * (B - 6.0), 1e-9));
}

#[test]
fn on_a_vertical_edge_the_face_with_the_lower_index_is_the_reference() {
    let b = block();
    let e = upright_at_origin(&b);
    // the two faces at that edge: x = 0 and y = 0; the lower index is the reference
    let faces = b.faces().unwrap();
    let on = |f: &Shape, axis: usize| {
        let bb = f.bounding_box().unwrap().unwrap();
        bb.max[axis] < 1e-6
    };
    let left = faces.iter().position(|f| on(f, 0)).unwrap();
    let front = faces.iter().position(|f| on(f, 1)).unwrap();
    let reference_is_left = left < front;
    let c = chamfer_sides(&b, &[e], two(4.0, 2.0), false).unwrap();
    assert!(close(volume(&c), A * B * H - 0.5 * 4.0 * 2.0 * H, 1e-9));
    // the face x = 0 spans y (30 wide): it loses the distance measured on it
    let left_area = c
        .faces()
        .unwrap()
        .iter()
        .filter(|f| on(f, 0))
        .map(|f| f.area().unwrap())
        .sum::<f64>();
    let lost = if reference_is_left { 4.0 } else { 2.0 };
    assert!(
        close(left_area, (B - lost) * H, 1e-9),
        "{left_area} (left {left}, front {front})"
    );
    // flip swaps which one it is
    let d = chamfer_sides(&b, &[e], two(4.0, 2.0), true).unwrap();
    let left_area = d
        .faces()
        .unwrap()
        .iter()
        .filter(|f| on(f, 0))
        .map(|f| f.area().unwrap())
        .sum::<f64>();
    let lost = if reference_is_left { 2.0 } else { 4.0 };
    assert!(close(left_area, (B - lost) * H, 1e-9));
}

#[test]
fn chamfers_with_bad_input_say_what_is_wrong() {
    let b = block();
    let e = top_front(&b);
    let msg = |r: Result<Shape, sf_kernel::KernelError>| r.unwrap_err().0;
    assert!(msg(chamfer_sides(&b, &[e], two(0.0, 3.0), false)).contains("positive"));
    assert!(msg(chamfer_sides(&b, &[e], two(3.0, -1.0), false)).contains("positive"));
    assert!(msg(chamfer_sides(&b, &[], two(3.0, 1.0), false)).contains("no edges"));
    let angle = |a| ChamferSides::DistanceAngle {
        distance: 2.0,
        angle_deg: a,
    };
    assert!(msg(chamfer_sides(&b, &[e], angle(90.0), false)).contains("between 0 and 90"));
    assert!(msg(chamfer_sides(&b, &[e], angle(0.0), false)).contains("between 0 and 90"));
    // too big for the body
    assert!(
        msg(chamfer_sides(&b, &[e], two(50.0, 3.0), false))
            .to_lowercase()
            .contains("chamfer")
    );
}

#[test]
fn a_variable_fillet_takes_what_the_changing_radius_takes() {
    let b = block();
    let e = top_front(&b);
    let (r1, r2) = (3.0, 5.0);
    let f = fillet_variable(&b, &[e], r1, r2).unwrap();
    // (1 - pi/4) r(s)^2 integrated along the edge, r linear from r1 to r2: the integral of
    // r^2 is L (r1^2 + r1 r2 + r2^2) / 3
    let expected = (1.0 - PI / 4.0) * A * (r1 * r1 + r1 * r2 + r2 * r2) / 3.0;
    let removed = A * B * H - volume(&f);
    assert!(close(removed, expected, 0.02), "{removed} vs {expected}");
}

/// What the variable fillet takes off between x = from and x = to, by the section formula
/// (1 - pi/4) r^2 summed along the edge, with r going linearly from `r1` at x = 0 to `r2`
/// at x = A.
fn expected_between(r1: f64, r2: f64, from: f64, to: f64) -> f64 {
    let steps = 2000;
    let ds = (to - from) / f64::from(steps);
    let mut sum = 0.0;
    for i in 0..steps {
        let x = from + (f64::from(i) + 0.5) * ds;
        let r = r1 + (r2 - r1) * x / A;
        sum += r * r * ds;
    }
    (1.0 - PI / 4.0) * sum
}

fn taken_in(b: &Shape, f: &Shape, from: f64, to: f64) -> f64 {
    let slab = box_shape(to - from, B, H, [from, 0.0, 0.0], false).unwrap();
    volume(&boolean(b, &slab, BoolOp::Intersect).unwrap())
        - volume(&boolean(f, &slab, BoolOp::Intersect).unwrap())
}

#[test]
fn the_variable_radius_starts_at_the_end_that_comes_first_in_x_y_z() {
    let b = block();
    let e = top_front(&b);
    let f = fillet_variable(&b, &[e], 2.0, 6.0).unwrap();
    // the small end is at x = 0: the kernel's radius does not follow a straight line exactly
    // (it is a smooth law through the two end radii), so the slabs are held to 15 %
    let near = taken_in(&b, &f, 0.0, 10.0);
    let far = taken_in(&b, &f, 30.0, 40.0);
    assert!(
        close(near, expected_between(2.0, 6.0, 0.0, 10.0), 0.15),
        "{near}"
    );
    assert!(
        close(far, expected_between(2.0, 6.0, 30.0, 40.0), 0.15),
        "{far}"
    );
    assert!(far > 4.0 * near, "{far} vs {near}");
    // the same radii the other way round give the mirror image
    let g = fillet_variable(&b, &[e], 6.0, 2.0).unwrap();
    assert!(close(taken_in(&b, &g, 0.0, 10.0), far, 0.03));
    assert!(close(taken_in(&b, &g, 30.0, 40.0), near, 0.03));
}

#[test]
fn the_thin_end_stays_at_the_smaller_coordinates_whichever_way_the_edge_runs() {
    // turned half a round about z, the same edge runs towards smaller x: the part now spans
    // x from -40 to 0, and the first radius must still be at the end with the smaller x
    let b = rotate(&block(), [0.0; 3], [0.0, 0.0, 1.0], 180.0).unwrap();
    let e = b
        .edges()
        .unwrap()
        .iter()
        .position(|e| {
            let bb = e.bounding_box().unwrap().unwrap();
            bb.max[0] - bb.min[0] > 1.0 && bb.max[1] > -1e-6 && bb.min[2] > H - 1e-6
        })
        .unwrap();
    let f = fillet_variable(&b, &[e], 2.0, 6.0).unwrap();
    let taken = |from: f64, to: f64| {
        let slab = box_shape(to - from, B, H, [from, -B, 0.0], false).unwrap();
        volume(&boolean(&b, &slab, BoolOp::Intersect).unwrap())
            - volume(&boolean(&f, &slab, BoolOp::Intersect).unwrap())
    };
    let thin = taken(-40.0, -30.0);
    let thick = taken(-10.0, 0.0);
    // the same slabs as before, mirrored: the thin end is the one at x = -40
    assert!(
        close(thin, expected_between(2.0, 6.0, 0.0, 10.0), 0.15),
        "{thin}"
    );
    assert!(
        close(thick, expected_between(2.0, 6.0, 30.0, 40.0), 0.15),
        "{thick}"
    );
}

#[test]
fn a_variable_fillet_with_bad_radii_is_refused() {
    let b = block();
    let e = top_front(&b);
    assert!(
        fillet_variable(&b, &[e], 0.0, 3.0)
            .unwrap_err()
            .0
            .contains("positive")
    );
    assert!(
        fillet_variable(&b, &[], 1.0, 3.0)
            .unwrap_err()
            .0
            .contains("no edges")
    );
    assert!(
        fillet_variable(&b, &[e], 1.0, 80.0)
            .unwrap_err()
            .0
            .to_lowercase()
            .contains("fillet")
    );
}

fn sides() -> Vec<usize> {
    let b = block();
    b.faces()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            let bb = f.bounding_box().unwrap().unwrap();
            bb.max[2] - bb.min[2] > 1.0
        })
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn drafting_the_four_sides_about_the_bottom_narrows_the_top() {
    let b = block();
    let t = 5.0_f64.to_radians().tan();
    let d = draft(
        &b,
        &sides(),
        [0.0, 0.0, 1.0],
        5.0,
        [0.0; 3],
        [0.0, 0.0, 1.0],
    )
    .unwrap();
    // the section at height z is (A - 2 z t)(B - 2 z t): integrate 0..H
    let expected = A * B * H - (A + B) * t * H * H + 4.0 / 3.0 * t * t * H * H * H;
    assert!(
        close(volume(&d), expected, 1e-6),
        "{} vs {expected}",
        volume(&d)
    );
    // the bottom is untouched, the top lost 2 H t on each side
    let top = (A - 2.0 * H * t) * (B - 2.0 * H * t);
    assert!(close(top_area(&d), top, 1e-6), "{}", top_area(&d));
}

#[test]
fn the_neutral_plane_stays_and_a_negative_angle_widens() {
    let b = block();
    let t = 5.0_f64.to_radians().tan();
    // neutral plane at the top, pull still up: below it the body is wider
    let d = draft(
        &b,
        &sides(),
        [0.0, 0.0, 1.0],
        5.0,
        [0.0, 0.0, H],
        [0.0, 0.0, 1.0],
    )
    .unwrap();
    let expected = A * B * H + (A + B) * t * H * H + 4.0 / 3.0 * t * t * H * H * H;
    assert!(
        close(volume(&d), expected, 1e-6),
        "{} vs {expected}",
        volume(&d)
    );
    assert!(close(top_area(&d), A * B, 1e-6));
    // a negative angle about the bottom widens going up
    let w = draft(
        &b,
        &sides(),
        [0.0, 0.0, 1.0],
        -5.0,
        [0.0; 3],
        [0.0, 0.0, 1.0],
    )
    .unwrap();
    let expected = A * B * H + (A + B) * t * H * H + 4.0 / 3.0 * t * t * H * H * H;
    assert!(
        close(volume(&w), expected, 1e-6),
        "{} vs {expected}",
        volume(&w)
    );
}

#[test]
fn a_face_across_the_pull_cannot_be_drafted_and_bad_angles_are_refused() {
    let b = block();
    let top = b
        .faces()
        .unwrap()
        .iter()
        .position(|f| {
            let bb = f.bounding_box().unwrap().unwrap();
            bb.min[2] > H - 1e-6
        })
        .unwrap();
    let up = [0.0, 0.0, 1.0];
    let e = draft(&b, &[top], up, 5.0, [0.0; 3], up).unwrap_err().0;
    assert!(e.contains("perpendicular to the pull direction"), "{e}");
    let s = sides();
    assert!(
        draft(&b, &s, up, 0.0, [0.0; 3], up)
            .unwrap_err()
            .0
            .contains("between 0 and 89")
    );
    assert!(
        draft(&b, &s, up, 90.0, [0.0; 3], up)
            .unwrap_err()
            .0
            .contains("between 0 and 89")
    );
    assert!(
        draft(&b, &[], up, 5.0, [0.0; 3], up)
            .unwrap_err()
            .0
            .contains("no faces")
    );
    assert!(
        draft(&b, &s, [0.0; 3], 5.0, [0.0; 3], up)
            .unwrap_err()
            .0
            .contains("pull direction")
    );
    // a face the body does not have
    assert!(draft(&b, &[99], up, 5.0, [0.0; 3], up).is_err());
}

#[test]
fn a_face_points_out_of_the_material() {
    let b = block();
    let middle = [A / 2.0, B / 2.0, H / 2.0];
    for f in b.faces().unwrap() {
        let n = face_outward_normal(&f).unwrap();
        let c = f.centre().unwrap();
        let toward: f64 = (0..3).map(|i| n[i] * (c[i] - middle[i])).sum();
        assert!(toward > 1.0, "{n:?} at {c:?}");
        let len = n.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!(close(len, 1.0, 1e-9));
    }
}
