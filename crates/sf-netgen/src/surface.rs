//! The closed triangle surface a solid is meshed from, and the checks it must pass before it goes
//! to the mesher. Netgen does not report most of these problems itself: an inward-facing surface
//! gives "success" with no elements, and an open one only a line on the console.

use std::collections::HashMap;

/// A triangle surface: points and triangles (three point numbers each, counter-clockwise seen
/// from outside, so the normals point out of the solid).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceMesh {
    /// Point coordinates.
    pub verts: Vec<[f64; 3]>,
    /// Triangles: point numbers into `verts`.
    pub tris: Vec<[u32; 3]>,
}

/// What is wrong with a surface, found before meshing.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SurfaceError {
    /// No points or no triangles.
    #[error("the surface is empty")]
    Empty,
    /// A point that is not a finite number.
    #[error("point {0} is not a finite number")]
    NotFinite(usize),
    /// A triangle names a point that does not exist.
    #[error("triangle {tri} names point {point}, but there are {points} points")]
    BadIndex {
        /// The triangle.
        tri: usize,
        /// The point number it names.
        point: u32,
        /// How many points there are.
        points: usize,
    },
    /// Triangles with no area (a repeated point, or three points on a line).
    #[error("{count} triangles have no area (the first is triangle {first})")]
    Degenerate {
        /// How many.
        count: usize,
        /// The first one.
        first: usize,
    },
    /// Edges with only one triangle: the surface has holes (or points that should be one point
    /// are listed twice: weld them first with `SurfaceMesh::welded`).
    #[error(
        "the surface is not closed: {count} edges belong to one triangle only (the first joins {at:?})"
    )]
    OpenEdges {
        /// How many.
        count: usize,
        /// The coordinates of the first such edge's ends.
        at: [[f64; 3]; 2],
    },
    /// Edges with more than two triangles (bodies touching along an edge, or internal walls).
    #[error("{count} edges belong to more than two triangles (the first joins {at:?})")]
    NonManifold {
        /// How many.
        count: usize,
        /// The coordinates of the first such edge's ends.
        at: [[f64; 3]; 2],
    },
    /// Neighbouring triangles listed in opposite directions: some normals point in, some out.
    #[error(
        "the triangles are not oriented consistently: {count} edges are run the same way by both of their triangles"
    )]
    Inconsistent {
        /// How many edges.
        count: usize,
    },
    /// The surface encloses no volume.
    #[error("the surface encloses no volume")]
    ZeroVolume,
}

/// What the checks found on a surface that passed them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSummary {
    /// The enclosed volume (positive after any fix).
    pub volume: f64,
    /// Whether every triangle was turned round because all normals pointed inwards.
    pub flipped: bool,
    /// The length of the bounding box diagonal.
    pub diagonal: f64,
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

impl SurfaceMesh {
    /// The surface of the box `min..max`: 8 points, 12 triangles, normals outwards.
    pub fn cuboid(min: [f64; 3], max: [f64; 3]) -> SurfaceMesh {
        let verts = (0..8)
            .map(|i| {
                [
                    if i & 1 == 0 { min[0] } else { max[0] },
                    if i & 2 == 0 { min[1] } else { max[1] },
                    if i & 4 == 0 { min[2] } else { max[2] },
                ]
            })
            .collect();
        // two triangles per side, counter-clockwise seen from outside
        let quads: [[u32; 4]; 6] = [
            [0, 2, 3, 1], // z = min
            [4, 5, 7, 6], // z = max
            [0, 1, 5, 4], // y = min
            [2, 6, 7, 3], // y = max
            [0, 4, 6, 2], // x = min
            [1, 3, 7, 5], // x = max
        ];
        let tris = quads
            .iter()
            .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
            .collect();
        SurfaceMesh { verts, tris }
    }

    /// The smallest box around the points: `(min, max)`, or `None` without points.
    pub fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let first = *self.verts.first()?;
        let mut lo = first;
        let mut hi = first;
        for p in &self.verts {
            for d in 0..3 {
                lo[d] = lo[d].min(p[d]);
                hi[d] = hi[d].max(p[d]);
            }
        }
        Some((lo, hi))
    }

    /// The enclosed volume by the divergence theorem: the sum over the triangles of
    /// `a . (b x c) / 6`. Positive when the normals point outwards.
    pub fn signed_volume(&self) -> f64 {
        self.tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.verts[i as usize]);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    /// The same surface with every triangle turned round (normals reversed).
    pub fn flipped(&self) -> SurfaceMesh {
        SurfaceMesh {
            verts: self.verts.clone(),
            tris: self.tris.iter().map(|t| [t[0], t[2], t[1]]).collect(),
        }
    }

    /// The same surface with points closer than `tol` to each other merged into one (the first
    /// of them), and triangles that lose a corner by it removed. Surfaces made face by face
    /// list the points on shared edges once per face; this makes them one closed surface.
    pub fn welded(&self, tol: f64) -> SurfaceMesh {
        let tol = if tol > 0.0 && tol.is_finite() {
            tol
        } else {
            0.0
        };
        let cell = |p: [f64; 3]| -> [i64; 3] {
            if tol > 0.0 {
                p.map(|c| (c / tol).floor() as i64)
            } else {
                p.map(|c| c.to_bits() as i64)
            }
        };
        let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        let mut verts: Vec<[f64; 3]> = Vec::new();
        let mut map = Vec::with_capacity(self.verts.len());
        for &p in &self.verts {
            let c = cell(p);
            let mut found = None;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if tol == 0.0 && (dx, dy, dz) != (0, 0, 0) {
                            continue;
                        }
                        let key = [c[0] + dx, c[1] + dy, c[2] + dz];
                        for &i in grid.get(&key).map(Vec::as_slice).unwrap_or(&[]) {
                            let d = sub(verts[i as usize], p);
                            if dot(d, d) <= tol * tol {
                                found = Some(i);
                                break 'search;
                            }
                        }
                    }
                }
            }
            let i = match found {
                Some(i) => i,
                None => {
                    let i = verts.len() as u32;
                    verts.push(p);
                    grid.entry(c).or_default().push(i);
                    i
                }
            };
            map.push(i);
        }
        let tris = self
            .tris
            .iter()
            .filter_map(|t| {
                let m = t.map(|i| map.get(i as usize).copied().unwrap_or(u32::MAX));
                (m[0] != m[1] && m[1] != m[2] && m[0] != m[2]).then_some(m)
            })
            .collect();
        SurfaceMesh { verts, tris }
    }

    /// Check the surface for meshing and fix what can be fixed safely: when every triangle is
    /// consistently oriented but the enclosed volume is negative (all normals inwards), the
    /// triangles are turned round. Returns the surface to mesh and what was found.
    ///
    /// Checks, in order: not empty; finite points; triangle indices in range; no triangle
    /// without area (relative to the size of the surface); no edge with more than two
    /// triangles (manifold); no edge with only one (closed); the two triangles at every edge run it in opposite
    /// directions (consistent orientation); a volume that is not zero.
    pub fn prepared(&self) -> Result<(SurfaceMesh, SurfaceSummary), SurfaceError> {
        if self.verts.is_empty() || self.tris.is_empty() {
            return Err(SurfaceError::Empty);
        }
        if let Some(i) = self
            .verts
            .iter()
            .position(|p| p.iter().any(|c| !c.is_finite()))
        {
            return Err(SurfaceError::NotFinite(i));
        }
        let n = self.verts.len();
        for (tri, t) in self.tris.iter().enumerate() {
            if let Some(&point) = t.iter().find(|&&i| i as usize >= n) {
                return Err(SurfaceError::BadIndex {
                    tri,
                    point,
                    points: n,
                });
            }
        }
        let (lo, hi) = self.bounds().ok_or(SurfaceError::Empty)?;
        let d = sub(hi, lo);
        let diagonal = dot(d, d).sqrt();
        // twice the area below this (relative to the diagonal squared) counts as no area
        let tiny_area = 1e-12 * diagonal * diagonal;
        let degenerate: Vec<usize> = self
            .tris
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                let [a, b, c] = t.map(|i| self.verts[i as usize]);
                let nrm = cross(sub(b, a), sub(c, a));
                t[0] == t[1] || t[1] == t[2] || t[0] == t[2] || dot(nrm, nrm).sqrt() <= tiny_area
            })
            .map(|(i, _)| i)
            .collect();
        if let Some(&first) = degenerate.first() {
            return Err(SurfaceError::Degenerate {
                count: degenerate.len(),
                first,
            });
        }
        // every directed edge a -> b, counted per undirected edge
        let mut uses: HashMap<(u32, u32), (usize, usize)> = HashMap::new();
        for t in &self.tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let e = uses.entry((a.min(b), a.max(b))).or_insert((0, 0));
                if a < b {
                    e.0 += 1;
                } else {
                    e.1 += 1;
                }
            }
        }
        let ends = |e: &(u32, u32)| [self.verts[e.0 as usize], self.verts[e.1 as usize]];
        let mut keys: Vec<&(u32, u32)> = uses.keys().collect();
        keys.sort_unstable();
        let many: Vec<&(u32, u32)> = keys
            .iter()
            .copied()
            .filter(|e| uses[e].0 + uses[e].1 > 2)
            .collect();
        if let Some(e) = many.first() {
            return Err(SurfaceError::NonManifold {
                count: many.len(),
                at: ends(e),
            });
        }
        let open: Vec<&(u32, u32)> = keys
            .iter()
            .copied()
            .filter(|e| uses[e].0 + uses[e].1 == 1)
            .collect();
        if let Some(e) = open.first() {
            return Err(SurfaceError::OpenEdges {
                count: open.len(),
                at: ends(e),
            });
        }
        let same_way = uses.values().filter(|&&(f, b)| f != 1 || b != 1).count();
        if same_way > 0 {
            return Err(SurfaceError::Inconsistent { count: same_way });
        }
        let volume = self.signed_volume();
        if volume.abs() <= 1e-12 * diagonal * diagonal * diagonal {
            return Err(SurfaceError::ZeroVolume);
        }
        if volume < 0.0 {
            Ok((
                self.flipped(),
                SurfaceSummary {
                    volume: -volume,
                    flipped: true,
                    diagonal,
                },
            ))
        } else {
            Ok((
                self.clone(),
                SurfaceSummary {
                    volume,
                    flipped: false,
                    diagonal,
                },
            ))
        }
    }
}
