//! Mesh health report (F14.6). Expected values are worked out by hand in each test.

#![allow(clippy::needless_range_loop)]

mod export_common;

use export_common::*;
use sf_sculpt::export::{Mesh, health};

const TOL: f64 = 1e-6;

#[test]
fn closed_box_reports_hand_computed_numbers() {
    // 2 x 3 x 4: volume 24, area 2 (6 + 8 + 12) = 52
    let m = cuboid([1.0, 1.0, 1.0], [3.0, 4.0, 5.0], false);
    let h = health(&m, TOL);
    assert_eq!((h.vertex_count, h.triangle_count), (8, 12));
    assert!(h.watertight && h.consistent_winding && h.outward);
    assert_eq!(
        (h.boundary_edges, h.non_manifold_edges, h.inconsistent_edges),
        (0, 0, 0)
    );
    assert!(close(h.volume, 24.0), "volume {}", h.volume);
    assert!(close(h.area, 52.0), "area {}", h.area);
    assert_eq!(h.bbox, Some(([1.0, 1.0, 1.0], [3.0, 4.0, 5.0])));
    assert_eq!(h.shells, 1);
    assert_eq!(h.duplicate_vertices, 0);
    assert!(h.degenerate_triangles.is_empty());
    assert_eq!(h.self_intersections, 0);
    assert!(h.printable());
}

#[test]
fn tetrahedron_volume_and_area() {
    let m = Mesh::new(
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
    );
    let h = health(&m, TOL);
    assert!(close(h.volume, 1.0 / 6.0));
    // three right triangles of 1/2 and one equilateral of side sqrt 2: sqrt(3) / 2
    assert!(close(h.area, 1.5 + 3f64.sqrt() / 2.0), "area {}", h.area);
    assert!(h.watertight && h.outward);
}

#[test]
fn duplicate_vertices_are_counted_but_do_not_open_the_mesh() {
    let m = unwelded(&cuboid([0.0; 3], [2.0; 3], false)); // 36 points, 8 distinct
    let h = health(&m, TOL);
    assert_eq!(h.vertex_count, 36);
    assert_eq!(h.duplicate_vertices, 28);
    assert!(h.watertight, "welded topology is closed");
    assert!(close(h.volume, 8.0));
    assert_eq!(h.shells, 1);
}

#[test]
fn points_just_outside_the_tolerance_are_not_duplicates() {
    let mut m = cuboid([0.0; 3], [2.0; 3], false);
    m.points.push([0.0005, 0.0, 0.0]); // near point 0, unused
    assert_eq!(health(&m, 0.001).duplicate_vertices, 1);
    assert_eq!(health(&m, 0.0001).duplicate_vertices, 0);
}

#[test]
fn inside_out_box_is_closed_and_consistent_but_not_outward() {
    let h = health(&cuboid([0.0; 3], [2.0, 3.0, 4.0], true), TOL);
    assert!(h.watertight && h.consistent_winding);
    assert!(!h.outward);
    assert!(close(h.volume, -24.0));
    assert!(!h.printable());
}

#[test]
fn one_flipped_triangle_gives_inconsistent_winding() {
    let mut m = cuboid([0.0; 3], [2.0; 3], false);
    let t = m.triangles[3];
    m.triangles[3] = [t[0], t[2], t[1]];
    let h = health(&m, TOL);
    assert_eq!(
        h.inconsistent_edges, 3,
        "all three edges of the flipped triangle"
    );
    assert!(!h.consistent_winding && !h.outward);
    assert!(h.watertight, "every edge still has two triangles");
}

#[test]
fn missing_triangles_leave_boundary_edges() {
    let mut m = cuboid([0.0; 3], [2.0; 3], false);
    m.triangles.pop();
    m.triangles.pop(); // the two triangles of one face: a square hole of 4 edges
    let h = health(&m, TOL);
    assert_eq!(h.boundary_edges, 4);
    assert!(!h.watertight);
    assert!(!h.printable());
}

#[test]
fn three_triangles_on_one_edge_are_non_manifold() {
    let m = Mesh::new(
        vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        vec![[0, 1, 2], [0, 3, 1], [0, 1, 4]],
    );
    let h = health(&m, TOL);
    assert_eq!(h.non_manifold_edges, 1);
    assert!(!h.watertight);
}

#[test]
fn separate_boxes_are_separate_shells_and_volumes_add() {
    let a = cuboid([0.0; 3], [1.0; 3], false);
    let b = cuboid([5.0, 0.0, 0.0], [7.0, 3.0, 1.0], false);
    let h = health(&merge(&a, &b), TOL);
    assert_eq!(h.shells, 2);
    assert!(close(h.volume, 1.0 + 6.0));
    assert_eq!(h.self_intersections, 0);
    assert!(h.watertight && h.outward);
}

#[test]
fn boxes_that_share_only_a_corner_vertex_are_two_shells_without_crossings() {
    // second box touches the first at the point (1,1,1) but has its own point there
    let a = cuboid([0.0; 3], [1.0; 3], false);
    let b = cuboid([1.0; 3], [2.0; 3], false);
    let h = health(&merge(&a, &b), TOL);
    assert_eq!(h.duplicate_vertices, 1);
    assert_eq!(h.shells, 1, "welded, they meet in one point");
    assert_eq!(h.self_intersections, 0);
}

#[test]
fn overlapping_boxes_cross_and_a_pierced_triangle_counts_once() {
    let a = cuboid([0.0; 3], [2.0; 3], false);
    let b = cuboid([1.0; 3], [3.0; 3], false);
    let h = health(&merge(&a, &b), TOL);
    assert!(h.self_intersections > 0);
    assert!(!h.printable());

    // exactly one pair: a horizontal triangle and a vertical one that pierces it
    let m = Mesh::new(
        vec![
            [-2.0, -2.0, 0.0],
            [4.0, -2.0, 0.0],
            [0.0, 4.0, 0.0],
            [0.0, 0.0, -1.0],
            [1.0, 0.0, -1.0],
            [0.0, 0.0, 1.0],
        ],
        vec![[0, 1, 2], [3, 4, 5]],
    );
    assert_eq!(health(&m, TOL).self_intersections, 1);
}

#[test]
fn triangles_that_only_touch_are_not_crossings() {
    // the second triangle ends exactly on the plane of the first, inside it
    let m = Mesh::new(
        vec![
            [-2.0, -2.0, 0.0],
            [4.0, -2.0, 0.0],
            [0.0, 4.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 0.0],
        ],
        vec![[0, 1, 2], [3, 4, 5]],
    );
    assert_eq!(health(&m, TOL).self_intersections, 0);
    // and one that stays clear above the plane
    let mut far = m.clone();
    far.points[5] = [0.0, 0.0, 0.5];
    assert_eq!(health(&far, TOL).self_intersections, 0);
}

#[test]
fn degenerate_triangles_are_listed_and_do_not_break_the_edge_tests() {
    let mut m = cuboid([0.0; 3], [2.0; 3], false);
    m.points.push([1.0, 0.0, 0.0]); // 8: on the edge 0-1
    m.triangles.push([0, 1, 1]); // 12: repeated index
    m.triangles.push([0, 8, 1]); // 13: three points on one line
    let h = health(&m, TOL);
    assert_eq!(h.degenerate_triangles, vec![12, 13]);
    assert!(h.watertight, "the box itself is still closed");
    assert!(!h.printable());
}

#[test]
fn empty_mesh_is_not_watertight() {
    let h = health(&Mesh::default(), TOL);
    assert!(!h.watertight);
    assert_eq!((h.shells, h.triangle_count), (0, 0));
    assert_eq!(h.bbox, None);
}

#[test]
fn a_sliver_below_the_tolerance_area_is_degenerate() {
    // base 1 mm, height 1e-6 mm: area 5e-7, under tol^2 = 1e-6 for a tolerance of 1e-3
    let m = Mesh::new(
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.5, 1e-6, 0.0]],
        vec![[0, 1, 2]],
    );
    assert_eq!(health(&m, 1e-3).degenerate_triangles, vec![0]);
    // with a much finer tolerance the same triangle is a real (thin) one
    assert!(health(&m, 1e-9).degenerate_triangles.is_empty());
}

#[test]
fn triangles_that_share_a_corner_are_never_compared() {
    // documented limit: the thin triangle B shares the point 0 with A, and its far edge
    // pierces A at (1, 1, 0), but pairs with a common point are skipped
    let m = Mesh::new(
        vec![
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [1.0, 1.0, 2.0],
            [1.0, 1.0, -2.0],
        ],
        vec![[0, 1, 2], [0, 3, 4]],
    );
    assert_eq!(health(&m, TOL).self_intersections, 0);
    // the same pair without the shared point is counted
    let mut apart = m.clone();
    apart.points.push([-0.5, -0.5, 0.0]);
    apart.triangles[1] = [5, 3, 4];
    assert_eq!(health(&apart, TOL).self_intersections, 1);
}
