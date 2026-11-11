//! Isotropic linear elastic material and the element matrices of T4 and T10 tetrahedra.
//!
//! Stress and strain are in Voigt order `[xx, yy, zz, xy, yz, zx]`, with engineering shear
//! strains (`gamma_xy = du/dy + dv/dx`). Natural coordinates are `xi1 = L1`, `xi2 = L2`,
//! `xi3 = L3` with the barycentric coordinates `L0..L3` of corners 0..3 (`L0 = 1 - xi1 - xi2 -
//! xi3`). Shape functions: T4 `N_i = L_i`; T10 corners `N_i = L_i (2 L_i - 1)`, midside node of
//! edge `ij` `N = 4 L_i L_j`.

use crate::mesh::{Point, TET_EDGES, TetKind};

/// Barycentric coordinate of the lone corner of the 4-point rule.
pub const GAUSS_A: f64 = 0.585_410_196_624_968_5;
/// Barycentric coordinate of the other three corners of the 4-point rule.
pub const GAUSS_B: f64 = 0.138_196_601_125_010_5;
/// Weight of each point of the 4-point rule (the reference tetrahedron has volume 1/6).
pub const GAUSS_W: f64 = 1.0 / 24.0;

/// An isotropic linear elastic material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Young's modulus E (for example MPa with mm and N).
    pub youngs_modulus: f64,
    /// Poisson's ratio nu.
    pub poisson: f64,
}

/// A material constant that cannot be used.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("bad material: {0}")]
pub struct MaterialError(pub String);

impl Material {
    /// A material, checked: E > 0 and -1 < nu < 0.5.
    pub fn new(youngs_modulus: f64, poisson: f64) -> Result<Material, MaterialError> {
        if !(youngs_modulus > 0.0 && youngs_modulus.is_finite()) {
            return Err(MaterialError(format!("Young's modulus {youngs_modulus}")));
        }
        if !(poisson > -1.0 && poisson < 0.5) {
            return Err(MaterialError(format!(
                "Poisson's ratio {poisson} (must be above -1 and below 0.5)"
            )));
        }
        Ok(Material {
            youngs_modulus,
            poisson,
        })
    }

    /// Shear modulus `G = E / (2 (1 + nu))`.
    pub fn shear_modulus(&self) -> f64 {
        self.youngs_modulus / (2.0 * (1.0 + self.poisson))
    }

    /// Lame's first parameter `lambda = E nu / ((1 + nu) (1 - 2 nu))`.
    pub fn lame_lambda(&self) -> f64 {
        let (e, nu) = (self.youngs_modulus, self.poisson);
        e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu))
    }

    /// The elasticity matrix `D` with `sigma = D eps` (Voigt order, engineering shear strain).
    pub fn d_matrix(&self) -> [[f64; 6]; 6] {
        let l = self.lame_lambda();
        let g = self.shear_modulus();
        let mut d = [[0.0; 6]; 6];
        for (i, row) in d.iter_mut().enumerate().take(3) {
            for (j, v) in row.iter_mut().enumerate().take(3) {
                *v = if i == j { l + 2.0 * g } else { l };
            }
        }
        for (i, row) in d.iter_mut().enumerate().skip(3) {
            row[i] = g;
        }
        d
    }
}

/// A stress state in Voigt order `[xx, yy, zz, xy, yz, zx]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stress(pub [f64; 6]);

impl Stress {
    /// Von Mises equivalent stress:
    /// `sqrt(((sx - sy)^2 + (sy - sz)^2 + (sz - sx)^2) / 2 + 3 (txy^2 + tyz^2 + tzx^2))`.
    pub fn von_mises(&self) -> f64 {
        let [sx, sy, sz, txy, tyz, tzx] = self.0;
        (0.5 * ((sx - sy).powi(2) + (sy - sz).powi(2) + (sz - sx).powi(2))
            + 3.0 * (txy * txy + tyz * tyz + tzx * tzx))
            .sqrt()
    }
}

/// The integration points of an element kind: barycentric coordinates and weight (on the
/// reference tetrahedron of volume 1/6). T4: the centroid (its integrand is constant). T10: the
/// 4-point rule, exact for polynomials of degree 2 (the stiffness integrand of a straight-sided
/// T10).
pub fn integration_points(kind: TetKind) -> Vec<([f64; 4], f64)> {
    match kind {
        TetKind::T4 => vec![([0.25; 4], 1.0 / 6.0)],
        TetKind::T10 => (0..4)
            .map(|k| {
                let mut l = [GAUSS_B; 4];
                l[k] = GAUSS_A;
                (l, GAUSS_W)
            })
            .collect(),
    }
}

/// The barycentric coordinates of the nodes of an element kind.
pub fn node_coordinates(kind: TetKind) -> Vec<[f64; 4]> {
    let mut v: Vec<[f64; 4]> = (0..4)
        .map(|i| {
            let mut l = [0.0; 4];
            l[i] = 1.0;
            l
        })
        .collect();
    if kind == TetKind::T10 {
        for [i, j] in TET_EDGES {
            let mut l = [0.0; 4];
            l[i] = 0.5;
            l[j] = 0.5;
            v.push(l);
        }
    }
    v
}

/// Shape function values at barycentric coordinates `l`.
pub fn shape_values(kind: TetKind, l: [f64; 4]) -> Vec<f64> {
    match kind {
        TetKind::T4 => l.to_vec(),
        TetKind::T10 => {
            let mut n: Vec<f64> = (0..4).map(|i| l[i] * (2.0 * l[i] - 1.0)).collect();
            for [i, j] in TET_EDGES {
                n.push(4.0 * l[i] * l[j]);
            }
            n
        }
    }
}

/// Derivatives of the shape functions with respect to the natural coordinates `xi1..xi3`.
fn shape_natural_derivatives(kind: TetKind, l: [f64; 4]) -> Vec<[f64; 3]> {
    // dN/dL for each node, then dN/dxi_k = dN/dL_k - dN/dL_0 (L_0 = 1 - xi1 - xi2 - xi3).
    let dl: Vec<[f64; 4]> = match kind {
        TetKind::T4 => (0..4)
            .map(|i| {
                let mut d = [0.0; 4];
                d[i] = 1.0;
                d
            })
            .collect(),
        TetKind::T10 => {
            let mut v: Vec<[f64; 4]> = (0..4)
                .map(|i| {
                    let mut d = [0.0; 4];
                    d[i] = 4.0 * l[i] - 1.0;
                    d
                })
                .collect();
            for [i, j] in TET_EDGES {
                let mut d = [0.0; 4];
                d[i] = 4.0 * l[j];
                d[j] = 4.0 * l[i];
                v.push(d);
            }
            v
        }
    };
    dl.iter()
        .map(|d| [d[1] - d[0], d[2] - d[0], d[3] - d[0]])
        .collect()
}

/// A tetrahedron that is flat or turned inside out at an integration point.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[error("element is inverted or flat (Jacobian determinant {det})")]
pub struct InvertedElement {
    /// The Jacobian determinant found (6 times the volume for a straight-sided tetrahedron).
    pub det: f64,
}

/// Global shape function gradients and the Jacobian determinant at barycentric point `l`.
pub fn shape_gradients(
    kind: TetKind,
    points: &[Point],
    l: [f64; 4],
) -> Result<(Vec<Point>, f64), InvertedElement> {
    let dn = shape_natural_derivatives(kind, l);
    // J[k][d] = d x_d / d xi_k
    let mut j = [[0.0; 3]; 3];
    for (g, p) in dn.iter().zip(points) {
        for k in 0..3 {
            for d in 0..3 {
                j[k][d] += g[k] * p[d];
            }
        }
    }
    let det = j[0][0] * (j[1][1] * j[2][2] - j[1][2] * j[2][1])
        - j[0][1] * (j[1][0] * j[2][2] - j[1][2] * j[2][0])
        + j[0][2] * (j[1][0] * j[2][1] - j[1][1] * j[2][0]);
    if det.is_nan() || det <= 0.0 {
        return Err(InvertedElement { det });
    }
    // inverse by cofactors: inv[d][k]
    let inv = [
        [
            (j[1][1] * j[2][2] - j[1][2] * j[2][1]) / det,
            (j[0][2] * j[2][1] - j[0][1] * j[2][2]) / det,
            (j[0][1] * j[1][2] - j[0][2] * j[1][1]) / det,
        ],
        [
            (j[1][2] * j[2][0] - j[1][0] * j[2][2]) / det,
            (j[0][0] * j[2][2] - j[0][2] * j[2][0]) / det,
            (j[0][2] * j[1][0] - j[0][0] * j[1][2]) / det,
        ],
        [
            (j[1][0] * j[2][1] - j[1][1] * j[2][0]) / det,
            (j[0][1] * j[2][0] - j[0][0] * j[2][1]) / det,
            (j[0][0] * j[1][1] - j[0][1] * j[1][0]) / det,
        ],
    ];
    // dN/dx_d = sum_k inv[d][k] dN/dxi_k
    let grads = dn
        .iter()
        .map(|g| {
            let mut out = [0.0; 3];
            for (d, o) in out.iter_mut().enumerate() {
                *o = inv[d][0] * g[0] + inv[d][1] * g[1] + inv[d][2] * g[2];
            }
            out
        })
        .collect();
    Ok((grads, det))
}

/// The strain-displacement matrix `B` (6 rows, 3 columns per node) from shape gradients.
pub fn b_matrix(grads: &[Point]) -> Vec<[f64; 6]> {
    // stored by column: column 3a + c is the strain from a unit displacement of node a in c
    let mut cols = Vec::with_capacity(grads.len() * 3);
    for g in grads {
        let [gx, gy, gz] = *g;
        cols.push([gx, 0.0, 0.0, gy, 0.0, gz]);
        cols.push([0.0, gy, 0.0, gx, gz, 0.0]);
        cols.push([0.0, 0.0, gz, 0.0, gy, gx]);
    }
    cols
}

/// The element stiffness matrix `K = sum_g w_g B^T D B det J_g`, row-major, `3n x 3n`.
pub fn stiffness(
    kind: TetKind,
    points: &[Point],
    material: &Material,
) -> Result<Vec<f64>, InvertedElement> {
    let d = material.d_matrix();
    let m = 3 * kind.nodes_per_tet();
    let mut k = vec![0.0; m * m];
    for (l, w) in integration_points(kind) {
        let (grads, det) = shape_gradients(kind, points, l)?;
        let b = b_matrix(&grads);
        let db: Vec<[f64; 6]> = b
            .iter()
            .map(|col| {
                let mut out = [0.0; 6];
                for (r, o) in out.iter_mut().enumerate() {
                    *o = (0..6).map(|s| d[r][s] * col[s]).sum();
                }
                out
            })
            .collect();
        let f = w * det;
        for i in 0..m {
            for j in 0..m {
                let v: f64 = (0..6).map(|r| b[i][r] * db[j][r]).sum();
                k[i * m + j] += f * v;
            }
        }
    }
    Ok(k)
}

/// Stress `D B u` at barycentric point `l` for the element displacements `u` (3 per node).
pub fn stress_at(
    kind: TetKind,
    points: &[Point],
    material: &Material,
    u: &[f64],
    l: [f64; 4],
) -> Result<Stress, InvertedElement> {
    let (grads, _) = shape_gradients(kind, points, l)?;
    let b = b_matrix(&grads);
    let mut eps = [0.0; 6];
    for (col, ui) in b.iter().zip(u) {
        for r in 0..6 {
            eps[r] += col[r] * ui;
        }
    }
    let d = material.d_matrix();
    let mut s = [0.0; 6];
    for (r, v) in s.iter_mut().enumerate() {
        *v = (0..6).map(|c| d[r][c] * eps[c]).sum();
    }
    Ok(Stress(s))
}

/// `integral N_i dV` for each node of the element (the consistent nodal share of a uniform body
/// force per unit volume). T4: `V/4` each; straight-sided T10: `-V/20` at corners, `V/5` at
/// midside nodes.
pub fn volume_shares(kind: TetKind, points: &[Point]) -> Result<Vec<f64>, InvertedElement> {
    // the 4-point rule integrates the quadratic T10 shape functions exactly (and T4's linear ones)
    let mut out = vec![0.0; kind.nodes_per_tet()];
    for (l, w) in integration_points(TetKind::T10) {
        let (_, det) = shape_gradients(kind, points, l)?;
        for (o, n) in out.iter_mut().zip(shape_values(kind, l)) {
            *o += w * det * n;
        }
    }
    Ok(out)
}

/// The consistent nodal shares of a uniform traction on a flat triangular face, as fractions of
/// its area: linear triangle 1/3 at each corner; 6-node triangle 0 at the corners and 1/3 at
/// each midside node.
pub fn face_weights(kind: TetKind) -> &'static [f64] {
    const T3: [f64; 3] = [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0];
    const T6: [f64; 6] = [0.0, 0.0, 0.0, 1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0];
    match kind {
        TetKind::T4 => &T3,
        TetKind::T10 => &T6,
    }
}
