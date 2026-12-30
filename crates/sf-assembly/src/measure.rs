//! Measure what the person picked in the view: corners, edges and faces of a part, or of the
//! parts an assembly places (`measure.entities`).
//!
//! One pick gives what that thing is: a corner its place, an edge its length (and for a circle or
//! an arc its radius, diameter and angle), a face its area (and for a round face its radius).
//! Two picks give what lies between them: the distance between two corners with its steps along
//! x, y and z, the smallest distance between any two things, the angle between two straight edges,
//! two flat faces or an edge and a flat face, and when the picks are on two different bodies (two
//! instances of an assembly) the smallest distance between the bodies and between their centres.
//!
//! Every value is exact, from the kernel's own geometry (not the triangles the view draws), and in
//! millimetres, square millimetres and degrees; the window writes them in the document's unit.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::session::Session;
use sf_kernel::{EdgeKind, KernelError, Kind, Shape, SurfaceGeometry};

/// What a pick took.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    /// A corner (the end of an edge).
    Vertex,
    /// A point on a face that is not a corner.
    Point,
    /// An edge, by its number in the body's list of edges.
    Edge,
    /// A face, by its number in the body's list of faces.
    Face,
    /// The whole body.
    Body,
}

/// What a value is, so it can be written in the right unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quantity {
    /// Millimetres.
    Length,
    /// Square millimetres.
    Area,
    /// Degrees.
    Angle,
}

/// One value of a measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// What it is, for a program: `length`, `radius`, `min_distance`.
    pub key: String,
    /// What it is, for the person: `Length`, `Radius`, `Minimum distance`.
    pub label: String,
    pub quantity: Quantity,
    /// In millimetres, square millimetres or degrees.
    pub value: f64,
    /// The pick it belongs to (0 or 1); none for a value between two picks.
    pub of: Option<usize>,
}

fn row(key: &str, label: &str, quantity: Quantity, value: f64, of: Option<usize>) -> Row {
    Row {
        key: key.to_owned(),
        label: label.to_owned(),
        quantity,
        value,
        of,
    }
}

/// A picked thing, ready to measure.
pub struct Entity {
    pub target: Target,
    /// The corner, edge or face itself (a point is a vertex made there; a body is the body).
    pub shape: Shape,
    /// The body it is on, and its name.
    pub whole: Shape,
    pub body: String,
    /// Where the pick was (for a corner: the corner).
    pub point: [f64; 3],
}

impl Entity {
    /// The thing `target` (with `index` for an edge or a face) of the body `whole` called `body`,
    /// picked at `point`.
    pub fn on(
        whole: &Shape,
        body: &str,
        target: Target,
        index: usize,
        point: [f64; 3],
    ) -> Result<Entity, KernelError> {
        let shape = match target {
            Target::Vertex | Target::Point => sf_kernel::vertex_at(point)?,
            Target::Edge => whole.sub(Kind::Edge, index)?,
            Target::Face => whole.sub(Kind::Face, index)?,
            Target::Body => whole.clone(),
        };
        Ok(Entity {
            target,
            shape,
            whole: whole.clone(),
            body: body.to_owned(),
            point,
        })
    }

    fn point_like(&self) -> bool {
        matches!(self.target, Target::Vertex | Target::Point)
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let n = norm(a);
    (n > 1e-12).then(|| a.map(|c| c / n))
}

fn degrees_between(a: [f64; 3], b: [f64; 3]) -> f64 {
    dot(a, b).clamp(-1.0, 1.0).acos().to_degrees()
}

/// The ends of a straight edge, if it is one.
fn line_of(e: &Entity) -> Option<([f64; 3], [f64; 3])> {
    if e.target != Target::Edge {
        return None;
    }
    let g = e.shape.edge_geometry().ok()?;
    (g.kind == EdgeKind::Line).then_some((g.first, g.last))
}

/// The normal of a flat face, if it is one.
fn plane_of(e: &Entity) -> Option<[f64; 3]> {
    if e.target != Target::Face {
        return None;
    }
    match e.shape.surface_geometry().ok()? {
        SurfaceGeometry::Plane { normal, .. } => unit(normal),
        _ => None,
    }
}

/// What one picked thing is (`of` is its place among the picks).
pub fn entity_rows(e: &Entity, of: usize) -> Vec<Row> {
    let of = Some(of);
    let mut out = Vec::new();
    match e.target {
        Target::Vertex | Target::Point => {
            for (k, (key, label)) in [("x", "X"), ("y", "Y"), ("z", "Z")].iter().enumerate() {
                out.push(row(key, label, Quantity::Length, e.point[k], of));
            }
        }
        Target::Edge => {
            if let Ok(l) = e.shape.length() {
                out.push(row("length", "Length", Quantity::Length, l, of));
            }
            if let Ok(g) = e.shape.edge_geometry()
                && g.kind == EdgeKind::Circle
            {
                out.push(row("radius", "Radius", Quantity::Length, g.radius, of));
                out.push(row(
                    "diameter",
                    "Diameter",
                    Quantity::Length,
                    2.0 * g.radius,
                    of,
                ));
                let sweep = (g.last_parameter - g.first_parameter).abs().to_degrees();
                if sweep < 360.0 - 1e-6 {
                    out.push(row("arc_angle", "Arc angle", Quantity::Angle, sweep, of));
                }
            }
        }
        Target::Face => {
            if let Ok(a) = e.shape.area() {
                out.push(row("area", "Area", Quantity::Area, a, of));
            }
            let round = match e.shape.surface_geometry() {
                Ok(SurfaceGeometry::Cylinder { radius, .. })
                | Ok(SurfaceGeometry::Sphere { radius, .. }) => Some(radius),
                _ => None,
            };
            if let Some(r) = round {
                out.push(row("radius", "Radius", Quantity::Length, r, of));
                out.push(row("diameter", "Diameter", Quantity::Length, 2.0 * r, of));
            }
        }
        Target::Body => {
            if let Ok(p) = e.shape.properties() {
                out.push(row("area", "Surface area", Quantity::Area, p.area, of));
            }
        }
    }
    out
}

/// The angle between two straight edges: at the corner they share, when they share one (so the
/// two sides of a triangle give the angle inside it), else the smaller one between their lines.
fn edge_angle(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> Option<f64> {
    let same = |p: [f64; 3], q: [f64; 3]| norm(sub(p, q)) < 1e-6;
    let shared = [(a.0, a.1), (a.1, a.0)]
        .into_iter()
        .flat_map(|(ca, fa)| [(ca, fa, b.0, b.1), (ca, fa, b.1, b.0)])
        .find(|(ca, _, cb, _)| same(*ca, *cb));
    if let Some((corner, fa, _, fb)) = shared {
        return Some(degrees_between(
            unit(sub(fa, corner))?,
            unit(sub(fb, corner))?,
        ));
    }
    let d = degrees_between(unit(sub(a.1, a.0))?, unit(sub(b.1, b.0))?);
    Some(d.min(180.0 - d))
}

/// What lies between two picked things.
pub fn pair_rows(a: &Entity, b: &Entity) -> Vec<Row> {
    let mut out = Vec::new();
    if a.point_like() && b.point_like() {
        let d = sub(b.point, a.point);
        out.push(row("distance", "Distance", Quantity::Length, norm(d), None));
        out.push(row("dx", "dX", Quantity::Length, d[0], None));
        out.push(row("dy", "dY", Quantity::Length, d[1], None));
        out.push(row("dz", "dZ", Quantity::Length, d[2], None));
    } else if let Ok(d) = sf_kernel::distance_between(&a.shape, &b.shape) {
        out.push(row(
            "min_distance",
            "Minimum distance",
            Quantity::Length,
            d,
            None,
        ));
    }
    let angle = match (line_of(a), line_of(b), plane_of(a), plane_of(b)) {
        (Some(la), Some(lb), _, _) => edge_angle(la, lb),
        // between two planes: 0 for parallel faces, 90 for faces at right angles
        (_, _, Some(na), Some(nb)) => {
            let d = degrees_between(na, nb);
            Some(d.min(180.0 - d))
        }
        // between a line and a plane: 0 when the edge lies along the face, 90 square to it
        (Some(l), _, _, Some(n)) | (_, Some(l), Some(n), _) => {
            unit(sub(l.1, l.0)).map(|d| (90.0 - degrees_between(d, n)).abs())
        }
        _ => None,
    };
    if let Some(deg) = angle {
        out.push(row("angle", "Angle", Quantity::Angle, deg, None));
    }
    // two bodies (two instances of an assembly): how far apart they are
    // (a reference mesh is no body in this sense: it has no solid to measure from)
    if a.body != b.body && !a.whole.is_null() && !b.whole.is_null() {
        if let Ok(d) = sf_kernel::distance_between(&a.whole, &b.whole) {
            out.push(row(
                "bodies_min_distance",
                "Minimum distance between the bodies",
                Quantity::Length,
                d,
                None,
            ));
        }
        // the centres of mass (of the volumes), as Mass Properties gives them
        if let (Ok(pa), Ok(pb)) = (a.whole.properties(), b.whole.properties()) {
            out.push(row(
                "bodies_centre_distance",
                "Centre to centre",
                Quantity::Length,
                norm(sub(pb.centre, pa.centre)),
                None,
            ));
        }
    }
    out
}

/// How many things one measurement can take (a loop of edges, a set of faces).
pub const MAX_PICKS: usize = 64;

/// One edge of a chain: its two ends and its length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub first: [f64; 3],
    pub last: [f64; 3],
    pub length: f64,
}

/// What a chain of edges comes to, in the order the edges are picked or, when that is not an
/// end-to-end order, in the order they join: `total` (the sum of the lengths), `gap` (the largest
/// hole between one edge and the next, 0 when they all join) and `closing` (how far the end of
/// the chain is from its start, 0 for a closed loop).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chain {
    pub total: f64,
    pub gap: f64,
    pub closing: f64,
}

/// Put the edges in a chain: from the first one, each next is the not yet used edge with an end
/// nearest either end the chain has got to (taken by either of its ends), so edges picked in any
/// order and either way round still join when they can.
pub fn chain(links: &[Link]) -> Option<Chain> {
    let (first, rest) = links.split_first()?;
    let total = links.iter().map(|l| l.length).sum();
    let (mut head, mut tail) = (first.first, first.last);
    let mut gap: f64 = 0.0;
    let mut left: Vec<&Link> = rest.iter().collect();
    while !left.is_empty() {
        // (distance, edge, at the tail end, the edge's far end is its last point)
        let mut best = (f64::INFINITY, 0usize, true, true);
        for (k, l) in left.iter().enumerate() {
            for (at_tail, end) in [(true, tail), (false, head)] {
                for (far_is_last, near) in [(true, l.first), (false, l.last)] {
                    let d = norm(sub(near, end));
                    if d < best.0 {
                        best = (d, k, at_tail, far_is_last);
                    }
                }
            }
        }
        let l = left.remove(best.1);
        gap = gap.max(best.0);
        let far = if best.3 { l.last } else { l.first };
        if best.2 {
            tail = far;
        } else {
            head = far;
        }
    }
    Some(Chain {
        total,
        gap,
        closing: norm(sub(tail, head)),
    })
}

/// What the picks come to together: the sum of the lengths of the edges (with whether they join
/// end to end and close into a loop) and the sum of the areas of the faces.
pub fn sum_rows(picks: &[Entity]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut links = Vec::new();
    let mut areas = Vec::new();
    for e in picks {
        match e.target {
            Target::Edge => {
                if let (Ok(l), Ok(g)) = (e.shape.length(), e.shape.edge_geometry()) {
                    links.push(Link {
                        first: g.first,
                        last: g.last,
                        length: l,
                    });
                }
            }
            Target::Face => {
                if let Ok(a) = e.shape.area() {
                    areas.push(a);
                }
            }
            _ => {}
        }
    }
    if links.len() == picks.len()
        && links.len() >= 2
        && let Some(c) = chain(&links)
    {
        out.push(row(
            "total_length",
            "Total length",
            Quantity::Length,
            c.total,
            None,
        ));
        out.push(row(
            "chain_gap",
            "Largest gap in the chain",
            Quantity::Length,
            c.gap,
            None,
        ));
        out.push(row(
            "loop_gap",
            "Gap closing the loop",
            Quantity::Length,
            c.closing,
            None,
        ));
    } else if links.len() >= 2 {
        let total = links.iter().map(|l| l.length).sum();
        out.push(row(
            "total_length",
            "Total length",
            Quantity::Length,
            total,
            None,
        ));
    }
    if areas.len() >= 2 {
        out.push(row(
            "total_area",
            "Total area",
            Quantity::Area,
            areas.iter().sum(),
            None,
        ));
    }
    out
}

/// Everything about the picks: what each is, then, for two, what lies between them, and for two
/// or more, what they come to together (edges: the length of the chain; faces: the total area).
pub fn measure(picks: &[Entity]) -> Vec<Row> {
    let mut out: Vec<Row> = picks
        .iter()
        .take(MAX_PICKS)
        .enumerate()
        .flat_map(|(i, e)| entity_rows(e, i))
        .collect();
    if let [a, b] = picks {
        out.extend(pair_rows(a, b));
    }
    if picks.len() >= 2 {
        out.extend(sum_rows(picks));
    }
    out
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PickInput {
    /// The body's place in the list of bodies the view draws (a part's bodies, an assembly's
    /// placed components, in the order part.measure and the view list them).
    body: usize,
    /// The body's name: when given and the body at `body` has another name, the body of this
    /// name is taken.
    name: Option<String>,
    /// vertex, point, edge, face or body.
    target: Target,
    /// The edge's or the face's number in the body.
    index: Option<usize>,
    /// Where the pick was, in millimetres (for a vertex: the corner).
    #[serde(default)]
    point: [f64; 3],
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MeasureInput {
    /// The document id. The active document when left out.
    doc: Option<String>,
    /// One to 64 picks: two give what lies between them; edges give their total length and
    /// whether they join into a loop, faces their total area.
    picks: Vec<PickInput>,
    /// Handed back as it is, so the asker can tell its answers apart.
    token: Option<u64>,
}

fn bodies(s: &mut Session, id: &str) -> Result<Vec<(String, Shape)>, CommandError> {
    let kind = s.entry(Some(id))?.1.doc.kind;
    match kind {
        DocKind::Part => {
            let (_, built) = sf_part::commands::rebuilt(s, Some(id))?;
            Ok(built
                .bodies
                .iter()
                .filter(|b| b.valid())
                .map(|b| (b.name.clone(), b.shape.clone()))
                .collect())
        }
        DocKind::Assembly => crate::commands::placed_bodies(s, Some(id)),
        _ => Err(CommandError::new(
            "wrong_kind",
            "Only a part or an assembly can be measured.",
        )),
    }
}

fn measure_cmd(s: &mut Session, i: MeasureInput) -> CommandResult {
    if i.picks.is_empty() || i.picks.len() > MAX_PICKS {
        return Err(CommandError::new(
            "bad_picks",
            format!(
                "Measure takes one to {MAX_PICKS} picks, not {}.",
                i.picks.len()
            ),
        ));
    }
    let id = s.resolve(i.doc.as_deref())?;
    let units = s.entry(Some(&id))?.1.doc.units.clone();
    let all = bodies(s, &id)?;
    // a reference mesh of the part has places to measure from, and nothing else a pick can take
    let meshes: Vec<String> = match s.entry(Some(&id))?.1.doc.kind {
        DocKind::Part => sf_part::commands::rebuilt(s, Some(&id))?
            .1
            .meshes
            .iter()
            .map(|m| m.name.clone())
            .collect(),
        _ => Vec::new(),
    };
    let mut picks = Vec::new();
    for p in &i.picks {
        if let Some(n) = &p.name
            && meshes.contains(n)
            && !all.iter().any(|(m, _)| m == n)
        {
            if !matches!(p.target, Target::Point | Target::Vertex) {
                return Err(CommandError::new(
                    "not_a_solid",
                    format!("`{n}` is a reference mesh, which has no faces, edges or solid to measure exactly."),
                )
                .with_hint("Pick a point on it (target: point), or ask part.meshes for its box, area and volume."));
            }
            picks.push(
                Entity::on(&Shape::null(), n, p.target, 0, p.point)
                    .map_err(|e| CommandError::new("kernel", e.to_string()))?,
            );
            continue;
        }
        let at = match &p.name {
            Some(n) if all.get(p.body).is_none_or(|(m, _)| m != n) => {
                all.iter().position(|(m, _)| m == n)
            }
            _ => (p.body < all.len()).then_some(p.body),
        };
        let Some((name, shape)) = at.and_then(|k| all.get(k)) else {
            return Err(CommandError::new(
                "unknown_body",
                format!("There is no body {} to measure.", p.body),
            )
            .with_hint("The model changed since the pick: pick again."));
        };
        let index = p.index.unwrap_or(0);
        let count = match p.target {
            Target::Edge => Some(shape.count(Kind::Edge)),
            Target::Face => Some(shape.count(Kind::Face)),
            _ => None,
        };
        if count.is_some_and(|c| index >= c) {
            return Err(CommandError::new(
                "unknown_element",
                format!(
                    "{name} has no {} {index}.",
                    if p.target == Target::Edge {
                        "edge"
                    } else {
                        "face"
                    }
                ),
            )
            .with_hint("The model changed since the pick: pick again."));
        }
        let e = Entity::on(shape, name, p.target, index, p.point)
            .map_err(|e| CommandError::new("kernel", e.to_string()))?;
        picks.push(e);
    }
    let rows = measure(&picks);
    Ok(Output::new(json!({
        "doc": id,
        "token": i.token,
        "units": units,
        "length_unit": "mm",
        "picks": picks.iter().map(|p| json!({"body": p.body, "target": p.target})).collect::<Vec<_>>(),
        "rows": rows,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        "measure",
        "measure.entities",
        CommandKind::Read,
        "Measure one or more picked things of a part or an assembly: a corner (`vertex`, at `point`), a `point` on a face, an `edge` or a `face` (by `index` in the body) or a whole `body`. One pick gives its own values (an edge's length, a circle's radius, diameter and arc angle, a face's area and a round face's radius, a corner's x, y, z); three or more edges give the total length, the largest gap between one edge and the next and the gap that closes the loop (0 and 0 for a closed loop), faces the total area; two add the distance and dX/dY/dZ between two corners or points, the minimum distance between two things, the angle between two straight edges or flat faces, and for two bodies (two instances of an assembly) the minimum distance and the distance between their centres. Values are exact, in mm, mm² and degrees; `units` says what the document shows. Example: {\"picks\": [{\"body\": 0, \"target\": \"edge\", \"index\": 0}, {\"body\": 0, \"target\": \"face\", \"index\": 2}]}",
        measure_cmd,
    );
}
