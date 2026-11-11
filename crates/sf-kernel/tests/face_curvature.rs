#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The curvature of a face at a place (`Shape::face_curvature`): expected values come from the
//! textbook formulas worked out here (sphere 1/R, cylinder 1/r and 0, torus K = (rho - R) / (r^2
//! rho)), with the sign convention that convex is positive and concave negative.

use sf_kernel::{BoolOp, Shape, SurfaceType};

fn faces_of(s: &Shape, t: SurfaceType) -> Vec<Shape> {
    s.faces()
        .unwrap()
        .into_iter()
        .filter(|f| f.surface_type().unwrap() == t)
        .collect()
}

fn mid(f: &Shape) -> (f64, f64) {
    let b = f.face_uv_bounds().unwrap();
    ((b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0)
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

#[test]
fn a_sphere_bends_one_over_r_both_ways_and_is_convex() {
    sf_kernel::init();
    let s = sf_kernel::sphere(7.0, [0.0; 3]).unwrap();
    let f = &faces_of(&s, SurfaceType::Sphere)[0];
    let b = f.face_uv_bounds().unwrap();
    // a place away from the poles
    let (u, v) = (b[0] + 0.3 * (b[1] - b[0]), b[2] + 0.4 * (b[3] - b[2]));
    let c = f.face_curvature(u, v).unwrap();
    assert!(close(c.k1, 1.0 / 7.0, 1e-5), "{c:?}");
    assert!(close(c.k2, 1.0 / 7.0, 1e-5), "{c:?}");
    assert!(close(c.gaussian(), 1.0 / 49.0, 1e-5));
    assert!(close(c.mean(), 1.0 / 7.0, 1e-5));
    assert!(close(c.min_radius().unwrap(), 7.0, 1e-5));
}

#[test]
fn a_cylinder_bends_one_over_r_across_and_not_along() {
    sf_kernel::init();
    let s = sf_kernel::cylinder(4.0, 20.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let f = &faces_of(&s, SurfaceType::Cylinder)[0];
    let (u, v) = mid(f);
    let c = f.face_curvature(u, v).unwrap();
    assert!(close(c.k1, 0.25, 1e-5), "{c:?}");
    assert!(c.k2.abs() < 1e-7, "{c:?}");
    assert!(c.gaussian().abs() < 1e-7);
    assert!(close(c.mean(), 0.125, 1e-5));
}

#[test]
fn the_wall_of_a_hole_is_concave_and_a_plane_is_flat() {
    sf_kernel::init();
    let block = sf_kernel::box_shape(30.0, 30.0, 10.0, [0.0; 3], false).unwrap();
    let hole = sf_kernel::cylinder(5.0, 10.0, [15.0, 15.0, 0.0], [0.0, 0.0, 1.0]).unwrap();
    let part = sf_kernel::boolean(&block, &hole, BoolOp::Cut).unwrap();
    let wall = &faces_of(&part, SurfaceType::Cylinder)[0];
    let (u, v) = mid(wall);
    let c = wall.face_curvature(u, v).unwrap();
    assert!(close(c.k2, -0.2, 1e-5), "concave is negative: {c:?}");
    assert!(c.k1.abs() < 1e-7, "{c:?}");
    assert!(close(c.min_radius().unwrap(), 5.0, 1e-5));
    for plane in faces_of(&part, SurfaceType::Plane) {
        let (u, v) = mid(&plane);
        let c = plane.face_curvature(u, v).unwrap();
        assert!(c.k1.abs() < 1e-9 && c.k2.abs() < 1e-9, "{c:?}");
        assert!(c.min_radius().is_none());
    }
}

#[test]
fn a_torus_follows_the_textbook_formulas_at_several_places() {
    sf_kernel::init();
    let (big, small) = (20.0, 5.0);
    let t = sf_kernel::torus(big, small, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let f = &faces_of(&t, SurfaceType::Torus)[0];
    let b = f.face_uv_bounds().unwrap();
    for (a, c) in [
        (0.1, 0.1),
        (0.3, 0.45),
        (0.6, 0.8),
        (0.5, 0.95),
        (0.2, 0.62),
    ] {
        let (u, v) = (b[0] + a * (b[1] - b[0]), b[2] + c * (b[3] - b[2]));
        let p = f.face_point_at(u, v).unwrap();
        let rho = (p[0] * p[0] + p[1] * p[1]).sqrt();
        let cos_phi = (rho - big) / small;
        let k_gauss = cos_phi / (small * rho);
        let k_mean = 0.5 * (1.0 / small + cos_phi / rho);
        let got = f.face_curvature(u, v).unwrap();
        assert!(close(got.gaussian(), k_gauss, 1e-4), "{got:?} vs {k_gauss}");
        assert!(close(got.mean(), k_mean, 1e-4), "{got:?} vs {k_mean}");
    }
}
