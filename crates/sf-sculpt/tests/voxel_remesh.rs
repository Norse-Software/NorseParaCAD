#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Voxel remesh (feature 6.14, BUG-12 4.2): the surface made from a grid of voxels over the volume
//! a skin encloses. Checked against closed forms worked out here: the volume of a union of boxes
//! (inclusion and exclusion), the signed distance to a union of boxes (the smaller of the box
//! distances), the volume of a ball; and the mesh oracles of `oracle` (closed, oriented, no
//! crossing triangles).

mod oracle;

use sf_sculpt::remesh::voxel::{MAX_CELLS, voxel_surface};

type V3 = [f64; 3];

/// A closed box from `lo` to `hi` as 12 triangles wound outwards, its points numbered from `base`.
fn cube(lo: V3, hi: V3, base: u32) -> (Vec<V3>, Vec<[u32; 3]>) {
    let p: Vec<V3> = (0..8)
        .map(|c| {
            [
                if c & 1 == 0 { lo[0] } else { hi[0] },
                if c & 2 == 0 { lo[1] } else { hi[1] },
                if c & 4 == 0 { lo[2] } else { hi[2] },
            ]
        })
        .collect();
    let quads = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let mut t = Vec::new();
    for q in quads {
        t.push([q[0] + base, q[1] + base, q[2] + base]);
        t.push([q[0] + base, q[2] + base, q[3] + base]);
    }
    (p, t)
}

/// Two boxes as one list of points and triangles (two shells that overlap).
fn two_boxes(a: (V3, V3), b: (V3, V3)) -> (Vec<V3>, Vec<[u32; 3]>) {
    let (mut p, mut t) = cube(a.0, a.1, 0);
    let (p2, t2) = cube(b.0, b.1, 8);
    p.extend(p2);
    t.extend(t2);
    (p, t)
}

fn usize_tris(t: &[[u32; 3]]) -> Vec<[usize; 3]> {
    t.iter().map(|x| x.map(|i| i as usize)).collect()
}

fn box_volume(b: (V3, V3)) -> f64 {
    (0..3).map(|d| (b.1[d] - b.0[d]).max(0.0)).product()
}

/// The signed distance from `p` to a box (negative inside).
fn box_sdf(p: V3, b: (V3, V3)) -> f64 {
    let q: V3 = std::array::from_fn(|d| {
        let c = 0.5 * (b.0[d] + b.1[d]);
        let e = 0.5 * (b.1[d] - b.0[d]);
        (p[d] - c).abs() - e
    });
    let outside = q.iter().map(|v| v.max(0.0).powi(2)).sum::<f64>().sqrt();
    let inside = q[0].max(q[1]).max(q[2]).min(0.0);
    outside + inside
}

fn longest_edge(p: &[V3], t: &[[u32; 3]]) -> f64 {
    t.iter()
        .flat_map(|x| (0..3).map(move |k| (x[k], x[(k + 1) % 3])))
        .map(|(a, b)| {
            let (a, b) = (p[a as usize], p[b as usize]);
            (0..3).map(|d| (a[d] - b[d]).powi(2)).sum::<f64>().sqrt()
        })
        .fold(0.0, f64::max)
}

const A: (V3, V3) = ([0.0, 0.0, 0.0], [60.0, 20.0, 20.0]);
const B: (V3, V3) = ([40.0, -10.0, 5.0], [55.0, 40.0, 15.0]);

#[test]
fn two_overlapping_boxes_become_one_closed_surface_of_their_union() {
    let (p, t) = two_boxes(A, B);
    let s = voxel_surface(&p, &t, 60).unwrap();
    // 60 voxels along the longest side (60 mm in x, 50 in y): 1 mm
    assert!((s.voxel - 1.0).abs() < 1e-12, "{}", s.voxel);
    let tris = usize_tris(&s.triangles);
    assert!(oracle::closed_and_oriented(&tris), "not closed");
    // the union, not the sum: the walls inside are gone
    let inter = (
        [40.0, 0.0, 5.0],   // max of the lows
        [55.0, 20.0, 15.0], // min of the highs
    );
    let union = box_volume(A) + box_volume(B) - box_volume(inter);
    let sum = box_volume(A) + box_volume(B);
    let v = oracle::volume(&s.points, &tris);
    // the corners and edges of a box are rounded by about a voxel: well under 2 % here
    assert!(
        (v - union).abs() < 0.02 * union,
        "volume {v}, union {union}, sum {sum}"
    );
    // every point lies on the outer surface of the union (the smaller of the two distances),
    // within a voxel: no point is left on a wall inside
    for q in &s.points {
        let d = box_sdf(*q, A).min(box_sdf(*q, B));
        assert!(d.abs() <= s.voxel, "{q:?} is {d} from the union's surface");
    }
    assert_eq!(oracle::crossing_pairs(&s.points, &tris), 0);
}

#[test]
fn the_new_surface_is_even_no_edge_longer_than_the_body_diagonal_of_two_voxels() {
    let (p, t) = two_boxes(A, B);
    let s = voxel_surface(&p, &t, 30).unwrap();
    let longest = longest_edge(&s.points, &s.triangles);
    // a point lies on an edge of the voxel grid and a triangle within one tetrahedron of a
    // voxel (longest edge sqrt(3) voxels); the sliding may stretch an edge, but not to twice that
    assert!(
        longest <= 2.0 * 3f64.sqrt() * s.voxel,
        "longest {longest}, voxel {}",
        s.voxel
    );
    // and no triangle of no size: the places on an edge are kept off its ends
    let shortest = s
        .triangles
        .iter()
        .map(|x| {
            let [a, b, c] = x.map(|i| s.points[i as usize]);
            let u: V3 = std::array::from_fn(|d| b[d] - a[d]);
            let v: V3 = std::array::from_fn(|d| c[d] - a[d]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
        })
        .fold(f64::MAX, f64::min);
    assert!(shortest > 0.0, "a triangle has no area");
}

/// A ball of radius `r` as a closed, outward mesh (latitude and longitude rings).
fn ball(r: f64, rings: usize, turns: usize) -> (Vec<V3>, Vec<[u32; 3]>) {
    let mut p = vec![[0.0, 0.0, -r]];
    for i in 1..rings {
        let th = std::f64::consts::PI * i as f64 / rings as f64;
        for j in 0..turns {
            let ph = 2.0 * std::f64::consts::PI * j as f64 / turns as f64;
            p.push([
                r * th.sin() * ph.cos(),
                r * th.sin() * ph.sin(),
                -r * th.cos(),
            ]);
        }
    }
    p.push([0.0, 0.0, r]);
    let top = (p.len() - 1) as u32;
    let at = |i: usize, j: usize| (1 + (i - 1) * turns + j % turns) as u32;
    let mut t = Vec::new();
    for j in 0..turns {
        t.push([0, at(1, j + 1), at(1, j)]);
        t.push([top, at(rings - 1, j), at(rings - 1, j + 1)]);
    }
    for i in 1..rings - 1 {
        for j in 0..turns {
            t.push([at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
            t.push([at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
        }
    }
    (p, t)
}

#[test]
fn a_ball_stays_a_ball_of_the_same_size() {
    let r = 20.0;
    let (p, t) = ball(r, 48, 96);
    let tris_in = usize_tris(&t);
    assert!(oracle::closed_and_oriented(&tris_in));
    let v_in = oracle::volume(&p, &tris_in);
    let s = voxel_surface(&p, &t, 40).unwrap();
    let tris = usize_tris(&s.triangles);
    assert!(oracle::closed_and_oriented(&tris));
    // the volume of the input mesh (worked out by the oracle), within 3 %
    let v = oracle::volume(&s.points, &tris);
    assert!((v - v_in).abs() < 0.03 * v_in, "{v} against {v_in}");
    for q in &s.points {
        let d = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
        assert!((d - r).abs() < s.voxel, "{q:?} at {d}");
    }
}

#[test]
fn a_box_inside_another_leaves_no_inner_shell() {
    // a small box wholly inside a big one: the union is the big one, one shell
    let (p, t) = two_boxes(
        ([0.0; 3], [40.0, 40.0, 40.0]),
        ([10.0; 3], [20.0, 20.0, 20.0]),
    );
    let s = voxel_surface(&p, &t, 40).unwrap();
    for q in &s.points {
        let d = box_sdf(*q, ([0.0; 3], [40.0, 40.0, 40.0]));
        assert!(d.abs() <= s.voxel, "{q:?}: a point of an inner shell");
    }
    let v = oracle::volume(&s.points, &usize_tris(&s.triangles));
    assert!((v - 64_000.0).abs() < 0.03 * 64_000.0, "{v}");
}

#[test]
fn nothing_to_enclose_and_too_many_voxels_are_answered() {
    assert!(voxel_surface(&[], &[], 20).is_none());
    // a flat sheet encloses nothing
    let p = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
    assert!(voxel_surface(&p, &[[0, 1, 2]], 20).is_none());
    // more voxels than the most are the most
    let (p, t) = cube([0.0; 3], [10.0; 3], 0);
    let s = voxel_surface(&p, &t, 10 * MAX_CELLS).unwrap();
    assert!((s.voxel - 10.0 / f64::from(MAX_CELLS)).abs() < 1e-12);
}
