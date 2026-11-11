//! The finite element analysis of `analysis.check` (F17.5 phase B): the body's surface from the
//! kernel, welded and meshed into 10-node tetrahedra by the Netgen mesher (`sf-netgen`, an
//! optional library loaded at run time), the volume checked against the solid's, the supports
//! and loads of the setup put on the mesh faces that lie on their faces, a linear static solve
//! (`sf-fem`), and the nodal von Mises stress, the displacement and the safety factor as the
//! answer, with the colour map on the mesh's surface.
//!
//! Like the beam check it is **indicative, not a certification**: linear elasticity, one
//! isotropic material, the stress at a fully held face or a sharp inside corner grows as the mesh
//! gets finer (it is singular), nodal stresses are averages of the elements around a node.
//!
//! The command runs on the session's thread (the window sends it and goes on drawing); the mesh
//! is capped at `MAX_NODES` nodes (about 20 s and 5 GB in a release build at the cap). It reports
//! its stage and how far it got on the session's job board (`sf_core::progress`), and stops with
//! `cancelled` at safe points when asked: before and after each step, inside the meshing
//! (Netgen's own stop flag) and inside the element loops of the solve. The factorisation of the
//! stiffness is the one step that cannot stop part way. Nothing is stored by the check, so a
//! cancel leaves the document as it was.

use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::progress::{Job, cancelled_error};
use sf_core::session::Session;
use sf_fem::quality::QualityLimits;
use sf_fem::{Face, FemError, Material, Problem, TetMesh};
use sf_netgen::{Bbox, CurvedSurface, Mesher, NetgenError, SurfaceMesh};

use crate::check::{Ask, Common, num};
use crate::geom::{V3, add, cross, dot, norm, scale, sub};
use crate::setup::{Contact, LoadKind, Method, SupportKind};
use crate::{DISCLAIMER, status_of};

/// The most nodes a mesh may have (corners and midside nodes): about 20 s to solve and 5 GB in a
/// release build at the cap.
pub const MAX_NODES: usize = sf_netgen::DEFAULT_MAX_NODES;

/// The smallest and largest global element size `mesh_size` takes, mm.
pub const MIN_MESH_SIZE: f64 = 0.1;
pub const MAX_MESH_SIZE: f64 = 1000.0;

/// The mesh's volume (with its curved elements) must be within this fraction of the solid's.
pub const VOLUME_TOLERANCE: f64 = 0.01;

/// A face of the mesh lies on a face of the body when its centroid is within this many global
/// element sizes of the face's triangles and it faces the same way (within `NORMAL_COS`).
pub const FACE_TOLERANCE: f64 = 0.25;
pub const NORMAL_COS: f64 = 0.7;

/// The automatic element size may grow (to stay under `MAX_NODES`) to at most this many times the
/// thinnest wall, and to at most the box diagonal over `COARSEST_DIAGONAL_DIVISOR`.
pub const COARSEST_WALL_FACTOR: f64 = 2.0;
pub const COARSEST_DIAGONAL_DIVISOR: f64 = 4.0;

/// Hollow curved faces (holes, fillets, where the stress gathers) of radius `r` are meshed at
/// `r / HOLLOW_PER_RADIUS` (not below a tenth of the global size): about 1 % on the stress
/// concentration at a hole (`docs/ANALYSIS.md`).
pub const HOLLOW_PER_RADIUS: f64 = sf_netgen::policy::CURVED_DIVISOR;

/// Rounded curved faces (rounds on outer edges, the outside of a cylinder) get
/// `r / ROUNDED_PER_RADIUS`: two elements per radius, as the mesher's own curvature rule. Five
/// took most of the node budget on the small rounds of a large part.
pub const ROUNDED_PER_RADIUS: f64 = 2.0;

/// The elements per radius on hollow faces tried, in order, with the wall rule (automatic sizes):
/// the walls keep their size and the holes and fillets are made coarser first.
pub const HOLLOW_STEPS: [f64; 3] = [HOLLOW_PER_RADIUS, 3.0, 2.0];

/// A try with the wall rule is skipped without meshing when the node estimate is more than this
/// many times the cap (the estimate was measured at 0.6 to 1.3 times the mesher's count).
pub const WALL_ESTIMATE_MARGIN: f64 = 1.5;

/// Whether a curved face is hollow (its centre of curvature outside the body: a hole, a fillet
/// in a corner), from its own triangles: their normals (outwards) point towards the centre of
/// curvature (the axis of a cylinder or cone, the centre of a sphere, the tube's centre circle of
/// a torus) on most of the face's area.
fn is_hollow(face: &sf_kernel::Shape, tris: &[[V3; 3]]) -> bool {
    use sf_kernel::SurfaceGeometry as G;
    let Ok(g) = face.surface_geometry() else {
        return false;
    };
    let unit = |v: V3| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l > 0.0 {
            [v[0] / l, v[1] / l, v[2] / l]
        } else {
            [0.0; 3]
        }
    };
    let off_axis = |p: V3, o: V3, a: V3| {
        let a = unit(a);
        let d = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
        let t = d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
        [d[0] - t * a[0], d[1] - t * a[1], d[2] - t * a[2]]
    };
    // from the centre of curvature to a point of the face
    let outward = |p: V3| -> Option<V3> {
        Some(match g {
            G::Cylinder { origin, axis, .. } | G::Cone { origin, axis, .. } => {
                off_axis(p, origin, axis)
            }
            G::Sphere { centre, .. } => [p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]],
            G::Torus {
                centre,
                axis,
                major,
                ..
            } => {
                let r = unit(off_axis(p, centre, axis));
                let c = [0, 1, 2].map(|k| centre[k] + major * r[k]);
                [p[0] - c[0], p[1] - c[1], p[2] - c[2]]
            }
            _ => return None,
        })
    };
    let mut toward = 0.0;
    let mut away = 0.0;
    for t in tris {
        let u = [0, 1, 2].map(|k| t[1][k] - t[0][k]);
        let v = [0, 1, 2].map(|k| t[2][k] - t[0][k]);
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let Some(d) = outward(c) else {
            return false;
        };
        // |n| is twice the area: the sum weighs by area
        let along = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
        let size = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if along < 0.0 {
            toward += size;
        } else {
            away += size;
        }
    }
    toward > away
}

/// Where to look for the mesher library in this session, when not the usual places (an empty
/// list, or a folder without it, makes the mesher unavailable: for tests and for a person who
/// wants the beam check only).
#[derive(Debug, Default, Clone)]
pub struct MesherPlaces(pub Option<Vec<PathBuf>>);

/// A lower node cap for this session (None: `MAX_NODES`), so tests can reach the cap with a small
/// part.
#[derive(Debug, Default, Clone)]
pub struct NodeCap(pub Option<usize>);

/// A place the finite element analysis leaves its mesh in (all the bodies' meshes joined, as
/// solved).
pub type KeptMesh = std::sync::Arc<std::sync::Mutex<Option<TetMesh>>>;

/// When set, every finite element check of this session leaves its mesh in it (tests that measure
/// the mesh themselves; nothing else sets it, so the mesh is not kept otherwise).
#[derive(Debug, Default, Clone)]
pub struct KeepMesh(pub Option<KeptMesh>);

/// How the solve is run in this session: threads of the element loops (None: up to
/// `sf_fem::MAX_THREADS`) and the fill-reducing ordering (`Auto`: the smaller factor). For tests
/// and timing: the results agree to rounding whatever is chosen.
#[derive(Debug, Default, Clone, Copy)]
pub struct SolverChoice {
    pub threads: Option<usize>,
    pub ordering: sf_fem::Ordering,
}

/// The smallest and largest node limit the setup may give (`node_limit`; `MAX_NODES` when it
/// gives none).
pub const MIN_NODE_LIMIT: usize = 10_000;
pub const MAX_NODE_LIMIT: usize = 300_000;

/// The node cap of a check: this session's test cap (`NodeCap`) when set, else the setup's
/// `node_limit`, else `MAX_NODES`; never above `MAX_NODE_LIMIT`.
pub fn node_cap(s: &mut Session, options: &crate::setup::Options) -> usize {
    s.ext::<NodeCap>()
        .0
        .unwrap_or_else(|| options.node_limit.unwrap_or(MAX_NODES))
        .min(MAX_NODE_LIMIT)
}

/// What the check says when the node limit is above the default.
pub fn node_limit_warning(cap: usize) -> Option<String> {
    (cap > MAX_NODES).then(|| format!(
        "The node limit is {cap}, above the default {MAX_NODES}: a large part may take several times the memory and time of the default (measured on the development machine with a bearing housing: about 3 GB and 7 s of solving at 96000 nodes, about 8 GB and 35 s at 190000, about 15 GB and 2 minutes at 285000). Lower it in the Stress check window if the computer runs short of memory."
    ))
}

/// The mesher, from the places of the session (`MesherPlaces`) or the usual ones.
pub fn load_mesher(s: &mut Session) -> Result<Mesher, NetgenError> {
    match s.ext::<MesherPlaces>().0.clone() {
        Some(dirs) => Mesher::load_from(&dirs),
        None => Mesher::load(),
    }
}

/// A mesher error as the command says it.
pub fn mesher_error(e: NetgenError) -> CommandError {
    match &e {
        NetgenError::Cancelled => cancelled_error(),
        NetgenError::Unavailable { .. } => CommandError::new(
            "mesher_unavailable",
            format!("The finite element analysis needs the mesher, which is not available here ({e})."),
        )
        .with_hint(
            "Use the beam check (analysis.set_options {\"method\": \"beam\"}), or put the mesher library (librf_netgen.so with libnglib.so and libngcore.so, made by tools/netgen.sh) next to the program.",
        ),
        NetgenError::TooLarge { .. } => CommandError::new(
            "mesh_too_large",
            format!("The finite element mesh is too large: {e}."),
        )
        .with_hint(
            "Give a larger size in the \"Element size (mm)\" field of the Stress check window (analysis.set_options {\"mesh_size\": 5}; empty or 0 is automatic), or use the beam check.",
        ),
        NetgenError::Surface(_) => CommandError::new(
            "bad_surface",
            format!("The body's surface cannot be meshed: {e}."),
        )
        .with_hint("The body may be open or touch itself; check it with part.rebuild, or use the beam check."),
        NetgenError::BadOptions(_) => CommandError::new(
            "bad_mesh_options",
            format!("The mesh cannot be made with these sizes: {e}."),
        )
        .with_hint("Give another element size (the \"Element size (mm)\" field)."),
        NetgenError::Refused { message, .. } => CommandError::new(
            "mesh_refused",
            format!("The mesh was refused for its quality: {message}"),
        )
        .with_hint("Give a smaller element size (the \"Element size (mm)\" field), or simplify the part where it says."),
        NetgenError::Failed { .. } | NetgenError::Convert(_) => CommandError::new(
            "mesh_failed",
            format!("The mesher failed: {e}."),
        )
        .with_hint("Give another element size (the \"Element size (mm)\" field), or use the beam check."),
    }
}

fn fem_error(e: FemError) -> CommandError {
    match &e {
        FemError::Cancelled => cancelled_error(),
        FemError::RigidBodyModes { modes, .. } => CommandError::new(
            "not_held",
            format!(
                "The body is not held well enough: it can still move without straining ({}).",
                modes.join(", ")
            ),
        )
        .with_hint(
            "Add a support that stops that motion (a fixed face holds everything; a pinned face only holds it in its own plane).",
        ),
        _ => CommandError::new(
            "fem_failed",
            format!("The finite element solve failed: {e}."),
        )
        .with_hint("Try another element size (the \"Element size (mm)\" field), or use the beam check."),
    }
}

/// How far through the whole check each step of the finite element analysis begins and ends
/// (fractions of the job, for the progress bar; the factorisation's share is a guess, as it
/// cannot say how far it got).
pub mod share {
    /// The body's surface, the wall thickness and the size rules.
    pub const SURFACE: (f64, f64) = (0.02, 0.08);
    /// Meshing, with the quality loop and any coarsening to the node cap.
    pub const MESH: (f64, f64) = (0.08, 0.45);
    /// The volume check, the faces of the supports and loads, the problem.
    pub const SETUP: (f64, f64) = (0.45, 0.5);
    /// Element stiffness and assembly.
    pub const ASSEMBLY: (f64, f64) = (0.5, 0.6);
    /// The factorisation (no progress inside it).
    pub const FACTOR: (f64, f64) = (0.6, 0.9);
    /// Substitution, internal forces, the residual.
    pub const SOLVE: (f64, f64) = (0.9, 0.93);
    /// Nodal stresses.
    pub const STRESSES: (f64, f64) = (0.93, 0.98);
    /// The answer and the colour map.
    pub const RESULTS: (f64, f64) = (0.98, 1.0);
}

/// The job of the check as an `sf_fem::Control`: cancelled when the job is, and each stage the
/// solver or the mesher reports put on the board with its share of the whole.
pub struct JobControl<'a> {
    pub job: &'a Job,
    /// The body being meshed and how many there are (0 of 1 for one body), so the bar goes on
    /// through the bodies of a check of all of them: each body's stages take its part of the
    /// meshing share.
    mesh_body: AtomicUsize,
    mesh_bodies: AtomicUsize,
    /// Said after a meshing stage when there are several bodies (" (Solid2, body 2 of 2)").
    mesh_label: std::sync::Mutex<String>,
}

impl<'a> JobControl<'a> {
    pub fn new(job: &'a Job) -> JobControl<'a> {
        JobControl {
            job,
            mesh_body: AtomicUsize::new(0),
            mesh_bodies: AtomicUsize::new(1),
            mesh_label: std::sync::Mutex::new(String::new()),
        }
    }

    /// The body `k` of `n`, called `name`, is being meshed.
    pub fn set_mesh_range(&self, k: usize, n: usize, name: &str) {
        let n = n.max(1);
        self.mesh_bodies.store(n, Relaxed);
        self.mesh_body.store(k.min(n - 1), Relaxed);
        if let Ok(mut l) = self.mesh_label.lock() {
            *l = if n > 1 {
                format!(" ({name}, body {} of {n})", k.min(n - 1) + 1)
            } else {
                String::new()
            };
        }
    }

    /// The part of the meshing share the body being meshed has, as (from, to) fractions.
    fn mesh_range(&self) -> (f64, f64) {
        let n = self.mesh_bodies.load(Relaxed).max(1) as f64;
        let k = self.mesh_body.load(Relaxed) as f64;
        (k / n, (k + 1.0) / n)
    }

    fn whole(&self, stage: &str, f: f64) -> f64 {
        use sf_fem::control::stage as st;
        let at = |(a, b): (f64, f64)| a + (b - a) * f;
        let (r0, r1) = self.mesh_range();
        let mesh = |(a, b): (f64, f64)| {
            let within = r0 + (r1 - r0) * (a + (b - a) * f);
            share::MESH.0 + (share::MESH.1 - share::MESH.0) * within
        };
        match stage {
            st::ELEMENTS => at((share::ASSEMBLY.0, 0.55)),
            st::ASSEMBLY => at((0.55, share::ASSEMBLY.1)),
            st::FACTORISATION => share::FACTOR.0,
            st::CONTACT => at(share::FACTOR),
            st::SOLUTION => at(share::SOLVE),
            st::STRESSES => at(share::STRESSES),
            "Meshing: reading the surface" | "Meshing: finding the edges" => mesh((0.0, 0.1)),
            "Meshing the surface" => mesh((0.1, 0.35)),
            "Meshing the volume" => mesh((0.35, 0.85)),
            "Meshing: second-order nodes" | "Meshing: handing the mesh over" => mesh((0.85, 0.95)),
            sf_netgen::QUALITY_STAGE => mesh((0.95, 1.0)),
            _ => 0.0,
        }
    }

    /// Put a stage of the check itself on the board, at `fraction` of the whole.
    pub fn stage(&self, stage: &str, fraction: f64) {
        self.job.report(stage, None, fraction);
    }

    /// `Err(cancelled)` when the job was asked to stop.
    pub fn check(&self) -> Result<(), CommandError> {
        self.job.check()
    }
}

impl sf_fem::Control for JobControl<'_> {
    fn cancelled(&self) -> bool {
        self.job.cancelled()
    }

    fn progress(&self, stage: &str, fraction: Option<f64>) {
        let f = fraction.unwrap_or(0.0).clamp(0.0, 1.0);
        let whole = self.whole(stage, f);
        let meshing = stage.starts_with("Meshing") || stage == sf_netgen::QUALITY_STAGE;
        match self.mesh_label.lock() {
            Ok(l) if meshing && !l.is_empty() => {
                self.job.report(&format!("{stage}{l}"), fraction, whole);
            }
            _ => self.job.report(stage, fraction, whole),
        }
    }
}

/// The distance from `p` to the triangle `t`.
pub fn point_triangle_distance(p: V3, t: &[V3; 3]) -> f64 {
    // the closest point by regions (C. Ericson, Real-Time Collision Detection, 5.1.5)
    let [a, b, c] = *t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return norm(ap);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return norm(bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return norm(sub(p, add(a, scale(ab, v))));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return norm(cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return norm(sub(p, add(a, scale(ac, w))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return norm(sub(p, add(b, scale(sub(c, b), w))));
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    norm(sub(p, add(a, add(scale(ab, v), scale(ac, w)))))
}

/// The unit normal of a triangle, or zero when it has no area.
fn unit_normal(t: &[V3; 3]) -> V3 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = norm(n);
    if l > 0.0 { scale(n, 1.0 / l) } else { [0.0; 3] }
}

/// Which faces of the mesh (`boundary`, each as its centroid and outward unit normal) lie on
/// which of the target faces (each its triangles): a mesh face goes to the nearest target whose
/// triangles it is within `tol` of and faces the same way as (normals within `NORMAL_COS`).
/// Returns, per target, the indices into `boundary`.
pub fn faces_on(boundary: &[(V3, V3)], targets: &[Vec<[V3; 3]>], tol: f64) -> Vec<Vec<usize>> {
    let boxes: Vec<([f64; 3], [f64; 3])> = targets
        .iter()
        .map(|tris| {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in tris.iter().flatten() {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k] - tol);
                    hi[k] = hi[k].max(p[k] + tol);
                }
            }
            (lo, hi)
        })
        .collect();
    let normals: Vec<Vec<V3>> = targets
        .iter()
        .map(|tris| tris.iter().map(unit_normal).collect())
        .collect();
    let mut out = vec![Vec::new(); targets.len()];
    for (i, (c, n)) in boundary.iter().enumerate() {
        let mut best: Option<(usize, f64)> = None;
        for (k, tris) in targets.iter().enumerate() {
            let (lo, hi) = boxes[k];
            if (0..3).any(|d| c[d] < lo[d] || c[d] > hi[d]) {
                continue;
            }
            let d = tris
                .iter()
                .zip(&normals[k])
                .filter(|(_, tn)| dot(**tn, *n) >= NORMAL_COS)
                .map(|(t, _)| point_triangle_distance(*c, t))
                .fold(f64::INFINITY, f64::min);
            if d <= tol && best.is_none_or(|(_, b)| d < b) {
                best = Some((k, d));
            }
        }
        if let Some((k, _)) = best {
            out[k].push(i);
        }
    }
    out
}

/// Nodal forces at `points` (with weights `weights`, e.g. the area shares of a face) that add up
/// to the couple `m` about their weighted centre and to no force: `f_i = w_i (omega x r_i)` with
/// `omega` from `sum w_i (|r_i|^2 I - r_i r_i^T) omega = m`. None when the points lie on a line
/// (they cannot carry every couple).
pub fn couple_forces(points: &[V3], weights: &[f64], m: V3) -> Option<Vec<V3>> {
    let wsum: f64 = weights.iter().sum();
    if points.len() != weights.len() || wsum <= 0.0 {
        return None;
    }
    let c = scale(
        points
            .iter()
            .zip(weights)
            .fold([0.0; 3], |acc, (p, w)| add(acc, scale(*p, *w))),
        1.0 / wsum,
    );
    let mut a = [[0.0; 3]; 3];
    for (p, w) in points.iter().zip(weights) {
        let r = sub(*p, c);
        let rr = dot(r, r);
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += w * ((if i == j { rr } else { 0.0 }) - r[i] * r[j]);
            }
        }
    }
    let omega = solve3(a, m)?;
    Some(
        points
            .iter()
            .zip(weights)
            .map(|(p, w)| scale(cross(omega, sub(*p, c)), *w))
            .collect(),
    )
}

/// `a x = b` for a 3 x 3 matrix by Cramer's rule; None when `a` is (nearly) singular.
fn solve3(a: [[f64; 3]; 3], b: V3) -> Option<V3> {
    let det3 = |m: [[f64; 3]; 3]| -> f64 { dot(m[0], cross(m[1], m[2])) };
    let d = det3(a);
    let size = a.iter().flatten().map(|x| x.abs()).fold(0.0, f64::max);
    if !(d.is_finite() && d.abs() > 1e-12 * size.powi(3)) {
        return None;
    }
    let mut x = [0.0; 3];
    for (k, xk) in x.iter_mut().enumerate() {
        let mut m = a;
        for (row, bi) in m.iter_mut().zip(b) {
            row[k] = bi;
        }
        *xk = det3(m) / d;
    }
    Some(x)
}

/// The relative difference of the mesh's volume from the solid's, or a refusal above
/// `VOLUME_TOLERANCE`.
pub fn volume_check(solid: f64, mesh: f64) -> Result<f64, CommandError> {
    let err = if solid > 0.0 {
        (mesh - solid) / solid
    } else {
        f64::INFINITY
    };
    if err.abs() <= VOLUME_TOLERANCE {
        Ok(err)
    } else {
        Err(CommandError::new(
            "mesh_volume",
            format!(
                "The mesh does not fill the body: its volume is {mesh:.4} mm3 against the solid's {solid:.4} mm3 ({:+.2} %, more than {} % off).",
                100.0 * err,
                100.0 * VOLUME_TOLERANCE
            ),
        )
        .with_hint("The body's surface may have gaps or overlaps; give another element size (the \"Element size (mm)\" field), or use the beam check."))
    }
}

/// The colour map on the mesh's surface: each boundary face (6 nodes) cut into 4 triangles at
/// its midside nodes, wound outwards, with `values` (one per mesh node) at the corners.
pub fn surface_overlay(mesh: &TetMesh, boundary: &[Face], values: &[f64]) -> Value {
    let mut index = vec![u32::MAX; mesh.nodes.len()];
    let mut positions: Vec<Value> = Vec::new();
    let mut safety: Vec<Value> = Vec::new();
    let mut triangles: Vec<Value> = Vec::new();
    let mut at = |n: usize, positions: &mut Vec<Value>, safety: &mut Vec<Value>| -> u32 {
        if index[n] == u32::MAX {
            index[n] = positions.len() as u32;
            let p = mesh.nodes[n];
            positions.push(json!([p[0] as f32, p[1] as f32, p[2] as f32]));
            let v = values.get(n).copied().unwrap_or(f64::INFINITY);
            safety.push(num(if v.is_finite() {
                (v * 1e4).round() / 1e4
            } else {
                v
            }));
        }
        index[n]
    };
    for f in boundary {
        let tris: Vec<[usize; 3]> = if f.nodes.len() == 6 {
            let [a, b, c, ab, bc, ca] = [0, 1, 2, 3, 4, 5].map(|k| f.nodes[k]);
            vec![[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]
        } else {
            vec![[f.nodes[0], f.nodes[1], f.nodes[2]]]
        };
        for t in tris {
            let ids = t.map(|n| at(n, &mut positions, &mut safety));
            triangles.push(json!(ids));
        }
    }
    json!({"positions": positions, "triangles": triangles, "safety": safety})
}

fn p3(p: V3) -> Value {
    let r = |x: f64| (x * 1e4).round() / 1e4;
    json!([r(p[0]), r(p[1]), r(p[2])])
}

fn bbox_of(tris: &[[V3; 3]]) -> Bbox {
    let mut b = Bbox {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };
    for p in tris.iter().flatten() {
        for (k, x) in p.iter().enumerate() {
            b.min[k] = b.min[k].min(*x);
            b.max[k] = b.max[k].max(*x);
        }
    }
    b
}

/// The smallest radius of a curved face (cylinder, cone, sphere, torus), if it is one.
fn curved_radius(face: &sf_kernel::Shape) -> Option<f64> {
    use sf_kernel::SurfaceGeometry as G;
    match face.surface_geometry().ok()? {
        G::Cylinder { radius, .. } | G::Sphere { radius, .. } => Some(radius),
        G::Torus { minor, .. } => Some(minor),
        G::Cone { ref_radius, .. } if ref_radius > 0.0 => Some(ref_radius),
        _ => None,
    }
    .filter(|r| r.is_finite() && *r > 0.0)
}

/// The answer of `auto` that took the finite element analysis: the beam check's answer (its
/// `beam`, its options and its thin walls, which do not depend on the method) with the finite
/// element results over it (`method`, status, safety factor, weakest place, deflection, `fem`,
/// warnings, report).
pub fn with_beam(fem: Value, beam: &Value) -> Value {
    let mut out = beam.clone();
    let Some(o) = out.as_object_mut() else {
        return fem;
    };
    o.remove("overlay");
    let Value::Object(f) = fem else {
        return out;
    };
    for (k, v) in f {
        match k.as_str() {
            "options" => {
                if let (Some(a), Value::Object(b)) =
                    (o.get_mut("options").and_then(Value::as_object_mut), v)
                {
                    a.extend(b);
                }
            }
            "regions" => {
                let mut regions: Vec<Value> = v.as_array().cloned().unwrap_or_default();
                regions.extend(
                    beam["regions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|r| r["kind"] == "thin_wall")
                        .cloned(),
                );
                o.insert(k, json!(regions));
            }
            _ => {
                o.insert(k, v);
            }
        }
    }
    out
}

/// What a support or a load was put on, on the mesh.
struct OnMesh {
    /// The mesh faces on it.
    faces: Vec<Face>,
    /// Their area (flat), mm2.
    area: f64,
}

/// The penalty of a contact between bodies, per unit area, is this many times `E / h` (Young's
/// modulus over the finest global element size of the bodies): the joint then gives way like a
/// layer of the material `h / 1000` thick. Stiffer hurts the conditioning of the solve; softer
/// lets the bodies move against each other more.
pub const PENALTY_FACTOR: f64 = 1000.0;

/// The weak stabilising springs of a frictionless contact (`contact_stabilise`) have this many
/// times `E / D` per unit area (`E` the softest body's Young's modulus, `D` the diagonal of the
/// box around all the bodies): about a millionth of what holding the whole contact area would
/// take, so that they only stop a body that would otherwise be free.
pub const STABILISE_FACTOR: f64 = 1e-6;

/// The stabilising springs are warned about when the force they carry is more than this
/// fraction of the force across the joint.
pub const STABILISE_WARN: f64 = 0.01;

/// A body as the finite element analysis takes it.
struct BodyIn<'a> {
    name: &'a str,
    mat: &'static crate::materials::Structural,
    shape: &'a sf_kernel::Shape,
    /// The part-wide number of its first face.
    face_start: usize,
    kmesh: &'a sf_kernel::mesh::Mesh,
    tris: &'a [[V3; 3]],
    faces: &'a [crate::check::FaceGeo],
}

impl BodyIn<'_> {
    /// Its local face number of a part-wide face number, when the face is its.
    fn local(&self, part_face: usize) -> Option<usize> {
        part_face
            .checked_sub(self.face_start)
            .filter(|f| *f < self.faces.len())
    }
}

/// The bodies checked: the first, then (all bodies together) the others.
fn bodies_of(c: &Common) -> Vec<BodyIn<'_>> {
    let mut v = vec![BodyIn {
        name: &c.body.name,
        mat: c.mat,
        shape: &c.body.shape,
        face_start: c.face_start,
        kmesh: &c.mesh,
        tris: &c.tris,
        faces: &c.faces,
    }];
    v.extend(c.extra.iter().map(|b| BodyIn {
        name: &b.name,
        mat: b.mat,
        shape: &b.shape,
        face_start: b.face_start,
        kmesh: &b.mesh,
        tris: &b.tris,
        faces: &b.faces,
    }));
    v
}

/// The contact points of one pair of touching bodies, summed.
struct PairSum {
    /// (slave, master), as numbered in the check.
    bodies: (usize, usize),
    area: f64,
    points: usize,
    /// The force the master puts on the slave through the joint.
    force: V3,
    /// Points whose springs carry (all of them when bonded).
    pressing: usize,
    /// The smallest and largest gap the points started from (zero unless gaps may close).
    gap: (f64, f64),
    /// Points that started apart (a gap above zero) and press now.
    closed: usize,
    /// The force the weak stabilising springs pass (master on slave).
    stabilising: V3,
    /// Friction: the places that stick and that slip, the force along the faces friction
    /// carries (master on slave) and the friction limit `mu N` (N the pressing force).
    sticking: usize,
    slipping: usize,
    friction: V3,
    pressed: f64,
}

/// A body meshed.
struct BodyMesh {
    meshed: sf_netgen::Meshed,
    coarsening: Option<sf_netgen::Coarsening>,
    /// The global element size of the accepted mesh.
    maxh: f64,
    /// The size the mesh would have coarsened to at most.
    coarsest: f64,
    wall: Option<f64>,
    /// The thinnest wall, where it was measured.
    thin: Option<sf_netgen::ThinWall>,
    /// The elements across it.
    across: Option<sf_netgen::Across>,
    /// The elements per radius the hollow curved faces were meshed with.
    hollow_per_radius: f64,
    /// Whether the walls were refined (the automatic sizes, when it fitted under the cap).
    wall_rules: bool,
    /// The kernel's triangles of each of its faces.
    face_tris: Vec<Vec<[V3; 3]>>,
    solid: f64,
    volume_error: f64,
    surface_seconds: f64,
    mesh_seconds: f64,
}

/// Mesh one body (`k` of `n`): its surface welded from the kernel's triangles, the size rules
/// (the thinnest wall, curved faces, the faces in `targets`) and the mesher with its quality
/// loop and coarsening to `cap`; then the volume against the solid's.
#[allow(clippy::too_many_arguments)]
fn mesh_body(
    b: &BodyIn<'_>,
    (k, n): (usize, usize),
    targets: &[usize],
    given: Option<f64>,
    mesher: &Mesher,
    cap: usize,
    ctl: &JobControl<'_>,
    warnings: &mut Vec<String>,
) -> Result<BodyMesh, CommandError> {
    let t0 = Instant::now();
    let of = if n > 1 {
        format!(" of the body `{}`", b.name)
    } else {
        String::new()
    };
    // the surface: the kernel's triangles, face by face, welded into one closed surface
    let mut verts: Vec<[f64; 3]> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut face_tris: Vec<Vec<[V3; 3]>> = Vec::new();
    for f in &b.kmesh.faces {
        let base = verts.len() as u32;
        match f {
            Some(m) => {
                verts.extend(m.positions.chunks(3).map(|p| [p[0], p[1], p[2]]));
                tris.extend(
                    m.indices
                        .chunks(3)
                        .map(|t| [base + t[0], base + t[1], base + t[2]]),
                );
                face_tris.push(m.triangles().collect());
            }
            None => face_tris.push(Vec::new()),
        }
    }
    if face_tris.iter().any(Vec::is_empty) {
        warnings.push(if n > 1 {
            format!(
                "A face of the body `{}` could not be cut into triangles, so its surface may be open.",
                b.name
            )
        } else {
            "A face of the body could not be cut into triangles, so the surface may be open."
                .to_owned()
        });
    }
    let all = bbox_of(b.tris);
    let diagonal = all.diagonal();
    let surface = SurfaceMesh { verts, tris }.welded(1e-6 * diagonal.max(1.0));
    // the size rules: the wall thickness measured by rays from the whole surface (the thinnest
    // wall is one that holds over an area, not the single shortest ray), curved faces, the faces
    // with supports and loads
    let walls = sf_netgen::wall_thickness(&surface, sf_netgen::WALL_SAMPLES);
    let thin = walls.thinnest;
    let wall = thin.map(|w| w.thickness);
    let body_faces = b.shape.faces().unwrap_or_default();
    // hollow curved faces (holes, fillets: where the stress gathers) apart from rounded ones
    // (rounds on outer edges, the outside of a hub)
    let mut hollow: Vec<CurvedSurface> = Vec::new();
    let mut rounded: Vec<CurvedSurface> = Vec::new();
    for (f, t) in body_faces
        .iter()
        .zip(&face_tris)
        .filter(|(_, t)| !t.is_empty())
    {
        if let Some(radius) = curved_radius(f) {
            let c = CurvedSurface {
                radius,
                tris: t.clone(),
            };
            if is_hollow(f, t) {
                hollow.push(c);
            } else {
                rounded.push(c);
            }
        }
    }
    if let Some(f) = targets
        .iter()
        .find(|f| face_tris.get(**f).is_none_or(Vec::is_empty))
    {
        return Err(CommandError::new(
            "no_face_mesh",
            format!(
                "Face {} of the body has no triangles to put a support or a load on.",
                f + b.face_start
            ),
        ));
    }
    let load_faces: Vec<Vec<[V3; 3]>> = targets.iter().map(|f| face_tris[*f].clone()).collect();
    let surface_seconds = t0.elapsed().as_secs_f64();
    ctl.check()?;
    // refined on the curved and loaded faces themselves (not in their bounding boxes, which for
    // a small round on a large part would be millions of samples), and in the walls: the global
    // size is the smaller of the box diagonal / 20 and the thinnest wall, every wall thinner than
    // three times that is asked for its thickness / 3.25, aiming at 2.5 elements across (on
    // its faces and in its middle), and the sizes in between follow from the grading
    let global = given.unwrap_or_else(|| sf_netgen::global_size(diagonal, wall));
    // the rules with `per_hollow` elements per radius on hollow faces, with or without the walls
    let rules = |per_hollow: f64, with_walls: bool| {
        let mut o = sf_netgen::surface_rules_with(
            global,
            &hollow,
            &load_faces,
            per_hollow,
            sf_netgen::MIN_REFINE_FRACTION,
        );
        o.surfaces.extend(
            sf_netgen::surface_rules_with(
                global,
                &rounded,
                &[],
                ROUNDED_PER_RADIUS,
                sf_netgen::MIN_REFINE_FRACTION,
            )
            .surfaces,
        );
        o.max_nodes = cap;
        let walls_refined = with_walls
            && sf_netgen::add_wall_rules(
                &mut o,
                &walls,
                sf_netgen::WALL_REQUEST_DIVISOR,
                sf_netgen::MIN_REFINE_FRACTION,
            ) > 0;
        (o, walls_refined)
    };
    let plain = rules(HOLLOW_PER_RADIUS, false).0;
    // mesh, with the quality loop; when the size rule's mesh would have more nodes than the cap,
    // the automatic sizes grow stepwise (a size the person gave is kept: the error says so), at
    // most to twice the thinnest wall and the box diagonal / 4 (a wall with too few elements
    // across is then warned about)
    let rule_maxh = plain.maxh;
    let coarsest = if given.is_some() {
        rule_maxh
    } else {
        let by_diagonal = diagonal / COARSEST_DIAGONAL_DIVISOR;
        wall.map_or(by_diagonal, |w| (COARSEST_WALL_FACTOR * w).min(by_diagonal))
            .max(rule_maxh)
    };
    ctl.set_mesh_range(k, n, b.name);
    let volume = surface.prepared().map_or(0.0, |(_, sm)| sm.volume);
    // with the automatic sizes, the walls come first: the holes and fillets are made coarser
    // (r / 5, then r / 3, then r / 2) before the walls are given up; each of these is meshed once,
    // without coarsening (skipped when the estimate is far over the cap)
    let mut first = None;
    let mut hollow_used = HOLLOW_PER_RADIUS;
    let mut wall_rules = false;
    let mut walls_wanted: Option<(usize, bool)> = None;
    // the time of the tries that were too large (the accepted mesh's attempts are timed apart)
    let mut tried_seconds = 0.0;
    if given.is_none() {
        for per_hollow in HOLLOW_STEPS {
            let (o, with_walls) = rules(per_hollow, true);
            if !with_walls {
                break;
            }
            let estimate = sf_netgen::estimate_nodes_for(volume, &o);
            if estimate as f64 > WALL_ESTIMATE_MARGIN * cap as f64 {
                walls_wanted.get_or_insert((estimate, true));
                continue;
            }
            let try_start = Instant::now();
            match sf_netgen::mesh_within_cap_with(
                mesher,
                &surface,
                &o,
                &QualityLimits::default(),
                o.maxh,
                ctl,
            ) {
                Err(NetgenError::TooLarge {
                    nodes, estimated, ..
                }) => {
                    walls_wanted.get_or_insert((nodes, estimated));
                    tried_seconds += try_start.elapsed().as_secs_f64();
                }
                done => {
                    hollow_used = per_hollow;
                    wall_rules = true;
                    first = Some(done);
                    break;
                }
            }
        }
    }
    if wall_rules && hollow_used < HOLLOW_PER_RADIUS {
        warnings.push(format!(
            "The holes and fillets{of} were meshed at their radius / {} instead of / {} so that the thin walls could get about {} elements across under the node limit of {cap}: the stress at them is less exact.",
            hollow_used,
            HOLLOW_PER_RADIUS,
            sf_netgen::WALL_DIVISOR
        ));
    }
    // walls so thin that refining them takes more nodes than the cap even with coarser holes are
    // meshed as before the wall rule (the global size, at most the wall): the check of the
    // elements across the thinnest wall below then says how few there are
    let first = match first {
        Some(done) => done,
        None => {
            if let Some((nodes, estimated)) = walls_wanted {
                warnings.push(format!(
                    "The thin walls{of} could not be meshed finer than the global element size: that mesh would have had {}{nodes} nodes and the limit is {cap}.",
                    if estimated { "about " } else { "" },
                ));
            }
            sf_netgen::mesh_within_cap_with(
                mesher,
                &surface,
                &plain,
                &QualityLimits::default(),
                coarsest,
                ctl,
            )
        }
    };
    let (meshed, coarsening) = first
    .map_err(|e| match (&e, given) {
        (NetgenError::TooLarge { nodes, limit, estimated }, Some(h)) => CommandError::new(
            "mesh_too_large",
            format!(
                "With the element size you gave ({} mm) the mesh{of} would have {}{nodes} nodes, more than the limit of {limit}.",
                crate::sig(h, 3),
                if *estimated { "about " } else { "" }
            ),
        )
        .with_hint("Give a larger size in the \"Element size (mm)\" field of the Stress check window (analysis.set_options {\"mesh_size\": ...}), or clear it for the automatic size, or use the beam check."),
        (NetgenError::TooLarge { nodes, limit, estimated }, None) => CommandError::new(
            "mesh_too_large",
            format!(
                "The finite element mesh{of} would be too large: even with the coarsest automatic element size ({} mm{}) it would have {}{nodes} nodes, more than the limit of {limit}.",
                crate::sig(coarsest, 3),
                wall.map_or(String::new(), |w| format!("; the wall is about {} mm", crate::sig(w, 3))),
                if *estimated { "about " } else { "" }
            ),
        )
        .with_hint("Check a smaller part, or use the beam check, or give a coarser size in the \"Element size (mm)\" field of the Stress check window (the thin walls are then not resolved and the result is rough)."),
        _ => mesher_error(e),
    })?;
    let maxh = meshed.attempts.last().map_or(plain.maxh, |a| a.maxh);
    let mesh_seconds: f64 = meshed.attempts.iter().map(|a| a.seconds).sum::<f64>() + tried_seconds;
    ctl.check()?;
    // the volume against the solid's
    let solid = b.shape.properties().map(|p| p.volume).map_err(|e| {
        CommandError::new(
            "kernel_error",
            format!("The geometry kernel failed: {}", e.0),
        )
    })?;
    let volume_error = volume_check(solid, meshed.info.mesh_volume).map_err(|e| {
        if n > 1 {
            let mut x = CommandError::new(&e.code, format!("The body `{}`: {}", b.name, e.message));
            if let Some(h) = &e.hint {
                x = x.with_hint(h.clone());
            }
            x
        } else {
            e
        }
    })?;
    if let Some(co) = &coarsening {
        warnings.push(format!(
            "The element size{of} is {} mm, coarser than the size rule wanted ({} mm): that mesh would have had about {} nodes and the limit is {cap}. The sizes around curved faces, supports and loads were made coarser the same way, so the stress near small features such as holes is less accurate. Type an \"Element size (mm)\" yourself, or check a smaller part, for another result.",
            crate::sig(maxh, 3),
            crate::sig(co.wanted_maxh, 3),
            co.wanted_nodes
        ));
    }
    // the thinnest wall: fewer than two elements across it is a warning, with where it is
    let mut meshed = meshed;
    let across = thin.and_then(|t| sf_netgen::elements_across(&meshed.mesh, &t));
    if let (Some(t), Some(a)) = (thin, across)
        && a.layers < sf_netgen::MIN_ELEMENTS_ACROSS
    {
        let m = t.middle();
        let note = format!(
            " The thinnest wall (about {} mm, near ({:.2}, {:.2}, {:.2})) has only about {:.1} elements across it (elements of about {} mm), fewer than {}: the stress through it is rough. Give a smaller \"Element size (mm)\", or raise the node limit.",
            crate::sig(t.thickness, 3),
            m[0],
            m[1],
            m[2],
            a.layers,
            crate::sig(a.size, 3),
            sf_netgen::MIN_ELEMENTS_ACROSS
        );
        meshed.message.push_str(&note);
        meshed.report.message.push_str(&note);
        if meshed.report.verdict < sf_fem::Verdict::Warn {
            meshed.report.verdict = sf_fem::Verdict::Warn;
        }
    }
    if !matches!(meshed.report.verdict, sf_fem::Verdict::Good) {
        warnings.push(if n > 1 {
            format!("Mesh quality of `{}`: {}", b.name, meshed.message)
        } else {
            format!("Mesh quality: {}", meshed.message)
        });
    }
    Ok(BodyMesh {
        meshed,
        coarsening,
        maxh,
        coarsest,
        wall,
        thin,
        across,
        hollow_per_radius: hollow_used,
        wall_rules,
        face_tris,
        solid,
        volume_error,
        surface_seconds,
        mesh_seconds,
    })
}

/// The finite element analysis of the body (or, with `Common::extra`, of all the bodies
/// together, each meshed on its own and joined where they touch by the setup's contact), as the
/// answer of `analysis.check`. `beam` is the beam check's answer when it was worked out too
/// (`auto`, one body), kept under `beam` for comparison.
#[allow(clippy::too_many_arguments)]
pub fn answer(
    c: &Common,
    ask: &Ask,
    mesher: &Mesher,
    method: Method,
    beam: Option<&Value>,
    cap: usize,
    choice: SolverChoice,
    job: &Job,
) -> Result<Value, CommandError> {
    let start = Instant::now();
    let ctl = JobControl::new(job);
    ctl.check()?;
    ctl.stage("Preparing the surface", share::SURFACE.0);
    let mat = c.mat;
    let setup = &c.setup;
    let together = c.together();
    let contact = setup.options.contact.unwrap_or(Contact::Bonded);
    let mut warnings = c.warnings.clone();
    warnings.extend(node_limit_warning(cap));
    if let Some(b) = beam {
        for w in b["warnings"].as_array().into_iter().flatten() {
            if let Some(w) = w.as_str()
                && !c.warnings.iter().any(|x| x == w)
            {
                warnings.push(format!("Beam check (for comparison): {w}"));
            }
        }
    }
    let bodies = bodies_of(c);
    let n = bodies.len();
    // a part-wide face number as (body, local face)
    let where_is = |g: usize| -> Option<(usize, usize)> {
        bodies
            .iter()
            .enumerate()
            .find_map(|(k, b)| b.local(g).map(|f| (k, f)))
    };
    let mut targets: Vec<Vec<usize>> = vec![Vec::new(); n]; // per body, its faces with a support or a load
    let used_faces = c
        .used_supports
        .iter()
        .map(|k| c.res.supports[*k])
        .chain(c.used_loads.iter().map(|k| c.res.loads[*k]));
    for g in used_faces.flatten() {
        if let Some((k, f)) = where_is(g) {
            targets[k].push(f);
        }
    }
    for t in &mut targets {
        t.sort_unstable();
        t.dedup();
    }
    // each body's share of the node cap goes by its volume
    let caps: Vec<usize> = if n == 1 {
        vec![cap]
    } else {
        let vols: Vec<f64> = bodies
            .iter()
            .map(|b| b.shape.properties().map_or(0.0, |p| p.volume.max(0.0)))
            .collect();
        let total: f64 = vols.iter().sum();
        vols.iter()
            .map(|v| {
                let share = if total > 0.0 {
                    v / total
                } else {
                    1.0 / n as f64
                };
                ((cap as f64 * share) as usize).max(cap / (4 * n)).max(1)
            })
            .collect()
    };
    ctl.check()?;
    let mut metas: Vec<BodyMesh> = Vec::with_capacity(n);
    for (k, b) in bodies.iter().enumerate() {
        metas.push(mesh_body(
            b,
            (k, n),
            &targets[k],
            setup.options.mesh_size,
            mesher,
            caps[k],
            &ctl,
            &mut warnings,
        )?);
    }
    let mesh_seconds: f64 = metas.iter().map(|m| m.mesh_seconds).sum();
    let surface_seconds: f64 = metas.iter().map(|m| m.surface_seconds).sum();
    let maxh = metas.iter().map(|m| m.maxh).fold(0.0, f64::max);
    let finest = metas.iter().map(|m| m.maxh).fold(f64::INFINITY, f64::min);
    ctl.check()?;
    let setup_start = Instant::now();
    ctl.stage("Putting the supports and loads on the mesh", share::SETUP.0);
    // one mesh of all the bodies, their nodes kept apart
    let merged;
    let (mesh, body_of_tet): (&TetMesh, Vec<usize>) = if n == 1 {
        let m = &metas[0].meshed.mesh;
        (m, vec![0; m.tet_count()])
    } else {
        let parts: Vec<TetMesh> = metas.iter().map(|m| m.meshed.mesh.clone()).collect();
        let (m, body) = TetMesh::merged(&parts).map_err(|e| {
            CommandError::new(
                "mesh_failed",
                format!("The meshes of the bodies could not be put together: {e}."),
            )
        })?;
        merged = m;
        (&merged, body)
    };
    if let Some(keep) = &c.keep_mesh
        && let Ok(mut k) = keep.lock()
    {
        *k = Some(mesh.clone());
    }
    let mut node_start: Vec<usize> = Vec::with_capacity(n + 1);
    node_start.push(0);
    for m in &metas {
        node_start.push(node_start.last().copied().unwrap_or(0) + m.meshed.mesh.nodes.len());
    }
    let body_of_node = |node: usize| -> usize {
        node_start
            .iter()
            .rposition(|s| *s <= node)
            .unwrap_or(0)
            .min(n - 1)
    };
    // the mesh faces on the faces with supports and loads
    let boundary = mesh.boundary_faces();
    let geo: Vec<(V3, V3)> = boundary
        .iter()
        .map(|f| {
            let a = mesh.face_area_vector(f);
            let l = norm(a);
            (
                mesh.face_centroid(f),
                if l > 0.0 { scale(a, 1.0 / l) } else { [0.0; 3] },
            )
        })
        .collect();
    // per part-wide face with a support or a load, the mesh faces on it; every face of a body
    // competes, so a mesh face goes to the face it is nearest to (a load face just above a
    // parallel face does not take the faces of that one)
    let mut on_mesh: std::collections::HashMap<usize, OnMesh> = Default::default();
    for (k, (b, meta)) in bodies.iter().zip(&metas).enumerate() {
        let mine: Vec<usize> = (0..boundary.len())
            .filter(|i| n == 1 || body_of_tet[boundary[*i].tet] == k)
            .collect();
        let g: Vec<(V3, V3)> = mine.iter().map(|i| geo[*i]).collect();
        let found = faces_on(&g, &meta.face_tris, FACE_TOLERANCE * meta.maxh);
        for f in &targets[k] {
            let faces: Vec<Face> = found[*f]
                .iter()
                .map(|i| boundary[mine[*i]].clone())
                .collect();
            let area = faces.iter().map(|f| norm(mesh.face_area_vector(f))).sum();
            on_mesh.insert(b.face_start + f, OnMesh { faces, area });
        }
    }
    let empty = OnMesh {
        faces: Vec::new(),
        area: 0.0,
    };
    let on = |g: usize| -> &OnMesh { on_mesh.get(&g).unwrap_or(&empty) };
    let face_geo = |g: usize| where_is(g).and_then(|(k, f)| bodies[k].faces.get(f));
    let mut face_json: Vec<Value> = Vec::new();
    let mut check_cover = |id: &str,
                           g: usize,
                           warnings: &mut Vec<String>|
     -> Result<(), CommandError> {
        let m = on(g);
        let want = face_geo(g).map_or(0.0, |x| x.area);
        face_json.push(
            json!({"id": id, "mesh_faces": m.faces.len(), "area_mm2": (m.area * 1e3).round() / 1e3,
                               "face_area_mm2": (want * 1e3).round() / 1e3}),
        );
        if m.faces.is_empty() {
            return Err(CommandError::new(
                    "face_not_meshed",
                    format!("{id}: its face could not be found on the mesh."),
                )
                .with_hint("Give a smaller element size (the \"Element size (mm)\" field), or put it on another face."));
        }
        if want > 0.0 && (m.area / want - 1.0).abs() > 0.02 {
            warnings.push(format!(
                "{id}: the mesh faces found on its face cover {:.1} % of it.",
                100.0 * m.area / want
            ));
        }
        Ok(())
    };
    // the problem: each body of its own material
    let fem_materials: Vec<Material> = bodies
        .iter()
        .map(|b| {
            Material::new(b.mat.youngs_modulus, b.mat.poisson_ratio).map_err(|e| {
                CommandError::new(
                    "bad_material",
                    format!("The material {} cannot be used: {}", b.mat.name, e.0),
                )
            })
        })
        .collect::<Result<_, _>>()?;
    let mut problem = Problem::new(mesh, fem_materials[0]);
    if n > 1 {
        problem
            .set_element_materials(body_of_tet.iter().map(|b| fem_materials[*b]).collect())
            .map_err(fem_error)?;
    }
    problem.set_ordering(choice.ordering);
    if let Some(t) = choice.threads {
        problem.set_threads(t);
    }
    let mut fixed_nodes: Vec<usize> = Vec::new();
    let mut held_faces: Vec<usize> = Vec::new(); // part-wide
    let mut pin_centre_done = vec![false; n];
    for k in &c.used_supports {
        let x = &setup.supports[*k];
        let Some((body, f)) = c.res.supports[*k].and_then(where_is) else {
            continue;
        };
        let g = bodies[body].face_start + f;
        check_cover(&x.id, g, &mut warnings)?;
        let m = on(g);
        let nodes = TetMesh::face_nodes(&m.faces);
        held_faces.push(g);
        match x.kind {
            SupportKind::Fixed => {
                problem.fix(&nodes, [true; 3]).map_err(fem_error)?;
                fixed_nodes.extend(&nodes);
            }
            SupportKind::Pinned => {
                // held in its own plane, free to turn: the components across the face are held
                // and the one along its normal is free, except at the node nearest its centre
                // (one such node per body)
                let g = &bodies[body].faces[f];
                let nrm = crate::geom::unit(g.area_vector).unwrap_or([0.0; 3]);
                let axis = (0..3)
                    .max_by(|a, b| nrm[*a].abs().total_cmp(&nrm[*b].abs()))
                    .unwrap_or(0);
                let flat = norm(g.area_vector) >= 0.999 * g.area && nrm[axis].abs() >= 0.999;
                if flat {
                    let mut comps = [true; 3];
                    comps[axis] = false;
                    problem.fix(&nodes, comps).map_err(fem_error)?;
                    if !pin_centre_done[body]
                        && let Some(&centre) = nodes.iter().min_by(|a, b| {
                            norm(sub(mesh.nodes[**a], g.centroid))
                                .total_cmp(&norm(sub(mesh.nodes[**b], g.centroid)))
                        })
                    {
                        let mut along = [false; 3];
                        along[axis] = true;
                        problem.fix(&[centre], along).map_err(fem_error)?;
                        pin_centre_done[body] = true;
                    }
                } else {
                    problem.fix(&nodes, [true; 3]).map_err(fem_error)?;
                    fixed_nodes.extend(&nodes);
                    warnings.push(format!(
                        "{}: a pinned face that is not flat and square to X, Y or Z is held fixed in the finite element analysis.",
                        x.id
                    ));
                }
            }
        }
    }
    let boundary_nodes = TetMesh::face_nodes(&boundary);
    let nearest_node = |p: V3| -> usize {
        boundary_nodes
            .iter()
            .copied()
            .min_by(|a, b| norm(sub(mesh.nodes[*a], p)).total_cmp(&norm(sub(mesh.nodes[*b], p))))
            .unwrap_or(0)
    };
    let weights = sf_fem::element::face_weights(mesh.kind);
    for k in &c.used_loads {
        let l = &setup.loads[*k];
        let face = c.res.loads[*k].filter(|g| where_is(*g).is_some());
        if let Some(g) = face
            && l.kind != LoadKind::Gravity
        {
            check_cover(&l.id, g, &mut warnings)?;
        }
        match (l.kind, face) {
            (LoadKind::Force, Some(g)) => {
                let m = on(g);
                let force = l.vector.unwrap_or_default();
                problem
                    .add_traction(&m.faces, scale(force, 1.0 / m.area))
                    .map_err(fem_error)?;
            }
            (LoadKind::Pressure, Some(g)) => {
                problem
                    .add_pressure(&on(g).faces, l.pressure.unwrap_or_default())
                    .map_err(fem_error)?;
            }
            (LoadKind::Moment, Some(g)) => {
                // the couple spread over the face's nodes by their area shares
                let m = on(g);
                let mut share: std::collections::BTreeMap<usize, f64> = Default::default();
                for face in &m.faces {
                    let a = norm(mesh.face_area_vector(face));
                    for (nd, w) in face.nodes.iter().zip(weights) {
                        *share.entry(*nd).or_default() += a * w;
                    }
                }
                let (nodes, w): (Vec<usize>, Vec<f64>) =
                    share.into_iter().filter(|(_, w)| *w > 0.0).unzip();
                let pts: Vec<V3> = nodes.iter().map(|nd| mesh.nodes[*nd]).collect();
                let forces =
                    couple_forces(&pts, &w, l.vector.unwrap_or_default()).ok_or_else(|| {
                        CommandError::new(
                            "cannot_check",
                            format!("{}: the couple cannot be spread over its face.", l.id),
                        )
                    })?;
                for (nd, f) in nodes.iter().zip(forces) {
                    problem.add_point_force(*nd, f).map_err(fem_error)?;
                }
            }
            (LoadKind::Force, None) => {
                let p = l.point.unwrap_or_default();
                let nd = nearest_node(p);
                problem
                    .add_point_force(nd, l.vector.unwrap_or_default())
                    .map_err(fem_error)?;
                warnings.push(format!(
                    "{}: a force at a point acts on the nearest node; the stress right there is not meaningful.",
                    l.id
                ));
            }
            (LoadKind::Moment, None) => {
                let p = l.point.unwrap_or_default();
                let nd = nearest_node(p);
                let mut nodes: Vec<usize> = (0..mesh.tet_count())
                    .filter(|t| mesh.tet(*t).contains(&nd))
                    .flat_map(|t| mesh.tet(t).to_vec())
                    .collect();
                nodes.sort_unstable();
                nodes.dedup();
                let pts: Vec<V3> = nodes.iter().map(|x| mesh.nodes[*x]).collect();
                let forces =
                    couple_forces(&pts, &vec![1.0; pts.len()], l.vector.unwrap_or_default())
                        .ok_or_else(|| {
                            CommandError::new(
                                "cannot_check",
                                format!("{}: the couple cannot be put on the mesh.", l.id),
                            )
                        })?;
                for (x, f) in nodes.iter().zip(forces) {
                    problem.add_point_force(*x, f).map_err(fem_error)?;
                }
                warnings.push(format!(
                    "{}: a couple at a point acts on the elements around the nearest node; the stress right there is not meaningful.",
                    l.id
                ));
            }
            (LoadKind::Pressure, None) => {
                return Err(crate::check::invalid(format!("Load {} has no face.", l.id)));
            }
            (LoadKind::Gravity, _) => {
                let dir = crate::geom::unit(l.vector.unwrap_or([0.0, 0.0, -1.0]))
                    .unwrap_or([0.0, 0.0, -1.0]);
                // each element pulled by its own body's weight
                let g = scale(dir, l.g.unwrap_or(crate::check::G));
                problem
                    .add_body_force_per_element(|t| {
                        let density = bodies[body_of_tet.get(t).copied().unwrap_or(0)].mat.density;
                        scale(g, density * 1e-6)
                    })
                    .map_err(fem_error)?;
            }
        }
    }
    // the bodies joined where they touch: the penalty by the stiffest body (the joint then
    // gives way like a layer h / 1000 thick of the stiffest material, less for the others)
    let e_max = bodies
        .iter()
        .map(|b| b.mat.youngs_modulus)
        .fold(0.0, f64::max);
    let e_min = bodies
        .iter()
        .map(|b| b.mat.youngs_modulus)
        .fold(f64::INFINITY, f64::min);
    let penalty = PENALTY_FACTOR * e_max / finest;
    // frictionless or friction: the faces may come apart
    let frictionless = contact.may_open();
    let mu = (contact == Contact::Friction).then(|| {
        setup
            .options
            .contact_friction
            .unwrap_or(crate::setup::DEFAULT_FRICTION)
    });
    let gap_asked = setup.options.contact_gap.filter(|g| *g > 0.0);
    let close_gaps = together && frictionless && gap_asked.is_some();
    let stabilise_asked = setup.options.contact_stabilise == Some(true);
    let all_box = {
        let tris: Vec<[V3; 3]> = bodies.iter().flat_map(|b| b.tris.iter().copied()).collect();
        bbox_of(&tris).diagonal()
    };
    let stabilise = if together && frictionless && stabilise_asked {
        STABILISE_FACTOR * e_min / all_box.max(1e-9)
    } else {
        0.0
    };
    if together && !frictionless && (gap_asked.is_some() || stabilise_asked) {
        warnings.push("A gap that closes and the weak stabilising springs are for a frictionless contact only (or a friction contact): the bonded contact ties the faces that touch and leaves the rest open.".to_owned());
    }
    let points = if together {
        let touch = FACE_TOLERANCE * maxh;
        let reach = if close_gaps {
            touch.max(gap_asked.unwrap_or(0.0))
        } else {
            touch
        };
        let p = sf_fem::find_contact(mesh, &body_of_tet, reach);
        problem
            .add_contact_with(
                &p,
                contact.kind(),
                penalty,
                sf_fem::ContactOptions {
                    close_gaps,
                    stabilise,
                    friction: mu.unwrap_or(0.0),
                },
            )
            .map_err(fem_error)?;
        let touching = sf_fem::contact::contact_areas(&p);
        for (k, b) in bodies.iter().enumerate() {
            if !touching.iter().any(|((s, m), _)| *s == k || *m == k) {
                warnings.push(format!(
                    "The body `{}` touches no other body: it is checked as a piece of its own and must be held by its own supports.",
                    b.name
                ));
            }
        }
        p
    } else {
        Vec::new()
    };
    let setup_seconds = setup_start.elapsed().as_secs_f64();
    ctl.check()?;
    // solve
    let solve_start = Instant::now();
    let sol = problem.solve_with(&ctl).map_err(|e| {
        let err = fem_error(e);
        if !(together && err.code == "not_held") {
            return err;
        }
        let names: Vec<&str> = bodies.iter().map(|b| b.name).collect();
        let mut hint = err.hint.clone().unwrap_or_default();
        if contact == Contact::Friction {
            hint.push_str(" A friction contact holds along the touching faces only up to the friction coefficient times the force pressing them: a load along the faces above that, on a body held only through the contact, has no static equilibrium (the body slides away), and the contact does not hold a pull that lifts a body off. Hold the body itself, drive the sliding by a support that moves it, raise the coefficient, turn on the weak stabilising springs (\"Hold sideways\", contact_stabilise), or choose the bonded contact.");
        } else if contact == Contact::Frictionless {
            hint.push_str(if stabilise > 0.0 {
                " A frictionless contact holds only across the touching faces and only while they press; the weak stabilising springs stop sliding and turning along them, but not a pull that lifts a body off (or a body whose gap does not close). Hold the body itself, or choose the bonded contact."
            } else {
                " A frictionless contact holds only across the touching faces and only while they press: it does not stop sliding along them, or a pull that lifts a body off. Hold the body itself, turn on the weak stabilising springs (\"Hold sideways\", contact_stabilise), or choose the bonded contact."
            });
        }
        CommandError::new(
            &err.code,
            format!(
                "{} The bodies {} are checked together: a body is held through a contact only where it touches another.",
                err.message,
                names.join(", ")
            ),
        )
        .with_hint(hint)
    })?;
    let solve_seconds = solve_start.elapsed().as_secs_f64();
    let stress_start = Instant::now();
    let vm = sol.nodal_von_mises_with(&ctl).map_err(fem_error)?;
    let stress_seconds = stress_start.elapsed().as_secs_f64();
    ctl.check()?;
    let results_start = Instant::now();
    ctl.stage("Gathering the results", share::RESULTS.0);
    // each node takes its own body's strength
    let strength_at = |nd: usize| bodies[body_of_node(nd)].mat.yield_strength;
    let (max_vm, max_vm_node) = vm
        .iter()
        .copied()
        .enumerate()
        .map(|(nd, v)| (v, nd))
        .fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a });
    let (max_u, max_u_node) = sol.max_displacement();
    let safety: Vec<f64> = vm
        .iter()
        .enumerate()
        .map(|(nd, s)| {
            if *s > 0.0 {
                strength_at(nd) / s
            } else {
                f64::INFINITY
            }
        })
        .collect();
    // the weakest place: the smallest safety factor (with one material, where the stress is
    // highest)
    let (min_safety, weak_node) = if n == 1 {
        (
            if max_vm > 0.0 {
                strength_at(max_vm_node) / max_vm
            } else {
                f64::INFINITY
            },
            max_vm_node,
        )
    } else {
        safety
            .iter()
            .copied()
            .enumerate()
            .map(|(nd, x)| (x, nd))
            .fold(
                (f64::INFINITY, max_vm_node),
                |a, b| if b.0 < a.0 { b } else { a },
            )
    };
    let weak_vm = vm[weak_node];
    let weak_at = mesh.nodes[weak_node];
    let status = status_of(min_safety);
    // the stress away from the held faces (the stress at a fully held face is singular)
    let held_tris: Vec<[V3; 3]> = held_faces
        .iter()
        .filter_map(|g| where_is(*g))
        .flat_map(|(k, f)| metas[k].face_tris[f].iter().copied())
        .collect();
    let near_held = |p: V3| {
        held_tris
            .iter()
            .any(|t| point_triangle_distance(p, t) <= maxh)
    };
    let (away_vm, away_node) = (0..mesh.nodes.len())
        .filter(|nd| !near_held(mesh.nodes[*nd]))
        .map(|nd| (vm[nd], nd))
        .fold((0.0, usize::MAX), |a, b| if b.0 > a.0 { b } else { a });
    let peak_at = mesh.nodes[max_vm_node];
    if near_held(peak_at) {
        warnings.push(format!(
            "The highest stress ({max_vm:.1} MPa) is at a held face: a fully held face is stiffer than any real support, so the stress there grows as the mesh gets finer and has no exact value. Away from the held faces the highest is {away_vm:.1} MPa."
        ));
    }
    let (load_total, reaction_total) = sol.load_and_reaction_totals();
    let energy = sol.strain_energy().map_err(fem_error)?;
    ctl.check()?;
    // what the contact did
    let no_springs = sf_fem::ContactSolution {
        passes: 1,
        settled: true,
        ..Default::default()
    };
    let contact_json = together.then(|| {
        let cs = sol.contact.as_ref().unwrap_or(&no_springs);
        let mut pairs: Vec<PairSum> = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let key = (p.slave_body, p.master_body);
            let f = cs.forces.get(i).copied().unwrap_or_default();
            let st = cs.stabilising.get(i).copied().unwrap_or_default();
            let on = usize::from(cs.active.get(i).copied().unwrap_or(true));
            let g = cs.start_gap.get(i).copied().unwrap_or(0.0);
            let closed = usize::from(on == 1 && g > 0.0);
            let grip = cs.grip.get(i).copied().flatten();
            let sticking = usize::from(grip == Some(sf_fem::Grip::Stick));
            let slipping = usize::from(grip == Some(sf_fem::Grip::Slip));
            let fr = cs.friction.get(i).copied().unwrap_or_default();
            // the pressing force: the force along the master's normal (into the slave)
            let pressed = dot(f, p.normal).max(0.0);
            match pairs.iter_mut().find(|x| x.bodies == key) {
                Some(x) => {
                    x.area += p.area;
                    x.points += 1;
                    x.force = add(x.force, f);
                    x.pressing += on;
                    x.gap = (x.gap.0.min(g), x.gap.1.max(g));
                    x.closed += closed;
                    x.stabilising = add(x.stabilising, st);
                    x.sticking += sticking;
                    x.slipping += slipping;
                    x.friction = add(x.friction, fr);
                    x.pressed += pressed;
                }
                None => pairs.push(PairSum {
                    bodies: key,
                    area: p.area,
                    points: 1,
                    force: f,
                    pressing: on,
                    gap: (g, g),
                    closed,
                    stabilising: st,
                    sticking,
                    slipping,
                    friction: fr,
                    pressed,
                }),
            }
        }
        if !cs.settled {
            warnings.push(if mu.is_some() {
                format!(
                    "The friction contact did not settle in {} passes: some places kept changing between sticking and slipping (or between pressing and coming apart). The result is that of the last pass, which is in equilibrium but may break the friction law at those places; treat the contact forces as rough.",
                    cs.passes
                )
            } else {
                format!(
                    "The frictionless contact did not settle in {} passes: some places where the bodies barely touch kept changing between pressing and coming apart. The result is that of the last pass.",
                    cs.passes
                )
            });
        }
        for x in &pairs {
            let (held, across) = (norm(x.stabilising), norm(x.force));
            if stabilise > 0.0 && held > STABILISE_WARN * across.max(1e-300) {
                warnings.push(format!(
                    "The weak stabilising springs between {} and {} carry {} N, {:.1} % of the {} N through the joint: the result leans on them (a body that would slide or turn freely). Hold the body itself for a result that does not.",
                    bodies[x.bodies.0].name,
                    bodies[x.bodies.1].name,
                    crate::sig(held, 3),
                    100.0 * held / across.max(1e-300),
                    crate::sig(across, 3)
                ));
            }
        }
        json!({
            "kind": contact.name(),
            "penalty_n_per_mm3": num(penalty),
            "penalty_note": "Each touching place is joined by stiff springs of this stiffness per unit area (1000 E / h, h the finest element size of the bodies): the joint gives way like a layer of the material h / 1000 thick.",
            "pairs": pairs.iter().map(|x| {
                let mut v = json!({
                    "bodies": [bodies[x.bodies.0].name, bodies[x.bodies.1].name],
                    "area_mm2": (x.area * 1e3).round() / 1e3,
                    "points": x.points,
                    "pressing_points": x.pressing,
                    "force_n": p3(x.force),
                    "force_note": "The force the second body puts on the first through the joint.",
                });
                if close_gaps {
                    v["start_gap_mm"] = json!([num(x.gap.0), num(x.gap.1)]);
                    v["closed_points"] = json!(x.closed);
                    v["gap_closed"] = json!(x.closed > 0);
                }
                if stabilise > 0.0 {
                    v["stabilising_force_n"] = p3(x.stabilising);
                }
                if let Some(mu) = mu {
                    v["sticking_points"] = json!(x.sticking);
                    v["slipping_points"] = json!(x.slipping);
                    v["friction_force_n"] = p3(x.friction);
                    v["friction_limit_n"] = num(mu * x.pressed);
                    v["friction_note"] = json!("The part of the force through the joint that friction carries along the faces, and its limit: the friction coefficient times the force pressing the faces together. A place sticks while its force along the faces is below its limit and slips with the limit otherwise.");
                }
                v
            }).collect::<Vec<_>>(),
            "passes": cs.passes,
            "settled": cs.settled,
            "energy_nmm": num(cs.energy),
            "close_gaps": close_gaps,
            "max_gap_mm": gap_asked.filter(|_| close_gaps),
            "gap_note": if close_gaps { json!("Faces up to max_gap_mm apart count as a contact that starts open: each place presses only once the load has closed its gap (small displacements: the places and directions of the start are kept). The gaps are those of the meshes, so on curved faces they include the faceting of the surface.") } else { Value::Null },
            "stabilise_n_per_mm3": if stabilise > 0.0 { num(stabilise) } else { Value::Null },
            "friction": mu.map_or(Value::Null, num),
            "friction_note": if mu.is_some() { json!("Coulomb friction with small sliding, the load taken in one step from the unloaded state (no load history: a load taken off again, or loads one after another, are not followed). A body held only by friction against a load along the faces above the friction limit has no static equilibrium: the check stops with not_held. Each slave face sticks or slips as a whole.") } else { Value::Null },
        })
    });
    // the answer
    let defl_at = mesh.nodes[max_u_node];
    let solid: f64 = metas.iter().map(|m| m.solid).sum();
    let mesh_volume: f64 = metas.iter().map(|m| m.meshed.info.mesh_volume).sum();
    let volume_error = metas
        .iter()
        .map(|m| m.volume_error)
        .max_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or(0.0);
    let names: Vec<&str> = bodies.iter().map(|b| b.name).collect();
    let body_name = if together {
        names.join(" + ")
    } else {
        c.body.name.clone()
    };
    let verdict = |m: &BodyMesh| format!("{:?}", m.meshed.report.verdict);
    let worst = metas
        .iter()
        .max_by_key(|m| match m.meshed.report.verdict {
            sf_fem::Verdict::Good => 0,
            sf_fem::Verdict::Warn => 1,
            _ => 2,
        })
        .unwrap_or(&metas[0]);
    let mut report = vec![
        if together {
            format!(
                "Stress check of the bodies {} together by finite elements, {} where they touch ({DISCLAIMER}).",
                names.join(", "),
                contact.name()
            )
        } else {
            format!(
                "Stress check of {} by finite elements ({DISCLAIMER}).",
                c.body.name
            )
        },
        if together && bodies.iter().any(|b| b.mat.name != mat.name) {
            format!(
                "Materials: {}.",
                bodies
                    .iter()
                    .map(|b| format!(
                        "{} {} (E {} MPa, Poisson {}, yield {} MPa)",
                        b.name,
                        b.mat.name,
                        b.mat.youngs_modulus,
                        b.mat.poisson_ratio,
                        b.mat.yield_strength
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        } else {
            format!(
                "Material: {} (E {} MPa, Poisson {}, yield {} MPa).",
                mat.name, mat.youngs_modulus, mat.poisson_ratio, mat.yield_strength
            )
        },
        format!(
            "Mesh: {} 10-node tetrahedra, {} nodes, element size {:.3} mm, quality {}; volume {:+.3} % from the solid's.",
            mesh.tet_count(),
            mesh.nodes.len(),
            maxh,
            verdict(worst),
            100.0 * volume_error
        ),
        format!(
            "Largest von Mises stress {:.2} MPa (nodal, indicative); smallest safety factor {}; status {status}.",
            max_vm,
            if min_safety.is_finite() {
                format!("{min_safety:.2}")
            } else {
                "none (no stress)".to_owned()
            }
        ),
        format!("Largest displacement {} mm.", crate::sig(max_u, 3)),
    ];
    if let Some(cj) = &contact_json {
        for p in cj["pairs"].as_array().into_iter().flatten() {
            report.push(format!(
                "Contact {} between {} and {}: {} mm2, force {} N{}.",
                contact.name(),
                p["bodies"][0].as_str().unwrap_or("?"),
                p["bodies"][1].as_str().unwrap_or("?"),
                p["area_mm2"],
                p["force_n"],
                match p["gap_closed"].as_bool() {
                    Some(true) => format!(
                        "; a gap of {} to {} mm at the start, closed at {} of {} places",
                        p["start_gap_mm"][0], p["start_gap_mm"][1], p["closed_points"], p["points"]
                    ),
                    Some(false) => format!(
                        "; a gap of {} to {} mm at the start, not closed",
                        p["start_gap_mm"][0], p["start_gap_mm"][1]
                    ),
                    None => String::new(),
                }
            ));
            if let Some(mu) = mu {
                report.push(format!(
                    "  Friction (coefficient {}): {} places stick, {} slip; friction carries {} N along the faces, limit {} N.",
                    crate::sig(mu, 3),
                    p["sticking_points"],
                    p["slipping_points"],
                    p["friction_force_n"],
                    p["friction_limit_n"]
                ));
            }
        }
    }
    report.extend(warnings.iter().cloned());
    let attempts: Vec<Value> = metas
        .iter()
        .enumerate()
        .flat_map(|(k, m)| {
            let name = names[k];
            m.meshed.attempts.iter().map(move |a| {
                let mut v = json!({"why": a.why, "maxh_mm": a.maxh, "refine_points": a.refine_points,
                   "verdict": a.verdict.map(|v| format!("{v:?}")), "tets": a.tets, "nodes": a.nodes,
                   "seconds": a.seconds, "message": a.message, "straightened": a.straightened,
                   "estimated_nodes": a.estimated_nodes});
                if together {
                    v["body"] = json!(name);
                }
                v
            })
        })
        .collect();
    let first = &metas[0];
    let mut fem = json!({
        "element": "T10 (10-node tetrahedra, linear elastic, isotropic)",
        "elements": mesh.tet_count(),
        "nodes": mesh.nodes.len(),
        "node_limit": cap,
        "straightened_elements": metas.iter().map(|m| m.meshed.straightened).sum::<usize>(),
        "maxh_mm": maxh,
        "coarsened": first.coarsening.as_ref().map(|co| json!({
            "wanted_maxh_mm": co.wanted_maxh,
            "wanted_nodes": co.wanted_nodes,
            "factor": (co.factor * 1e3).round() / 1e3,
            "tries": co.steps + 1,
        })),
        "size_rule": if setup.options.mesh_size.is_some() { "given (mesh_size)" } else { "the smaller of the box diagonal / 20 and the thinnest wall; walls thinner than 3.25 times that meshed at their thickness / 3.25 on their faces and in their middle (aiming at 2.5 elements across); hollow curved faces (holes, fillets) r / 5 and rounded ones r / 2 (not below a tenth of the global size); faces with supports and loads half size; refined on the faces themselves" },
        "thinnest_wall_mm": metas.iter().filter_map(|m| m.wall).reduce(f64::min).map(num),
        "walls_refined": metas.iter().all(|m| m.wall_rules),
        "hollow_per_radius": metas.iter().map(|m| m.hollow_per_radius).fold(f64::INFINITY, f64::min),
        "thinnest_wall": metas
            .iter()
            .filter_map(|m| m.thin.map(|t| (t, m.across)))
            .min_by(|a, b| a.0.thickness.total_cmp(&b.0.thickness))
            .map(|(t, a)| json!({
                "thickness_mm": num(t.thickness),
                "from": p3(t.from),
                "to": p3(t.to),
                "middle": p3(t.middle()),
                "elements_across": a.map(|a| num(a.layers)),
                "element_size_mm": a.map(|a| num(a.size)),
                "elements_on_line": a.map(|a| a.elements),
            })),
        "mesher": format!("Netgen {}", mesher.netgen_version()),
        "mesh_seconds": mesh_seconds,
        "solve_seconds": solve_seconds,
        "seconds": start.elapsed().as_secs_f64(),
        "times": {
            "surface_s": surface_seconds,
            "mesh_s": mesh_seconds,
            "setup_s": setup_seconds,
            "elements_s": sol.times.elements,
            "assembly_s": sol.times.assembly,
            "factorisation_s": sol.times.factorisation,
            "ordering_s": sol.times.symbolic,
            "ordering": match sol.times.ordering {
                sf_fem::Ordering::NestedDissection => "nested dissection",
                _ => "minimum degree",
            },
            "factor_entries": sol.times.factor_entries,
            "substitution_s": sol.times.substitution,
            "check_s": sol.times.check,
            "stresses_s": stress_seconds,
            "results_s": results_start.elapsed().as_secs_f64(),
            "threads": sol.times.threads,
            "unknowns": sol.times.unknowns,
            "stiffness_entries": sol.times.stiffness_entries,
        },
        "solid_volume_mm3": solid,
        "mesh_volume_mm3": mesh_volume,
        "volume_error": volume_error,
        "quality": {
            "verdict": verdict(worst),
            "message": worst.meshed.message,
            "min_dihedral_deg": num(metas.iter().map(|m| m.meshed.report.min_dihedral.min).fold(f64::INFINITY, f64::min)),
            "min_jacobian_ratio": num(metas.iter().map(|m| m.meshed.report.jacobian_ratio.min).fold(f64::INFINITY, f64::min)),
            "attempts": attempts,
        },
        "faces": face_json,
        "max_von_mises_mpa": num(max_vm),
        "max_von_mises_at": p3(peak_at),
        "max_von_mises_away_from_held_mpa": num(away_vm),
        "max_von_mises_away_from_held_at": if away_node == usize::MAX { Value::Null } else { p3(mesh.nodes[away_node]) },
        "stress_note": "Von Mises stress at the nodes: each element's value at the node, averaged over the elements around it. Indicative.",
        "max_displacement_mm": num(max_u),
        "max_displacement_at": p3(defl_at),
        "load_total_n": load_total,
        "reaction_total_n": reaction_total,
        "strain_energy_nmm": num(energy),
        "residual": num(sol.residual),
    });
    if together {
        // per body: the largest von Mises stress, the smallest safety factor, the largest
        // displacement
        let mut per_body = vec![(0.0f64, f64::INFINITY, 0.0f64); n];
        for (nd, u) in sol.displacement.iter().enumerate() {
            let k = body_of_node(nd);
            per_body[k].0 = per_body[k].0.max(vm[nd]);
            per_body[k].1 = per_body[k].1.min(safety[nd]);
            per_body[k].2 = per_body[k].2.max(norm(*u));
        }
        fem["bodies"] = json!(
            bodies
                .iter()
                .zip(&metas)
                .zip(&caps)
                .enumerate()
                .map(|(k, ((b, m), share))| json!({
                    "name": b.name,
                    "material": b.mat.name,
                    "max_von_mises_mpa": num(per_body[k].0),
                    "min_safety": num(per_body[k].1),
                    "max_displacement_mm": num(per_body[k].2),
                    "elements": m.meshed.mesh.tet_count(),
                    "nodes": m.meshed.mesh.nodes.len(),
                    "node_share": share,
                    "maxh_mm": m.maxh,
                    "coarsest_mm": m.coarsest,
                    "coarsened": m.coarsening.is_some(),
                    "solid_volume_mm3": m.solid,
                    "volume_error": m.volume_error,
                    "quality": verdict(m),
                }))
                .collect::<Vec<_>>()
        );
        fem["contact"] = contact_json.clone().unwrap_or(Value::Null);
    }
    let mut out = json!({
        "doc": c.id,
        "fem": fem,
        "disclaimer": DISCLAIMER,
        "method": "fem",
        "method_asked": method.name(),
        "reliable": true,
        "status": status,
        "min_safety": num(min_safety),
        "weakest": {"kind": "von_mises", "location": p3(weak_at), "sigma_mpa": num(weak_vm)},
        "max_deflection": {"mm": num(max_u), "location": p3(defl_at)},
        "material": crate::commands::material_json(mat),
        "body": body_name,
        "bodies": c.names,
        "supports_used": c.used_supports.iter().map(|k| setup.supports[*k].id.clone()).collect::<Vec<_>>(),
        "loads_used": c.used_loads.iter().map(|k| setup.loads[*k].id.clone()).collect::<Vec<_>>(),
        "options": {
            "method": setup.options.method.map_or("auto", Method::name),
            "mesh_size": setup.options.mesh_size,
        },
        "volume_mm3": (solid * 1e4).round() / 1e4,
        "regions": [{
            "kind": "von_mises",
            "safety": num(min_safety),
            "sigma_mpa": num(weak_vm),
            "location": p3(weak_at),
            "note": if n > 1 { "The smallest safety factor at a node of the finite element mesh: the von Mises stress there against its body's strength (indicative)." } else { "The largest von Mises stress at a node of the finite element mesh (indicative)." },
        }],
        "warnings": warnings,
        "report": report,
    });
    if together {
        out["all_bodies"] = json!(true);
        out["options"]["contact"] = json!(contact.name());
        out["options"]["contact_gap"] = json!(gap_asked);
        out["options"]["contact_stabilise"] = json!(stabilise_asked);
        out["options"]["contact_friction"] = json!(mu);
        out["weakest"]["body"] = json!(names[body_of_node(weak_node)]);
        out["materials"] = json!(
            bodies
                .iter()
                .map(|b| json!({"body": b.name, "material": crate::commands::material_json(b.mat)}))
                .collect::<Vec<_>>()
        );
        // the strength the smallest safety factor is taken against is the weakest body's
        out["material"] = crate::commands::material_json(bodies[body_of_node(weak_node)].mat);
        out["max_deflection"]["body"] = json!(names[body_of_node(max_u_node)]);
        out["contact"] = contact_json.unwrap_or(Value::Null);
    }
    if let Some(b) = beam {
        out = with_beam(out, b);
    }
    if ask.overlay {
        out["overlay"] = surface_overlay(mesh, &boundary, &safety);
    }
    ctl.check()?;
    job.report("Done", None, 1.0);
    Ok(out)
}
