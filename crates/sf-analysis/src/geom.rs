//! Small vector helpers, the principal axes of a closed triangle mesh and a right-handed frame
//! round an axis. Millimetres throughout.

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// `a` made one long, or None when it has no length to speak of.
pub fn unit(a: V3) -> Option<V3> {
    let l = norm(a);
    (l.is_finite() && l > 1e-300).then(|| scale(a, 1.0 / l))
}

/// A right-handed frame round the unit axis `a`: `u` and `v` across it with `u x v = a`. `u` is
/// the global Z made square to `a` when `a` is not close to Z, else the global X.
pub fn frame_round(a: V3) -> (V3, V3) {
    let helper = if a[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(sub(helper, scale(a, dot(helper, a)))).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(a, u);
    (u, v)
}

/// The eigenvalues (largest first) and unit eigenvectors of a symmetric 3 x 3 matrix, by Jacobi
/// rotations.
pub fn symmetric_eigen(m: [[f64; 3]; 3]) -> ([f64; 3], [V3; 3]) {
    let mut a = m;
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..60 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        let size = a[0][0].abs() + a[1][1].abs() + a[2][2].abs();
        if off <= 1e-15 * size.max(1e-300) {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-300 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            // a <- J^T a J with the rotation J in the (p, q) plane
            for row in &mut a {
                let (akp, akq) = (row[p], row[q]);
                row[p] = c * akp - s * akq;
                row[q] = s * akp + c * akq;
            }
            let (rp, rq) = (a[p], a[q]);
            for k in 0..3 {
                a[p][k] = c * rp[k] - s * rq[k];
                a[q][k] = s * rp[k] + c * rq[k];
            }
            for row in &mut v {
                let (vp, vq) = (row[p], row[q]);
                row[p] = c * vp - s * vq;
                row[q] = s * vp + c * vq;
            }
        }
    }
    let mut order = [0usize, 1, 2];
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]));
    let values = order.map(|i| a[i][i]);
    let vectors = order.map(|i| [v[0][i], v[1][i], v[2][i]]);
    (values, vectors)
}

/// Volume, centroid and the covariance of position (`integral (x - c)(x - c)^T dV / V`) of a
/// closed triangle mesh wound outwards, by the divergence theorem (a tetrahedron from the origin
/// to each triangle). None for a mesh with no volume.
pub fn volume_moments(tris: &[[V3; 3]]) -> Option<(f64, V3, [[f64; 3]; 3])> {
    // shift to a point near the mesh, for round-off
    let o = tris.first()?[0];
    let mut vol = 0.0;
    let mut first = [0.0; 3];
    let mut second = [[0.0; 3]; 3];
    for t in tris {
        let [a, b, c] = t.map(|p| sub(p, o));
        let v = dot(a, cross(b, c)) / 6.0;
        vol += v;
        for i in 0..3 {
            first[i] += v * (a[i] + b[i] + c[i]) / 4.0;
        }
        // integral of x_i x_j over the tetrahedron (0, a, b, c)
        for i in 0..3 {
            for j in 0..3 {
                let sum = a[i] + b[i] + c[i];
                let sumj = a[j] + b[j] + c[j];
                second[i][j] += v / 20.0 * (a[i] * a[j] + b[i] * b[j] + c[i] * c[j] + sum * sumj);
            }
        }
    }
    if !(vol.is_finite() && vol.abs() > 1e-12) {
        return None;
    }
    let cen = scale(first, 1.0 / vol);
    let mut cov = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            cov[i][j] = second[i][j] / vol - cen[i] * cen[j];
        }
    }
    Some((vol, add(cen, o), cov))
}

/// The long axis of a closed mesh: the direction its volume is spread furthest along (the
/// eigenvector of the largest eigenvalue of the covariance), and the volume and centroid.
pub fn long_axis(tris: &[[V3; 3]]) -> Option<(V3, f64, V3)> {
    let (vol, cen, cov) = volume_moments(tris)?;
    let (_, vecs) = symmetric_eigen(cov);
    Some((unit(vecs[0])?, vol, cen))
}

/// Parts are mostly drawn square to the axes: an axis within `deg` degrees of X, Y or Z is
/// taken as that axis (keeping its sense). A stepped or one-sided beam has its volume's long
/// axis tilted a little off its length, which would cut the ends into slivers.
pub fn snap_axis(a: V3, deg: f64) -> V3 {
    let c = deg.to_radians().cos();
    for k in 0..3 {
        if a[k].abs() >= c {
            let mut g = [0.0; 3];
            g[k] = a[k].signum();
            return g;
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eigen_of_a_rotated_diagonal_matrix() {
        // R diag(5, 2, 1) R^T with R a rotation of 30 degrees about z
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let r = [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]];
        let d = [5.0, 2.0, 1.0];
        let mut m = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] = (0..3).map(|k| r[i][k] * d[k] * r[j][k]).sum();
            }
        }
        let (vals, vecs) = symmetric_eigen(m);
        for k in 0..3 {
            assert!((vals[k] - d[k]).abs() < 1e-12, "{vals:?}");
        }
        assert!((dot(vecs[0], [c, s, 0.0]).abs() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn an_axis_near_x_is_x_and_one_far_off_is_kept() {
        let a = unit([1.0, 0.0, -0.0367]).unwrap();
        assert_eq!(snap_axis(a, 5.0), [1.0, 0.0, 0.0]);
        assert_eq!(snap_axis(scale(a, -1.0), 5.0), [-1.0, 0.0, 0.0]);
        let b = unit([1.0, 0.0, 0.2]).unwrap();
        assert_eq!(snap_axis(b, 5.0), b);
    }

    #[test]
    fn frame_is_right_handed() {
        for a in [
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            unit([1.0, 2.0, 3.0]).unwrap(),
        ] {
            let (u, v) = frame_round(a);
            assert!(norm(sub(cross(u, v), a)) < 1e-12);
            assert!(dot(u, a).abs() < 1e-12);
        }
    }
}
