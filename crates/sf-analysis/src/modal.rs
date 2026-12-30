//! Natural frequencies and mode shapes of a beam or frame model (wave 6): straight members
//! between nodes in space, each an Euler-Bernoulli beam with axial, torsional and two bending
//! stiffnesses, cut into a few finite elements with consistent mass matrices. Supports fix
//! chosen degrees of freedom, springs hold a node elastically, and point masses sit at nodes.
//! The generalised eigenproblem `K phi = omega^2 M phi` is solved whole (dense), so the model
//! is meant for frames of up to a few hundred elements.
//!
//! **Indicative only.** Euler-Bernoulli beams leave out shear deformation and rotary inertia
//! (frequencies come out a little high for short, deep members and high modes), the joints are
//! rigid, there is no damping and no preload, and a member's torsion constant is a formula of
//! its section unless given. Units: millimetres, newtons, MPa, g/cm^3 and kg in, hertz out
//! (internally tonnes, so `omega^2 = K / M` is in 1/s^2).

use nalgebra::{DMatrix, SymmetricEigen};

use crate::geom::{V3, cross, dot, norm, scale, sub, unit};

/// The largest number of free degrees of freedom solved; a larger model gets fewer elements
/// per member (with a warning), or is refused.
pub const MAX_DOF: usize = 1500;

/// The number of elements a member is cut into when not given.
pub const DEFAULT_ELEMENTS: usize = 8;

/// The number of modes given when not asked.
pub const DEFAULT_MODES: usize = 6;

/// The cross-section of a member: area (mm^2), second moments about the member's local `y` and
/// `z` axes (mm^4) and the torsion constant (mm^4). Local `x` runs along the member from its
/// first node to its second; local `z` is the member's `up` direction made square to it, and
/// `y = z x x`. `iy` resists bending in the `x z` plane (deflection along `z`, "up"), `iz` in
/// the `x y` plane (deflection along `y`, sideways).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionProps {
    pub area: f64,
    pub iy: f64,
    pub iz: f64,
    pub j: f64,
}

impl SectionProps {
    /// A solid rectangle `b` wide (along local `y`) and `h` high (along local `z`). Torsion
    /// constant by the usual series approximation `a b^3 (1/3 - 0.21 (b/a)(1 - b^4 / 12 a^4))`.
    pub fn rect(b: f64, h: f64) -> SectionProps {
        let (a, c) = if b >= h { (b, h) } else { (h, b) };
        let j =
            a * c.powi(3) * (1.0 / 3.0 - 0.21 * (c / a) * (1.0 - c.powi(4) / (12.0 * a.powi(4))));
        SectionProps {
            area: b * h,
            iy: b * h.powi(3) / 12.0,
            iz: h * b.powi(3) / 12.0,
            j,
        }
    }

    /// A solid round bar of diameter `d`.
    pub fn circle(d: f64) -> SectionProps {
        let r = 0.5 * d;
        let i = std::f64::consts::PI * r.powi(4) / 4.0;
        SectionProps {
            area: std::f64::consts::PI * r * r,
            iy: i,
            iz: i,
            j: 2.0 * i,
        }
    }

    /// A round tube of outside diameter `d` and wall `t`.
    pub fn tube(d: f64, t: f64) -> SectionProps {
        let (ro, ri) = (0.5 * d, (0.5 * d - t).max(0.0));
        let i = std::f64::consts::PI * (ro.powi(4) - ri.powi(4)) / 4.0;
        SectionProps {
            area: std::f64::consts::PI * (ro * ro - ri * ri),
            iy: i,
            iz: i,
            j: 2.0 * i,
        }
    }

    /// A rectangular tube `b` wide and `h` high with wall `t`. Torsion constant by Bredt's
    /// thin-wall formula on the mid-line, `4 A_m^2 t / p_m`.
    pub fn rect_tube(b: f64, h: f64, t: f64) -> SectionProps {
        let (bi, hi) = ((b - 2.0 * t).max(0.0), (h - 2.0 * t).max(0.0));
        let (bm, hm) = (b - t, h - t);
        SectionProps {
            area: b * h - bi * hi,
            iy: (b * h.powi(3) - bi * hi.powi(3)) / 12.0,
            iz: (h * b.powi(3) - hi * bi.powi(3)) / 12.0,
            j: 4.0 * (bm * hm).powi(2) * t / (2.0 * (bm + hm)),
        }
    }

    /// An I section (web upright, along local `z`): flange width `b`, overall height `h`,
    /// flange thickness `tf`, web thickness `tw`. Torsion constant of the thin plates,
    /// `sum b t^3 / 3`.
    pub fn i_beam(b: f64, h: f64, tf: f64, tw: f64) -> SectionProps {
        let hw = (h - 2.0 * tf).max(0.0);
        SectionProps {
            area: 2.0 * b * tf + hw * tw,
            iy: (b * h.powi(3) - (b - tw) * hw.powi(3)) / 12.0,
            iz: (2.0 * tf * b.powi(3) + hw * tw.powi(3)) / 12.0,
            j: (2.0 * b * tf.powi(3) + hw * tw.powi(3)) / 3.0,
        }
    }

    /// Area and the two second moments, with the torsion constant of a solid section estimated
    /// from them by Saint-Venant's approximation `A^4 / (4 pi^2 Ip)` (exact for a circle, rough
    /// for anything else and far too small for a thin-walled tube).
    pub fn solid_estimate(area: f64, iy: f64, iz: f64) -> SectionProps {
        let ip = iy + iz;
        let j = if ip > 0.0 {
            area.powi(4) / (4.0 * std::f64::consts::PI.powi(2) * ip)
        } else {
            0.0
        };
        SectionProps { area, iy, iz, j }
    }
}

/// The material of a member: Young's modulus and shear modulus (MPa) and density (g/cm^3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialProps {
    pub e: f64,
    pub g: f64,
    pub density: f64,
}

/// One straight member from node `a` to node `b`.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub a: usize,
    pub b: usize,
    pub section: SectionProps,
    pub material: MaterialProps,
    /// The member's local `z` before it is made square to the member. When None: global Z, or
    /// global Y for a member within about 6 degrees of Z.
    pub up: Option<V3>,
    /// The number of elements, over [`Options::elements_per_member`].
    pub elements: Option<usize>,
}

/// An elastic support: a spring at a node along (`rotational: false`, N/mm) or about
/// (`rotational: true`, N mm/rad) a direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub node: usize,
    pub rotational: bool,
    pub direction: V3,
    pub stiffness: f64,
}

/// A beam or frame model.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameModel {
    pub nodes: Vec<V3>,
    pub members: Vec<Member>,
    /// Per node, which of its six degrees of freedom are held: x, y, z, then turning about x,
    /// y, z (global).
    pub restraints: Vec<(usize, [bool; 6])>,
    pub springs: Vec<Spring>,
    /// Point masses at nodes, kg (translational only).
    pub masses: Vec<(usize, f64)>,
}

/// The six held degrees of freedom of a clamped node.
pub const FIXED: [bool; 6] = [true; 6];
/// A node held in place but free to turn.
pub const PINNED: [bool; 6] = [true, true, true, false, false, false];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub elements_per_member: usize,
    pub modes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            elements_per_member: DEFAULT_ELEMENTS,
            modes: DEFAULT_MODES,
        }
    }
}

/// What a mode mostly is, by where its strain energy goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeKind {
    Bending,
    Axial,
    Torsion,
}

impl ModeKind {
    pub fn name(self) -> &'static str {
        match self {
            ModeKind::Bending => "bending",
            ModeKind::Axial => "axial",
            ModeKind::Torsion => "torsion",
        }
    }
}

/// One natural mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub frequency_hz: f64,
    /// rad/s.
    pub omega: f64,
    /// Per mesh node: x, y, z movement and turning about x, y, z, scaled so that the largest
    /// movement of any node is 1 (the largest turning when nothing moves). The sign is chosen so
    /// that the largest movement is positive.
    pub shape: Vec<[f64; 6]>,
    /// The mass that takes part in the mode along global x, y and z, kg (its effective modal
    /// mass). Over all modes these add up to the free mass in that direction.
    pub effective_mass_kg: [f64; 3],
    pub kind: ModeKind,
    /// The share of the mode's strain energy in bending, axial stretching and torsion.
    pub energy_share: [f64; 3],
}

/// The answer of [`solve`].
#[derive(Debug, Clone, PartialEq)]
pub struct ModalResult {
    /// The nodes of the finite element mesh: the model's nodes first (same numbers), then the
    /// ones inside the members.
    pub mesh_nodes: Vec<V3>,
    /// The elements: two mesh nodes and the member they belong to.
    pub elements: Vec<(usize, usize, usize)>,
    /// The lowest modes, rigid-body modes left out.
    pub modes: Vec<Mode>,
    /// The mass of the members and the point masses, kg.
    pub total_mass_kg: f64,
    /// Per global direction, the mass free to move (the sum of the effective masses of all
    /// modes), kg.
    pub free_mass_kg: [f64; 3],
    /// Modes with no stiffness (the model is not held, or is a mechanism).
    pub rigid_modes: usize,
    /// Free degrees of freedom solved.
    pub dof: usize,
    pub elements_per_member: usize,
    pub warnings: Vec<String>,
}

/// t/mm^3 per g/cm^3.
const DENSITY: f64 = 1e-9;
/// t per kg.
const KG: f64 = 1e-3;
/// The shift of the eigenproblem, 1/s^2: (2 pi x 1 Hz)^2, about where the lowest modes of a
/// real frame are.
const SHIFT: f64 = 4.0 * std::f64::consts::PI * std::f64::consts::PI;
/// A mode below this share of the shift (about 0.001 Hz) moves as a rigid body.
const RIGID: f64 = 1e-6;

/// The local axes of a member as rows: x along it, y and z across.
pub fn local_axes(a: V3, b: V3, up: Option<V3>) -> Option<[V3; 3]> {
    let x = unit(sub(b, a))?;
    let r = match up {
        Some(u) => u,
        None if x[2].abs() > 0.9945 => [0.0, 1.0, 0.0],
        None => [0.0, 0.0, 1.0],
    };
    let y = unit(cross(r, x))?;
    let z = cross(x, y);
    Some([x, y, z])
}

/// The local stiffness and consistent mass matrices (12 x 12) of one element of length `l`
/// (degrees of freedom per end: u, v, w, turning about x, y, z).
pub fn element_matrices(
    s: &SectionProps,
    m: &MaterialProps,
    l: f64,
) -> ([[f64; 12]; 12], [[f64; 12]; 12]) {
    let mut k = [[0.0; 12]; 12];
    let mut ms = [[0.0; 12]; 12];
    let put = |mat: &mut [[f64; 12]; 12], idx: &[usize], v: &[&[f64]]| {
        for (r, &i) in idx.iter().enumerate() {
            for (c, &j) in idx.iter().enumerate() {
                mat[i][j] += v[r][c];
            }
        }
    };
    let (e, g) = (m.e, m.g);
    // axial and torsion
    let ka = e * s.area / l;
    put(&mut k, &[0, 6], &[&[ka, -ka], &[-ka, ka]]);
    let kt = g * s.j / l;
    put(&mut k, &[3, 9], &[&[kt, -kt], &[-kt, kt]]);
    // bending in the x y plane (v, turning about z), Iz
    let b = e * s.iz / l.powi(3);
    let (l1, l2) = (l, l * l);
    put(
        &mut k,
        &[1, 5, 7, 11],
        &[
            &[12.0 * b, 6.0 * l1 * b, -12.0 * b, 6.0 * l1 * b],
            &[6.0 * l1 * b, 4.0 * l2 * b, -6.0 * l1 * b, 2.0 * l2 * b],
            &[-12.0 * b, -6.0 * l1 * b, 12.0 * b, -6.0 * l1 * b],
            &[6.0 * l1 * b, 2.0 * l2 * b, -6.0 * l1 * b, 4.0 * l2 * b],
        ],
    );
    // bending in the x z plane (w, turning about y = -dw/dx), Iy
    let b = e * s.iy / l.powi(3);
    put(
        &mut k,
        &[2, 4, 8, 10],
        &[
            &[12.0 * b, -6.0 * l1 * b, -12.0 * b, -6.0 * l1 * b],
            &[-6.0 * l1 * b, 4.0 * l2 * b, 6.0 * l1 * b, 2.0 * l2 * b],
            &[-12.0 * b, 6.0 * l1 * b, 12.0 * b, 6.0 * l1 * b],
            &[-6.0 * l1 * b, 2.0 * l2 * b, 6.0 * l1 * b, 4.0 * l2 * b],
        ],
    );
    // consistent mass
    let rho = m.density * DENSITY;
    let mm = rho * s.area * l;
    put(
        &mut ms,
        &[0, 6],
        &[&[mm / 3.0, mm / 6.0], &[mm / 6.0, mm / 3.0]],
    );
    let mt = rho * (s.iy + s.iz) * l;
    put(
        &mut ms,
        &[3, 9],
        &[&[mt / 3.0, mt / 6.0], &[mt / 6.0, mt / 3.0]],
    );
    let c = mm / 420.0;
    put(
        &mut ms,
        &[1, 5, 7, 11],
        &[
            &[156.0 * c, 22.0 * l1 * c, 54.0 * c, -13.0 * l1 * c],
            &[22.0 * l1 * c, 4.0 * l2 * c, 13.0 * l1 * c, -3.0 * l2 * c],
            &[54.0 * c, 13.0 * l1 * c, 156.0 * c, -22.0 * l1 * c],
            &[-13.0 * l1 * c, -3.0 * l2 * c, -22.0 * l1 * c, 4.0 * l2 * c],
        ],
    );
    put(
        &mut ms,
        &[2, 4, 8, 10],
        &[
            &[156.0 * c, -22.0 * l1 * c, 54.0 * c, 13.0 * l1 * c],
            &[-22.0 * l1 * c, 4.0 * l2 * c, -13.0 * l1 * c, -3.0 * l2 * c],
            &[54.0 * c, -13.0 * l1 * c, 156.0 * c, 22.0 * l1 * c],
            &[13.0 * l1 * c, -3.0 * l2 * c, 22.0 * l1 * c, 4.0 * l2 * c],
        ],
    );
    (k, ms)
}

/// `T^T A T` for the block rotation `T` of the 12 degrees of freedom of an element.
fn to_global(a: &[[f64; 12]; 12], r: &[V3; 3]) -> [[f64; 12]; 12] {
    // t[i][j]: local i from global j
    let mut t = [[0.0; 12]; 12];
    for blk in 0..4 {
        for i in 0..3 {
            for j in 0..3 {
                t[3 * blk + i][3 * blk + j] = r[i][j];
            }
        }
    }
    let mut at = [[0.0; 12]; 12];
    for i in 0..12 {
        for j in 0..12 {
            at[i][j] = (0..12).map(|k| a[i][k] * t[k][j]).sum();
        }
    }
    let mut out = [[0.0; 12]; 12];
    for i in 0..12 {
        for j in 0..12 {
            out[i][j] = (0..12).map(|k| t[k][i] * at[k][j]).sum();
        }
    }
    out
}

/// Check the model: nodes and members that exist, positive lengths and properties.
fn validate(f: &FrameModel) -> Result<(), String> {
    if f.nodes.is_empty() || f.members.is_empty() {
        return Err("The model needs at least two nodes and one member.".to_owned());
    }
    let n = f.nodes.len();
    for (i, p) in f.nodes.iter().enumerate() {
        if p.iter().any(|x| !x.is_finite()) {
            return Err(format!("Node {i} has a coordinate that is not a number."));
        }
    }
    for (i, m) in f.members.iter().enumerate() {
        if m.a >= n || m.b >= n {
            return Err(format!(
                "Member {i} joins node {} and node {}, but there are only {n} nodes (numbered from 0).",
                m.a, m.b
            ));
        }
        if norm(sub(f.nodes[m.b], f.nodes[m.a])) < 1e-9 {
            return Err(format!("Member {i} has no length."));
        }
        let s = &m.section;
        let mt = &m.material;
        if [s.area, s.iy, s.iz, s.j, mt.e, mt.g, mt.density]
            .iter()
            .any(|x| !(x.is_finite() && *x > 0.0))
        {
            return Err(format!(
                "Member {i} needs a positive area, second moments, torsion constant, Young's and shear modulus and density."
            ));
        }
        if let Some(u) = m.up
            && local_axes(f.nodes[m.a], f.nodes[m.b], Some(u)).is_none()
        {
            return Err(format!(
                "The up direction of member {i} runs along the member."
            ));
        }
    }
    for (node, _) in &f.restraints {
        if *node >= n {
            return Err(format!(
                "A support is on node {node}, which does not exist."
            ));
        }
    }
    for s in &f.springs {
        if s.node >= n {
            return Err(format!(
                "A spring is on node {}, which does not exist.",
                s.node
            ));
        }
        if unit(s.direction).is_none() || !(s.stiffness.is_finite() && s.stiffness > 0.0) {
            return Err(format!(
                "The spring on node {} needs a direction and a positive stiffness.",
                s.node
            ));
        }
    }
    for (node, kg) in &f.masses {
        if *node >= n {
            return Err(format!(
                "A point mass is on node {node}, which does not exist."
            ));
        }
        if !(kg.is_finite() && *kg >= 0.0) {
            return Err(format!("The point mass on node {node} is not a mass."));
        }
    }
    Ok(())
}

/// The natural frequencies and mode shapes of the model.
pub fn solve(f: &FrameModel, opts: &Options) -> Result<ModalResult, String> {
    validate(f)?;
    let mut warnings = Vec::new();
    // the mesh: cut every member, fewer pieces when the model would be too large
    let mut per = opts.elements_per_member.clamp(1, 200);
    let held: usize = {
        let mut h = vec![[false; 6]; f.nodes.len()];
        for (n, r) in &f.restraints {
            for k in 0..6 {
                h[*n][k] |= r[k];
            }
        }
        h.iter().flatten().filter(|x| **x).count()
    };
    let count = |per: usize| -> usize {
        let inner: usize = f
            .members
            .iter()
            .map(|m| m.elements.unwrap_or(per).clamp(1, 200) - 1)
            .sum();
        6 * (f.nodes.len() + inner) - held
    };
    while count(per) > MAX_DOF && per > 1 {
        per -= 1;
    }
    if per < opts.elements_per_member.clamp(1, 200) {
        warnings.push(format!(
            "The model is large: each member is cut into {per} elements instead of {} (at most {MAX_DOF} free degrees of freedom).",
            opts.elements_per_member
        ));
    }
    if count(per) > MAX_DOF {
        return Err(format!(
            "The model has more than {MAX_DOF} free degrees of freedom even with one element per member."
        ));
    }
    let mut mesh_nodes = f.nodes.clone();
    let mut elements: Vec<(usize, usize, usize)> = Vec::new();
    for (mi, m) in f.members.iter().enumerate() {
        let k = m.elements.unwrap_or(per).clamp(1, 200);
        let (pa, pb) = (f.nodes[m.a], f.nodes[m.b]);
        let mut prev = m.a;
        for e in 1..=k {
            let next = if e == k {
                m.b
            } else {
                let t = e as f64 / k as f64;
                mesh_nodes.push([0, 1, 2].map(|c| pa[c] + t * (pb[c] - pa[c])));
                mesh_nodes.len() - 1
            };
            elements.push((prev, next, mi));
            prev = next;
        }
    }
    let nn = mesh_nodes.len();
    let ndof = 6 * nn;
    let mut kg = DMatrix::<f64>::zeros(ndof, ndof);
    let mut mg = DMatrix::<f64>::zeros(ndof, ndof);
    let mut total_mass = 0.0;
    let mut locals: Vec<([V3; 3], [[f64; 12]; 12], f64)> = Vec::with_capacity(elements.len());
    for &(a, b, mi) in &elements {
        let m = &f.members[mi];
        let (pa, pb) = (mesh_nodes[a], mesh_nodes[b]);
        let l = norm(sub(pb, pa));
        let r = local_axes(pa, pb, m.up)
            .ok_or_else(|| format!("The up direction of member {mi} runs along the member."))?;
        let (kl, ml) = element_matrices(&m.section, &m.material, l);
        total_mass += m.material.density * DENSITY * m.section.area * l;
        let (kgl, mgl) = (to_global(&kl, &r), to_global(&ml, &r));
        let map = |i: usize| if i < 6 { 6 * a + i } else { 6 * b + i - 6 };
        for i in 0..12 {
            for j in 0..12 {
                kg[(map(i), map(j))] += kgl[i][j];
                mg[(map(i), map(j))] += mgl[i][j];
            }
        }
        locals.push((r, kl, l));
    }
    for (node, kgm) in &f.masses {
        for c in 0..3 {
            mg[(6 * node + c, 6 * node + c)] += kgm * KG;
        }
        total_mass += kgm * KG;
    }
    for s in &f.springs {
        let d = unit(s.direction).unwrap_or([1.0, 0.0, 0.0]);
        let o = 6 * s.node + if s.rotational { 3 } else { 0 };
        for i in 0..3 {
            for j in 0..3 {
                kg[(o + i, o + j)] += s.stiffness * d[i] * d[j];
            }
        }
    }
    // the free degrees of freedom
    let mut held_dof = vec![false; ndof];
    for (n, r) in &f.restraints {
        for k in 0..6 {
            if r[k] {
                held_dof[6 * n + k] = true;
            }
        }
    }
    let free: Vec<usize> = (0..ndof).filter(|i| !held_dof[*i]).collect();
    let nf = free.len();
    if nf == 0 {
        return Err("Every degree of freedom is held: nothing can move.".to_owned());
    }
    let k = DMatrix::from_fn(nf, nf, |i, j| kg[(free[i], free[j])]);
    let m = DMatrix::from_fn(nf, nf, |i, j| mg[(free[i], free[j])]);
    // Shift and invert: with A = K + SHIFT M = L L^T, the eigenvalues mu of L^-1 M L^-T are
    // 1 / (lambda + SHIFT). The lowest modes become the largest mu and are found to full
    // precision however stiff the rest of the model is, and a rigid-body mode (lambda = 0) is
    // told apart from a slow elastic one by its own number, not by the largest eigenvalue.
    let a_mat = &k + &m * SHIFT;
    let chol = a_mat.cholesky().ok_or_else(|| {
        "The stiffness is not positive: a member or a spring has a negative or invalid value."
            .to_owned()
    })?;
    let l = chol.l();
    let x = l
        .solve_lower_triangular(&m)
        .ok_or("The model could not be factored.")?;
    let b = l
        .solve_lower_triangular(&x.transpose())
        .ok_or("The model could not be factored.")?;
    let b = (&b + b.transpose()) * 0.5;
    let eig = SymmetricEigen::new(b);
    let mut order: Vec<usize> = (0..nf).collect();
    // largest mu first: lowest frequency first
    order.sort_by(|i, j| eig.eigenvalues[*j].total_cmp(&eig.eigenvalues[*i]));
    let mu_max = eig.eigenvalues.iter().copied().fold(0.0_f64, f64::max);
    if mu_max <= 0.0 {
        return Err("The model has no mass that can move.".to_owned());
    }
    let lt = l.transpose();
    // the influence vectors (unit movement along global x, y, z) over the free DOFs
    let infl: Vec<nalgebra::DVector<f64>> = (0..3)
        .map(|d| nalgebra::DVector::from_fn(nf, |i, _| f64::from(free[i] % 6 == d)))
        .collect();
    let mr: Vec<nalgebra::DVector<f64>> = infl.iter().map(|r| &m * r).collect();
    let free_mass = [0, 1, 2].map(|d| infl[d].dot(&mr[d]) / KG);
    let mut rigid = 0;
    let mut modes = Vec::new();
    for &i in &order {
        let mu = eig.eigenvalues[i];
        // a degree of freedom with no mass: an infinite frequency, and all after it too
        if mu <= 1e-12 * mu_max {
            break;
        }
        let lam = 1.0 / mu - SHIFT;
        if lam <= RIGID * SHIFT {
            rigid += 1;
            continue;
        }
        if modes.len() >= opts.modes.max(1) {
            break;
        }
        let y = eig.eigenvectors.column(i).into_owned();
        let phi = lt
            .solve_upper_triangular(&y)
            .ok_or("The model could not be factored.")?;
        // phi^T M phi = mu here
        let gen_mass = phi.dot(&(&m * &phi));
        let eff = [0, 1, 2].map(|d| {
            let g = phi.dot(&mr[d]);
            g * g / gen_mass / KG
        });
        let mut full = vec![0.0; ndof];
        for (q, &gi) in free.iter().enumerate() {
            full[gi] = phi[q];
        }
        // energy shares, per element in local coordinates
        let mut share = [0.0; 3];
        for (ei, &(a, b, _)) in elements.iter().enumerate() {
            let (r, kl, _) = &locals[ei];
            let mut ul = [0.0; 12];
            for blk in 0..4 {
                let node = if blk < 2 { a } else { b };
                let off = 6 * node + 3 * (blk % 2);
                for (c, row) in r.iter().enumerate() {
                    ul[3 * blk + c] = dot(*row, [full[off], full[off + 1], full[off + 2]]);
                }
            }
            let part = |idx: &[usize]| -> f64 {
                let mut s = 0.0;
                for &p in idx {
                    for &q in idx {
                        s += ul[p] * kl[p][q] * ul[q];
                    }
                }
                s
            };
            share[0] += part(&[1, 5, 7, 11]) + part(&[2, 4, 8, 10]);
            share[1] += part(&[0, 6]);
            share[2] += part(&[3, 9]);
        }
        let tot: f64 = share.iter().sum();
        if tot > 0.0 {
            share = share.map(|x| x / tot);
        }
        let kind = if share[1] >= share[0] && share[1] >= share[2] {
            ModeKind::Axial
        } else if share[2] >= share[0] {
            ModeKind::Torsion
        } else {
            ModeKind::Bending
        };
        // the shape, scaled to a largest movement of one
        let mut shape: Vec<[f64; 6]> = (0..nn)
            .map(|n| std::array::from_fn(|c| full[6 * n + c]))
            .collect();
        let (mut big, mut sign) = (0.0, 1.0);
        for s in &shape {
            let t = norm([s[0], s[1], s[2]]);
            if t > big {
                big = t;
                let c = (0..3)
                    .max_by(|p, q| s[*p].abs().total_cmp(&s[*q].abs()))
                    .unwrap_or(0);
                sign = s[c].signum();
            }
        }
        if big < 1e-12 * shape.iter().flatten().fold(0.0_f64, |m, x| m.max(x.abs())) || big == 0.0 {
            big = 0.0;
            for s in &shape {
                let t = norm([s[3], s[4], s[5]]);
                if t > big {
                    big = t;
                    let c = (3..6)
                        .max_by(|p, q| s[*p].abs().total_cmp(&s[*q].abs()))
                        .unwrap_or(3);
                    sign = s[c].signum();
                }
            }
        }
        let k = if big > 0.0 { sign / big } else { 1.0 };
        for s in &mut shape {
            *s = s.map(|x| x * k);
        }
        let omega = lam.sqrt();
        modes.push(Mode {
            frequency_hz: omega / (2.0 * std::f64::consts::PI),
            omega,
            shape,
            effective_mass_kg: eff,
            kind,
            energy_share: share,
        });
    }
    if rigid > 0 {
        warnings.push(format!(
            "{rigid} mode(s) with no stiffness were left out: the model is not held enough (or is a mechanism) and moves as a rigid body."
        ));
    }
    Ok(ModalResult {
        mesh_nodes,
        elements,
        modes,
        total_mass_kg: total_mass / KG,
        free_mass_kg: free_mass,
        rigid_modes: rigid,
        dof: nf,
        elements_per_member: per,
        warnings,
    })
}

/// The same scaled shape seen as the movement of a point: x, y, z only.
pub fn movement(shape: &[f64; 6]) -> V3 {
    [shape[0], shape[1], shape[2]]
}

/// `p` moved by `amp` times the movement of a shape.
pub fn displaced(p: V3, shape: &[f64; 6], amp: f64) -> V3 {
    let d = scale(movement(shape), amp);
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}
