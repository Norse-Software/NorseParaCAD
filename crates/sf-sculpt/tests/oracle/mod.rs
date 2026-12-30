#![allow(dead_code)]
//! Independent mesh oracles for the sculpt tests: closed and oriented surface, enclosed volume,
//! and triangle pairs that cross each other by the separating-axis test. Written here from the
//! geometry, not taken from the engine (which tests edges against triangles).

use std::collections::HashMap;

pub type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// Every edge is used by exactly two triangles, once in each direction.
pub fn closed_and_oriented(tris: &[[usize; 3]]) -> bool {
    let mut uses: HashMap<(usize, usize), i32> = HashMap::new();
    for t in tris {
        for k in 0..3 {
            *uses.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    !tris.is_empty()
        && uses
            .iter()
            .all(|(&(a, b), &n)| n == 1 && uses.get(&(b, a)) == Some(&1))
}

/// Volume enclosed by the triangles (divergence theorem), positive for outward winding.
pub fn volume(points: &[V3], tris: &[[usize; 3]]) -> f64 {
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| points[i]);
            dot(a, cross(b, c))
        })
        .sum::<f64>()
        / 6.0
}

pub fn area(points: &[V3], tris: &[[usize; 3]]) -> f64 {
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| points[i]);
            0.5 * len(cross(sub(b, a), sub(c, a)))
        })
        .sum()
}

/// Whether two triangles share more than a boundary point, by the separating-axis theorem with
/// strict inequalities. Not in one plane: each must have corners strictly on both sides of the
/// other's plane, and along each of the nine edge-edge directions their spans must overlap by
/// more than `eps`. In one plane (two neighbours folded flat onto each other): the spans along
/// the six in-plane edge normals must overlap by more than `eps`. Triangles that only touch (a
/// shared corner, a shared edge with the surface bent there, a corner resting on the other) do
/// not count.
pub fn triangles_overlap(a: [V3; 3], b: [V3; 3], eps: f64) -> bool {
    let ea = [sub(a[1], a[0]), sub(a[2], a[1]), sub(a[0], a[2])];
    let eb = [sub(b[1], b[0]), sub(b[2], b[1]), sub(b[0], b[2])];
    let size = ea.iter().chain(&eb).map(|e| len(*e)).fold(0.0, f64::max);
    let unit = |v: V3| {
        let l = len(v);
        (l > 1e-12 * size * size.max(1e-300)).then(|| [v[0] / l, v[1] / l, v[2] / l])
    };
    let (Some(na), Some(nb)) = (unit(cross(ea[0], ea[1])), unit(cross(eb[0], eb[1]))) else {
        // a triangle without area crosses nothing
        return false;
    };
    let side = |n: V3, origin: V3, t: &[V3; 3]| t.map(|q| dot(sub(q, origin), n));
    let (db, da) = (side(na, a[0], &b), side(nb, b[0], &a));
    let flat = |d: [f64; 3]| d.iter().all(|x| x.abs() <= eps);
    let straddles = |d: [f64; 3]| d.iter().any(|x| *x < -eps) && d.iter().any(|x| *x > eps);
    let overlap = |axis: V3| {
        let span = |t: &[V3; 3]| {
            let p = t.map(|q| dot(q, axis));
            (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]))
        };
        let (a0, a1) = span(&a);
        let (b0, b1) = span(&b);
        a1.min(b1) - a0.max(b0) > eps
    };
    if flat(db) && flat(da) {
        return ea
            .iter()
            .map(|e| cross(na, *e))
            .chain(eb.iter().map(|e| cross(nb, *e)))
            .filter_map(unit)
            .all(overlap);
    }
    if !(straddles(db) && straddles(da)) {
        return false;
    }
    ea.iter()
        .flat_map(|x| eb.iter().map(move |y| cross(*x, *y)))
        .filter_map(unit)
        .all(overlap)
}

/// The number of triangle pairs that cross each other (see [`triangles_overlap`]), with a
/// tolerance of a billionth of the mesh's size.
pub fn crossing_pairs(points: &[V3], tris: &[[usize; 3]]) -> usize {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let eps = 1e-9 * len(sub(hi, lo)).max(1.0);
    let boxes: Vec<(V3, V3)> = tris
        .iter()
        .map(|t| {
            let c = t.map(|i| points[i]);
            let mut l = c[0];
            let mut h = c[0];
            for p in &c[1..] {
                for k in 0..3 {
                    l[k] = l[k].min(p[k]);
                    h[k] = h[k].max(p[k]);
                }
            }
            (l, h)
        })
        .collect();
    let mut order: Vec<usize> = (0..tris.len()).collect();
    order.sort_by(|&x, &y| boxes[x].0[0].total_cmp(&boxes[y].0[0]));
    let mut n = 0;
    for (i, &x) in order.iter().enumerate() {
        for &y in &order[i + 1..] {
            if boxes[y].0[0] > boxes[x].1[0] {
                break;
            }
            if (1..3).any(|k| boxes[y].0[k] > boxes[x].1[k] || boxes[x].0[k] > boxes[y].1[k]) {
                continue;
            }
            if triangles_overlap(tris[x].map(|i| points[i]), tris[y].map(|i| points[i]), eps) {
                n += 1;
            }
        }
    }
    n
}

/// The oracle checked on itself: crossing triangles, a shared corner, a shared edge bent, a
/// shared edge folded flat, parallel planes apart.
pub fn self_check() {
    let t = |a: V3, b: V3, c: V3| [a, b, c];
    let eps = 1e-9;
    let flat = t([0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]);
    // a triangle standing through the middle of `flat`
    let through = t([0.5, 0.5, -1.0], [0.5, 0.5, 1.0], [1.5, -1.0, 0.0]);
    assert!(triangles_overlap(flat, through, eps), "crossing");
    // the same one lifted clear above
    let above = t([0.5, 0.5, 0.5], [0.5, 0.5, 2.0], [1.5, -1.0, 1.5]);
    assert!(!triangles_overlap(flat, above, eps), "apart");
    // a shared corner, bent up
    let corner = t([0.0, 0.0, 0.0], [-1.0, 0.0, 1.0], [0.0, -1.0, 1.0]);
    assert!(
        !triangles_overlap(flat, corner, eps),
        "a shared corner only"
    );
    // a shared edge, bent up at 90 degrees
    let hinge = t([2.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 1.0]);
    assert!(!triangles_overlap(flat, hinge, eps), "a shared edge only");
    // a shared edge, folded flat back onto `flat`
    let folded = t([2.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.5, 1.0, 0.0]);
    assert!(triangles_overlap(flat, folded, eps), "folded onto itself");
    // a shared edge, flat and on the other side (a plane cut in two)
    let beside = t([2.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, -1.0, 0.0]);
    assert!(
        !triangles_overlap(flat, beside, eps),
        "two halves of a plane"
    );
    // a shared corner, the opposite edge through the middle of `flat`
    let pierce = t([0.0, 0.0, 0.0], [0.5, 0.5, 1.0], [0.5, 0.5, -1.0]);
    assert!(
        triangles_overlap(flat, pierce, eps),
        "a shared corner and crossing"
    );
    // a corner resting on the middle of `flat`
    let resting = t([0.5, 0.5, 0.0], [1.0, 1.0, 1.0], [0.2, 1.0, 1.0]);
    assert!(
        !triangles_overlap(flat, resting, eps),
        "a corner resting on it"
    );
}
