#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sf_drawing::{Polyline, Projection};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

pub fn fixture() -> Value {
    let path = root().join("oracle/drawing.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/drawing.json"))
        .expect("parse")
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
}

/// The first place two JSON values differ, numbers within `tol` (relative to their size, at
/// least 1).
pub fn first_difference(a: &Value, b: &Value, at: &str, tol: f64) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            (!close(x.as_f64().unwrap(), y.as_f64().unwrap(), tol))
                .then(|| format!("{at}: {a} vs {b}"))
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_difference(v, w, &format!("{at}.{k}"), tol) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{at}.{k} is missing")),
                }
            }
            y.keys()
                .find(|k| !x.contains_key(*k))
                .map(|k| format!("{at}.{k} is extra"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{at}: {} items, want {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (p, q))| first_difference(p, q, &format!("{at}[{i}]"), tol))
        }
        _ => (a != b).then(|| format!("{at}: {a} vs {b}")),
    }
}

/// A rebuild report recorded by the Python app, in today's words: the drawing panel says
/// "N unchanged" where the Python app said "N from cache" (renamed 20 Nov 2026, run 3 of the
/// real-window check). Only that phrase in `message` is changed; the counts (`cached` and the
/// others) are compared as recorded, and the number in the message must still match.
pub fn report_in_todays_words(report: &Value) -> Value {
    let mut r = report.clone();
    if let Some(Value::String(m)) = r.get_mut("message") {
        *m = m.replace(" from cache", " unchanged");
    }
    r
}

type Seg = [f64; 4];

/// Every straight piece of every line of a kind, each with its lesser end first, in order.
pub fn segments(lines: &[Polyline], kind: &str) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    for l in lines.iter().filter(|l| l.kind == kind) {
        for w in l.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a.0, a.1) == (b.0, b.1) {
                continue;
            }
            out.push(if (a.0, a.1) <= (b.0, b.1) {
                [a.0, a.1, b.0, b.1]
            } else {
                [b.0, b.1, a.0, a.1]
            });
        }
    }
    out.sort_by(|p, q| p.partial_cmp(q).unwrap());
    out
}

fn distance(p: (f64, f64), s: &Seg) -> f64 {
    let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.0 - s[0]) * dx + (p.1 - s[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    (p.0 - (s[0] + t * dx)).hypot(p.1 - (s[1] + t * dy))
}

/// Whether both ends and the middle of a piece lie on the pieces of the other view. Two views
/// that cut an edge up differently still cover the same lines.
fn covered(s: &Seg, others: &[Seg]) -> bool {
    [
        (s[0], s[1]),
        ((s[0] + s[2]) / 2.0, (s[1] + s[3]) / 2.0),
        (s[2], s[3]),
    ]
    .iter()
    .all(|p| others.iter().any(|o| distance(*p, o) < 1e-4))
}

pub fn from_json(v: &Value) -> Projection {
    let r = &v["result"];
    let mut p = Projection::from_json(
        &json!({"lines": r["lines"], "box": r["box"], "centre": r["centre"],
                                              "hatch": r["hatch"], "error": r["error"]}),
    );
    p.error = r["error"].as_str().unwrap().to_owned();
    p
}

/// A difference between two views, or `None`: errors the same, the same box and centre, and for
/// every kind of line the same pieces.
pub fn compare(got: &Projection, want: &Projection, at: &str) -> Option<String> {
    if got.error != want.error {
        return Some(format!("{at}: error {:?} vs {:?}", got.error, want.error));
    }
    for (name, g, w) in [
        ("centre.x", got.centre.0, want.centre.0),
        ("centre.y", got.centre.1, want.centre.1),
        ("box.x0", got.bounds.0, want.bounds.0),
        ("box.y0", got.bounds.1, want.bounds.1),
        ("box.x1", got.bounds.2, want.bounds.2),
        ("box.y1", got.bounds.3, want.bounds.3),
    ] {
        if (g - w).abs() > 1e-4 {
            return Some(format!("{at}: {name} {g} vs {w}"));
        }
    }
    for kind in ["visible", "outline", "smooth", "hidden", "cut"] {
        let (g, w) = (segments(&got.lines, kind), segments(&want.lines, kind));
        for (from, to, which) in [(&g, &w, "extra"), (&w, &g, "missing")] {
            if let Some(s) = from.iter().find(|s| !covered(s, to)) {
                return Some(format!("{at}: {which} {kind} piece {s:?}"));
            }
        }
    }
    None
}
