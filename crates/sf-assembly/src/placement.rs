//! Where a component sits: a translation, and a rotation about its own origin held as a
//! rotation vector (an axis scaled by the angle in radians).
//!
//! Euler angles would gimbal-lock exactly where assemblies live (flat on a face), and a
//! quaternion needs a normalisation the solver would have to carry. A rotation vector
//! has neither problem; its one awkwardness, the wrap at a half turn, is tidied by
//! [`shorten`].

use serde_json::{Map, Value, json};

pub type V3 = [f64; 3];
pub type M3 = [[f64; 3]; 3];

/// The product of two 3 x 3 matrices.
pub fn mul(a: &M3, b: &M3) -> M3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// A matrix applied to a vector.
pub fn apply(m: &M3, v: V3) -> V3 {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

/// Rodrigues' formula: a rotation vector to a 3 x 3 matrix. Near the identity the series
/// is used, which stays well behaved where the closed form divides by zero.
pub fn rotation_matrix(w: V3) -> M3 {
    let [wx, wy, wz] = w;
    let theta = (wx * wx + wy * wy + wz * wz).sqrt();
    let k: M3 = [[0.0, -wz, wy], [wz, 0.0, -wx], [-wy, wx, 0.0]];
    let kk = mul(&k, &k);
    let (a, b) = if theta < 1e-9 {
        (1.0, 0.5)
    } else {
        (theta.sin() / theta, (1.0 - theta.cos()) / (theta * theta))
    };
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let eye = if i == j { 1.0 } else { 0.0 };
            out[i][j] = eye + a * k[i][j] + b * kk[i][j];
        }
    }
    out
}

/// The inverse of [`rotation_matrix`], for a well-formed rotation.
pub fn rotation_vector(m: &M3) -> V3 {
    let trace = ((m[0][0] + m[1][1] + m[2][2] - 1.0) * 0.5).clamp(-1.0, 1.0);
    let theta = trace.acos();
    if theta < 1e-9 {
        return [0.0; 3];
    }
    if (std::f64::consts::PI - theta).abs() < 1e-6 {
        // a half turn: the antisymmetric part vanishes, so take the axis from the largest
        // diagonal of (R + I) instead
        let d = [m[0][0] + 1.0, m[1][1] + 1.0, m[2][2] + 1.0];
        let mut i = 0;
        for k in 1..3 {
            if d[k] > d[i] {
                i = k;
            }
        }
        let column: V3 = [0, 1, 2].map(|r| m[r][i] + if r == i { 1.0 } else { 0.0 });
        let scale = (d[i].max(1e-12) * 2.0).sqrt();
        let axis = column.map(|c| c / scale);
        let norm = axis.iter().map(|c| c * c).sum::<f64>().sqrt();
        let norm = if norm == 0.0 { 1.0 } else { norm };
        return axis.map(|c| c / norm * theta);
    }
    let scale = theta / (2.0 * theta.sin());
    [
        (m[2][1] - m[1][2]) * scale,
        (m[0][2] - m[2][0]) * scale,
        (m[1][0] - m[0][1]) * scale,
    ]
}

/// Bring a rotation vector back to the shortest equivalent turn.
pub fn shorten(w: V3) -> V3 {
    let theta = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
    if theta <= std::f64::consts::PI || theta < 1e-9 {
        return w;
    }
    let turns = ((theta + std::f64::consts::PI) / (2.0 * std::f64::consts::PI)).floor();
    let scale = (theta - turns * 2.0 * std::f64::consts::PI) / theta;
    w.map(|c| c * scale)
}

/// Rotation vector of `R(outer) * R(inner)`.
pub fn compose(outer: V3, inner: V3) -> V3 {
    shorten(rotation_vector(&mul(
        &rotation_matrix(outer),
        &rotation_matrix(inner),
    )))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    pub position: V3,
    pub rotation: V3,
    /// Keys of the file this version does not know, kept for writing back.
    pub extra: Map<String, Value>,
}

impl Default for Placement {
    fn default() -> Self {
        Placement::new([0.0; 3], [0.0; 3])
    }
}

fn triple(v: Option<&Value>, default: V3) -> V3 {
    let Some(a) = v.and_then(Value::as_array) else {
        return default;
    };
    // the old reader took what was there as a list of numbers and used the first
    // three; missing ones are not made up
    let mut out = default;
    for (slot, x) in out.iter_mut().zip(a) {
        *slot = x.as_f64().unwrap_or(0.0);
    }
    out
}

impl Placement {
    pub fn new(position: V3, rotation: V3) -> Placement {
        Placement {
            position,
            rotation,
            extra: Map::new(),
        }
    }

    pub fn matrix(&self) -> M3 {
        rotation_matrix(self.rotation)
    }

    pub fn apply_point(&self, p: V3) -> V3 {
        let r = apply(&self.matrix(), p);
        [0, 1, 2].map(|i| r[i] + self.position[i])
    }

    pub fn apply_direction(&self, d: V3) -> V3 {
        apply(&self.matrix(), d)
    }

    pub fn translated(&self, delta: V3) -> Placement {
        Placement {
            position: [0, 1, 2].map(|i| self.position[i] + delta[i]),
            rotation: self.rotation,
            extra: self.extra.clone(),
        }
    }

    /// Turn by `w` about a world point (the placement's own position when `None`),
    /// keeping the body rigid.
    pub fn rotated(&self, w: V3, centre: Option<V3>) -> Placement {
        let r = rotation_matrix(w);
        let pivot = centre.unwrap_or(self.position);
        let offset = [0, 1, 2].map(|i| self.position[i] - pivot[i]);
        let turned = apply(&r, offset);
        Placement {
            position: [0, 1, 2].map(|i| turned[i] + pivot[i]),
            rotation: compose(w, self.rotation),
            extra: self.extra.clone(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("position".into(), json!(self.position));
        m.insert("rotation".into(), json!(self.rotation));
        for (k, v) in &self.extra {
            m.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Placement {
        let mut extra = Map::new();
        if let Some(o) = v.as_object() {
            for (k, x) in o {
                if k != "position" && k != "rotation" {
                    extra.insert(k.clone(), x.clone());
                }
            }
        }
        Placement {
            position: triple(v.get("position"), [0.0; 3]),
            rotation: triple(v.get("rotation"), [0.0; 3]),
            extra,
        }
    }
}
