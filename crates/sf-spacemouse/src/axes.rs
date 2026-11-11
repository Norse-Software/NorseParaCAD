//! One place that decides which way the puck's axes point. Every backend reports the puck in
//! its own words; an `AxisMap` (a permutation with signs) turns them into the canonical frame:
//!
//! ```text
//! tx  slide the cap to the right        rx  tilt the cap forward (the far edge goes down)
//! ty  push the cap away from you        ry  tilt the cap to the right (the right edge goes down)
//! tz  lift the cap up                   rz  twist the cap clockwise, seen from above
//! ```
//!
//! A map can be measured from six held gestures (`derive_map`) so it holds for any model.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

pub const CANON: [&str; 6] = ["tx", "ty", "tz", "rx", "ry", "rz"];

pub const GESTURES: [&str; 6] = [
    "slide the cap to the RIGHT and hold it there",
    "push the cap AWAY from you and hold it there",
    "LIFT the cap up and hold it there",
    "TILT the cap FORWARD and hold it there",
    "TILT the cap to the RIGHT and hold it there",
    "TWIST the cap CLOCKWISE (seen from above) and hold it there",
];

/// A gesture must show up on one raw axis at least this much more than on the next.
pub const DOMINANCE: f64 = 2.0;
/// ... and be a real push, not noise.
pub const MIN_PEAK: f64 = 0.15;

/// `canonical[i] = sign_i * raw[index_i]` for the six axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AxisMap {
    pub pairs: [(usize, i8); 6],
}

pub const IDENTITY: AxisMap = AxisMap {
    pairs: [(0, 1), (1, 1), (2, 1), (3, 1), (4, 1), (5, 1)],
};

impl AxisMap {
    /// A map, if it uses every raw axis once with a sign of 1 or -1.
    pub fn new(pairs: [(usize, i8); 6]) -> Option<AxisMap> {
        let mut seen = [false; 6];
        for (i, s) in pairs {
            if i >= 6 || (s != 1 && s != -1) {
                return None;
            }
            seen[i] = true;
        }
        seen.iter().all(|s| *s).then_some(AxisMap { pairs })
    }

    pub fn apply(&self, raw: &[f64; 6]) -> [f64; 6] {
        self.pairs.map(|(i, s)| f64::from(s) * raw[i])
    }

    pub fn to_json(&self) -> Value {
        Value::Array(self.pairs.iter().map(|(i, s)| json!([i, s])).collect())
    }

    /// A map from saved data, or `None` if it is not a usable one.
    pub fn from_json(v: &Value) -> Option<AxisMap> {
        let a = v.as_array()?;
        if a.len() != 6 {
            return None;
        }
        let mut pairs = [(0usize, 1i8); 6];
        for (k, e) in a.iter().enumerate() {
            let e = e.as_array()?;
            if e.len() != 2 {
                return None;
            }
            let i = int_of(&e[0])?;
            let s = int_of(&e[1])?;
            if !(0..6).contains(&i) || (s != 1 && s != -1) {
                return None;
            }
            pairs[k] = (i as usize, s as i8);
        }
        AxisMap::new(pairs)
    }
}

/// What Python's `int()` makes of a JSON number.
fn int_of(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)),
        _ => None,
    }
}

/// Starting points, used until a measured map exists. They are assumptions: the calibration
/// replaces them with fact.
///
/// * `hid`: the HID reports are taken as already being in the canonical order.
/// * `spnav`: spacenavd's frame is x right, y up, z towards the user, with right-handed rotations
///   about those axes; pushing the cap away is then -z, and tilting forward / right / twisting
///   clockwise are negative turns about x / z / y.
/// * `tdx`: the vendor driver's frame is put in order by whoever reads it.
pub fn default_map(backend: &str) -> AxisMap {
    match backend {
        "spnav" => AxisMap {
            pairs: [(0, 1), (2, -1), (1, 1), (3, -1), (5, -1), (4, -1)],
        },
        _ => IDENTITY,
    }
}

pub const BACKENDS: [&str; 3] = ["hid", "spnav", "tdx"];

/// The strongest value each raw axis reached, with its sign (a held gesture ramps up, sits and
/// ramps down; the average would be dragged down by the ramps).
pub fn peak_vector(frames: &[[f64; 6]]) -> [f64; 6] {
    let mut peak = [0.0f64; 6];
    for f in frames {
        for i in 0..6 {
            if f[i].abs() > peak[i].abs() {
                peak[i] = f[i];
            }
        }
    }
    peak
}

/// Work out a map from six measured gestures, in `CANON` order. The map is `None` when any
/// gesture was too weak, ambiguous (two raw axes moved about equally) or when two gestures
/// landed on the same raw axis; the second is why. Refusing is the point: a map built from a
/// muddled measurement would be worse than the default.
pub fn derive_map(measured: &[[f64; 6]]) -> (Option<AxisMap>, Vec<String>) {
    if measured.len() != 6 {
        return (
            None,
            vec![format!("six gestures are needed, got {}", measured.len())],
        );
    }
    let mut problems = Vec::new();
    let mut chosen: Vec<Option<(usize, i8)>> = Vec::new();
    for (i, vector) in measured.iter().enumerate() {
        let mut mags: Vec<(f64, usize)> = vector
            .iter()
            .enumerate()
            .map(|(j, v)| (v.abs(), j))
            .collect();
        // largest first; two equal go by the larger index first, as tuples sort
        mags.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
        let (top, j) = mags[0];
        let second = mags[1].0;
        let name = CANON[i];
        if top < MIN_PEAK {
            problems.push(format!("{name}: no clear movement was seen"));
            chosen.push(None);
        } else if second > 0.0 && top < DOMINANCE * second {
            problems.push(format!(
                "{name}: movement was spread over several axes (try to keep the other directions still)"
            ));
            chosen.push(None);
        } else {
            chosen.push(Some((j, if vector[j] > 0.0 { 1 } else { -1 })));
        }
    }
    let mut used: BTreeMap<usize, &str> = BTreeMap::new();
    for i in 0..6 {
        let Some(entry) = chosen[i] else { continue };
        if let Some(first) = used.get(&entry.0) {
            problems.push(format!(
                "{first} and {} both landed on the same raw axis",
                CANON[i]
            ));
            chosen[i] = None;
        } else {
            used.insert(entry.0, CANON[i]);
        }
    }
    if !problems.is_empty() || chosen.iter().any(Option::is_none) {
        return (None, problems);
    }
    let mut pairs = [(0usize, 1i8); 6];
    for (k, c) in chosen.iter().enumerate() {
        pairs[k] = c.unwrap_or((0, 1));
    }
    (AxisMap::new(pairs), Vec::new())
}

/// Maps are kept per backend and, when known, per device.
pub fn profile_key(backend: &str, product: &str) -> String {
    let product = product.trim();
    if product.is_empty() {
        backend.to_owned()
    } else {
        format!("{backend}|{product}")
    }
}

/// Saved maps, silently ignoring anything unreadable or malformed.
pub fn load_profiles(path: &Path) -> BTreeMap<String, AxisMap> {
    let mut out = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    let Ok(Value::Object(m)) = serde_json::from_str::<Value>(&text) else {
        return out;
    };
    for (k, v) in m {
        if let Some(map) = AxisMap::from_json(&v) {
            out.insert(k, map);
        }
    }
    out
}

/// Add or replace one map without disturbing the others.
pub fn save_profile(path: &Path, key: &str, map: &AxisMap) -> bool {
    let mut all: serde_json::Map<String, Value> = load_profiles(path)
        .into_iter()
        .map(|(k, v)| (k, v.to_json()))
        .collect();
    all.insert(key.to_owned(), map.to_json());
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(
            &tmp,
            serde_json::to_string_pretty(&Value::Object(all.clone()))?,
        )?;
        std::fs::rename(&tmp, path)
    };
    write().is_ok()
}

/// The measured map for this device, else for this backend, else the default.
pub fn resolve(backend: &str, product: &str, profiles: &BTreeMap<String, AxisMap>) -> AxisMap {
    profiles
        .get(&profile_key(backend, product))
        .or_else(|| profiles.get(&profile_key(backend, "")))
        .copied()
        .unwrap_or_else(|| default_map(backend))
}
