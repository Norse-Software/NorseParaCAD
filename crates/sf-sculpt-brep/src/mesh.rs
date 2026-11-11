//! The skin's grid on a B-rep: the mesh of every face, welded into one, refined until no edge
//! is longer than the resolution.
//!
//! The faces are meshed by the kernel (so trimmed faces, holes and curved boundaries are
//! right); the nodes that lie at the same place (the two sides of an edge, a seam, a pole) are
//! welded into one point that remembers its parameters on every face it belongs to. Refining
//! then splits the long edges at their middle, by the parameters of each face, so the point
//! lies on the real surface and is shared by the faces on both sides.

use crate::{BrepError, V3};
use sf_kernel::Shape;
use std::collections::HashMap;

/// A place on a face in the face's own (not normalised) parameters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Raw {
    pub slot: usize,
    pub u: f64,
    pub v: f64,
}

/// What the mesher needs to know of a face.
pub(crate) struct FaceGeo<'a> {
    pub shape: &'a Shape,
    pub bounds: [f64; 4],
    /// Curved faces own the points on their edges (a flat face's boundary is the curved
    /// face's curve, not the other way round).
    pub curved: bool,
}

pub(crate) struct Grid {
    /// The places of each point, the owning face first.
    pub places: Vec<Vec<Raw>>,
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Clone, Copy)]
struct Tri {
    slot: usize,
    v: [usize; 3],
    uv: [[f64; 2]; 3],
}

fn dist(a: V3, b: V3) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

fn same_place(a: Raw, b: Raw, geo: &[FaceGeo]) -> bool {
    if a.slot != b.slot {
        return false;
    }
    let bd = geo[a.slot].bounds;
    let (du, dv) = ((bd[1] - bd[0]).abs(), (bd[3] - bd[2]).abs());
    (a.u - b.u).abs() <= 1e-9 * du.max(1e-300) && (a.v - b.v).abs() <= 1e-9 * dv.max(1e-300)
}

fn add_place(list: &mut Vec<Raw>, r: Raw, geo: &[FaceGeo]) {
    if !list.iter().any(|&e| same_place(e, r, geo)) {
        list.push(r);
    }
}

/// Order the places of a point: curved faces first, then by face number.
fn sort_places(list: &mut [Raw], geo: &[FaceGeo]) {
    list.sort_by_key(|r| (!geo[r.slot].curved, r.slot));
}

fn place_point(list: &[Raw], geo: &[FaceGeo]) -> Result<V3, BrepError> {
    let r = list[0];
    Ok(geo[r.slot].shape.face_point_at(r.u, r.v)?)
}

/// Points welded by position: a hash of cells as wide as the tolerance, with the neighbours
/// looked at too.
struct Welder {
    tol: f64,
    cells: HashMap<[i64; 3], Vec<usize>>,
    points: Vec<V3>,
}

impl Welder {
    fn cell(&self, p: V3) -> [i64; 3] {
        p.map(|c| (c / self.tol).floor() as i64)
    }

    fn find_or_add(&mut self, p: V3) -> usize {
        let c = self.cell(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(list) = self.cells.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                        for &i in list {
                            if dist(self.points[i], p) <= self.tol {
                                return i;
                            }
                        }
                    }
                }
            }
        }
        self.points.push(p);
        self.cells.entry(c).or_default().push(self.points.len() - 1);
        self.points.len() - 1
    }
}

pub(crate) fn build_grid(
    shape: &Shape,
    geo: &[FaceGeo],
    resolution: f64,
    diagonal: f64,
) -> Result<Grid, BrepError> {
    let meshes = shape.uv_meshes(Some(resolution / 8.0))?;
    let mut welder = Welder {
        tol: 1e-6 * diagonal.max(1e-9),
        cells: HashMap::new(),
        points: Vec::new(),
    };
    let mut places: Vec<Vec<Raw>> = Vec::new();
    let mut tris: Vec<Tri> = Vec::new();
    for (slot, mesh) in meshes.iter().enumerate() {
        let Some(mesh) = mesh else { continue };
        let ids: Vec<usize> = mesh
            .nodes
            .iter()
            .map(|n| {
                let id = welder.find_or_add(n.point);
                if id == places.len() {
                    places.push(Vec::new());
                }
                add_place(
                    &mut places[id],
                    Raw {
                        slot,
                        u: n.u,
                        v: n.v,
                    },
                    geo,
                );
                id
            })
            .collect();
        for t in &mesh.triangles {
            let v = t.map(|i| ids[i as usize]);
            // a triangle with two corners at one point (a pole) has no area
            if v[0] == v[1] || v[1] == v[2] || v[0] == v[2] {
                continue;
            }
            let uv = t.map(|i| {
                let n = &mesh.nodes[i as usize];
                [n.u, n.v]
            });
            tris.push(Tri { slot, v, uv });
        }
    }
    if tris.is_empty() {
        return Err(BrepError("the shape has no faces that mesh".to_owned()));
    }
    for list in &mut places {
        sort_places(list, geo);
    }
    let mut positions: Vec<V3> = places
        .iter()
        .map(|l| place_point(l, geo))
        .collect::<Result<_, _>>()?;

    // refine: split every edge longer than the resolution at its middle
    for _round in 0..40 {
        let mut split: HashMap<(usize, usize), Option<usize>> = HashMap::new();
        for t in &tris {
            for k in 0..3 {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                if dist(positions[a], positions[b]) > resolution {
                    split.insert((a.min(b), a.max(b)), None);
                }
            }
        }
        if split.is_empty() {
            break;
        }
        // the new points: one per split edge, with the place each adjacent face gives it
        let first_new = places.len();
        let mut edge_list: Vec<(usize, usize)> = split.keys().copied().collect();
        edge_list.sort_unstable();
        for key in edge_list {
            places.push(Vec::new());
            split.insert(key, Some(places.len() - 1));
        }
        for t in &tris {
            for k in 0..3 {
                let (ka, kb) = (k, (k + 1) % 3);
                let (a, b) = (t.v[ka], t.v[kb]);
                if let Some(Some(m)) = split.get(&(a.min(b), a.max(b))) {
                    // The middle of the edge in space, put on the face. (The middle of the two
                    // (u, v) is wrong where the face wraps round: at a pole the two ends of an
                    // edge can be on opposite sides, and the edge then never gets shorter.)
                    let mid = [0, 1, 2].map(|i| (positions[a][i] + positions[b][i]) / 2.0);
                    let q = geo[t.slot].shape.face_project(mid)?;
                    add_place(
                        &mut places[*m],
                        Raw {
                            slot: t.slot,
                            u: q.u,
                            v: q.v,
                        },
                        geo,
                    );
                }
            }
        }
        for list in &mut places[first_new..] {
            sort_places(list, geo);
        }
        for list in &places[first_new..] {
            positions.push(place_point(list, geo)?);
        }
        // the new triangles
        let mut next = Vec::with_capacity(tris.len() * 2);
        for t in &tris {
            let mids: [Option<usize>; 3] = std::array::from_fn(|k| {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                split.get(&(a.min(b), a.max(b))).copied().flatten()
            });
            split_triangle(t, mids, &positions, &mut next);
        }
        tris = next;
    }
    let max_edge = tris
        .iter()
        .flat_map(|t| (0..3).map(|k| dist(positions[t.v[k]], positions[t.v[(k + 1) % 3]])))
        .fold(0.0, f64::max);
    if max_edge > resolution * (1.0 + 1e-9) {
        return Err(BrepError(
            "the skin could not be refined to the resolution".to_owned(),
        ));
    }
    Ok(Grid {
        places,
        positions,
        triangles: tris
            .iter()
            .map(|t| t.v.map(|i| i as u32))
            .collect::<Vec<_>>(),
    })
}

/// Cut one triangle at the middles of the marked edges (edge k runs from corner k to corner
/// k + 1), keeping the winding.
fn split_triangle(t: &Tri, mids: [Option<usize>; 3], pos: &[V3], out: &mut Vec<Tri>) {
    let marked = mids.iter().filter(|m| m.is_some()).count();
    if marked == 0 {
        out.push(*t);
        return;
    }
    let mid_uv = |k: usize| {
        let (a, b) = (t.uv[k], t.uv[(k + 1) % 3]);
        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
    };
    // a corner (original) or a midpoint, as (point, uv)
    let corner = |k: usize| (t.v[k], t.uv[k]);
    let mid = |k: usize| (mids[k].unwrap_or(usize::MAX), mid_uv(k));
    let mut push = |p: [(usize, [f64; 2]); 3]| {
        out.push(Tri {
            slot: t.slot,
            v: [p[0].0, p[1].0, p[2].0],
            uv: [p[0].1, p[1].1, p[2].1],
        });
    };
    match marked {
        3 => {
            push([corner(0), mid(0), mid(2)]);
            push([mid(0), corner(1), mid(1)]);
            push([mid(2), mid(1), corner(2)]);
            push([mid(0), mid(1), mid(2)]);
        }
        1 => {
            let k = (0..3).find(|&k| mids[k].is_some()).unwrap_or(0);
            let (a, b, c) = (corner(k), corner((k + 1) % 3), corner((k + 2) % 3));
            push([a, mid(k), c]);
            push([mid(k), b, c]);
        }
        _ => {
            // two marked: the marked edges unmarked + 1 and unmarked + 2 meet at the corner
            // c = unmarked + 2 (the apex), where edge c leaves it and edge c + 2 arrives
            let unmarked = (0..3).find(|&k| mids[k].is_none()).unwrap_or(0);
            let c = (unmarked + 2) % 3;
            let e2 = c;
            let (p, q, r) = (corner(c), corner((c + 1) % 3), corner((c + 2) % 3));
            let m_pq = mid(e2);
            let m_rp = mid((c + 2) % 3);
            // triangle at the apex, then the quadrilateral q, r, m_rp, m_pq cut on its
            // shorter diagonal
            push([p, m_pq, m_rp]);
            let at = |(i, _): (usize, [f64; 2])| pos[i];
            let d_qm = dist(at(q), at(m_rp));
            let d_rm = dist(at(r), at(m_pq));
            if d_qm <= d_rm {
                push([m_pq, q, m_rp]);
                push([q, r, m_rp]);
            } else {
                push([m_pq, q, r]);
                push([m_pq, r, m_rp]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Welder;
    use std::collections::HashMap;

    fn welder(tol: f64) -> Welder {
        Welder {
            tol,
            cells: HashMap::new(),
            points: Vec::new(),
        }
    }

    #[test]
    fn points_within_the_tolerance_are_one_point_and_others_are_not() {
        let mut w = welder(1e-3);
        assert_eq!(w.find_or_add([0.0, 0.0, 0.0]), 0);
        assert_eq!(w.find_or_add([0.0005, 0.0, 0.0]), 0, "inside the tolerance");
        assert_eq!(
            w.find_or_add([0.0015, 0.0, 0.0]),
            1,
            "outside the tolerance"
        );
        assert_eq!(
            w.find_or_add([0.0, 0.0, 0.0]),
            0,
            "the first is still there"
        );
        assert_eq!(w.points.len(), 2);
    }

    #[test]
    fn points_that_fall_in_neighbouring_cells_still_weld_along_every_axis() {
        for axis in 0..3 {
            let mut w = welder(1e-3);
            let (mut a, mut b) = ([5.0; 3], [5.0; 3]);
            // 2e-5 apart, one on each side of a cell boundary at a multiple of the tolerance
            a[axis] = 5.00099;
            b[axis] = 5.00101;
            let first = w.find_or_add(a);
            assert_eq!(w.find_or_add(b), first, "axis {axis}");
            let mut c = a;
            c[axis] = 4.99899;
            let mut d = a;
            d[axis] = 4.99901;
            let one = w.find_or_add(c);
            assert_eq!(w.find_or_add(d), one, "axis {axis} downwards");
            assert_ne!(one, first);
        }
    }
}
