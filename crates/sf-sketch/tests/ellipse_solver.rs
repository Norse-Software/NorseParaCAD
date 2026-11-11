#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Ellipses in the solver: their degrees of freedom, their two dimensions, and
//! that the ends of an elliptic arc stay on its curve.

use std::f64::consts::PI;

use sf_sketch::{Plane, Sketch, SolveOptions};

fn solved(s: &mut Sketch) -> bool {
    s.solve(&SolveOptions::default())
}

fn sketch() -> Sketch {
    Sketch::new(Plane::xy(), "Sketch")
}

/// Distance of a point from an ellipse in its own axes: u^2/a^2 + v^2/b^2.
fn rho2(s: &Sketch, e: u64, p: u64) -> f64 {
    let (c, a, b, rot) = s.ellipse_frame(e).unwrap();
    let q = &s.points[&p];
    let (dx, dy) = (q.x - c[0], q.y - c[1]);
    let u = dx * rot.cos() + dy * rot.sin();
    let v = -dx * rot.sin() + dy * rot.cos();
    (u / a).powi(2) + (v / b).powi(2)
}

#[test]
fn an_ellipse_has_five_degrees_of_freedom_an_elliptic_arc_seven() {
    let mut s = sketch();
    s.add_ellipse([1.0, 2.0], 5.0, 3.0, 0.4, false);
    assert!(solved(&mut s));
    assert_eq!(s.dof, 5);
    let mut s = sketch();
    s.add_elliptic_arc([1.0, 2.0], 5.0, 3.0, 0.4, 0.2, 2.0, false);
    assert!(solved(&mut s));
    assert_eq!(s.dof, 7);
    // an arc that starts exactly at the end of the major axis is still its own point
    let mut s = sketch();
    s.add_elliptic_arc([0.0, 0.0], 5.0, 3.0, 0.0, 0.0, 2.0, false);
    assert!(solved(&mut s));
    assert_eq!(s.dof, 7);
    // a circle for comparison: three
    let mut s = sketch();
    s.add_circle([1.0, 2.0], 3.0, false);
    assert!(solved(&mut s));
    assert_eq!(s.dof, 3);
}

#[test]
fn both_radii_and_a_fixed_centre_and_a_level_axis_pin_an_ellipse() {
    let mut s = sketch();
    let e = s.add_ellipse([1.0, 2.0], 5.0, 3.0, 0.4, false);
    let (c, m) = (s.entities[&e].points[0], s.entities[&e].points[1]);
    s.add_constraint("radius_major", &[], &[e], 8.0, "")
        .unwrap();
    s.add_constraint("radius_minor", &[], &[e], 2.0, "")
        .unwrap();
    assert!(solved(&mut s));
    assert_eq!(s.dof, 3);
    s.add_constraint("fix", &[c], &[], 0.0, "").unwrap();
    s.add_constraint("distance_y", &[c, m], &[], 0.0, "")
        .unwrap();
    assert!(solved(&mut s));
    assert_eq!(s.dof, 0);
    let (_, a, b, rot) = s.ellipse_frame(e).unwrap();
    assert!((a - 8.0).abs() < 1e-6 && (b - 2.0).abs() < 1e-6 && rot.abs() < 1e-6);
    assert!(s.entity_constrained(e));
}

#[test]
fn the_ends_of_an_elliptic_arc_stay_on_the_ellipse_when_its_radii_change() {
    let mut s = sketch();
    let arc = s.add_elliptic_arc([0.0, 0.0], 10.0, 4.0, 0.3, 0.5, 2.5, false);
    let pts = s.entities[&arc].points.clone();
    assert!(rho2(&s, arc, pts[2]) - 1.0 < 1e-9);
    s.add_constraint("radius_major", &[], &[arc], 14.0, "")
        .unwrap();
    s.add_constraint("radius_minor", &[], &[arc], 6.0, "")
        .unwrap();
    assert!(solved(&mut s));
    for p in [pts[2], pts[3]] {
        assert!(
            (rho2(&s, arc, p) - 1.0).abs() < 1e-6,
            "end {p} left the curve"
        );
    }
    let (_, a, b, _) = s.ellipse_frame(arc).unwrap();
    assert!((a - 14.0).abs() < 1e-6 && (b - 6.0).abs() < 1e-6);
}

#[test]
fn angles_and_polylines_of_ellipses_follow_the_formula() {
    let mut s = sketch();
    let rot = 0.5f64;
    let e = s.add_ellipse([3.0, -1.0], 6.0, 2.0, rot, false);
    for q in s.entity_polyline(e, 64) {
        let (dx, dy) = (q[0] - 3.0, q[1] + 1.0);
        let u = dx * rot.cos() + dy * rot.sin();
        let v = -dx * rot.sin() + dy * rot.cos();
        assert!(((u / 6.0).powi(2) + (v / 2.0).powi(2) - 1.0).abs() < 1e-9);
    }
    let arc = s.add_elliptic_arc([0.0, 0.0], 6.0, 2.0, 0.0, 0.5, 2.0, false);
    let (t0, t1) = s.elliptic_angles(arc).unwrap();
    assert!((t0 - 0.5).abs() < 1e-9 && (t1 - 2.0).abs() < 1e-9);
    // the whole ellipse is one closed loop; the elliptic arc alone is an open chain
    let (loops, open) = s.chains();
    assert_eq!(loops, vec![vec![e]]);
    assert_eq!(open, vec![vec![arc]]);
    // area by the polygon of its outline is close to pi a b
    let outline = s.entity_polyline(e, 720);
    assert!((sf_sketch::polygon_area(&outline[..outline.len() - 1]) - PI * 12.0).abs() < 0.01);
}

#[test]
fn an_ellipse_survives_json_and_a_bad_one_does_not_hang_the_solver() {
    let mut s = sketch();
    let e = s.add_ellipse([0.0, 0.0], 6.0, 2.0, 0.0, false);
    s.add_elliptic_arc([20.0, 0.0], 6.0, 2.0, 0.0, 0.0, 1.0, false);
    let back = Sketch::from_json(&s.to_json()).unwrap();
    assert_eq!(back.to_json(), s.to_json());
    assert!(back.ellipse_frame(e).is_some());
    // an ellipse whose major axis has collapsed to a point: no crash, and a result
    let mut s = sketch();
    let e = s.add_ellipse([0.0, 0.0], 1.0, 1.0, 0.0, false);
    let m = s.entities[&e].points[1];
    s.points.get_mut(&m).unwrap().x = 0.0;
    s.points.get_mut(&m).unwrap().y = 0.0;
    let _ = solved(&mut s);
    assert!(s.dof <= 5);
}
