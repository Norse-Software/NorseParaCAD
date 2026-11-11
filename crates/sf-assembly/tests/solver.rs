#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The solver on assemblies whose answer can be worked out by hand.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI};

use sf_assembly::{Frame, Placement, ResolvedConstraint, rotation_matrix, solve};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

fn frame(kind: &str, origin: [f64; 3], direction: [f64; 3], radius: f64) -> Frame {
    Frame {
        kind: kind.to_owned(),
        origin,
        direction,
        radius,
        ..Frame::default()
    }
}

fn c(id: i64, kind: &str, a: Frame, b: Frame, offset: f64, flip: bool) -> ResolvedConstraint {
    ResolvedConstraint {
        id,
        kind: kind.to_owned(),
        occ_a: 1,
        occ_b: 2,
        frame_a: a,
        frame_b: b,
        offset,
        flip,
    }
}

fn world(p: &Placement, v: [f64; 3]) -> [f64; 3] {
    p.apply_point(v)
}

fn setup(b: Placement) -> HashMap<i64, Placement> {
    HashMap::from([(1, Placement::default()), (2, b)])
}

const Z: [f64; 3] = [0.0, 0.0, 1.0];
const O: [f64; 3] = [0.0; 3];

#[test]
fn two_faces_mated_with_an_offset_end_that_far_apart_facing_each_other() {
    // A's face is the top of a plate at z = 10 looking up; B's is its own bottom looking down
    let a = frame("plane", [0.0, 0.0, 10.0], Z, 0.0);
    let b = frame("plane", O, [0.0, 0.0, -1.0], 0.0);
    let mut p = setup(Placement::new([30.0, -20.0, 80.0], [0.4, -0.3, 0.9]));
    let r = solve(&mut p, &[c(1, "mate", a, b, 5.0, false)], &[2], 60);
    assert!(r.ok, "{r:?}");
    let (b2, up) = (&p[&2], p[&2].apply_direction([0.0, 0.0, -1.0]));
    // B's face looks the other way from A's, and sits 5 above it
    assert!(near(up[2], -1.0), "{up:?}");
    assert!(near(world(b2, O)[2], 15.0), "{:?}", world(b2, O));
    // the slide in the plane and the spin about the normal are left alone: 3 DOF
    assert_eq!(r.dof, 3);
    assert!(r.message.ends_with("3 DOF"), "{}", r.message);
    // the grounded component did not move
    assert_eq!(p[&1], Placement::default());
}

#[test]
fn flush_turns_the_faces_the_same_way_and_puts_them_in_one_plane() {
    let a = frame("plane", [0.0, 0.0, 10.0], Z, 0.0);
    let b = frame("plane", [0.0, 0.0, 4.0], Z, 0.0);
    let mut p = setup(Placement::new([5.0, 5.0, 50.0], [PI * 0.9, 0.0, 0.0]));
    let r = solve(&mut p, &[c(1, "flush", a, b, 0.0, false)], &[2], 60);
    assert!(r.ok, "{r:?}");
    let (b2, n) = (&p[&2], p[&2].apply_direction(Z));
    assert!(near(n[2], 1.0), "{n:?}");
    assert!(near(world(b2, [0.0, 0.0, 4.0])[2], 10.0));
}

#[test]
fn an_angle_between_two_directions_is_held() {
    let a = frame("plane", O, Z, 0.0);
    let b = frame("plane", O, Z, 0.0);
    let mut p = setup(Placement::new([0.0; 3], [0.2, 0.1, 0.0]));
    let r = solve(&mut p, &[c(1, "angle", a, b, 30.0, false)], &[2], 60);
    assert!(r.ok, "{r:?}");
    let n = p[&2].apply_direction(Z);
    assert!(near(n[2], 30.0_f64.to_radians().cos()), "{n:?}");
}

#[test]
fn a_bolt_in_a_hole_is_inserted_the_right_way_round_and_held_apart_by_the_offset() {
    // a hole along z through A, a bolt along its own z with its head circle at the origin
    let hole = frame("axis", [10.0, 0.0, 0.0], Z, 4.0);
    let head = frame("circle", O, [0.0, 0.0, -1.0], 4.0);
    let mut p = setup(Placement::new([15.0, 3.0, 40.0], [0.3, 0.2, 0.5]));
    let r = solve(&mut p, &[c(1, "insert", hole, head, 6.0, false)], &[2], 60);
    assert!(r.ok, "{r:?}");
    let b = &p[&2];
    // the head circle lies on the hole's axis, 6 along it, its direction opposite the hole's
    let at = world(b, O);
    assert!(near(at[0], 10.0) && near(at[1], 0.0), "{at:?}");
    assert!(near(at[2], 6.0), "{at:?}");
    let d = b.apply_direction([0.0, 0.0, -1.0]);
    assert!(near(d[2], -1.0), "{d:?}");
    // free to spin about its axis: one DOF
    assert_eq!(r.dof, 1);
}

#[test]
fn a_cylinder_rests_against_a_face_touching_it() {
    // a face looking up at z = 0; a cylinder of radius 5 along x that must touch it
    let floor = frame("plane", O, Z, 0.0);
    let roller = frame("axis", O, [1.0, 0.0, 0.0], 5.0);
    let mut p = setup(Placement::new([0.0, 0.0, 30.0], [0.2, 0.3, 0.1]));
    let r = solve(
        &mut p,
        &[c(1, "tangent", floor, roller, 0.0, false)],
        &[2],
        60,
    );
    assert!(r.ok, "{r:?}");
    let b = &p[&2];
    // the axis is parallel to the floor and one radius above it
    let d = b.apply_direction([1.0, 0.0, 0.0]);
    assert!(near(d[2], 0.0), "{d:?}");
    assert!(near(world(b, O)[2], 5.0), "{:?}", world(b, O));
    // pushed through the other side with `flip`, it ends one radius below
    let mut q = setup(Placement::new([0.0, 0.0, -30.0], [0.2, 0.3, 0.1]));
    let floor = frame("plane", O, Z, 0.0);
    let roller = frame("axis", O, [1.0, 0.0, 0.0], 5.0);
    let r = solve(
        &mut q,
        &[c(1, "tangent", floor, roller, 0.0, true)],
        &[2],
        60,
    );
    assert!(r.ok, "{r:?}");
    assert!(near(world(&q[&2], O)[2], -5.0), "{:?}", world(&q[&2], O));
}

#[test]
fn two_points_are_made_to_meet() {
    let a = frame("point", [1.0, 2.0, 3.0], Z, 0.0);
    let b = frame("point", [0.0, 1.0, 0.0], Z, 0.0);
    let mut p = setup(Placement::new([20.0, 20.0, 20.0], [0.0; 3]));
    let r = solve(&mut p, &[c(1, "mate", a, b, 0.0, false)], &[2], 60);
    assert!(r.ok, "{r:?}");
    let at = world(&p[&2], [0.0, 1.0, 0.0]);
    assert!(
        near(at[0], 1.0) && near(at[1], 2.0) && near(at[2], 3.0),
        "{at:?}"
    );
    // a point is not tied to a direction: three DOF of turning remain
    assert_eq!(r.dof, 3);
}

#[test]
fn three_perpendicular_face_mates_hold_a_part_where_it_belongs() {
    // B is a box whose corner is to sit at (10, 20, 30) with its faces on the three planes
    let faces = [
        (
            frame("plane", [10.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0.0),
            frame("plane", O, [-1.0, 0.0, 0.0], 0.0),
        ),
        (
            frame("plane", [0.0, 20.0, 0.0], [0.0, 1.0, 0.0], 0.0),
            frame("plane", O, [0.0, -1.0, 0.0], 0.0),
        ),
        (
            frame("plane", [0.0, 0.0, 30.0], Z, 0.0),
            frame("plane", O, [0.0, 0.0, -1.0], 0.0),
        ),
    ];
    let cs: Vec<_> = faces
        .into_iter()
        .enumerate()
        .map(|(i, (a, b))| c(i as i64 + 1, "mate", a, b, 0.0, false))
        .collect();
    let mut p = setup(Placement::new([-40.0, 60.0, 15.0], [0.1, 0.2, 0.3]));
    let r = solve(&mut p, &cs, &[2], 60);
    assert!(r.ok && r.dof == 0, "{r:?}");
    assert_eq!(r.message, "Fully constrained");
    let b = &p[&2];
    let at = world(b, O);
    assert!(
        near(at[0], 10.0) && near(at[1], 20.0) && near(at[2], 30.0),
        "{at:?}"
    );
    let m = rotation_matrix(b.rotation);
    for (i, row) in m.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            assert!(near(*v, if i == j { 1.0 } else { 0.0 }), "{m:?}");
        }
    }
}

#[test]
fn constraints_that_cannot_both_hold_are_named() {
    let a = frame("plane", O, Z, 0.0);
    let b = frame("plane", O, [0.0, 0.0, -1.0], 0.0);
    let mut p = setup(Placement::new([0.0, 0.0, 3.0], [0.0; 3]));
    let cs = [
        c(7, "mate", a.clone(), b.clone(), 5.0, false),
        c(8, "mate", a, b, 10.0, false),
    ];
    let r = solve(&mut p, &cs, &[2], 60);
    assert!(!r.ok);
    assert_eq!(r.unsatisfied, vec![7, 8]);
    assert_eq!(r.message, "2 constraint(s) cannot be satisfied");
}

#[test]
fn nothing_to_move_or_nothing_to_say_is_not_a_failure() {
    let a = frame("plane", O, Z, 0.0);
    let b = frame("plane", O, Z, 0.0);
    // everything grounded
    let mut p = setup(Placement::new([5.0, 0.0, 0.0], [0.0; 3]));
    let r = solve(
        &mut p,
        &[c(1, "mate", a.clone(), b.clone(), 0.0, false)],
        &[],
        60,
    );
    assert!(r.ok);
    assert_eq!(r.message, "All components grounded");
    assert_eq!(p[&2].position, [5.0, 0.0, 0.0]);
    // a free component and no constraints: six ways to move
    let mut p = setup(Placement::new([5.0, 0.0, 0.0], [0.0; 3]));
    let r = solve(&mut p, &[], &[2], 60);
    assert_eq!((r.ok, r.dof), (true, 6));
    // a constraint on a component that is not there is left out
    let mut p = HashMap::from([(1, Placement::default())]);
    let mut gone = c(1, "mate", a, b, 0.0, false);
    gone.occ_b = 9;
    let r = solve(&mut p, &[gone], &[1], 60);
    assert!(r.ok);
    assert_eq!(r.dof, 6);
    let _ = FRAC_PI_2;
}

#[test]
fn a_free_part_far_from_where_it_must_go_does_not_tilt_to_close_the_gap() {
    // 1000 mm away: the anchor is priced per span, so it slides rather than tips
    let a = frame("plane", [0.0, 0.0, 0.0], Z, 0.0);
    let b = frame("plane", O, [0.0, 0.0, -1.0], 0.0);
    let mut p = setup(Placement::new([300.0, -200.0, 1000.0], [0.0; 3]));
    let r = solve(&mut p, &[c(1, "mate", a, b, 0.0, false)], &[2], 60);
    assert!(r.ok, "{r:?}");
    let up = p[&2].apply_direction([0.0, 0.0, -1.0]);
    assert!(near(up[2], -1.0), "{up:?}");
    // it came down, and kept its place in the plane
    assert!(near(p[&2].position[2], 0.0));
    assert!(
        near(p[&2].position[0], 300.0) && near(p[&2].position[1], -200.0),
        "{:?}",
        p[&2].position
    );
}

#[test]
fn what_is_written_back_is_the_shortest_turn() {
    // a corner on a face moves, and the turn it began with (more than a half) is not
    // asked to change: it comes back as the equivalent turn the other way
    let a = frame("plane", O, Z, 0.0);
    let b = frame("point", O, Z, 0.0);
    let mut p = setup(Placement::new([3.0, 4.0, 5.0], [0.0, 0.0, 7.0]));
    let r = solve(&mut p, &[c(1, "mate", a, b, 0.0, false)], &[2], 60);
    assert!(r.ok, "{r:?}");
    let turn = p[&2].rotation.iter().map(|x| x * x).sum::<f64>().sqrt();
    assert!(turn <= PI + 1e-9, "{turn}");
    assert!(
        near(p[&2].rotation[2], 7.0 - 2.0 * PI),
        "{:?}",
        p[&2].rotation
    );
}
