#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Parabolas and hyperbolas in the solver. The expectations are the textbook formulas, worked
//! out here and not taken from the code: a parabola with its vertex at the origin and its focus
//! at (0, f) is y = x^2 / (4 f); a point on a hyperbola is 2a further from one focus than from
//! the other, the foci c = sqrt(a^2 + b^2) from the centre.

use sf_sketch::{Plane, Sketch, SolveOptions};

fn sketch() -> Sketch {
    Sketch::new(Plane::xy(), "Sketch")
}

fn solved(s: &mut Sketch) -> bool {
    s.solve(&SolveOptions::default())
}

fn xy(s: &Sketch, p: u64) -> (f64, f64) {
    let q = &s.points[&p];
    (q.x, q.y)
}

/// y - x^2 / (4f) for a parabola with its vertex at the origin opening up, f from its points.
fn off_parabola(s: &Sketch, e: u64, p: u64) -> f64 {
    let pts = &s.entities[&e].points;
    let (vx, vy) = xy(s, pts[0]);
    let (fx, fy) = xy(s, pts[1]);
    let f = (fx - vx).hypot(fy - vy);
    let (x, y) = xy(s, p);
    (y - vy) - (x - vx).powi(2) / (4.0 * f)
}

/// | |PF1| - |PF2| | - 2a, the foci worked out from the centre, the vertex and b.
fn off_hyperbola(s: &Sketch, e: u64, p: u64) -> f64 {
    let en = &s.entities[&e];
    let (cx, cy) = xy(s, en.points[0]);
    let (vx, vy) = xy(s, en.points[1]);
    let a = (vx - cx).hypot(vy - cy);
    let b = en.radius;
    let c = (a * a + b * b).sqrt();
    let (ux, uy) = ((vx - cx) / a, (vy - cy) / a);
    let f1 = (cx + c * ux, cy + c * uy);
    let f2 = (cx - c * ux, cy - c * uy);
    let (x, y) = xy(s, p);
    ((x - f1.0).hypot(y - f1.1) - (x - f2.0).hypot(y - f2.1)).abs() - 2.0 * a
}

#[test]
fn the_points_of_a_parabola_satisfy_y_equals_x_squared_over_4f() {
    let f = 2.5;
    let mut s = sketch();
    let e = s
        .add_parabola([0.0, 0.0], [0.0, f], 6.0, -4.0, false)
        .unwrap();
    assert!(solved(&mut s));
    // the axis points up, so "across" is minus x: the ends are at x = -6 and x = 4
    let pts = s.entities[&e].points.clone();
    let (x0, y0) = xy(&s, pts[2]);
    assert!((x0 + 6.0).abs() < 1e-9 && (y0 - 36.0 / (4.0 * f)).abs() < 1e-9);
    let (x1, y1) = xy(&s, pts[3]);
    assert!((x1 - 4.0).abs() < 1e-9 && (y1 - 16.0 / (4.0 * f)).abs() < 1e-9);
    for q in s.entity_polyline(e, 40) {
        assert!((q[1] - q[0] * q[0] / (4.0 * f)).abs() < 1e-9, "{q:?}");
    }
    // vertex 2, axis direction 1, focal length 1, an end each 1: six
    assert_eq!(s.dof, 6);
}

#[test]
fn dragging_an_end_keeps_it_on_the_parabola_and_a_focal_dimension_reshapes_it() {
    let mut s = sketch();
    let e = s
        .add_parabola([0.0, 0.0], [0.0, 1.0], -3.0, 3.0, false)
        .unwrap();
    let pts = s.entities[&e].points.clone();
    for &p in &pts[..2] {
        s.add_constraint("fix", &[p], &[], 0.0, "").unwrap();
    }
    let mut opt = SolveOptions::default();
    opt.anchors.insert(pts[3], (7.0, 1.0));
    assert!(s.solve(&opt));
    assert!(off_parabola(&s, e, pts[3]).abs() < 1e-6);
    // unfix the focus and give the focal length as the distance vertex-focus
    let mut s = sketch();
    let e = s
        .add_parabola([0.0, 0.0], [0.0, 1.0], -3.0, 3.0, false)
        .unwrap();
    let pts = s.entities[&e].points.clone();
    s.add_constraint("fix", &[pts[0]], &[], 0.0, "").unwrap();
    s.add_constraint("distance", &[pts[0], pts[1]], &[], 4.0, "")
        .unwrap();
    assert!(solved(&mut s));
    for p in [pts[2], pts[3]] {
        assert!(off_parabola(&s, e, p).abs() < 1e-6);
    }
    let (fx, fy) = xy(&s, pts[1]);
    assert!((fx.hypot(fy) - 4.0).abs() < 1e-6);
}

#[test]
fn a_point_put_on_a_parabola_and_a_line_tangent_to_it() {
    let f = 2.0;
    let mut s = sketch();
    let e = s
        .add_parabola([0.0, 0.0], [0.0, f], -5.0, 5.0, false)
        .unwrap();
    let pts = s.entities[&e].points.clone();
    for &p in &pts {
        s.add_constraint("fix", &[p], &[], 0.0, "").unwrap();
    }
    let p = s.add_point(3.0, 7.0, false);
    s.add_constraint("point_on", &[p], &[e], 0.0, "").unwrap();
    assert!(solved(&mut s));
    assert!(off_parabola(&s, e, p).abs() < 1e-6, "{:?}", xy(&s, p));
    // a line from (0, -3) made tangent: the tangent at x0 meets the axis at y = -x0^2/(4f),
    // so it touches where x0^2 = 12 f and its slope is x0 / (2f)
    let l = s.add_line([0.0, -3.0], [5.0, 1.0], false, false);
    let a = s.entities[&l].points[0];
    s.add_constraint("fix", &[a], &[], 0.0, "").unwrap();
    s.add_constraint("tangent", &[], &[l, e], 0.0, "").unwrap();
    assert!(solved(&mut s));
    let ln = s.entities[&l].points.clone();
    let ((ax, ay), (bx, by)) = (xy(&s, ln[0]), xy(&s, ln[1]));
    let slope = (by - ay) / (bx - ax);
    let x0 = (12.0 * f).sqrt();
    assert!((slope.abs() - x0 / (2.0 * f)).abs() < 1e-5, "slope {slope}");
}

#[test]
fn the_points_of_a_hyperbola_differ_in_distance_to_the_foci_by_2a() {
    let (a, b) = (3.0, 2.0);
    let mut s = sketch();
    let e = s
        .add_hyperbola([1.0, -1.0], [1.0 + a, -1.0], b, -4.0, 5.0, false)
        .unwrap();
    assert!(solved(&mut s));
    let pts = s.entities[&e].points.clone();
    for p in [pts[2], pts[3]] {
        assert!(off_hyperbola(&s, e, p).abs() < 1e-9);
    }
    // the samples too, and they satisfy (u/a)^2 - (v/b)^2 = 1
    for q in s.entity_polyline(e, 32) {
        let (u, v) = (q[0] - 1.0, q[1] + 1.0);
        assert!(((u / a).powi(2) - (v / b).powi(2) - 1.0).abs() < 1e-9);
        assert!(u > 0.0);
    }
    // centre 2, turn 1, a 1, b 1, two ends: seven
    assert_eq!(s.dof, 7);
    // a dimension on b moves the ends with it, and they stay on the branch
    s.add_constraint("radius_minor", &[], &[e], 4.0, "")
        .unwrap();
    s.add_constraint("radius_major", &[], &[e], 2.0, "")
        .unwrap();
    assert!(solved(&mut s));
    assert!((s.entities[&e].radius - 4.0).abs() < 1e-6);
    for p in [pts[2], pts[3]] {
        assert!(off_hyperbola(&s, e, p).abs() < 1e-6);
    }
}

#[test]
fn a_point_on_a_hyperbola_and_a_tangent_line() {
    let (a, b) = (2.0, 1.0);
    let mut s = sketch();
    let e = s
        .add_hyperbola([0.0, 0.0], [a, 0.0], b, -3.0, 3.0, false)
        .unwrap();
    let pts = s.entities[&e].points.clone();
    for &p in &pts[..2] {
        s.add_constraint("fix", &[p], &[], 0.0, "").unwrap();
    }
    s.add_constraint("radius_minor", &[], &[e], b, "").unwrap();
    let p = s.add_point(6.0, 2.0, false);
    s.add_constraint("point_on", &[p], &[e], 0.0, "").unwrap();
    assert!(solved(&mut s));
    assert!(off_hyperbola(&s, e, p).abs() < 1e-6);
    // a vertical line tangent to the branch is x = a
    let l = s.add_line([5.0, -1.0], [5.0, 1.0], false, false);
    s.add_constraint("vertical", &[], &[l], 0.0, "").unwrap();
    s.add_constraint("tangent", &[], &[l, e], 0.0, "").unwrap();
    assert!(solved(&mut s));
    let ln = s.entities[&l].points.clone();
    assert!((xy(&s, ln[0]).0 - a).abs() < 1e-6, "{:?}", xy(&s, ln[0]));
}

#[test]
fn a_conic_closed_by_a_line_is_one_loop() {
    let mut s = sketch();
    let e = s
        .add_parabola([0.0, 0.0], [0.0, 1.0], -4.0, 4.0, false)
        .unwrap();
    let pts = s.entities[&e].points.clone();
    let (a, b) = (xy(&s, pts[2]), xy(&s, pts[3]));
    let l = s.add_line([a.0, a.1], [b.0, b.1], false, true);
    let (loops, open) = s.chains();
    assert_eq!(open.len(), 0);
    assert_eq!(loops, vec![vec![e, l]]);
}
