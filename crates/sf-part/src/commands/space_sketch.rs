//! Sketches in space (3D sketches): `sketch.new_space` and the `sketch.*_space*` commands. A 3D
//! sketch is a feature of type `space_sketch` whose `space` holds points with x, y and z, lines,
//! arcs and splines, and constraints; it is solved by `sf_sketch::space`, apart from the 2D
//! sketches. A sweep, a surface sweep or a pattern along a path takes its id as `path_id`.

use std::collections::HashMap;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_sketch::SpaceSketch;
use sf_sketch::space::P3;

use super::state::{
    feature_id, feature_type, features, features_mut, find, next_id, part_id, rebuilt, unique_name,
};
use super::types::FeatureRef;

const MODULE: &str = "sketch";

/// The feature type of a sketch in space.
pub const SPACE_TYPE: &str = "space_sketch";

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn finite3(what: &str, p: P3) -> Result<(), CommandError> {
    if p.iter().all(|c| c.is_finite()) {
        Ok(())
    } else {
        Err(invalid(format!("{what} must be three numbers (x, y, z).")))
    }
}

macro_rules! space_input {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty $(= $d:expr)?),* $(,)? }) => {
        $(#[$m])*
        #[derive(Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        struct $name {
            /// The part's document id. The active document when left out.
            doc: Option<String>,
            /// The 3D sketch feature, by id or name.
            sketch: FeatureRef,
            $($(#[$fm])* $(#[serde(default = $d)])? $f: $t,)*
        }
    };
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewSpaceInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The name. `3D Sketch` (numbered if taken) when left out.
    name: Option<String>,
    /// Where in the feature list to put it, counting from 0. At the end when left out.
    index: Option<usize>,
}

space_input!(PointInput {
    /// Where, in millimetres: x, y, z.
    at: P3,
    /// Hold it where it is.
    #[serde(default)]
    fixed: bool,
});
space_input!(LineInput {
    from: P3,
    to: P3,
    /// Join an end to a point already at that place.
    weld: bool = "yes",
    /// A construction line guides the drawing and is no part of a path.
    #[serde(default)]
    construction: bool,
});
space_input!(PolylineInput {
    /// At least two points; lines join them in order, end to end.
    points: Vec<P3>,
    /// Close it with a line back to the first point.
    #[serde(default)]
    closed: bool,
    #[serde(default)]
    construction: bool,
});
space_input!(ArcInput {
    /// Where the arc starts.
    start: P3,
    /// A place it passes through, between start and end.
    through: P3,
    /// Where it ends. The three must not lie on one line.
    end: P3,
    #[serde(default)]
    construction: bool,
});
space_input!(SplineInput {
    /// At least two points the curve passes through.
    points: Vec<P3>,
    #[serde(default)]
    construction: bool,
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Kind {
    /// Two points at one place. points: 2.
    Coincident,
    /// The straight distance between two points (a dimension; the length of a line is the distance of its ends). points: 2, value or expression, in mm.
    Distance,
    /// Hold points where they are. points and/or entities: at least one.
    Fix,
    /// A point on a plane. points: 1, and `plane`.
    OnPlane,
    /// A line along an axis. entities: 1 line, and `axis`.
    ParallelAxis,
    /// A line square to an axis. entities: 1 line, and `axis`.
    PerpendicularAxis,
    /// Two lines of the same length. entities: 2 lines.
    Equal,
    /// Two lines in the same direction. entities: 2 lines.
    Parallel,
    /// Two lines square to each other. entities: 2 lines.
    Perpendicular,
    /// A point on the (endless) line through a line. points: 1, entities: 1 line.
    PointOn,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Coincident => "coincident",
            Kind::Distance => "distance",
            Kind::Fix => "fix",
            Kind::OnPlane => "on_plane",
            Kind::ParallelAxis => "parallel_axis",
            Kind::PerpendicularAxis => "perpendicular_axis",
            Kind::Equal => "equal",
            Kind::Parallel => "parallel",
            Kind::Perpendicular => "perpendicular",
            Kind::PointOn => "point_on",
        }
    }

    /// Points, lines, and whether it carries a number.
    fn shape(self) -> (usize, usize, bool) {
        match self {
            Kind::Coincident => (2, 0, false),
            Kind::Distance => (2, 0, true),
            Kind::Fix => (0, 0, false),
            Kind::OnPlane => (1, 0, false),
            Kind::ParallelAxis | Kind::PerpendicularAxis => (0, 1, false),
            Kind::Equal | Kind::Parallel | Kind::Perpendicular => (0, 2, false),
            Kind::PointOn => (1, 1, false),
        }
    }
}

/// A plane for `on_plane`: by name, or by a point and a normal.
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum PlaneArg {
    /// `XY`, `XZ`, `YZ` or the name of a work plane.
    Named(String),
    /// A point of the plane and its normal.
    Given { origin: P3, normal: P3 },
}

space_input!(ConstrainInput {
    kind: Kind,
    /// Point ids (from the drawing commands or sketch.space_info).
    #[serde(default)]
    points: Vec<u64>,
    /// Entity ids (lines for the kinds that take lines).
    #[serde(default)]
    entities: Vec<u64>,
    /// The number of a dimension, in mm.
    value: Option<f64>,
    /// An expression over the part's parameters instead of a number.
    expression: Option<String>,
    /// The axis of parallel_axis and perpendicular_axis: `x`, `y` or `z`, or a direction [x, y, z].
    axis: Option<Value>,
    /// The plane of on_plane.
    plane: Option<PlaneArg>,
});
space_input!(DimensionInput {
    /// The constraint id of a distance.
    constraint: u64,
    value: Option<f64>,
    expression: Option<String>,
});
space_input!(MoveInput {
    point: u64,
    /// Where to drag it. The constraints still hold; the point goes as close as they allow.
    to: P3,
});
space_input!(RemoveEntityInput {
    /// The entity id. Constraints that used it go with it, and points nothing else uses.
    entity: u64,
});
space_input!(RemoveConstraintInput { constraint: u64 });
space_input!(InfoInput {});

/// What `sketch.space_info` says of a solved 3D sketch.
pub fn space_info_value(s: &SpaceSketch, id: i64, converged: bool) -> Value {
    let points: Vec<Value> = s
        .points
        .values()
        .map(|p| json!({"id": p.id, "at": p.at, "fixed": p.fixed, "free": s.free_points.contains(&p.id)}))
        .collect();
    let entities: Vec<Value> = s
        .entities
        .values()
        .map(|e| {
            json!({"id": e.id, "kind": e.kind, "points": e.points, "construction": e.construction,
                   "length": s.curve_length(e.id), "samples": s.polyline(e.id, 24)})
        })
        .collect();
    let constraints: Vec<Value> = s
        .constraints
        .values()
        .map(|c| {
            let mut v = json!({"id": c.id, "kind": c.kind, "points": c.points, "entities": c.entities,
                               "conflicting": s.conflicting.contains(&c.id)});
            if c.is_dimension() {
                v["name"] = json!(c.name);
                v["value"] = json!(c.value);
                if !c.expression.is_empty() {
                    v["expression"] = json!(c.expression);
                }
            }
            if let Some(a) = c.axis {
                v["axis"] = json!(a);
            }
            if let Some((o, n)) = c.plane {
                v["plane"] = json!({"origin": o, "normal": n});
            }
            v
        })
        .collect();
    json!({
        "sketch": id, "name": s.name, "space": true,
        "points": points, "entities": entities, "constraints": constraints,
        "path_length": s.path_length(),
        "status": {
            "degrees_of_freedom": s.dof, "solved": converged,
            "fully_constrained": converged && s.dof == 0, "message": s.solve_message,
            "conflicting_constraints": s.conflicting,
        },
    })
}

/// Read a 3D sketch feature, change it with `op`, solve it with the part's parameters and write
/// it back.
fn edit(
    session: &mut Session,
    doc: Option<&str>,
    which: &FeatureRef,
    op: impl FnOnce(&mut SpaceSketch, &mut HashMap<u64, P3>) -> Result<Value, CommandError>,
) -> CommandResult {
    let doc = part_id(session, doc)?;
    let (at, id, mut sketch, scope) = {
        let (_, e) = session.entry(Some(&doc))?;
        let list = features(&e.doc.model);
        let at = find(list, which)?;
        let f = &list[at];
        if feature_type(f) != SPACE_TYPE {
            return Err(CommandError::new(
                "not_a_space_sketch",
                format!(
                    "`{which}` is a {} feature, not a 3D sketch.",
                    feature_type(f)
                ),
            )
            .with_hint(
                "Start one with sketch.new_space; 2D sketches use the sketch.add_... commands.",
            ));
        }
        let s = SpaceSketch::from_json(f.get("space").unwrap_or(&Value::Null))
            .map_err(|e| invalid(e.to_string()))?;
        (at, feature_id(f), s, e.doc.parameters().scope())
    };
    let mut anchors = HashMap::new();
    let mut result = op(&mut sketch, &mut anchors)?;
    let converged = sketch.solve(&scope, &anchors);
    let written = sketch.to_json();
    features_mut(&mut session.document_mut(Some(&doc))?.model)
        .get_mut(at)
        .and_then(Value::as_object_mut)
        .expect("found above")
        .insert("space".into(), written);
    if !result.is_object() {
        result = json!({});
    }
    result["sketch"] = json!(id);
    result["status"] = json!({
        "degrees_of_freedom": sketch.dof, "solved": converged,
        "fully_constrained": converged && sketch.dof == 0, "message": sketch.solve_message,
        "conflicting_constraints": sketch.conflicting, "free_points": sketch.free_points,
    });
    result["path_length"] = json!(sketch.path_length());
    let mut out = Output::new(result);
    if !converged {
        out = out.with_warning(format!(
            "The 3D sketch did not solve: {}; the constraints {:?} cannot all hold.",
            sketch.solve_message, sketch.conflicting
        ));
    }
    Ok(out)
}

fn made(s: &SpaceSketch, entities: &[u64]) -> Value {
    let mut points: Vec<u64> = Vec::new();
    for e in entities {
        for p in s.entities.get(e).map_or(&[][..], |e| e.points.as_slice()) {
            if !points.contains(p) {
                points.push(*p);
            }
        }
    }
    json!({"entities": entities, "points": points})
}

fn axis_of(v: &Value) -> Result<P3, CommandError> {
    let wrong = || {
        invalid(format!(
            "`axis` must be `x`, `y` or `z`, or a direction of three numbers, not {v}."
        ))
    };
    match v {
        Value::String(s) => match s.to_ascii_lowercase().as_str() {
            "x" => Ok([1.0, 0.0, 0.0]),
            "y" => Ok([0.0, 1.0, 0.0]),
            "z" => Ok([0.0, 0.0, 1.0]),
            _ => Err(wrong()),
        },
        Value::Array(a) if a.len() == 3 => {
            let d: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            let d = [
                *d.first().ok_or_else(wrong)?,
                *d.get(1).ok_or_else(wrong)?,
                *d.get(2).ok_or_else(wrong)?,
            ];
            sf_sketch::space::unit3(d).ok_or_else(|| invalid("The `axis` has no length."))
        }
        _ => Err(wrong()),
    }
}

fn new_space(session: &mut Session, i: NewSpaceInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let model = &mut session.document_mut(Some(&doc))?.model;
    let count = features(model).len();
    let index = i.index.unwrap_or(count);
    if index > count {
        return Err(invalid(format!(
            "index {index} is past the end: the part has {count} features."
        )));
    }
    let name = unique_name(features(model), i.name.as_deref().unwrap_or("3D Sketch"));
    let id = next_id(model);
    let sketch = SpaceSketch::new(&name);
    let mut f = Map::new();
    f.insert("id".into(), json!(id));
    f.insert("name".into(), json!(name));
    f.insert("type".into(), json!(SPACE_TYPE));
    f.insert("suppressed".into(), json!(false));
    f.insert("space".into(), sketch.to_json());
    features_mut(model).insert(index, Value::Object(f));
    Ok(Output::new(
        json!({"sketch": id, "name": name, "index": index}),
    ))
}

fn constrain(
    s: &mut SpaceSketch,
    i: &ConstrainInput,
    plane: Option<(P3, P3)>,
) -> Result<Value, CommandError> {
    let (np, ne, valued) = i.kind.shape();
    let name = i.kind.name();
    if i.kind == Kind::Fix {
        if i.points.is_empty() && i.entities.is_empty() {
            return Err(invalid("`fix` needs points or entities to hold."));
        }
    } else if i.points.len() != np || i.entities.len() != ne {
        return Err(invalid(format!(
            "`{name}` takes {np} point(s) and {ne} line(s), but was given {} and {}.",
            i.points.len(),
            i.entities.len()
        )));
    }
    for p in &i.points {
        if !s.points.contains_key(p) {
            return Err(invalid(format!("There is no point {p}."))
                .with_hint("List them with sketch.space_info."));
        }
    }
    for e in &i.entities {
        let Some(en) = s.entities.get(e) else {
            return Err(invalid(format!("There is no entity {e}."))
                .with_hint("List them with sketch.space_info."));
        };
        if i.kind != Kind::Fix && en.kind != "line" {
            return Err(invalid(format!(
                "`{name}` works on lines, and entity {e} is a {}.",
                en.kind
            )));
        }
    }
    let expression = i.expression.as_deref().unwrap_or("");
    if valued && i.value.is_none() && expression.is_empty() {
        return Err(invalid(format!(
            "`{name}` is a dimension: give `value` (or an `expression`)."
        )));
    }
    if !valued && (i.value.is_some() || !expression.is_empty()) {
        return Err(invalid(format!(
            "`{name}` carries no number; leave out `value` and `expression`."
        )));
    }
    if let Some(v) = i.value
        && valued
        && !(v.is_finite() && v > 0.0)
    {
        return Err(invalid(format!(
            "A distance must be a positive number, not {v}."
        )));
    }
    let axis = match (&i.axis, i.kind) {
        (Some(a), Kind::ParallelAxis | Kind::PerpendicularAxis) => Some(axis_of(a)?),
        (None, Kind::ParallelAxis | Kind::PerpendicularAxis) => {
            return Err(invalid(format!("`{name}` needs `axis`: x, y or z.")));
        }
        (Some(_), _) => {
            return Err(invalid(
                "`axis` only belongs to parallel_axis and perpendicular_axis.",
            ));
        }
        (None, _) => None,
    };
    match (plane.is_some(), i.kind == Kind::OnPlane) {
        (false, true) => {
            return Err(invalid(
                "`on_plane` needs `plane`: XY, XZ, YZ, a work plane, or {origin, normal}.",
            ));
        }
        (true, false) => return Err(invalid("`plane` only belongs to on_plane.")),
        _ => {}
    }
    let id = s
        .add_constraint(
            name,
            &i.points,
            &i.entities,
            i.value.unwrap_or(0.0),
            expression,
            axis,
            plane,
        )
        .map_err(|e| invalid(e.to_string()))?;
    let n = s.constraints[&id].name.clone();
    Ok(json!({"constraint": id, "name": (!n.is_empty()).then_some(n)}))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "sketch.new_space", CommandKind::Write,
        "Start a 3D sketch: a sketch whose points have x, y and z, for lines, arcs and splines in space (a path for a sweep, a surface sweep or a pattern along a path). It has no plane; draw into it with sketch.add_space_line, add_space_polyline, add_space_arc, add_space_spline and add_space_point, and constrain it with sketch.constrain_space. Returns its feature id, to give a sweep as `path_id`. Example: {\"name\": \"Path\"}",
        new_space);
    r.add(MODULE, "sketch.add_space_point", CommandKind::Write,
        "Add a point to a 3D sketch at x, y, z (mm), as a point of its own that constraints can use. `fixed` holds it.",
        |s: &mut Session, i: PointInput| {
            finite3("`at`", i.at)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_point_entity(i.at, i.fixed);
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_space_line", CommandKind::Write,
        "Draw a line in space in a 3D sketch, from `from` to `to` (x, y, z in mm). An end at a point already there is joined to it. Returns the line and its two points.",
        |s: &mut Session, i: LineInput| {
            finite3("`from`", i.from)?;
            finite3("`to`", i.to)?;
            let d = [i.to[0] - i.from[0], i.to[1] - i.from[1], i.to[2] - i.from[2]];
            if sf_sketch::space::unit3(d).is_none() {
                return Err(invalid("A line needs two different ends."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_line(i.from, i.to, i.weld, i.construction);
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_space_polyline", CommandKind::Write,
        "Draw lines in space through a list of points (x, y, z in mm), joined end to end, optionally closed. The legs share their corners. Example: [[0,0,0],[0,0,10],[10,0,10]] is a path of length 20 with one bend. Example: {\"sketch\": 2, \"points\": [[0, 0, 0], [0, 0, 10], [10, 0, 10]]}",
        |s: &mut Session, i: PolylineInput| {
            if i.points.len() < 2 || (i.closed && i.points.len() < 3) {
                return Err(invalid(if i.closed { "A closed polyline needs at least 3 points." } else { "A polyline needs at least 2 points." }));
            }
            i.points.iter().try_for_each(|p| finite3("each point", *p))?;
            let mut pairs: Vec<(P3, P3)> = i.points.windows(2).map(|w| (w[0], w[1])).collect();
            if i.closed {
                pairs.push((i.points[i.points.len() - 1], i.points[0]));
            }
            if pairs.iter().any(|(a, b)| sf_sketch::space::unit3([b[0] - a[0], b[1] - a[1], b[2] - a[2]]).is_none()) {
                return Err(invalid("Two points in a row are at the same place."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let ids = sk.add_polyline(&i.points, i.closed, i.construction);
                Ok(made(sk, &ids))
            })
        });
    r.add(MODULE, "sketch.add_space_arc", CommandKind::Write,
        "Draw an arc in space in a 3D sketch: it starts at `start`, passes `through` and ends at `end`, on the circle through the three. Its points are the start, the point it passes and the end; drag the middle one to bend it.",
        |s: &mut Session, i: ArcInput| {
            finite3("`start`", i.start)?;
            finite3("`through`", i.through)?;
            finite3("`end`", i.end)?;
            if sf_sketch::space::circle_through(i.start, i.through, i.end).is_none() {
                return Err(invalid("The three points of an arc must not lie on one line."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_arc(i.start, i.through, i.end, i.construction);
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_space_spline", CommandKind::Write,
        "Draw a smooth curve in space through points (x, y, z in mm) in a 3D sketch. Its ends join points already there.",
        |s: &mut Session, i: SplineInput| {
            if i.points.len() < 2 {
                return Err(invalid("A spline needs at least 2 points."));
            }
            i.points.iter().try_for_each(|p| finite3("each point", *p))?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_spline(&i.points, i.construction);
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.constrain_space", CommandKind::Write,
        "Add a constraint or a dimension to a 3D sketch, then solve: coincident, distance (a dimension, named d1, d2 ...), fix, on_plane (with `plane`), parallel_axis and perpendicular_axis (with `axis` x, y or z), equal, parallel, perpendicular (lines), point_on (a point on a line). The answer says how many degrees of freedom are left (a free point in space has three). Example: {\"sketch\": 2, \"kind\": \"parallel_axis\", \"entities\": [4], \"axis\": \"z\"}",
        |s: &mut Session, i: ConstrainInput| {
            let plane = match &i.plane {
                None => None,
                Some(PlaneArg::Given { origin, normal }) => {
                    finite3("`plane.origin`", *origin)?;
                    finite3("`plane.normal`", *normal)?;
                    if sf_sketch::space::unit3(*normal).is_none() {
                        return Err(invalid("The plane's `normal` has no length."));
                    }
                    Some((*origin, *normal))
                }
                Some(PlaneArg::Named(n)) => {
                    let (_, built) = rebuilt(s, i.doc.as_deref())?;
                    let Some(p) = built.planes.get(n) else {
                        let names: Vec<&str> = built.planes.keys().map(String::as_str).collect();
                        return Err(CommandError::new("unknown_plane", format!("There is no plane `{n}`."))
                            .with_hint(format!("The planes are: {}.", names.join(", "))));
                    };
                    Some((p.origin, p.normal))
                }
            };
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| constrain(sk, &i, plane))
        });
    r.add(
        MODULE,
        "sketch.set_space_dimension",
        CommandKind::Write,
        "Change the number or the expression of a distance in a 3D sketch, then solve.",
        |s: &mut Session, i: DimensionInput| {
            if i.value.is_none() && i.expression.is_none() {
                return Err(invalid("Give `value` or `expression`."));
            }
            if let Some(v) = i.value
                && !(v.is_finite() && v > 0.0)
            {
                return Err(invalid(format!(
                    "A distance must be a positive number, not {v}."
                )));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let c = sk.constraints.get_mut(&i.constraint).ok_or_else(|| {
                    invalid(format!("There is no constraint {}.", i.constraint))
                        .with_hint("List them with sketch.space_info.")
                })?;
                if !c.is_dimension() {
                    return Err(invalid(format!(
                        "Constraint {} is a {}, which carries no number.",
                        i.constraint, c.kind
                    )));
                }
                if let Some(v) = i.value {
                    c.value = v;
                    c.expression.clear();
                }
                if let Some(e) = &i.expression {
                    c.expression = e.clone();
                }
                Ok(json!({"constraint": i.constraint}))
            })
        },
    );
    r.add(MODULE, "sketch.move_space_point", CommandKind::Write,
        "Drag a point of a 3D sketch to x, y, z, as with the mouse: the constraints still hold, so it goes as close as they allow. A fixed point cannot be moved.",
        |s: &mut Session, i: MoveInput| {
            finite3("`to`", i.to)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, anchors| {
                let p = sk.points.get_mut(&i.point).ok_or_else(|| {
                    invalid(format!("There is no point {}.", i.point)).with_hint("List them with sketch.space_info.")
                })?;
                if p.fixed {
                    return Err(CommandError::new("fixed_point", format!("Point {} is fixed.", i.point))
                        .with_hint("Remove the fix first, or drag another point."));
                }
                p.at = i.to;
                anchors.insert(i.point, i.to);
                Ok(json!({"point": i.point}))
            })
        });
    r.add(
        MODULE,
        "sketch.remove_space_entity",
        CommandKind::Write,
        "Remove a line, arc, spline or point from a 3D sketch, with the constraints that used it.",
        |s: &mut Session, i: RemoveEntityInput| {
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                if !sk.remove_entity(i.entity) {
                    return Err(invalid(format!("There is no entity {}.", i.entity))
                        .with_hint("List them with sketch.space_info."));
                }
                Ok(json!({"removed": i.entity}))
            })
        },
    );
    r.add(
        MODULE,
        "sketch.remove_space_constraint",
        CommandKind::Write,
        "Remove a constraint or dimension from a 3D sketch.",
        |s: &mut Session, i: RemoveConstraintInput| {
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                if !sk.remove_constraint(i.constraint) {
                    return Err(invalid(format!("There is no constraint {}.", i.constraint))
                        .with_hint("List them with sketch.space_info."));
                }
                Ok(json!({"removed": i.constraint}))
            })
        },
    );
    r.add(MODULE, "sketch.space_info", CommandKind::Read,
        "Describe a 3D sketch: every point with x, y, z, every curve with its length and points along it, every constraint, the degrees of freedom left, and the length of its path (the longest chain of curves, which a sweep follows).",
        |s: &mut Session, i: InfoInput| {
            let (doc, built) = rebuilt(s, i.doc.as_deref())?;
            let (_, entry) = s.entry(Some(&doc))?;
            let list = features(&entry.doc.model);
            let at = find(list, &i.sketch)?;
            let f = &list[at];
            if feature_type(f) != SPACE_TYPE {
                return Err(CommandError::new("not_a_space_sketch", format!("`{}` is not a 3D sketch.", i.sketch)));
            }
            let id = feature_id(f);
            let mut sk = match built.space_sketches.get(&id) {
                Some(b) => b.clone(),
                None => SpaceSketch::from_json(f.get("space").unwrap_or(&Value::Null)).map_err(|e| invalid(e.to_string()))?,
            };
            let ok = sk.solve(&entry.doc.parameters().scope(), &HashMap::new());
            Ok(Output::new(space_info_value(&sk, id, ok)))
        });
}
