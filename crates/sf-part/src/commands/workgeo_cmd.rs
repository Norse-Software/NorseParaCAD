//! Work geometry as commands: a work axis, a work point and a user coordinate system are
//! features (`feature.add_work_axis`, `feature.add_work_point`, `feature.add_ucs`), the planes
//! come from `feature.add_workplane` with a `kind`, and `part.work_geometry` says where they all
//! are. A pattern uses them by name.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::Shape;

use super::add::register_add;
use super::fields::FeatureFields;
use super::model::{EdgeFilter, FaceFilter, PartShape, Pick, resolve_edges};
use super::state::{part_id, rebuilt};
use super::types::Expr;

const MODULE: &str = "part";

/// A point in space: `[x, y, z]` (each a number or an expression over the parameters), or the
/// name of a work point made by an earlier feature (`origin` is the origin).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PointArg {
    Name(String),
    Xyz([Expr; 3]),
}

fn e(text: &str) -> Expr {
    Expr::of(text)
}

// ---------------------------------------------------------------- work axis

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum AxisMode {
    /// Through the points `from` and `to`.
    #[default]
    TwoPoints,
    /// Along a straight `edge`, or through the centre of a circular one, square to it.
    Edge,
    /// The axis of a round `face` (cylinder, cone or torus).
    Cylinder,
    /// Where the planes `plane1` and `plane2` meet.
    Planes,
    /// Square to a `face` at the place nearest the point `at`.
    FaceNormal,
}

/// A construction axis: a line with a direction, for later features to turn about or to meet.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkAxisFields {
    #[serde(default)]
    pub mode: AxisMode,
    /// Mode two_points: the start of the axis, `[x, y, z]` or the name of a work point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<PointArg>,
    /// Mode two_points: a point further along the axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<PointArg>,
    /// Mode edge: the edge, by number (`{"index": 3}`), by a point near it (`{"near": [x, y, z]}`)
    /// or by a description (`{"where": {...}}`, as in model.edges). Straight or circular.
    #[serde(default, skip_serializing)]
    pub edge: Option<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub edge_ref: Option<Value>,
    /// Modes cylinder and face_normal: the face (as for `edge`, see model.faces).
    #[serde(default, skip_serializing)]
    pub face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face_ref: Option<Value>,
    /// Mode face_normal: the place on or near the face, `[x, y, z]` or a work point's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<PointArg>,
    /// Mode planes: the names of the two planes (`XY`, `XZ`, `YZ`, a work plane).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane2: Option<String>,
}

impl FeatureFields for WorkAxisFields {
    const TYPE: &'static str = "work_axis";
    const NAME: &'static str = "Work Axis";

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.face.iter().map(|p| ("face_ref", p)).collect()
    }

    fn curve_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        self.edge.iter().map(|p| ("edge_ref", p)).collect()
    }
}

// ---------------------------------------------------------------- work point

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum PointMode {
    /// A corner: the `start` or the `end` of an `edge`.
    #[default]
    Vertex,
    /// Halfway along an `edge`.
    Midpoint,
    /// On an `edge`, `distance` from its start (or from its end with `from_end`).
    OnEdge,
    /// Where the work axis `axis` meets the plane `plane`.
    AxisPlane,
    /// At typed coordinates, `xyz`.
    Xyz,
}

/// A construction point.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkPointFields {
    #[serde(default)]
    pub mode: PointMode,
    /// Modes vertex, midpoint, on_edge: the edge (as for a work axis).
    #[serde(default, skip_serializing)]
    pub edge: Option<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub edge_ref: Option<Value>,
    /// Mode vertex: `start` or `end` of the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// Mode on_edge: how far along the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance: Option<Expr>,
    /// Mode on_edge: measure the distance from the end of the edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_end: bool,
    /// Mode axis_plane: the axis (`X`, `Y`, `Z` or a work axis) and the plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane: Option<String>,
    /// Mode xyz: the position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xyz: Option<[Expr; 3]>,
}

impl FeatureFields for WorkPointFields {
    const TYPE: &'static str = "work_point";
    const NAME: &'static str = "Work Point";

    fn curve_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        self.edge.iter().map(|p| ("edge_ref", p)).collect()
    }
}

// ---------------------------------------------------------------- ucs

/// A user coordinate system: an origin and the directions of X and Y (Z follows). It brings three
/// planes with it, `<name> XY`, `<name> XZ` and `<name> YZ`, to draw sketches on, and a pattern can
/// be placed in it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UcsFields {
    /// The origin: `[x, y, z]` or the name of a work point.
    #[serde(default = "d_origin")]
    pub origin: PointArg,
    /// The direction of the X axis, `[x, y, z]` (the length does not matter).
    #[serde(default = "d_x")]
    pub x_dir: [Expr; 3],
    /// A direction in the XY plane; the Y axis is this made square to X.
    #[serde(default = "d_y")]
    pub y_dir: [Expr; 3],
}
fn d_origin() -> PointArg {
    PointArg::Xyz([e("0"), e("0"), e("0")])
}
fn d_x() -> [Expr; 3] {
    [e("1"), e("0"), e("0")]
}
fn d_y() -> [Expr; 3] {
    [e("0"), e("1"), e("0")]
}

impl FeatureFields for UcsFields {
    const TYPE: &'static str = "ucs";
    const NAME: &'static str = "UCS";
}

// ---------------------------------------------------------------- picks of edges

fn kernel_error(e: sf_kernel::KernelError) -> CommandError {
    CommandError::new("kernel_error", e.to_string())
}

/// One edge of any kind, picked, as a reference to keep and the edge itself: what a path, an axis
/// or a point on an edge is made from. A pick that fits several edges is refused.
pub fn capture_curve(
    built: &crate::Rebuilt,
    pick: &Pick<EdgeFilter>,
) -> Result<(Value, Shape), CommandError> {
    use sf_naming::{RefKind, RefSet};
    let Some(part) = PartShape::new(built)? else {
        return Err(CommandError::new(
            "no_body",
            "The part has no body at this point, so there is no edge to point at.",
        )
        .with_hint(
            "Add the feature that makes the body first, or give an `index` that is after it.",
        ));
    };
    let chosen = resolve_edges(&part, std::slice::from_ref(pick))?;
    if chosen.len() != 1 {
        return Err(CommandError::new(
            "ambiguous_pick",
            format!(
                "That description fits {} edges; one is needed.",
                chosen.len()
            ),
        )
        .with_hint("Add to the description, or use {\"index\": n} from model.edges."));
    }
    let edge = part.edge_pool[chosen[0]].clone();
    let mut set = RefSet::new();
    set.capture_from(&part.shape, RefKind::Edge, std::slice::from_ref(&edge))
        .map_err(kernel_error)?;
    let json = set.to_json().into_iter().next().unwrap_or(Value::Null);
    Ok((json, edge))
}

/// The edge fields of a kind of feature: the name the command takes, and the key the reference
/// is kept under.
pub fn curve_keys(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "workplane" => &[("about_edge", "about_ref")],
        "work_axis" | "work_point" => &[("edge", "edge_ref")],
        "pattern" => &[("path", "path_ref")],
        "face_edit" => &[("axis_edge", "axis_ref")],
        "hole" => &[("edge1", "edge1_ref"), ("edge2", "edge2_ref")],
        _ => &[],
    }
}

// ---------------------------------------------------------------- where it all is

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WhereInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

fn work_geometry(s: &mut Session, i: WhereInput) -> CommandResult {
    let doc = part_id(s, i.doc.as_deref())?;
    let (_, built) = rebuilt(s, Some(&doc))?;
    let planes: Vec<Value> = built
        .planes
        .values()
        .map(|p| json!({"name": p.name, "origin": p.origin, "normal": p.normal, "x_dir": p.xdir}))
        .collect();
    let axes: Vec<Value> = built
        .work
        .axes
        .iter()
        .map(|(n, a)| json!({"name": n, "origin": a.origin, "direction": a.dir}))
        .collect();
    let points: Vec<Value> = built
        .work
        .points
        .iter()
        .map(|(n, p)| json!({"name": n, "at": p}))
        .collect();
    let systems: Vec<Value> = built
        .work
        .ucs
        .iter()
        .map(|(n, u)| json!({"name": n, "origin": u.origin, "x": u.x, "y": u.y, "z": u.z}))
        .collect();
    Ok(Output::new(json!({
        "planes": planes, "axes": axes, "points": points, "coordinate_systems": systems,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    register_add::<WorkAxisFields>(
        r,
        "feature.add_work_axis",
        "Add a construction axis, named like the feature. `mode` two_points (`from`, `to`), edge (a straight edge, or a circular one: its centre, square to it), cylinder (the axis of a round `face`), planes (where `plane1` and `plane2` meet) or face_normal (square to a `face` at the place nearest `at`). Use it by name: a plane at an angle about it (feature.add_workplane kind angle, `about_axis`), a circular pattern round it (`about`), a work point where it meets a plane. part.work_geometry says where it is. Example: {\"name\": \"Hinge\", \"from\": [0, 5, 0], \"to\": [10, 5, 0]}",
    );
    register_add::<WorkPointFields>(
        r,
        "feature.add_work_point",
        "Add a construction point, named like the feature. `mode` vertex (the `start` or `end` of an `edge`), midpoint (halfway along an `edge`), on_edge (`distance` from the start of the `edge`, or from its end with `from_end`; an expression such as width / 4 follows the parameters), axis_plane (where the work axis `axis` meets the plane `plane`) or xyz (`xyz`). Use it by name as a point of a work axis, a plane through three points (feature.add_workplane kind three_points) or a coordinate system. Example: {\"mode\": \"on_edge\", \"edge\": {\"near\": [20, 0, 0]}, \"distance\": \"width / 4\"}",
    );
    register_add::<UcsFields>(
        r,
        "feature.add_ucs",
        "Add a user coordinate system: an `origin` (a point or a work point's name) and the directions `x_dir` and `y_dir` (Y is made square to X; Z follows). It brings the planes `<name> XY`, `<name> XZ` and `<name> YZ`, so sketch.new can draw on them, and a pattern can be `placement`-ed in it: its directions are the system's axes and a circular pattern turns about its origin (feature.add_pattern `placement`). Example: {\"origin\": [5, 5, 5], \"x_dir\": [0, 1, 0], \"y_dir\": [-1, 0, 0]}",
    );
    r.add(
        MODULE,
        "part.work_geometry",
        CommandKind::Read,
        "List the construction geometry of the part as it is built now: every plane (the three standard ones, work planes and the planes of coordinate systems) with origin, normal and X direction; the work axes (origin and direction); the work points; and the coordinate systems (origin and X, Y, Z axes).",
        work_geometry,
    );
}
