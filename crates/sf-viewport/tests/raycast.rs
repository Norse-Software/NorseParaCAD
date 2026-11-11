#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A ray against the meshes: where it first meets a body, checked against the slab formula for a
//! box and the radius for a sphere, written in the test.

mod common;

use sf_viewport::{Body, ray_hit};

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / n)
}

/// The slab method for the box (0..30, 0..20, 0..10): where a ray first enters it, if it does.
fn slab(o: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let hi = [30.0, 20.0, 10.0];
    let (mut t0, mut t1) = (f64::NEG_INFINITY, f64::INFINITY);
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            if o[i] < 0.0 || o[i] > hi[i] {
                return None;
            }
        } else {
            let (a, b) = ((0.0 - o[i]) / d[i], (hi[i] - o[i]) / d[i]);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
    }
    (t0 <= t1 && t1 > 0.0).then_some(if t0 > 0.0 { t0 } else { t1 })
}

#[test]
fn a_ray_meets_a_box_where_the_slab_formula_says_for_a_thousand_rays() {
    let solids = common::solids();
    let boxed: &Vec<Body> = &solids[0].1;
    let mut rng = common::Lcg(11);
    let mut hits = 0;
    for _ in 0..1000 {
        let o = [
            rng.below(120) as f64 - 45.0,
            rng.below(120) as f64 - 45.0,
            rng.below(80) as f64 - 35.0,
        ];
        // aimed at a point near the box, so that many of them hit and some just miss
        let aim = [
            rng.below(60) as f64 - 15.0,
            rng.below(50) as f64 - 15.0,
            rng.below(40) as f64 - 15.0,
        ];
        let d = unit([aim[0] - o[0], aim[1] - o[1], aim[2] - o[2] + 0.001]);
        let got = ray_hit(boxed, o, d).map(|h| h.distance);
        let want = slab(o, d);
        match (got, want) {
            (None, None) => {}
            (Some(g), Some(w)) => {
                assert!((g - w).abs() < 1e-6, "from {o:?} along {d:?}: {g} vs {w}");
                hits += 1;
            }
            (g, w) => panic!("from {o:?} along {d:?}: {g:?} vs {w:?}"),
        }
    }
    assert!(hits > 200, "{hits} rays hit");
}

#[test]
fn the_point_is_on_the_ray_and_the_nearest_body_wins() {
    let solids = common::solids();
    let mut two = solids[0].1.clone();
    let mut far = solids[0].1[0].clone();
    far.id = 7;
    // a copy of the box 100 away along x, as another body: the near one is hit first
    for f in far.faces.iter_mut().flatten() {
        for p in f.positions.as_chunks_mut::<3>().0 {
            p[0] += 100.0;
        }
    }
    two.push(far);
    let h = ray_hit(&two, [-10.0, 10.0, 5.0], [1.0, 0.0, 0.0]).unwrap();
    assert_eq!(h.body, 0);
    assert!((h.distance - 10.0).abs() < 1e-9 && (h.point[0]).abs() < 1e-9);
    // from between them: the far one
    let h = ray_hit(&two, [60.0, 10.0, 5.0], [1.0, 0.0, 0.0]).unwrap();
    assert_eq!(h.body, 7);
    assert!((h.point[0] - 100.0).abs() < 1e-9);
    // behind the origin is not hit, and a ray along a face's plane outside misses
    assert!(ray_hit(&two, [250.0, 10.0, 5.0], [1.0, 0.0, 0.0]).is_none());
    assert!(ray_hit(&two, [-10.0, 10.0, 50.0], [1.0, 0.0, 0.0]).is_none());
}

#[test]
fn a_ray_through_the_middle_of_a_sphere_meets_it_at_its_radius() {
    let solids = common::solids();
    let ball = &solids[2].1;
    for dir in [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, -1.0],
        unit([1.0, 1.0, 1.0]),
    ] {
        let o = dir.map(|c| -c * 40.0);
        let h = ray_hit(ball, o, dir).unwrap();
        // the sphere is 12 in radius; the mesh is within its deflection of it
        assert!((h.distance - 28.0).abs() < 0.2, "{dir:?}: {}", h.distance);
    }
}

#[test]
fn a_tiny_triangle_is_still_hit_and_a_ray_along_a_plane_is_not() {
    use sf_kernel::mesh::FaceMesh;
    // a triangle a hundredth of a millimetre across, flat at z = 2
    let tri = Body {
        id: 3,
        name: "tiny".into(),
        colour: [0; 3],
        revision: 1,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: vec![0.0, 0.0, 2.0, 0.01, 0.0, 2.0, 0.0, 0.01, 2.0],
            normals: vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
            indices: vec![0, 1, 2],
        })],
        edges: vec![],
        surface: None,
        face_surfaces: Default::default(),
    };
    let h = ray_hit([&tri], [0.002, 0.002, 7.0], [0.0, 0.0, -1.0]).unwrap();
    assert!((h.distance - 5.0).abs() < 1e-9 && h.body == 3);
    // from below it is hit too (a section shows the inside of a part)
    assert!(
        (ray_hit([&tri], [0.002, 0.002, -3.0], [0.0, 0.0, 1.0])
            .unwrap()
            .distance
            - 5.0)
            .abs()
            < 1e-9
    );
    // along its plane: never
    assert!(ray_hit([&tri], [-1.0, 0.002, 2.0], [1.0, 0.0, 0.0]).is_none());
}
