#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Places on a face by (u, v): points, outward normals, projection, adjacency and the mesh with
//! node parameters. Expected values are worked out here from the shapes' dimensions.

use sf_kernel::{Shape, SurfaceType};
use std::f64::consts::PI;

const Z: [f64; 3] = [0.0, 0.0, 1.0];

fn faces_of(s: &Shape, t: SurfaceType) -> Vec<Shape> {
    s.faces()
        .unwrap()
        .into_iter()
        .filter(|f| f.surface_type().unwrap() == t)
        .collect()
}

fn near(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

fn mid(b: [f64; 4]) -> (f64, f64) {
    ((b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn every_face_of_a_box_has_its_centre_and_outward_normal() {
    sf_kernel::init();
    // a 10 x 20 x 30 box from the origin: the six face centres and outward directions
    let b = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    let want = [
        ([5.0, 10.0, 0.0], [0.0, 0.0, -1.0]),
        ([5.0, 10.0, 30.0], [0.0, 0.0, 1.0]),
        ([0.0, 10.0, 15.0], [-1.0, 0.0, 0.0]),
        ([10.0, 10.0, 15.0], [1.0, 0.0, 0.0]),
        ([5.0, 0.0, 15.0], [0.0, -1.0, 0.0]),
        ([5.0, 20.0, 15.0], [0.0, 1.0, 0.0]),
    ];
    let mut seen = [false; 6];
    for f in b.faces().unwrap() {
        assert!(f.face_is_planar().unwrap());
        assert!(!f.face_is_cylindrical().unwrap());
        let (u, v) = mid(f.face_uv_bounds().unwrap());
        let p = f.face_point_at(u, v).unwrap();
        let n = f.face_normal_at(u, v).unwrap();
        let k = want
            .iter()
            .position(|(c, _)| near(*c, p, 1e-9))
            .expect("the middle of a face is a face centre");
        assert!(near(want[k].1, n, 1e-9), "normal {n:?} at {p:?}");
        seen[k] = true;
        // the parameter box of a rectangle is the face: its two extents multiply to the area
        let bd = f.face_uv_bounds().unwrap();
        let area = (bd[1] - bd[0]) * (bd[3] - bd[2]);
        assert!((area - f.area().unwrap()).abs() < 1e-9);
    }
    assert!(seen.iter().all(|&s| s));
}

#[test]
fn a_cylinder_has_a_curved_side_and_two_flat_caps_with_the_right_normals() {
    sf_kernel::init();
    // radius 5, height 10 around Z from the origin
    let c = sf_kernel::cylinder(5.0, 10.0, [0.0; 3], Z).unwrap();
    let side = &faces_of(&c, SurfaceType::Cylinder)[0];
    assert!(side.face_is_cylindrical().unwrap() && !side.face_is_planar().unwrap());
    let b = side.face_uv_bounds().unwrap();
    // one full turn and the height
    assert!(((b[1] - b[0]) - 2.0 * PI).abs() < 1e-9);
    assert!(((b[3] - b[2]) - 10.0).abs() < 1e-9);
    for k in 0..8 {
        let u = b[0] + (b[1] - b[0]) * f64::from(k) / 8.0;
        let v = b[2] + (b[3] - b[2]) * 0.3;
        let p = side.face_point_at(u, v).unwrap();
        let n = side.face_normal_at(u, v).unwrap();
        // on the cylinder of radius 5, at the height of the parameter above the bottom
        assert!(((p[0].hypot(p[1])) - 5.0).abs() < 1e-9);
        assert!((p[2] - 3.0).abs() < 1e-9);
        // the normal points straight out from the axis
        assert!(near(n, [p[0] / 5.0, p[1] / 5.0, 0.0], 1e-9));
    }
    let caps = faces_of(&c, SurfaceType::Plane);
    assert_eq!(caps.len(), 2);
    let mut zs = Vec::new();
    for cap in &caps {
        let (u, v) = mid(cap.face_uv_bounds().unwrap());
        let p = cap.face_point_at(u, v).unwrap();
        let n = cap.face_normal_at(u, v).unwrap();
        // the cap's parameter box is centred on the axis
        assert!(p[0].abs() < 1e-6 && p[1].abs() < 1e-6, "{p:?}");
        assert!((n[2].abs() - 1.0).abs() < 1e-12);
        assert!(
            (n[2] > 0.0) == (p[2] > 5.0),
            "cap normal points out of the body"
        );
        zs.push(p[2]);
    }
    zs.sort_by(f64::total_cmp);
    assert!(zs[0].abs() < 1e-9 && (zs[1] - 10.0).abs() < 1e-9);
}

#[test]
fn a_sphere_gives_points_and_normals_of_a_sphere_and_a_usable_normal_at_the_pole() {
    sf_kernel::init();
    let s = sf_kernel::sphere(7.0, [1.0, 2.0, 3.0]).unwrap();
    let f = &s.faces().unwrap()[0];
    let b = f.face_uv_bounds().unwrap();
    // longitude turn and latitude from pole to pole
    assert!(((b[1] - b[0]) - 2.0 * PI).abs() < 1e-9);
    assert!(((b[3] - b[2]) - PI).abs() < 1e-9);
    for (fu, fv) in [(0.1, 0.2), (0.5, 0.5), (0.9, 0.7), (0.33, 0.9)] {
        let (u, v) = (b[0] + fu * (b[1] - b[0]), b[2] + fv * (b[3] - b[2]));
        let p = f.face_point_at(u, v).unwrap();
        let n = f.face_normal_at(u, v).unwrap();
        let d = [p[0] - 1.0, p[1] - 2.0, p[2] - 3.0];
        assert!((dot(d, d).sqrt() - 7.0).abs() < 1e-9);
        assert!(near(n, [d[0] / 7.0, d[1] / 7.0, d[2] / 7.0], 1e-9));
    }
    // the north pole: the normal is straight up although the surface is singular there
    let e = f.face_eval(b[0], b[3]).unwrap();
    assert!(near(e.point, [1.0, 2.0, 10.0], 1e-9));
    assert!(e.singular);
    assert!(near(e.normal, [0.0, 0.0, 1.0], 1e-4), "{:?}", e.normal);
    // the south pole
    let e = f.face_eval(b[0], b[2]).unwrap();
    assert!(near(e.point, [1.0, 2.0, -4.0], 1e-9));
    assert!(near(e.normal, [0.0, 0.0, -1.0], 1e-4), "{:?}", e.normal);
}

#[test]
fn a_torus_point_lies_a_minor_radius_from_the_ring_and_the_normal_points_away_from_it() {
    sf_kernel::init();
    let (big, small) = (10.0, 3.0);
    let t = sf_kernel::torus(big, small, [0.0; 3], Z).unwrap();
    let f = &faces_of(&t, SurfaceType::Torus)[0];
    let b = f.face_uv_bounds().unwrap();
    for (fu, fv) in [(0.1, 0.1), (0.4, 0.6), (0.7, 0.35), (0.95, 0.9)] {
        let (u, v) = (b[0] + fu * (b[1] - b[0]), b[2] + fv * (b[3] - b[2]));
        let p = f.face_point_at(u, v).unwrap();
        let n = f.face_normal_at(u, v).unwrap();
        let rho = p[0].hypot(p[1]);
        // the ring point below it on the core circle of radius 10
        let ring = [p[0] * big / rho, p[1] * big / rho, 0.0];
        let off = [p[0] - ring[0], p[1] - ring[1], p[2]];
        assert!((dot(off, off).sqrt() - small).abs() < 1e-9);
        assert!(near(
            n,
            [off[0] / small, off[1] / small, off[2] / small],
            1e-9
        ));
    }
}

#[test]
fn a_filleted_edge_is_a_quarter_cylinder_with_a_diagonal_normal() {
    sf_kernel::init();
    let b = sf_kernel::box_shape(20.0, 20.0, 20.0, [0.0; 3], false).unwrap();
    let edges = b.edges().unwrap();
    let e = edges
        .iter()
        .position(|e| near(e.centre().unwrap(), [20.0, 20.0, 10.0], 1e-6))
        .expect("the vertical edge at x = y = 20");
    let r = sf_kernel::fillet(&b, &[e], 3.0).unwrap();
    let blend = &faces_of(&r, SurfaceType::Cylinder)[0];
    let bd = blend.face_uv_bounds().unwrap();
    // a quarter turn of the radius 3 and the 20 high edge
    let turn = bd[1] - bd[0];
    let height = bd[3] - bd[2];
    let (turn, height) = if (turn - PI / 2.0).abs() < 1e-9 {
        (turn, height)
    } else {
        (height, turn)
    };
    assert!((turn - PI / 2.0).abs() < 1e-9 && (height - 20.0).abs() < 1e-9);
    let (u, v) = mid(bd);
    let p = blend.face_point_at(u, v).unwrap();
    let n = blend.face_normal_at(u, v).unwrap();
    // axis of the round at (17, 17); the middle of the arc is 3 out along the diagonal
    let k = 3.0 / 2.0f64.sqrt();
    assert!(near(p, [17.0 + k, 17.0 + k, 10.0], 1e-9), "{p:?}");
    assert!(near(
        n,
        [1.0 / 2.0f64.sqrt(), 1.0 / 2.0f64.sqrt(), 0.0],
        1e-9
    ));
    // it meets the two sides and the top and the bottom
    let all = r.faces().unwrap();
    let i = all.iter().position(|f| f.same_as(blend)).unwrap();
    let adj = r.face_adjacency().unwrap();
    assert_eq!(adj[i].len(), 4);
    for (n, _) in &adj[i] {
        assert!(all[*n].face_is_planar().unwrap());
    }
}

#[test]
fn projection_gives_the_nearest_place_and_distance_on_a_sphere_a_box_face_and_a_cylinder() {
    sf_kernel::init();
    let s = sf_kernel::sphere(7.0, [0.0; 3]).unwrap();
    let f = &s.faces().unwrap()[0];
    // outside, on the X axis: 14 - 7 away
    let q = f.face_project([14.0, 0.0, 0.0]).unwrap();
    assert!((q.distance - 7.0).abs() < 1e-9 && near(q.point, [7.0, 0.0, 0.0], 1e-9));
    assert!(near(f.face_point_at(q.u, q.v).unwrap(), q.point, 1e-9));
    // inside, in the 3-4-5 direction: the sphere is 7 - 5 = 2 away
    let q = f.face_project([3.0, 4.0, 0.0]).unwrap();
    assert!((q.distance - 2.0).abs() < 1e-9);
    assert!(near(q.point, [4.2, 5.6, 0.0], 1e-9));
    assert!(near(f.face_point_at(q.u, q.v).unwrap(), q.point, 1e-9));

    // the top of a 10 x 20 x 30 box
    let b = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    let top = b
        .faces()
        .unwrap()
        .into_iter()
        .find(|f| {
            let (u, v) = mid(f.face_uv_bounds().unwrap());
            near(f.face_point_at(u, v).unwrap(), [5.0, 10.0, 30.0], 1e-9)
        })
        .unwrap();
    let q = top.face_project([3.0, 4.0, 50.0]).unwrap();
    assert!((q.distance - 20.0).abs() < 1e-9 && near(q.point, [3.0, 4.0, 30.0], 1e-9));
    assert!(near(top.face_point_at(q.u, q.v).unwrap(), q.point, 1e-9));
    // beside the face: the trimmed face ends at x = 10, so the nearest place is the edge
    let q = top.face_project([30.0, 4.0, 30.0]).unwrap();
    assert!((q.distance - 20.0).abs() < 1e-9 && near(q.point, [10.0, 4.0, 30.0], 1e-9));

    // the side of a cylinder of radius 5: a point at (10, 0, 5) is 5 away, at (5, 0, 5)
    let c = sf_kernel::cylinder(5.0, 10.0, [0.0; 3], Z).unwrap();
    let side = &faces_of(&c, SurfaceType::Cylinder)[0];
    let q = side.face_project([-4.0, 3.0, 5.0]).unwrap();
    assert!(q.distance.abs() < 1e-9 && near(q.point, [-4.0, 3.0, 5.0], 1e-9));
    let q = side.face_project([-10.0, 0.0, 5.0]).unwrap();
    assert!((q.distance - 5.0).abs() < 1e-9 && near(q.point, [-5.0, 0.0, 5.0], 1e-9));
    let bd = side.face_uv_bounds().unwrap();
    assert!(
        q.u >= bd[0] - 1e-9 && q.u <= bd[1] + 1e-9,
        "u wrapped into the bounds"
    );
    assert!(near(side.face_point_at(q.u, q.v).unwrap(), q.point, 1e-9));
}

#[test]
fn faces_that_meet_along_edges_are_listed_with_the_shared_edge() {
    sf_kernel::init();
    let b = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    let adj = b.face_adjacency().unwrap();
    let faces = b.faces().unwrap();
    let edges = b.edges().unwrap();
    let normal = |f: &Shape| {
        let (u, v) = mid(f.face_uv_bounds().unwrap());
        f.face_normal_at(u, v).unwrap()
    };
    for (i, list) in adj.iter().enumerate() {
        // four neighbours, none of them the opposite face (normals not opposite) or itself
        assert_eq!(list.len(), 4);
        for &(j, e) in list {
            assert_ne!(i, j);
            assert!(dot(normal(&faces[i]), normal(&faces[j])).abs() < 1e-9);
            // the shared edge is as long as the face sides it is between: 10, 20 or 30
            let len = edges[e].length().unwrap();
            assert!([10.0, 20.0, 30.0].iter().any(|l| (len - l).abs() < 1e-9));
            // and its middle lies on both faces
            let mid = edges[e].centre().unwrap();
            assert!(faces[i].distance_to(mid).unwrap() < 1e-9);
            assert!(faces[j].distance_to(mid).unwrap() < 1e-9);
        }
        // symmetric
        for &(j, e) in list {
            assert!(adj[j].contains(&(i, e)));
        }
    }
    // a cylinder: the side meets each cap along its circle; the seam does not count
    let c = sf_kernel::cylinder(5.0, 10.0, [0.0; 3], Z).unwrap();
    let adj = c.face_adjacency().unwrap();
    let cf = c.faces().unwrap();
    for (i, f) in cf.iter().enumerate() {
        if f.face_is_cylindrical().unwrap() {
            assert_eq!(adj[i].len(), 2);
        } else {
            assert_eq!(adj[i].len(), 1);
            assert!(cf[adj[i][0].0].face_is_cylindrical().unwrap());
        }
    }
    // a sphere has one face that meets only itself
    let s = sf_kernel::sphere(3.0, [0.0; 3]).unwrap();
    assert_eq!(s.face_adjacency().unwrap(), vec![Vec::new()]);
}

#[test]
fn the_face_meshes_carry_parameters_that_give_the_node_back_and_enclose_the_volume() {
    sf_kernel::init();
    let s = sf_kernel::sphere(7.0, [0.0; 3]).unwrap();
    let meshes = s.uv_meshes(None).unwrap();
    assert_eq!(meshes.len(), 1);
    let m = meshes[0].as_ref().expect("the sphere meshes");
    let faces = s.faces().unwrap();
    for n in &m.nodes {
        let p = faces[0].face_point_at(n.u, n.v).unwrap();
        assert!(near(p, n.point, 1e-9), "node {:?} against {p:?}", n.point);
    }
    // wound outwards, so the divergence theorem gives the sphere's volume, less what the
    // chords cut off: at most area x deflection
    let vol: f64 = m
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.nodes[i as usize].point);
            let cr = [
                b[1] * c[2] - b[2] * c[1],
                b[2] * c[0] - b[0] * c[2],
                b[0] * c[1] - b[1] * c[0],
            ];
            dot(a, cr) / 6.0
        })
        .sum();
    let exact = 4.0 / 3.0 * PI * 343.0;
    let slack = 4.0 * PI * 49.0 * sf_kernel::mesh::deflection(&s);
    assert!(
        vol < exact + 1e-6 && exact - vol < slack,
        "{vol} against {exact}"
    );
}
