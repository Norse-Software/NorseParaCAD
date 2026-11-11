//! A fill-reducing ordering of the unknowns by geometric nested dissection: the mesh's nodes are
//! cut in two by a plane across the longest side of their box (at the median node), the nodes on
//! the low side that touch the high side are the separator, the two sides are ordered the same
//! way, and the separator comes after both. The unknowns of a node stay together. For solid
//! (3D) meshes this keeps the Cholesky factor smaller than a minimum degree ordering.

use crate::mesh::TetMesh;

/// Nodes in a part that is not cut further.
const LEAF: usize = 48;

/// The order of the free unknowns (`eq[dof]` is the unknown's number, `usize::MAX` when held):
/// `fwd[k]` is the unknown placed `k`-th.
pub fn nested_dissection(mesh: &TetMesh, eq: &[usize], neq: usize) -> Vec<usize> {
    let nn = mesh.nodes.len();
    // node neighbours (sharing a tetrahedron), as one list per node
    let mut start = vec![0usize; nn + 1];
    {
        let mut nbr: Vec<Vec<u32>> = vec![Vec::new(); nn];
        for t in 0..mesh.tet_count() {
            let c = mesh.tet(t);
            for &a in c {
                nbr[a].extend(c.iter().filter(|&&b| b != a).map(|&b| b as u32));
            }
        }
        let mut flat: Vec<u32> = Vec::new();
        for (a, v) in nbr.iter_mut().enumerate() {
            v.sort_unstable();
            v.dedup();
            flat.extend_from_slice(v);
            start[a + 1] = flat.len();
        }
        let graph = Graph { start, adj: flat };
        let mut order: Vec<usize> = Vec::with_capacity(nn);
        let mut side = vec![0u8; nn];
        let nodes: Vec<usize> = (0..nn).filter(|&n| graph.degree(n) > 0).collect();
        dissect(mesh, &graph, nodes, &mut side, &mut order);
        let mut fwd = Vec::with_capacity(neq);
        for n in order {
            for c in 0..3 {
                let e = eq[3 * n + c];
                if e != usize::MAX {
                    fwd.push(e);
                }
            }
        }
        // unknowns of nodes no element uses (none in practice) go last
        if fwd.len() < neq {
            let mut seen = vec![false; neq];
            for &e in &fwd {
                seen[e] = true;
            }
            fwd.extend((0..neq).filter(|e| !seen[*e]));
        }
        fwd
    }
}

struct Graph {
    start: Vec<usize>,
    adj: Vec<u32>,
}

impl Graph {
    fn degree(&self, n: usize) -> usize {
        self.start[n + 1] - self.start[n]
    }
    fn neighbours(&self, n: usize) -> &[u32] {
        &self.adj[self.start[n]..self.start[n + 1]]
    }
}

/// Order `nodes` into `order`: the two sides first (each dissected again), then the separator.
/// `side` is scratch (all zero on entry and on return).
fn dissect(
    mesh: &TetMesh,
    graph: &Graph,
    nodes: Vec<usize>,
    side: &mut [u8],
    order: &mut Vec<usize>,
) {
    // an explicit stack: parts to do, and separators to emit once both sides are done
    enum Task {
        Part(Vec<usize>),
        Emit(Vec<usize>),
    }
    let mut stack = vec![Task::Part(nodes)];
    while let Some(task) = stack.pop() {
        let mut nodes = match task {
            Task::Emit(sep) => {
                order.extend(sep);
                continue;
            }
            Task::Part(n) => n,
        };
        if nodes.len() <= LEAF {
            order.extend(nodes);
            continue;
        }
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &n in &nodes {
            for d in 0..3 {
                lo[d] = lo[d].min(mesh.nodes[n][d]);
                hi[d] = hi[d].max(mesh.nodes[n][d]);
            }
        }
        let axis = (0..3)
            .max_by(|a, b| (hi[*a] - lo[*a]).total_cmp(&(hi[*b] - lo[*b])))
            .unwrap_or(0);
        let mid = nodes.len() / 2;
        nodes.select_nth_unstable_by(mid, |a, b| {
            mesh.nodes[*a][axis]
                .total_cmp(&mesh.nodes[*b][axis])
                .then(a.cmp(b))
        });
        let high = nodes.split_off(mid);
        let low = nodes;
        for &n in &low {
            side[n] = 1;
        }
        for &n in &high {
            side[n] = 2;
        }
        // the separator: the nodes of one side that touch the other, from the side where that
        // is fewer nodes
        let touches = |n: usize, other: u8| {
            graph
                .neighbours(n)
                .iter()
                .any(|&b| side[b as usize] == other)
        };
        let low_touch = low.iter().filter(|&&n| touches(n, 2)).count();
        let high_touch = high.iter().filter(|&&n| touches(n, 1)).count();
        let (sep, low, high) = if low_touch <= high_touch {
            let (sep, low): (Vec<usize>, Vec<usize>) =
                low.into_iter().partition(|&n| touches(n, 2));
            (sep, low, high)
        } else {
            let (sep, high): (Vec<usize>, Vec<usize>) =
                high.into_iter().partition(|&n| touches(n, 1));
            (sep, low, high)
        };
        for &n in low.iter().chain(&high).chain(&sep) {
            side[n] = 0;
        }
        // done in the order: low, high, then the separator
        stack.push(Task::Emit(sep));
        stack.push(Task::Part(high));
        stack.push(Task::Part(low));
    }
}
