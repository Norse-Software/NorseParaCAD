//! Damped least squares: Levenberg-Marquardt on a vector of residuals.
//!
//! A sketch poses this question: here is a vector of residuals that should all
//! be zero, and here is where we are now; find the nearest state that makes
//! them so. The Jacobian is numeric on purpose: hand-written derivatives for
//! every constraint would be faster, but they are also the classic place for a
//! solver to go quietly wrong, and these systems are small.
//!
//! This follows the old app's solver step for step (the same finite-difference
//! size, damping schedule, step limit and restarts), so both reach the same
//! answer from the same start.

use nalgebra::{DMatrix, DVector};

/// How far a single step may move the state, at least. Without a limit a
/// degenerate system can throw the geometry to infinity on the first iteration.
const STEP_LIMIT_FLOOR: f64 = 10.0;

pub type Residuals<'a> = &'a dyn Fn(&[f64]) -> Vec<f64>;

/// Forward-difference Jacobian of `f` at `x`, given `f(x) == r0`.
pub fn jacobian(f: Residuals<'_>, x: &[f64], r0: &[f64]) -> DMatrix<f64> {
    let (n, m) = (x.len(), r0.len());
    let mut j = DMatrix::zeros(m, n);
    for i in 0..n {
        let h = 1e-6 * 1.0_f64.max(x[i].abs());
        let mut xp = x.to_vec();
        xp[i] += h;
        let rp = f(&xp);
        if rp.len() != m {
            continue;
        }
        for k in 0..m {
            j[(k, i)] = (rp[k] - r0[k]) / h;
        }
    }
    j
}

fn sum_squares(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

/// Singular value decompositions are given a limit on their iterations: with a
/// NaN or infinity in the matrix the unlimited version never returns.
const SVD_ITERATIONS: usize = 10_000;

fn finite(values: impl IntoIterator<Item = f64>) -> bool {
    values.into_iter().all(f64::is_finite)
}

/// Whether every entry of a matrix is an ordinary number.
pub(crate) fn matrix_is_finite(m: &DMatrix<f64>) -> bool {
    finite(m.iter().copied())
}

/// Solve `(JtJ + lam I) step = -Jtr`; if that is singular, the least-squares
/// answer of the same system.
fn damped_step(jtj: &DMatrix<f64>, jtr: &DVector<f64>, lam: f64) -> DVector<f64> {
    let n = jtj.nrows();
    let a = jtj + DMatrix::identity(n, n) * lam;
    let b = -jtr;
    if let Some(step) = a.clone().lu().solve(&b) {
        return step;
    }
    if !matrix_is_finite(&a) {
        return DVector::zeros(n);
    }
    let Some(svd) = nalgebra::SVD::try_new(a, true, true, f64::EPSILON, SVD_ITERATIONS) else {
        return DVector::zeros(n);
    };
    let cutoff = svd.singular_values.iter().copied().fold(0.0, f64::max) * 1e-15;
    svd.solve(&b, cutoff).unwrap_or_else(|_| DVector::zeros(n))
}

/// Levenberg-Marquardt least squares on the residual function `f`.
pub fn minimise(f: Residuals<'_>, x0: Vec<f64>, max_iter: usize) -> Vec<f64> {
    let mut x = x0;
    let mut r = f(&x);
    if r.is_empty() || !finite(r.iter().copied()) {
        return x;
    }
    let n = x.len();
    let mut err = sum_squares(&r);
    let mut spent = 0;

    // LM gives up a solve by letting its damping run away, and hands back a
    // point where every step it can still take is microscopic: short of the
    // answer rather than at it. Resetting the damping and carrying on from the
    // same point is usually all that is needed, so the descent gets a few
    // fresh starts. They share one budget of iterations.
    for _attempt in 0..5 {
        let mut lam = 1e-3;
        let started = err;
        let mut stalled = false;

        while spent < max_iter && !stalled {
            spent += 1;
            if (err / r.len() as f64).sqrt() < 1e-12 {
                return x;
            }
            let j = jacobian(f, &x, &r);
            if !matrix_is_finite(&j) {
                break;
            }
            let jtj = j.transpose() * &j;
            let jtr = j.transpose() * DVector::from_column_slice(&r);

            stalled = true;
            for _try in 0..8 {
                let mut step = damped_step(&jtj, &jtr, lam);
                let norm = step.norm();
                let xnorm = DVector::from_column_slice(&x).norm();
                let limit = STEP_LIMIT_FLOOR.max(0.5 * xnorm + STEP_LIMIT_FLOOR);
                if norm > limit {
                    step *= limit / norm;
                }
                let xn: Vec<f64> = x.iter().zip(step.iter()).map(|(a, b)| a + b).collect();
                let rn = f(&xn);
                let en = sum_squares(&rn);
                if en < err {
                    x = xn;
                    r = rn;
                    err = en;
                    lam = (lam * 0.4).max(1e-9);
                    stalled = false;
                    break;
                }
                lam *= 6.0;
            }
        }
        let _ = n;
        if spent >= max_iter || err >= started {
            break;
        }
    }
    x
}

/// Singular values of `j`, largest first.
pub(crate) fn singular_values(j: &DMatrix<f64>) -> Vec<f64> {
    if j.is_empty() {
        return vec![];
    }
    let mut s: Vec<f64> = j
        .clone()
        .svd(false, false)
        .singular_values
        .iter()
        .copied()
        .collect();
    s.sort_by(|a, b| b.total_cmp(a));
    s
}

/// The rank of `j`: how many singular values lie above `tol` (an absolute
/// threshold, as the old app used for sketches).
pub(crate) fn rank(j: &DMatrix<f64>, tol: f64) -> usize {
    singular_values(j).iter().filter(|&&s| s > tol).count()
}

/// The directions `j` leaves free: the rows of V^T past the rank, as an n x n
/// padded problem so a short, wide Jacobian still has all n of them.
pub(crate) fn null_basis(j: &DMatrix<f64>, n: usize, rank: usize) -> Vec<Vec<f64>> {
    let mut padded = DMatrix::zeros(j.nrows().max(n), n);
    padded.view_mut((0, 0), (j.nrows(), n)).copy_from(j);
    let Some(svd) = nalgebra::SVD::try_new(padded, false, true, f64::EPSILON, SVD_ITERATIONS)
    else {
        return vec![];
    };
    let Some(v_t) = svd.v_t.as_ref() else {
        return vec![];
    };
    let mut order: Vec<usize> = (0..svd.singular_values.len()).collect();
    order.sort_by(|&a, &b| svd.singular_values[b].total_cmp(&svd.singular_values[a]));
    order
        .iter()
        .skip(rank)
        .map(|&row| (0..n).map(|c| v_t[(row, c)]).collect())
        .collect()
}

/// How many ways a system can still move, from the rank of its Jacobian, for `n` unknowns.
///
/// The threshold is relative to the largest singular value rather than absolute. A
/// finite-difference Jacobian carries roughly the square root of machine epsilon in error,
/// so a genuinely free direction shows up as a singular value near 1e-6, not near zero: an
/// absolute cut-off would count it as rank and report a free assembly as fully constrained.
pub fn degrees_of_freedom(j: &DMatrix<f64>, n: usize) -> usize {
    if j.is_empty() {
        return n;
    }
    let s = singular_values(j);
    let Some(&largest) = s.first() else {
        return n;
    };
    let rank = s.iter().filter(|&&v| v > largest * 1e-6).count();
    n.saturating_sub(rank)
}
