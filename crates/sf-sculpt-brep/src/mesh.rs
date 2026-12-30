//! The skin's grid on a B-rep: the mesh of every face, welded into one, refined until no edge
//! is longer than the resolution.
//!
//! The faces are meshed by the kernel (so trimmed faces, holes and curved boundaries are
//! right); the nodes that lie at the same place (the two sides of an edge, a seam, a pole) are
//! welded into one point that remembers its parameters on every face it belongs to. Refining
//! then splits the longest edge of every triangle that has one longer than the resolution at its
//! middle, by the parameters of each face, so the point lies on the real surface and is shared by
//! the faces on both sides.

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

/// [`place_point`] of many points, asked of the kernel face by face in one call each (the same
/// points; one by one again, for the same first error, if the kernel refuses a face's lot).
fn place_points(lists: &[Vec<Raw>], geo: &[FaceGeo]) -> Result<Vec<V3>, BrepError> {
    let mut asks: Vec<Vec<[f64; 2]>> = vec![Vec::new(); geo.len()];
    let mut at = Vec::with_capacity(lists.len());
    for list in lists {
        let r = list[0];
        asks[r.slot].push([r.u, r.v]);
        at.push((r.slot, asks[r.slot].len() - 1));
    }
    let mut got: Vec<Vec<V3>> = Vec::with_capacity(geo.len());
    for (slot, list) in asks.iter().enumerate() {
        if list.is_empty() {
            got.push(Vec::new());
            continue;
        }
        match geo[slot].shape.face_eval_many(list) {
            Ok(es) => got.push(es.into_iter().map(|e| e.point).collect()),
            Err(_) => return lists.iter().map(|l| place_point(l, geo)).collect(),
        }
    }
    Ok(at.into_iter().map(|(slot, k)| got[slot][k]).collect())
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
    let mut positions: Vec<V3> = place_points(&places, geo)?;

    // refine: split long edges at their middle (see below), with the triangles of each face made
    // fatter by flips before each round (see `flip_to_shorter`)
    for _round in 0..40 {
        flip_to_shorter(&mut tris, &positions, geo);
        // a fat triangle has every long edge split (four as fat ones); a thin one only its
        // longest (longest-edge bisection): splitting every long edge cut a long thin triangle
        // into four as long and thin, round after round, and a cylinder side got ten times the
        // points it needs (BUG-57), while halving it across its longest edge keeps its angles
        // from getting worse. An edge is split for both triangles that share it, so the skin
        // stays closed.
        let mut split: HashMap<(usize, usize), Option<usize>> = HashMap::new();
        for t in &tris {
            let edges: [((usize, usize), f64); 3] = std::array::from_fn(|k| {
                let (a, b) = (t.v[k], t.v[(k + 1) % 3]);
                ((a.min(b), a.max(b)), dist(positions[a], positions[b]))
            });
            let longest = edges.iter().fold(0.0f64, |m, e| m.max(e.1));
            let shortest = edges.iter().fold(f64::MAX, |m, e| m.min(e.1));
            if longest <= resolution {
                continue;
            }
            if longest <= FAT * shortest {
                for (key, d) in edges {
                    if d > resolution {
                        split.insert(key, None);
                    }
                }
            } else if let Some((key, _)) = edges.iter().find(|e| e.1 == longest) {
                split.insert(*key, None);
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
        // the projection of the middle of an edge onto a curved face, once for both triangles
        // of the face that share the edge
        let mut projected: HashMap<(usize, usize, usize), sf_kernel::FaceProjection> =
            HashMap::new();
        for t in &tris {
            for k in 0..3 {
                let (ka, kb) = (k, (k + 1) % 3);
                let (a, b) = (t.v[ka], t.v[kb]);
                if let Some(Some(m)) = split.get(&(a.min(b), a.max(b))) {
                    // The middle of the edge in space, put on the face. (The middle of the two
                    // (u, v) is wrong where the face wraps round: at a pole the two ends of an
                    // edge can be on opposite sides, and the edge then never gets shorter.)
                    let mid = [0, 1, 2].map(|i| (positions[a][i] + positions[b][i]) / 2.0);
                    let face = &geo[t.slot];
                    let q = if face.curved {
                        let key = (a.min(b), a.max(b), t.slot);
                        Some(match projected.get(&key) {
                            Some(q) => *q,
                            None => {
                                let q = face.shape.face_project(mid)?;
                                projected.insert(key, q);
                                q
                            }
                        })
                    } else {
                        None
                    };
                    let (u, v) = middle_place(face, q, t.uv[ka], t.uv[kb], {
                        dist(positions[a], positions[b])
                    });
                    add_place(&mut places[*m], Raw { slot: t.slot, u, v }, geo);
                }
            }
        }
        for list in &mut places[first_new..] {
            sort_places(list, geo);
        }
        positions.extend(place_points(&places[first_new..], geo)?);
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
    flip_to_shorter(&mut tris, &positions, geo);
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

/// A triangle whose longest edge is at most this many times its shortest is cut into four, as it
/// always was (four like it); a thinner one is halved across its longest edge. The kernel gives a
/// rectangle as two right triangles: up to one twice as long as it is wide (2.24) they are cut as
/// before, so the skins of most boxes do not change (the stop-at-surfaces guard is tuned on
/// them); the slivers of BUG-57 are many times thinner.
const FAT: f64 = 2.3;

/// Flip the shared edge of two triangles of one face to the other diagonal of their quad when
/// the two angles that face the edge add up to more than half a turn (the pair is not
/// Delaunay) and the other diagonal is shorter, until no such pair is left (at most a few
/// passes).
///
/// Why: the kernel meshes a flat face from its boundary alone, so a large disc or a face with a
/// round hole comes as long, thin triangles that reach across the face. Splitting their long
/// edges at the middle keeps them thin and makes many more points than the resolution needs (a
/// cylinder of radius 100 got eight times the triangles of an even mesh, and a body that grew
/// such a face under a sculpt took seconds to skin, BUG-57). A flip between the rounds lets the
/// new middles make fat triangles. A flip never makes an edge longer, so the refinement still
/// ends with every edge within the resolution; it keeps the winding, and it is not made where
/// it would turn a triangle over in the face's parameters or across a seam (where the two
/// triangles see the edge at other parameters) or where the new edge is there already.
fn flip_to_shorter(tris: &mut [Tri], pos: &[V3], geo: &[FaceGeo]) -> usize {
    let orient = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let angle = |at: V3, x: V3, y: V3| {
        let (u, v) = (
            [x[0] - at[0], x[1] - at[1], x[2] - at[2]],
            [y[0] - at[0], y[1] - at[1], y[2] - at[2]],
        );
        let (lu, lv) = (
            (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt(),
            (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(),
        );
        if lu <= 0.0 || lv <= 0.0 {
            return 0.0;
        }
        ((u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) / (lu * lv))
            .clamp(-1.0, 1.0)
            .acos()
    };
    let normal = |a: V3, b: V3, c: V3| {
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut total = 0;
    for _pass in 0..6 {
        let mut at: HashMap<(usize, usize), (usize, usize)> =
            HashMap::with_capacity(tris.len() * 3);
        for (i, t) in tris.iter().enumerate() {
            for k in 0..3 {
                at.insert((t.v[k], t.v[(k + 1) % 3]), (i, k));
            }
        }
        let mut changed = vec![false; tris.len()];
        let mut made: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
        let mut flips = 0;
        for i in 0..tris.len() {
            for k in 0..3 {
                if changed[i] {
                    break;
                }
                let ti = tris[i];
                let (a, b, c) = (ti.v[k], ti.v[(k + 1) % 3], ti.v[(k + 2) % 3]);
                let Some(&(j, m)) = at.get(&(b, a)) else {
                    continue;
                };
                if j <= i || changed[j] || tris[j].slot != ti.slot {
                    continue;
                }
                let tj = tris[j];
                let d = tj.v[(m + 2) % 3];
                if d == c || d == a || d == b {
                    continue;
                }
                // the same parameters for the shared edge on both sides (not a seam)
                let bd = geo[ti.slot].bounds;
                let tol = 1e-9 * ((bd[1] - bd[0]).abs() + (bd[3] - bd[2]).abs()).max(1e-300);
                let same = |p: [f64; 2], q: [f64; 2]| {
                    (p[0] - q[0]).abs() <= tol && (p[1] - q[1]).abs() <= tol
                };
                let (ua, ub, uc) = (ti.uv[k], ti.uv[(k + 1) % 3], ti.uv[(k + 2) % 3]);
                if !(same(ua, tj.uv[(m + 1) % 3]) && same(ub, tj.uv[m])) {
                    continue;
                }
                let ud = tj.uv[(m + 2) % 3];
                // not Delaunay, and the other diagonal is shorter
                let (pa, pb, pc, pd) = (pos[a], pos[b], pos[c], pos[d]);
                if angle(pc, pa, pb) + angle(pd, pb, pa) <= std::f64::consts::PI + 1e-9 {
                    continue;
                }
                if dist(pc, pd) >= dist(pa, pb) {
                    continue;
                }
                if at.contains_key(&(c, d))
                    || at.contains_key(&(d, c))
                    || made.contains(&(c.min(d), c.max(d)))
                {
                    continue;
                }
                // no triangle turned over, in the parameters and in space
                let s0 = orient(ua, ub, uc);
                let (s1, s2) = (orient(ua, ud, uc), orient(ud, ub, uc));
                if !(s1 * s0 > 0.0 && s2 * s0 > 0.0) {
                    continue;
                }
                let n0 = normal(pa, pb, pc);
                let n0b = normal(pb, pa, pd);
                let n_old = [n0[0] + n0b[0], n0[1] + n0b[1], n0[2] + n0b[2]];
                if dot(normal(pa, pd, pc), n_old) <= 0.0 || dot(normal(pd, pb, pc), n_old) <= 0.0 {
                    continue;
                }
                tris[i] = Tri {
                    slot: ti.slot,
                    v: [a, d, c],
                    uv: [ua, ud, uc],
                };
                tris[j] = Tri {
                    slot: ti.slot,
                    v: [d, b, c],
                    uv: [ud, ub, uc],
                };
                changed[i] = true;
                changed[j] = true;
                made.insert((c.min(d), c.max(d)));
                flips += 1;
            }
        }
        total += flips;
        if flips == 0 {
            break;
        }
    }
    total
}

/// The place on a face of the middle of an edge from `uv_a` to `uv_b` (in the face's
/// parameters) that is `length` long, given the projection of the middle in space onto the face
/// when the face is curved.
///
/// On a flat face the parameters are linear, so the middle of the two places is the middle of
/// the edge. On a curved face it is not (where the face wraps round, at a pole, the two ends of an
/// edge can be on opposite sides of the parameter box), so the middle in space is projected onto
/// the face. A projection that lands far from the edge is not trusted: the projection onto a
/// trimmed face with a hole has been seen to give a point on the outer boundary for a point well
/// inside the face, which folded the skin over itself there. Then the middle of the places is
/// taken, which lies on the face's surface between the two ends.
fn middle_place(
    face: &FaceGeo,
    projected: Option<sf_kernel::FaceProjection>,
    uv_a: [f64; 2],
    uv_b: [f64; 2],
    length: f64,
) -> (f64, f64) {
    let halfway = (0.5 * (uv_a[0] + uv_b[0]), 0.5 * (uv_a[1] + uv_b[1]));
    let Some(q) = projected.filter(|_| face.curved) else {
        return halfway;
    };
    if q.distance > 0.5 * length {
        return halfway;
    }
    (q.u, q.v)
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
