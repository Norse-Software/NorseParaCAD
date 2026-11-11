//! The meshing policy measured in `docs/ANALYSIS.md` ("Netgen meshes through sf-fem"): how fine
//! to mesh (`size_rules`) and what to do with a mesh of poor quality (`mesh_with_quality`). Pure
//! logic: the mesher is anything that implements `SurfaceMesher`, so the branches are tested with
//! a fake.

use sf_fem::quality::{self, QualityLimits, QualityReport, Verdict};
use sf_fem::{Control, NoControl, Point, TetMesh};

use crate::mesher::{MeshInfo, MeshOptions, Mesher, NetgenError, RefineBox, RefinePoint};
use crate::refine::{RefineSurface, Tri};
use crate::surface::SurfaceMesh;
use crate::wall::{ThinWall, WallThickness};

/// The global element size is the bounding box diagonal divided by this.
pub const DIAGONAL_DIVISOR: f64 = 20.0;
/// A curved face of radius `r` gets elements of `r / CURVED_DIVISOR` (about 1 % on the stress
/// concentration at a hole; `r / 10` gives about 0.5 %).
pub const CURVED_DIVISOR: f64 = 5.0;
/// Faces with loads or supports get `maxh / LOAD_DIVISOR`.
pub const LOAD_DIVISOR: f64 = 2.0;
/// Re-meshes with half the element size after a mesh with inverted elements.
pub const MAX_REJECT_REMESHES: usize = 1;
/// Re-meshes with a refinement point after a mesh with very flat elements.
pub const MAX_POOR_REMESHES: usize = 2;

/// An axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bbox {
    /// Lower corner.
    pub min: [f64; 3],
    /// Upper corner.
    pub max: [f64; 3],
}

impl Bbox {
    /// The length of the diagonal.
    pub fn diagonal(&self) -> f64 {
        (0..3)
            .map(|d| (self.max[d] - self.min[d]).powi(2))
            .sum::<f64>()
            .sqrt()
    }

    /// The box grown by `d` on every side.
    pub fn grown(&self, d: f64) -> Bbox {
        Bbox {
            min: self.min.map(|c| c - d),
            max: self.max.map(|c| c + d),
        }
    }
}

/// A cylindrical, conical, spherical or toroidal face: its (smallest) radius and its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvedFace {
    /// Radius (the smaller one for a torus).
    pub radius: f64,
    /// The face's bounding box.
    pub bbox: Bbox,
}

/// The element sizes for a solid:
/// * global `maxh = min(bbox_diag / 20, thinnest_wall)` (the wall when given and positive);
/// * every curved face of radius `r`: a box around it (its bounding box grown by `r`) with
///   size `r / 5`;
/// * every face with a load or support: its bounding box grown by `maxh / 2`, with size
///   `maxh / 2` (grown so a flat face still gives a box).
///
/// Grading and node cap are the defaults.
///
/// A box covers the face's whole bounding box at the fine size, which for a small round on a
/// large part is millions of samples (`MeshOptions::validate` refuses it): the stress check uses
/// `surface_rules`, which refines on the faces themselves.
pub fn size_rules(
    bbox_diag: f64,
    thinnest_wall: Option<f64>,
    curved: &[CurvedFace],
    loads_supports: &[Bbox],
) -> MeshOptions {
    let maxh = global_size(bbox_diag, thinnest_wall);
    let mut options = MeshOptions::new(maxh);
    for c in curved.iter().filter(|c| c.radius > 0.0) {
        let b = c.bbox.grown(c.radius);
        options.boxes.push(RefineBox {
            min: b.min,
            max: b.max,
            h: c.radius / CURVED_DIVISOR,
        });
    }
    let h = maxh / LOAD_DIVISOR;
    for f in loads_supports {
        let b = f.grown(h);
        options.boxes.push(RefineBox {
            min: b.min,
            max: b.max,
            h,
        });
    }
    options
}

/// A refinement is never finer than this fraction of the global element size: a small round
/// on a large part (a 2 mm round where the elements are 8 mm) would otherwise ask for elements
/// of a tenth of the round's radius along the whole rim and take most of the node budget for a
/// face that is rarely where the stress is.
pub const MIN_REFINE_FRACTION: f64 = 0.1;

/// The global element size of the size rules: `min(bbox_diag / 20, thinnest_wall)` (the wall
/// when given, positive and finite).
pub fn global_size(bbox_diag: f64, thinnest_wall: Option<f64>) -> f64 {
    let mut maxh = bbox_diag / DIAGONAL_DIVISOR;
    if let Some(t) = thinnest_wall.filter(|t| *t > 0.0 && t.is_finite()) {
        maxh = maxh.min(t);
    }
    maxh
}

/// A cylindrical, conical, spherical or toroidal face as its triangles, with its (smallest)
/// radius.
#[derive(Clone, Debug, PartialEq)]
pub struct CurvedSurface {
    /// Radius (the smaller one for a torus).
    pub radius: f64,
    /// The face's triangles.
    pub tris: Vec<Tri>,
}

/// The element sizes for a solid with the global size `maxh` (`global_size`, or a size the
/// person gave), refined on the faces themselves (`RefineSurface`) rather than in their bounding
/// boxes:
/// * every curved face of radius `r`: size `max(r / 5, maxh * MIN_REFINE_FRACTION)`, when that
///   is below `maxh`;
/// * every face with a load or support: size `maxh / 2`.
///
/// The number of size samples grows with the area of the faces, and the sizes around them
/// follow from the grading. Grading and node cap are the defaults.
pub fn surface_rules(
    maxh: f64,
    curved: &[CurvedSurface],
    loads_supports: &[Vec<Tri>],
) -> MeshOptions {
    let mut options = MeshOptions::new(maxh);
    let floor = maxh * MIN_REFINE_FRACTION;
    for c in curved
        .iter()
        .filter(|c| c.radius > 0.0 && !c.tris.is_empty())
    {
        let h = (c.radius / CURVED_DIVISOR).max(floor);
        if h < maxh {
            options.surfaces.push(RefineSurface {
                tris: c.tris.clone(),
                h,
            });
        }
    }
    for f in loads_supports.iter().filter(|f| !f.is_empty()) {
        options.surfaces.push(RefineSurface {
            tris: f.clone(),
            h: maxh / LOAD_DIVISOR,
        });
    }
    options
}

/// The stress check's size rules aim at this many elements across a wall: a wall of thickness `t`
/// is meant to get elements of `t / WALL_DIVISOR` where that is finer than the global size.
pub const WALL_DIVISOR: f64 = 2.5;

/// Netgen's elements come out larger than the size asked for (the mean corner edge of the
/// elements across the ribs of the bearing housing of `sf-analysis/tests/fem_housing.rs` was 1.2
/// to 1.6 times it), so a wall asks for `t / (WALL_DIVISOR * NETGEN_SIZE_FACTOR)`.
pub const NETGEN_SIZE_FACTOR: f64 = 1.3;

/// The divisor `add_wall_rules` is given by the stress check: `WALL_DIVISOR * NETGEN_SIZE_FACTOR`.
pub const WALL_REQUEST_DIVISOR: f64 = WALL_DIVISOR * NETGEN_SIZE_FACTOR;

/// Fewer elements than this across the thinnest wall (`Across::layers`) is warned about.
pub const MIN_ELEMENTS_ACROSS: f64 = 2.0;

/// Wall refinements are grouped in sizes that differ by this factor (each group one refinement
/// surface, at the smallest size of the group).
pub const WALL_SIZE_STEP: f64 = 1.1;

/// The size rules of `surface_rules`, with `per_radius` elements per radius of a curved face
/// (`surface_rules` is `CURVED_DIVISOR`) and a floor of `floor` times `maxh` for every
/// refinement.
pub fn surface_rules_with(
    maxh: f64,
    curved: &[CurvedSurface],
    loads_supports: &[Vec<Tri>],
    per_radius: f64,
    floor: f64,
) -> MeshOptions {
    let mut options = MeshOptions::new(maxh);
    let floor = maxh * floor;
    for c in curved
        .iter()
        .filter(|c| c.radius > 0.0 && !c.tris.is_empty())
    {
        let h = (c.radius / per_radius).max(floor);
        if h < maxh {
            options.surfaces.push(RefineSurface {
                tris: c.tris.clone(),
                h,
            });
        }
    }
    for f in loads_supports.iter().filter(|f| !f.is_empty()) {
        options.surfaces.push(RefineSurface {
            tris: f.clone(),
            h: (maxh / LOAD_DIVISOR).max(floor),
        });
    }
    options
}

/// Refine where the walls are thin: every piece of the surface whose wall is `t` thick (by
/// `wall::wall_thickness`) gets the size `t / divisor` when that is below `options.maxh` (never
/// below `floor` times `options.maxh`), and so does its copy in the middle of the wall. The pieces are grouped by size (steps of
/// `WALL_SIZE_STEP`, each group at its smallest size), one refinement surface per group, so a
/// thick part keeps the global size and only the thin walls and the faces around them are made
/// finer. Gives the number of pieces refined.
pub fn add_wall_rules(
    options: &mut MeshOptions,
    wall: &WallThickness,
    divisor: f64,
    floor: f64,
) -> usize {
    let maxh = options.maxh;
    let low = maxh * floor;
    let mut groups: std::collections::BTreeMap<i64, Vec<Tri>> = std::collections::BTreeMap::new();
    let mut n = 0;
    for s in &wall.samples {
        let h = (s.thickness / divisor).max(low);
        if !(h < maxh && h.is_finite() && h > 0.0) {
            continue;
        }
        let level = (h.ln() / WALL_SIZE_STEP.ln()).floor() as i64;
        // the piece itself and its copy in the middle of the wall, so the size inside the wall
        // does not grow with the grading away from both faces
        let half = [0, 1, 2].map(|k| 0.5 * (s.to[k] - s.from[k]));
        let middle = s
            .tri
            .map(|p| [p[0] + half[0], p[1] + half[1], p[2] + half[2]]);
        let g = groups.entry(level).or_default();
        g.push(s.tri);
        g.push(middle);
        n += 1;
    }
    for (level, tris) in groups {
        let h = WALL_SIZE_STEP.powi(level as i32).max(low).min(maxh);
        options.surfaces.push(RefineSurface { tris, h });
    }
    n
}

/// The elements across a wall (`elements_across`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Across {
    /// The elements the line across the wall passes through. More than the elements stacked
    /// across it: a line through one layer of flat elements may pass through three of them.
    pub elements: usize,
    /// Their mean corner edge length.
    pub size: f64,
    /// The wall's thickness over that size: how many elements of that size fit across it. This
    /// is the count `MIN_ELEMENTS_ACROSS` is about.
    pub layers: f64,
}

/// The points along the line across a wall where `elements_across` looks: `ACROSS_POINTS` of
/// them, from 1 % to 99 % of the way.
pub const ACROSS_POINTS: usize = 99;

/// The elements across `wall`: the elements a straight line across it (from one face to the
/// other) passes through (each of `ACROSS_POINTS` points along it put in the element that holds
/// it, the first by number when it lies on a shared face), their mean size, and how many of that
/// size fit across the wall. `None` when no element holds any of the points.
pub fn elements_across(mesh: &TetMesh, wall: &ThinWall) -> Option<Across> {
    let pts: Vec<Point> = (0..ACROSS_POINTS)
        .map(|i| {
            let f = 0.01 + 0.98 * i as f64 / (ACROSS_POINTS - 1) as f64;
            [0, 1, 2].map(|k| wall.from[k] + (wall.to[k] - wall.from[k]) * f)
        })
        .collect();
    let mut holder: Vec<Option<usize>> = vec![None; pts.len()];
    for t in 0..mesh.tet_count() {
        let p = mesh.tet_points(t);
        let corners = [p[0], p[1], p[2], p[3]];
        for (h, q) in holder.iter_mut().zip(&pts) {
            if h.is_none() && inside_tet(&corners, *q) {
                *h = Some(t);
            }
        }
    }
    let mut found: Vec<usize> = holder.into_iter().flatten().collect();
    found.sort_unstable();
    found.dedup();
    if found.is_empty() {
        return None;
    }
    let size = found.iter().map(|&t| edge_length(mesh, t)).sum::<f64>() / found.len() as f64;
    Some(Across {
        elements: found.len(),
        size,
        layers: wall.thickness / size,
    })
}

fn inside_tet(c: &[Point; 4], q: Point) -> bool {
    let lo = |k: usize| c.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
    let hi = |k: usize| c.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
    if (0..3).any(|k| q[k] < lo(k) || q[k] > hi(k)) {
        return false;
    }
    let vol = |a: Point, b: Point, c: Point, d: Point| {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let w = [d[0] - a[0], d[1] - a[1], d[2] - a[2]];
        u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0])
            + u[2] * (v[0] * w[1] - v[1] * w[0])
    };
    let total = vol(c[0], c[1], c[2], c[3]);
    if total == 0.0 {
        return false;
    }
    let parts = [
        vol(q, c[1], c[2], c[3]),
        vol(c[0], q, c[2], c[3]),
        vol(c[0], c[1], q, c[3]),
        vol(c[0], c[1], c[2], q),
    ];
    let tol = -1e-9 * total.abs();
    parts.iter().all(|v| v * total.signum() >= tol)
}

/// Anything that turns a closed surface into a second-order tetrahedral mesh.
pub trait SurfaceMesher {
    /// One meshing.
    fn mesh_surface(
        &self,
        surface: &SurfaceMesh,
        options: &MeshOptions,
    ) -> Result<(TetMesh, MeshInfo), NetgenError>;

    /// One meshing, watched by `control` (progress, cancel). A mesher that cannot be watched
    /// meshes as `mesh_surface` does; the loops around it still look at `control` between
    /// meshings.
    fn mesh_surface_with(
        &self,
        surface: &SurfaceMesh,
        options: &MeshOptions,
        control: &dyn Control,
    ) -> Result<(TetMesh, MeshInfo), NetgenError> {
        let _ = control;
        self.mesh_surface(surface, options)
    }
}

impl SurfaceMesher for Mesher {
    fn mesh_surface(
        &self,
        surface: &SurfaceMesh,
        options: &MeshOptions,
    ) -> Result<(TetMesh, MeshInfo), NetgenError> {
        self.mesh(surface, options)
    }

    fn mesh_surface_with(
        &self,
        surface: &SurfaceMesh,
        options: &MeshOptions,
        control: &dyn Control,
    ) -> Result<(TetMesh, MeshInfo), NetgenError> {
        self.mesh_with(surface, options, control)
    }
}

/// The stage name while the quality of a mesh is checked.
pub const QUALITY_STAGE: &str = "Checking the mesh quality";

/// One meshing made by `mesh_with_quality`, for the log the window shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Attempt {
    /// Why it was made ("first mesh", or what the previous one had).
    pub why: String,
    /// The global element size used.
    pub maxh: f64,
    /// Refinement points used.
    pub refine_points: usize,
    /// The quality verdict, or `None` when the mesher failed.
    pub verdict: Option<Verdict>,
    /// Tetrahedra (0 on failure).
    pub tets: usize,
    /// Nodes (0 on failure).
    pub nodes: usize,
    /// Meshing time (0 on failure).
    pub seconds: f64,
    /// The quality message, or the error.
    pub message: String,
    /// Inverted or nearly folded curved elements made straight-sided before the quality check
    /// (`sf_fem::quality::straighten_distorted`).
    pub straightened: usize,
    /// The node estimate of the options used (`refine::estimate_nodes_for`), to compare with
    /// `nodes`.
    pub estimated_nodes: usize,
}

/// A mesh the quality loop accepted.
#[derive(Clone, Debug)]
pub struct Meshed {
    /// The mesh.
    pub mesh: TetMesh,
    /// What the mesher said about it.
    pub info: MeshInfo,
    /// Its quality.
    pub report: QualityReport,
    /// Every meshing made, in order (the last accepted one included).
    pub attempts: Vec<Attempt>,
    /// What to tell the user (the quality message, and why it was accepted as it is).
    pub message: String,
    /// Inverted curved elements of the accepted mesh that were made straight-sided.
    pub straightened: usize,
}

/// The node count a coarsened mesh is aimed at, as a fraction of the cap (the count does not
/// follow the element size exactly, so aim under the cap).
pub const COARSEN_TARGET: f64 = 0.8;

/// The most meshings `mesh_within_cap` makes before it gives up.
pub const MAX_COARSEN_STEPS: usize = 6;

impl MeshOptions {
    /// The same options with every element size (global, in boxes, near points) multiplied by
    /// `factor`; boxes keep their extent.
    pub fn scaled(&self, factor: f64) -> MeshOptions {
        let mut o = self.clone();
        o.maxh *= factor;
        for b in &mut o.boxes {
            b.h *= factor;
        }
        for p in &mut o.points {
            p.h *= factor;
        }
        for f in &mut o.surfaces {
            f.h *= factor;
        }
        o
    }
}

/// How a mesh was made coarser than the size rules wanted, to stay under the node cap.
#[derive(Clone, Debug, PartialEq)]
pub struct Coarsening {
    /// The factor every element size was multiplied by (above 1).
    pub factor: f64,
    /// The global element size the rules wanted.
    pub wanted_maxh: f64,
    /// The global element size used for the accepted mesh (before the quality loop).
    pub used_maxh: f64,
    /// The node count of the mesh the rules wanted (counted or estimated), at the first try.
    pub wanted_nodes: usize,
    /// The meshings that were too large.
    pub steps: usize,
}

/// `mesh_with_quality`, but when the mesh would have more nodes than the cap (counted, or
/// estimated before meshing), make every element size larger by the cube root of the excess
/// (aiming at `COARSEN_TARGET` of the cap) and mesh again, at most `MAX_COARSEN_STEPS` times.
/// The factor may not take the global size above `max_maxh`; past that the `TooLarge` error is
/// returned (with the count of the last try). Returns the mesh and, when it had to be coarser,
/// how much.
pub fn mesh_within_cap<M: SurfaceMesher + ?Sized>(
    mesher: &M,
    surface: &SurfaceMesh,
    base: &MeshOptions,
    limits: &QualityLimits,
    max_maxh: f64,
) -> Result<(Meshed, Option<Coarsening>), NetgenError> {
    mesh_within_cap_with(mesher, surface, base, limits, max_maxh, &NoControl)
}

/// As `mesh_within_cap`, watched by `control`: each meshing is watched, and `Cancelled` is
/// answered at once (before the next meshing, or from inside one).
pub fn mesh_within_cap_with<M: SurfaceMesher + ?Sized>(
    mesher: &M,
    surface: &SurfaceMesh,
    base: &MeshOptions,
    limits: &QualityLimits,
    max_maxh: f64,
    control: &dyn Control,
) -> Result<(Meshed, Option<Coarsening>), NetgenError> {
    let mut factor = 1.0;
    let mut steps = 0;
    let mut wanted_nodes = 0;
    loop {
        match mesh_with_quality_with(mesher, surface, &base.scaled(factor), limits, control) {
            Ok(m) => {
                let c = (steps > 0).then_some(Coarsening {
                    factor,
                    wanted_maxh: base.maxh,
                    used_maxh: base.maxh * factor,
                    wanted_nodes,
                    steps,
                });
                return Ok((m, c));
            }
            Err(NetgenError::TooLarge {
                nodes,
                limit,
                estimated,
            }) => {
                if steps == 0 {
                    wanted_nodes = nodes;
                }
                steps += 1;
                let need = (nodes as f64 / (COARSEN_TARGET * limit as f64)).cbrt();
                let next = factor * need.max(1.1) * 1.03;
                if steps >= MAX_COARSEN_STEPS || base.maxh * next > max_maxh {
                    return Err(NetgenError::TooLarge {
                        nodes,
                        limit,
                        estimated,
                    });
                }
                factor = next;
            }
            Err(e) => return Err(e),
        }
    }
}

/// The mean length of the six corner edges of tetrahedron `t`.
fn edge_length(mesh: &TetMesh, t: usize) -> f64 {
    let p = mesh.tet_points(t);
    let mut sum = 0.0;
    for i in 0..4 {
        for j in (i + 1)..4 {
            sum += (0..3)
                .map(|d| (p[j][d] - p[i][d]).powi(2))
                .sum::<f64>()
                .sqrt();
        }
    }
    sum / 6.0
}

/// A mesh kept by the quality loop: the mesh, what the mesher said, its quality, and the
/// elements made straight-sided.
type Kept = (TetMesh, MeshInfo, QualityReport, usize);

/// What the message says about straightened elements (nothing for none).
fn straightened_note(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => " 1 curved element at the surface was inverted or nearly folded and was made straight-sided (the surface follows its chords there).".into(),
        n => format!(" {n} curved elements at the surface were inverted or nearly folded and were made straight-sided (the surface follows their chords there)."),
    }
}

fn at(p: Point) -> String {
    format!("({:.2}, {:.2}, {:.2})", p[0], p[1], p[2])
}

/// Mesh `surface` and judge it with `quality::check`:
/// * **Reject** (inverted or folded elements): mesh again once with `maxh / 2`; still Reject:
///   refuse with the quality message (`NetgenError::Refused`), unless an earlier Poor mesh
///   exists, which is then accepted with its message.
/// * **Poor** (very flat elements): mesh again with a refinement point at the worst element's
///   centre, size half its mean edge length, at most twice (points add up); still Poor: accept
///   with the message.
/// * **Warn** or **Good**: accept.
///
/// A mesher error on the first meshing is returned as it is; on a later one the last Poor mesh is
/// accepted if there is one, else the loop refuses. `attempts` logs every meshing.
pub fn mesh_with_quality<M: SurfaceMesher + ?Sized>(
    mesher: &M,
    surface: &SurfaceMesh,
    base: &MeshOptions,
    limits: &QualityLimits,
) -> Result<Meshed, NetgenError> {
    mesh_with_quality_with(mesher, surface, base, limits, &NoControl)
}

/// As `mesh_with_quality`, watched by `control`: `Cancelled` before each meshing and after
/// each quality check when it asks to stop, and from inside a meshing; never turned into a
/// refusal or a fallback mesh.
pub fn mesh_with_quality_with<M: SurfaceMesher + ?Sized>(
    mesher: &M,
    surface: &SurfaceMesh,
    base: &MeshOptions,
    limits: &QualityLimits,
    control: &dyn Control,
) -> Result<Meshed, NetgenError> {
    let mut options = base.clone();
    let mut attempts: Vec<Attempt> = Vec::new();
    let mut rejects = 0;
    let mut poors = 0;
    let mut why = "first mesh".to_string();
    let mut fallback: Option<Kept> = None;
    let accept = |(mesh, info, report, straightened): Kept, attempts, note: &str| {
        let message = format!(
            "{}{note}{}",
            report.message,
            straightened_note(straightened)
        );
        Ok(Meshed {
            mesh,
            info,
            report,
            attempts,
            message,
            straightened,
        })
    };
    loop {
        if control.cancelled() {
            return Err(NetgenError::Cancelled);
        }
        let (mut mesh, mut info) = match mesher.mesh_surface_with(surface, &options, control) {
            Ok(m) => m,
            Err(NetgenError::Cancelled) => return Err(NetgenError::Cancelled),
            Err(e) => {
                let first = attempts.is_empty();
                attempts.push(Attempt {
                    why: why.clone(),
                    maxh: options.maxh,
                    refine_points: options.points.len(),
                    verdict: None,
                    tets: 0,
                    nodes: 0,
                    seconds: 0.0,
                    message: e.to_string(),
                    straightened: 0,
                    estimated_nodes: 0,
                });
                if first {
                    return Err(e);
                }
                if let Some(kept) = fallback {
                    let note = format!(" (A finer mesh failed: {e}.)");
                    return accept(kept, attempts, &note);
                }
                let previous = attempts
                    .iter()
                    .rev()
                    .nth(1)
                    .map(|a| a.message.clone())
                    .unwrap_or_default();
                return Err(NetgenError::Refused {
                    message: format!("{previous} Making the mesh again failed: {e}."),
                    attempts,
                });
            }
        };
        control.progress(QUALITY_STAGE, None);
        let mut report = quality::check(&mesh, limits);
        // inverted and nearly folded curved elements (midside nodes on a tight curve) are made
        // straight-sided first; only a mesh still inverted or flat after that is meshed again
        let mut straightened = 0;
        if report.verdict >= Verdict::Poor {
            straightened = quality::straighten_distorted(&mut mesh, limits.poor_jacobian_ratio);
            if straightened > 0 {
                info.mesh_volume = crate::mesher::curved_volume(&mesh);
                report = quality::check(&mesh, limits);
            }
        }
        if control.cancelled() {
            return Err(NetgenError::Cancelled);
        }
        attempts.push(Attempt {
            why: why.clone(),
            maxh: options.maxh,
            refine_points: options.points.len(),
            verdict: Some(report.verdict),
            tets: info.tets,
            nodes: info.nodes,
            seconds: info.seconds,
            message: report.message.clone(),
            straightened,
            estimated_nodes: crate::refine::estimate_nodes_for(info.surface_volume, &options),
        });
        match report.verdict {
            Verdict::Reject => {
                if rejects < MAX_REJECT_REMESHES {
                    rejects += 1;
                    why = format!(
                        "inverted elements: element size halved to {}",
                        options.maxh / 2.0
                    );
                    options.maxh /= 2.0;
                    continue;
                }
                if let Some(kept) = fallback {
                    return accept(kept, attempts, " (A finer mesh had inverted elements.)");
                }
                return Err(NetgenError::Refused {
                    message: report.message,
                    attempts,
                });
            }
            Verdict::Poor => {
                let worst = report.worst.zip(report.worst_at);
                match worst {
                    Some((t, p)) if poors < MAX_POOR_REMESHES => {
                        poors += 1;
                        let h = edge_length(&mesh, t) / 2.0;
                        why = format!("very flat elements: element size {h:.3} near {}", at(p));
                        options.points.push(RefinePoint { at: p, h });
                        fallback = Some((mesh, info, report, straightened));
                        continue;
                    }
                    _ => {
                        let note = if poors > 0 {
                            format!(" (Made {} times; still very flat elements.)", poors + 1)
                        } else {
                            String::new()
                        };
                        return accept((mesh, info, report, straightened), attempts, &note);
                    }
                }
            }
            Verdict::Warn | Verdict::Good => {
                return accept((mesh, info, report, straightened), attempts, "");
            }
        }
    }
}
