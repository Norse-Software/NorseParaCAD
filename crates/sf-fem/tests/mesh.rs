//! Mesh checks: volumes, orientation, conformity and the T10 midside nodes, with the expected
//! numbers worked out here independently of the mesher.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{HolePlate, close, face_uses, signed_volume};
use sf_fem::mesh::{TET_EDGES, TetKind, TetMesh, box_tets, grid_tets};

fn every_tet_positive(mesh: &TetMesh) {
    for t in 0..mesh.tet_count() {
        let c = mesh.tet(t);
        let v = signed_volume(
            mesh.nodes[c[0]],
            mesh.nodes[c[1]],
            mesh.nodes[c[2]],
            mesh.nodes[c[3]],
        );
        assert!(v > 0.0, "tetrahedron {t} has volume {v}");
    }
}

fn total_volume(mesh: &TetMesh) -> f64 {
    (0..mesh.tet_count())
        .map(|t| {
            let c = mesh.tet(t);
            signed_volume(
                mesh.nodes[c[0]],
                mesh.nodes[c[1]],
                mesh.nodes[c[2]],
                mesh.nodes[c[3]],
            )
        })
        .sum()
}

#[test]
fn a_box_is_filled_exactly_with_positive_tetrahedra() {
    let (lx, ly, lz) = (2.0, 3.0, 5.0);
    let mesh = box_tets(lx, ly, lz, 3, 4, 5).unwrap();
    assert_eq!(mesh.kind, TetKind::T4);
    assert_eq!(mesh.tet_count(), 6 * 3 * 4 * 5);
    assert_eq!(mesh.nodes.len(), 4 * 5 * 6);
    every_tet_positive(&mesh);
    assert!(close(total_volume(&mesh), lx * ly * lz, 1e-12));
    // every tetrahedron of a Kuhn split of a box has volume box / 6
    let cell = lx / 3.0 * ly / 4.0 * lz / 5.0;
    for t in 0..mesh.tet_count() {
        assert!(close(mesh.tet_signed_volume(t), cell / 6.0, 1e-9));
    }
}

#[test]
fn the_box_mesh_is_conforming_and_its_boundary_is_the_box_surface() {
    let (lx, ly, lz) = (2.0, 3.0, 5.0);
    let mesh = box_tets(lx, ly, lz, 3, 4, 5).unwrap();
    let uses = face_uses(&mesh);
    let on_surface = |p: [f64; 3]| {
        let e = 1e-9;
        p[0].abs() < e
            || (p[0] - lx).abs() < e
            || p[1].abs() < e
            || (p[1] - ly).abs() < e
            || p[2].abs() < e
            || (p[2] - lz).abs() < e
    };
    let mut boundary_area = 0.0;
    for (f, n) in &uses {
        let p: Vec<[f64; 3]> = f.iter().map(|&i| mesh.nodes[i]).collect();
        let centroid = [
            (p[0][0] + p[1][0] + p[2][0]) / 3.0,
            (p[0][1] + p[1][1] + p[2][1]) / 3.0,
            (p[0][2] + p[1][2] + p[2][2]) / 3.0,
        ];
        match n {
            1 => {
                // a face used once must lie on the box surface (all three corners on one side)
                assert!(on_surface(centroid), "face {f:?} used once inside the box");
                let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
                let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
                let c = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                boundary_area += 0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            }
            2 => assert!(
                !on_surface(centroid),
                "face {f:?} on the surface used twice"
            ),
            _ => panic!("face {f:?} used {n} times"),
        }
    }
    assert!(close(
        boundary_area,
        2.0 * (lx * ly + ly * lz + lz * lx),
        1e-12
    ));
    // the library's own boundary faces agree, and their area vectors point outwards
    let faces = mesh.boundary_faces();
    assert_eq!(faces.len(), uses.values().filter(|&&n| n == 1).count());
    for f in &faces {
        let a = mesh.face_area_vector(f);
        let c = mesh.face_centroid(f);
        let centre = [lx / 2.0, ly / 2.0, lz / 2.0];
        let out = (c[0] - centre[0]) * a[0] + (c[1] - centre[1]) * a[1] + (c[2] - centre[2]) * a[2];
        assert!(out > 0.0, "face {f:?} points inwards");
    }
}

#[test]
fn t10_adds_one_shared_node_per_edge_at_its_middle() {
    let (nx, ny, nz) = (3usize, 2usize, 4usize);
    let t4 = box_tets(3.0, 2.0, 4.0, nx, ny, nz).unwrap();
    let t10 = t4.to_t10();
    assert_eq!(t10.kind, TetKind::T10);
    assert_eq!(t10.tet_count(), t4.tet_count());
    // distinct edges of the Kuhn-split grid: axis edges, one diagonal per grid face, one body
    // diagonal per box
    let axis = nx * (ny + 1) * (nz + 1) + (nx + 1) * ny * (nz + 1) + (nx + 1) * (ny + 1) * nz;
    let face_diagonals = nx * ny * (nz + 1) + nx * (ny + 1) * nz + (nx + 1) * ny * nz;
    let body = nx * ny * nz;
    let corners = (nx + 1) * (ny + 1) * (nz + 1);
    assert_eq!(t10.nodes.len(), corners + axis + face_diagonals + body);
    for t in 0..t10.tet_count() {
        let c = t10.tet(t);
        assert_eq!(&c[..4], t4.tet(t), "corners kept in order");
        for (k, [i, j]) in [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]]
            .iter()
            .enumerate()
        {
            let (a, b, m) = (t10.nodes[c[*i]], t10.nodes[c[*j]], t10.nodes[c[4 + k]]);
            for d in 0..3 {
                assert!(
                    (m[d] - 0.5 * (a[d] + b[d])).abs() < 1e-12,
                    "tet {t} edge {k}"
                );
            }
        }
    }
    assert_eq!(TET_EDGES, [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]]);
    // the boundary faces of a T10 mesh carry six nodes: corners, then the midside nodes of the
    // edges corner0-corner1, corner1-corner2, corner2-corner0
    for f in t10.boundary_faces() {
        assert_eq!(f.nodes.len(), 6);
        for k in 0..3 {
            let (a, b) = (t10.nodes[f.nodes[k]], t10.nodes[f.nodes[(k + 1) % 3]]);
            let m = t10.nodes[f.nodes[3 + k]];
            for d in 0..3 {
                assert!((m[d] - 0.5 * (a[d] + b[d])).abs() < 1e-12);
            }
        }
    }
}

#[test]
fn the_grid_mesher_fills_a_sphere_and_drops_the_unused_nodes() {
    let r = 1.0;
    let mesh = grid_tets([-r; 3], [r; 3], 0.1, |p| {
        p[0] * p[0] + p[1] * p[1] + p[2] * p[2] < r * r
    })
    .unwrap();
    every_tet_positive(&mesh);
    // every node is used
    let mut used = vec![false; mesh.nodes.len()];
    for &n in &mesh.conn {
        used[n] = true;
    }
    assert!(used.iter().all(|&u| u));
    // conforming: no face used more than twice
    assert!(face_uses(&mesh).values().all(|&n| n <= 2));
    // the staircase volume is near the sphere's (4/3 pi r^3 = 4.18879)
    let v = total_volume(&mesh);
    let exact = 4.0 / 3.0 * std::f64::consts::PI * r.powi(3);
    assert!((v - exact).abs() / exact < 0.02, "volume {v} vs {exact}");
    // boxes are whole: a multiple of the box volume 0.1^3 / 6 per tetrahedron
    assert!(close(v, mesh.tet_count() as f64 * 0.001 / 6.0, 1e-9));
}

#[test]
fn the_grid_cell_size_is_at_most_h_and_divides_the_box() {
    // 1.0 / 0.3 -> 4 divisions of 0.25 each
    let mesh = grid_tets([0.0; 3], [1.0, 0.5, 0.25], 0.3, |_| true).unwrap();
    assert_eq!(mesh.tet_count(), 6 * 4 * 2);
    assert!(close(total_volume(&mesh), 0.125, 1e-12));
}

#[test]
fn the_hole_plate_mesh_is_conforming_and_has_the_polygon_volume() {
    let plate = HolePlate {
        a: 5.0,
        s: 50.0,
        half_length: 100.0,
        half_thickness: 0.5,
        n_arc: 6,
        n_radial: 8,
        n_x: 5,
        n_z: 2,
        ratio: 1.3,
    };
    let mesh = plate.mesh();
    every_tet_positive(&mesh);
    let uses = face_uses(&mesh);
    assert!(uses.values().all(|&n| n <= 2), "a face is used three times");
    let v = total_volume(&mesh);
    let polygon = plate.polygon_area() * plate.half_thickness;
    assert!(close(v, polygon, 1e-12), "volume {v} vs polygon {polygon}");
    // and the polygon is within its chord error of the true quarter with a round hole
    let exact = (plate.half_length * plate.s - std::f64::consts::PI * 25.0 / 4.0) * 0.5;
    let n = 12.0;
    let chord_error = (std::f64::consts::PI / 4.0
        - n * 0.5 * (std::f64::consts::FRAC_PI_2 / n).sin())
        * 25.0
        * 0.5;
    assert!(((v - exact) - chord_error).abs() < 1e-9 * exact);
    // a conforming mesh of a solid with 6 boundary pieces: the boundary faces are closed: every
    // boundary edge is used by exactly two boundary faces
    let mut edges = std::collections::HashMap::new();
    for (f, n) in &uses {
        if *n == 1 {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[0], f[2])] {
                *edges.entry((a, b)).or_insert(0) += 1;
            }
        }
    }
    assert!(
        edges.values().all(|&n| n == 2),
        "the boundary is not closed"
    );
    // after T10 and snapping the hole's midside nodes, every node that should lie on the
    // circle does
    let mut t10 = mesh.to_t10();
    plate.snap_to_hole(&mut t10);
    let inside = t10
        .nodes
        .iter()
        .filter(|p| (p[0] * p[0] + p[1] * p[1]).sqrt() < 5.0 - 1e-9)
        .count();
    assert_eq!(inside, 0);
}
