//! Mass properties: mass, centre of mass and the inertia tensor of solids, added up over parts of
//! different materials, moved to any point, with principal moments and radii of gyration.
//!
//! Units: grams, millimetres, g mm2. The tensor is kept in its usual form: moments on the
//! diagonal and the products of inertia with their sign reversed off it. [`MassProps::products`]
//! gives the products themselves (the integral of x y dm).

use crate::{KernelError, Shape, ffi};

/// A symmetric 3 x 3 matrix.
pub type Tensor = [[f64; 3]; 3];

/// What a body weighs and how its mass is spread.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MassProps {
    /// Grams.
    pub mass: f64,
    /// Cubic millimetres.
    pub volume: f64,
    /// Centre of mass, mm.
    pub centre: [f64; 3],
    /// The inertia tensor about the centre of mass, axes parallel to the model's, g mm2.
    pub inertia: Tensor,
}

/// Principal moments (smallest first) and their axes, a right-handed set of unit vectors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Principal {
    pub moments: [f64; 3],
    pub axes: [[f64; 3]; 3],
}

/// The parallel axis term for a point mass at `d`: m (|d|2 E - d dT).
fn shift_term(mass: f64, d: [f64; 3]) -> Tensor {
    let square: f64 = d.iter().map(|x| x * x).sum();
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            let eye = if i == j { square } else { 0.0 };
            *cell = mass * (eye - d[i] * d[j]);
        }
    }
    out
}

fn add(a: &mut Tensor, b: &Tensor) {
    for (row, other) in a.iter_mut().zip(b) {
        for (x, y) in row.iter_mut().zip(other) {
            *x += y;
        }
    }
}

impl MassProps {
    /// The solids of a shape at one density in g/cm3. Faces and shells that bound no volume
    /// weigh nothing.
    pub fn of(shape: &Shape, density: f64) -> Result<MassProps, KernelError> {
        let numbers = ffi::solid_moments(shape.raw())?;
        let per_mm3 = density / 1000.0;
        let parts: Vec<MassProps> = numbers
            .as_chunks::<10>()
            .0
            .iter()
            .map(|n| {
                let k = per_mm3;
                MassProps {
                    mass: n[0] * k,
                    volume: n[0],
                    centre: [n[1], n[2], n[3]],
                    inertia: [
                        [n[4] * k, n[7] * k, n[8] * k],
                        [n[7] * k, n[5] * k, n[9] * k],
                        [n[8] * k, n[9] * k, n[6] * k],
                    ],
                }
            })
            .collect();
        Ok(MassProps::combine(&parts))
    }

    /// Several bodies taken as one.
    pub fn combine(parts: &[MassProps]) -> MassProps {
        let mass: f64 = parts.iter().map(|p| p.mass).sum();
        let volume: f64 = parts.iter().map(|p| p.volume).sum();
        let mut centre = [0.0; 3];
        // by mass; by volume when nothing weighs anything (a density of 0)
        let (total, by_mass) = if mass > 0.0 {
            (mass, true)
        } else {
            (volume, false)
        };
        if total > 0.0 {
            for p in parts {
                let w = if by_mass { p.mass } else { p.volume };
                for (c, x) in centre.iter_mut().zip(p.centre) {
                    *c += w * x / total;
                }
            }
        }
        let mut inertia = [[0.0; 3]; 3];
        for p in parts {
            add(&mut inertia, &p.inertia);
            let d = [0, 1, 2].map(|i| p.centre[i] - centre[i]);
            add(&mut inertia, &shift_term(p.mass, d));
        }
        MassProps {
            mass,
            volume,
            centre,
            inertia,
        }
    }

    /// The inertia tensor about another point, axes parallel to the model's.
    pub fn inertia_about(&self, point: [f64; 3]) -> Tensor {
        let mut out = self.inertia;
        let d = [0, 1, 2].map(|i| self.centre[i] - point[i]);
        add(&mut out, &shift_term(self.mass, d));
        out
    }

    /// The products of inertia (xy, xz, yz) of a tensor.
    pub fn products(tensor: &Tensor) -> [f64; 3] {
        [-tensor[0][1], -tensor[0][2], -tensor[1][2]]
    }

    /// Radius of gyration for a moment of inertia, mm.
    pub fn radius(&self, moment: f64) -> f64 {
        if self.mass > 0.0 {
            (moment.max(0.0) / self.mass).sqrt()
        } else {
            0.0
        }
    }

    /// Principal moments and axes about the centre of mass.
    pub fn principal(&self) -> Principal {
        principal(&self.inertia)
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The largest component of an axis positive.
fn oriented(mut v: [f64; 3]) -> [f64; 3] {
    let mut k = 0;
    for i in 1..3 {
        if v[i].abs() > v[k].abs() + 1e-9 {
            k = i;
        }
    }
    if v[k] < 0.0 {
        v = v.map(|x| -x);
    }
    v.map(|x| if x.abs() < 1e-9 { 0.0 } else { x })
}

/// The unit vector of the model axis that lies most along the plane across `n`, laid in it.
fn across(n: [f64; 3]) -> [f64; 3] {
    let mut k = 0;
    for i in 1..3 {
        if n[i].abs() < n[k].abs() - 1e-9 {
            k = i;
        }
    }
    let mut e = [0.0; 3];
    e[k] = 1.0;
    let along = dot(e, n);
    let v = [0, 1, 2].map(|i| e[i] - along * n[i]);
    let len = dot(v, v).sqrt();
    v.map(|x| x / len)
}

/// Eigenvalues and eigenvectors of a symmetric matrix by Jacobi rotations. Where two or three
/// moments are equal every axis in that plane (or in space) is principal: the model's own axes
/// are chosen then, as far as they lie in it.
pub fn principal(t: &Tensor) -> Principal {
    let mut a = *t;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let size = t.iter().flatten().fold(0.0_f64, |m, x| m.max(x.abs()));
    for _ in 0..60 {
        let mut done = true;
        for (p, q) in [(0usize, 1usize), (0, 2), (1, 2)] {
            if a[p][q].abs() <= size * 1e-15 {
                continue;
            }
            done = false;
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let s = if theta >= 0.0 { 1.0 } else { -1.0 };
            let tan = s / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (tan * tan + 1.0).sqrt();
            let s = tan * c;
            for row in a.iter_mut() {
                let (x, y) = (row[p], row[q]);
                row[p] = c * x - s * y;
                row[q] = s * x + c * y;
            }
            let (rp, rq) = (a[p], a[q]);
            for k in 0..3 {
                a[p][k] = c * rp[k] - s * rq[k];
                a[q][k] = s * rp[k] + c * rq[k];
            }
            for row in v.iter_mut() {
                let (x, y) = (row[p], row[q]);
                row[p] = c * x - s * y;
                row[q] = s * x + c * y;
            }
        }
        if done {
            break;
        }
    }
    let mut found: Vec<(f64, [f64; 3])> = (0..3)
        .map(|k| (a[k][k], [v[0][k], v[1][k], v[2][k]]))
        .collect();
    found.sort_by(|x, y| x.0.total_cmp(&y.0));
    let moments = [found[0].0, found[1].0, found[2].0];
    let same = |x: f64, y: f64| (x - y).abs() <= size * 1e-7;
    let (low, high) = (same(moments[0], moments[1]), same(moments[1], moments[2]));
    let axes = match (low, high) {
        (true, true) => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        (true, false) => {
            let n = oriented(found[2].1);
            let first = oriented(across(n));
            let second = cross(n, first);
            [first, second, n]
        }
        (false, true) => {
            let n = oriented(found[0].1);
            let second = oriented(across(n));
            let third = cross(n, second);
            [n, second, third]
        }
        (false, false) => {
            let first = oriented(found[0].1);
            let second = oriented(found[1].1);
            [first, second, cross(first, second)]
        }
    };
    let axes = axes.map(|v| v.map(|x| if x.abs() < 1e-9 { 0.0 } else { x }));
    Principal { moments, axes }
}
