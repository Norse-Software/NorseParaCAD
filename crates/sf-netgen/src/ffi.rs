//! The run-time link to `librf_netgen.so` (the C shim in `cpp/shim.cpp`, built by
//! `tools/netgen.sh`). This is the only file of the crate with `unsafe` code: opening the
//! library, looking up its functions, calling them and copying the result out of the memory the
//! shim owns. Everything it hands on is plain owned Rust data.
//!
//! The library is never unloaded: Netgen starts worker threads and has static objects, so an
//! unload while the program runs is not safe. Each `open` keeps its handle for the life of the
//! process (opening the same file again only raises the loader's count).
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_int};
use std::path::Path;

/// The options as the shim reads them (`RfNgOptions` in `cpp/shim.cpp`; same field order).
#[repr(C)]
struct RfNgOptions {
    maxh: f64,
    minh: f64,
    grading: f64,
    second_order: c_int,
    nboxes: c_int,
    boxes: *const f64,
    npoints: c_int,
    points: *const f64,
    // interface version 3
    curvature_safety: f64,
    chart_distance: f64,
    line_length: f64,
    opt_steps_3d: c_int,
    opt_steps_2d: c_int,
}

/// The shim's result object; only ever handled through a pointer.
#[repr(C)]
struct RfNgResult {
    _private: [u8; 0],
}

type AbiFn = unsafe extern "C" fn() -> c_int;
type TextFn = unsafe extern "C" fn() -> *const c_char;
type MeshFn = unsafe extern "C" fn(
    *const f64,
    c_int,
    *const c_int,
    c_int,
    *const RfNgOptions,
    *mut *mut RfNgResult,
) -> c_int;
type NodesFn = unsafe extern "C" fn(*const RfNgResult, *mut *const f64) -> c_int;
type TetsFn = unsafe extern "C" fn(*const RfNgResult, *mut *const c_int, *mut c_int) -> c_int;
type CountFn = unsafe extern "C" fn(*const RfNgResult) -> c_int;
type FreeFn = unsafe extern "C" fn(*mut RfNgResult);
type ProgressFn = unsafe extern "C" fn(*mut f64) -> c_int;
type CancelFn = unsafe extern "C" fn();

/// The functions of a loaded shim.
#[derive(Clone, Copy)]
pub(crate) struct Shim {
    abi: AbiFn,
    version: TextFn,
    built_against: TextFn,
    last_error: TextFn,
    mesh: MeshFn,
    nodes: NodesFn,
    tets: TetsFn,
    surface_triangles: CountFn,
    free: FreeFn,
    /// Interface version 2: the step under way and Netgen's percentage (any thread).
    progress: Option<ProgressFn>,
    /// Interface version 2: ask the meshing under way to stop (any thread).
    cancel: Option<CancelFn>,
}

/// What one meshing call gives: nodes and tetrahedra in the mesher's own order.
pub(crate) struct RawMesh {
    pub nodes: Vec<[f64; 3]>,
    pub conn: Vec<usize>,
    pub per_tet: usize,
    pub surface_triangles: usize,
}

/// The input of one meshing call, flattened for the shim.
pub(crate) struct RawRequest<'a> {
    pub verts: &'a [f64],
    pub tris: &'a [c_int],
    pub maxh: f64,
    pub grading: f64,
    pub second_order: bool,
    /// 7 numbers per box: min x y z, max x y z, h.
    pub boxes: &'a [f64],
    /// 4 numbers per point: x y z h.
    pub points: &'a [f64],
    /// Netgen's own refinement and optimisation (0: Netgen's default).
    pub tuning: crate::mesher::NetgenTuning,
}

/// The shim's error code and message.
pub(crate) struct Failure {
    pub code: i32,
    pub message: String,
}

fn text(f: TextFn) -> String {
    // SAFETY: the shim's text functions return a pointer to a NUL-terminated string it owns
    // (static or thread-local), valid at least until the next call on this thread.
    unsafe {
        let p = f();
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

/// Opens the library at `path` and looks up every function. The error is the loader's message.
pub(crate) fn open(path: &Path) -> Result<Shim, String> {
    // SAFETY: loading runs the library's initialisers (Netgen's static objects). The library is
    // our own shim built against the pinned Netgen; the handle is kept for the whole process.
    let lib = unsafe { libloading::Library::new(path) }.map_err(|e| e.to_string())?;
    let lib: &'static libloading::Library = Box::leak(Box::new(lib));
    macro_rules! optional {
        ($name:literal, $ty:ty) => {{
            // SAFETY: as `sym!`; a shim of interface version 1 does not have it.
            let s: Option<libloading::Symbol<'static, $ty>> =
                unsafe { lib.get(concat!($name, "\0").as_bytes()) }.ok();
            s.map(|s| *s)
        }};
    }
    macro_rules! sym {
        ($name:literal, $ty:ty) => {{
            // SAFETY: the symbol has the C signature `$ty` (see cpp/shim.cpp); the library is
            // never unloaded, so the function pointer stays valid.
            let s: libloading::Symbol<'static, $ty> =
                unsafe { lib.get(concat!($name, "\0").as_bytes()) }.map_err(|e| e.to_string())?;
            *s
        }};
    }
    Ok(Shim {
        abi: sym!("rf_ng_abi", AbiFn),
        version: sym!("rf_ng_version", TextFn),
        built_against: sym!("rf_ng_built_against", TextFn),
        last_error: sym!("rf_ng_last_error", TextFn),
        mesh: sym!("rf_ng_mesh", MeshFn),
        nodes: sym!("rf_ng_result_nodes", NodesFn),
        tets: sym!("rf_ng_result_tets", TetsFn),
        surface_triangles: sym!("rf_ng_result_surface_triangles", CountFn),
        free: sym!("rf_ng_result_free", FreeFn),
        progress: optional!("rf_ng_progress", ProgressFn),
        cancel: optional!("rf_ng_cancel", CancelFn),
    })
}

impl Shim {
    /// The interface version the shim was built with.
    pub(crate) fn abi(&self) -> i32 {
        // SAFETY: no arguments, returns a number.
        unsafe { (self.abi)() }
    }

    /// The Netgen version of the library loaded now.
    pub(crate) fn version(&self) -> String {
        text(self.version)
    }

    /// The Netgen version the shim was compiled against.
    pub(crate) fn built_against(&self) -> String {
        text(self.built_against)
    }

    /// The step of the meshing under way (`RF_NG_STEP_*` of `cpp/shim.cpp`: 0 none, 1 surface
    /// in, 2 edges, 3 surface mesh, 4 volume mesh, 5 second order, 6 result) and Netgen's own
    /// percentage within its current task. `None` for a shim without it.
    pub(crate) fn progress(&self) -> Option<(i32, f64)> {
        let f = self.progress?;
        let mut percent = 0.0f64;
        // SAFETY: the shim writes one number to the pointer and reads two globals (an atomic and
        // Netgen's volatile percentage); it takes no lock and may be called from any thread.
        let step = unsafe { f(&mut percent) };
        Some((step, percent))
    }

    /// Ask the meshing under way to stop (Netgen's own stop flag). Gives whether the shim can.
    pub(crate) fn cancel(&self) -> bool {
        match self.cancel {
            Some(f) => {
                // SAFETY: no arguments; sets one flag; any thread, any time.
                unsafe { f() };
                true
            }
            None => false,
        }
    }

    /// One meshing call. The caller has checked the counts fit in a C `int`, every triangle
    /// names an existing point, and the box and point lists hold whole records.
    pub(crate) fn mesh(&self, r: &RawRequest<'_>) -> Result<RawMesh, Failure> {
        let opts = RfNgOptions {
            maxh: r.maxh,
            minh: 0.0,
            grading: r.grading,
            second_order: c_int::from(r.second_order),
            nboxes: (r.boxes.len() / 7) as c_int,
            boxes: r.boxes.as_ptr(),
            npoints: (r.points.len() / 4) as c_int,
            points: r.points.as_ptr(),
            curvature_safety: r.tuning.curvature_safety,
            chart_distance: r.tuning.chart_distance,
            line_length: r.tuning.line_length,
            opt_steps_3d: r.tuning.opt_steps_3d.min(100) as c_int,
            opt_steps_2d: r.tuning.opt_steps_2d.min(100) as c_int,
        };
        let mut out: *mut RfNgResult = std::ptr::null_mut();
        // SAFETY: the slices outlive the call and hold `nv * 3` and `nt * 3` numbers; the shim
        // only reads them, checks every index, and writes one pointer to `out`.
        let code = unsafe {
            (self.mesh)(
                r.verts.as_ptr(),
                (r.verts.len() / 3) as c_int,
                r.tris.as_ptr(),
                (r.tris.len() / 3) as c_int,
                &opts,
                &mut out,
            )
        };
        if code != 0 || out.is_null() {
            return Err(Failure {
                code: if code == 0 { -1 } else { code },
                message: text(self.last_error),
            });
        }
        // SAFETY: `out` is a live result; the arrays it points to hold the counts returned and
        // stay valid until `free`, which is called once, after copying.
        unsafe {
            let mut xyz: *const f64 = std::ptr::null();
            let np = (self.nodes)(out, &mut xyz).max(0) as usize;
            let mut idx: *const c_int = std::ptr::null();
            let mut per: c_int = 0;
            let ne = (self.tets)(out, &mut idx, &mut per).max(0) as usize;
            let per = per.max(0) as usize;
            let nodes = if np == 0 || xyz.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(xyz.cast::<[f64; 3]>(), np).to_vec()
            };
            let conn = if ne == 0 || idx.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(idx, ne * per)
                    .iter()
                    .map(|&i| usize::try_from(i).unwrap_or(usize::MAX))
                    .collect()
            };
            let surface_triangles = (self.surface_triangles)(out).max(0) as usize;
            (self.free)(out);
            Ok(RawMesh {
                nodes,
                conn,
                per_tet: per,
                surface_triangles,
            })
        }
    }
}
