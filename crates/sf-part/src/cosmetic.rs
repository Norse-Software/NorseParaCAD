//! Cosmetic threads: a thread that is noted, not cut. A tapped hole or a thread feature that is
//! not modelled leaves the plain cylinder in the part and says, in its build report, where the
//! thread lies: its axis, its two ends, the radius of the face and the radius a drawing draws
//! the thin line at (the major diameter for a thread in a hole, the minor one on a shaft). The 3D
//! view draws it as thin rings and lines over the face, a drawing as the usual thin lines and the
//! three-quarter circle. No helix is made.

use serde_json::{Value, json};

/// The key of a feature's build report that holds its cosmetic threads.
pub const REPORT_KEY: &str = "cosmetic_threads";

/// One cosmetic thread, in model millimetres.
#[derive(Debug, Clone, PartialEq)]
pub struct CosmeticThread {
    /// The thread of the tables, as written (`M8`, `1/4-20 UNC`).
    pub designation: String,
    /// Where the thread starts, on the axis (at the face's end the thread runs in from).
    pub start: [f64; 3],
    /// The unit direction of the axis, from `start` along the thread.
    pub axis: [f64; 3],
    /// How far the thread runs from `start`.
    pub length: f64,
    /// The radius of the round face it is on: the drilled hole, or the shaft.
    pub face_radius: f64,
    /// The radius of the thin thread line: half the major diameter in a hole, half the minor one
    /// on a shaft.
    pub line_radius: f64,
    /// In a hole (internal) or on a shaft (external).
    pub internal: bool,
    pub pitch: f64,
    pub left_hand: bool,
    pub starts: u32,
}

fn v3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        v.map(|c| c / n)
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl CosmeticThread {
    /// The callout a drawing or the view writes: the designation, then `LH` for a left-hand
    /// thread and the number of starts when there is more than one.
    pub fn callout(&self) -> String {
        let mut s = self.designation.clone();
        if self.starts > 1 {
            s.push_str(&format!(" ({} starts)", self.starts));
        }
        if self.left_hand {
            s.push_str(" LH");
        }
        s
    }

    /// The other end of the thread, on the axis.
    pub fn end(&self) -> [f64; 3] {
        [0, 1, 2].map(|i| self.start[i] + self.axis[i] * self.length)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "designation": self.designation,
            "callout": self.callout(),
            "start": self.start,
            "axis": self.axis,
            "length": self.length,
            "face_radius": self.face_radius,
            "line_radius": self.line_radius,
            "internal": self.internal,
            "pitch": self.pitch,
            "left_hand": self.left_hand,
            "starts": self.starts,
        })
    }

    pub fn from_json(v: &Value) -> Option<CosmeticThread> {
        Some(CosmeticThread {
            designation: v["designation"].as_str().unwrap_or("").to_owned(),
            start: v3(&v["start"])?,
            axis: unit(v3(&v["axis"])?),
            length: v["length"].as_f64()?,
            face_radius: v["face_radius"].as_f64()?,
            line_radius: v["line_radius"].as_f64()?,
            internal: v["internal"].as_bool().unwrap_or(false),
            pitch: v["pitch"].as_f64().unwrap_or(0.0),
            left_hand: v["left_hand"].as_bool().unwrap_or(false),
            starts: v["starts"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(1),
        })
    }

    /// Two unit directions square to the axis and to each other.
    pub fn across(&self) -> ([f64; 3], [f64; 3]) {
        let a = self.axis;
        let pick = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = unit(cross(a, pick));
        let v = cross(a, u);
        (u, v)
    }

    /// A ring of the thread line square to the axis, `t` along it, as `n` + 1 points (closed).
    pub fn ring(&self, t: f64, n: usize) -> Vec<[f64; 3]> {
        let (u, v) = self.across();
        let r = self.line_radius;
        (0..=n)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / n as f64;
                let (c, s) = (a.cos() * r, a.sin() * r);
                [0, 1, 2].map(|i| self.start[i] + self.axis[i] * t + u[i] * c + v[i] * s)
            })
            .collect()
    }

    /// What the 3D view draws: a ring of the thread line at both ends, rings between them about a
    /// pitch apart (at most `MAX_RINGS` in all) and four lines along the thread.
    pub fn lines_3d(&self) -> Vec<Vec<[f64; 3]>> {
        const MAX_RINGS: usize = 24;
        const PER_RING: usize = 48;
        let mut out = Vec::new();
        let step = if self.pitch > 0.0 {
            self.pitch.max(self.length / (MAX_RINGS - 1) as f64)
        } else {
            self.length
        };
        let count = if step > 0.0 {
            ((self.length / step).floor() as usize).min(MAX_RINGS - 1)
        } else {
            0
        };
        for k in 0..=count {
            out.push(self.ring(k as f64 * step, PER_RING));
        }
        if (count as f64 * step - self.length).abs() > 1e-6 {
            out.push(self.ring(self.length, PER_RING));
        }
        let (u, v) = self.across();
        let r = self.line_radius;
        for (a, b) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            let side = [0, 1, 2].map(|i| (u[i] * a + v[i] * b) * r);
            let p = [0, 1, 2].map(|i| self.start[i] + side[i]);
            let q = [0, 1, 2].map(|i| self.end()[i] + side[i]);
            out.push(vec![p, q]);
        }
        out
    }
}

/// The cosmetic threads one feature's build report holds.
pub fn of_report(report: &Value) -> Vec<CosmeticThread> {
    report[REPORT_KEY]
        .as_array()
        .map(|l| l.iter().filter_map(CosmeticThread::from_json).collect())
        .unwrap_or_default()
}

/// The cosmetic threads of a rebuilt part, with the id of the feature that noted each.
pub fn of_rebuilt(r: &crate::Rebuilt) -> Vec<(i64, CosmeticThread)> {
    r.reports
        .iter()
        .flat_map(|(id, rep)| of_report(rep).into_iter().map(move |t| (*id, t)))
        .collect()
}

/// Whether a part's model has a feature that can note a cosmetic thread (a thread, or a hole
/// made for a thread), so a caller can skip a rebuild that would find none.
pub fn may_have(model: &serde_json::Map<String, Value>) -> bool {
    model
        .get("features")
        .and_then(Value::as_array)
        .is_some_and(|l| {
            l.iter().any(|f| {
                let kind = f["type"].as_str().unwrap_or("");
                f["suppressed"] != json!(true)
                    && (kind == "thread"
                        || (kind == "hole"
                            && f["purpose"] == json!("tapped")
                            && !f["standard"].as_str().unwrap_or("").trim().is_empty()))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CosmeticThread {
        CosmeticThread {
            designation: "M8".into(),
            start: [1.0, 2.0, 3.0],
            axis: [0.0, 0.0, -1.0],
            length: 10.0,
            face_radius: 3.4,
            line_radius: 4.0,
            internal: true,
            pitch: 1.25,
            left_hand: true,
            starts: 2,
        }
    }

    #[test]
    fn it_reads_back_what_it_writes() {
        let t = sample();
        assert_eq!(CosmeticThread::from_json(&t.to_json()), Some(t.clone()));
        assert_eq!(t.callout(), "M8 (2 starts) LH");
        assert_eq!(t.end(), [1.0, 2.0, -7.0]);
    }

    #[test]
    fn the_rings_lie_at_the_thread_line_round_the_axis() {
        let t = sample();
        let lines = t.lines_3d();
        // rings a pitch apart: 10 / 1.25 = 8 steps, 9 rings, then four lines along
        assert_eq!(lines.len(), 9 + 4);
        for ring in &lines[..9] {
            for p in ring {
                let r = ((p[0] - 1.0).powi(2) + (p[1] - 2.0).powi(2)).sqrt();
                assert!((r - 4.0).abs() < 1e-9, "{r}");
                assert!(p[2] <= 3.0 + 1e-9 && p[2] >= -7.0 - 1e-9);
            }
        }
        let along = &lines[9];
        assert!((along[0][2] - 3.0).abs() < 1e-9 && (along[1][2] + 7.0).abs() < 1e-9);
        // a long thread is not drawn with hundreds of rings
        let long = CosmeticThread {
            length: 500.0,
            ..sample()
        };
        assert!(long.lines_3d().len() <= 24 + 1 + 4);
    }
}
