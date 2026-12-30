//! What a view looks like, in model millimetres about its own centre: the lines a drawing is
//! made of, each labelled with what sort of edge it came from. Kept in the file's cache.

use indexmap::IndexMap;
use serde_json::{Value, json};

pub const HIDDEN: &str = "hidden";
pub const SMOOTH: &str = "smooth";
pub const OUTLINE: &str = "outline";
pub const VISIBLE: &str = "visible";
/// The boundary of a face the cutting plane passed through: the only thing on a section that
/// gets hatched.
pub const CUT: &str = "cut";
/// The thin line that marks a break in a view, or the outline of a broken-out section.
pub const BREAK: &str = "break";

/// One projected edge, already flattened to straight segments.
#[derive(Debug, Clone, PartialEq)]
pub struct Polyline {
    pub points: Vec<(f64, f64)>,
    pub kind: String,
}

/// A face painted flat for a shaded view: its outline and how light it is (0 black, 255 white).
#[derive(Debug, Clone, PartialEq)]
pub struct Shade {
    pub points: Vec<(f64, f64)>,
    pub level: u8,
}

/// The path one step of an exploded view takes a component along, as it lands on the paper: from
/// where the step starts to where it ends, in the same space as the lines. The number is the
/// step's place in the playing order, from 1.
#[derive(Debug, Clone, PartialEq)]
pub struct Trail {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub step: usize,
}

/// A part of an assembly that a section's plane goes through.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CutPart {
    /// The ids of the components on the way down to it (see `sf_assembly::leaves`).
    pub key: String,
    /// Their names, for a person.
    pub name: String,
    /// Drawn whole, not cut open.
    pub whole: bool,
    /// Which of the hatches that tell parts apart it has (see `crate::cutparts::HATCHES`).
    pub slot: usize,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Projection {
    pub lines: Vec<Polyline>,
    /// The box the projection was taken from: `(x0, y0, x1, y1)` about the centre.
    pub bounds: (f64, f64, f64, f64),
    /// Which fill the cut faces want, resolved when the view was generated.
    pub hatch: String,
    /// What was subtracted to centre it, so a point projected later lands where the lines did.
    pub centre: (f64, f64),
    pub error: String,
    /// The faces of a shaded view, farthest first (empty for a view of lines).
    pub shade: Vec<Shade>,
    /// The paths of the steps of an exploded view (empty for any other view).
    pub trails: Vec<Trail>,
    /// The parts of an assembly the section's plane goes through (empty for any other view).
    pub parts: Vec<CutPart>,
    /// For each `cut` line, in their order among the lines, which of `parts` it bounds. Empty
    /// when the lines are not told apart (a part's own section, or an older file).
    pub cut_of: Vec<usize>,
    /// What is missing from the view, in words: a component that could not be cut or found.
    pub warnings: Vec<String>,
}

/// Python's `round(x, 4)`: the nearest of the decimals, ties to even on the exact value.
fn round4(x: f64) -> f64 {
    format!("{x:.4}").parse().unwrap_or(x)
}

/// The entries of a list that can be read; none when it is not there.
fn list<T>(v: &Value, key: &str, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(read).collect())
        .unwrap_or_default()
}

fn num(v: &Value) -> f64 {
    sf_assembly::reading::float(&json!({"x": v}), "x", 0.0)
}

impl Projection {
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }

    pub fn width(&self) -> f64 {
        self.bounds.2 - self.bounds.0
    }

    pub fn height(&self) -> f64 {
        self.bounds.3 - self.bounds.1
    }

    /// The part each `cut` line bounds, taken out to be filled in again by whoever changes the
    /// lines. Nothing comes out when the lines are not told apart.
    pub(crate) fn owners(&mut self) -> std::vec::IntoIter<usize> {
        let told = self.cut_of.len() == self.of_kind(CUT).len();
        let owners = std::mem::take(&mut self.cut_of);
        if told { owners } else { Vec::new() }.into_iter()
    }

    pub fn of_kind(&self, kind: &str) -> Vec<&Polyline> {
        self.lines.iter().filter(|l| l.kind == kind).collect()
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "box": [self.bounds.0, self.bounds.1, self.bounds.2, self.bounds.3],
            "centre": [self.centre.0, self.centre.1],
            "error": self.error, "hatch": self.hatch,
            "lines": self.lines.iter().map(|l| json!({
                "k": l.kind,
                "p": l.points.iter().map(|(x, y)| json!([round4(*x), round4(*y)])).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        // (written only by a shaded view, so every other drawing is the file it always was)
        if !self.shade.is_empty() {
            v["shade"] = Value::Array(
                self.shade
                    .iter()
                    .map(|s| {
                        let mut a = vec![json!(s.level)];
                        a.extend(
                            s.points
                                .iter()
                                .flat_map(|(x, y)| [json!(round4(*x)), json!(round4(*y))]),
                        );
                        Value::Array(a)
                    })
                    .collect(),
            );
        }
        // (the same: only an exploded view has trails)
        if !self.trails.is_empty() {
            v["trails"] = Value::Array(
                self.trails
                    .iter()
                    .map(|t| {
                        json!([
                            round4(t.from.0),
                            round4(t.from.1),
                            round4(t.to.0),
                            round4(t.to.1),
                            t.step
                        ])
                    })
                    .collect(),
            );
        }
        // (the same: only a section of an assembly tells its parts apart)
        if !self.parts.is_empty() {
            v["parts"] = Value::Array(
                self.parts
                    .iter()
                    .map(
                        |p| json!({"key": p.key, "name": p.name, "whole": p.whole, "slot": p.slot}),
                    )
                    .collect(),
            );
            v["cut_of"] = json!(self.cut_of);
        }
        if !self.warnings.is_empty() {
            v["warnings"] = json!(self.warnings);
        }
        v
    }

    pub fn from_json(v: &Value) -> Projection {
        let lines = v
            .get("lines")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|raw| {
                        let points: Vec<(f64, f64)> = raw
                            .get("p")
                            .and_then(Value::as_array)?
                            .iter()
                            .filter_map(|p| {
                                let p = p.as_array()?;
                                (p.len() >= 2).then(|| (num(&p[0]), num(&p[1])))
                            })
                            .collect();
                        (points.len() >= 2).then(|| Polyline {
                            points,
                            kind: raw
                                .get("k")
                                .map_or_else(|| VISIBLE.to_owned(), sf_core::params::py_str),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let four = |key: &str| -> Option<[f64; 4]> {
            let a = v.get(key)?.as_array()?;
            (a.len() >= 4).then(|| [num(&a[0]), num(&a[1]), num(&a[2]), num(&a[3])])
        };
        let two = v
            .get("centre")
            .and_then(Value::as_array)
            .filter(|a| a.len() >= 2)
            .map_or((0.0, 0.0), |a| (num(&a[0]), num(&a[1])));
        let b = four("box").unwrap_or([0.0; 4]);
        Projection {
            lines,
            bounds: (b[0], b[1], b[2], b[3]),
            hatch: sf_assembly::reading::text(v, "hatch", ""),
            centre: two,
            error: sf_assembly::reading::text(v, "error", ""),
            parts: list(v, "parts", |p| {
                Some(CutPart {
                    key: p.get("key")?.as_str()?.to_owned(),
                    name: p.get("name")?.as_str()?.to_owned(),
                    whole: p.get("whole").and_then(Value::as_bool).unwrap_or(false),
                    slot: p.get("slot").and_then(Value::as_u64).unwrap_or(0) as usize,
                })
            }),
            cut_of: list(v, "cut_of", |n| usize::try_from(n.as_u64()?).ok()),
            warnings: list(v, "warnings", |w| w.as_str().map(str::to_owned)),
            trails: v
                .get("trails")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|raw| {
                            let r = raw.as_array().filter(|r| r.len() >= 5)?;
                            Some(Trail {
                                from: (num(&r[0]), num(&r[1])),
                                to: (num(&r[2]), num(&r[3])),
                                step: r[4].as_u64()? as usize,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            shade: v
                .get("shade")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|raw| {
                            let r = raw.as_array()?;
                            let level = r.first()?.as_u64()?.min(255) as u8;
                            let points: Vec<(f64, f64)> = r[1..]
                                .chunks(2)
                                .filter(|c| c.len() == 2)
                                .map(|c| (num(&c[0]), num(&c[1])))
                                .collect();
                            (points.len() >= 3).then_some(Shade { points, level })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

/// Every projection of a drawing by view id, as the cache member of the file keeps them.
pub type Cache = IndexMap<i64, Projection>;

pub fn cache_from_json(v: &Value) -> Cache {
    v.get("views")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter(|(_, raw)| crate::model::is_truthy(raw))
                .filter_map(|(k, raw)| Some((k.parse().ok()?, Projection::from_json(raw))))
                .collect()
        })
        .unwrap_or_default()
}

/// The cache member: only projections that worked.
pub fn cache_to_json(cache: &Cache) -> Value {
    let views: serde_json::Map<String, Value> = cache
        .iter()
        .filter(|(_, p)| p.ok())
        .map(|(id, p)| (id.to_string(), p.to_json()))
        .collect();
    json!({"views": views})
}
