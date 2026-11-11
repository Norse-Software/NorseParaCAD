#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sketch parity items: point entities, arcs by three points and tangent arcs, the arc
//! length and symmetric dimensions, reference dimensions that follow the geometry, and the
//! minimal set of constraints that conflict. The expectations are worked out here from the
//! formulas, not read from the code under test.

use std::f64::consts::PI;

use sf_sketch::{Plane, Sketch, SolveOptions};

fn sketch() -> Sketch {
    Sketch::new(Plane::xy(), "Sketch")
}

fn solve(s: &mut Sketch) -> bool {
    s.solve(&SolveOptions::default())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

// ------------------------------------------------------------------ points

#[test]
fn a_point_entity_is_picked_dimensioned_moved_and_deleted_like_a_curve() {
    let mut s = sketch();
    let origin = s.ensure_origin_point();
    let e = s.add_point_entity(3.0, 4.0, false, false);
    let pid = s.entities[&e].points[0];
    assert_eq!(s.entities[&e].kind, "point");
    // a dimension between the origin and the point: 3-4-5
    let d = s
        .add_constraint("distance", &[origin, pid], &[], 10.0, "")
        .unwrap();
    assert!(solve(&mut s));
    let p = &s.points[&pid];
    assert!(near(p.x.hypot(p.y), 10.0));
    // it stays when the file is written and read again
    let back = Sketch::from_json(&s.to_json()).unwrap();
    assert_eq!(back.entities[&e].kind, "point");
    // a point entity is no profile
    assert!(s.chains().0.is_empty() && s.chains().1.is_empty());
    // moved with the move command's machinery
    let before = (s.points[&pid].x, s.points[&pid].y);
    s.remove_constraint(d);
    s.transform(&[e], &sf_sketch::Move::Shift([5.0, -2.0]))
        .unwrap();
    assert!(near(s.points[&pid].x, before.0 + 5.0) && near(s.points[&pid].y, before.1 - 2.0));
    // deleting the entity takes the point and what held it
    s.remove_entity(e);
    assert!(!s.points.contains_key(&pid));
}

#[test]
fn the_midpoint_helper_follows_the_line() {
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 4.0], false, false);
    let (_, pid, _) = s.add_midpoint_entity(l, false).unwrap();
    assert!(near(s.points[&pid].x, 5.0) && near(s.points[&pid].y, 2.0));
    let end = s.entities[&l].points[1];
    s.points.get_mut(&end).unwrap().x = 20.0;
    assert!(solve(&mut s));
    let start = s.entities[&l].points[0];
    let (a, b, m) = (&s.points[&start], &s.points[&end], &s.points[&pid]);
    assert!(near(m.x, (a.x + b.x) / 2.0) && near(m.y, (a.y + b.y) / 2.0));
    assert!((b.x - a.x).abs() > 9.0, "the line moved, not collapsed");
}

// -------------------------------------------------------------------- arcs

#[test]
fn an_arc_through_three_points_has_the_circle_of_those_points() {
    let mut s = sketch();
    // a circle of radius 5 about (1, 2): start at angle 20 deg, through 100 deg, end at 200 deg
    let at = |deg: f64| {
        let t = deg.to_radians();
        [1.0 + 5.0 * t.cos(), 2.0 + 5.0 * t.sin()]
    };
    let id = s
        .add_arc_three_points(at(20.0), at(100.0), at(200.0), false)
        .unwrap();
    let c = s.points[&s.entities[&id].points[0]].clone();
    assert!(near(c.x, 1.0) && near(c.y, 2.0));
    assert!(near(s.entities[&id].radius, 5.0));
    let (a0, a1) = s.arc_angles(id).unwrap();
    assert!(
        near((a1 - a0).to_degrees(), 180.0),
        "sweep {}",
        (a1 - a0).to_degrees()
    );
    // the middle point is on the arc: it is at 100 deg, inside the sweep from 20 to 200
    assert!(near(a0.to_degrees(), 20.0));
    // clockwise order (end -> through -> start) is the same curve
    let mut t = sketch();
    let id = t
        .add_arc_three_points(at(200.0), at(100.0), at(20.0), false)
        .unwrap();
    let (a0, a1) = t.arc_angles(id).unwrap();
    assert!(near((a1 - a0).to_degrees(), 180.0) && near(a0.to_degrees(), 20.0));
    // three points on a line make no arc
    assert!(
        sketch()
            .add_arc_three_points([0.0, 0.0], [1.0, 1.0], [2.0, 2.0], false)
            .is_err()
    );
}

#[test]
fn a_tangent_arc_leaves_the_line_square_to_its_normal_and_reaches_the_end() {
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    // from the end (10, 0) heading +x, to (10 + 6, 6): a quarter circle of radius 6 turning left
    let (arc, _) = s.add_arc_tangent(l, true, [16.0, 6.0], false).unwrap();
    let e = &s.entities[&arc];
    let c = &s.points[&e.points[0]];
    assert!(near(c.x, 10.0) && near(c.y, 6.0), "centre {},{}", c.x, c.y);
    assert!(near(e.radius, 6.0));
    let ends: Vec<(f64, f64)> = e.points[1..]
        .iter()
        .map(|p| (s.points[p].x, s.points[p].y))
        .collect();
    assert!(ends.iter().any(|p| near(p.0, 10.0) && near(p.1, 0.0)));
    assert!(ends.iter().any(|p| near(p.0, 16.0) && near(p.1, 6.0)));
    // it shares the line's end point and is held tangent: the solver keeps it so
    assert!(e.points.contains(&s.entities[&l].points[1]));
    assert!(solve(&mut s));
    let (a0, a1) = s.arc_angles(arc).unwrap();
    assert!(near((a1 - a0).abs().to_degrees(), 90.0));
    // turning right gives the mirror image
    let mut t = sketch();
    let l = t.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    let (arc, _) = t.add_arc_tangent(l, true, [16.0, -6.0], false).unwrap();
    assert!(near(t.points[&t.entities[&arc].points[0]].y, -6.0));
    // an end straight ahead has no arc
    assert!(t.add_arc_tangent(l, true, [20.0, 0.0], false).is_err());
}

#[test]
fn a_tangent_arc_continues_an_arc_smoothly() {
    let mut s = sketch();
    // quarter circle of radius 5 about the origin, from (5,0) to (0,5), counter-clockwise
    let a = s.add_arc([0.0, 0.0], 5.0, 0.0, PI / 2.0, false);
    // continue from its end (0,5) heading -x, to (-5, 10): centre at (0, 10)
    let (b, _) = s.add_arc_tangent(a, true, [-5.0, 10.0], false).unwrap();
    let c = &s.points[&s.entities[&b].points[0]];
    assert!(near(c.x, 0.0) && near(c.y, 10.0) && near(s.entities[&b].radius, 5.0));
    assert!(solve(&mut s));
}

// -------------------------------------------------------------- dimensions

#[test]
fn the_arc_length_dimension_sets_radius_times_sweep() {
    let mut s = sketch();
    let o = s.ensure_origin_point();
    let a = s.add_arc([0.0, 0.0], 10.0, 0.0, 1.0, false);
    let centre = s.entities[&a].points[0];
    s.add_constraint("coincident", &[o, centre], &[], 0.0, "")
        .unwrap();
    s.add_constraint("radius", &[], &[a], 10.0, "").unwrap();
    s.add_constraint("arc_length", &[], &[a], 20.0, "").unwrap();
    assert!(solve(&mut s));
    let (a0, a1) = s.arc_angles(a).unwrap();
    // length = r * sweep = 20 with r = 10: the sweep is 2 rad
    assert!(near(10.0 * (a1 - a0), 20.0), "sweep {}", a1 - a0);
}

#[test]
fn the_symmetric_dimension_is_twice_the_distance_from_the_axis() {
    let mut s = sketch();
    let axis = s.add_line([0.0, -20.0], [0.0, 20.0], true, false);
    let (ax0, ax1) = (s.entities[&axis].points[0], s.entities[&axis].points[1]);
    s.points.get_mut(&ax0).unwrap().fixed = true;
    s.points.get_mut(&ax1).unwrap().fixed = true;
    let p = s.add_point(3.0, 5.0, false);
    s.add_constraint("distance_sym", &[p], &[axis], 14.0, "")
        .unwrap();
    s.add_constraint("distance_y", &[ax0, p], &[], 25.0, "")
        .unwrap();
    assert!(solve(&mut s));
    assert!(near(s.points[&p].x.abs(), 7.0), "x = {}", s.points[&p].x);
    assert!(near(s.points[&p].y, 5.0));
}

#[test]
fn a_reference_dimension_reports_and_never_constrains() {
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    s.points.get_mut(&a).unwrap().fixed = true;
    let driver = s
        .add_constraint("distance", &[a, b], &[], 10.0, "")
        .unwrap();
    s.add_constraint("horizontal", &[], &[l], 0.0, "").unwrap();
    let r = s.add_constraint("distance", &[a, b], &[], 3.0, "").unwrap();
    s.constraints.get_mut(&r).unwrap().driving = false;
    assert!(solve(&mut s), "a reference dimension cannot conflict");
    assert!(s.conflicting.is_empty());
    // it shows what the geometry is, not the 3 it was given
    assert!(near(s.constraints[&r].value, 10.0));
    // the driving dimension changes: the reference follows
    s.constraints.get_mut(&driver).unwrap().value = 25.0;
    assert!(solve(&mut s));
    assert!(near(s.constraints[&r].value, 25.0));
    // converted to driving it keeps the measured number, and the geometry stays
    s.constraints.get_mut(&driver).unwrap().driving = false;
    s.constraints.get_mut(&r).unwrap().driving = true;
    assert!(solve(&mut s));
    assert!(near(s.points[&b].x, 25.0));
    // and back again, round the file
    s.constraints.get_mut(&r).unwrap().driving = false;
    let mut back = Sketch::from_json(&s.to_json()).unwrap();
    assert!(!back.constraints[&r].driving);
    assert!(solve(&mut back));
}

// --------------------------------------------------------------- conflicts

#[test]
fn the_conflict_is_the_two_dimensions_that_disagree_and_nothing_else() {
    let mut s = sketch();
    // an innocent line with its own dimension and a horizontal
    let l1 = s.add_line([0.0, 30.0], [8.0, 30.0], false, false);
    let (c, d) = (s.entities[&l1].points[0], s.entities[&l1].points[1]);
    s.add_constraint("horizontal", &[], &[l1], 0.0, "").unwrap();
    s.add_constraint("distance", &[c, d], &[], 8.0, "").unwrap();
    // two dimensions on one pair of points that cannot both hold
    let l2 = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    let (a, b) = (s.entities[&l2].points[0], s.entities[&l2].points[1]);
    let d1 = s
        .add_constraint("distance", &[a, b], &[], 10.0, "")
        .unwrap();
    let d2 = s
        .add_constraint("distance", &[a, b], &[], 20.0, "")
        .unwrap();
    assert!(!solve(&mut s));
    let mut got = s.conflicting.clone();
    got.sort_unstable();
    assert_eq!(got, vec![d1, d2], "{}", s.solve_message);
    // the description names what each one is
    let text = s.describe_constraint(&s.constraints[&d2]);
    assert!(text.contains("20") && text.contains("distance"), "{text}");
    // deleting one of them clears the conflict
    s.remove_constraint(d2);
    assert!(solve(&mut s));
    assert!(s.conflicting.is_empty());
}

#[test]
fn a_loop_of_dimensions_that_cannot_close_names_the_loop() {
    let mut s = sketch();
    // a triangle whose sides 3, 4 and 9 cannot close (3 + 4 < 9); a fixed edge elsewhere
    let t1 = s.add_line([0.0, 0.0], [3.0, 0.0], false, false);
    let t2 = s.add_line([3.0, 0.0], [0.0, 4.0], false, true);
    let t3 = s.add_line([0.0, 4.0], [0.0, 0.0], false, true);
    let pt = |s: &Sketch, l: u64, i: usize| s.entities[&l].points[i];
    let (p0, p1, p2) = (pt(&s, t1, 0), pt(&s, t1, 1), pt(&s, t2, 1));
    let x = s
        .add_constraint("distance", &[p0, p1], &[], 3.0, "")
        .unwrap();
    let y = s
        .add_constraint("distance", &[p1, p2], &[], 4.0, "")
        .unwrap();
    let z = s
        .add_constraint("distance", &[p2, p0], &[], 9.0, "")
        .unwrap();
    let w = s.add_line([20.0, 20.0], [25.0, 20.0], false, false);
    s.add_constraint("horizontal", &[], &[w], 0.0, "").unwrap();
    let _ = t3;
    assert!(!solve(&mut s));
    let mut got = s.conflicting.clone();
    got.sort_unstable();
    assert_eq!(got, vec![x, y, z]);
    // drop the newest and it solves
    s.remove_constraint(z);
    assert!(solve(&mut s));
}
