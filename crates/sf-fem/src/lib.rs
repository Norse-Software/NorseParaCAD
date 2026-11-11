//! Linear static finite element analysis on tetrahedra.
//!
//! * `mesh`: tetrahedral meshes with 4-node (T4) and 10-node (T10) elements, the conversion
//!   T4 to T10, and a simple grid mesher (`grid_tets`, `box_tets`, `hexes_to_tets`).
//! * `element`: isotropic linear elastic material, shape functions, element stiffness, stress,
//!   consistent load shares.
//! * `solve`: supports (fixed components on node sets), loads (point forces, uniform traction or
//!   pressure on boundary faces, body force and gravity), the sparse Cholesky solve, stresses
//!   (integration points, nodal averages, von Mises), reactions and strain energy.
//! * `netgen`: reading the tetrahedral mesh text of the Netgen mesher shim (orientation and T10
//!   node order turned into ours).
//! * `control`: asking a long solve to stop (`Control::cancelled`, checked at safe points) and
//!   being told how far it got (`Control::progress`).
//! * `contact`: bodies meshed one by one and joined where they touch, bonded (tied) or
//!   frictionless (normal only, compression only), by penalty springs at the integration points
//!   of the touching faces; a frictionless contact may close a gap that is open at the start
//!   and may have weak stabilising springs along the faces (`ContactOptions`); a friction
//!   contact adds Coulomb friction along the faces (stick or slip per point). Elements may have
//!   their own materials (`Problem::set_element_materials`).
//! * `quality`: element quality (dihedral angles, radius ratio, edge ratio, Jacobian), a mesh
//!   summary and a verdict with a message for the user.
//!
//! Units are whatever the caller uses, consistently (for example mm, N and MPa).
//!
//! Linear tetrahedra are much too stiff in bending (shear locking): use T10 for anything that
//! bends. The results are indicative, not a certification.

pub mod contact;
pub mod control;
pub mod element;
pub mod mesh;
pub mod netgen;
mod ordering;
pub mod quality;
pub mod solve;

pub use contact::{ContactKind, ContactPoint, find_contact};
pub use control::{Control, NoControl};
pub use element::{Material, Stress};
pub use mesh::{Face, Point, TetKind, TetMesh, box_tets, grid_tets, hexes_to_tets};
pub use quality::{QualityLimits, QualityReport, Verdict};
pub use solve::{
    ContactOptions, ContactSolution, FRICTION_TOL, FemError, Grip, MAX_CONTACT_PASSES, MAX_THREADS,
    Ordering, Problem, Solution, SolveTimes, THIN,
};
