//! Fill patterns for the faces a section cut through, and where their lines fall.

use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use sf_assembly::reading::{extra_of, finish, flag, float, text};

/// Angles are degrees anticlockwise from the paper's horizontal and spacing is paper
/// millimetres, so a pattern looks the same however the view is scaled: hatching says what a
/// face is made of, not how big it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Hatch {
    pub name: String,
    pub angles: Vec<f64>,
    pub spacing: f64,
    pub solid: bool,
    pub extra: Map<String, Value>,
}

impl Hatch {
    pub fn new(name: &str, angles: &[f64], spacing: f64, solid: bool) -> Hatch {
        Hatch {
            name: name.to_owned(),
            angles: angles.to_vec(),
            spacing,
            solid,
            extra: Map::new(),
        }
    }

    pub fn from_json(v: &Value) -> Hatch {
        let base = Hatch::new("Steel", &[45.0], 2.5, false);
        let angles: Vec<f64> = v
            .get("angles")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|x| float(&json!({"x": x}), "x", 0.0))
                    .collect()
            })
            .unwrap_or_else(|| base.angles.clone());
        Hatch {
            name: text(v, "name", &base.name),
            angles: if angles.is_empty() {
                base.angles
            } else {
                angles
            },
            spacing: float(v, "spacing", base.spacing).max(0.3),
            solid: flag(v, "solid", base.solid),
            extra: extra_of(v, &["name", "angles", "spacing", "solid"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("angles".into(), json!(self.angles));
        m.insert("spacing".into(), json!(self.spacing));
        m.insert("solid".into(), json!(self.solid));
        finish(m, &self.extra)
    }
}

/// The material patterns ISO 128 part 50 asks for. Steel is the plain 45 degree run and the
/// default, because a drawing that does not say otherwise means metal.
pub fn hatch_patterns() -> IndexMap<String, Hatch> {
    let mut m = IndexMap::new();
    for (key, h) in [
        ("steel", Hatch::new("Steel", &[45.0], 2.5, false)),
        ("aluminium", Hatch::new("Aluminium", &[45.0], 1.4, false)),
        ("plastic", Hatch::new("Plastic", &[45.0, 135.0], 3.0, false)),
        ("plywood", Hatch::new("Plywood", &[45.0, 135.0], 2.0, false)),
        (
            "concrete",
            Hatch::new("Concrete", &[45.0, 90.0, 135.0], 4.0, false),
        ),
        ("glass", Hatch::new("Glass", &[30.0, 150.0], 3.5, false)),
        ("solid", Hatch::new("Solid (thin part)", &[], 1.0, true)),
        ("none", Hatch::new("None", &[], 1.0, false)),
    ] {
        m.insert(key.to_owned(), h);
    }
    m
}

pub type Point = (f64, f64);
pub type Segment = (Point, Point);

/// Where a pattern's lines fall inside a set of closed loops, in the view's own millimetres.
///
/// A hatch line crosses the boundary an even number of times, so the spans between alternate
/// crossings are the inside, and a hole falls out of that for free. The pattern is anchored on
/// the view's origin, so editing the model does not shuffle the lines about.
pub fn hatch_lines(loops: &[Vec<Point>], pattern: &Hatch) -> Vec<Segment> {
    if pattern.solid || pattern.angles.is_empty() {
        return vec![];
    }
    let mut edges: Vec<Segment> = Vec::new();
    for l in loops {
        let mut points = l.clone();
        if points.len() < 3 {
            continue;
        }
        if points[0] != points[points.len() - 1] {
            points.push(points[0]);
        }
        edges.extend(points.windows(2).map(|w| (w[0], w[1])));
    }
    if edges.is_empty() {
        return vec![];
    }
    let spacing = pattern.spacing.max(0.3);
    let mut out = Vec::new();
    for &angle in &pattern.angles {
        let r = angle.to_radians();
        let (dx, dy) = (r.cos(), r.sin());
        let (nx, ny) = (-dy, dx);
        let across: Vec<f64> = edges
            .iter()
            .flat_map(|(a, b)| [a, b])
            .map(|p| p.0 * nx + p.1 * ny)
            .collect();
        let lo = across.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = across.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let low = (lo / spacing).floor() + 1.0;
        let high = (hi / spacing).ceil();
        if high - low > 4000.0 {
            continue; // a pathological spacing; give up gently
        }
        let mut step = low as i64;
        while step < high as i64 {
            let offset = step as f64 * spacing;
            step += 1;
            let mut hits: Vec<f64> = Vec::new();
            for &((ax, ay), (bx, by)) in &edges {
                let sa = ax * nx + ay * ny - offset;
                let sb = bx * nx + by * ny - offset;
                // half-open, so a vertex sitting exactly on the line counts once
                if (sa <= 0.0 && 0.0 < sb) || (sb <= 0.0 && 0.0 < sa) {
                    let t = sa / (sa - sb);
                    hits.push((ax + (bx - ax) * t) * dx + (ay + (by - ay) * t) * dy);
                }
            }
            if hits.len() < 2 {
                continue;
            }
            hits.sort_by(f64::total_cmp);
            let mut i = 0;
            while i + 1 < hits.len() {
                let (start, end) = (hits[i], hits[i + 1]);
                i += 2;
                if end - start < 1e-6 {
                    continue;
                }
                out.push((
                    (nx * offset + dx * start, ny * offset + dy * start),
                    (nx * offset + dx * end, ny * offset + dy * end),
                ));
            }
        }
    }
    out
}

/// What a material name asks for.
const MATERIAL_HATCH: &[(&str, &str)] = &[
    ("steel", "steel"),
    ("stainless", "steel"),
    ("iron", "steel"),
    ("mild steel", "steel"),
    ("s235", "steel"),
    ("s355", "steel"),
    ("aluminium", "aluminium"),
    ("aluminum", "aluminium"),
    ("alu", "aluminium"),
    ("brass", "aluminium"),
    ("copper", "aluminium"),
    ("bronze", "aluminium"),
    ("abs", "plastic"),
    ("pla", "plastic"),
    ("petg", "plastic"),
    ("nylon", "plastic"),
    ("plastic", "plastic"),
    ("pom", "plastic"),
    ("acrylic", "glass"),
    ("plywood", "plywood"),
    ("birch plywood", "plywood"),
    ("wood", "plywood"),
    ("mdf", "plywood"),
    ("oak", "plywood"),
    ("pine", "plywood"),
    ("concrete", "concrete"),
    ("glass", "glass"),
];

/// Which pattern a material name asks for, or "" if it says nothing.
pub fn hatch_for_material(material: &str) -> String {
    let t = material.trim().to_lowercase();
    if t.is_empty() {
        return String::new();
    }
    if let Some((_, p)) = MATERIAL_HATCH.iter().find(|(k, _)| *k == t) {
        return (*p).to_owned();
    }
    for (k, p) in MATERIAL_HATCH {
        if t.contains(k) {
            return (*p).to_owned();
        }
    }
    String::new()
}
