//! Linear static analysis: supports, loads, assembly, the sparse solve, stresses and reactions.
//!
//! Supports are fixed (or prescribed) displacement components on chosen nodes; they are
//! eliminated from the system: the fixed unknowns are moved to the right-hand side
//! (`f_free -= K_free,fixed u_fixed`) and only the free ones are solved for. The stiffness of
//! the free unknowns is assembled straight into compressed sparse columns (lower triangle) and
//! factored with a sparse Cholesky (LLT) decomposition with a fill-reducing ordering.
//!
//! Before factoring, each connected piece of the mesh is checked for rigid-body motion: the six
//! rigid motions (three translations, three rotations about the piece's centre) are evaluated at
//! the fixed components; a motion (or a combination) that moves none of them is free, and the
//! solve stops with `FemError::RigidBodyModes` naming it.
//!
//! Penalty springs (`add_spring`, and `add_contact` for bodies meshed one by one, see `contact`)
//! add `k (c . u)^2 / 2` to the energy for a sparse vector `c` of displacement components: their
//! stiffness `k c c^T` goes into the matrix beside the elements', and the pieces they join are
//! checked for rigid-body motion together. A frictionless contact's springs push only: after a
//! solve, a spring that pulls is let go (and one that was let go but now lets the faces go into
//! each other is taken back) and the system is solved again, until nothing changes or
//! `MAX_CONTACT_PASSES` is reached.
//!
//! A spring may carry an offset `g` (the energy is then `k (c . u + g)^2 / 2`): a frictionless
//! contact that closes a gap (`ContactOptions::close_gaps`) uses the gap at the start, so it
//! pushes only once `c . u + g` comes to zero (small displacements: the places and directions found
//! at the start are kept). Weak stabilising springs (`ContactOptions::stabilise`) tie the
//! directions along the faces of a frictionless contact with a small stiffness, so a body held only
//! through such a contact is not free to slide or turn; the force they carry is reported apart
//! (`ContactSolution::stabilising`).
//!
//! A friction contact (`ContactKind::Friction`, coefficient `ContactOptions::friction`) has the
//! push-only spring across the faces and, while it presses, Coulomb friction along them. The
//! points of one slave face stick or slip together (the force of a single integration point
//! swings a lot around the face's mean, as the penalty ties more points than the face has nodes;
//! the face's sum is smooth). Each pass every pressing face is in one of two states, found from
//! the solution of the pass before: it **sticks** (two tangential penalty springs of the normal
//! stiffness at each point, so the force along the faces is `k g` for a relative tangential
//! displacement `g`) or it **slips** (no stiffness along the direction `t` of the face's trial
//! force `sum k g`, the face's `mu N` along `t` as a load shared by area, and the stiffness
//! `mu N / |g|` across `t`, the tangent of the slip force). A sticking face slips when its trial
//! force passes `mu N`; a slipping one sticks again when the trial force comes below `mu N` or
//! turns against the way it slipped. `N` is the face's pressing force in the pass before (a
//! fixed point, not Newton's method). The passes go on until the pressing points, the states and
//! the slip forces no longer change (`FRICTION_TOL`), at most `MAX_CONTACT_PASSES` (else
//! `settled` is false). The relative displacement is counted from the unloaded start in one step
//! (small displacements, no load history): for loads that grow together from zero this is the
//! slip a load-stepped analysis would give; a load that is taken off again, or loads in
//! sequence, are not followed. A body held only by friction against a load along the faces above
//! `mu N` has no static equilibrium: it slides further each pass, and the solve stops with
//! `RigidBodyModes` once a face has slid more than `SLIDES_AWAY` of the model's size. Drive such
//! a slip by a displacement instead.
//!
//! Each element may have its own material (`set_element_materials`, for bodies of different
//! materials checked together); the stresses and the strain energy use the element's own.

use std::time::Instant;

use faer::dyn_stack::{MemBuffer, MemStack};
use faer::sparse::linalg::cholesky::{SymmetricOrdering, factorize_symbolic_cholesky};
use faer::sparse::{SparseColMat, SymbolicSparseColMat};
use faer::{Conj, Par, Side};

use crate::contact::{ContactKind, ContactPoint};
use crate::control::{Control, NoControl, stage};

use crate::element::{
    self, InvertedElement, Material, Stress, face_weights, node_coordinates, stiffness, stress_at,
};
use crate::mesh::{Face, Point, TetMesh, dot, sub};

/// Why an analysis could not be done.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum FemError {
    /// A tetrahedron is flat or inside out.
    #[error("tetrahedron {element}: {source}")]
    Inverted {
        /// The tetrahedron.
        element: usize,
        /// The determinant found.
        source: InvertedElement,
    },
    /// A node or component number out of range.
    #[error("bad input: {0}")]
    BadInput(String),
    /// The body can move without straining: not enough supports.
    #[error(
        "the body is not held: piece {piece} ({nodes} nodes) has {} free rigid-body mode(s): {}; \
         fix more displacement components",
        modes.len(),
        modes.join(", ")
    )]
    RigidBodyModes {
        /// The connected piece of the mesh (0 is the one with the lowest node number).
        piece: usize,
        /// Nodes in that piece.
        nodes: usize,
        /// The free motions, in words ("translation along X", "rotation about Z", ...).
        modes: Vec<String>,
    },
    /// The factorisation met a pivot that is not positive: the stiffness is singular.
    #[error(
        "the stiffness matrix is singular at unknown {unknown} (node {node}, component {component})"
    )]
    Singular {
        /// The free unknown.
        unknown: usize,
        /// Its node.
        node: usize,
        /// Its component (0 = x, 1 = y, 2 = z).
        component: usize,
    },
    /// The solution does not satisfy the equations to working accuracy.
    #[error(
        "the solution is not accurate (relative residual {0:e}); the model is badly conditioned"
    )]
    Inaccurate(f64),
    /// The linear algebra library failed for another reason.
    #[error("the sparse solver failed: {0}")]
    Solver(String),
    /// Stopped on request (`Control::cancelled`) at a safe point; nothing was kept.
    #[error("cancelled")]
    Cancelled,
}

/// A static analysis to be solved: a mesh, a material, supports and loads.
#[derive(Clone, Debug)]
pub struct Problem<'m> {
    mesh: &'m TetMesh,
    material: Material,
    /// Prescribed value of each displacement component (3 per node), or `None` when free.
    prescribed: Vec<Option<f64>>,
    /// External nodal forces (3 per node).
    load: Vec<f64>,
    /// The most threads the element loops may use (`None`: `MAX_THREADS`, fewer on a small
    /// machine). The results do not depend on it.
    threads: Option<usize>,
    /// The fill-reducing ordering.
    ordering: Ordering,
    /// Penalty springs (user springs and contact springs).
    springs: Vec<Spring>,
    /// Contact points added so far (`add_contact`).
    contact_points: usize,
    /// A material per element, when they are not all `material`.
    element_materials: Option<Vec<Material>>,
    /// The points of friction contacts (their tangential springs are made pass by pass).
    friction: Vec<FrictionPoint>,
    /// Their slave faces.
    friction_faces: Vec<FrictionFace>,
}

/// How the springs of a contact are made (`Problem::add_contact_with`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContactOptions {
    /// Frictionless only: each point's spring starts from its gap (`ContactPoint::gap`, an
    /// overlap counts as touching), so faces that start apart push only once the gap has closed.
    /// Without it every point found is taken as touching.
    pub close_gaps: bool,
    /// Frictionless only: the stiffness per unit area of weak springs along the two directions
    /// in the faces' plane at every point (0: none). They hold a body that is held only through
    /// the contact against sliding and turning; the force they carry should be small against
    /// the force across the joint, else the result leans on them. Also for a friction contact.
    pub stabilise: f64,
    /// Friction only: the Coulomb coefficient `mu` (0 or above; 0 makes the contact
    /// frictionless). Ignored for the other kinds.
    pub friction: f64,
}

/// What a point of a friction contact does in the solution (`ContactSolution::grip`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// The faces do not press there: no force.
    Open,
    /// The faces press and hold each other along the faces (the force along them is below
    /// `mu N`).
    Stick,
    /// The faces press and slide: the force along them is `mu N`.
    Slip,
}

/// A point of a friction contact, with what its tangential springs need.
#[derive(Clone, Debug)]
struct FrictionPoint {
    /// The contact point.
    point: usize,
    /// Its spring across the faces, in `Problem::springs`.
    normal: usize,
    /// The two directions along the faces.
    tangents: [Point; 2],
    /// The slave and master nodes with their shape function values (as `ContactPoint`).
    slave: Vec<(usize, f64)>,
    master: Vec<(usize, f64)>,
    /// The tangential stiffness (the normal spring's).
    k: f64,
    /// The share of the slave face's area it stands for.
    area: f64,
}

impl FrictionPoint {
    /// The relative displacement along `dir` (slave minus master), with its slave term count.
    fn along(&self, dir: Point) -> (Vec<(usize, f64)>, usize) {
        side_terms(&self.slave, &self.master, dir)
    }

    /// The relative displacement along the faces in `u`, as a vector.
    fn slide(&self, u: &[f64]) -> Point {
        let mut g = [0.0; 3];
        for t in self.tangents {
            let (terms, _) = self.along(t);
            let x: f64 = terms.iter().map(|(d, c)| c * u[*d]).sum();
            for k in 0..3 {
                g[k] += x * t[k];
            }
        }
        g
    }

    /// `dir` laid into the plane of the faces here, as a unit vector (None when it is square to
    /// them).
    fn in_plane(&self, dir: Point) -> Option<Point> {
        let [t1, t2] = self.tangents;
        let (a, b) = (dot(dir, t1), dot(dir, t2));
        let l = a.hypot(b);
        (l > 1e-12).then(|| [0, 1, 2].map(|d| (a * t1[d] + b * t2[d]) / l))
    }
}

/// The points of a friction contact on one slave face: they stick or slip together, so that the
/// condition is on the face's forces (the force of a single integration point swings a lot
/// around the face's mean: the penalty ties more points than the face has nodes).
#[derive(Clone, Debug)]
struct FrictionFace {
    /// Its points, in `Problem::friction`.
    points: std::ops::Range<usize>,
    mu: f64,
}

/// The state of a friction face during the passes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum GripNow {
    Open,
    Stick,
    /// Slipping along `dir` (a unit vector), with the force `force` (`mu N` of the face, shared
    /// by its pressing points by area); `reach` is the mean slide of the face (`|sum k g| / sum
    /// k`), for the stiffness across `dir`.
    Slip {
        dir: Point,
        force: f64,
        reach: f64,
    },
}

impl GripNow {
    fn public(self) -> Grip {
        match self {
            GripNow::Open => Grip::Open,
            GripNow::Stick => Grip::Stick,
            GripNow::Slip { .. } => Grip::Slip,
        }
    }

    /// The slip force as a vector (zero unless slipping).
    fn slip_force(self) -> Point {
        match self {
            GripNow::Slip { dir, force, .. } => dir.map(|x| x * force),
            _ => [0.0; 3],
        }
    }
}

/// The terms of `(sum slave N_i u_i - sum master N_j u_j) . n`, the slave side first, and how
/// many of them are the slave side's (zero coefficients left out).
fn side_terms(
    slave: &[(usize, f64)],
    master: &[(usize, f64)],
    n: Point,
) -> (Vec<(usize, f64)>, usize) {
    let mut terms: Vec<(usize, f64)> = slave
        .iter()
        .flat_map(|(node, v)| (0..3).map(move |d| (3 * node + d, v * n[d])))
        .filter(|(_, c)| *c != 0.0)
        .collect();
    let s = terms.len();
    terms.extend(
        master
            .iter()
            .flat_map(|(node, v)| (0..3).map(move |d| (3 * node + d, -v * n[d])))
            .filter(|(_, c)| *c != 0.0),
    );
    (terms, s)
}

/// A friction contact has settled when no face's slip force (as a vector) changed between two
/// passes by more than this fraction of the largest face's `mu N` (and no face changed between
/// open, stick and slip). The slip force a pass applies is that of the pass before, so
/// the force reported is within this fraction of `mu N` of the solution.
pub const FRICTION_TOL: f64 = 1e-4;

/// A friction face that slides further than this fraction of the model's size (and ten times
/// the largest prescribed displacement) means the friction cannot hold the load
/// (`RigidBodyModes`): the passes would only push it further, and it is far beyond small
/// displacements.
const SLIDES_AWAY: f64 = 0.1;

/// A sticking face slips when `|sum k g|` is above `mu N (1 + GRIP_EPS)`, a slipping one sticks
/// again when it is below `mu N (1 - GRIP_EPS)` (a little room, so a face right at the limit
/// does not swing between the two from rounding) or when its trial force turns against the way
/// it slipped. That last rule stands for unloading in a load-stepped analysis; without it a block
/// pulled sideways at 0.9 `mu N` overshot from pass to pass until every face slipped (one way,
/// then the other) and it slid away.
const GRIP_EPS: f64 = 1e-6;

/// What a spring stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// A spring given with `add_spring`.
    User,
    /// A contact spring: its force goes to `ContactSolution::forces`.
    Joint,
    /// A weak stabilising spring of a contact: its force goes to `ContactSolution::stabilising`.
    Stabilising,
    /// A tangential spring of a friction contact: its force goes to `ContactSolution::forces`
    /// and `ContactSolution::friction`.
    Friction,
}

/// A penalty spring: energy `k (c . u)^2 / 2` with `c` given by its terms.
#[derive(Clone, Debug)]
struct Spring {
    /// (displacement component `3 * node + axis`, coefficient)
    terms: Vec<(usize, f64)>,
    /// Stiffness.
    k: f64,
    /// It only pushes (frictionless contact): let go while `c . u` is above zero.
    push_only: bool,
    /// The contact point it belongs to, and how many of its first terms are the slave side.
    point: Option<(usize, usize)>,
    /// `g` in `k (c . u + g)^2 / 2` (the gap at the start of a gap-closing contact).
    offset: f64,
    role: Role,
    /// A gap-closing contact spring: it changes state on the sign of `c . u + g` (no margin
    /// beyond rounding), after rough passes (`ROUGH_TAKE`).
    closes_gap: bool,
}

impl Spring {
    /// `c . u + g`.
    fn stretch(&self, u: &[f64]) -> f64 {
        self.offset + self.terms.iter().map(|(d, c)| c * u[*d]).sum::<f64>()
    }
}

/// The most passes a frictionless contact is solved for (each a new factorisation) before the
/// last one is taken as it is (`ContactSolution::settled` false).
pub const MAX_CONTACT_PASSES: usize = 30;

/// A push-only spring changes state when `c . u` passes this fraction of the largest
/// displacement: a carrying spring is let go when the faces would come apart by more, one let go
/// is taken back when they would go into each other by more. Where the faces touch without
/// pressing (no force, no gap, as two layers bent together) the sign of `c . u` is rounding and
/// discretisation noise, and without this margin the passes swing back and forth. With the
/// penalty `1000 E / h` a carrying spring may so pull with a contact stress up to about
/// `1e-7 * 1000 L / h` (0.4 % for a part 40 elements long) of the part's stress.
const CONTACT_EPS: f64 = 1e-7;

/// A gap-closing spring whose gap is larger than this fraction of the model's size starts open.
const OPEN_AT_START: f64 = 1e-9;

/// The margin of a gap-closing spring, as a fraction of the largest displacement: within it the
/// spring keeps its state (rounding). A margin as large as `CONTACT_EPS` would let a spring pull
/// hard: the penalty is so stiff that a spring pulling with a contact stress of several MPa is
/// stretched only that little. The rough passes (`ROUGH_TAKE`) keep the passes from swinging
/// instead.
const GAP_EPS: f64 = 1e-10;

/// The first passes of a gap-closing contact are rough: an open spring is taken only when it
/// goes into the other body deeper than this fraction of the deepest open place (a carrying one
/// is let go when it pulls, as always). Taking every place that goes in at once can press flat
/// faces together over a large region that should mostly stay open (two beams that meet at their
/// tips): letting go of it again goes a row of places per pass from the edge, many passes. When
/// the rough passes settle, the exact rule (take every place that goes in) finishes, from a set
/// of places that is nearly right. 0.8 settled both the beams meeting at their tips and the
/// cylinder on a block of the tests in the fewest passes (0.5 swung on the beams, 0.9 on the
/// cylinder).
const ROUGH_TAKE: f64 = 0.8;

/// What the contact did in a solve.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContactSolution {
    /// Per contact point (in the order added), the force the master side puts on the slave side.
    pub forces: Vec<Point>,
    /// Per contact point, whether its springs carry (always for bonded points).
    pub active: Vec<bool>,
    /// Solves made (1 without frictionless contact).
    pub passes: usize,
    /// False when `MAX_CONTACT_PASSES` was reached with springs still changing.
    pub settled: bool,
    /// Energy in the springs, `1/2 sum k (c . u + g)^2`.
    pub energy: f64,
    /// Per contact point, the force the weak stabilising springs of the master side put on the
    /// slave side (empty without stabilising springs).
    pub stabilising: Vec<Point>,
    /// Per contact point, the gap its spring started from (zero without `close_gaps`).
    pub start_gap: Vec<f64>,
    /// Per contact point, what it does along the faces when it belongs to a friction contact
    /// (`None` for the other points; empty without a friction contact).
    pub grip: Vec<Option<Grip>>,
    /// Per contact point, the part of `forces` along the faces that friction carries (the
    /// master side on the slave side; empty without a friction contact).
    pub friction: Vec<Point>,
}

/// The most threads the solver's element loops use (the machine is shared with other work).
pub const MAX_THREADS: usize = 4;

/// Below this many elements the loops run on the calling thread only (starting threads would
/// cost more than it saves).
const PARALLEL_FROM: usize = 2000;

/// The fill-reducing ordering of the unknowns before the Cholesky factorisation. The results
/// agree to rounding whichever is used (they are the same equations in another order).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ordering {
    /// Minimum degree for small problems and for thin or slender parts (the smallest side of
    /// the nodes' box below `THIN` of the largest); otherwise both below, and the one that gives
    /// the smaller factor (less memory, and less work for the meshes measured).
    #[default]
    Auto,
    /// faer's approximate minimum degree on the unknowns (good for thin parts such as plates).
    MinimumDegree,
    /// Geometric nested dissection of the nodes (`ordering.rs`; good for solid blocks).
    NestedDissection,
}

/// Below this many unknowns `Ordering::Auto` takes minimum degree without trying the other.
const ORDERING_CHOICE_FROM: usize = 3000;

/// A mesh whose smallest box side is below this fraction of its largest is thin or slender:
/// `Ordering::Auto` takes minimum degree for it without trying the other (on the benchmark plate
/// 200 x 100 x 5 nested dissection gave a larger factor).
pub const THIN: f64 = 0.1;

/// Whether the nodes of `mesh` span a thin or slender box (`THIN`).
fn is_thin(mesh: &TetMesh) -> bool {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &mesh.nodes {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let sides = [0, 1, 2].map(|d| hi[d] - lo[d]);
    let big = sides.iter().copied().fold(0.0, f64::max);
    let small = sides.iter().copied().fold(f64::INFINITY, f64::min);
    // (an empty or broken box counts as thin: minimum degree is the safe choice)
    small
        .partial_cmp(&(THIN * big))
        .is_none_or(std::cmp::Ordering::is_lt)
}

/// How long each step of a solve took, seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SolveTimes {
    /// Element stiffness matrices.
    pub elements: f64,
    /// The free stiffness as a sparse matrix, and the right-hand side.
    pub assembly: f64,
    /// The sparse Cholesky factorisation (with its fill-reducing ordering).
    pub factorisation: f64,
    /// Of that, the ordering and the symbolic factorisation.
    pub symbolic: f64,
    /// The ordering used.
    pub ordering: Ordering,
    /// Stored entries of the Cholesky factor.
    pub factor_entries: usize,
    /// Forward and back substitution.
    pub substitution: f64,
    /// Internal forces, the residual and the reactions.
    pub check: f64,
    /// Threads the element loops used.
    pub threads: usize,
    /// Unknowns solved for.
    pub unknowns: usize,
    /// Stored entries of the free stiffness (lower triangle).
    pub stiffness_entries: usize,
}

/// The result of a solved analysis.
#[derive(Clone, Debug)]
pub struct Solution<'m> {
    mesh: &'m TetMesh,
    material: Material,
    /// Displacement of each node.
    pub displacement: Vec<Point>,
    /// The external nodal forces that were applied.
    pub load: Vec<Point>,
    /// The force each support exerts on the body at each node (zero where nothing is fixed):
    /// `K u - f` at fixed components. Reactions plus loads sum to zero.
    pub reaction: Vec<Point>,
    /// `|K u - f|` over the free unknowns divided by `|K u|`.
    pub residual: f64,
    /// How long the steps took.
    pub times: SolveTimes,
    /// Threads the element loops of the stresses may use.
    threads: usize,
    /// What the springs did, when the problem has any.
    pub contact: Option<ContactSolution>,
    /// A material per element, when they are not all one.
    element_materials: Option<Vec<Material>>,
}

impl<'m> Problem<'m> {
    /// An analysis of `mesh` with one material and no supports or loads yet.
    pub fn new(mesh: &'m TetMesh, material: Material) -> Problem<'m> {
        let n = 3 * mesh.nodes.len();
        Problem {
            mesh,
            material,
            prescribed: vec![None; n],
            load: vec![0.0; n],
            threads: None,
            ordering: Ordering::Auto,
            springs: Vec::new(),
            contact_points: 0,
            element_materials: None,
            friction: Vec::new(),
            friction_faces: Vec::new(),
        }
    }

    /// Give every element its own material (`materials[t]` for tetrahedron `t`), for bodies of
    /// different materials analysed together. The material of `new` is then not used for the
    /// elements.
    pub fn set_element_materials(&mut self, materials: Vec<Material>) -> Result<(), FemError> {
        if materials.len() != self.mesh.tet_count() {
            return Err(FemError::BadInput(format!(
                "{} element materials for {} elements",
                materials.len(),
                self.mesh.tet_count()
            )));
        }
        self.element_materials = Some(materials);
        Ok(())
    }

    /// The material of element `t`.
    pub fn material_of(&self, t: usize) -> Material {
        material_of(self.element_materials.as_deref(), self.material, t)
    }

    #[allow(clippy::too_many_arguments)]
    fn spring(
        &mut self,
        terms: Vec<(usize, f64)>,
        k: f64,
        push_only: bool,
        point: Option<(usize, usize)>,
        offset: f64,
        role: Role,
    ) -> Result<(), FemError> {
        if !(k.is_finite() && k > 0.0) {
            return Err(FemError::BadInput(format!(
                "spring stiffness {k} (it must be above 0)"
            )));
        }
        for (d, c) in &terms {
            self.check_node(d / 3)?;
            if !c.is_finite() {
                return Err(FemError::BadInput(format!("spring coefficient {c}")));
            }
        }
        if !offset.is_finite() {
            return Err(FemError::BadInput(format!("spring offset {offset}")));
        }
        let terms: Vec<(usize, f64)> = terms.into_iter().filter(|(_, c)| *c != 0.0).collect();
        if !terms.is_empty() {
            self.springs.push(Spring {
                terms,
                k,
                push_only,
                point,
                offset,
                role,
                closes_gap: false,
            });
        }
        Ok(())
    }

    /// A penalty spring `k (c . u)^2 / 2`: `terms` are (node, component 0..3, coefficient).
    /// For example `[(a, 0, 1.0), (b, 0, -1.0)]` ties the x displacement of node `a` to that of
    /// node `b` with stiffness `k`.
    pub fn add_spring(&mut self, terms: &[(usize, usize, f64)], k: f64) -> Result<(), FemError> {
        if let Some((_, c, _)) = terms.iter().find(|(_, c, _)| *c > 2) {
            return Err(FemError::BadInput(format!("component {c}")));
        }
        let t = terms.iter().map(|(n, c, v)| (3 * n + c, *v)).collect();
        self.spring(t, k, false, None, 0.0, Role::User)
    }

    /// Join bodies at the contact points (`contact::find_contact`) with penalty springs of
    /// stiffness `penalty` times each point's area: bonded ties every component, frictionless
    /// only the one along the master face's normal, and only while the faces press together.
    /// Friction needs its coefficient: use `add_contact_with` (here it is 0, frictionless).
    pub fn add_contact(
        &mut self,
        points: &[ContactPoint],
        kind: ContactKind,
        penalty: f64,
    ) -> Result<(), FemError> {
        self.add_contact_with(points, kind, penalty, ContactOptions::default())
    }

    /// As `add_contact`, with `options`: a frictionless (or friction) contact that closes gaps,
    /// weak stabilising springs along the faces (both ignored for a bonded contact) and the
    /// friction coefficient of a friction contact (its tangential springs have the stiffness of
    /// the spring across the faces).
    pub fn add_contact_with(
        &mut self,
        points: &[ContactPoint],
        kind: ContactKind,
        penalty: f64,
        options: ContactOptions,
    ) -> Result<(), FemError> {
        if !(options.stabilise.is_finite() && options.stabilise >= 0.0) {
            return Err(FemError::BadInput(format!(
                "stabilising stiffness {} (it must be 0 or above)",
                options.stabilise
            )));
        }
        if kind == ContactKind::Friction
            && !(options.friction.is_finite() && options.friction >= 0.0)
        {
            return Err(FemError::BadInput(format!(
                "friction coefficient {} (it must be 0 or above)",
                options.friction
            )));
        }
        // no friction is the frictionless contact, exactly
        let kind = if kind == ContactKind::Friction && options.friction == 0.0 {
            ContactKind::Frictionless
        } else {
            kind
        };
        for p in points {
            let index = self.contact_points;
            self.contact_points += 1;
            let k = penalty * p.area;
            if !(k.is_finite() && k > 0.0) {
                return Err(FemError::BadInput(format!(
                    "contact point {index}: penalty {penalty} times area {}",
                    p.area
                )));
            }
            let side = |n: Point| side_terms(&p.slave, &p.master, n);
            match kind {
                ContactKind::Bonded => {
                    for d in 0..3 {
                        let mut e = [0.0; 3];
                        e[d] = 1.0;
                        let (terms, s) = side(e);
                        self.spring(terms, k, false, Some((index, s)), 0.0, Role::Joint)?;
                    }
                }
                ContactKind::Frictionless | ContactKind::Friction => {
                    let (terms, s) = side(p.normal);
                    let before = self.springs.len();
                    let gap = if options.close_gaps {
                        p.gap.max(0.0)
                    } else {
                        0.0
                    };
                    self.spring(terms, k, true, Some((index, s)), gap, Role::Joint)?;
                    if options.close_gaps
                        && let Some(last) = self.springs.last_mut()
                    {
                        last.closes_gap = true;
                    }
                    if kind == ContactKind::Friction && self.springs.len() > before {
                        // the points of one slave face come one after another
                        let at = self.friction.len();
                        let same_face = self
                            .friction
                            .last()
                            .zip(self.friction_faces.last())
                            .is_some_and(|(last, face)| {
                                face.points.end == at
                                    && last
                                        .slave
                                        .iter()
                                        .map(|x| x.0)
                                        .eq(p.slave.iter().map(|x| x.0))
                            });
                        self.friction.push(FrictionPoint {
                            point: index,
                            normal: before,
                            tangents: tangents(p.normal),
                            slave: p.slave.clone(),
                            master: p.master.clone(),
                            k,
                            area: p.area,
                        });
                        match self.friction_faces.last_mut() {
                            Some(face) if same_face => face.points.end = at + 1,
                            _ => self.friction_faces.push(FrictionFace {
                                points: at..at + 1,
                                mu: options.friction,
                            }),
                        }
                    }
                    if options.stabilise > 0.0 {
                        let ks = options.stabilise * p.area;
                        for t in tangents(p.normal) {
                            let (terms, s) = side(t);
                            self.spring(
                                terms,
                                ks,
                                false,
                                Some((index, s)),
                                0.0,
                                Role::Stabilising,
                            )?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Use this fill-reducing ordering (the default `Auto` takes the one with the smaller
    /// factor). The results agree to rounding.
    pub fn set_ordering(&mut self, ordering: Ordering) {
        self.ordering = ordering;
    }

    /// Use at most `n` threads (at least one) for the element loops. The results are the same
    /// for any number: each element is worked out on its own and the sums are made in element
    /// order.
    pub fn set_threads(&mut self, n: usize) {
        self.threads = Some(n.max(1));
    }

    fn thread_count(&self) -> usize {
        thread_count(self.threads, self.mesh.tet_count())
    }

    fn check_node(&self, node: usize) -> Result<(), FemError> {
        if node < self.mesh.nodes.len() {
            Ok(())
        } else {
            Err(FemError::BadInput(format!(
                "node {node} does not exist ({} nodes)",
                self.mesh.nodes.len()
            )))
        }
    }

    /// Hold the chosen components (`[x, y, z]`) of the given nodes at zero displacement.
    pub fn fix(&mut self, nodes: &[usize], components: [bool; 3]) -> Result<(), FemError> {
        for &n in nodes {
            self.check_node(n)?;
            for (c, &on) in components.iter().enumerate() {
                if on {
                    self.prescribed[3 * n + c] = Some(0.0);
                }
            }
        }
        Ok(())
    }

    /// Prescribe the displacement of one component of one node.
    pub fn prescribe(&mut self, node: usize, component: usize, value: f64) -> Result<(), FemError> {
        self.check_node(node)?;
        if component > 2 {
            return Err(FemError::BadInput(format!("component {component}")));
        }
        self.prescribed[3 * node + component] = Some(value);
        Ok(())
    }

    /// A force at a node.
    pub fn add_point_force(&mut self, node: usize, force: Point) -> Result<(), FemError> {
        self.check_node(node)?;
        for (c, f) in force.iter().enumerate() {
            self.load[3 * node + c] += f;
        }
        Ok(())
    }

    /// A uniform traction (force per area, as a vector) on boundary faces, as consistent nodal
    /// forces (flat faces: `element::face_weights` times the face area).
    pub fn add_traction(&mut self, faces: &[Face], traction: Point) -> Result<(), FemError> {
        let weights = face_weights(self.mesh.kind);
        for face in faces {
            let a = self.mesh.face_area_vector(face);
            let area = dot(a, a).sqrt();
            if face.nodes.len() != weights.len() {
                return Err(FemError::BadInput(format!(
                    "face of tetrahedron {} has {} nodes, the mesh needs {}",
                    face.tet,
                    face.nodes.len(),
                    weights.len()
                )));
            }
            for (&n, w) in face.nodes.iter().zip(weights) {
                self.check_node(n)?;
                for (c, t) in traction.iter().enumerate() {
                    self.load[3 * n + c] += w * area * t;
                }
            }
        }
        Ok(())
    }

    /// A uniform pressure (force per area) pushing into boundary faces (along minus the outward
    /// normal of each face).
    pub fn add_pressure(&mut self, faces: &[Face], pressure: f64) -> Result<(), FemError> {
        for face in faces {
            let a = self.mesh.face_area_vector(face);
            let len = dot(a, a).sqrt();
            if len > 0.0 {
                let t = [
                    -pressure * a[0] / len,
                    -pressure * a[1] / len,
                    -pressure * a[2] / len,
                ];
                self.add_traction(std::slice::from_ref(face), t)?;
            }
        }
        Ok(())
    }

    /// A uniform body force (force per volume, for example density times gravity), as
    /// consistent nodal forces `integral N_i dV` times the force.
    pub fn add_body_force(&mut self, force_per_volume: Point) -> Result<(), FemError> {
        self.add_body_force_per_element(|_| force_per_volume)
    }

    /// A body force (force per volume) that may differ from element to element (for example the
    /// weight of bodies of different densities), as consistent nodal forces.
    pub fn add_body_force_per_element(
        &mut self,
        force_of: impl Fn(usize) -> Point,
    ) -> Result<(), FemError> {
        let kind = self.mesh.kind;
        for t in 0..self.mesh.tet_count() {
            let force_per_volume = force_of(t);
            let pts = self.mesh.tet_points(t);
            let shares = element::volume_shares(kind, &pts)
                .map_err(|source| FemError::Inverted { element: t, source })?;
            for (&n, s) in self.mesh.tet(t).iter().zip(shares) {
                for (c, b) in force_per_volume.iter().enumerate() {
                    self.load[3 * n + c] += s * b;
                }
            }
        }
        Ok(())
    }

    /// Gravity: `density` (mass per volume) times the acceleration vector `g`.
    pub fn add_gravity(&mut self, density: f64, g: Point) -> Result<(), FemError> {
        self.add_body_force([density * g[0], density * g[1], density * g[2]])
    }

    /// The nodal forces applied so far (3 per node).
    pub fn load(&self) -> &[f64] {
        &self.load
    }

    /// Solve `K u = f` for the displacements, then the reactions.
    pub fn solve(&self) -> Result<Solution<'m>, FemError> {
        self.solve_with(&NoControl)
    }

    /// As `solve`, telling `control` how far it got and stopping with `FemError::Cancelled` when
    /// it says so: between elements (every few hundred), before and after the factorisation
    /// (which cannot stop part way) and before the check of the result.
    pub fn solve_with(&self, control: &dyn Control) -> Result<Solution<'m>, FemError> {
        let stop = || {
            if control.cancelled() {
                Err(FemError::Cancelled)
            } else {
                Ok(())
            }
        };
        let mut times = SolveTimes::default();
        let mesh = self.mesh;
        let nn = mesh.nodes.len();
        let per = mesh.kind.nodes_per_tet();
        let threads = self.thread_count();
        times.threads = threads;
        // Nodes no tetrahedron uses carry no stiffness: they are held where they are.
        let mut used = vec![false; nn];
        for &n in &mesh.conn {
            used[n] = true;
        }
        let mut fixed: Vec<Option<f64>> = self.prescribed.clone();
        for (n, &u) in used.iter().enumerate() {
            if !u {
                for c in 0..3 {
                    fixed[3 * n + c].get_or_insert(0.0);
                }
            }
        }
        // every spring carries at the start (a frictionless contact starts closed), except a
        // gap-closing one whose gap is open: it starts open, unless that leaves a body free (then
        // all start closed and the passes let go of those that pull)
        let size = {
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for p in &mesh.nodes {
                for d in 0..3 {
                    lo[d] = lo[d].min(p[d]);
                    hi[d] = hi[d].max(p[d]);
                }
            }
            let d = sub(hi, lo);
            dot(d, d).sqrt()
        };
        let mut active: Vec<bool> = self
            .springs
            .iter()
            .map(|s| !s.push_only || s.offset <= OPEN_AT_START * size)
            .collect();
        // a friction point sticks at the start where its spring across the faces carries
        let grip_of = |active: &[bool]| -> Vec<GripNow> {
            self.friction_faces
                .iter()
                .map(|face| {
                    if self.friction[face.points.clone()]
                        .iter()
                        .any(|f| active[f.normal])
                    {
                        GripNow::Stick
                    } else {
                        GripNow::Open
                    }
                })
                .collect()
        };
        let mut grip = grip_of(&active);
        let held = |active: &[bool], grip: &[GripNow]| -> Result<(), FemError> {
            let (fs, ..) = self.friction_pass(active, grip, true);
            self.check_rigid_body_modes(&used, &self.pass_list(active, &fs))
        };
        if active.iter().any(|a| !a) && held(&active, &grip).is_err() {
            active = vec![true; self.springs.len()];
            grip = grip_of(&active);
        }
        held(&active, &grip)?;
        stop()?;

        // number the free unknowns
        let mut eq = vec![usize::MAX; 3 * nn];
        let mut dof_of_eq = Vec::new();
        for (dof, p) in fixed.iter().enumerate() {
            if p.is_none() {
                eq[dof] = dof_of_eq.len();
                dof_of_eq.push(dof);
            }
        }
        let neq = dof_of_eq.len();
        times.unknowns = neq;

        // the element stiffness matrices, one block of `m * m` numbers per element
        let start = Instant::now();
        let m = 3 * per;
        let materials = (self.element_materials.as_deref(), self.material);
        let kes = element_stiffnesses(mesh, materials, threads, control)?;
        let ke = |t: usize| &kes[t * m * m..(t + 1) * m * m];
        times.elements = start.elapsed().as_secs_f64();
        stop()?;

        // solve; with push-only springs again until none changes (with a gap-closing contact
        // first by the rough rule, `ROUGH_TAKE`)
        let push_only = self.springs.iter().any(|s| s.push_only);
        let gaps = self.springs.iter().any(|s| s.closes_gap);
        let mut passes = 0;
        let mut settled = true;
        let mut u: Vec<f64>;
        // the solution for one set of carrying springs (and friction states), to use again when
        // the set comes back
        let mut cache: Option<(Vec<bool>, Vec<GripNow>, Vec<f64>)> = None;
        let mut rough = gaps;
        // the set of the pass before, to see the rough passes swing
        let mut before: Option<Vec<bool>> = None;
        loop {
            let trial = match &cache {
                Some((set, g, t)) if *set == active && *g == grip => t.clone(),
                _ => {
                    passes += 1;
                    let (fs, slip_load, _) = self.friction_pass(&active, &grip, true);
                    let springs = self.pass_list(&active, &fs);
                    self.solve_pass(
                        &kes,
                        &fixed,
                        (&eq, &dof_of_eq),
                        (&springs, &slip_load),
                        threads,
                        &mut times,
                        control,
                    )?
                }
            };
            cache = Some((active.clone(), grip.clone(), trial.clone()));
            if !push_only {
                u = trial;
                break;
            }
            u = trial;
            let big = u.iter().fold(0.0f64, |a, x| a.max(x.abs()));
            // the deepest an open gap-closing place goes into the other body (see `ROUGH_TAKE`)
            let deepest_off = self
                .springs
                .iter()
                .zip(&active)
                .filter(|(s, a)| s.closes_gap && !**a)
                .map(|(s, _)| s.stretch(&u))
                .fold(0.0f64, f64::min);
            let next: Vec<bool> = self
                .springs
                .iter()
                .zip(&active)
                .map(|(s, &a)| {
                    if !s.push_only {
                        return true;
                    }
                    let d = s.stretch(&u);
                    if s.closes_gap {
                        // on the sign, except within rounding of zero
                        if d.abs() <= GAP_EPS * big {
                            a
                        } else if rough {
                            if a {
                                d < 0.0
                            } else {
                                d < ROUGH_TAKE * deepest_off
                            }
                        } else {
                            d < 0.0
                        }
                    } else {
                        let eps = CONTACT_EPS * big;
                        if a { d <= eps } else { d < -eps }
                    }
                })
                .collect();
            // each friction point's state from this solution
            let next_grip = self.next_grip(&u, (&active, &next), &grip);
            if rough && (next == active || before.as_ref() == Some(&next)) {
                // the rough passes have settled (or swing between two sets): on to the exact rule
                // from here
                rough = false;
                continue;
            }
            if next == active && self.grip_settled(&grip, &next_grip) {
                break;
            }
            before = Some(active.clone());
            if passes >= MAX_CONTACT_PASSES {
                // the last solution of a set (an equilibrium), not a point between two
                settled = false;
                if let Some((set, g, t)) = cache.take() {
                    active = set;
                    grip = g;
                    u = t;
                }
                break;
            }
            active = next;
            grip = next_grip;
            // a slip far beyond small displacements: the friction cannot hold the load
            self.check_slide(&used, &active, &grip, size, &fixed)?;
            control.progress(
                stage::CONTACT,
                Some(passes as f64 / MAX_CONTACT_PASSES as f64),
            );
            // letting springs go may leave a body free (it lifts off, or slides on friction that
            // cannot hold it)
            held(&active, &grip)?;
            stop()?;
        }

        // internal forces K u, element by element, then the springs
        let start = Instant::now();
        control.progress(stage::SOLUTION, Some(0.5));
        let mut fint = vec![0.0; 3 * nn];
        for t in 0..mesh.tet_count() {
            let c = mesh.tet(t);
            let k = ke(t);
            for i in 0..m {
                let gi = 3 * c[i / 3] + i % 3;
                let mut s = 0.0;
                for j in 0..m {
                    s += k[i * m + j] * u[3 * c[j / 3] + j % 3];
                }
                fint[gi] += s;
            }
        }
        // the largest diagonal entry of an element stiffness
        let kdiag = (0..mesh.tet_count())
            .flat_map(|t| (0..m).map(move |i| (t, i)))
            .map(|(t, i)| ke(t)[i * m + i].abs())
            .fold(0.0f64, f64::max);
        drop(kes);
        let contact = if self.springs.is_empty() {
            None
        } else {
            let mut forces = vec![[0.0; 3]; self.contact_points];
            let stabilised = self.springs.iter().any(|s| s.role == Role::Stabilising);
            let mut stabilising = vec![[0.0; 3]; if stabilised { self.contact_points } else { 0 }];
            let mut start_gap = vec![0.0; self.contact_points];
            let mut point_active = vec![true; self.contact_points];
            let mut energy = 0.0;
            for (sp, &a) in self.springs.iter().zip(&active) {
                if let Some((p, _)) = sp.point
                    && sp.role == Role::Joint
                {
                    start_gap[p] = sp.offset;
                    if !a {
                        point_active[p] = false;
                    }
                }
                if !a {
                    continue;
                }
                let d = sp.stretch(&u);
                energy += 0.5 * sp.k * d * d;
                for (dof, c) in &sp.terms {
                    fint[*dof] += sp.k * d * c;
                }
                if let Some((p, slave)) = sp.point {
                    let into = match sp.role {
                        Role::Stabilising => &mut stabilising[p],
                        _ => &mut forces[p],
                    };
                    for (dof, c) in &sp.terms[..slave] {
                        into[dof % 3] -= sp.k * d * c;
                    }
                }
            }
            // friction: the sticking springs and the slip forces of the last pass
            let with_friction = !self.friction.is_empty();
            let mut friction = vec![
                [0.0; 3];
                if with_friction {
                    self.contact_points
                } else {
                    0
                }
            ];
            let mut grips: Vec<Option<Grip>> = vec![
                None;
                if with_friction {
                    self.contact_points
                } else {
                    0
                }
            ];
            let (fs, _, slips) = self.friction_pass(&active, &grip, true);
            for sp in &fs {
                let d = sp.stretch(&u);
                energy += 0.5 * sp.k * d * d;
                for (dof, c) in &sp.terms {
                    fint[*dof] += sp.k * d * c;
                }
                if let Some((p, slave)) = sp.point {
                    for (dof, c) in &sp.terms[..slave] {
                        forces[p][dof % 3] -= sp.k * d * c;
                        friction[p][dof % 3] -= sp.k * d * c;
                    }
                }
            }
            for (face, g) in self.friction_faces.iter().zip(&grip) {
                for f in &self.friction[face.points.clone()] {
                    grips[f.point] = Some(if active[f.normal] {
                        g.public()
                    } else {
                        Grip::Open
                    });
                }
            }
            for (i, dir, force) in slips {
                let f = &self.friction[i];
                let (terms, slave) = f.along(dir);
                for (dof, c) in &terms {
                    fint[*dof] += force * c;
                }
                for (dof, c) in &terms[..slave] {
                    forces[f.point][dof % 3] -= force * c;
                    friction[f.point][dof % 3] -= force * c;
                }
            }
            Some(ContactSolution {
                forces,
                active: point_active,
                passes,
                settled,
                energy,
                stabilising,
                start_gap,
                grip: grips,
                friction,
            })
        };
        let mut res2 = 0.0;
        let mut int2 = 0.0;
        let mut load2 = 0.0;
        for dof in 0..3 * nn {
            int2 += fint[dof] * fint[dof];
            load2 += self.load[dof] * self.load[dof];
            if fixed[dof].is_none() {
                res2 += (fint[dof] - self.load[dof]).powi(2);
            }
        }
        // against the internal forces; when they are next to nothing (a body moved without
        // straining, as one pushed to a gap that does not close) against the forces a typical
        // element would feel from the largest displacement, so rounding is not taken for error
        let typical = kdiag * u.iter().fold(0.0f64, |a, x| a.max(x.abs()));
        let scale = int2.sqrt().max(load2.sqrt()).max(1e-6 * typical);
        let residual = if scale > 0.0 {
            res2.sqrt() / scale
        } else {
            0.0
        };
        if residual.is_nan() || residual >= 1e-6 {
            return Err(FemError::Inaccurate(residual));
        }
        let pack = |v: &[f64]| -> Vec<Point> { v.as_chunks::<3>().0.to_vec() };
        let mut reaction = vec![0.0; 3 * nn];
        for dof in 0..3 * nn {
            if fixed[dof].is_some() && used[dof / 3] {
                reaction[dof] = fint[dof] - self.load[dof];
            }
        }
        times.check = start.elapsed().as_secs_f64();
        control.progress(stage::SOLUTION, Some(1.0));
        Ok(Solution {
            mesh,
            material: self.material,
            displacement: pack(&u),
            load: pack(&self.load),
            reaction: pack(&reaction),
            residual,
            times,
            threads,
            contact,
            element_materials: self.element_materials.clone(),
        })
    }

    /// One assembly, factorisation and solve with the given springs: the displacement of every
    /// component (the fixed ones at their values). Times are added to `times`.
    #[allow(clippy::too_many_arguments)]
    fn solve_pass(
        &self,
        kes: &[f64],
        fixed: &[Option<f64>],
        (eq, dof_of_eq): (&[usize], &[usize]),
        (springs, extra): (&[&Spring], &[f64]),
        threads: usize,
        times: &mut SolveTimes,
        control: &dyn Control,
    ) -> Result<Vec<f64>, FemError> {
        let mesh = self.mesh;
        let nn = mesh.nodes.len();
        let m = 3 * mesh.kind.nodes_per_tet();
        let neq = dof_of_eq.len();
        let ke = |t: usize| &kes[t * m * m..(t + 1) * m * m];
        // right-hand side with the prescribed displacements moved over
        let start = Instant::now();
        control.progress(stage::ASSEMBLY, Some(0.0));
        let mut rhs: Vec<f64> = dof_of_eq
            .iter()
            .map(|&d| self.load[d] + extra.get(d).copied().unwrap_or(0.0))
            .collect();
        let mut u = vec![0.0; 3 * nn];
        for (dof, p) in fixed.iter().enumerate() {
            if let Some(v) = p {
                u[dof] = *v;
            }
        }
        for t in 0..mesh.tet_count() {
            let c = mesh.tet(t);
            let k = ke(t);
            for i in 0..m {
                let gi = 3 * c[i / 3] + i % 3;
                let ei = eq[gi];
                if ei == usize::MAX {
                    continue;
                }
                for j in 0..m {
                    let gj = 3 * c[j / 3] + j % 3;
                    if eq[gj] == usize::MAX && u[gj] != 0.0 {
                        rhs[ei] -= k[i * m + j] * u[gj];
                    }
                }
            }
        }
        for sp in springs {
            for (di, ci) in &sp.terms {
                let ei = eq[*di];
                if ei == usize::MAX {
                    continue;
                }
                // the offset: k (c . u + g) c, the g part on the right-hand side
                rhs[ei] -= sp.k * sp.offset * ci;
                for (dj, cj) in &sp.terms {
                    if eq[*dj] == usize::MAX && u[*dj] != 0.0 {
                        rhs[ei] -= sp.k * ci * cj * u[*dj];
                    }
                }
            }
        }

        if neq > 0 {
            let matrix = assemble(mesh, kes, springs, eq, neq, threads, control)?;
            times.stiffness_entries = matrix.compute_nnz();
            times.assembly += start.elapsed().as_secs_f64();
            if control.cancelled() {
                return Err(FemError::Cancelled);
            }
            let start = Instant::now();
            control.progress(stage::FACTORISATION, None);
            let mut pass = SolveTimes::default();
            let x = factor_and_solve(
                &matrix,
                &rhs,
                dof_of_eq,
                (mesh, eq, self.ordering),
                &mut pass,
                control,
            )?;
            drop(matrix);
            for (e, &dof) in dof_of_eq.iter().enumerate() {
                u[dof] = x[e];
            }
            times.ordering = pass.ordering;
            times.factor_entries = pass.factor_entries;
            times.symbolic += pass.symbolic;
            times.factorisation += pass.factorisation;
            times.substitution += start.elapsed().as_secs_f64() - pass.factorisation;
        } else {
            times.assembly += start.elapsed().as_secs_f64();
        }
        if control.cancelled() {
            return Err(FemError::Cancelled);
        }
        Ok(u)
    }

    /// The springs of a pass: the carrying ones of `springs` (by `active`) and `extra`.
    fn pass_list<'a>(&'a self, active: &[bool], extra: &'a [Spring]) -> Vec<&'a Spring> {
        self.springs
            .iter()
            .zip(active)
            .filter(|(_, a)| **a)
            .map(|(s, _)| s)
            .chain(extra)
            .collect()
    }

    /// The tangential springs of the friction faces in the states `grip` (only at the points
    /// whose spring across the faces carries, by `active`), the load (3 per node; empty when
    /// nothing slips with a force) of the slip forces, and those forces per point (the point in
    /// `Problem::friction`, the direction, the force). Without `across`, a slipping point has no
    /// stiffness across its slip direction either.
    #[allow(clippy::type_complexity)]
    fn friction_pass(
        &self,
        active: &[bool],
        grip: &[GripNow],
        across: bool,
    ) -> (Vec<Spring>, Vec<f64>, Vec<(usize, Point, f64)>) {
        let mut springs = Vec::new();
        let mut load: Vec<f64> = Vec::new();
        let mut slips = Vec::new();
        for (face, g) in self.friction_faces.iter().zip(grip) {
            let pressing: Vec<usize> = face
                .points
                .clone()
                .filter(|i| active[self.friction[*i].normal])
                .collect();
            let area: f64 = pressing.iter().map(|i| self.friction[*i].area).sum();
            for &i in &pressing {
                let f = &self.friction[i];
                let spring = |dir: Point, k: f64| -> Option<Spring> {
                    let (terms, slave) = f.along(dir);
                    (k > 0.0 && k.is_finite() && !terms.is_empty()).then_some(Spring {
                        terms,
                        k,
                        push_only: false,
                        point: Some((f.point, slave)),
                        offset: 0.0,
                        role: Role::Friction,
                        closes_gap: false,
                    })
                };
                match *g {
                    GripNow::Open => {}
                    GripNow::Stick => {
                        springs.extend(f.tangents.iter().filter_map(|t| spring(*t, f.k)));
                    }
                    GripNow::Slip { dir, force, reach } => {
                        let Some(along) = f.in_plane(dir) else {
                            // square to the faces here: it holds as if it stuck
                            springs.extend(f.tangents.iter().filter_map(|t| spring(*t, f.k)));
                            continue;
                        };
                        let share = if area > 0.0 {
                            force * f.area / area
                        } else {
                            0.0
                        };
                        // the tangent of the slip force across the slip direction
                        let normal = crate::mesh::cross(f.tangents[0], f.tangents[1]);
                        let stiff = if reach > 0.0 {
                            (share / reach).min(f.k)
                        } else {
                            f.k
                        };
                        if across {
                            springs.extend(spring(crate::mesh::cross(normal, along), stiff));
                        }
                        if share > 0.0 {
                            if load.is_empty() {
                                load = vec![0.0; 3 * self.mesh.nodes.len()];
                            }
                            let (terms, _) = f.along(along);
                            for (d, c) in terms {
                                load[d] -= share * c;
                            }
                            slips.push((i, along, share));
                        }
                    }
                }
            }
        }
        (springs, load, slips)
    }

    /// Stop when a friction face slides further than small displacements allow
    /// (`SLIDES_AWAY` of the model's size `size`, or ten times the largest prescribed
    /// displacement): the friction cannot hold the load, so there is no static equilibrium.
    /// The error names the motion that is free once the slipping faces hold nothing along them.
    fn check_slide(
        &self,
        used: &[bool],
        active: &[bool],
        grip: &[GripNow],
        size: f64,
        fixed: &[Option<f64>],
    ) -> Result<(), FemError> {
        let moved = fixed.iter().flatten().fold(0.0f64, |a, v| a.max(v.abs()));
        let limit = (SLIDES_AWAY * size).max(10.0 * moved);
        let far = grip
            .iter()
            .any(|g| matches!(g, GripNow::Slip { reach, .. } if *reach > limit));
        if !far {
            return Ok(());
        }
        let (fs, ..) = self.friction_pass(active, grip, false);
        self.check_rigid_body_modes(used, &self.pass_list(active, &fs))?;
        Err(FemError::RigidBodyModes {
            piece: 0,
            nodes: 0,
            modes: vec!["sliding along a friction contact".to_owned()],
        })
    }

    /// The state of every friction face after a pass with the solution `u`: open where no
    /// point's spring across the faces carries (`next`), else stick or slip by the face's trial
    /// force `|sum k g|` against `mu N` (`N` the sum of the pressing forces of the springs across
    /// the faces in `u` that carried in the pass, `now`, and go on carrying).
    fn next_grip(
        &self,
        u: &[f64],
        (now, next): (&[bool], &[bool]),
        grip: &[GripNow],
    ) -> Vec<GripNow> {
        // per face: whether it presses, the limit mu N, the trial force sum k g and sum k
        let faces: Vec<Option<(f64, Point, f64)>> = self
            .friction_faces
            .iter()
            .map(|face| {
                let mut pressing = 0.0;
                let mut trial = [0.0; 3];
                let mut stiffness = 0.0;
                let mut any = false;
                for f in &self.friction[face.points.clone()] {
                    if !next[f.normal] {
                        continue;
                    }
                    any = true;
                    // (a spring taken back now has no force in `u`: it goes into the other
                    // body, by as much as it was free to)
                    if now[f.normal] {
                        let across = &self.springs[f.normal];
                        pressing += (-across.k * across.stretch(u)).max(0.0);
                    }
                    let s = f.slide(u);
                    for d in 0..3 {
                        trial[d] += f.k * s[d];
                    }
                    stiffness += f.k;
                }
                any.then_some((face.mu * pressing, trial, stiffness))
            })
            .collect();
        faces
            .iter()
            .zip(grip)
            .map(|(x, g)| {
                let Some((limit, trial, stiffness)) = *x else {
                    return GripNow::Open;
                };
                let len = dot(trial, trial).sqrt();
                let slips = match g {
                    // a slipping face sticks again when its trial force comes below the limit,
                    // or turns against the way it slipped (see `GRIP_EPS`)
                    GripNow::Slip { dir, .. } => {
                        len >= limit * (1.0 - GRIP_EPS) && dot(*dir, trial) >= 0.0
                    }
                    _ => len > limit * (1.0 + GRIP_EPS),
                };
                if slips && len > 0.0 {
                    GripNow::Slip {
                        dir: trial.map(|x| x / len),
                        force: limit,
                        reach: len / stiffness,
                    }
                } else {
                    GripNow::Stick
                }
            })
            .collect()
    }

    /// Whether the friction states `a` and `b` of two passes are the same: no face changed
    /// between open, stick and slip, and no slip force moved by more than `FRICTION_TOL` of the
    /// largest.
    fn grip_settled(&self, a: &[GripNow], b: &[GripNow]) -> bool {
        let scale = a
            .iter()
            .chain(b)
            .map(|g| match g {
                GripNow::Slip { force, .. } => *force,
                _ => 0.0,
            })
            .fold(0.0, f64::max);
        a.iter().zip(b).all(|(x, y)| {
            let d = sub(x.slip_force(), y.slip_force());
            x.public() == y.public() && dot(d, d).sqrt() <= FRICTION_TOL * scale
        })
    }

    /// Stop with `RigidBodyModes` when a connected piece of the mesh can move without strain.
    /// Pieces joined by (active) springs are checked together: a motion of them all that moves
    /// no fixed component and stretches no spring is free.
    fn check_rigid_body_modes(&self, used: &[bool], springs: &[&Spring]) -> Result<(), FemError> {
        let mesh = self.mesh;
        let nn = mesh.nodes.len();
        // connected pieces by union-find over the tetrahedra
        let mut parent: Vec<usize> = (0..nn).collect();
        fn root(parent: &mut [usize], mut a: usize) -> usize {
            while parent[a] != a {
                parent[a] = parent[parent[a]];
                a = parent[a];
            }
            a
        }
        for t in 0..mesh.tet_count() {
            let c = mesh.tet(t);
            let r0 = root(&mut parent, c[0]);
            for &n in &c[1..] {
                let r = root(&mut parent, n);
                if r != r0 {
                    parent[r] = r0;
                }
            }
        }
        let mut piece_of_root: Vec<usize> = vec![usize::MAX; nn];
        let mut pieces: Vec<Vec<usize>> = Vec::new();
        let mut piece_of_node: Vec<usize> = vec![usize::MAX; nn];
        for (n, &u) in used.iter().enumerate() {
            if !u {
                continue;
            }
            let r = root(&mut parent, n);
            if piece_of_root[r] == usize::MAX {
                piece_of_root[r] = pieces.len();
                pieces.push(Vec::new());
            }
            piece_of_node[n] = piece_of_root[r];
            pieces[piece_of_root[r]].push(n);
        }
        // the pieces joined by springs are one group
        let mut group: Vec<usize> = (0..pieces.len()).collect();
        for sp in springs {
            let mut first: Option<usize> = None;
            for (d, _) in &sp.terms {
                let p = piece_of_node[d / 3];
                if p == usize::MAX {
                    continue;
                }
                let r = root(&mut group, p);
                match first {
                    None => first = Some(r),
                    Some(f) if f != r => {
                        let (lo, hi) = (f.min(r), f.max(r));
                        group[hi] = lo;
                        first = Some(lo);
                    }
                    _ => {}
                }
            }
        }
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); pieces.len()];
        for p in 0..pieces.len() {
            let r = root(&mut group, p);
            members[r].push(p);
        }
        // each piece's centre and size, for the rigid motions
        let frames: Vec<(Point, f64)> = pieces
            .iter()
            .map(|nodes| {
                let mut centre = [0.0; 3];
                let mut lo = [f64::INFINITY; 3];
                let mut hi = [f64::NEG_INFINITY; 3];
                for &n in nodes {
                    for d in 0..3 {
                        centre[d] += mesh.nodes[n][d] / nodes.len() as f64;
                        lo[d] = lo[d].min(mesh.nodes[n][d]);
                        hi[d] = hi[d].max(mesh.nodes[n][d]);
                    }
                }
                let size = dot(sub(hi, lo), sub(hi, lo)).sqrt().max(f64::MIN_POSITIVE);
                (centre, size)
            })
            .collect();
        // component c of the six rigid motions of node n (translations e_0..e_2, rotations e_a x r)
        let motions = |n: usize, c: usize| -> [f64; 6] {
            let (centre, size) = frames[piece_of_node[n]];
            let r = sub(mesh.nodes[n], centre);
            let r = [r[0] / size, r[1] / size, r[2] / size];
            let mut row = [0.0; 6];
            row[c] = 1.0;
            for a in 0..3 {
                let mut e = [0.0; 3];
                e[a] = 1.0;
                row[3 + a] = crate::mesh::cross(e, r)[c];
            }
            row
        };
        for group_pieces in members.iter().filter(|m| !m.is_empty()) {
            let np = group_pieces.len();
            let block = |p: usize| group_pieces.iter().position(|q| *q == p);
            // Gram matrix of the rigid motions of the group's pieces restricted to the fixed
            // components and the springs between them
            let size = 6 * np;
            let mut gram = vec![0.0; size * size];
            let mut add_row = |row: &[(usize, f64)]| {
                for &(i, a) in row {
                    for &(j, b) in row {
                        gram[i * size + j] += a * b;
                    }
                }
            };
            for &p in group_pieces {
                let b = block(p).unwrap_or(0);
                for &n in &pieces[p] {
                    for c in 0..3 {
                        if self.prescribed[3 * n + c].is_none() {
                            continue;
                        }
                        let row: Vec<(usize, f64)> = motions(n, c)
                            .iter()
                            .enumerate()
                            .map(|(k, v)| (6 * b + k, *v))
                            .collect();
                        add_row(&row);
                    }
                }
            }
            {
                for sp in springs {
                    let mut row: Vec<(usize, f64)> = Vec::new();
                    for (d, coef) in &sp.terms {
                        let n = d / 3;
                        let p = piece_of_node[n];
                        if p == usize::MAX {
                            continue;
                        }
                        let Some(b) = block(p) else {
                            break;
                        };
                        for (k, v) in motions(n, d % 3).iter().enumerate() {
                            let i = 6 * b + k;
                            match row.iter_mut().find(|(j, _)| *j == i) {
                                Some((_, x)) => *x += coef * v,
                                None => row.push((i, coef * v)),
                            }
                        }
                    }
                    add_row(&row);
                }
            }
            let g = faer::Mat::<f64>::from_fn(size, size, |i, j| gram[i * size + j]);
            let evd = g
                .self_adjoint_eigen(Side::Lower)
                .map_err(|e| FemError::Solver(format!("{e:?}")))?;
            let s = evd.S();
            let vecs = evd.U();
            // the free motions, each named on the piece that moves most in it
            let mut free: Vec<(usize, String)> = Vec::new();
            for k in 0..size {
                if s[k] < 1e-9 {
                    let v: Vec<f64> = (0..size).map(|i| vecs[(i, k)]).collect();
                    let b = (0..np)
                        .max_by(|a, b| {
                            let w =
                                |x: usize| v[6 * x..6 * x + 6].iter().map(|y| y * y).sum::<f64>();
                            w(*a).total_cmp(&w(*b))
                        })
                        .unwrap_or(0);
                    free.push((group_pieces[b], describe_mode(&v[6 * b..6 * b + 6])));
                }
            }
            if let Some(&(piece, _)) = free.iter().min_by_key(|(p, _)| *p) {
                return Err(FemError::RigidBodyModes {
                    piece,
                    nodes: pieces[piece].len(),
                    modes: free
                        .into_iter()
                        .filter(|(p, _)| *p == piece)
                        .map(|(_, m)| m)
                        .collect(),
                });
            }
        }
        Ok(())
    }
}

/// A rigid motion in words, from its weights on (translation X, Y, Z, rotation X, Y, Z).
fn describe_mode(v: &[f64]) -> String {
    const NAMES: [&str; 6] = [
        "translation along X",
        "translation along Y",
        "translation along Z",
        "rotation about X",
        "rotation about Y",
        "rotation about Z",
    ];
    let total: f64 = v.iter().map(|x| x * x).sum();
    let (best, big) = v
        .iter()
        .enumerate()
        .map(|(i, x)| (i, x * x))
        .fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    if big >= 0.9 * total {
        NAMES[best].to_string()
    } else {
        let parts: Vec<&str> = v
            .iter()
            .enumerate()
            .filter(|(_, x)| *x * *x >= 0.1 * total)
            .map(|(i, _)| NAMES[i])
            .collect();
        format!("a combination of {}", parts.join(" and "))
    }
}

/// Factor the free stiffness (sparse Cholesky, lower triangle, faer's approximate minimum degree
/// ordering, one thread) and solve for `rhs`. The same steps as `SparseColMat::sp_cholesky`
/// followed by a solve, written out to time the ordering and the factorisation apart and to
/// look at `control` between them; neither step can stop part way.
fn factor_and_solve(
    matrix: &SparseColMat<usize, f64>,
    rhs: &[f64],
    dof_of_eq: &[usize],
    (mesh, eq, choice): (&TetMesh, &[usize], Ordering),
    times: &mut SolveTimes,
    control: &dyn Control,
) -> Result<Vec<f64>, FemError> {
    let start = Instant::now();
    let solver = |e: &dyn std::fmt::Debug| FemError::Solver(format!("{e:?}"));
    let n = rhs.len();
    let amd = || {
        factorize_symbolic_cholesky(
            matrix.symbolic(),
            Side::Lower,
            SymmetricOrdering::Amd,
            Default::default(),
        )
        .map_err(|e| solver(&e))
    };
    let nd = || {
        let fwd = crate::ordering::nested_dissection(mesh, eq, n);
        let mut inv = vec![0usize; n];
        for (k, &e) in fwd.iter().enumerate() {
            inv[e] = k;
        }
        factorize_symbolic_cholesky(
            matrix.symbolic(),
            Side::Lower,
            SymmetricOrdering::Custom(faer::perm::PermRef::new_checked(&fwd, &inv, n)),
            Default::default(),
        )
        .map_err(|e| solver(&e))
    };
    let (symbolic, used) = match choice {
        Ordering::MinimumDegree => (amd()?, Ordering::MinimumDegree),
        Ordering::NestedDissection => (nd()?, Ordering::NestedDissection),
        Ordering::Auto if n < ORDERING_CHOICE_FROM || is_thin(mesh) => {
            (amd()?, Ordering::MinimumDegree)
        }
        Ordering::Auto => {
            let a = amd()?;
            let d = nd()?;
            if d.len_val() < a.len_val() {
                (d, Ordering::NestedDissection)
            } else {
                (a, Ordering::MinimumDegree)
            }
        }
    };
    times.ordering = used;
    times.symbolic = start.elapsed().as_secs_f64();
    times.factor_entries = symbolic.len_val();
    if control.cancelled() {
        return Err(FemError::Cancelled);
    }
    let par = Par::Seq;
    let mut values: Vec<f64> = Vec::new();
    values
        .try_reserve_exact(symbolic.len_val())
        .map_err(|_| FemError::Solver("not enough memory for the factor".into()))?;
    values.resize(symbolic.len_val(), 0.0);
    let mut work =
        MemBuffer::try_new(symbolic.factorize_numeric_llt_scratch::<f64>(par, Default::default()))
            .map_err(|e| solver(&e))?;
    let llt = symbolic
        .factorize_numeric_llt::<f64>(
            &mut values,
            matrix.as_ref(),
            Side::Lower,
            Default::default(),
            par,
            MemStack::new(&mut work),
            Default::default(),
        )
        .map_err(|e| match e {
            faer::linalg::cholesky::llt::factor::LltError::NonPositivePivot { index } => {
                // the index is in the factor's (permuted) order; name the unknown as well as
                // can be done without the permutation
                let dof = dof_of_eq.get(index).copied().unwrap_or(0);
                FemError::Singular {
                    unknown: index,
                    node: dof / 3,
                    component: dof % 3,
                }
            }
        })?;
    drop(work);
    times.factorisation = start.elapsed().as_secs_f64();
    if control.cancelled() {
        return Err(FemError::Cancelled);
    }
    control.progress(stage::SOLUTION, Some(0.0));
    let mut x = faer::Mat::<f64>::from_fn(rhs.len(), 1, |i, _| rhs[i]);
    let mut work = MemBuffer::try_new(symbolic.solve_in_place_scratch::<f64>(1, par))
        .map_err(|e| solver(&e))?;
    llt.solve_in_place_with_conj(Conj::No, x.as_mut(), par, MemStack::new(&mut work));
    Ok((0..rhs.len()).map(|i| x[(i, 0)]).collect())
}

/// The material of element `t`: its own when the elements have their own, else `material`.
fn material_of(materials: Option<&[Material]>, material: Material, t: usize) -> Material {
    materials
        .and_then(|m| m.get(t))
        .copied()
        .unwrap_or(material)
}

/// Two unit vectors square to each other and to the unit vector `n`.
fn tangents(n: Point) -> [Point; 2] {
    // the axis least along n, crossed with it
    let a = (0..3)
        .min_by(|x, y| n[*x].abs().total_cmp(&n[*y].abs()))
        .unwrap_or(0);
    let mut e = [0.0; 3];
    e[a] = 1.0;
    let t1 = crate::mesh::cross(n, e);
    let l = dot(t1, t1).sqrt().max(f64::MIN_POSITIVE);
    let t1 = [t1[0] / l, t1[1] / l, t1[2] / l];
    [t1, crate::mesh::cross(n, t1)]
}

/// How many threads the element loops use: the number asked (at most `MAX_THREADS`), else
/// `MAX_THREADS` when the mesh is large enough to gain from it, never more than the machine has.
fn thread_count(asked: Option<usize>, elements: usize) -> usize {
    let machine = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    match asked {
        Some(n) => n.clamp(1, MAX_THREADS),
        None if elements < PARALLEL_FROM => 1,
        None => MAX_THREADS.min(machine).max(1),
    }
}

/// Elements between two looks at `Control::cancelled` (and two progress reports).
const CHECK_EVERY: usize = 256;

/// `work(t, block)` for every element `t`, with `block` that element's `width` numbers in one
/// flat buffer, on up to `threads` threads (contiguous runs of elements each). Each element is
/// worked out on its own, so the buffer does not depend on the number of threads. The error is
/// the one of the lowest element that failed (as one thread would have found it), or
/// `Cancelled` when `control` asked to stop.
fn per_element(
    count: usize,
    width: usize,
    threads: usize,
    control: &dyn Control,
    stage_name: &str,
    work: impl Fn(usize, &mut [f64]) -> Result<(), FemError> + Sync,
) -> Result<Vec<f64>, FemError> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut out = vec![0.0; count * width];
    if count == 0 || width == 0 {
        return Ok(out);
    }
    let threads = threads.clamp(1, count);
    let chunk = count.div_ceil(threads);
    let done = AtomicUsize::new(0);
    let first_bad = AtomicUsize::new(usize::MAX);
    let run = |first: usize, block: &mut [f64]| -> Result<(), FemError> {
        for (i, o) in block.chunks_mut(width).enumerate() {
            let t = first + i;
            if i > 0 && i % CHECK_EVERY == 0 {
                let d = done.fetch_add(CHECK_EVERY, Ordering::Relaxed) + CHECK_EVERY;
                control.progress(stage_name, Some((d as f64 / count as f64).min(1.0)));
                if control.cancelled() {
                    return Err(FemError::Cancelled);
                }
            }
            if t > first_bad.load(Ordering::Relaxed) {
                // a lower element failed already: that is the answer
                return Ok(());
            }
            if let Err(e) = work(t, o) {
                first_bad.fetch_min(t, Ordering::Relaxed);
                return Err(e);
            }
        }
        Ok(())
    };
    let results: Vec<Result<(), FemError>> = if threads == 1 {
        vec![run(0, &mut out)]
    } else {
        std::thread::scope(|scope| {
            let handles: Vec<_> = out
                .chunks_mut(chunk * width)
                .enumerate()
                .map(|(k, block)| {
                    let run = &run;
                    scope.spawn(move || run(k * chunk, block))
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join().unwrap_or_else(|_| {
                        Err(FemError::Solver(
                            "a worker thread stopped with a panic".into(),
                        ))
                    })
                })
                .collect()
        })
    };
    // the runs are in element order, so the first error is the lowest element's
    for r in results {
        r?;
    }
    control.progress(stage_name, Some(1.0));
    Ok(out)
}

/// Every element's stiffness matrix, `m * m` numbers each (`m = 3` times the nodes per element).
fn element_stiffnesses(
    mesh: &TetMesh,
    (materials, material): (Option<&[Material]>, Material),
    threads: usize,
    control: &dyn Control,
) -> Result<Vec<f64>, FemError> {
    let m = 3 * mesh.kind.nodes_per_tet();
    per_element(
        mesh.tet_count(),
        m * m,
        threads,
        control,
        stage::ELEMENTS,
        |t, out| {
            let k = stiffness(
                mesh.kind,
                &mesh.tet_points(t),
                &material_of(materials, material, t),
            )
            .map_err(|source| FemError::Inverted { element: t, source })?;
            out.copy_from_slice(&k);
            Ok(())
        },
    )
}

/// The stiffness of the free unknowns as a lower-triangular compressed sparse column matrix.
/// `kes` holds the element matrices one after the other; the springs' `k c c^T` is added after
/// them.
fn assemble(
    mesh: &TetMesh,
    kes: &[f64],
    springs: &[&Spring],
    eq: &[usize],
    neq: usize,
    threads: usize,
    control: &dyn Control,
) -> Result<SparseColMat<usize, f64>, FemError> {
    let _ = threads;
    let per = mesh.kind.nodes_per_tet();
    let m = 3 * per;
    // node neighbours (nodes sharing a tetrahedron)
    let nn = mesh.nodes.len();
    let mut nbr: Vec<Vec<usize>> = vec![Vec::new(); nn];
    for t in 0..mesh.tet_count() {
        let c = mesh.tet(t);
        for &a in c {
            nbr[a].extend_from_slice(c);
        }
    }
    for sp in springs {
        let nodes: Vec<usize> = sp.terms.iter().map(|(d, _)| d / 3).collect();
        for &a in &nodes {
            nbr[a].extend_from_slice(&nodes);
        }
    }
    for v in &mut nbr {
        v.sort_unstable();
        v.dedup();
    }
    // column structure: for free unknown j, the free unknowns i >= j of the neighbouring nodes
    let mut col_ptr = Vec::with_capacity(neq + 1);
    let mut row_idx = Vec::new();
    col_ptr.push(0);
    let mut eq_dof = vec![0usize; neq];
    for (dof, &e) in eq.iter().enumerate() {
        if e != usize::MAX {
            eq_dof[e] = dof;
        }
    }
    for (j, &dof) in eq_dof.iter().enumerate() {
        let start = row_idx.len();
        for &b in &nbr[dof / 3] {
            for c in 0..3 {
                let i = eq[3 * b + c];
                if i != usize::MAX && i >= j {
                    row_idx.push(i);
                }
            }
        }
        row_idx[start..].sort_unstable();
        col_ptr.push(row_idx.len());
    }
    drop(nbr);
    control.progress(stage::ASSEMBLY, Some(0.3));
    let mut val = vec![0.0; row_idx.len()];
    let count = mesh.tet_count();
    for t in 0..count {
        if t > 0 && t % (16 * CHECK_EVERY) == 0 {
            control.progress(stage::ASSEMBLY, Some(0.3 + 0.7 * t as f64 / count as f64));
            if control.cancelled() {
                return Err(FemError::Cancelled);
            }
        }
        let c = mesh.tet(t);
        let k = &kes[t * m * m..(t + 1) * m * m];
        for jl in 0..m {
            let j = eq[3 * c[jl / 3] + jl % 3];
            if j == usize::MAX {
                continue;
            }
            let rows = &row_idx[col_ptr[j]..col_ptr[j + 1]];
            for il in 0..m {
                let i = eq[3 * c[il / 3] + il % 3];
                if i == usize::MAX || i < j {
                    continue;
                }
                if let Ok(p) = rows.binary_search(&i) {
                    val[col_ptr[j] + p] += k[il * m + jl];
                }
            }
        }
    }
    for sp in springs {
        for (dj, cj) in &sp.terms {
            let j = eq[*dj];
            if j == usize::MAX {
                continue;
            }
            let rows = &row_idx[col_ptr[j]..col_ptr[j + 1]];
            for (di, ci) in &sp.terms {
                let i = eq[*di];
                if i == usize::MAX || i < j {
                    continue;
                }
                if let Ok(p) = rows.binary_search(&i) {
                    val[col_ptr[j] + p] += sp.k * ci * cj;
                }
            }
        }
    }
    control.progress(stage::ASSEMBLY, Some(1.0));
    let symbolic = SymbolicSparseColMat::new_checked(neq, neq, col_ptr, None, row_idx);
    Ok(SparseColMat::new(symbolic, val))
}

impl<'m> Solution<'m> {
    /// The mesh that was solved.
    pub fn mesh(&self) -> &'m TetMesh {
        self.mesh
    }

    /// The material (of every element, unless they have their own: `material_of`).
    pub fn material(&self) -> Material {
        self.material
    }

    /// The material of element `t`.
    pub fn material_of(&self, t: usize) -> Material {
        material_of(self.element_materials.as_deref(), self.material, t)
    }

    fn element_displacements(&self, t: usize) -> Vec<f64> {
        self.mesh
            .tet(t)
            .iter()
            .flat_map(|&n| self.displacement[n])
            .collect()
    }

    /// Stress of tetrahedron `t` at barycentric point `l`.
    pub fn stress_at(&self, t: usize, l: [f64; 4]) -> Result<Stress, FemError> {
        stress_at(
            self.mesh.kind,
            &self.mesh.tet_points(t),
            &self.material_of(t),
            &self.element_displacements(t),
            l,
        )
        .map_err(|source| FemError::Inverted { element: t, source })
    }

    /// Stress of tetrahedron `t` at its integration points (one for T4, four for T10).
    pub fn gauss_stresses(&self, t: usize) -> Result<Vec<Stress>, FemError> {
        element::integration_points(self.mesh.kind)
            .into_iter()
            .map(|(l, _)| self.stress_at(t, l))
            .collect()
    }

    /// Stress at every node: the element stresses evaluated at the node, averaged over the
    /// tetrahedra that share it (unweighted). Unused nodes get zero.
    pub fn nodal_stresses(&self) -> Result<Vec<Stress>, FemError> {
        self.nodal_stresses_with(&NoControl)
    }

    /// As `nodal_stresses`, telling `control` how far it got and stopping with `Cancelled` when
    /// it says so. Each element's stresses at its nodes are worked out on their own (on several
    /// threads), then added up node by node in element order.
    pub fn nodal_stresses_with(&self, control: &dyn Control) -> Result<Vec<Stress>, FemError> {
        let mesh = self.mesh;
        let locals = node_coordinates(mesh.kind);
        let per = locals.len();
        let values = per_element(
            mesh.tet_count(),
            6 * per,
            self.threads,
            control,
            stage::STRESSES,
            |t, out| {
                let pts = mesh.tet_points(t);
                let u = self.element_displacements(t);
                for (k, &l) in locals.iter().enumerate() {
                    let s = stress_at(mesh.kind, &pts, &self.material_of(t), &u, l)
                        .map_err(|source| FemError::Inverted { element: t, source })?;
                    out[6 * k..6 * k + 6].copy_from_slice(&s.0);
                }
                Ok(())
            },
        )?;
        let mut sum = vec![[0.0; 6]; mesh.nodes.len()];
        let mut count = vec![0usize; mesh.nodes.len()];
        for t in 0..mesh.tet_count() {
            for (k, &n) in mesh.tet(t).iter().enumerate() {
                let s = &values[(t * per + k) * 6..(t * per + k) * 6 + 6];
                for (a, b) in sum[n].iter_mut().zip(s) {
                    *a += b;
                }
                count[n] += 1;
            }
        }
        Ok(sum
            .into_iter()
            .zip(count)
            .map(|(s, c)| {
                if c == 0 {
                    Stress::default()
                } else {
                    Stress(s.map(|v| v / c as f64))
                }
            })
            .collect())
    }

    /// Von Mises stress at every node (from `nodal_stresses`).
    pub fn nodal_von_mises(&self) -> Result<Vec<f64>, FemError> {
        self.nodal_von_mises_with(&NoControl)
    }

    /// As `nodal_von_mises`, with a `Control` (see `nodal_stresses_with`).
    pub fn nodal_von_mises_with(&self, control: &dyn Control) -> Result<Vec<f64>, FemError> {
        Ok(self
            .nodal_stresses_with(control)?
            .iter()
            .map(Stress::von_mises)
            .collect())
    }

    /// Strain energy `1/2 sum_e u_e^T K_e u_e` (each element's on its own, on several threads,
    /// then added in element order).
    pub fn strain_energy(&self) -> Result<f64, FemError> {
        let mesh = self.mesh;
        let per = per_element(
            mesh.tet_count(),
            1,
            self.threads,
            &NoControl,
            stage::STRESSES,
            |t, out| {
                let k = stiffness(mesh.kind, &mesh.tet_points(t), &self.material_of(t))
                    .map_err(|source| FemError::Inverted { element: t, source })?;
                let u = self.element_displacements(t);
                let m = u.len();
                let mut e = 0.0;
                for i in 0..m {
                    for j in 0..m {
                        e += 0.5 * u[i] * k[i * m + j] * u[j];
                    }
                }
                out[0] = e;
                Ok(())
            },
        )?;
        Ok(per.iter().sum())
    }

    /// The sum of the applied loads and the sum of the reactions.
    pub fn load_and_reaction_totals(&self) -> (Point, Point) {
        let mut f = [0.0; 3];
        let mut r = [0.0; 3];
        for (a, b) in self.load.iter().zip(&self.reaction) {
            for d in 0..3 {
                f[d] += a[d];
                r[d] += b[d];
            }
        }
        (f, r)
    }

    /// The largest displacement length and its node.
    pub fn max_displacement(&self) -> (f64, usize) {
        self.displacement
            .iter()
            .enumerate()
            .map(|(n, u)| (dot(*u, *u).sqrt(), n))
            .fold((0.0, 0), |a, b| if b.0 > a.0 { b } else { a })
    }
}
