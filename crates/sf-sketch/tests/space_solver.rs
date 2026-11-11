#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The solver of sketches in space: degrees of freedom of points in space, and each constraint
//! checked against its own formula worked out here.

use std::collections::HashMap;

use sf_sketch::SpaceSketch;

fn solve(s: &mut SpaceSketch) -> bool {
    s.solve(&HashMap::new(), &HashMap::new())
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn ends(s: &SpaceSketch, line: u64) -> ([f64; 3], [f64; 3]) {
    let e = &s.entities[&line];
    (s.at(e.points[0]).unwrap(), s.at(e.points[1]).unwrap())
}

#[test]
fn a_polyline_in_space_has_three_freedoms_a_point_and_its_length_is_the_sum_of_its_legs() {
    let mut s = SpaceSketch::new("3D Sketch");
    let legs = s.add_polyline(
        &[[0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [10.0, 0.0, 10.0]],
        false,
        false,
    );
    assert_eq!(legs.len(), 2);
    assert_eq!(s.points.len(), 3, "the legs share their corner");
    assert!(solve(&mut s));
    assert_eq!(s.dof, 9);
    // |(0,0,10) - 0| + |(10,0,10) - (0,0,10)| = 10 + 10
    assert!((s.path_length() - 20.0).abs() < 1e-12);
    assert_eq!(s.chains().len(), 1);
    assert_eq!(s.chains()[0].len(), 2);
}

#[test]
fn fix_distance_axis_and_plane_constraints_hold_and_take_away_freedom() {
    let mut s = SpaceSketch::new("3D Sketch");
    let l = s.add_line([1.0, 2.0, 3.0], [4.0, 5.5, 9.0], true, false);
    let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    s.add_constraint("fix", &[a], &[], 0.0, "", None, None)
        .unwrap();
    assert!(solve(&mut s));
    assert_eq!(s.dof, 3);
    s.add_constraint(
        "parallel_axis",
        &[],
        &[l],
        0.0,
        "",
        Some([0.0, 0.0, 1.0]),
        None,
    )
    .unwrap();
    assert!(solve(&mut s));
    assert_eq!(s.dof, 1, "only the length is left");
    let (p, q) = ends(&s, l);
    assert!((q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6);
    s.add_constraint("distance", &[a, b], &[], 12.5, "", None, None)
        .unwrap();
    assert!(solve(&mut s));
    assert_eq!(s.dof, 0);
    let (p, q) = ends(&s, l);
    assert!((len(sub(q, p)) - 12.5).abs() < 1e-6);
    // a point of its own held on the plane z = 4 and on the line: it is at (1, 2, 4)
    let e = s.add_point_entity([7.0, 7.0, 7.0], false);
    let c = s.entities[&e].points[0];
    s.add_constraint(
        "on_plane",
        &[c],
        &[],
        0.0,
        "",
        None,
        Some(([0.0, 0.0, 4.0], [0.0, 0.0, 2.0])),
    )
    .unwrap();
    s.add_constraint("point_on", &[c], &[l], 0.0, "", None, None)
        .unwrap();
    assert!(solve(&mut s));
    let at = s.at(c).unwrap();
    assert!(len(sub(at, [1.0, 2.0, 4.0])) < 1e-6, "{at:?}");
    assert_eq!(s.dof, 0);
}

#[test]
fn equal_perpendicular_and_parallel_lines_and_an_expression_dimension() {
    let mut s = SpaceSketch::new("3D Sketch");
    let legs = s.add_polyline(
        &[[0.0, 0.0, 0.0], [5.0, 1.0, 0.5], [6.0, 7.0, 2.0]],
        false,
        false,
    );
    let (l1, l2) = (legs[0], legs[1]);
    let p = s.entities[&l1].points.clone();
    let q = s.entities[&l2].points.clone();
    s.add_constraint("fix", &[p[0]], &[], 0.0, "", None, None)
        .unwrap();
    s.add_constraint("perpendicular", &[], &[l1, l2], 0.0, "", None, None)
        .unwrap();
    s.add_constraint("equal", &[], &[l1, l2], 0.0, "", None, None)
        .unwrap();
    s.add_constraint("distance", &[p[0], p[1]], &[], 0.0, "2 * w", None, None)
        .unwrap();
    s.add_constraint(
        "perpendicular_axis",
        &[],
        &[l1],
        0.0,
        "",
        Some([0.0, 0.0, 1.0]),
        None,
    )
    .unwrap();
    let scope = HashMap::from([("w".to_owned(), 4.0)]);
    assert!(s.solve(&scope, &HashMap::new()));
    let (a, b) = ends(&s, l1);
    let (c, d) = ends(&s, l2);
    let (u, v) = (sub(b, a), sub(d, c));
    assert!((len(u) - 8.0).abs() < 1e-6 && (len(v) - 8.0).abs() < 1e-6);
    assert!((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]).abs() < 1e-5);
    assert!(u[2].abs() < 1e-6, "square to Z: level");
    assert_eq!(q[0], p[1], "joined at the corner");
    // a third line held parallel to the first
    let l3 = s.add_line([0.0, 0.0, 5.0], [1.0, 3.0, 6.0], false, false);
    s.add_constraint("parallel", &[], &[l1, l3], 0.0, "", None, None)
        .unwrap();
    assert!(s.solve(&scope, &HashMap::new()));
    // (the first line may turn about Z: it has freedom left, so it is read again)
    let (a, b) = ends(&s, l1);
    let u = sub(b, a);
    let (e, f) = ends(&s, l3);
    let w = sub(f, e);
    let cr = [
        u[1] * w[2] - u[2] * w[1],
        u[2] * w[0] - u[0] * w[2],
        u[0] * w[1] - u[1] * w[0],
    ];
    assert!(len(cr) / (len(u) * len(w)) < 1e-6);
}

#[test]
fn coincident_points_meet_and_a_conflict_is_named() {
    let mut s = SpaceSketch::new("3D Sketch");
    let l1 = s.add_line([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], false, false);
    let l2 = s.add_line([3.0, 1.0, 2.0], [3.0, 5.0, 2.0], false, false);
    let (a, b) = (s.entities[&l1].points[1], s.entities[&l2].points[0]);
    s.add_constraint("coincident", &[a, b], &[], 0.0, "", None, None)
        .unwrap();
    assert!(solve(&mut s));
    assert!(len(sub(s.at(a).unwrap(), s.at(b).unwrap())) < 1e-6);
    let (p, q) = (s.entities[&l1].points[0], s.entities[&l1].points[1]);
    let d1 = s
        .add_constraint("distance", &[p, q], &[], 5.0, "", None, None)
        .unwrap();
    s.add_constraint("fix", &[p, q], &[], 0.0, "", None, None)
        .unwrap();
    assert!(!solve(&mut s), "fixed 5 apart and 1 apart");
    assert!(s.conflicting.contains(&d1));
}

#[test]
fn an_arc_through_three_points_has_the_length_of_its_turn() {
    let mut s = SpaceSketch::new("3D Sketch");
    // a quarter of a circle of radius 10 about the Z axis, standing at z = 3
    let r = 10.0;
    let h = std::f64::consts::FRAC_1_SQRT_2 * r;
    let arc = s.add_arc([r, 0.0, 3.0], [h, h, 3.0], [0.0, r, 3.0], false);
    assert!(solve(&mut s));
    assert!((s.curve_length(arc) - std::f64::consts::FRAC_PI_2 * r).abs() < 1e-9);
    for p in s.polyline(arc, 30) {
        assert!((p[0].hypot(p[1]) - r).abs() < 1e-9 && (p[2] - 3.0).abs() < 1e-9);
    }
    // a spline in space passes through its points
    let sp = s.add_spline(&[[0.0, 0.0, 0.0], [5.0, 2.0, 1.0], [10.0, 0.0, 4.0]], false);
    let pts = s.polyline(sp, 8);
    assert!(pts.iter().any(|p| len(sub(*p, [5.0, 2.0, 1.0])) < 1e-9));
}

#[test]
fn a_sketch_in_space_reads_back_what_it_wrote() {
    let mut s = SpaceSketch::new("Path");
    let l = s.add_line([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], true, false);
    let pts = s.entities[&l].points.clone();
    s.add_constraint("distance", &pts, &[], 10.0, "", None, None)
        .unwrap();
    s.add_constraint(
        "on_plane",
        &[pts[0]],
        &[],
        0.0,
        "",
        None,
        Some(([0.0; 3], [0.0, 0.0, 1.0])),
    )
    .unwrap();
    let back = SpaceSketch::from_json(&s.to_json()).unwrap();
    assert_eq!(back.to_json(), s.to_json());
    assert_eq!(back.constraints.values().next().unwrap().name, "d1");
}
