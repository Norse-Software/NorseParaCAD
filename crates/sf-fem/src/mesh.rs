//! Tetrahedral meshes: linear (T4) and quadratic (T10) tetrahedra, and a simple grid mesher.
//!
//! Node numbering of one tetrahedron: the four corners `0..4`, then (T10 only) the six midside
//! nodes of the edges 01, 12, 20, 03, 13, 23 (`TET_EDGES`), as nodes `4..10`. A tetrahedron is
//! positively oriented when `(p1 - p0) . ((p2 - p0) x (p3 - p0)) > 0`; every mesh made here is.
//!
//! The grid mesher fills a regular grid of boxes and splits every box into six tetrahedra with the
//! Kuhn (Freudenthal) subdivision: each tetrahedron is a path from the box's lowest corner to its
//! highest one, stepping along the three axes in one of the six orders. The diagonal of every box
//! face then runs from the face's lowest corner to its highest one, the same seen from both boxes
//! sharing it, so the tetrahedra of neighbouring boxes meet face to face (a conforming mesh). The
//! boundary is a staircase of box faces: good enough for beams and blocks, not for stress at holes.

use std::collections::HashMap;

/// A point or a vector in space.
pub type Point = [f64; 3];

/// The edges of a tetrahedron, in the order of the T10 midside nodes 4..10.
pub const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

/// The corners of the face opposite corner `i`, ordered so that the right-hand normal points out
/// of a positively oriented tetrahedron.
pub const TET_FACES: [[usize; 3]; 4] = [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]];

/// The six Kuhn paths through a box: the order in which the axes are stepped (as corner bits:
/// 1 = +a, 2 = +b, 4 = +c).
const KUHN_ORDERS: [[usize; 3]; 6] = [
    [1, 2, 4],
    [1, 4, 2],
    [2, 1, 4],
    [2, 4, 1],
    [4, 1, 2],
    [4, 2, 1],
];

/// The largest number of grid boxes `grid_tets` accepts (six tetrahedra each).
pub const MAX_GRID_CELLS: usize = 2_000_000;

/// Linear (4 nodes) or quadratic (10 nodes) tetrahedra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TetKind {
    /// Four corners; constant strain.
    T4,
    /// Four corners and six midside nodes; linear strain.
    T10,
}

impl TetKind {
    /// Nodes of one tetrahedron of this kind.
    pub const fn nodes_per_tet(self) -> usize {
        match self {
            TetKind::T4 => 4,
            TetKind::T10 => 10,
        }
    }
}

/// Something wrong with a mesh or the request for one.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MeshError {
    /// The connectivity does not match the element kind, or names a node that does not exist.
    #[error("bad connectivity: {0}")]
    BadConnectivity(String),
    /// A size or count is zero, negative or not a number.
    #[error("bad size: {0}")]
    BadSize(String),
    /// Nothing was inside.
    #[error("the mesh is empty: no grid box has its centre inside")]
    Empty,
    /// More boxes than `MAX_GRID_CELLS`.
    #[error("too many grid boxes ({0}); use a larger cell size")]
    TooLarge(usize),
    /// A mesh file that cannot be read.
    #[error("bad mesh file: {0}")]
    Format(String),
}

/// A tetrahedral mesh: node coordinates and the node numbers of each tetrahedron.
#[derive(Clone, Debug)]
pub struct TetMesh {
    /// Node coordinates.
    pub nodes: Vec<Point>,
    /// T4 or T10.
    pub kind: TetKind,
    /// The node numbers of all tetrahedra, `kind.nodes_per_tet()` per tetrahedron.
    pub conn: Vec<usize>,
}

/// A face of a tetrahedron on the boundary of the mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// The tetrahedron it belongs to.
    pub tet: usize,
    /// The corner of that tetrahedron it lies opposite.
    pub opposite: usize,
    /// Its nodes: three corners in outward order, then (T10) the midside nodes of the edges
    /// corner0-corner1, corner1-corner2, corner2-corner0.
    pub nodes: Vec<usize>,
}

/// Signed volume of a tetrahedron: positive when `d` is on the side of `(b - a) x (c - a)`.
pub fn tet_volume(a: Point, b: Point, c: Point, d: Point) -> f64 {
    let u = sub(b, a);
    let v = sub(c, a);
    let w = sub(d, a);
    dot(u, cross(v, w)) / 6.0
}

pub(crate) fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The local number (4..10) of the midside node on the edge between corners `i` and `j`.
pub fn midside_local(i: usize, j: usize) -> Option<usize> {
    TET_EDGES
        .iter()
        .position(|e| (e[0] == i && e[1] == j) || (e[0] == j && e[1] == i))
        .map(|k| 4 + k)
}

impl TetMesh {
    /// A mesh from nodes and connectivity, checked: the right number of nodes per tetrahedron and
    /// every node number in range.
    pub fn new(nodes: Vec<Point>, kind: TetKind, conn: Vec<usize>) -> Result<TetMesh, MeshError> {
        let per = kind.nodes_per_tet();
        if !conn.len().is_multiple_of(per) {
            return Err(MeshError::BadConnectivity(format!(
                "{} node numbers is not a whole number of {per}-node tetrahedra",
                conn.len()
            )));
        }
        if let Some(bad) = conn.iter().find(|&&n| n >= nodes.len()) {
            return Err(MeshError::BadConnectivity(format!(
                "node {bad} does not exist ({} nodes)",
                nodes.len()
            )));
        }
        Ok(TetMesh { nodes, kind, conn })
    }

    /// Several meshes of one kind as one, their nodes kept apart (mesh `k`'s nodes and
    /// tetrahedra come after those of the meshes before it, in their own order), with the mesh
    /// each tetrahedron came from. Bodies meshed one by one are put together this way and joined
    /// by `contact`.
    pub fn merged(meshes: &[TetMesh]) -> Result<(TetMesh, Vec<usize>), MeshError> {
        let Some(kind) = meshes.first().map(|m| m.kind) else {
            return Err(MeshError::Empty);
        };
        if meshes.iter().any(|m| m.kind != kind) {
            return Err(MeshError::BadConnectivity(
                "the meshes to put together are of different kinds".into(),
            ));
        }
        let mut nodes = Vec::new();
        let mut conn = Vec::new();
        let mut body = Vec::new();
        for (k, m) in meshes.iter().enumerate() {
            let base = nodes.len();
            nodes.extend_from_slice(&m.nodes);
            conn.extend(m.conn.iter().map(|n| n + base));
            body.extend(std::iter::repeat_n(k, m.tet_count()));
        }
        Ok((TetMesh::new(nodes, kind, conn)?, body))
    }

    /// Number of tetrahedra.
    pub fn tet_count(&self) -> usize {
        self.conn.len() / self.kind.nodes_per_tet()
    }

    /// The node numbers of tetrahedron `t`.
    pub fn tet(&self, t: usize) -> &[usize] {
        let per = self.kind.nodes_per_tet();
        &self.conn[t * per..(t + 1) * per]
    }

    /// The coordinates of the nodes of tetrahedron `t`.
    pub fn tet_points(&self, t: usize) -> Vec<Point> {
        self.tet(t).iter().map(|&n| self.nodes[n]).collect()
    }

    /// Signed volume of tetrahedron `t` from its corners (straight-sided).
    pub fn tet_signed_volume(&self, t: usize) -> f64 {
        let c = self.tet(t);
        tet_volume(
            self.nodes[c[0]],
            self.nodes[c[1]],
            self.nodes[c[2]],
            self.nodes[c[3]],
        )
    }

    /// Total volume (sum of the signed corner volumes).
    pub fn volume(&self) -> f64 {
        (0..self.tet_count())
            .map(|t| self.tet_signed_volume(t))
            .sum()
    }

    /// The same mesh with quadratic tetrahedra: one new node in the middle of every edge, shared
    /// by all tetrahedra around that edge. A T10 mesh is returned unchanged.
    pub fn to_t10(&self) -> TetMesh {
        if self.kind == TetKind::T10 {
            return self.clone();
        }
        let mut nodes = self.nodes.clone();
        let mut mid: HashMap<(usize, usize), usize> = HashMap::new();
        let mut conn = Vec::with_capacity(self.tet_count() * 10);
        for t in 0..self.tet_count() {
            let c = self.tet(t);
            conn.extend_from_slice(c);
            for [i, j] in TET_EDGES {
                let (a, b) = (c[i].min(c[j]), c[i].max(c[j]));
                let n = *mid.entry((a, b)).or_insert_with(|| {
                    let (pa, pb) = (nodes[a], nodes[b]);
                    nodes.push([
                        0.5 * (pa[0] + pb[0]),
                        0.5 * (pa[1] + pb[1]),
                        0.5 * (pa[2] + pb[2]),
                    ]);
                    nodes.len() - 1
                });
                conn.push(n);
            }
        }
        TetMesh {
            nodes,
            kind: TetKind::T10,
            conn,
        }
    }

    /// The faces used by exactly one tetrahedron: the boundary of the meshed body.
    pub fn boundary_faces(&self) -> Vec<Face> {
        let mut uses: HashMap<[usize; 3], (usize, usize, usize)> = HashMap::new();
        for t in 0..self.tet_count() {
            let c = self.tet(t);
            for (opp, f) in TET_FACES.iter().enumerate() {
                let mut key = [c[f[0]], c[f[1]], c[f[2]]];
                key.sort_unstable();
                let e = uses.entry(key).or_insert((t, opp, 0));
                e.2 += 1;
            }
        }
        let mut faces: Vec<Face> = uses
            .into_values()
            .filter(|&(_, _, n)| n == 1)
            .map(|(t, opp, _)| self.face(t, opp))
            .collect();
        faces.sort_by_key(|f| (f.tet, f.opposite));
        faces
    }

    /// The face of tetrahedron `t` opposite corner `opposite`.
    pub fn face(&self, t: usize, opposite: usize) -> Face {
        let c = self.tet(t);
        let f = TET_FACES[opposite];
        let mut nodes = vec![c[f[0]], c[f[1]], c[f[2]]];
        if self.kind == TetKind::T10 {
            for k in 0..3 {
                let (i, j) = (f[k], f[(k + 1) % 3]);
                let local = midside_local(i, j).unwrap_or(0);
                nodes.push(c[local]);
            }
        }
        Face {
            tet: t,
            opposite,
            nodes,
        }
    }

    /// Area vector of a face (outward normal times area), from its corners.
    pub fn face_area_vector(&self, face: &Face) -> Point {
        let a = self.nodes[face.nodes[0]];
        let b = self.nodes[face.nodes[1]];
        let c = self.nodes[face.nodes[2]];
        let n = cross(sub(b, a), sub(c, a));
        [0.5 * n[0], 0.5 * n[1], 0.5 * n[2]]
    }

    /// Centroid of a face's corners.
    pub fn face_centroid(&self, face: &Face) -> Point {
        let mut s = [0.0; 3];
        for &n in &face.nodes[..3] {
            for (d, v) in s.iter_mut().enumerate() {
                *v += self.nodes[n][d] / 3.0;
            }
        }
        s
    }

    /// The boundary faces whose centroid and outward unit normal pass `keep`.
    pub fn faces_where(&self, keep: impl Fn(Point, Point) -> bool) -> Vec<Face> {
        self.boundary_faces()
            .into_iter()
            .filter(|f| {
                let a = self.face_area_vector(f);
                let len = dot(a, a).sqrt();
                let n = if len > 0.0 {
                    [a[0] / len, a[1] / len, a[2] / len]
                } else {
                    [0.0; 3]
                };
                keep(self.face_centroid(f), n)
            })
            .collect()
    }

    /// The nodes whose position passes `keep`.
    pub fn nodes_where(&self, keep: impl Fn(Point) -> bool) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&n| keep(self.nodes[n]))
            .collect()
    }

    /// The nodes of a set of faces, each once, sorted.
    pub fn face_nodes(faces: &[Face]) -> Vec<usize> {
        let mut v: Vec<usize> = faces.iter().flat_map(|f| f.nodes.iter().copied()).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Drop the nodes no tetrahedron uses and number the rest in their old order.
    pub fn without_unused_nodes(mut self) -> TetMesh {
        let mut new_index = vec![usize::MAX; self.nodes.len()];
        for &n in &self.conn {
            new_index[n] = 0;
        }
        let mut nodes = Vec::new();
        for (old, idx) in new_index.iter_mut().enumerate() {
            if *idx == 0 {
                *idx = nodes.len();
                nodes.push(self.nodes[old]);
            }
        }
        for n in &mut self.conn {
            *n = new_index[*n];
        }
        self.nodes = nodes;
        self
    }
}

/// Split hexahedra into six tetrahedra each (Kuhn subdivision) and give a T4 mesh.
///
/// Each hexahedron is given by its eight corners in index order: corner `k` has the bits
/// `k & 1` (one step along the first index direction), `k & 2` (second) and `k & 4` (third).
/// Neighbouring hexahedra are split conformingly when they come from one structured index grid,
/// or from structured blocks whose shared faces run the same way in both. Tetrahedra are turned
/// to positive orientation; unused nodes are removed.
pub fn hexes_to_tets(nodes: Vec<Point>, hexes: &[[usize; 8]]) -> TetMesh {
    let mut conn = Vec::with_capacity(hexes.len() * 24);
    for h in hexes {
        for order in KUHN_ORDERS {
            let v1 = order[0];
            let v2 = order[0] | order[1];
            let mut t = [h[0], h[v1], h[v2], h[7]];
            if tet_volume(nodes[t[0]], nodes[t[1]], nodes[t[2]], nodes[t[3]]) < 0.0 {
                t.swap(1, 2);
            }
            conn.extend_from_slice(&t);
        }
    }
    TetMesh {
        nodes,
        kind: TetKind::T4,
        conn,
    }
    .without_unused_nodes()
}

/// Regular grid nodes and the boxes kept by `keep(i, j, k)`, as hexahedra.
fn grid(
    origin: Point,
    step: Point,
    n: [usize; 3],
    keep: impl Fn(usize, usize, usize) -> bool,
) -> (Vec<Point>, Vec<[usize; 8]>) {
    let id = |i: usize, j: usize, k: usize| i + (n[0] + 1) * (j + (n[1] + 1) * k);
    let mut nodes = Vec::with_capacity((n[0] + 1) * (n[1] + 1) * (n[2] + 1));
    for k in 0..=n[2] {
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                nodes.push([
                    origin[0] + step[0] * i as f64,
                    origin[1] + step[1] * j as f64,
                    origin[2] + step[2] * k as f64,
                ]);
            }
        }
    }
    let mut hexes = Vec::new();
    for k in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                if keep(i, j, k) {
                    let mut h = [0; 8];
                    for (bits, c) in h.iter_mut().enumerate() {
                        *c = id(i + (bits & 1), j + ((bits >> 1) & 1), k + ((bits >> 2) & 1));
                    }
                    hexes.push(h);
                }
            }
        }
    }
    (nodes, hexes)
}

/// Fill the box `min..max` with a regular grid of cell size at most `h` (each axis is divided
/// into `ceil(length / h)` equal steps), keep the boxes whose centre is `inside`, and split each
/// into six tetrahedra (Kuhn). Unused nodes are removed. Gives a T4 mesh.
pub fn grid_tets(
    min: Point,
    max: Point,
    h: f64,
    inside: impl Fn(Point) -> bool,
) -> Result<TetMesh, MeshError> {
    if !(h > 0.0 && h.is_finite()) {
        return Err(MeshError::BadSize(format!("cell size {h}")));
    }
    let mut n = [0usize; 3];
    let mut step = [0.0; 3];
    for d in 0..3 {
        let len = max[d] - min[d];
        if !(len > 0.0 && len.is_finite()) {
            return Err(MeshError::BadSize(format!(
                "box length {len} along axis {d}"
            )));
        }
        let cells = (len / h - 1e-9).ceil().max(1.0);
        if cells > MAX_GRID_CELLS as f64 {
            return Err(MeshError::TooLarge(cells as usize));
        }
        n[d] = cells as usize;
        step[d] = len / cells;
    }
    let total = n[0].saturating_mul(n[1]).saturating_mul(n[2]);
    if total > MAX_GRID_CELLS {
        return Err(MeshError::TooLarge(total));
    }
    let (nodes, hexes) = grid(min, step, n, |i, j, k| {
        inside([
            min[0] + step[0] * (i as f64 + 0.5),
            min[1] + step[1] * (j as f64 + 0.5),
            min[2] + step[2] * (k as f64 + 0.5),
        ])
    });
    if hexes.is_empty() {
        return Err(MeshError::Empty);
    }
    Ok(hexes_to_tets(nodes, &hexes))
}

/// The box `0..lx` x `0..ly` x `0..lz` divided into `nx` x `ny` x `nz` equal boxes, six
/// tetrahedra each. Gives a T4 mesh.
pub fn box_tets(
    lx: f64,
    ly: f64,
    lz: f64,
    nx: usize,
    ny: usize,
    nz: usize,
) -> Result<TetMesh, MeshError> {
    for (len, n) in [(lx, nx), (ly, ny), (lz, nz)] {
        if !(len > 0.0 && len.is_finite()) || n == 0 {
            return Err(MeshError::BadSize(format!(
                "length {len} with {n} divisions"
            )));
        }
    }
    if nx.saturating_mul(ny).saturating_mul(nz) > MAX_GRID_CELLS {
        return Err(MeshError::TooLarge(nx * ny * nz));
    }
    let step = [lx / nx as f64, ly / ny as f64, lz / nz as f64];
    let (nodes, hexes) = grid([0.0; 3], step, [nx, ny, nz], |_, _, _| true);
    Ok(hexes_to_tets(nodes, &hexes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midside_numbers_follow_the_edge_order() {
        assert_eq!(midside_local(0, 1), Some(4));
        assert_eq!(midside_local(2, 1), Some(5));
        assert_eq!(midside_local(0, 2), Some(6));
        assert_eq!(midside_local(3, 0), Some(7));
        assert_eq!(midside_local(1, 3), Some(8));
        assert_eq!(midside_local(2, 3), Some(9));
        assert_eq!(midside_local(1, 1), None);
    }

    #[test]
    fn bad_requests_are_refused() {
        assert!(matches!(
            box_tets(1.0, 1.0, 1.0, 0, 1, 1),
            Err(MeshError::BadSize(_))
        ));
        assert!(matches!(
            grid_tets([0.0; 3], [1.0; 3], 0.0, |_| true),
            Err(MeshError::BadSize(_))
        ));
        assert!(matches!(
            grid_tets([0.0; 3], [1.0; 3], 0.1, |_| false),
            Err(MeshError::Empty)
        ));
        assert!(matches!(
            grid_tets([0.0; 3], [1000.0; 3], 0.1, |_| true),
            Err(MeshError::TooLarge(_))
        ));
        assert!(TetMesh::new(vec![[0.0; 3]; 3], TetKind::T4, vec![0, 1, 2, 3]).is_err());
        assert!(TetMesh::new(vec![[0.0; 3]; 4], TetKind::T10, vec![0, 1, 2, 3]).is_err());
    }
}
