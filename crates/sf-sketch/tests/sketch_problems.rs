#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the sketch problems list reads from the sketch (P1 error UX): constraints that repeat
//! the others (`Sketch::redundant`) and loose ends of the outline (`Sketch::open_ends`).
//! Oracles: sketches small enough to check by hand.

use sf_sketch::{Plane, Sketch, SolveOptions};

fn sketch() -> Sketch {
    Sketch::new(Plane::xy(), "Sketch")
}

fn solve(s: &mut Sketch) -> bool {
    s.solve(&SolveOptions::default())
}

#[test]
fn a_dimension_given_twice_is_redundant_and_both_copies_are_named() {
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    let h = s.add_constraint("horizontal", &[], &[l], 0.0, "").unwrap();
    let d1 = s
        .add_constraint("distance", &[a, b], &[], 12.0, "")
        .unwrap();
    let d2 = s
        .add_constraint("distance", &[a, b], &[], 12.0, "")
        .unwrap();
    assert!(solve(&mut s));
    let r = s.redundant(&SolveOptions::default());
    assert_eq!(
        r,
        vec![d1, d2],
        "either copy can go; the horizontal is needed"
    );
    assert!(!r.contains(&h));
}

#[test]
fn a_sketch_with_nothing_repeated_has_no_redundant_constraints() {
    let mut s = sketch();
    let a = s.add_line([0.0, 0.0], [2.8, 0.2], false, false);
    let b = s.add_line([2.8, 0.2], [0.5, 3.1], false, true);
    let corner = |s: &Sketch, line: u64, i: usize| s.entities[&line].points[i];
    let (p0, p1, p2) = (corner(&s, a, 0), corner(&s, a, 1), corner(&s, b, 1));
    s.add_constraint("distance", &[p0, p1], &[], 4.0, "")
        .unwrap();
    s.add_constraint("distance", &[p1, p2], &[], 5.0, "")
        .unwrap();
    assert!(solve(&mut s));
    assert!(s.redundant(&SolveOptions::default()).is_empty());
}

#[test]
fn a_sketch_that_does_not_solve_lists_conflicts_not_redundancy() {
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    s.add_constraint("distance", &[a, b], &[], 12.0, "")
        .unwrap();
    s.add_constraint("distance", &[a, b], &[], 20.0, "")
        .unwrap();
    assert!(!solve(&mut s));
    assert!(!s.conflicting.is_empty());
    assert!(s.redundant(&SolveOptions::default()).is_empty());
}

#[test]
fn an_open_corner_has_two_loose_ends_and_the_gap_between_them() {
    let mut s = sketch();
    let a = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    let b = s.add_line([10.0, 0.0], [10.0, 5.0], false, true);
    let ends = s.open_ends();
    assert_eq!(ends.len(), 2, "{ends:?}");
    assert_eq!(ends[0].curve, a);
    assert_eq!(ends[1].curve, b);
    assert_eq!(ends[0].at, [0.0, 0.0]);
    assert_eq!(ends[1].at, [10.0, 5.0]);
    let gap = ends[0].gap.unwrap();
    assert!((gap - 125.0_f64.sqrt()).abs() < 1e-9, "{gap}");
    assert_eq!(ends[0].nearest, Some(ends[1].point));
}

#[test]
fn closed_outlines_a_t_junction_and_construction_lines_have_no_loose_ends() {
    let mut s = sketch();
    s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    s.add_line([10.0, 0.0], [10.0, 10.0], false, true);
    s.add_line([10.0, 10.0], [0.0, 10.0], false, true);
    s.add_line([0.0, 10.0], [0.0, 0.0], false, true);
    // a line from the middle of the bottom edge to the middle of the top edge: both of its
    // ends lie along other lines
    s.add_line([5.0, 0.0], [5.0, 10.0], false, false);
    // a construction line is not part of the outline
    s.add_line([20.0, 0.0], [30.0, 0.0], true, false);
    // a circle has no ends
    s.add_circle([50.0, 0.0], 3.0, false);
    assert!(s.open_ends().is_empty(), "{:?}", s.open_ends());
}

#[test]
fn a_single_loose_line_has_two_ends_that_point_at_each_other() {
    let mut s = sketch();
    s.add_line([0.0, 0.0], [3.0, 4.0], false, false);
    let ends = s.open_ends();
    assert_eq!(ends.len(), 2);
    assert!((ends[0].gap.unwrap() - 5.0).abs() < 1e-9);
}

/// Run 6: on a horizontal line already held at 40 mm long, a horizontal distance of 40 mm
/// between the same two points only repeats the length. It takes no degree of freedom away
/// (the forward-difference Jacobian once counted one), and it over-constrains the sketch, so
/// a drafting tool asks or makes it a reference instead of letting it drive unasked.
#[test]
fn a_horizontal_distance_repeating_the_length_of_a_horizontal_line_takes_no_freedom() {
    let o = SolveOptions::default();
    let mut s = sketch();
    s.add_line([-30.125, 25.125], [10.125, 25.875], false, false);
    let l = s.add_line([-30.125, 7.625], [9.875, 7.9], false, false);
    let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    s.add_constraint("horizontal", &[], &[l], 0.0, "").unwrap();
    let d1 = s
        .add_constraint("distance", &[a, b], &[], 40.0, "")
        .unwrap();
    assert!(!s.over_constrains(d1, &o));
    assert!(solve(&mut s));
    assert_eq!(s.dof, 6);
    let d2 = s
        .add_constraint("distance_x", &[a, b], &[], 40.0, "")
        .unwrap();
    assert!(s.over_constrains(d2, &o), "it repeats the length");
    assert!(solve(&mut s));
    assert_eq!(s.dof, 6, "nothing new is held");
    assert_eq!(s.redundant(&o), vec![d1, d2]);
    // the same with a vertical line and a vertical distance
    let v = s.add_line([50.0, 0.0], [50.5, 30.0], false, false);
    let (p, q) = (s.entities[&v].points[0], s.entities[&v].points[1]);
    s.add_constraint("vertical", &[], &[v], 0.0, "").unwrap();
    s.add_constraint("distance", &[p, q], &[], 30.0, "")
        .unwrap();
    assert!(solve(&mut s));
    let before = s.dof;
    let dy = s
        .add_constraint("distance_y", &[p, q], &[], 30.0, "")
        .unwrap();
    assert!(s.over_constrains(dy, &o));
    assert!(solve(&mut s));
    assert_eq!(s.dof, before);
}
