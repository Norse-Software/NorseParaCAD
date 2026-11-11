//! Finding and loading the mesher library, the meshing options, and one meshing call.

use std::ffi::{OsStr, c_int};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sf_fem::{Control, NoControl, TetKind, TetMesh};

use crate::ffi;
use crate::refine::{MAX_SURFACE_SAMPLES, RefineSurface, estimate_nodes_for};
use crate::surface::{SurfaceError, SurfaceMesh};

/// The file name of the shim library.
pub const LIBRARY_FILE: &str = "librf_netgen.so";

/// The environment variable naming a folder to look in first (see `sf_core::names::env_var_os`).
pub const ENV_DIR: &str = "NORSE_PARACAD_NETGEN_DIR";

/// The interface version of the shim this crate speaks (`RF_NG_ABI` in `cpp/shim.cpp`). Version 2
/// added `rf_ng_progress` and `rf_ng_cancel` (watching and stopping a meshing), version 3 Netgen's
/// own refinement and optimisation settings (`NetgenTuning`).
pub const ABI_VERSION: i32 = 3;

/// How often a meshing is looked at from its watching thread (progress, and the cancel flag
/// passed on to Netgen).
pub const WATCH_EVERY: Duration = Duration::from_millis(50);

/// One meshing at a time in this process, held around the shim call and its watching thread.
/// The shim serialises meshings too, but Netgen's stop flag is one for the process: only the
/// thread holding this lock may set it, so a cancel never stops someone else's meshing.
static MESHING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What `Control::progress` is told while a meshing waits for another to end.
pub const WAITING_STAGE: &str = "Waiting for another meshing to end";

/// The words for the steps of a meshing, as `Control::progress` is told them.
pub fn step_name(step: i32) -> &'static str {
    match step {
        1 => "Meshing: reading the surface",
        2 => "Meshing: finding the edges",
        3 => "Meshing the surface",
        4 => "Meshing the volume",
        5 => "Meshing: second-order nodes",
        6 => "Meshing: handing the mesh over",
        _ => "Meshing",
    }
}

/// The default cap on the number of nodes of a mesh (T10): about 3 GB and 7 s of solving (18 s in all)
/// on the development machine (`docs/ANALYSIS.md`).
pub const DEFAULT_MAX_NODES: usize = 100_000;

/// The tuning `MeshOptions::new` gives: Netgen's defaults, with 6 passes of the volume
/// optimisation instead of 3 (on the bearing housing of `sf-analysis/tests/fem_housing.rs` it
/// left fewer flat elements for 10 % more time).
pub const DEFAULT_TUNING: NetgenTuning = NetgenTuning {
    opt_steps_3d: 6,
    ..NetgenTuning::NETGEN
};

/// Netgen's own default grading (how fast the element size may grow away from small features).
pub const DEFAULT_GRADING: f64 = 0.3;

/// The most size samples one refinement box may take (the shim's limit too): a box is covered by
/// points at most `h` apart, so a large box with a small `h` would take very long.
pub const MAX_BOX_SAMPLES: usize = 2_000_000;

/// A refused mesh when the estimate is this many times the node cap (the estimate is rough, so
/// only far-off requests are refused before meshing; the exact count is checked after). The
/// estimate counts the refinements (`refine::estimate_nodes_for`) and was measured at 0.6 to 1.3
/// times Netgen's count (a beam, a plate with a hole, a cylinder with a hole, a block refined on
/// one face, the bearing housing of `sf-analysis/tests/fem_housing.rs`), so 3 refuses nothing
/// that could fit.
pub const ESTIMATE_MARGIN: usize = 3;

/// A box in which the element size is at most `h`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefineBox {
    /// Lower corner.
    pub min: [f64; 3],
    /// Upper corner.
    pub max: [f64; 3],
    /// Largest element size inside.
    pub h: f64,
}

impl RefineBox {
    /// How many size samples the box takes: per axis `ceil(length / h)` steps (at least one) and
    /// both ends, so a flat box (a plane face) still counts.
    pub fn samples(&self) -> usize {
        (0..3)
            .map(|d| {
                let n = ((self.max[d] - self.min[d]) / self.h).ceil();
                if n.is_finite() && n < MAX_BOX_SAMPLES as f64 {
                    (n as usize).max(1) + 1
                } else {
                    MAX_BOX_SAMPLES + 1
                }
            })
            .fold(1usize, usize::saturating_mul)
    }
}

/// A point near which the element size is at most `h`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefinePoint {
    /// Where.
    pub at: [f64; 3],
    /// Largest element size there.
    pub h: f64,
}

/// Netgen's own size refinement and optimisation, on top of the sizes asked for. Zero (or, for
/// the two factors, any value at or below zero where it says so) is Netgen's own default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetgenTuning {
    /// Netgen's own refinement on curved parts of the surface, in elements per radius of
    /// curvature: above zero, the size is at most `radius / curvature_safety` where the
    /// surface's triangles bend (Netgen's surface curvature rule for triangle surfaces, which is
    /// off by default, is turned on with this factor). Zero: off. The stress check's own rule
    /// on curved faces (`policy::surface_rules_with`) is separate.
    pub curvature_safety: f64,
    /// Where two separate parts of the surface come close, the size is at most their distance
    /// times this (Netgen's 1.2; below zero: off).
    pub chart_distance: f64,
    /// Near a short edge of the surface, the size is at most its length times this (Netgen's
    /// 0.5; below zero: off).
    pub line_length: f64,
    /// Passes of the volume optimisation (Netgen's 3).
    pub opt_steps_3d: u32,
    /// Passes of the surface optimisation (Netgen's 3).
    pub opt_steps_2d: u32,
}

impl NetgenTuning {
    /// Netgen's own defaults for every setting.
    pub const NETGEN: NetgenTuning = NetgenTuning {
        curvature_safety: 0.0,
        chart_distance: 0.0,
        line_length: 0.0,
        opt_steps_3d: 0,
        opt_steps_2d: 0,
    };
}

/// How to mesh. Elements are always second order (T10).
#[derive(Clone, Debug, PartialEq)]
pub struct MeshOptions {
    /// Largest element size everywhere.
    pub maxh: f64,
    /// 0 (uniform) to 1 (fast growth away from small features).
    pub grading: f64,
    /// Smaller sizes inside boxes.
    pub boxes: Vec<RefineBox>,
    /// Smaller sizes near points.
    pub points: Vec<RefinePoint>,
    /// Smaller sizes on faces (sampled into points when the meshing is made, see
    /// `crate::refine`).
    pub surfaces: Vec<RefineSurface>,
    /// The most nodes the mesh may have.
    pub max_nodes: usize,
    /// Netgen's own refinement and optimisation.
    pub tuning: NetgenTuning,
}

impl MeshOptions {
    /// `maxh` everywhere, the default grading and node cap, no refinements.
    pub fn new(maxh: f64) -> MeshOptions {
        MeshOptions {
            maxh,
            grading: DEFAULT_GRADING,
            boxes: Vec::new(),
            points: Vec::new(),
            surfaces: Vec::new(),
            max_nodes: DEFAULT_MAX_NODES,
            tuning: DEFAULT_TUNING,
        }
    }

    /// Every size positive and finite, the grading within 0..1, box corners in order and boxes
    /// not too fine for their size.
    pub fn validate(&self) -> Result<(), NetgenError> {
        let bad = |s: String| Err(NetgenError::BadOptions(s));
        if !(self.maxh > 0.0 && self.maxh.is_finite()) {
            return bad(format!(
                "the element size must be positive, not {}",
                self.maxh
            ));
        }
        if !(0.0..=1.0).contains(&self.grading) {
            return bad(format!(
                "the grading must be between 0 and 1, not {}",
                self.grading
            ));
        }
        for (i, b) in self.boxes.iter().enumerate() {
            if !(b.h > 0.0 && b.h.is_finite()) || b.min.iter().chain(&b.max).any(|c| !c.is_finite())
            {
                return bad(format!(
                    "refinement box {i} has a size or corner that is not a positive finite number"
                ));
            }
            if (0..3).any(|d| b.max[d] < b.min[d]) {
                return bad(format!("refinement box {i} has its corners swapped"));
            }
            if b.samples() > MAX_BOX_SAMPLES {
                return bad(format!(
                    "refinement box {i} is too large for its element size {} (more than {MAX_BOX_SAMPLES} samples)",
                    b.h
                ));
            }
        }
        for (i, p) in self.points.iter().enumerate() {
            if !(p.h > 0.0 && p.h.is_finite()) || p.at.iter().any(|c| !c.is_finite()) {
                return bad(format!(
                    "refinement point {i} is not a positive finite size at a finite place"
                ));
            }
        }
        for (i, f) in self.surfaces.iter().enumerate() {
            if !f.is_valid() {
                return bad(format!(
                    "refinement surface {i} has a size or corner that is not a positive finite number"
                ));
            }
        }
        if self.max_nodes == 0 {
            return bad("the node cap must be above zero".into());
        }
        let t = &self.tuning;
        if !(t.curvature_safety >= 0.0 && t.curvature_safety.is_finite())
            || !t.chart_distance.is_finite()
            || !t.line_length.is_finite()
            || t.opt_steps_3d > 100
            || t.opt_steps_2d > 100
        {
            return bad(format!(
                "the mesher's refinement settings are out of range: {t:?}"
            ));
        }
        Ok(())
    }
}

/// Why the mesher itself failed (the shim's error codes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The shim found the input out of range (the Rust checks should have caught it).
    BadInput,
    /// Netgen refused the surface.
    SurfaceRejected,
    /// Netgen could not find the edges of the surface.
    EdgesFailed,
    /// No surface mesh came out.
    SurfaceMeshFailed,
    /// The volume meshing reported an error.
    VolumeMeshFailed,
    /// "Success" with no tetrahedra (an inward-facing or open surface).
    NoElements,
    /// A C++ exception inside Netgen.
    Exception,
    /// An element that is not the tetrahedron asked for.
    UnexpectedElement,
    /// Stopped on request (`rf_ng_cancel`).
    Cancelled,
    /// A code this crate does not know.
    Unknown(i32),
}

impl FailureKind {
    /// The kind of a shim error code.
    pub fn from_code(code: i32) -> FailureKind {
        match code {
            1 => FailureKind::BadInput,
            2 => FailureKind::SurfaceRejected,
            3 => FailureKind::EdgesFailed,
            4 => FailureKind::SurfaceMeshFailed,
            5 => FailureKind::VolumeMeshFailed,
            6 => FailureKind::NoElements,
            7 => FailureKind::Exception,
            8 => FailureKind::UnexpectedElement,
            9 => FailureKind::Cancelled,
            other => FailureKind::Unknown(other),
        }
    }
}

/// Everything that can go wrong.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum NetgenError {
    /// The mesher library is not installed, or not usable (wrong interface version, a library it
    /// needs is missing). The program goes on without meshing.
    #[error("mesher not available: {why}")]
    Unavailable {
        /// The files looked for, in order.
        tried: Vec<PathBuf>,
        /// What was wrong.
        why: String,
    },
    /// The surface cannot be meshed.
    #[error("the surface cannot be meshed: {0}")]
    Surface(#[from] SurfaceError),
    /// The options are out of range.
    #[error("bad meshing options: {0}")]
    BadOptions(String),
    /// More nodes than the cap.
    #[error(
        "the mesh would have {}{nodes} nodes, more than the limit of {limit}: use a larger element size",
        if *estimated { "about " } else { "" }
    )]
    TooLarge {
        /// The node count (or the estimate).
        nodes: usize,
        /// The cap.
        limit: usize,
        /// Whether `nodes` is an estimate made before meshing.
        estimated: bool,
    },
    /// The mesher failed.
    #[error("{message}")]
    Failed {
        /// Which step.
        kind: FailureKind,
        /// Netgen's or the shim's message.
        message: String,
    },
    /// The mesher's output could not be turned into a mesh.
    #[error("the mesher's output is not a valid mesh: {0}")]
    Convert(String),
    /// The quality loop gave up (`policy::mesh_with_quality`).
    #[error("{message}")]
    Refused {
        /// What to tell the user (the quality message).
        message: String,
        /// The attempts made.
        attempts: Vec<crate::policy::Attempt>,
    },
    /// Stopped on request (`Control::cancelled`); what was made is freed.
    #[error("cancelled")]
    Cancelled,
}

/// What one meshing gave, besides the mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshInfo {
    /// Nodes of the mesh (corners and midside nodes).
    pub nodes: usize,
    /// Tetrahedra.
    pub tets: usize,
    /// Wall time of the meshing call.
    pub seconds: f64,
    /// Whether the input surface was turned round (all its normals pointed inwards).
    pub flipped: bool,
    /// Tetrahedra the conversion turned (Netgen's are all negatively oriented).
    pub turned_tets: usize,
    /// Triangles of Netgen's own surface mesh.
    pub surface_triangles: usize,
    /// Volume enclosed by the input surface.
    pub surface_volume: f64,
    /// Volume of the mesh with its curved T10 elements (the midside nodes Netgen put on the
    /// surface). Compare this, not the corner volume `TetMesh::volume`, with the solid's volume:
    /// on a curved surface the corners alone cut the chords of Netgen's surface mesh (2 % on a
    /// sphere of radius 10 at maxh 2, against 0.005 % for the curved volume).
    pub mesh_volume: f64,
}

/// The interface version check: the shim must speak `ABI_VERSION`.
pub fn check_abi(found: i32) -> Result<(), String> {
    if found == ABI_VERSION {
        Ok(())
    } else {
        Err(format!(
            "{LIBRARY_FILE} has interface version {found}, this program needs {ABI_VERSION}: rebuild it with tools/netgen.sh"
        ))
    }
}

/// The folders searched for the library, in order, without repeats:
/// 1. `env_dir` (the variable `NORSE_PARACAD_NETGEN_DIR`), when set and not empty;
/// 2. `<exe dir>/../lib` (the AppImage layout: `usr/bin` and `usr/lib`);
/// 3. `<exe dir>/lib`;
/// 4. `third_party/netgen/install/lib` under the exe's folder and up to four folders above it
///    (a development build in `target/<profile>/` or `target/<profile>/deps/`);
/// 5. `third_party/netgen/install/lib` in `workspace` (where this crate was built).
pub fn search_dirs(
    env_dir: Option<&OsStr>,
    exe: Option<&Path>,
    workspace: Option<&Path>,
) -> Vec<PathBuf> {
    let dev = Path::new("third_party/netgen/install/lib");
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(d) = env_dir.filter(|d| !d.is_empty()) {
        out.push(PathBuf::from(d));
    }
    if let Some(dir) = exe.and_then(Path::parent) {
        out.push(dir.join("../lib"));
        out.push(dir.join("lib"));
        for anc in dir.ancestors().take(5) {
            out.push(anc.join(dev));
        }
    }
    if let Some(w) = workspace {
        out.push(w.join(dev));
    }
    let mut seen = Vec::new();
    out.retain(|p| {
        if seen.contains(p) {
            false
        } else {
            seen.push(p.clone());
            true
        }
    });
    out
}

/// A rough count of the nodes of a T10 mesh of `volume` with elements of size `maxh` and no
/// refinements (`refine::estimate_nodes_for` counts those too): tetrahedra
/// of edge `maxh` have volume `maxh^3 / (6 sqrt 2)`, and a T10 mesh has about 1.5 nodes per
/// tetrahedron. Netgen made 1.3 to 1.6 times fewer tetrahedra than this in the spike (the
/// estimate is high on purpose).
pub fn estimate_nodes(volume: f64, maxh: f64) -> usize {
    let tet = maxh * maxh * maxh / (6.0 * std::f64::consts::SQRT_2);
    let n = 1.5 * volume.abs() / tet;
    if n.is_finite() && n < usize::MAX as f64 {
        n as usize
    } else {
        usize::MAX
    }
}

/// The loaded mesher. Cheap to clone; usable from any thread (the shim meshes one at a time).
#[derive(Clone)]
pub struct Mesher {
    shim: ffi::Shim,
    path: PathBuf,
    version: String,
    built_against: String,
}

impl std::fmt::Debug for Mesher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mesher")
            .field("path", &self.path)
            .field("version", &self.version)
            .field("built_against", &self.built_against)
            .finish()
    }
}

impl Mesher {
    /// Find and load the library in the folders of `search_dirs` (the environment variable, the
    /// program's folder, the development build).
    pub fn load() -> Result<Mesher, NetgenError> {
        let env = sf_core::names::env_var_os("NETGEN_DIR");
        let exe = std::env::current_exe().ok();
        // the folder this build was made in is a development help only: a release build does not
        // carry the path (the program's own folder and its ancestors are searched either way)
        #[cfg(debug_assertions)]
        let workspace = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        #[cfg(not(debug_assertions))]
        let workspace: Option<PathBuf> = None;
        Mesher::load_from(&search_dirs(
            env.as_deref(),
            exe.as_deref(),
            workspace.as_deref(),
        ))
    }

    /// Load the library from the first of `dirs` where it exists and opens; `Unavailable` lists
    /// every file tried and why each failed.
    pub fn load_from(dirs: &[PathBuf]) -> Result<Mesher, NetgenError> {
        let mut tried = Vec::new();
        let mut why = Vec::new();
        for dir in dirs {
            let path = dir.join(LIBRARY_FILE);
            tried.push(path.clone());
            if !path.is_file() {
                continue;
            }
            let shim = match ffi::open(&path) {
                Ok(s) => s,
                Err(e) => {
                    why.push(format!("{}: {e}", path.display()));
                    continue;
                }
            };
            if let Err(e) = check_abi(shim.abi()) {
                why.push(format!("{}: {e}", path.display()));
                continue;
            }
            return Ok(Mesher {
                // ngcore says "v6.2.2608", the header "6.2.2608"
                version: shim.version().trim_start_matches('v').to_string(),
                built_against: shim.built_against(),
                shim,
                path,
            });
        }
        let why = if why.is_empty() {
            format!(
                "{LIBRARY_FILE} was not found ({} places searched; build it with tools/netgen.sh or set {ENV_DIR})",
                tried.len()
            )
        } else {
            why.join("; ")
        };
        Err(NetgenError::Unavailable { tried, why })
    }

    /// The file loaded.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The Netgen version of the library loaded (from `libngcore`).
    pub fn netgen_version(&self) -> &str {
        &self.version
    }

    /// The Netgen version the shim was compiled against. When it differs from `netgen_version`,
    /// the Netgen libraries were replaced by another version than the shim was built for.
    pub fn built_against(&self) -> &str {
        &self.built_against
    }

    /// Mesh a closed surface into second-order tetrahedra. The surface is checked first
    /// (`SurfaceMesh::prepared`; one with all normals inwards is turned round), the options are
    /// validated, a request far above the node cap (by `refine::estimate_nodes_for`) is refused
    /// before meshing, the refinement surfaces are sampled into size points at their sizes, and
    /// the result is refused when it has more nodes than the cap.
    pub fn mesh(
        &self,
        surface: &SurfaceMesh,
        options: &MeshOptions,
    ) -> Result<(TetMesh, MeshInfo), NetgenError> {
        self.mesh_with(surface, options, &NoControl)
    }

    /// As `mesh`, watched by `control`: while Netgen works, a second thread (joined before this
    /// returns) tells `control` the step under way every `WATCH_EVERY` and, once
    /// `control.cancelled()` says so, sets Netgen's own stop flag; Netgen's loops look at it and
    /// the meshing answers `NetgenError::Cancelled`, its memory freed.
    pub fn mesh_with(
        &self,
        surface: &SurfaceMesh,
        options: &MeshOptions,
        control: &dyn Control,
    ) -> Result<(TetMesh, MeshInfo), NetgenError> {
        if control.cancelled() {
            return Err(NetgenError::Cancelled);
        }
        options.validate()?;
        let (surface, summary) = surface.prepared()?;
        let estimate = estimate_nodes_for(summary.volume, options);
        if estimate > options.max_nodes.saturating_mul(ESTIMATE_MARGIN) {
            return Err(NetgenError::TooLarge {
                nodes: estimate,
                limit: options.max_nodes,
                estimated: true,
            });
        }
        // the refinement surfaces as points, sampled at their sizes now (the bound first, so a
        // request for far too many is refused before any is made)
        let bound = options
            .surfaces
            .iter()
            .map(RefineSurface::sample_bound)
            .fold(0usize, usize::saturating_add);
        if bound > 4 * MAX_SURFACE_SAMPLES {
            return Err(NetgenError::BadOptions(format!(
                "the refinement surfaces would take more than {MAX_SURFACE_SAMPLES} size samples: use larger sizes on them"
            )));
        }
        let mut refine_points: Vec<RefinePoint> = options.points.clone();
        for f in &options.surfaces {
            refine_points.extend(f.samples().into_iter().map(|at| RefinePoint { at, h: f.h }));
        }
        if refine_points.len() > options.points.len() + MAX_SURFACE_SAMPLES {
            return Err(NetgenError::BadOptions(format!(
                "the refinement surfaces take {} size samples, more than {MAX_SURFACE_SAMPLES}: use larger sizes on them",
                refine_points.len() - options.points.len()
            )));
        }
        let fits = |n: usize| n.checked_mul(7).is_some_and(|m| m <= c_int::MAX as usize);
        if !fits(surface.verts.len())
            || !fits(surface.tris.len())
            || !fits(options.boxes.len())
            || !fits(refine_points.len())
        {
            return Err(NetgenError::BadOptions(
                "the surface or the refinement lists are too long".into(),
            ));
        }
        let verts: Vec<f64> = surface.verts.iter().flatten().copied().collect();
        let tris: Vec<c_int> = surface.tris.iter().flatten().map(|&i| i as c_int).collect();
        let boxes: Vec<f64> = options
            .boxes
            .iter()
            .flat_map(|b| {
                [
                    b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2], b.h,
                ]
            })
            .collect();
        let points: Vec<f64> = refine_points
            .iter()
            .flat_map(|p| [p.at[0], p.at[1], p.at[2], p.h])
            .collect();
        let start = Instant::now();
        let request = ffi::RawRequest {
            verts: &verts,
            tris: &tris,
            maxh: options.maxh,
            grading: options.grading,
            second_order: true,
            boxes: &boxes,
            points: &points,
            tuning: options.tuning,
        };
        let shim = self.shim;
        // the process's meshing lock (see `MESHING`), waited for with an eye on the cancel flag
        let turn = loop {
            match MESHING.try_lock() {
                Ok(g) => break g,
                Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => {
                    if control.cancelled() {
                        return Err(NetgenError::Cancelled);
                    }
                    control.progress(WAITING_STAGE, None);
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        };
        let done = AtomicBool::new(false);
        let raw = std::thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                let mut told = false;
                while !done.load(Ordering::Acquire) {
                    if control.cancelled() {
                        // again each time: a meshing that starts clears the flag
                        shim.cancel();
                    }
                    if let Some((step, percent)) = shim.progress()
                        && step > 0
                    {
                        control.progress(step_name(step), Some(percent / 100.0));
                        told = true;
                    } else if !told {
                        control.progress(step_name(0), None);
                    }
                    std::thread::park_timeout(WATCH_EVERY);
                }
            });
            let out = shim.mesh(&request);
            done.store(true, Ordering::Release);
            watcher.thread().unpark();
            out
        });
        // the watching thread has been joined: Netgen's stop flag is no longer touched
        drop(turn);
        let raw = raw.map_err(|f| match FailureKind::from_code(f.code) {
            FailureKind::Cancelled => NetgenError::Cancelled,
            kind => NetgenError::Failed {
                kind,
                message: if f.message.is_empty() {
                    format!("the mesher failed with code {}", f.code)
                } else {
                    f.message
                },
            },
        })?;
        if control.cancelled() {
            return Err(NetgenError::Cancelled);
        }
        let seconds = start.elapsed().as_secs_f64();
        if raw.per_tet != TetKind::T10.nodes_per_tet() {
            return Err(NetgenError::Convert(format!(
                "{} nodes per tetrahedron, 10 expected",
                raw.per_tet
            )));
        }
        if raw.nodes.len() > options.max_nodes {
            return Err(NetgenError::TooLarge {
                nodes: raw.nodes.len(),
                limit: options.max_nodes,
                estimated: false,
            });
        }
        let surface_triangles = raw.surface_triangles;
        let (mesh, turned_tets) =
            sf_fem::netgen::mesh_from_netgen(raw.nodes, TetKind::T10, &raw.conn)
                .map_err(|e| NetgenError::Convert(e.to_string()))?;
        let info = MeshInfo {
            nodes: mesh.nodes.len(),
            tets: mesh.tet_count(),
            seconds,
            flipped: summary.flipped,
            turned_tets,
            surface_triangles,
            surface_volume: summary.volume,
            mesh_volume: curved_volume(&mesh),
        };
        Ok((mesh, info))
    }
}

/// The volume of a mesh with its elements as they are (curved for T10): per element the integral
/// of 1 (`sf_fem::element::volume_shares`); an element that is inverted somewhere counts with
/// its corner volume.
pub fn curved_volume(mesh: &TetMesh) -> f64 {
    (0..mesh.tet_count())
        .map(|t| {
            sf_fem::element::volume_shares(mesh.kind, &mesh.tet_points(t))
                .map(|v| v.iter().sum::<f64>())
                .unwrap_or_else(|_| mesh.tet_signed_volume(t))
        })
        .sum()
}
