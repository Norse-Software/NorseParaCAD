#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
use std::path::{Path, PathBuf};

use serde_json::Value;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

pub fn fixture() -> Value {
    let path = root().join("oracle/assembly.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/assembly.json"))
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
