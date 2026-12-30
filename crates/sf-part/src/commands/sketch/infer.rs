//! Constraints that come with what is drawn: what the window inferred while the person drew (a
//! line drawn level is held level, an end put on the middle of a line is held there) and the
//! numbers the person typed while drawing (a length becomes a driving dimension). They are added
//! by the same command that draws, so the drawing and its constraints are one undo step.
//!
//! The new geometry has no ids yet when the command is written, so the constraints name it by
//! place: `{"new": 0}` is the first entity the command draws, `{"new": 0, "point": 1}` that
//! entity's second point. What was in the sketch before is named by its id, as in
//! `sketch.constrain`.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_sketch::{Sketch, SolveOptions};

use super::{ConstrainInput, Kind, constrain, invalid};
use crate::commands::types::FeatureRef;

/// A point or an entity, of what is drawn now or of what was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub(in crate::commands) enum Ref {
    /// An id of a point or entity that was in the sketch before (from sketch.info).
    Id(u64),
    /// What this command draws: the `new`-th entity it makes (counting from 0, in the order the
    /// command's answer lists them), or with `point` that entity's `point`-th point.
    New {
        new: usize,
        #[serde(default)]
        point: Option<usize>,
    },
}

/// One constraint or dimension to add with what is drawn.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::commands) struct Inferred {
    /// The kind, as in `sketch.constrain`.
    kind: Kind,
    #[serde(default)]
    points: Vec<Ref>,
    #[serde(default)]
    entities: Vec<Ref>,
    /// The number of a dimension (millimetres, or degrees for an angle). The dimension drives,
    /// unless it would over-constrain the sketch: it is then a reference dimension.
    value: Option<f64>,
}

fn point_of(s: &Sketch, made: &[u64], r: Ref) -> Result<u64, CommandError> {
    match r {
        Ref::Id(id) => Ok(id),
        Ref::New { new, point } => {
            let e = made
                .get(new)
                .and_then(|id| s.entities.get(id))
                .ok_or_else(|| invalid(format!("`infer`: the command draws no entity {new}.")))?;
            let k = point.ok_or_else(|| {
                invalid("`infer`: a point of what is drawn needs `point` as well as `new`.")
            })?;
            e.points.get(k).copied().ok_or_else(|| {
                invalid(format!(
                    "`infer`: entity {new} of what is drawn has no point {k}."
                ))
            })
        }
    }
}

fn entity_of(made: &[u64], r: Ref) -> Result<u64, CommandError> {
    match r {
        Ref::Id(id) => Ok(id),
        Ref::New { new, point: None } => made
            .get(new)
            .copied()
            .ok_or_else(|| invalid(format!("`infer`: the command draws no entity {new}."))),
        Ref::New { .. } => Err(invalid(
            "`infer`: an entity of what is drawn is named by `new` alone.",
        )),
    }
}

/// Add the constraints to the sketch after the entities `made` were drawn, each checked as
/// `sketch.constrain` checks it. One that does not fit, or would over-constrain the sketch (it
/// repeats or fights what is there), is left out; a dimension that would is made a reference
/// dimension, as a drafting tool does. A coincidence the drawing already made (an end joined to
/// the point it was drawn on) is reported as joined. Returns what became of each, in order, for
/// the answer's `inferred`.
pub(in crate::commands) fn add_inferred(
    s: &mut Sketch,
    made: &[u64],
    wanted: &[Inferred],
    options: &SolveOptions,
) -> Result<Value, CommandError> {
    let mut out = Vec::with_capacity(wanted.len());
    for w in wanted {
        let points = w
            .points
            .iter()
            .map(|r| point_of(s, made, *r))
            .collect::<Result<Vec<u64>, _>>()?;
        let entities = w
            .entities
            .iter()
            .map(|r| entity_of(made, *r))
            .collect::<Result<Vec<u64>, _>>()?;
        let name = w.kind.name();
        // an end drawn on a point is joined to it (welded): the two are one point already
        if matches!(w.kind, Kind::Coincident) && points.len() == 2 && points[0] == points[1] {
            out.push(json!({"kind": name, "points": points, "joined": true}));
            continue;
        }
        let input = ConstrainInput {
            axis: None,
            label: None,
            doc: None,
            sketch: FeatureRef::Id(0),
            kind: w.kind,
            points: points.clone(),
            entities: entities.clone(),
            value: w.value,
            expression: None,
            driving: None,
            quadrant: None,
            reference_if_over: true,
            if_over: None,
        };
        let answer = match constrain(s, &input) {
            Ok(a) => a,
            Err(e) => {
                out.push(json!({"kind": name, "skipped": e.message.clone()}));
                continue;
            }
        };
        let Some(id) = answer["constraint"].as_u64() else {
            continue;
        };
        let dimension = s
            .constraints
            .get(&id)
            .is_some_and(sf_sketch::Constraint::is_dimension);
        if s.over_constrains(id, options) {
            if dimension {
                if let Some(c) = s.constraints.get_mut(&id) {
                    c.driving = false;
                }
                s.refresh_reference_values();
                out.push(
                    json!({"kind": name, "constraint": id, "name": answer["name"],
                                "driving": false, "made_reference": true}),
                );
            } else {
                s.remove_constraint(id);
                out.push(json!({"kind": name, "skipped": "it would over-constrain the sketch"}));
            }
            continue;
        }
        let mut done = json!({"kind": name, "constraint": id, "points": points,
                              "entities": entities});
        if dimension {
            done["name"] = answer["name"].clone();
            done["driving"] = json!(true);
            done["value"] = json!(w.value);
        }
        out.push(done);
    }
    Ok(Value::Array(out))
}
