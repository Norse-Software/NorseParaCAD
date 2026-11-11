//! Drawing a sketch from a list of operations written as JSON.
//!
//! Each operation is an object with an `"op"` and what it needs: `{"op": "line",
//! "p1": [0, 0], "p2": [10, 0]}`, `{"op": "constraint", "constraint":
//! "horizontal", "entities": [3]}`, `{"op": "solve"}`. An operation may give its
//! result a name with `"as"`, and later operations refer to it by that name:
//! `"$name"` is the id (or list of ids) it returned, `"$name.2"` the third item
//! of a list, and either followed by `":p1"` is that entity's own second point
//! (`":p0"` the first). That way a description does not have to know which ids
//! drawing will hand out.
//!
//! This is how the reference scenarios are written, and it is a way for a
//! program that cannot hold a sketch in memory to build one.

use std::collections::HashMap;

use serde_json::Value;

use crate::model::{Plane, Sketch, SketchError};
use crate::solve::SolveOptions;

/// What one operation gave back.
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    /// The id, or list of ids, a drawing operation made; `null` for the rest.
    pub returned: Value,
    /// For a solve: whether it converged.
    pub converged: Option<bool>,
}

fn bad<T>(what: String) -> Result<T, SketchError> {
    Err(SketchError::Invalid(what))
}

/// Names given to results, for later operations to refer to.
pub type Names = HashMap<String, Value>;

fn resolve(v: &Value, names: &Names, sketch: &Sketch) -> Result<Value, SketchError> {
    Ok(match v {
        Value::String(s) if s.starts_with('$') => {
            let (body, point) = match s[1..].split_once(":p") {
                Some((b, p)) => (
                    b,
                    Some(
                        p.parse::<usize>()
                            .map_err(|_| SketchError::Invalid(format!("bad reference {s}")))?,
                    ),
                ),
                None => (&s[1..], None),
            };
            let found = match body.split_once('.') {
                Some((name, item)) => {
                    let i: usize = item
                        .parse()
                        .map_err(|_| SketchError::Invalid(format!("bad reference {s}")))?;
                    names.get(name).and_then(|v| v.get(i)).cloned()
                }
                None => names.get(body).cloned(),
            };
            let Some(found) = found else {
                return bad(format!("nothing is named {s}"));
            };
            match point {
                Some(i) => {
                    let entity = found.as_u64().and_then(|id| sketch.entities.get(&id));
                    match entity.and_then(|e| e.points.get(i)) {
                        Some(p) => Value::from(*p),
                        None => return bad(format!("{s} has no such point")),
                    }
                }
                None => found,
            }
        }
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| resolve(x, names, sketch))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(o) => {
            let mut out = serde_json::Map::new();
            for (k, x) in o {
                let key = match resolve(&Value::String(k.clone()), names, sketch)? {
                    Value::Number(n) => n.to_string(),
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                out.insert(key, resolve(x, names, sketch)?);
            }
            Value::Object(out)
        }
        other => other.clone(),
    })
}

fn pt(op: &Value, key: &str) -> Result<[f64; 2], SketchError> {
    let v = op.get(key).and_then(Value::as_array);
    match (
        v.and_then(|a| a.first()).and_then(Value::as_f64),
        v.and_then(|a| a.get(1)).and_then(Value::as_f64),
    ) {
        (Some(x), Some(y)) => Ok([x, y]),
        _ => bad(format!("'{key}' should be a point [x, y]")),
    }
}

fn num(op: &Value, key: &str) -> Result<f64, SketchError> {
    op.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| SketchError::Invalid(format!("'{key}' should be a number")))
}

fn id(op: &Value, key: &str) -> Result<u64, SketchError> {
    op.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| SketchError::Invalid(format!("'{key}' should be an id")))
}

fn ids(op: &Value, key: &str) -> Vec<u64> {
    op.get(key)
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_u64).collect())
}

fn flag(op: &Value, key: &str, default: bool) -> bool {
    op.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn list(v: Vec<u64>) -> Value {
    Value::Array(v.into_iter().map(Value::from).collect())
}

/// A plane described as `[origin, normal, xdir]`, or the XY plane for `null`.
pub fn plane_from_json(v: Option<&Value>) -> Result<Plane, SketchError> {
    let Some(p) = v.filter(|p| !p.is_null()) else {
        return Ok(Plane::xy());
    };
    let triple = |i: usize| -> Result<[f64; 3], SketchError> {
        let a = p.get(i).and_then(Value::as_array);
        let at = |k: usize| a.and_then(|a| a.get(k)).and_then(Value::as_f64);
        match (at(0), at(1), at(2)) {
            (Some(x), Some(y), Some(z)) => Ok([x, y, z]),
            _ => bad("a plane is [origin, normal, xdir], each of three numbers".to_owned()),
        }
    };
    Plane::new(triple(0)?, triple(1)?, triple(2)?, "XY Plane")
}

/// Run one operation on a sketch.
pub fn apply(sketch: &mut Sketch, op: &Value, names: &mut Names) -> Result<Applied, SketchError> {
    let resolved = resolve(op, names, sketch)?;
    let op = &resolved;
    let Some(kind) = op.get("op").and_then(Value::as_str) else {
        return bad("an operation needs an \"op\"".to_owned());
    };
    let mut converged = None;
    let returned: Value = match kind {
        "origin" => sketch.ensure_origin_point().into(),
        "point" => sketch
            .add_point(num(op, "x")?, num(op, "y")?, flag(op, "fixed", false))
            .into(),
        "line" => sketch
            .add_line(
                pt(op, "p1")?,
                pt(op, "p2")?,
                flag(op, "construction", false),
                flag(op, "weld", true),
            )
            .into(),
        "line_ids" => sketch
            .add_line_ids(id(op, "a")?, id(op, "b")?, flag(op, "construction", false))
            .into(),
        "circle" => sketch
            .add_circle(
                pt(op, "center")?,
                num(op, "radius")?,
                flag(op, "construction", false),
            )
            .into(),
        "arc" => sketch
            .add_arc(
                pt(op, "center")?,
                num(op, "radius")?,
                num(op, "start")?,
                num(op, "end")?,
                flag(op, "construction", false),
            )
            .into(),
        "rectangle" => list(sketch.add_rectangle(pt(op, "p1")?, pt(op, "p2")?, false)),
        "rectangle_center" => {
            let (mut lines, centre) =
                sketch.add_rectangle_center(pt(op, "center")?, pt(op, "corner")?, false);
            lines.push(centre);
            list(lines)
        }
        // as the old app drew a slot: loose curves with no constraints, for scripts it wrote
        "slot" if op.get("kind").is_none() => {
            list(sketch.add_slot_loose(pt(op, "p1")?, pt(op, "p2")?, num(op, "width")?))
        }
        "slot" => {
            let kind = match op.get("kind").and_then(Value::as_str) {
                None => crate::SlotKind::CentreToCentre,
                Some(k) => crate::SlotKind::parse(k).ok_or_else(|| {
                    SketchError::Invalid(format!(
                        "unknown slot kind `{k}`; use center_to_center, overall or center_point"
                    ))
                })?,
            };
            list(
                sketch
                    .add_slot_of(kind, pt(op, "p1")?, pt(op, "p2")?, num(op, "width")?)?
                    .profile,
            )
        }
        "arc_slot_three_points" => list(
            sketch
                .add_arc_slot_three_points(
                    pt(op, "start")?,
                    pt(op, "through")?,
                    pt(op, "end")?,
                    num(op, "width")?,
                )?
                .profile,
        ),
        "quad" => {
            let corners: Vec<[f64; 2]> = (0..4)
                .map(|i| {
                    let c = op.get("corners").and_then(|c| c.get(i));
                    match (
                        c.and_then(|c| c.get(0)).and_then(Value::as_f64),
                        c.and_then(|c| c.get(1)).and_then(Value::as_f64),
                    ) {
                        (Some(x), Some(y)) => Ok([x, y]),
                        _ => bad("'corners' should be four points".to_owned()),
                    }
                })
                .collect::<Result<_, _>>()?;
            list(sketch.add_quad(&corners, false))
        }
        "arc_slot" => list(sketch.add_arc_slot_loose(
            pt(op, "center")?,
            num(op, "radius")?,
            num(op, "start")?,
            num(op, "end")?,
            num(op, "width")?,
        )),
        "polygon" => list(sketch.add_polygon(
            pt(op, "center")?,
            num(op, "radius")?,
            op.get("sides").and_then(Value::as_u64).unwrap_or(3) as usize,
            op.get("rotation").and_then(Value::as_f64).unwrap_or(0.0),
            false,
        )),
        "spline" => {
            let points: Vec<[f64; 2]> =
                op.get("points")
                    .and_then(Value::as_array)
                    .map_or_else(Vec::new, |a| {
                        a.iter()
                            .filter_map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?]))
                            .collect()
                    });
            sketch.add_spline(&points, false).into()
        }
        "constraint" => {
            let kind = op
                .get("constraint")
                .and_then(Value::as_str)
                .unwrap_or_default();
            sketch
                .add_constraint(
                    kind,
                    &ids(op, "points"),
                    &ids(op, "entities"),
                    op.get("value").and_then(Value::as_f64).unwrap_or(0.0),
                    op.get("expression").and_then(Value::as_str).unwrap_or(""),
                )?
                .into()
        }
        "remove_entity" => {
            sketch.remove_entity(id(op, "id")?);
            Value::Null
        }
        "remove_constraint" => {
            sketch.remove_constraint(id(op, "id")?);
            Value::Null
        }
        "move" => {
            let to = pt(op, "to")?;
            let Some(p) = sketch.points.get_mut(&id(op, "point")?) else {
                return bad("there is no such point".to_owned());
            };
            (p.x, p.y) = (to[0], to[1]);
            Value::Null
        }
        "radius" => {
            let Some(e) = sketch.entities.get_mut(&id(op, "entity")?) else {
                return bad("there is no such entity".to_owned());
            };
            e.radius = num(op, "value")?;
            Value::Null
        }
        "driving" => {
            let Some(c) = sketch.constraints.get_mut(&id(op, "constraint")?) else {
                return bad("there is no such constraint".to_owned());
            };
            c.driving = flag(op, "value", true);
            Value::Null
        }
        "auto_constrain" => {
            sketch.auto_constrain_new(&ids(op, "entities"), 2.0);
            Value::Null
        }
        "solve" => {
            let mut options = SolveOptions::default();
            if let Some(scope) = op.get("scope").and_then(Value::as_object) {
                options.scope = scope
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_f64()?)))
                    .collect();
            }
            if let Some(anchors) = op.get("anchors").and_then(Value::as_object) {
                for (k, v) in anchors {
                    let (Ok(pid), Some(x), Some(y)) = (
                        k.parse::<u64>(),
                        v.get(0).and_then(Value::as_f64),
                        v.get(1).and_then(Value::as_f64),
                    ) else {
                        return bad(format!("bad anchor {k}"));
                    };
                    options.anchors.insert(pid, (x, y));
                }
            }
            if let Some(radii) = op.get("radius_anchors").and_then(Value::as_object) {
                for (k, v) in radii {
                    let (Ok(eid), Some(r)) = (k.parse::<u64>(), v.as_f64()) else {
                        return bad(format!("bad radius anchor {k}"));
                    };
                    options.radius_anchors.insert(eid, r);
                }
            }
            converged = Some(sketch.solve(&options));
            Value::Null
        }
        other => return bad(format!("unknown operation {other:?}")),
    };
    if let Some(name) = op.get("as").and_then(Value::as_str) {
        names.insert(name.to_owned(), returned.clone());
    }
    Ok(Applied {
        returned,
        converged,
    })
}
