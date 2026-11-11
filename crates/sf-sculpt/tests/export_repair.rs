//! Repair helpers (F14.6): weld, flip winding, drop degenerate triangles.

#![allow(clippy::needless_range_loop)]

mod export_common;

use export_common::*;
use sf_sculpt::export::{Mesh, drop_degenerate, fix_winding, health, weld_vertices};

#[test]
fn weld_merges_duplicates_and_keeps_the_shape() {
    let loose = unwelded(&cuboid([0.0; 3], [2.0, 3.0, 4.0], false));
    assert_eq!(loose.points.len(), 36);
    let w = weld_vertices(&loose, 1e-6);
    assert_eq!(w.points.len(), 8);
    assert_eq!(w.triangles.len(), 12);
    assert!(w.check_indices().is_ok());
    // each triangle still has the same corner coordinates
    for t in 0..12 {
        assert_eq!(w.corners(t), loose.corners(t));
    }
    let h = health(&w, 1e-6);
    assert_eq!(h.duplicate_vertices, 0);
    assert!(h.watertight && close(h.volume, 24.0));
}

#[test]
fn weld_tolerance_decides_what_merges() {
    let m = Mesh::new(
        vec![
            [0.0, 0.0, 0.0],
            [0.0005, 0.0, 0.0],
            [5.0, 0.0, 0.0],
            [5.0, 0.0, 0.002],
        ],
        vec![[0, 2, 3], [1, 2, 3]],
    );
    assert_eq!(weld_vertices(&m, 0.001).points.len(), 3);
    assert_eq!(weld_vertices(&m, 0.0001).points.len(), 4);
    assert_eq!(weld_vertices(&m, 0.01).points.len(), 2);
    // the merged points go to the first of the group
    let w = weld_vertices(&m, 0.001);
    assert_eq!(w.points[0], [0.0, 0.0, 0.0]);
    assert_eq!(w.triangles, vec![[0, 1, 2], [0, 1, 2]]);
}

#[test]
fn weld_finds_neighbours_across_grid_cell_borders() {
    // 0.0009999 and 0.0010001 fall in different cells of size 0.001 but are 2e-7 apart
    let m = Mesh::new(vec![[0.0009999, 0.0, 0.0], [0.0010001, 0.0, 0.0]], vec![]);
    assert_eq!(weld_vertices(&m, 0.001).points.len(), 1);
    // and negative coordinates
    let m = Mesh::new(vec![[-0.0009999, 0.0, 0.0], [-0.0010001, 0.0, 0.0]], vec![]);
    assert_eq!(weld_vertices(&m, 0.001).points.len(), 1);
}

#[test]
fn fix_winding_repairs_single_flipped_triangles() {
    let mut m = cuboid([0.0; 3], [2.0, 3.0, 4.0], false);
    for t in [0usize, 5, 9] {
        let [a, b, c] = m.triangles[t];
        m.triangles[t] = [a, c, b];
    }
    assert!(!health(&m, 1e-6).consistent_winding);
    let f = fix_winding(&m, 1e-6);
    let h = health(&f, 1e-6);
    assert!(h.consistent_winding && h.outward && h.watertight);
    assert!(close(h.volume, 24.0));
    assert_eq!(f.points, m.points, "points are untouched");
    // exactly the three wrong triangles changed
    let changed = (0..12)
        .filter(|&t| f.triangles[t] != m.triangles[t])
        .count();
    assert_eq!(changed, 3);
}

#[test]
fn fix_winding_turns_an_inside_out_box_outwards() {
    let m = cuboid([0.0; 3], [2.0, 3.0, 4.0], true);
    let f = fix_winding(&m, 1e-6);
    let h = health(&f, 1e-6);
    assert!(h.outward && close(h.volume, 24.0));
}

#[test]
fn fix_winding_works_on_unwelded_meshes_and_several_pieces() {
    let a = cuboid([0.0; 3], [1.0; 3], false);
    let mut b = cuboid([5.0, 0.0, 0.0], [7.0, 3.0, 1.0], false);
    let [x, y, z] = b.triangles[2];
    b.triangles[2] = [x, z, y];
    let both = unwelded(&merge(&a, &b));
    let f = fix_winding(&both, 1e-6);
    let h = health(&f, 1e-6);
    assert_eq!(h.shells, 2);
    assert!(h.consistent_winding && h.outward);
    assert!(close(h.volume, 1.0 + 6.0));
}

#[test]
fn fix_winding_leaves_a_correct_hollow_box_alone() {
    let m = merge(
        &cuboid([0.0; 3], [10.0; 3], false),
        &cuboid([1.0; 3], [9.0; 3], true),
    );
    let f = fix_winding(&m, 1e-6);
    assert_eq!(f.triangles, m.triangles);
    assert!(close(health(&f, 1e-6).volume, 1000.0 - 512.0));
}

#[test]
fn drop_degenerate_removes_only_the_flat_triangles() {
    let mut m = cuboid([0.0; 3], [2.0; 3], false);
    m.points.push([1.0, 0.0, 0.0]); // 8, on the edge 0-1
    m.points.push([0.0, 0.0, 0.0005]); // 9
    m.triangles.push([0, 1, 1]); // repeated index
    m.triangles.push([0, 8, 1]); // collinear
    m.triangles.push([0, 1, 9]); // sliver: base 2, height 0.0005, area 0.0005
    let d = drop_degenerate(&m, 1e-9);
    assert_eq!(d.triangles.len(), 13, "the sliver has area, so it stays");
    assert_eq!(d.triangles[..12], m.triangles[..12]);
    assert_eq!(d.triangles[12], [0, 1, 9]);
    // a larger area threshold takes the sliver too
    assert_eq!(drop_degenerate(&m, 0.001).triangles.len(), 12);
    assert_eq!(drop_degenerate(&m, 0.0001).triangles.len(), 13);
    assert_eq!(d.points, m.points);
}

#[test]
fn repair_chain_turns_a_triangle_soup_into_a_printable_box() {
    // soup: unwelded, two flipped triangles, one degenerate
    let mut soup = unwelded(&cuboid([0.0; 3], [2.0; 3], false));
    for t in [1usize, 7] {
        let [a, b, c] = soup.triangles[t];
        soup.triangles[t] = [a, c, b];
    }
    let p = soup.points.len() as u32;
    soup.points
        .extend([[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
    soup.triangles.push([p, p + 1, p + 2]);
    assert!(!health(&soup, 1e-6).printable());
    let fixed = drop_degenerate(&fix_winding(&weld_vertices(&soup, 1e-6), 1e-6), 1e-9);
    let h = health(&fixed, 1e-6);
    assert!(h.printable(), "{h:?}");
    assert!(close(h.volume, 8.0));
}
