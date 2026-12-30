//! What a hole or a chamfer is called on a drawing: the words of a hole note, read from the size of
//! the circle and the thread the part was made with, and of a chamfer note, read from its two legs.
//! The commands that write a note and the update that keeps it true to the model use the same words.

use std::path::Path;

use serde_json::Value;
use sf_core::model::DocKind;

use crate::hlr::{V3, dot};
use crate::model::trim;

/// A number as a table or a note says it: two decimals at most, no trailing zeros, and no
/// minus sign in front of a zero.
pub(crate) fn num(v: f64) -> String {
    if v.abs() < 0.005 {
        "0".to_owned()
    } else {
        trim(v)
    }
}

/// A hole the part was made with for a thread: the tables' thread, how it is drilled, and where.
pub(crate) struct ThreadHole {
    pub(crate) designation: String,
    pub(crate) pitch: f64,
    pub(crate) metric_coarse: bool,
    pub(crate) tapped: bool,
    pub(crate) hole_diameter: f64,
    pub(crate) through: bool,
    pub(crate) depth: Option<f64>,
    pub(crate) centres: Vec<[f64; 3]>,
}

impl ThreadHole {
    /// Whether this is the hole of a circle: tapped, drilled to the circle's size, and on its axis.
    pub(crate) fn is_at(&self, centre: V3, axis: V3, radius: f64) -> bool {
        self.tapped
            && (self.hole_diameter - 2.0 * radius).abs() <= 0.04 * radius + 0.01
            && self.centres.iter().any(|c| {
                let d: V3 = std::array::from_fn(|i| c[i] - centre[i]);
                let along = dot(d, axis);
                let off: V3 = std::array::from_fn(|i| d[i] - along * axis[i]);
                dot(off, off).sqrt() <= 0.1 * radius + 0.2
            })
    }
}

/// The holes of the part in a file that were made for a thread, with where their centres are.
pub(crate) fn threads_of(path: &Path, variant: Option<&str>) -> Vec<ThreadHole> {
    let Ok(document) = sf_assembly::variants::read_variant(path, variant) else {
        return vec![];
    };
    if document.kind != DocKind::Part {
        return vec![];
    }
    // a feature's numbers are expressions: read them with the part's own parameters
    let mut params = sf_core::params::ParameterTable::from_json(
        document
            .model
            .get("parameters")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice),
    );
    params.evaluate_all();
    let folder = path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let built = sf_part::rebuild(&document.model, &folder);
    let features = document
        .model
        .get("features")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for f in &features {
        if f.get("suppressed").and_then(Value::as_bool) == Some(true)
            || f.get("type").and_then(Value::as_str) != Some("hole")
        {
            continue;
        }
        let Some(t) = sf_standards::Thread::find(
            f.get("standard")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim(),
        ) else {
            continue;
        };
        let tapped = f.get("purpose").and_then(Value::as_str) == Some("tapped");
        let sketch = f.get("sketch_id").and_then(Value::as_i64).unwrap_or(0);
        let centres: Vec<[f64; 3]> = built
            .sketches
            .get(&sketch)
            .map(|sk| {
                sk.entities
                    .values()
                    .filter(|e| e.kind == "circle" && !e.construction)
                    .filter_map(|e| sk.points.get(e.points.first()?))
                    .map(|p| sk.plane.to_3d(p.x, p.y))
                    .collect()
            })
            .unwrap_or_default();
        let fit = match f.get("fit").and_then(Value::as_str) {
            Some("close") => sf_standards::Fit::Close,
            Some("coarse") => sf_standards::Fit::Coarse,
            _ => sf_standards::Fit::Medium,
        };
        out.push(ThreadHole {
            designation: t.designation.clone(),
            pitch: t.pitch,
            metric_coarse: t.family == sf_standards::Family::MetricCoarse,
            tapped,
            hole_diameter: if tapped {
                t.tap_drill
            } else {
                sf_standards::clearance_hole(t.major, fit)
            },
            through: f.get("through").and_then(Value::as_bool) != Some(false),
            depth: f
                .get("depth")
                .filter(|d| !d.is_null())
                .and_then(|d| params.eval(&sf_core::params::py_str(d)).ok()),
            centres,
        });
    }
    out
}

/// What a tapped hole is called: `M8 x 1.25`, or `M8 TAPPED` in the other style.
pub(crate) fn thread_words(t: &ThreadHole, tapped_word: bool) -> String {
    let mut text = if tapped_word {
        format!("{} TAPPED", t.designation)
    } else if t.metric_coarse {
        format!("{} x {}", t.designation, trim(t.pitch))
    } else {
        t.designation.replacen('x', " x ", 1)
    };
    if !t.through
        && let Some(depth) = t.depth
    {
        text.push_str(&format!(" x {} DEEP", num(depth)));
    }
    text
}

/// The words of a hole note: the thread when the hole has one, else its diameter with `THRU` or how
/// deep it is.
pub(crate) fn hole_words(
    diameter: f64,
    thread: Option<&ThreadHole>,
    tapped_word: bool,
    depth: Option<f64>,
) -> String {
    match (thread, depth) {
        (Some(t), _) => thread_words(t, tapped_word),
        (None, Some(d)) => format!("\u{d8}{} x {} DEEP", num(diameter), num(d)),
        (None, None) => format!("\u{d8}{} THRU", num(diameter)),
    }
}

/// The words of a chamfer note from its two legs along the sheet's axes, at model size: `1.5 x 45°`
/// when they are alike, else both. `None` when the edge runs along an axis: that is no chamfer.
pub(crate) fn chamfer_words(dx: f64, dy: f64) -> Option<String> {
    if dx < 1e-6 || dy < 1e-6 {
        None
    } else if (dx - dy).abs() < 0.005 {
        Some(format!("{} x 45°", num(dx)))
    } else {
        Some(format!("{} x {}", num(dx), num(dy)))
    }
}
