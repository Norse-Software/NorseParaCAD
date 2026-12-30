//! What a mesh is: its box, its area, whether it is closed, and the volume when it is.

/// The measures of a mesh, in the unit of its points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshCheck {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub area: f64,
    /// The volume the triangles enclose, negative when they are wound inside out. It means
    /// something only when the mesh is [`MeshCheck::closed`].
    pub signed_volume: f64,
    /// Edges that belong to one triangle only: the rims of holes.
    pub open_edges: usize,
    /// Edges whose triangles do not go round it as many times one way as the other, for another
    /// reason than a hole: neighbours wound opposite ways, or three sheets that meet.
    pub bad_edges: usize,
}

impl MeshCheck {
    /// Every edge is gone along as many times one way as the other, so the triangles enclose a
    /// volume without a gap.
    pub fn closed(&self) -> bool {
        self.open_edges == 0 && self.bad_edges == 0
    }

    /// The volume, when the mesh is closed.
    pub fn volume(&self) -> Option<f64> {
        self.closed().then_some(self.signed_volume.abs())
    }

    /// Closed, but wound inside out.
    pub fn inside_out(&self) -> bool {
        self.closed() && self.signed_volume < 0.0
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Measure a mesh. Every point number must be one of `points`.
pub fn check(points: &[[f64; 3]], triangles: &[[u32; 3]]) -> MeshCheck {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for t in triangles {
        for &i in t {
            for k in 0..3 {
                min[k] = min[k].min(points[i as usize][k]);
                max[k] = max[k].max(points[i as usize][k]);
            }
        }
    }
    let (mut area, mut volume) = (0.0, 0.0);
    // each edge as (lower point, higher point) with the direction in the lowest bit: sorted, the
    // uses of an edge stand together
    let mut edges: Vec<(u64, bool)> = Vec::with_capacity(triangles.len() * 3);
    for t in triangles {
        // from a corner of the box, so a scan far from the origin loses no digits
        let [a, b, c] = t.map(|i| sub(points[i as usize], min));
        let n = cross(sub(b, a), sub(c, a));
        area += 0.5 * dot(n, n).sqrt();
        volume += dot(a, cross(b, c)) / 6.0;
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            edges.push(((u64::from(p.min(q)) << 32) | u64::from(p.max(q)), p < q));
        }
    }
    edges.sort_unstable();
    let (mut open_edges, mut bad_edges) = (0, 0);
    for uses in edges.chunk_by(|a, b| a.0 == b.0) {
        let forward = uses.iter().filter(|e| e.1).count();
        if forward * 2 != uses.len() {
            if uses.len() == 1 {
                open_edges += 1;
            } else {
                bad_edges += 1;
            }
        }
    }
    MeshCheck {
        min,
        max,
        area,
        signed_volume: volume,
        open_edges,
        bad_edges,
    }
}
