#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Two points held level or upright with each other (`horizontal` / `vertical` given two points
//! and no line): what the sketch window adds when a click lines up with a point while drawing.
//! Checked with a ruler: after the solve the two heights (or the two x) are the same, the other
//! coordinate is free, and each such constraint takes exactly one degree of freedom.

use sf_sketch::{Plane, Sketch, SolveOptions};

fn sketch() -> Sketch {
    Sketch::new(Plane::xy(), "Sketch")
}

fn solve(s: &mut Sketch) -> bool {
    s.solve(&SolveOptions::default())
}

#[test]
fn two_points_held_level_end_at_one_height_and_keep_their_x() {
    let mut s = sketch();
    let a = s.add_point(0.0, 0.0, true);
    let b = s.add_point(20.0, 3.0, false);
    s.add_constraint("horizontal", &[a, b], &[], 0.0, "")
        .unwrap();
    assert!(solve(&mut s));
    let (pa, pb) = (&s.points[&a], &s.points[&b]);
    assert!((pa.y - pb.y).abs() < 1e-9, "level: {} and {}", pa.y, pb.y);
    assert!(
        (pb.y - 0.0).abs() < 1e-9,
        "the free one moves to the fixed one's height"
    );
    assert!(
        (pb.x - 20.0).abs() < 1e-6,
        "its x is left where it was: {}",
        pb.x
    );
}

#[test]
fn two_points_held_upright_end_at_one_x_and_keep_their_heights() {
    let mut s = sketch();
    let a = s.add_point(5.0, 0.0, true);
    let b = s.add_point(7.5, 12.0, false);
    s.add_constraint("vertical", &[a, b], &[], 0.0, "").unwrap();
    assert!(solve(&mut s));
    let pb = &s.points[&b];
    assert!((pb.x - 5.0).abs() < 1e-9, "upright: x {}", pb.x);
    assert!((pb.y - 12.0).abs() < 1e-6, "its height is left: {}", pb.y);
}

#[test]
fn each_lined_up_pair_takes_one_degree_of_freedom() {
    let mut s = sketch();
    let a = s.add_point(0.0, 0.0, true);
    let b = s.add_point(10.0, 1.0, false);
    assert!(solve(&mut s));
    assert_eq!(s.dof, 2, "a free point has two");
    s.add_constraint("horizontal", &[a, b], &[], 0.0, "")
        .unwrap();
    assert!(solve(&mut s));
    assert_eq!(s.dof, 1, "level with a fixed point: only x is left");
    s.add_constraint("vertical", &[a, b], &[], 0.0, "").unwrap();
    // level and upright with the same point is the same place: x and y held
    assert!(solve(&mut s));
    assert_eq!(s.dof, 0);
    let pb = &s.points[&b];
    assert!(pb.x.abs() < 1e-9 && pb.y.abs() < 1e-9, "{}, {}", pb.x, pb.y);
}

#[test]
fn a_line_given_as_before_still_works_and_level_points_fight_an_upright_line() {
    // the one-line form is unchanged
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 2.0], false, false);
    s.add_constraint("horizontal", &[], &[l], 0.0, "").unwrap();
    assert!(solve(&mut s));
    let (p, q) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    assert!((s.points[&p].y - s.points[&q].y).abs() < 1e-9);
    // the ends of a level line held upright with each other as well: the line would have no
    // length; both ask for something true only of one place, so a distance between them fights
    s.add_constraint("vertical", &[p, q], &[], 0.0, "").unwrap();
    s.add_constraint("distance", &[p, q], &[], 10.0, "")
        .unwrap();
    assert!(!solve(&mut s) || !s.conflicting.is_empty());
}

#[test]
fn the_sketch_keeps_a_lined_up_pair_through_its_json() {
    let mut s = sketch();
    let a = s.add_point(0.0, 0.0, true);
    let b = s.add_point(10.0, 4.0, false);
    let c = s
        .add_constraint("horizontal", &[a, b], &[], 0.0, "")
        .unwrap();
    let back = Sketch::from_json(&s.to_json()).unwrap();
    let k = &back.constraints[&c];
    assert_eq!(k.kind, "horizontal");
    assert_eq!(k.points, vec![a, b]);
    assert!(k.entities.is_empty());
}
