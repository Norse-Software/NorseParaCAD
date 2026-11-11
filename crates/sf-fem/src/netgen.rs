//! Reading the tetrahedral mesh text written by the Netgen mesher shim (`spikes/netgen/mesh_stl`).
//!
//! The text format, one item per line, numbers separated by spaces:
//!
//! ```text
//! nodes N
//! x y z                      (N lines)
//! tets M ORDER               (ORDER 1: 4 node numbers per line, 2: 10)
//! n0 n1 n2 n3 [n4 .. n9]     (M lines, 0-based node numbers in the mesher's own order)
//! surf K
//! a b c                      (K lines: the boundary triangles the mesher holds, 0-based)
//! timing ...                 (ignored)
//! ```
//!
//! Two things differ from `TetMesh`:
//! * **Orientation.** The mesher's tetrahedra come out with negative signed volume
//!   (`(p1 - p0) . ((p2 - p0) x (p3 - p0)) < 0`). Such a tetrahedron is turned by swapping its
//!   corners 1 and 2 (and its midside nodes with them).
//! * **T10 node order.** The mesher's nodes 4..10 are the midside nodes of the edges 01, 02, 03,
//!   12, 13, 23 (`NETGEN_T10_EDGES`); ours are 01, 12, 20, 03, 13, 23 (`TET_EDGES`). Each midside
//!   node is looked up by its edge, so the permutation and the corner swap are one step.
//!
//! The corners decide the orientation; a curved T10 (midside nodes moved onto a surface) can
//! still have a Jacobian that is not positive somewhere: `quality::check` finds that.

use std::path::Path;

use crate::mesh::{MeshError, Point, TET_EDGES, TetKind, TetMesh, tet_volume};

/// The edges of the mesher's T10 midside nodes 4..10, in its order.
pub const NETGEN_T10_EDGES: [[usize; 2]; 6] = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];

/// A mesh read from the mesher's text, with what was changed on the way.
#[derive(Clone, Debug)]
pub struct ImportedMesh {
    /// The mesh, in our node order and positively oriented (by the corners).
    pub mesh: TetMesh,
    /// The boundary triangles listed in the file (corner node numbers, as given).
    pub boundary: Vec<[usize; 3]>,
    /// How many tetrahedra were turned (corners 1 and 2 swapped).
    pub flipped: usize,
}

/// One tetrahedron from the mesher's node order to ours: corners `0..4` (corners 1 and 2
/// swapped when the corners are negatively oriented), then for T10 the midside nodes in the
/// order of `TET_EDGES`. Returns the node numbers and whether it was turned. `ng` has 4 or 10
/// entries; `nodes` are the coordinates they index.
pub fn tet_from_netgen(nodes: &[Point], ng: &[usize]) -> (Vec<usize>, bool) {
    let v = tet_volume(nodes[ng[0]], nodes[ng[1]], nodes[ng[2]], nodes[ng[3]]);
    let flip = v < 0.0;
    // perm[k] = the mesher's corner that becomes our corner k
    let perm: [usize; 4] = if flip { [0, 2, 1, 3] } else { [0, 1, 2, 3] };
    let mut out: Vec<usize> = perm.iter().map(|&k| ng[k]).collect();
    if ng.len() == 10 {
        for [i, j] in TET_EDGES {
            let (a, b) = (perm[i], perm[j]);
            let k = NETGEN_T10_EDGES
                .iter()
                .position(|e| (e[0] == a && e[1] == b) || (e[0] == b && e[1] == a))
                .unwrap_or(0);
            out.push(ng[4 + k]);
        }
    }
    (out, flip)
}

/// The non-empty lines of a text with their line numbers.
struct Lines<'a> {
    inner: Box<dyn Iterator<Item = (usize, &'a str)> + 'a>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Lines<'a> {
        Lines {
            inner: Box::new(
                text.lines()
                    .enumerate()
                    .map(|(i, l)| (i + 1, l.trim()))
                    .filter(|(_, l)| !l.is_empty()),
            ),
        }
    }

    /// The next line, or an error naming what was expected.
    fn next(&mut self, what: &str) -> Result<(usize, &'a str), MeshError> {
        self.inner
            .next()
            .ok_or_else(|| MeshError::Format(format!("the file ends before {what}")))
    }

    /// A header line `tag n [m ...]`: its numbers.
    fn header(&mut self, tag: &str) -> Result<Vec<usize>, MeshError> {
        let (n, l) = self.next(&format!("the \"{tag}\" line"))?;
        let mut w = l.split_whitespace();
        if w.next() != Some(tag) {
            return Err(bad(n, &format!("expected \"{tag} ...\", found \"{l}\"")));
        }
        let v: Result<Vec<usize>, _> = w.map(str::parse::<usize>).collect();
        match v {
            Ok(v) if !v.is_empty() => Ok(v),
            _ => Err(bad(n, &format!("bad count in \"{l}\""))),
        }
    }

    /// A data line of exactly `per` numbers.
    fn row<T: std::str::FromStr>(&mut self, per: usize, what: &str) -> Result<Vec<T>, MeshError> {
        let (n, l) = self.next(&format!("the end of the {what} list"))?;
        let v: Result<Vec<T>, _> = l.split_whitespace().map(str::parse::<T>).collect();
        match v {
            Ok(v) if v.len() == per => Ok(v),
            _ => Err(bad(
                n,
                &format!("expected {per} numbers on a {what} line, found \"{l}\""),
            )),
        }
    }
}

fn bad(line: usize, what: &str) -> MeshError {
    MeshError::Format(format!("line {line}: {what}"))
}

/// Read the mesher's text (see the module documentation). The `surf` section may be missing.
pub fn parse_netgen_text(text: &str) -> Result<ImportedMesh, MeshError> {
    let mut lines = Lines::new(text);
    let n_nodes = lines.header("nodes")?[0];
    let mut nodes = Vec::with_capacity(n_nodes);
    for _ in 0..n_nodes {
        let v: Vec<f64> = lines.row(3, "node")?;
        if v.iter().any(|c| !c.is_finite()) {
            return Err(MeshError::Format(format!(
                "node {} is not finite",
                nodes.len()
            )));
        }
        nodes.push([v[0], v[1], v[2]]);
    }
    let h = lines.header("tets")?;
    let n_tets = h[0];
    let kind = match h.get(1).copied().unwrap_or(1) {
        1 => TetKind::T4,
        2 => TetKind::T10,
        other => {
            return Err(MeshError::Format(format!(
                "element order {other} (1 or 2 expected)"
            )));
        }
    };
    let per = kind.nodes_per_tet();
    let mut ng_conn = Vec::with_capacity(n_tets * per);
    for _ in 0..n_tets {
        let ng: Vec<usize> = lines.row(per, "tetrahedron")?;
        ng_conn.extend(ng);
    }
    let mut boundary = Vec::new();
    if let Ok(h) = lines.header("surf") {
        for _ in 0..h[0] {
            let v: Vec<usize> = lines.row(3, "boundary triangle")?;
            if let Some(b) = v.iter().find(|&&n| n >= n_nodes) {
                return Err(MeshError::BadConnectivity(format!(
                    "boundary triangle names node {b} ({n_nodes} nodes)"
                )));
            }
            boundary.push([v[0], v[1], v[2]]);
        }
    }
    let (mesh, flipped) = mesh_from_netgen(nodes, kind, &ng_conn)?;
    Ok(ImportedMesh {
        mesh,
        boundary,
        flipped,
    })
}

/// A mesh from the mesher's arrays (as the run-time shim in `sf-netgen` hands them over):
/// node coordinates and `kind.nodes_per_tet()` 0-based node numbers per tetrahedron in the
/// mesher's order. Every tetrahedron goes through `tet_from_netgen`. Returns the mesh and how
/// many tetrahedra were turned.
pub fn mesh_from_netgen(
    nodes: Vec<Point>,
    kind: TetKind,
    ng_conn: &[usize],
) -> Result<(TetMesh, usize), MeshError> {
    let per = kind.nodes_per_tet();
    if !ng_conn.len().is_multiple_of(per) {
        return Err(MeshError::BadConnectivity(format!(
            "{} node numbers is not a whole number of {per}-node tetrahedra",
            ng_conn.len()
        )));
    }
    let mut conn = Vec::with_capacity(ng_conn.len());
    let mut flipped = 0;
    for (t, ng) in ng_conn.chunks_exact(per).enumerate() {
        if let Some(b) = ng.iter().find(|&&n| n >= nodes.len()) {
            return Err(MeshError::BadConnectivity(format!(
                "tetrahedron {t} names node {b} ({} nodes)",
                nodes.len()
            )));
        }
        let (ours, flip) = tet_from_netgen(&nodes, ng);
        flipped += usize::from(flip);
        conn.extend(ours);
    }
    Ok((TetMesh::new(nodes, kind, conn)?, flipped))
}

/// Read a mesher text file.
pub fn read_netgen_file(path: &Path) -> Result<ImportedMesh, MeshError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| MeshError::Format(format!("{}: {e}", path.display())))?;
    parse_netgen_text(&text)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::mesh::midside_local;

    /// A corner tetrahedron listed the mesher's way: negatively oriented, midside nodes of the
    /// edges 01, 02, 03, 12, 13, 23 as nodes 4..10.
    fn one_netgen_t10() -> String {
        let c: [Point; 4] = [
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0], // corners 1 and 2 of a right-handed corner swapped: negative volume
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let mut s = String::from("nodes 10\n");
        for p in &c {
            s += &format!("{} {} {}\n", p[0], p[1], p[2]);
        }
        for [i, j] in NETGEN_T10_EDGES {
            let m = [
                0.5 * (c[i][0] + c[j][0]),
                0.5 * (c[i][1] + c[j][1]),
                0.5 * (c[i][2] + c[j][2]),
            ];
            s += &format!("{} {} {}\n", m[0], m[1], m[2]);
        }
        s += "tets 1 2\n0 1 2 3 4 5 6 7 8 9\nsurf 4\n0 1 2\n0 1 3\n0 2 3\n1 2 3\ntiming x\n";
        s
    }

    #[test]
    fn a_netgen_t10_is_turned_and_its_midside_nodes_follow_their_edges() {
        let m = parse_netgen_text(&one_netgen_t10()).unwrap();
        assert_eq!(m.flipped, 1);
        assert_eq!(m.mesh.kind, TetKind::T10);
        assert_eq!(m.boundary.len(), 4);
        let t = m.mesh.tet(0);
        // corners 1 and 2 swapped
        assert_eq!(&t[..4], &[0, 2, 1, 3]);
        midside_nodes_in_place(&m.mesh);
        // explicitly: our order (01, 12, 20, 03, 13, 23) after the swap is the mesher's
        // (02, 12, 01, 03, 23, 13) = its nodes 5, 7, 4, 6, 9, 8
        assert_eq!(&t[4..], &[5, 7, 4, 6, 9, 8]);
    }

    /// Positive volume, and every midside node in the middle of the edge it belongs to.
    fn midside_nodes_in_place(mesh: &TetMesh) {
        let t = mesh.tet(0);
        assert!(mesh.tet_signed_volume(0) > 0.0);
        for i in 0..4 {
            for j in (i + 1)..4 {
                let k = midside_local(i, j).unwrap();
                let (a, b, mid) = (mesh.nodes[t[i]], mesh.nodes[t[j]], mesh.nodes[t[k]]);
                for d in 0..3 {
                    assert!(
                        (mid[d] - 0.5 * (a[d] + b[d])).abs() < 1e-15,
                        "edge {i}{j}: midside node {} at {mid:?}",
                        t[k]
                    );
                }
            }
        }
    }

    #[test]
    fn a_positive_netgen_t10_is_only_permuted() {
        let text = one_netgen_t10()
            .replacen("0 1 0\n1 0 0\n", "1 0 0\n0 1 0\n", 1)
            // the midside nodes of the edges 01/02 and 13/23 move with their corners
            .replacen("0 0.5 0\n0.5 0 0\n", "0.5 0 0\n0 0.5 0\n", 1)
            .replacen("0 0.5 0.5\n0.5 0 0.5\n", "0.5 0 0.5\n0 0.5 0.5\n", 1);
        let m = parse_netgen_text(&text).unwrap();
        assert_eq!(m.flipped, 0);
        midside_nodes_in_place(&m.mesh);
        let t = m.mesh.tet(0);
        assert_eq!(t, &[0, 1, 2, 3, 4, 7, 5, 6, 8, 9]);
    }

    #[test]
    fn arrays_from_the_shim_take_the_same_conversion_as_the_text() {
        let text = parse_netgen_text(&one_netgen_t10()).unwrap();
        let nodes = text.mesh.nodes.clone();
        let (mesh, flipped) =
            mesh_from_netgen(nodes.clone(), TetKind::T10, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]).unwrap();
        assert_eq!(flipped, 1);
        assert_eq!(mesh.conn, text.mesh.conn);
        assert!(mesh_from_netgen(nodes.clone(), TetKind::T10, &[0, 1, 2, 3]).is_err());
        assert!(mesh_from_netgen(nodes, TetKind::T4, &[0, 1, 2, 10]).is_err());
    }

    #[test]
    fn a_t4_file_and_bad_files() {
        let t4 = "nodes 4\n0 0 0\n0 1 0\n1 0 0\n0 0 1\ntets 1 1\n0 1 2 3\n";
        let m = parse_netgen_text(t4).unwrap();
        assert_eq!(m.mesh.kind, TetKind::T4);
        assert_eq!(m.mesh.tet(0), &[0, 2, 1, 3]);
        assert!(m.boundary.is_empty());
        for bad in [
            "",
            "points 4\n",
            "nodes 4\n0 0 0\n0 1 0\n1 0 0\n",
            "nodes 4\n0 0 0\n0 1 0\n1 0 0\n0 0 1\ntets 1 3\n0 1 2 3\n",
            "nodes 4\n0 0 0\n0 1 0\n1 0 0\n0 0 1\ntets 1 1\n0 1 2 4\n",
            "nodes 4\n0 0 0\n0 1 0\n1 0 0\n0 0 1\ntets 1 1\n0 1 2\n",
            "nodes 4\n0 0 0\n0 1 nan\n1 0 0\n0 0 1\ntets 1 1\n0 1 2 3\n",
        ] {
            assert!(parse_netgen_text(bad).is_err(), "accepted: {bad:?}");
        }
    }
}
