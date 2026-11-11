#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Shapes drawn on points that are already there are tied to them (tester feedback, 3 Nov
//! 2026): a centre rectangle drawn on the origin has only its width and height left free, and is
//! fully constrained once both are dimensioned. The numbers of degrees of freedom are counted
//! here by hand from the unknowns and the equations, not read from the solver.

use sf_sketch::{Plane, Sketch, SolveOptions};

fn sketch() -> Sketch {
    let mut s = Sketch::new(Plane::xy(), "Sketch");
    s.ensure_origin_point();
    s
}

fn solve(s: &mut Sketch) -> bool {
    s.solve(&SolveOptions::default())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The corners of a rectangle (its four lines in order) as point ids.
fn corners(s: &Sketch, lines: &[u64]) -> Vec<u64> {
    lines.iter().map(|l| s.entities[l].points[0]).collect()
}

#[test]
fn a_centre_rectangle_on_the_origin_has_two_degrees_of_freedom_and_none_after_width_and_height() {
    let mut s = sketch();
    let origin = s.origin_point().unwrap().id;
    let since = s.next_id();
    let (lines, centre) = s.add_rectangle_center([0.0, 0.0], [20.0, 10.0], false);
    // unwelded, as before: 4 corners (8) + a free centre (2) - 4 (level and upright sides) - 2
    // (centre at the middle of a diagonal) = 4
    let mut free = s.clone();
    assert!(solve(&mut free));
    assert_eq!(free.dof, 4);
    assert_ne!(centre, origin);
    // welded: the centre is the origin, which does not move: 8 - 4 - 2 = 2 (width and height)
    assert_eq!(s.weld_new_points(since), 1);
    assert!(!s.points.contains_key(&centre), "the new centre point went");
    let mid = s
        .constraints
        .values()
        .find(|c| c.kind == "midpoint")
        .unwrap();
    assert_eq!(
        mid.points,
        vec![origin],
        "the midpoint now holds the origin"
    );
    assert!(solve(&mut s));
    assert_eq!(s.dof, 2);
    // width 50 and height 30: nothing left, and the rectangle stays centred on the origin
    let c = corners(&s, &lines);
    s.add_constraint("distance", &[c[0], c[1]], &[], 50.0, "")
        .unwrap();
    s.add_constraint("distance", &[c[1], c[2]], &[], 30.0, "")
        .unwrap();
    assert!(solve(&mut s));
    assert_eq!(s.dof, 0);
    let p = |i: usize| (s.points[&c[i]].x, s.points[&c[i]].y);
    assert!(near(p(0).0, -25.0) && near(p(0).1, -15.0), "{:?}", p(0));
    assert!(near(p(2).0, 25.0) && near(p(2).1, 15.0), "{:?}", p(2));
}

#[test]
fn a_two_point_rectangle_from_the_origin_keeps_its_corner_there_when_its_width_is_given() {
    let mut s = sketch();
    let origin = s.origin_point().unwrap().id;
    let since = s.next_id();
    let lines = s.add_rectangle([0.0, 0.0], [20.0, 10.0], false);
    assert_eq!(s.weld_new_points(since), 1);
    let c = corners(&s, &lines);
    assert_eq!(c[0], origin, "the first corner is the origin");
    assert!(solve(&mut s));
    // 3 free corners (6) - 4 equations, one of which (the bottom level) now only moves the
    // second corner, the left upright only the fourth: 6 - 4 = 2
    assert_eq!(s.dof, 2);
    s.add_constraint("distance", &[c[0], c[1]], &[], 50.0, "")
        .unwrap();
    assert!(solve(&mut s));
    assert!(near(s.points[&c[0]].x, 0.0) && near(s.points[&c[0]].y, 0.0));
    assert!(near(s.points[&c[1]].x, 50.0), "{}", s.points[&c[1]].x);
}

#[test]
fn a_circle_centred_on_the_origin_has_only_its_radius_free() {
    let mut s = sketch();
    let origin = s.origin_point().unwrap().id;
    let since = s.next_id();
    let c = s.add_circle([0.0, 0.0], 12.0, false);
    assert_eq!(s.weld_new_points(since), 1);
    assert_eq!(s.entities[&c].points, vec![origin]);
    assert!(solve(&mut s));
    assert_eq!(s.dof, 1);
}

#[test]
fn only_points_at_the_same_place_are_joined_and_never_two_new_ones() {
    let mut s = sketch();
    s.add_line([10.0, 0.0], [10.0, 5.0], false, false);
    let since = s.next_id();
    let points_before = s.points.len();
    // a rectangle with one corner on the end of the line, away from the origin
    let lines = s.add_rectangle([10.0, 5.0], [30.0, 25.0], false);
    assert_eq!(s.weld_new_points(since), 1);
    assert_eq!(s.points.len(), points_before + 3);
    let c = corners(&s, &lines);
    let distinct: std::collections::BTreeSet<u64> = c.iter().copied().collect();
    assert_eq!(distinct.len(), 4, "the corners stay four points");
    // nothing near: nothing joined
    let since = s.next_id();
    s.add_circle([100.0, 100.0], 3.0, false);
    assert_eq!(s.weld_new_points(since), 0);
}

// ------------------------------------------------------- dimensions that over-constrain

#[test]
fn a_third_dimension_on_a_dimensioned_centre_rectangle_over_constrains_and_a_first_one_does_not() {
    let mut s = sketch();
    let since = s.next_id();
    let (lines, _) = s.add_rectangle_center([0.0, 0.0], [20.0, 10.0], false);
    s.weld_new_points(since);
    let c = corners(&s, &lines);
    let o = SolveOptions::default();
    // the width takes one degree of freedom away: it drives
    let w = s
        .add_constraint("distance", &[c[0], c[1]], &[], 50.0, "")
        .unwrap();
    assert!(!s.over_constrains(w, &o));
    let h = s
        .add_constraint("distance", &[c[1], c[2]], &[], 30.0, "")
        .unwrap();
    assert!(!s.over_constrains(h, &o));
    assert!(solve(&mut s));
    assert_eq!(s.dof, 0);
    // the top side again, with the same number: it repeats the width (no freedom is left to take)
    let same = s
        .add_constraint("distance", &[c[2], c[3]], &[], 50.0, "")
        .unwrap();
    assert!(s.over_constrains(same, &o));
    s.constraints.shift_remove(&same);
    // with another number it fights the width
    let other = s
        .add_constraint("distance", &[c[2], c[3]], &[], 70.0, "")
        .unwrap();
    assert!(s.over_constrains(other, &o));
    // made a reference dimension it reports 50 and the sketch solves
    s.constraints.get_mut(&other).unwrap().driving = false;
    assert!(solve(&mut s));
    assert!(near(s.constraints[&other].value, 50.0));
    assert_eq!(s.dof, 0);
}
