//! Work geometry: the axes, points and coordinate systems that features make for later features
//! to use (a plane is kept in the context's plane list, under its name). Also the small amount of
//! vector arithmetic they share, and the readers of the fields they have in common: a point given
//! as numbers or by the name of a work point, a flat or round face, an edge, a path.

use indexmap::IndexMap;
use serde_json::{Value, json};
use sf_kernel::Shape;
use sf_sketch::Plane;

use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::features::Header;
use crate::fields::Fields;

pub type V3 = [f64; 3];

/// A straight line in space with a direction: `dir` is a unit vector.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkAxis {
    pub origin: V3,
    pub dir: V3,
}

/// A coordinate system: an origin and three unit axes at right angles (`z` = `x` cross `y`).
#[derive(Debug, Clone, PartialEq)]
pub struct Ucs {
    pub origin: V3,
    pub x: V3,
    pub y: V3,
    pub z: V3,
}

/// What the work features of a part made, by name.
#[derive(Debug, Clone, Default)]
pub struct WorkGeo {
    pub axes: IndexMap<String, WorkAxis>,
    pub points: IndexMap<String, V3>,
    pub ucs: IndexMap<String, Ucs>,
}

// -- vectors ------------------------------------------------------------------------------------

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
/// The vector scaled to length 1; `None` for one with no length.
pub fn unit(a: V3) -> Option<V3> {
    let n = norm(a);
    (n > 1e-12).then(|| scale(a, 1.0 / n))
}

/// `v` turned about the unit `axis` by `angle_deg` (right-handed).
pub fn turn(v: V3, axis: V3, angle_deg: f64) -> V3 {
    let a = angle_deg.to_radians();
    let (c, s) = (a.cos(), a.sin());
    let k = dot(axis, v);
    let x = cross(axis, v);
    [0, 1, 2].map(|i| v[i] * c + x[i] * s + axis[i] * k * (1.0 - c))
}

impl Ucs {
    /// The frame from an origin and the directions of X and Y. Y is made square to X.
    pub fn from_dirs(origin: V3, x: V3, y: V3) -> Option<Ucs> {
        let x = unit(x)?;
        let y = unit(sub(y, scale(x, dot(y, x))))?;
        Some(Ucs {
            origin,
            x,
            y,
            z: cross(x, y),
        })
    }

    /// A direction given in this system's axes, as a direction in the world.
    pub fn dir(&self, local: V3) -> V3 {
        add(
            add(scale(self.x, local[0]), scale(self.y, local[1])),
            scale(self.z, local[2]),
        )
    }

    /// The three planes of the system, named `<name> XY`, `<name> XZ`, `<name> YZ`: the same
    /// way round as the planes of the world (XZ looks along +Y).
    pub fn planes(&self, name: &str) -> Vec<Plane> {
        [
            ("XY", self.z, self.x),
            ("XZ", scale(self.y, -1.0), self.x),
            ("YZ", self.x, self.y),
        ]
        .into_iter()
        .filter_map(|(short, n, x)| Plane::new(self.origin, n, x, &format!("{name} {short}")).ok())
        .collect()
    }
}

// -- what the 3D view draws ---------------------------------------------------------------------

impl WorkGeo {
    /// A description of a work feature for the window to draw: a plane (its frame), an axis, a
    /// point or a coordinate system. `None` for any other kind of feature.
    pub fn outline(
        &self,
        kind: &str,
        name: &str,
        planes: &IndexMap<String, Plane>,
    ) -> Option<Value> {
        match kind {
            "workplane" => {
                let p = planes.get(name)?;
                Some(json!({
                    "work": "plane", "origin": p.origin, "x": p.xdir, "y": p.ydir(), "n": p.normal,
                }))
            }
            "work_axis" => {
                let a = self.axes.get(name)?;
                Some(json!({"work": "axis", "origin": a.origin, "dir": a.dir}))
            }
            "work_point" => Some(json!({"work": "point", "at": self.points.get(name)?})),
            "ucs" => {
                let u = self.ucs.get(name)?;
                Some(json!({
                    "work": "ucs", "origin": u.origin, "x": u.x, "y": u.y, "z": u.z,
                }))
            }
            _ => None,
        }
    }
}

// -- readers of fields --------------------------------------------------------------------------

/// A number given as a number or as an expression over the parameters.
pub(crate) fn number(ctx: &BuildContext, v: &Value, what: &str) -> Built<f64> {
    match v {
        Value::Number(n) => n
            .as_f64()
            .map_or_else(|| fail(format!("{what}: not a number")), Ok),
        Value::String(s) => ctx.evaluate(s, what),
        other => fail(format!("{what}: expected a number, found {other}")),
    }
}

/// Three numbers (each a number or an expression) as a vector.
pub(crate) fn vector(ctx: &BuildContext, v: &Value, what: &str) -> Built<V3> {
    let Some(list) = v.as_array().filter(|l| l.len() == 3) else {
        return fail(format!("{what}: give three numbers, x, y and z"));
    };
    let mut out = [0.0; 3];
    for (i, item) in list.iter().enumerate() {
        out[i] = number(ctx, item, &format!("{what} {}", ["x", "y", "z"][i]))?;
    }
    Ok(out)
}

/// A point: three numbers, or the name of a work point (or `origin`).
pub(crate) fn point(ctx: &BuildContext, v: &Value, what: &str) -> Built<V3> {
    match v {
        Value::String(name) => {
            if name == "origin" {
                return Ok([0.0; 3]);
            }
            ctx.work.points.get(name).copied().map_or_else(
                || {
                    let known: Vec<&str> = ctx.work.points.keys().map(String::as_str).collect();
                    fail(format!(
                        "{what}: there is no work point called `{name}` before this feature (work points so far: {})",
                        if known.is_empty() { "none".to_owned() } else { known.join(", ") }
                    ))
                },
                Ok,
            )
        }
        _ => vector(ctx, v, what),
    }
}

/// A required point field.
pub(crate) fn point_field(ctx: &BuildContext, f: &Fields, key: &str, what: &str) -> Built<V3> {
    match f.get(key).filter(|v| !v.is_null()) {
        Some(v) => point(ctx, v, what),
        None => fail(format!(
            "{what} is needed (a point: x, y, z, or the name of a work point)"
        )),
    }
}

pub(crate) fn present<'a>(f: &'a Fields, key: &str) -> Option<&'a Value> {
    f.get(key).filter(|v| !v.is_null())
}

/// A plane by name: `XY`, `XZ`, `YZ`, a work plane, or a plane of a coordinate system.
pub(crate) fn named_plane(ctx: &BuildContext, name: &str, what: &str) -> Built<Plane> {
    ctx.planes.get(name).cloned().map_or_else(
        || {
            let known: Vec<&str> = ctx.planes.keys().map(String::as_str).collect();
            fail(format!(
                "{what}: there is no plane called `{name}` before this feature (planes so far: {})",
                known.join(", ")
            ))
        },
        Ok,
    )
}

/// An axis by name: `X`, `Y`, `Z` (through the origin) or a work axis.
pub(crate) fn named_axis(ctx: &BuildContext, name: &str, what: &str) -> Built<WorkAxis> {
    let world = |dir| {
        Ok(WorkAxis {
            origin: [0.0; 3],
            dir,
        })
    };
    match name {
        "X" => return world([1.0, 0.0, 0.0]),
        "Y" => return world([0.0, 1.0, 0.0]),
        "Z" => return world([0.0, 0.0, 1.0]),
        _ => {}
    }
    ctx.work.axes.get(name).cloned().map_or_else(
        || {
            let known: Vec<&str> = ctx.work.axes.keys().map(String::as_str).collect();
            fail(format!(
                "{what}: there is no work axis called `{name}` before this feature (X, Y, Z and the work axes so far: {})",
                if known.is_empty() { "none".to_owned() } else { known.join(", ") }
            ))
        },
        Ok,
    )
}

/// Find the face or edge a reference in the feature points at, in the body as it is now, and
/// write back what the reference now says when it was found with confidence.
pub(crate) fn rebind(
    head: &Header,
    f: &Fields,
    ctx: &mut BuildContext,
    key: &str,
    what: &str,
) -> Built<Shape> {
    let name = head.name;
    let Some(r) = present(f, key) else {
        return fail(format!("{name}: {what} is needed"));
    };
    let Some(body) = ctx.shape() else {
        return fail(format!("{name}: {what} needs a body to point at"));
    };
    let mut reference = sf_naming::ShapeRef::from_json(r);
    let found = reference
        .rebind(&body)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let Some(shape) = found else {
        return fail(format!("{name}: {what} no longer exists"));
    };
    if reference.resolved {
        ctx.ref_updates.push(crate::RefUpdate {
            feature: head.id,
            pointer: format!("/{key}"),
            value: reference.to_json(),
        });
    } else {
        ctx.log.push(format!(
            "{name}: could not find the original {what}, so it fell back to another one - check the feature"
        ));
    }
    Ok(shape)
}

// -- curves as lines of points ------------------------------------------------------------------

/// A curve as a chain of short straight pieces, measured along its length.
#[derive(Debug, Clone)]
pub struct Path {
    pts: Vec<V3>,
    at: Vec<f64>,
}

impl Path {
    pub fn new(pts: Vec<V3>) -> Option<Path> {
        let mut clean: Vec<V3> = Vec::new();
        for p in pts {
            if clean.last().is_none_or(|l| norm(sub(p, *l)) > 1e-9) {
                clean.push(p);
            }
        }
        if clean.len() < 2 {
            return None;
        }
        let mut at = vec![0.0];
        for w in clean.windows(2) {
            at.push(at[at.len() - 1] + norm(sub(w[1], w[0])));
        }
        Some(Path { pts: clean, at })
    }

    pub fn length(&self) -> f64 {
        self.at[self.at.len() - 1]
    }

    pub fn start(&self) -> V3 {
        self.pts[0]
    }

    /// Whether the end meets the start.
    pub fn closed(&self) -> bool {
        norm(sub(self.pts[self.pts.len() - 1], self.pts[0])) < 1e-6
    }

    /// The point `s` along the path (kept inside it) and the unit direction it runs in there.
    pub fn at(&self, s: f64) -> (V3, V3) {
        let s = s.clamp(0.0, self.length());
        let k = self
            .at
            .partition_point(|&a| a < s)
            .clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[k - 1], self.pts[k]);
        let span = self.at[k] - self.at[k - 1];
        let t = if span > 0.0 {
            (s - self.at[k - 1]) / span
        } else {
            0.0
        };
        let dir = unit(sub(b, a)).unwrap_or([1.0, 0.0, 0.0]);
        (add(a, scale(sub(b, a), t)), dir)
    }
}

/// An edge as a path from its first end to its last.
pub(crate) fn edge_path(edge: &Shape, name: &str) -> Built<Path> {
    let g = edge
        .edge_geometry_within(0.005)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let mut pts = vec![g.first];
    pts.extend(g.samples.iter().copied());
    pts.push(g.last);
    // the samples may or may not include the ends, and may run either way
    if g.samples.len() >= 2 && norm(sub(g.samples[0], g.last)) < norm(sub(g.samples[0], g.first)) {
        pts = vec![g.first];
        pts.extend(g.samples.iter().rev().copied());
        pts.push(g.last);
    }
    Path::new(pts).map_or_else(|| fail(format!("{name}: that edge has no length")), Ok)
}

/// The curves of a wire as one path, walked from its start.
pub(crate) fn wire_path(wire: &Shape, name: &str) -> Built<Path> {
    let mut pts: Vec<V3> = Vec::new();
    for edge in sf_kernel::wire_edges(wire) {
        let part = edge_path(&edge, name)?;
        let mut piece = part.pts.clone();
        if edge.is_reversed() {
            piece.reverse();
        }
        if let Some(end) = pts.last() {
            // the piece runs on from where the last one stopped
            if norm(sub(piece[0], *end)) > norm(sub(piece[piece.len() - 1], *end)) {
                piece.reverse();
            }
        }
        pts.extend(piece);
    }
    Path::new(pts).map_or_else(|| fail(format!("{name}: that path has no length")), Ok)
}
