//! Watching and stopping a long computation: the solver (and the mesher in `sf-netgen`) asks
//! `cancelled` at safe points, between pieces of work that leave nothing half made, and says how
//! far it got with `progress`. Both are called from the computing thread, and `progress` also
//! from helper threads, so an implementation must be `Sync` and quick.
//!
//! A cancelled solve returns `FemError::Cancelled`; what it had made so far is dropped on the way
//! out (nothing is kept, nothing is written).

use std::sync::atomic::{AtomicBool, Ordering};

/// What a computation is asked and told while it runs.
pub trait Control: Sync {
    /// Whether the person (or an agent) asked to stop. Asked often: keep it cheap.
    fn cancelled(&self) -> bool {
        false
    }

    /// The stage now under way (a few words, such as "Assembling the stiffness") and how far
    /// through it, 0 to 1 (`None` when it cannot tell, as during the factorisation).
    fn progress(&self, stage: &str, fraction: Option<f64>) {
        let _ = (stage, fraction);
    }
}

/// Nothing to watch: never cancelled, progress not reported.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoControl;

impl Control for NoControl {}

/// A cancel flag alone (tests and simple callers): `cancelled` reads it.
impl Control for AtomicBool {
    fn cancelled(&self) -> bool {
        self.load(Ordering::Relaxed)
    }
}

/// The stage names the solver reports, in order.
pub mod stage {
    /// Element stiffness matrices.
    pub const ELEMENTS: &str = "Element stiffness";
    /// The global stiffness matrix.
    pub const ASSEMBLY: &str = "Assembling the stiffness";
    /// The sparse Cholesky factorisation (cannot stop part way).
    pub const FACTORISATION: &str = "Factorising";
    /// Forward and back substitution, internal forces, the residual.
    pub const SOLUTION: &str = "Solving";
    /// Nodal stresses.
    pub const STRESSES: &str = "Stresses";
    /// A frictionless (or friction) contact solved again after springs that pulled were let go,
    /// or friction points that changed between stick and slip (the fraction is the pass over the
    /// most passes allowed).
    pub const CONTACT: &str = "Contact";
}
