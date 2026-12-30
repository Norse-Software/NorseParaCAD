//! Export and print checks (F14.6) on a plain triangle mesh.
//!
//! Nothing here knows about the skin type: a [`Mesh`] is a list of points and a list of
//! triangles (indices into the points, counter-clockwise seen from outside). Units are
//! millimetres, Z is up.
//!
//! * health report ([`health`]): watertight, winding, self-intersections, degenerate
//!   triangles, duplicate vertices, shells, volume, area, bounding box;
//! * wall thickness ([`wall_thickness`]) and overhangs ([`overhangs`]);
//! * repair ([`weld_vertices`], [`fix_winding`], [`drop_degenerate`]);
//! * writers (binary STL, 3MF, OBJ with MTL, glTF binary) in [`writers`], and [`export_all`].

pub mod writers;

use std::collections::HashMap;

pub use writers::{
    ExportError, ExportFormat, Material, export_all, glb_bytes, mtl_text, obj_text, stl_ascii,
    stl_bytes, three_mf_bytes,
};

pub type P3 = [f64; 3];

/// A plain triangle mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub points: Vec<P3>,
    pub triangles: Vec<[u32; 3]>,
}

pub(crate) fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}

impl Mesh {
    pub fn new(points: Vec<P3>, triangles: Vec<[u32; 3]>) -> Self {
        Mesh { points, triangles }
    }

    /// The three corner points of a triangle. The indices must be in range
    /// (see [`Mesh::check_indices`]).
    pub fn corners(&self, t: usize) -> [P3; 3] {
        let [a, b, c] = self.triangles[t];
        [
            self.points[a as usize],
            self.points[b as usize],
            self.points[c as usize],
        ]
    }

    /// The first triangle that refers to a missing point, if any.
    pub fn check_indices(&self) -> Result<(), usize> {
        let n = self.points.len() as u32;
        match self
            .triangles
            .iter()
            .position(|t| t.iter().any(|&i| i >= n))
        {
            Some(t) => Err(t),
            None => Ok(()),
        }
    }

    /// Unnormalised normal (twice the area, direction by the winding).
    pub fn raw_normal(&self, t: usize) -> P3 {
        let [a, b, c] = self.corners(t);
        cross(sub(b, a), sub(c, a))
    }

    pub fn triangle_area(&self, t: usize) -> f64 {
        0.5 * norm(self.raw_normal(t))
    }

    /// Unit normal, or `None` for a triangle without area.
    pub fn unit_normal(&self, t: usize) -> Option<P3> {
        let n = self.raw_normal(t);
        let l = norm(n);
        if l > 0.0 {
            Some([n[0] / l, n[1] / l, n[2] / l])
        } else {
            None
        }
    }

    pub fn centroid(&self, t: usize) -> P3 {
        let [a, b, c] = self.corners(t);
        [
            (a[0] + b[0] + c[0]) / 3.0,
            (a[1] + b[1] + c[1]) / 3.0,
            (a[2] + b[2] + c[2]) / 3.0,
        ]
    }

    /// Total surface area.
    pub fn area(&self) -> f64 {
        (0..self.triangles.len())
            .map(|t| self.triangle_area(t))
            .sum()
    }

    /// Signed volume by the divergence theorem. Positive when the surface is closed and
    /// the triangles face outwards.
    pub fn signed_volume(&self) -> f64 {
        (0..self.triangles.len())
            .map(|t| {
                let [a, b, c] = self.corners(t);
                dot(a, cross(b, c)) / 6.0
            })
            .sum()
    }

    pub fn bounding_box(&self) -> Option<(P3, P3)> {
        let first = *self.points.first()?;
        let mut lo = first;
        let mut hi = first;
        for p in &self.points {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    }

    fn diagonal(&self) -> f64 {
        self.bounding_box()
            .map_or(0.0, |(lo, hi)| norm(sub(hi, lo)))
    }
}

// ---------------------------------------------------------------------------------------
// Welding (also the base of the health report)
// ---------------------------------------------------------------------------------------

/// Map every point to the first point within `tol` of it. Returns the map and the kept
/// points. The search looks at the 27 grid cells around a point (cell size `tol`), so the
/// cost is linear in the number of points for a sane mesh. Merging is by first fit, so a
/// long chain of points each `tol` apart is not collapsed into one.
fn weld_map(points: &[P3], tol: f64) -> (Vec<u32>, Vec<P3>) {
    let tol = if tol > 0.0 { tol } else { f64::MIN_POSITIVE };
    let cell = |p: P3| -> [i64; 3] {
        [
            (p[0] / tol).floor() as i64,
            (p[1] / tol).floor() as i64,
            (p[2] / tol).floor() as i64,
        ]
    };
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    let mut kept: Vec<P3> = Vec::new();
    let mut map = Vec::with_capacity(points.len());
    for &p in points {
        let c = cell(p);
        let mut found = None;
        'search: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let key = [
                        c[0].saturating_add(dx),
                        c[1].saturating_add(dy),
                        c[2].saturating_add(dz),
                    ];
                    if let Some(list) = grid.get(&key) {
                        for &k in list {
                            if norm(sub(kept[k as usize], p)) <= tol {
                                found = Some(k);
                                break 'search;
                            }
                        }
                    }
                }
            }
        }
        let id = found.unwrap_or_else(|| {
            let id = kept.len() as u32;
            kept.push(p);
            grid.entry(c).or_default().push(id);
            id
        });
        map.push(id);
    }
    (map, kept)
}

/// Weld points closer than `tol` (millimetres). Triangles keep their order; a triangle
/// that collapses keeps repeated indices (use [`drop_degenerate`] afterwards).
pub fn weld_vertices(mesh: &Mesh, tol: f64) -> Mesh {
    let (map, points) = weld_map(&mesh.points, tol);
    let triangles = mesh
        .triangles
        .iter()
        .map(|t| t.map(|i| map[i as usize]))
        .collect();
    Mesh { points, triangles }
}

/// Remove triangles that have a repeated corner index or an area at or below `min_area`
/// (square millimetres). Points are left alone.
pub fn drop_degenerate(mesh: &Mesh, min_area: f64) -> Mesh {
    let triangles = (0..mesh.triangles.len())
        .filter(|&t| !is_degenerate(mesh, t, min_area))
        .map(|t| mesh.triangles[t])
        .collect();
    Mesh {
        points: mesh.points.clone(),
        triangles,
    }
}

fn is_degenerate(mesh: &Mesh, t: usize, min_area: f64) -> bool {
    let [a, b, c] = mesh.triangles[t];
    a == b || b == c || a == c || mesh.triangle_area(t) <= min_area
}

type EdgeKey = (u32, u32);

fn edge_key(a: u32, b: u32) -> EdgeKey {
    if a < b { (a, b) } else { (b, a) }
}

/// Edge to triangle lists on the given (welded) corner ids; skips the triangles in `skip`.
fn edge_table(tris: &[[u32; 3]], skip: &[bool]) -> HashMap<EdgeKey, Vec<u32>> {
    let mut table: HashMap<EdgeKey, Vec<u32>> = HashMap::new();
    for (t, tri) in tris.iter().enumerate() {
        if skip[t] {
            continue;
        }
        for k in 0..3 {
            table
                .entry(edge_key(tri[k], tri[(k + 1) % 3]))
                .or_default()
                .push(t as u32);
        }
    }
    table
}

/// Make the winding of every connected piece consistent (neighbours across a manifold
/// edge traverse it in opposite directions) and turn the mesh inside out if the total
/// signed volume is negative. Points that are equal within `tol` count as the same point
/// when finding neighbours, but the output keeps the input points and only reorders
/// triangle corners.
///
/// Limit: the outward decision is for the mesh as a whole, because a cavity shell inside a
/// solid is correctly wound inwards and cannot be told from a reversed solid by itself.
pub fn fix_winding(mesh: &Mesh, tol: f64) -> Mesh {
    let (map, _) = weld_map(&mesh.points, tol);
    let wtris: Vec<[u32; 3]> = mesh
        .triangles
        .iter()
        .map(|t| t.map(|i| map[i as usize]))
        .collect();
    let skip: Vec<bool> = wtris
        .iter()
        .map(|t| t[0] == t[1] || t[1] == t[2] || t[0] == t[2])
        .collect();
    let table = edge_table(&wtris, &skip);
    let mut flip = vec![false; wtris.len()];
    let mut seen = vec![false; wtris.len()];
    for start in 0..wtris.len() {
        if seen[start] || skip[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        while let Some(t) = stack.pop() {
            for k in 0..3 {
                let (u, v) = (wtris[t][k], wtris[t][(k + 1) % 3]);
                // direction of this edge as t is written now
                let (du, dv) = if flip[t] { (v, u) } else { (u, v) };
                let list = &table[&edge_key(u, v)];
                if list.len() != 2 {
                    continue;
                }
                let n = if list[0] as usize == t {
                    list[1]
                } else {
                    list[0]
                } as usize;
                if seen[n] {
                    continue;
                }
                seen[n] = true;
                // the neighbour must run the other way: flip it if it runs the same way
                flip[n] = (0..3).any(|j| wtris[n][j] == du && wtris[n][(j + 1) % 3] == dv);
                stack.push(n);
            }
        }
    }
    let apply = |flip: &[bool]| -> Mesh {
        let triangles = mesh
            .triangles
            .iter()
            .zip(flip)
            .map(|(t, &f)| if f { [t[0], t[2], t[1]] } else { *t })
            .collect();
        Mesh {
            points: mesh.points.clone(),
            triangles,
        }
    };
    let out = apply(&flip);
    if out.signed_volume() < 0.0 {
        let all: Vec<bool> = flip.iter().map(|f| !f).collect();
        return apply(&all);
    }
    out
}

// ---------------------------------------------------------------------------------------
// Health report
// ---------------------------------------------------------------------------------------

/// Result of [`health`].
#[derive(Clone, Debug, PartialEq)]
pub struct Health {
    pub vertex_count: usize,
    pub triangle_count: usize,
    /// Points that coincide (within the tolerance) with an earlier point.
    pub duplicate_vertices: usize,
    /// Triangles with a repeated corner or (almost) no area.
    pub degenerate_triangles: Vec<u32>,
    /// Edges used by one triangle only (holes).
    pub boundary_edges: usize,
    /// Edges used by three or more triangles.
    pub non_manifold_edges: usize,
    /// Edges used twice in the same direction (a neighbour with flipped winding).
    pub inconsistent_edges: usize,
    /// Every edge is used by exactly two triangles.
    pub watertight: bool,
    /// No edge is traversed twice in the same direction.
    pub consistent_winding: bool,
    /// Consistent winding and positive signed volume: the faces point outwards.
    pub outward: bool,
    /// Pairs of triangles that cross each other (see [`count_self_intersections`]).
    pub self_intersections: usize,
    /// Connected pieces (triangles that share a point).
    pub shells: usize,
    pub volume: f64,
    pub area: f64,
    pub bbox: Option<(P3, P3)>,
}

impl Health {
    /// Fit to print: closed, outward, no crossings, no degenerate triangles.
    pub fn printable(&self) -> bool {
        self.watertight
            && self.outward
            && self.self_intersections == 0
            && self.degenerate_triangles.is_empty()
    }
}

/// Analyse a mesh. Points closer than `tol` count as one point for the edge, shell and
/// crossing tests, so duplicate vertices are reported separately and do not make a closed
/// mesh look open. Triangles with a repeated (welded) corner or an area at or below
/// `tol * tol` are listed as degenerate and left out of the edge tests.
///
/// Cost: the weld and edge passes are linear; the crossing test is the expensive one
/// (see [`count_self_intersections`]).
pub fn health(mesh: &Mesh, tol: f64) -> Health {
    let (map, welded) = weld_map(&mesh.points, tol);
    let wtris: Vec<[u32; 3]> = mesh
        .triangles
        .iter()
        .map(|t| t.map(|i| map[i as usize]))
        .collect();
    let degenerate: Vec<u32> = (0..mesh.triangles.len())
        .filter(|&t| {
            let w = wtris[t];
            w[0] == w[1] || w[1] == w[2] || w[0] == w[2] || mesh.triangle_area(t) <= tol * tol
        })
        .map(|t| t as u32)
        .collect();
    let mut skip = vec![false; wtris.len()];
    for &d in &degenerate {
        skip[d as usize] = true;
    }
    let table = edge_table(&wtris, &skip);
    let mut boundary = 0;
    let mut non_manifold = 0;
    let mut inconsistent = 0;
    for (&(a, b), list) in &table {
        match list.len() {
            1 => boundary += 1,
            2 => {
                // how many of the two triangles run a -> b
                let forward = list
                    .iter()
                    .filter(|&&t| {
                        let w = wtris[t as usize];
                        (0..3).any(|j| w[j] == a && w[(j + 1) % 3] == b)
                    })
                    .count();
                if forward != 1 {
                    inconsistent += 1;
                }
            }
            _ => non_manifold += 1,
        }
    }
    let volume = mesh.signed_volume();
    let watertight = !mesh.triangles.is_empty() && boundary == 0 && non_manifold == 0;
    let consistent = inconsistent == 0;
    let welded_mesh = Mesh {
        points: welded,
        triangles: wtris,
    };
    Health {
        vertex_count: mesh.points.len(),
        triangle_count: mesh.triangles.len(),
        duplicate_vertices: mesh.points.len() - welded_mesh.points.len(),
        degenerate_triangles: degenerate,
        boundary_edges: boundary,
        non_manifold_edges: non_manifold,
        inconsistent_edges: inconsistent,
        watertight,
        consistent_winding: consistent,
        outward: consistent && volume > 0.0,
        self_intersections: count_self_intersections(&welded_mesh, &skip),
        shells: count_shells(&welded_mesh, &skip),
        volume,
        area: mesh.area(),
        bbox: mesh.bounding_box(),
    }
}

fn count_shells(mesh: &Mesh, skip: &[bool]) -> usize {
    let n = mesh.points.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut used = vec![false; n];
    for (t, tri) in mesh.triangles.iter().enumerate() {
        if skip[t] {
            continue;
        }
        for &i in tri {
            used[i as usize] = true;
        }
        let a = find(&mut parent, tri[0] as usize);
        for &i in &tri[1..] {
            let b = find(&mut parent, i as usize);
            if a != b {
                parent[b] = a;
            }
        }
    }
    let mut roots = std::collections::HashSet::new();
    for (i, &u) in used.iter().enumerate() {
        if u {
            roots.insert(find(&mut parent, i));
        }
    }
    roots.len()
}

const EPS: f64 = 1e-9;

/// Does the segment p..q pass through the triangle (border included, so a hit exactly on
/// a mesh diagonal is not lost)? Parallel (including coplanar) segments never count, and
/// a segment that only ends on the triangle's plane is not a crossing.
pub(crate) fn segment_hits_triangle(p: P3, q: P3, tri: [P3; 3]) -> bool {
    let d = sub(q, p);
    match ray_triangle(p, d, tri) {
        Some((t, u, v)) => t > EPS && t < 1.0 - EPS && u >= -EPS && v >= -EPS && u + v <= 1.0 + EPS,
        None => false,
    }
}

/// Moeller-Trumbore, both sides. Returns (t, u, v) of the line `o + t d`.
fn ray_triangle(o: P3, d: P3, tri: [P3; 3]) -> Option<(f64, f64, f64)> {
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let h = cross(d, e2);
    let det = dot(e1, h);
    let scale = norm(e1) * norm(e2) * norm(d);
    if scale == 0.0 || det.abs() <= 1e-12 * scale {
        return None;
    }
    let f = 1.0 / det;
    let s = sub(o, tri[0]);
    let u = f * dot(s, h);
    let q = cross(s, e1);
    let v = f * dot(d, q);
    let t = f * dot(e2, q);
    Some((t, u, v))
}

pub(crate) fn triangles_cross(a: [P3; 3], b: [P3; 3]) -> bool {
    (0..3).any(|k| segment_hits_triangle(a[k], a[(k + 1) % 3], b))
        || (0..3).any(|k| segment_hits_triangle(b[k], b[(k + 1) % 3], a))
}

/// Count pairs of triangles that cross each other. Pairs that share a point are skipped
/// (neighbours touch by definition), coplanar overlaps and pure touching are not counted,
/// triangles flagged in `skip` are ignored (`skip` has one flag per triangle).
///
/// Cost: triangles are sorted by their smallest x and swept, so a pair is only examined
/// when the x ranges overlap, then a box test on y and z, then the exact test (six
/// segment-triangle tests). Worst case (everything overlapping in x) is O(n^2) pairs;
/// for a typical part it is far less, but a million-triangle mesh is slow.
pub fn count_self_intersections(mesh: &Mesh, skip: &[bool]) -> usize {
    let n = mesh.triangles.len();
    let boxes: Vec<(P3, P3)> = (0..n)
        .map(|t| {
            let c = mesh.corners(t);
            let mut lo = c[0];
            let mut hi = c[0];
            for p in &c {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            (lo, hi)
        })
        .collect();
    let mut order: Vec<usize> = (0..n).filter(|&t| !skip[t]).collect();
    order.sort_by(|&a, &b| boxes[a].0[0].total_cmp(&boxes[b].0[0]));
    let mut count = 0;
    for (i, &a) in order.iter().enumerate() {
        for &b in &order[i + 1..] {
            if boxes[b].0[0] > boxes[a].1[0] {
                break;
            }
            if (1..3).any(|k| boxes[b].0[k] > boxes[a].1[k] || boxes[a].0[k] > boxes[b].1[k]) {
                continue;
            }
            let (ta, tb) = (mesh.triangles[a], mesh.triangles[b]);
            if ta.iter().any(|i| tb.contains(i)) {
                continue;
            }
            if triangles_cross(mesh.corners(a), mesh.corners(b)) {
                count += 1;
            }
        }
    }
    count
}

// ---------------------------------------------------------------------------------------
// Wall thickness
// ---------------------------------------------------------------------------------------

/// Result of [`wall_thickness`].
#[derive(Clone, Debug, PartialEq)]
pub struct ThicknessReport {
    /// Per triangle: distance along the inverse normal to the first surface hit, or `None`
    /// (no hit, or a triangle without area).
    pub per_triangle: Vec<Option<f64>>,
    /// Smallest value in `per_triangle`.
    pub min: Option<f64>,
    /// Triangles whose thickness is below the limit.
    pub thin: Vec<u32>,
    pub limit: f64,
}

/// Default minimum wall for common printers, millimetres.
pub const DEFAULT_MIN_WALL: f64 = 1.2;

/// Local thickness: from every triangle centroid a ray goes inwards (against the normal;
/// the mesh must face outwards, see [`fix_winding`]) and the first surface it meets gives
/// the thickness there. Triangles thinner than `limit` are listed.
///
/// This is a sampling check: one ray per triangle, so a thin spot between two centroids
/// can be missed on a coarse mesh, and an oblique wall measures its distance along the
/// normal, not its smallest distance.
///
/// Cost: O(n^2) (every ray against every triangle, no acceleration structure).
pub fn wall_thickness(mesh: &Mesh, limit: f64) -> ThicknessReport {
    let n = mesh.triangles.len();
    let min_t = 1e-9 * mesh.diagonal().max(1.0);
    let mut per = Vec::with_capacity(n);
    for t in 0..n {
        let Some(nrm) = mesh.unit_normal(t) else {
            per.push(None);
            continue;
        };
        let o = mesh.centroid(t);
        let d = [-nrm[0], -nrm[1], -nrm[2]];
        let mut best: Option<f64> = None;
        for s in 0..n {
            if s == t {
                continue;
            }
            if let Some((dist, u, v)) = ray_triangle(o, d, mesh.corners(s)) {
                let inside = u >= -EPS && v >= -EPS && u + v <= 1.0 + EPS;
                if inside && dist > min_t && best.is_none_or(|b| dist < b) {
                    best = Some(dist);
                }
            }
        }
        per.push(best);
    }
    let min = per.iter().flatten().copied().reduce(f64::min);
    let thin = per
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_some_and(|x| x < limit))
        .map(|(i, _)| i as u32)
        .collect();
    ThicknessReport {
        per_triangle: per,
        min,
        thin,
        limit,
    }
}

// ---------------------------------------------------------------------------------------
// Overhangs
// ---------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct OverhangOptions {
    /// Direction the print grows in (the bed normal). Default Z up.
    pub build_direction: P3,
    /// Largest overhang that prints without support, in degrees measured from the
    /// vertical (a vertical wall is 0, a flat ceiling is 90). Default 45.
    pub max_angle_deg: f64,
    /// Height of the bed along the build direction; `None` uses the lowest point.
    pub bed_height: Option<f64>,
    /// Faces whose corners are all within this distance of the bed lie on it.
    pub bed_tolerance: f64,
}

impl Default for OverhangOptions {
    fn default() -> Self {
        OverhangOptions {
            build_direction: [0.0, 0.0, 1.0],
            max_angle_deg: 45.0,
            bed_height: None,
            bed_tolerance: 1e-6,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverhangReport {
    /// Triangles that need support.
    pub triangles: Vec<u32>,
    /// Their total area, square millimetres.
    pub area: f64,
}

/// Faces that point downwards more than the limit allows and do not sit on the bed. A
/// face needs support when the angle between its normal and the downward direction is
/// less than `90 - max_angle_deg`. The test is per triangle; it does not check whether
/// something below already supports the face.
pub fn overhangs(mesh: &Mesh, opt: &OverhangOptions) -> OverhangReport {
    let l = norm(opt.build_direction);
    let up = if l > 0.0 {
        [
            opt.build_direction[0] / l,
            opt.build_direction[1] / l,
            opt.build_direction[2] / l,
        ]
    } else {
        [0.0, 0.0, 1.0]
    };
    let bed = opt
        .bed_height
        .or_else(|| mesh.points.iter().map(|&p| dot(p, up)).reduce(f64::min))
        .unwrap_or(0.0);
    let cos_limit = (90.0 - opt.max_angle_deg).to_radians().cos();
    let mut triangles = Vec::new();
    let mut area = 0.0;
    for t in 0..mesh.triangles.len() {
        let Some(nrm) = mesh.unit_normal(t) else {
            continue;
        };
        let down = -dot(nrm, up);
        if down <= cos_limit {
            continue;
        }
        let on_bed = mesh
            .corners(t)
            .iter()
            .all(|&p| (dot(p, up) - bed).abs() <= opt.bed_tolerance);
        if on_bed {
            continue;
        }
        triangles.push(t as u32);
        area += mesh.triangle_area(t);
    }
    OverhangReport { triangles, area }
}
