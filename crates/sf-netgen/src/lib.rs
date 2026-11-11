//! The Netgen tetrahedral mesher (LGPL-2.1) as an optional, replaceable shared library, loaded at
//! run time, and Norse ParaCAD's meshing policy around it.
//!
//! * Nothing links to Netgen when Norse ParaCAD is built. `Mesher::load` opens `librf_netgen.so` (our
//!   MIT C shim, `cpp/shim.cpp`, built by `tools/netgen.sh` next to `libnglib.so` and
//!   `libngcore.so`); without it the program works and the caller says "mesher not available"
//!   (`NetgenError::Unavailable`, with the folders searched).
//! * `SurfaceMesh` is a closed triangle surface with outward normals. `SurfaceMesh::prepared`
//!   checks it before meshing (closed, manifold, consistently oriented, no zero-area triangles,
//!   a volume) and turns it round when all its normals point inwards.
//! * `Mesher::mesh` gives a second-order (T10) `sf_fem::TetMesh`, converted to Norse ParaCAD's node
//!   order and orientation by `sf_fem::netgen::mesh_from_netgen`, and a `MeshInfo`.
//! * `policy`: the element size rules (`size_rules`) and the quality loop (`mesh_with_quality`:
//!   re-mesh on inverted or very flat elements, with a log of the attempts), testable without
//!   Netgen through the `SurfaceMesher` trait.
//!
//! The shim serialises meshing (Netgen's parameters are global) and keeps Netgen's console output
//! away from the program's stdout while it runs. A meshing can be watched and stopped
//! (`Mesher::mesh_with` with an `sf_fem::Control`): the step under way is reported, and a cancel
//! sets Netgen's own stop flag, which its meshing loops look at.

mod ffi;
mod mesher;
pub mod policy;
pub mod refine;
mod surface;
pub mod wall;

pub use mesher::{
    ABI_VERSION, DEFAULT_GRADING, DEFAULT_MAX_NODES, DEFAULT_TUNING, ENV_DIR, ESTIMATE_MARGIN,
    FailureKind, LIBRARY_FILE, MAX_BOX_SAMPLES, MeshInfo, MeshOptions, Mesher, NetgenError,
    NetgenTuning, RefineBox, RefinePoint, WAITING_STAGE, WATCH_EVERY, check_abi, curved_volume,
    estimate_nodes, search_dirs, step_name,
};
pub use policy::{
    ACROSS_POINTS, Across, Attempt, Bbox, Coarsening, CurvedFace, CurvedSurface,
    MIN_ELEMENTS_ACROSS, MIN_REFINE_FRACTION, Meshed, NETGEN_SIZE_FACTOR, QUALITY_STAGE,
    SurfaceMesher, WALL_DIVISOR, WALL_REQUEST_DIVISOR, WALL_SIZE_STEP, add_wall_rules,
    elements_across, global_size, mesh_with_quality, mesh_with_quality_with, mesh_within_cap,
    mesh_within_cap_with, size_rules, surface_rules, surface_rules_with,
};
pub use refine::{MAX_SURFACE_SAMPLES, RefineSurface, Tri, estimate_nodes_for};
pub use surface::{SurfaceError, SurfaceMesh, SurfaceSummary};
pub use wall::{ThinWall, WALL_SAMPLES, WallSample, WallThickness, wall_thickness};

/// The result of the self-check `selftest`.
#[derive(Clone, Debug, PartialEq)]
pub enum SelfTest {
    /// The mesher loaded and meshed the cube right.
    Passed(String),
    /// The mesher library is not there: not a failure.
    Skipped(String),
    /// The mesher is there but did not work.
    Failed(String),
}

/// What `SelfTest::Skipped` says when the library is missing.
pub const NOT_AVAILABLE: &str = "mesher not available";

/// The program's self-check: load the mesher and mesh a 10 mm cube; its volume must be
/// 1000 mm^3 within 0.5 %. A missing library is `Skipped`, not a failure.
pub fn selftest() -> SelfTest {
    let mesher = match Mesher::load() {
        Ok(m) => m,
        Err(NetgenError::Unavailable { .. }) => return SelfTest::Skipped(NOT_AVAILABLE.into()),
        Err(e) => return SelfTest::Failed(e.to_string()),
    };
    let cube = SurfaceMesh::cuboid([0.0; 3], [10.0; 3]);
    match mesher.mesh(&cube, &MeshOptions::new(5.0)) {
        Ok((mesh, info)) => {
            let v = mesh.volume();
            if (v - 1000.0).abs() <= 5.0 {
                SelfTest::Passed(format!(
                    "Netgen {}: {} T10 elements, {} nodes, volume {v:.3} mm^3 in {:.3} s",
                    mesher.netgen_version(),
                    info.tets,
                    info.nodes,
                    info.seconds
                ))
            } else {
                SelfTest::Failed(format!("the cube's mesh has volume {v}, wanted 1000"))
            }
        }
        Err(e) => SelfTest::Failed(e.to_string()),
    }
}
