//! Drawing and constraining sketches. A sketch is a feature like any other; these
//! commands read its JSON, change it with the drawing and solving code of
//! `sf-sketch`, solve it with the part's parameters, and write it back.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_sketch::{Plane, Sketch, SolveOptions};

use super::model::{EdgeFilter, FaceFilter, PartShape, Pick, capture_face, resolve_edges};
use super::state::{
    feature_id, feature_type, features, features_mut, find, next_id, part_id, rebuilt,
    rebuilt_first, rebuilt_now, unique_name,
};
use super::types::FeatureRef;

mod infer;

const MODULE: &str = "sketch";

pub(super) type Pt = [f64; 2];

// ------------------------------------------------------------------ inputs

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The plane to draw on: `XY`, `XZ`, `YZ`, or the name of a work plane built before this sketch.
    /// `XY` when left out. Not together with `face`.
    plane: Option<String>,
    /// Draw on a flat face of the part instead: by number (`{"index": 3}`), by a point near it
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.faces), read
    /// against the part as it is at `index`. The sketch follows the face when the part changes.
    face: Option<Pick<FaceFilter>>,
    /// With `face`: the sketch looks at the face from outside, its normal pointing out of the part,
    /// so an extrusion grows outwards. Set this to look from inside instead: an extrusion then
    /// goes into the part.
    #[serde(default)]
    reverse: bool,
    /// With `face`: take the sketch's X and Y from the world (Y up) rather than from the face's
    /// own axes, which can stand a sketch on a side face on its head.
    #[serde(default = "yes")]
    upright: bool,
    /// The sketch's name. `Sketch` (numbered if taken) when left out.
    name: Option<String>,
    /// Where in the feature list to put it, counting from 0. At the end when left out.
    index: Option<usize>,
}
/// What every drawing command is told apart by: which sketch.
macro_rules! drawing_input {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty $(= $d:expr)?),* $(,)? }) => {
        $(#[$m])*
        #[derive(Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        struct $name {
            /// The part's document id. The active document when left out.
            doc: Option<String>,
            /// The sketch feature, by id or name.
            sketch: FeatureRef,
            $($(#[$fm])* $(#[serde(default = $d)])? $f: $t,)*
        }
    };
}
fn no() -> bool {
    false
}
fn yes() -> bool {
    true
}

drawing_input!(PointInput {
    /// Where, in the sketch's own coordinates (millimetres). Not needed with `midpoint_of` or `centre_of`.
    at: Option<Pt>,
    /// Hold it where it is.
    #[serde(default)]
    fixed: bool,
    /// Make a sketch point of its own (an entity): it can be picked, deleted, moved, mirrored and repeated like a curve.
    /// Without it only a bare point is added, for dimensions to measure between.
    entity: bool = "yes",
    /// A construction point guides the drawing; it is in no profile.
    #[serde(default)]
    construction: bool,
    /// Put the point on this line, circle, arc or ellipse (the entity id) and hold it there with a point-on-curve constraint.
    on_entity: Option<u64>,
    /// Put the point at the middle of this line and hold it there with a midpoint constraint.
    midpoint_of: Option<u64>,
    /// Make a point of the centre of this circle, arc or ellipse (it shares the centre point, so it moves with it).
    centre_of: Option<u64>,
    /// Make a sketch point of a point that is already there (the end of a line, say), by its point id.
    on_point: Option<u64>,
});
drawing_input!(ImportDxfInput {
    /// The DXF file (ASCII), relative to the project folder.
    path: String,
    /// The drawing's unit: `auto` (the file's own $INSUNITS, millimetres when it has none), `mm`, `cm`, `m`, `in` or `ft`.
    units: Option<String>,
    /// A further factor on every size and place, 1 when left out.
    scale: Option<f64>,
    /// Move everything by this much (millimetres, after the scaling).
    offset: Option<Pt>,
    /// Read only these layers. All when left out.
    #[serde(default)]
    layers: Vec<String>,
});
drawing_input!(Arc3Input {
    /// Where the arc starts.
    start: Pt,
    /// A place the arc passes through, between start and end.
    through: Pt,
    /// Where the arc ends.
    end: Pt,
    #[serde(default)]
    construction: bool,
});
drawing_input!(ArcTangentInput {
    /// The line or arc (entity id) the new arc continues from.
    from_entity: u64,
    /// True: leave from the end (last point) of that curve; false: from its start.
    at_end: bool = "yes",
    /// Where the new arc ends. The arc leaves tangent to the curve; the end must not lie on the tangent line.
    to: Pt,
    #[serde(default)]
    construction: bool,
});
drawing_input!(LineInput {
    from: Pt,
    to: Pt,
    /// Construction geometry guides the drawing but is not part of any profile.
    #[serde(default)]
    construction: bool,
    /// Join an end to a point already there, when they are at the same place.
    weld: bool = "yes",
    /// Add a horizontal or vertical constraint if the line is nearly so.
    #[serde(default)]
    auto_constrain: bool,
    /// Constraints and dimensions to add with what is drawn, in the same undo step: what the
    /// window inferred while it was drawn, and numbers typed while drawing. The new geometry is
    /// named by place (`{"new": 0}` the first entity drawn, `{"new": 0, "point": 1}` its second
    /// point), what was there by id. One that does not fit or would over-constrain the sketch is
    /// left out (a dimension is made a reference one); the answer's `inferred` says what became of each.
    #[serde(default)]
    infer: Vec<infer::Inferred>,
});
drawing_input!(PolylineInput {
    /// At least two points. Lines are drawn between them in order, joined end to end.
    points: Vec<Pt>,
    /// Close it with a line from the last point back to the first.
    #[serde(default)]
    closed: bool,
    #[serde(default)]
    construction: bool,
    #[serde(default)]
    auto_constrain: bool,
    /// Constraints and dimensions to add with what is drawn, in the same undo step: what the
    /// window inferred while it was drawn, and numbers typed while drawing. The new geometry is
    /// named by place (`{"new": 0}` the first entity drawn, `{"new": 0, "point": 1}` its second
    /// point), what was there by id. One that does not fit or would over-constrain the sketch is
    /// left out (a dimension is made a reference one); the answer's `inferred` says what became of each.
    #[serde(default)]
    infer: Vec<infer::Inferred>,
});
drawing_input!(CircleInput {
    center: Pt,
    radius: f64,
    #[serde(default)]
    construction: bool,
    /// Join the centre (and corners) to points already there at the same place, as a line's ends are joined:
    /// a shape drawn on the origin is then held there. Not joined when left out.
    #[serde(default)]
    weld: bool,
    /// Constraints and dimensions to add with what is drawn, in the same undo step: what the
    /// window inferred while it was drawn, and numbers typed while drawing. The new geometry is
    /// named by place (`{"new": 0}` the first entity drawn, `{"new": 0, "point": 1}` its second
    /// point), what was there by id. One that does not fit or would over-constrain the sketch is
    /// left out (a dimension is made a reference one); the answer's `inferred` says what became of each.
    #[serde(default)]
    infer: Vec<infer::Inferred>,
});
drawing_input!(ArcInput {
    center: Pt,
    radius: f64,
    /// Degrees from the sketch X axis, counter-clockwise.
    start_deg: f64,
    /// Degrees; the arc runs counter-clockwise from start to end.
    end_deg: f64,
    #[serde(default)]
    construction: bool,
    /// Join the centre (and corners) to points already there at the same place, as a line's ends are joined:
    /// a shape drawn on the origin is then held there. Not joined when left out.
    #[serde(default)]
    weld: bool,
    /// Constraints and dimensions to add with what is drawn, in the same undo step: what the
    /// window inferred while it was drawn, and numbers typed while drawing. The new geometry is
    /// named by place (`{"new": 0}` the first entity drawn, `{"new": 0, "point": 1}` its second
    /// point), what was there by id. One that does not fit or would over-constrain the sketch is
    /// left out (a dimension is made a reference one); the answer's `inferred` says what became of each.
    #[serde(default)]
    infer: Vec<infer::Inferred>,
});
drawing_input!(EllipseInput {
    center: Pt,
    /// The semi-axis along the major axis (the longer one), in mm.
    major_radius: f64,
    /// The semi-axis across it, in mm. Not larger than `major_radius`.
    minor_radius: f64,
    /// Degrees from the sketch X axis to the major axis, counter-clockwise. 0 when left out.
    #[serde(default)]
    rotation_deg: f64,
    #[serde(default)]
    construction: bool,
    /// Join the centre to a point already there at the same place, as a line's ends are joined:
    /// an ellipse drawn about the origin is then held there. Not joined when left out.
    #[serde(default)]
    weld: bool,
});
drawing_input!(EllipticArcInput {
    center: Pt,
    major_radius: f64,
    minor_radius: f64,
    /// Degrees from the sketch X axis to the major axis. 0 when left out.
    #[serde(default)]
    rotation_deg: f64,
    /// The parametric angle in degrees where the arc starts: the point is (a cos t, b sin t) in the ellipse's own axes.
    start_deg: f64,
    /// Where it ends; the arc runs counter-clockwise from start to end.
    end_deg: f64,
    #[serde(default)]
    construction: bool,
    /// Join the centre to a point already there at the same place (see `sketch.add_ellipse`).
    #[serde(default)]
    weld: bool,
});
drawing_input!(ParabolaInput {
    /// The vertex: where the curve turns.
    vertex: Pt,
    /// The focus. The axis runs from the vertex to the focus; their distance is the focal length f,
    /// and along its own axes the curve is u = v^2 / (4 f).
    focus: Pt,
    /// Where the curve starts, as a distance across its axis in mm (signed: plus is to the left looking from the vertex to the focus).
    start: f64,
    /// Where it ends, the same way.
    end: f64,
    #[serde(default)]
    construction: bool,
});
drawing_input!(HyperbolaInput {
    /// The centre (where the asymptotes cross).
    center: Pt,
    /// The vertex of the branch that is drawn: the end of the real semi-axis a.
    vertex: Pt,
    /// The conjugate semi-axis b, in mm: the asymptotes have the slope b / a.
    minor_radius: f64,
    /// Where the branch starts, as a distance across its axis in mm (signed: plus is to the left looking from the centre to the vertex).
    start: f64,
    /// Where it ends, the same way.
    end: f64,
    #[serde(default)]
    construction: bool,
});
drawing_input!(TextInput {
    /// The text to set. `\n` starts a new line.
    text: String,
    /// Where the baseline starts (the lower left of the first letter), in sketch mm.
    at: Pt,
    /// The height of a capital letter, in mm.
    height: f64,
    /// `Liberation Sans` (the default) or `Noto Sans`.
    font: Option<String>,
    #[serde(default)]
    bold: bool,
    #[serde(default)]
    italic: bool,
    /// Degrees from the sketch X axis to the direction the text runs. 0 when left out.
    #[serde(default)]
    angle_deg: f64,
});
drawing_input!(SetTextInput {
    /// The text entity (from sketch.add_text or sketch.info).
    entity: u64,
    text: Option<String>,
    /// The height of a capital letter, in mm.
    height: Option<f64>,
    font: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
});
drawing_input!(RectangleInput {
    /// One corner.
    corner1: Pt,
    /// The opposite corner. The four sides are joined, with horizontal and vertical constraints.
    corner2: Pt,
    /// Join the centre (and corners) to points already there at the same place, as a line's ends are joined:
    /// a shape drawn on the origin is then held there. Not joined when left out.
    #[serde(default)]
    weld: bool,
    /// Constraints and dimensions to add with what is drawn, in the same undo step: what the
    /// window inferred while it was drawn, and numbers typed while drawing. The new geometry is
    /// named by place (`{"new": 0}` the first entity drawn, `{"new": 0, "point": 1}` its second
    /// point), what was there by id. One that does not fit or would over-constrain the sketch is
    /// left out (a dimension is made a reference one); the answer's `inferred` says what became of each.
    #[serde(default)]
    infer: Vec<infer::Inferred>,
});
drawing_input!(RectangleCentreInput {
    center: Pt,
    /// A corner; the opposite corner is the mirror of it through the centre.
    corner: Pt,
    /// Join the centre (and corners) to points already there at the same place, as a line's ends are joined:
    /// a shape drawn on the origin is then held there. Not joined when left out.
    #[serde(default)]
    weld: bool,
    /// Constraints and dimensions to add with what is drawn, in the same undo step: what the
    /// window inferred while it was drawn, and numbers typed while drawing. The new geometry is
    /// named by place (`{"new": 0}` the first entity drawn, `{"new": 0, "point": 1}` its second
    /// point), what was there by id. One that does not fit or would over-constrain the sketch is
    /// left out (a dimension is made a reference one); the answer's `inferred` says what became of each.
    #[serde(default)]
    infer: Vec<infer::Inferred>,
});
drawing_input!(SlotInput {
    /// What the two points are, by `kind`: the centres of the two round ends (the default), the two
    /// outermost points of the slot, or the middle of the slot and the centre of one end.
    from: Pt,
    /// The second point (see `from`).
    to: Pt,
    /// The width across, which is also the diameter of the round ends.
    width: f64,
    /// `center_to_center` (default): `from` and `to` are the centres of the round ends. `overall`: they are the two
    /// outermost points, so the overall length is the distance between them. `center_point`: `from` is the middle of
    /// the slot and `to` the centre of one round end.
    kind: Option<String>,
    /// Join the centres (and the outermost points or the middle that were given) to points already there at the same
    /// place, as a line's ends are joined: a slot drawn on the origin is then held there. Not joined when left out.
    #[serde(default)]
    weld: bool,
});
drawing_input!(ArcSlotInput {
    /// The centre of the circle the slot is bent round.
    center: Pt,
    /// The radius of the middle line of the slot, in mm. Larger than half the width.
    radius: f64,
    /// Degrees from the sketch X axis, counter-clockwise, where the middle line starts.
    start_deg: f64,
    /// Degrees; the slot runs counter-clockwise from start to end.
    end_deg: f64,
    /// The width across, which is also the diameter of the round ends.
    width: f64,
    /// Join the centre and the middle line's ends to points already there at the same place. Not joined when left out.
    #[serde(default)]
    weld: bool,
});
drawing_input!(ArcSlot3Input {
    /// Where the middle line of the slot starts.
    start: Pt,
    /// A place the middle line passes through, between start and end.
    through: Pt,
    /// Where the middle line ends.
    end: Pt,
    /// The width across, which is also the diameter of the round ends.
    width: f64,
    /// Join the centre and the middle line's ends to points already there at the same place. Not joined when left out.
    #[serde(default)]
    weld: bool,
});
drawing_input!(PolygonInput {
    center: Pt,
    /// Distance from the centre to the corners.
    radius: f64,
    /// Number of sides, at least 3.
    sides: usize,
    /// Degrees to turn it from having a corner on the sketch X axis.
    #[serde(default)]
    rotation_deg: f64,
    /// Join the centre (and corners) to points already there at the same place, as a line's ends are joined:
    /// a shape drawn on the origin is then held there. Not joined when left out.
    #[serde(default)]
    weld: bool,
});
drawing_input!(SplineInput {
    /// At least two points the curve passes through.
    points: Vec<Pt>,
    #[serde(default)]
    construction: bool,
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Kind {
    /// Two points at one place. points: 2.
    Coincident,
    /// A line level with the sketch X axis (entities: 1 line), or two points level with each other (points: 2).
    Horizontal,
    /// A line level with the sketch Y axis (entities: 1 line), or two points upright with each other (points: 2).
    Vertical,
    /// entities: 2 lines.
    Parallel,
    /// entities: 2 lines.
    Perpendicular,
    /// Same length (lines) or same radius (circles, arcs). entities: 2.
    Equal,
    /// Straight-line distance. points: 2. Needs `value` or `expression`, in mm.
    Distance,
    /// Distance along X from the first point to the second. points: 2. value or expression.
    DistanceX,
    /// Distance along Y from the first point to the second. points: 2. value or expression.
    DistanceY,
    /// A point's distance from a line, measured square onto it. points: 3 (the point, then the line's two ends). value or expression.
    DistancePl,
    /// Difference of the radii of two circles or arcs. entities: 2. value or expression.
    DistanceRadial,
    /// entities: 1 circle or arc. value or expression, in mm.
    Radius,
    /// entities: 1 circle or arc. value or expression, in mm.
    Diameter,
    /// A point on a line, circle, arc, ellipse, parabola or hyperbola. points: 1, entities: 1.
    PointOn,
    /// A line and a circle/arc, two circles/arcs, or a line and a parabola/hyperbola, touching. entities: 2.
    Tangent,
    /// Angle from the first line to the second, counter-clockwise. entities: 2 lines. value or expression, in degrees.
    Angle,
    /// Two points mirrored in a line. points: 2, entities: 1 line.
    Symmetric,
    /// Hold points where they are. points and/or entities: at least one.
    Fix,
    /// Same as fix.
    Ground,
    /// Circles or arcs with one centre. entities: 2.
    Concentric,
    /// A point at the middle of a line. points: 1, entities: 1 line.
    Midpoint,
    /// Two lines on one straight line. entities: 2 lines.
    Collinear,
    /// The major semi-axis of an ellipse or elliptic arc, or the real semi-axis a of a hyperbola. entities: 1. value or expression, in mm.
    RadiusMajor,
    /// The minor semi-axis of an ellipse or elliptic arc, or the conjugate semi-axis b of a hyperbola. entities: 1. value or expression, in mm.
    RadiusMinor,
    /// The length along an arc (radius times the angle it spans). entities: 1 arc. value or expression, in mm.
    ArcLength,
    /// Twice a point's distance from a line (the axis): the width of a profile that is drawn on one side of its axis. points: 1, entities: 1 line. value or expression, in mm.
    DistanceSym,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Coincident => "coincident",
            Kind::Horizontal => "horizontal",
            Kind::Vertical => "vertical",
            Kind::Parallel => "parallel",
            Kind::Perpendicular => "perpendicular",
            Kind::Equal => "equal",
            Kind::Distance => "distance",
            Kind::DistanceX => "distance_x",
            Kind::DistanceY => "distance_y",
            Kind::DistancePl => "distance_pl",
            Kind::DistanceRadial => "distance_radial",
            Kind::Radius => "radius",
            Kind::Diameter => "diameter",
            Kind::PointOn => "point_on",
            Kind::Tangent => "tangent",
            Kind::Angle => "angle",
            Kind::Symmetric => "symmetric",
            Kind::Fix => "fix",
            Kind::Ground => "ground",
            Kind::Concentric => "concentric",
            Kind::Midpoint => "midpoint",
            Kind::Collinear => "collinear",
            Kind::RadiusMajor => "radius_major",
            Kind::RadiusMinor => "radius_minor",
            Kind::ArcLength => "arc_length",
            Kind::DistanceSym => "distance_sym",
        }
    }

    /// How many points, how many entities, and whether it carries a number.
    fn shape(self) -> (usize, usize, bool) {
        match self {
            Kind::Coincident => (2, 0, false),
            Kind::Horizontal | Kind::Vertical => (0, 1, false),
            Kind::Parallel | Kind::Perpendicular | Kind::Equal | Kind::Collinear => (0, 2, false),
            Kind::Concentric | Kind::Tangent => (0, 2, false),
            Kind::Distance | Kind::DistanceX | Kind::DistanceY => (2, 0, true),
            Kind::DistancePl => (3, 0, true),
            Kind::DistanceRadial => (0, 2, true),
            Kind::Radius
            | Kind::Diameter
            | Kind::RadiusMajor
            | Kind::RadiusMinor
            | Kind::ArcLength => (0, 1, true),
            Kind::DistanceSym => (1, 1, true),
            Kind::PointOn | Kind::Midpoint => (1, 1, false),
            Kind::Angle => (0, 2, true),
            Kind::Symmetric => (2, 1, false),
            Kind::Fix | Kind::Ground => (0, 0, false),
        }
    }
}

drawing_input!(ConstrainInput {
    kind: Kind,
    /// Point ids (from the drawing commands or sketch.info).
    #[serde(default)]
    points: Vec<u64>,
    /// Entity ids (lines, circles, arcs).
    #[serde(default)]
    entities: Vec<u64>,
    /// Use the sketch's X or Y axis as one more line (point_on, symmetric, collinear, parallel,
    /// perpendicular, tangent): a fixed construction line along it is made if there is none.
    axis: Option<AxisName>,
    /// The number, for a dimension: millimetres, or degrees for an angle.
    value: Option<f64>,
    /// An expression over the part's parameters, instead of a fixed number: the dimension then follows them.
    expression: Option<String>,
    /// False makes a reference dimension: it is shown in brackets, never constrains, and always shows what the
    /// geometry measures (so `value` may be left out). True when left out.
    driving: Option<bool>,
    /// For an angle: which of the four corners the two lines make it measures, 0 to 3, as the rays that bound it
    /// (from where the lines cross, along a line's direction `+` or against it `-`): 0 = (+first, +second),
    /// 1 = (-first, +second), 2 = (-first, -second), 3 = (+first, -second). The number is then that corner's angle
    /// (0 to 180), or for a number above 180 the rest of the turn. Left out: the turn from the first line's direction to
    /// the second's, as before.
    quadrant: Option<u8>,
    /// For a dimension: where its number stands on the drawing, in millimetres from the middle
    /// of what is measured. Placed beside the geometry when left out.
    label: Option<Pt>,
    /// For a driving dimension: when it would over-constrain the sketch (it repeats what the other constraints
    /// already hold, or fights them), make it a reference dimension instead, as a drafting tool does. The answer
    /// then has `made_reference: true`. Off when left out.
    #[serde(default)]
    reference_if_over: bool,
    /// For a driving dimension that would over-constrain the sketch, what to do (wins over
    /// `reference_if_over`): `reference` makes it a reference dimension (`made_reference: true`);
    /// `replace` keeps it driving and takes out the constraints it repeats or fights (the answer
    /// names them in `replaced`); `ask` changes nothing and refuses with the code
    /// `would_over_constrain`, naming those constraints in `details.others`, so the caller can ask
    /// the person and send the dimension again with `reference` or `replace`.
    if_over: Option<IfOver>,
});

/// One of the sketch's own axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum AxisName {
    X,
    Y,
}

/// The fixed construction line along an axis of the sketch, made (from the origin) when the
/// sketch has none yet.
fn axis_line(s: &mut Sketch, axis: AxisName) -> u64 {
    let across = |p: &sf_sketch::Point| match axis {
        AxisName::X => p.y,
        AxisName::Y => p.x,
    };
    let held = |id: &u64| {
        s.points
            .get(id)
            .is_some_and(|p| (p.fixed || p.origin) && across(p).abs() < 1e-9)
    };
    let there = s
        .entities
        .values()
        .find(|e| e.kind == "line" && e.construction && e.points.iter().all(held))
        .map(|e| e.id);
    if let Some(id) = there {
        return id;
    }
    let from = s.ensure_origin_point();
    let to = match axis {
        AxisName::X => s.add_point(100.0, 0.0, true),
        AxisName::Y => s.add_point(0.0, 100.0, true),
    };
    s.add_line_ids(from, to, true)
}

/// What `sketch.constrain` does with a driving dimension that would over-constrain the sketch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum IfOver {
    Reference,
    Replace,
    Ask,
}

/// The constraints a new constraint `id` repeats or fights: with the sketch not solving, the
/// conflicting set the solver found; else those that repeat the others. Without `id` itself;
/// driving dimensions first (they are what a person means to replace), then the others.
fn over_culprits(sk: &Sketch, id: u64, options: &SolveOptions) -> Vec<u64> {
    let mut probe = sk.clone();
    let mut found = if probe.solve(options) {
        probe.redundant(options)
    } else {
        probe.conflicting.clone()
    };
    found.retain(|c| *c != id && sk.constraints.get(c).is_some_and(|c| c.driving));
    found.sort_by_key(|c| {
        !sk.constraints
            .get(c)
            .is_some_and(sf_sketch::Constraint::is_dimension)
    });
    found
}

/// How a constraint is named to a person: a dimension by its name (d3), the others by what
/// they hold.
fn constraint_words(sk: &Sketch, id: u64) -> String {
    match sk.constraints.get(&id) {
        Some(c) if c.is_dimension() && !c.name.is_empty() => c.name.clone(),
        Some(c) => sk.describe_constraint(c),
        None => format!("constraint {id}"),
    }
}
drawing_input!(DimensionInput {
    /// The constraint id of a dimension.
    constraint: u64,
    value: Option<f64>,
    expression: Option<String>,
    /// For an angle: move it to another of the four corners (0 to 3, see `sketch.constrain`).
    quadrant: Option<u8>,
    /// Where the number stands on the drawing: millimetres from the middle of what is measured.
    label: Option<Pt>,
});
drawing_input!(RemoveEntityInput {
    /// The entity id. Constraints that used it go with it, and points nothing else uses.
    entity: u64,
});
drawing_input!(RemoveConstraintInput { constraint: u64 });
drawing_input!(DrivingInput {
    constraint: u64,
    /// True: the dimension drives the geometry. False: it only reports what the geometry is (a reference dimension).
    driving: bool = "yes",
});
drawing_input!(MoveInput {
    point: u64,
    /// Where to drag it. Constraints still hold; the point goes as close as they allow.
    to: Pt,
});
drawing_input!(InfoInput {});
drawing_input!(SetPlaneInput {
    /// The plane to move the sketch to: `XY`, `XZ`, `YZ`, or the name of a work plane (or a plane of
    /// a coordinate system) built before the sketch. Not together with `face`.
    plane: Option<String>,
    /// A flat face of the part instead, as in sketch.new, read against the part as it is just
    /// before the sketch. The sketch then follows the face when the part changes.
    face: Option<Pick<FaceFilter>>,
    /// With `face`: look at the face from inside (see sketch.new).
    reverse: bool = "no",
    /// With `face`: take X and Y from the world (see sketch.new).
    upright: bool = "yes",
});
drawing_input!(ProjectInput {
    /// The edges to project, by number (`{"index": 3}`), by a point near the edge
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.edges), read
    /// against the part as it is just before this sketch.
    edges: Vec<Pick<EdgeFilter>>,
    /// Make the projected curves construction geometry: guides that are not part of the profile.
    construction: bool = "no",
});

// ------------------------------------------------------------------ the work

pub(super) fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", message)
}

fn sketch_error(e: sf_sketch::SketchError) -> CommandError {
    invalid(e.to_string())
}

fn sketch_status(s: &Sketch, converged: bool) -> Value {
    json!({
        "degrees_of_freedom": s.dof,
        "fully_constrained": s.dof == 0 && converged,
        "solved": converged,
        "message": s.solve_message,
        "conflicting_constraints": s.conflicting,
        "conflicts": s.conflicting.iter().filter_map(|id| s.constraints.get(id)).map(|c| json!({
            "constraint": c.id, "name": c.name, "kind": c.kind, "description": s.describe_constraint(c),
        })).collect::<Vec<_>>(),
        "free_points": s.free_points,
        "free_radii": s.free_radii,
    })
}

/// Read a sketch feature, let `op` change it, solve it with the part's parameters
/// and write it back.
pub(super) fn edit(
    session: &mut Session,
    doc: Option<&str>,
    which: &FeatureRef,
    op: impl FnOnce(&mut Sketch, &mut SolveOptions) -> Result<Value, CommandError>,
) -> CommandResult {
    let doc = part_id(session, doc)?;
    let (at, id, mut sketch, scope) = {
        let (_, e) = session.entry(Some(&doc))?;
        let list = features(&e.doc.model);
        let at = find(list, which)?;
        let f = &list[at];
        if feature_type(f) != "sketch" {
            return Err(CommandError::new(
                "not_a_sketch",
                format!("`{which}` is a {} feature, not a sketch.", feature_type(f)),
            )
            .with_hint("Use the id of a sketch feature (see document.info)."));
        }
        let sketch =
            Sketch::from_json(f.get("sketch").unwrap_or(&Value::Null)).map_err(sketch_error)?;
        (at, feature_id(f), sketch, e.doc.parameters().scope())
    };
    let mut options = SolveOptions {
        scope,
        ..SolveOptions::default()
    };
    let mut result = op(&mut sketch, &mut options)?;
    let converged = sketch.solve(&options);
    let status = sketch_status(&sketch, converged);
    let written = sketch.to_json();
    let feature = features_mut(&mut session.document_mut(Some(&doc))?.model)
        .get_mut(at)
        .and_then(Value::as_object_mut)
        .expect("found above");
    feature.insert("sketch".into(), written);

    if !result.is_object() {
        result = json!({});
    }
    result["sketch"] = json!(id);
    result["status"] = status;
    let mut out = Output::new(result);
    if !converged {
        out = out.with_warning(format!(
            "The sketch did not solve: {}",
            sketch.solve_message
        ));
    } else if !sketch.conflicting.is_empty() {
        out = out.with_warning(format!(
            "The constraints {:?} conflict with the others: {}",
            sketch.conflicting, sketch.solve_message
        ));
    }
    Ok(out)
}

/// The ids of what a drawing call made: the entities, and every point they use.
/// What a drawing command answers, with the constraints it was asked to add along with what it
/// drew (`infer`, see `infer::add_inferred`) and what became of them.
fn made_with(
    s: &mut Sketch,
    entities: &[u64],
    wanted: &[infer::Inferred],
    options: &SolveOptions,
) -> Result<Value, CommandError> {
    let mut v = made(s, entities);
    if !wanted.is_empty() {
        v["inferred"] = infer::add_inferred(s, entities, wanted, options)?;
    }
    Ok(v)
}

pub(super) fn made(s: &Sketch, entities: &[u64]) -> Value {
    let mut points: Vec<u64> = Vec::new();
    for id in entities {
        if let Some(e) = s.entities.get(id) {
            for p in &e.points {
                if !points.contains(p) {
                    points.push(*p);
                }
            }
        }
    }
    json!({"entities": entities, "points": points})
}

fn new_sketch(session: &mut Session, i: NewInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let count = features(&session.document_mut(Some(&doc))?.model).len();
    let index = i.index.unwrap_or(count);
    if index > count {
        return Err(invalid(format!(
            "index {index} is past the end: the part has {count} features."
        )));
    }
    // where it sits: on a plane by name, or on a face of the part as it is at this place
    let mut flip = false;
    let (plane, plane_name, face_ref) = if let Some(pick) = &i.face {
        if i.plane.is_some() {
            return Err(invalid("Give `plane` or `face`, not both."));
        }
        let before = rebuilt_first(session, Some(&doc), index)?;
        let (reference, face) = capture_face(&before, pick)?;
        let Some(mut plane) = crate::planes::plane_from_face(&face) else {
            return Err(CommandError::new(
                "not_flat",
                "That face is not flat, so a sketch cannot be drawn on it.",
            )
            .with_hint("Pick a flat face: its type is `plane` in model.faces."));
        };
        // a face's own axis points out of the part on some faces and into it on others;
        // the sketch looks at the face from outside unless it is asked to look from inside
        flip = face.is_reversed() != i.reverse;
        if flip {
            plane = crate::planes::reversed_plane(&plane);
        }
        if i.upright {
            plane = crate::planes::upright_plane(&plane);
        }
        (plane, "Face".to_owned(), Some(reference))
    } else {
        let wanted = i.plane.clone().unwrap_or_else(|| "XY".to_owned());
        let built = rebuilt_now(session, &doc)?;
        let Some(base) = built.planes.get(&wanted) else {
            let names: Vec<&str> = built.planes.keys().map(String::as_str).collect();
            return Err(CommandError::new(
                "unknown_plane",
                format!("There is no plane `{wanted}`."),
            )
            .with_hint(format!("The planes are: {}.", names.join(", "))));
        };
        // named for the plane, so a rebuild puts it on that plane as it is then
        let plane =
            Plane::new(base.origin, base.normal, base.xdir, &wanted).map_err(sketch_error)?;
        (plane, wanted, None)
    };

    let model = &mut session.document_mut(Some(&doc))?.model;
    let name = unique_name(features(model), i.name.as_deref().unwrap_or("Sketch"));
    let id = next_id(model);
    let mut sketch = Sketch::new(plane, &name);
    sketch.ensure_origin_point();
    let mut feature = Map::new();
    feature.insert("id".into(), json!(id));
    feature.insert("name".into(), json!(name));
    feature.insert("type".into(), json!("sketch"));
    feature.insert("suppressed".into(), json!(false));
    feature.insert("sketch".into(), sketch.to_json());
    feature.insert("shared".into(), json!(false));
    if let Some(reference) = face_ref {
        feature.insert("face_ref".into(), reference);
        if flip {
            feature.insert("reverse_face".into(), json!(true));
        }
        if i.upright {
            feature.insert("upright_frame".into(), json!(true));
        }
    }
    features_mut(model).insert(index, Value::Object(feature));

    let origin = sketch.origin_point().map(|p| p.id);
    let mut out = json!({
        "sketch": id, "name": name, "plane": plane_name, "index": index, "origin_point": origin,
    });
    if i.face.is_some() {
        out["frame"] = json!({
            "origin": sketch.plane.origin, "normal": sketch.plane.normal, "x": sketch.plane.xdir,
        });
    }
    Ok(Output::new(out))
}

/// Move a sketch to another plane or face (Redefine Sketch Plane). Its curves, constraints and
/// dimensions stay as they are in the sketch's own X and Y; only where the sketch stands in space
/// changes, and every feature built from it follows.
fn set_plane(session: &mut Session, i: SetPlaneInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let (at, id) = {
        let list = features(&session.document_mut(Some(&doc))?.model);
        let at = find(list, &i.sketch)?;
        let f = &list[at];
        if feature_type(f) != "sketch" {
            return Err(CommandError::new(
                "not_a_sketch",
                format!(
                    "`{}` is a {} feature, not a sketch.",
                    i.sketch,
                    feature_type(f)
                ),
            )
            .with_hint("Use the id of a sketch feature (see document.info)."));
        }
        (at, feature_id(f))
    };
    // only what is built before the sketch can carry it
    let before = rebuilt_first(session, Some(&doc), at)?;
    let mut flip = false;
    let (plane, plane_name, face_ref) = match (&i.plane, &i.face) {
        (Some(_), Some(_)) => return Err(invalid("Give `plane` or `face`, not both.")),
        (None, None) => return Err(invalid("Give the new `plane` (or a `face`).")),
        (None, Some(pick)) => {
            let (reference, face) = capture_face(&before, pick)?;
            let Some(mut plane) = crate::planes::plane_from_face(&face) else {
                return Err(CommandError::new(
                    "not_flat",
                    "That face is not flat, so a sketch cannot be drawn on it.",
                )
                .with_hint("Pick a flat face: its type is `plane` in model.faces."));
            };
            flip = face.is_reversed() != i.reverse;
            if flip {
                plane = crate::planes::reversed_plane(&plane);
            }
            if i.upright {
                plane = crate::planes::upright_plane(&plane);
            }
            (plane, "Face".to_owned(), Some(reference))
        }
        (Some(wanted), None) => {
            let Some(base) = before.planes.get(wanted) else {
                let names: Vec<&str> = before.planes.keys().map(String::as_str).collect();
                let later = rebuilt_now(session, &doc)?.planes.contains_key(wanted);
                let hint = if later {
                    format!(
                        "`{wanted}` is made after this sketch. Move the sketch below it in the \
                         Model tree first (feature.move). The planes before it are: {}.",
                        names.join(", ")
                    )
                } else {
                    format!("The planes are: {}.", names.join(", "))
                };
                return Err(CommandError::new(
                    "unknown_plane",
                    format!("There is no plane `{wanted}` before this sketch."),
                )
                .with_hint(hint));
            };
            let plane =
                Plane::new(base.origin, base.normal, base.xdir, wanted).map_err(sketch_error)?;
            (plane, wanted.clone(), None)
        }
    };
    let feature = features_mut(&mut session.document_mut(Some(&doc))?.model)
        .get_mut(at)
        .and_then(Value::as_object_mut)
        .expect("found above");
    let mut sketch =
        Sketch::from_json(feature.get("sketch").unwrap_or(&Value::Null)).map_err(sketch_error)?;
    sketch.plane = plane;
    feature.insert("sketch".into(), sketch.to_json());
    for k in ["face_ref", "reverse_face", "upright_frame"] {
        feature.remove(k);
    }
    if let Some(reference) = face_ref {
        feature.insert("face_ref".into(), reference);
        if flip {
            feature.insert("reverse_face".into(), json!(true));
        }
        if i.upright {
            feature.insert("upright_frame".into(), json!(true));
        }
    }
    let p = &sketch.plane;
    Ok(Output::new(json!({
        "sketch": id, "plane": plane_name,
        "frame": {"origin": p.origin, "normal": p.normal, "x": p.xdir},
    })))
}

pub(super) fn positive(what: &str, x: f64) -> Result<(), CommandError> {
    if x.is_finite() && x > 0.0 {
        Ok(())
    } else {
        Err(invalid(format!(
            "{what} must be a positive number, not {x}."
        )))
    }
}

pub(super) fn finite(what: &str, p: Pt) -> Result<(), CommandError> {
    if p.iter().all(|c| c.is_finite()) {
        Ok(())
    } else {
        Err(invalid(format!("{what} must be two numbers.")))
    }
}

/// Two points held level or upright with each other (no line runs between them): the other
/// way `horizontal` and `vertical` are given, besides one line.
fn lined_up(kind: Kind, points: &[u64], entities: &[u64]) -> bool {
    matches!(kind, Kind::Horizontal | Kind::Vertical) && points.len() == 2 && entities.is_empty()
}

fn constrain(s: &mut Sketch, i: &ConstrainInput) -> Result<Value, CommandError> {
    let (np, ne, valued) = i.kind.shape();
    let name = i.kind.name();
    let fixing = matches!(i.kind, Kind::Fix | Kind::Ground);
    if fixing {
        if i.points.is_empty() && i.entities.is_empty() {
            return Err(invalid(format!(
                "`{name}` needs points or entities to hold."
            )));
        }
    } else if !lined_up(i.kind, &i.points, &i.entities)
        && (i.points.len() != np || i.entities.len() != ne)
    {
        return Err(invalid(format!(
            "`{name}` takes {np} point(s) and {ne} entit{}, but was given {} and {}.",
            if ne == 1 { "y" } else { "ies" },
            i.points.len(),
            i.entities.len()
        ))
        .with_hint("See the kind's description in the input schema."));
    }
    for p in &i.points {
        if !s.points.contains_key(p) {
            return Err(
                invalid(format!("There is no point {p}.")).with_hint("List them with sketch.info.")
            );
        }
    }
    for e in &i.entities {
        if !s.entities.contains_key(e) {
            return Err(invalid(format!("There is no entity {e}."))
                .with_hint("List them with sketch.info."));
        }
    }
    if lined_up(i.kind, &i.points, &i.entities) && i.points[0] == i.points[1] {
        return Err(invalid(format!(
            "`{name}` with two points needs two different points."
        )));
    }
    let line = |e: &u64| s.entities[e].kind == "line";
    // a text's baseline (its two points) stands in for a line where only the direction matters
    let baseline = |e: &u64| matches!(s.entities[e].kind.as_str(), "line" | "text");
    let round = |e: &u64| matches!(s.entities[e].kind.as_str(), "circle" | "arc");
    let oval = |e: &u64| sf_sketch::is_ellipse(&s.entities[e].kind);
    let conic = |e: &u64| sf_sketch::is_conic(&s.entities[e].kind);
    let hyperbola = |e: &u64| s.entities[e].kind == "hyperbola";
    let ok = match i.kind {
        Kind::Horizontal | Kind::Vertical => i.entities.iter().all(baseline),
        Kind::Midpoint | Kind::Symmetric | Kind::DistanceSym => i.entities.iter().all(line),
        Kind::Parallel | Kind::Perpendicular | Kind::Collinear | Kind::Angle => {
            i.entities.iter().all(baseline)
        }
        Kind::Radius | Kind::Diameter | Kind::DistanceRadial => i.entities.iter().all(round),
        Kind::Concentric => i.entities.iter().all(|e| round(e) || oval(e)),
        Kind::RadiusMajor | Kind::RadiusMinor => i.entities.iter().all(|e| oval(e) || hyperbola(e)),
        Kind::ArcLength => i.entities.iter().all(|e| s.entities[e].kind == "arc"),
        Kind::Tangent => {
            let lines = i.entities.iter().filter(|e| line(e)).count();
            let conics = i.entities.iter().filter(|e| conic(e)).count();
            lines <= 1
                && (conics == 0 || (conics == 1 && lines == 1))
                && i.entities.iter().all(|e| line(e) || round(e) || conic(e))
        }
        Kind::Equal => i.entities.iter().all(line) || i.entities.iter().all(round),
        Kind::PointOn => i
            .entities
            .iter()
            .all(|e| line(e) || round(e) || oval(e) || conic(e)),
        _ => true,
    };
    if !ok {
        return Err(invalid(format!(
            "`{name}` does not fit these entities: {}.",
            i.entities
                .iter()
                .map(|e| format!("{e} is a {}", s.entities[e].kind))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let expression = i.expression.as_deref().unwrap_or("");
    let reference = i.driving == Some(false);
    if valued && i.value.is_none() && expression.is_empty() && !reference {
        return Err(invalid(format!(
            "`{name}` is a dimension: give `value` (or an `expression`)."
        )));
    }
    if !valued && (i.value.is_some() || !expression.is_empty()) {
        return Err(invalid(format!(
            "`{name}` carries no number; leave out `value` and `expression`."
        )));
    }
    if let Some(q) = i.quadrant {
        if !matches!(i.kind, Kind::Angle) {
            return Err(invalid("`quadrant` only belongs to an `angle`."));
        }
        if q > 3 {
            return Err(invalid("`quadrant` is 0, 1, 2 or 3."));
        }
    }
    let id = s
        .add_constraint(
            name,
            &i.points,
            &i.entities,
            i.value.unwrap_or(0.0),
            expression,
        )
        .map_err(sketch_error)?;
    if let Some(q) = i.quadrant
        && let Some(c) = s.constraints.get_mut(&id)
    {
        c.extra.insert("quadrant".into(), json!(q));
    }
    if let Some(l) = i.label
        && let Some(c) = s.constraints.get_mut(&id)
    {
        c.label_offset = l;
    }
    if reference {
        if !valued {
            return Err(invalid(format!(
                "`{name}` carries no number, so it cannot be a reference dimension."
            )));
        }
        if let Some(c) = s.constraints.get_mut(&id) {
            c.driving = false;
        }
        s.refresh_reference_values();
    }
    let named = s.constraints[&id].name.clone();
    Ok(
        json!({"constraint": id, "name": (!named.is_empty()).then_some(named), "driving": !reference}),
    )
}

/// A text as the commands ask for it, checked.
fn text_style(
    text: &str,
    height: f64,
    font: Option<&str>,
    bold: bool,
    italic: bool,
) -> Result<sf_sketch::TextStyle, CommandError> {
    let style = sf_sketch::TextStyle {
        string: text.to_owned(),
        height,
        font: font.unwrap_or(sf_sketch::FONTS[0]).to_owned(),
        bold,
        italic,
    };
    sf_sketch::check_style(&style).map_err(invalid)?;
    Ok(style)
}

/// What a text is now: its string, height and width, and how many letters it has.
fn text_value(s: &Sketch, id: u64) -> Value {
    let Some(t) = s.text_style(id) else {
        return Value::Null;
    };
    json!({"text": t.string, "height": t.height, "font": t.font, "bold": t.bold, "italic": t.italic,
           "width": sf_sketch::text_width(&t).unwrap_or(0.0), "letters": s.text_shapes(id).len()})
}

fn describe_entity(s: &Sketch, id: u64) -> Value {
    let e = &s.entities[&id];
    let xy = |pid: &u64| s.points.get(pid).map(|p| json!([p.x, p.y]));
    let mut v =
        json!({"id": id, "kind": e.kind, "points": e.points, "construction": e.construction});
    match e.kind.as_str() {
        "line" => {
            v["from"] = e.points.first().and_then(xy).unwrap_or(Value::Null);
            v["to"] = e.points.get(1).and_then(xy).unwrap_or(Value::Null);
            if let (Some(a), Some(b)) = (
                e.points.first().and_then(|p| s.points.get(p)),
                e.points.get(1).and_then(|p| s.points.get(p)),
            ) {
                v["length"] = json!((b.x - a.x).hypot(b.y - a.y));
            }
        }
        "text" => {
            v["from"] = e.points.first().and_then(xy).unwrap_or(Value::Null);
            v["to"] = e.points.get(1).and_then(xy).unwrap_or(Value::Null);
            if let Some(t) = s.text_style(id) {
                v["text"] = json!(t.string);
                v["height"] = json!(t.height);
                v["font"] = json!(t.font);
                v["bold"] = json!(t.bold);
                v["italic"] = json!(t.italic);
                v["width"] = json!(sf_sketch::text_width(&t).unwrap_or(0.0));
            }
            let shapes = s.text_shapes(id);
            v["letters"] = json!(shapes.len());
            // the loops of the letters, for the window to draw
            v["loops"] = json!(
                shapes
                    .iter()
                    .flat_map(|sh| std::iter::once(&sh.outer).chain(sh.holes.iter()))
                    .map(|l| l.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            );
        }
        "circle" => {
            v["center"] = e.points.first().and_then(xy).unwrap_or(Value::Null);
            v["radius"] = json!(e.radius);
        }
        "arc" => {
            v["center"] = e.points.first().and_then(xy).unwrap_or(Value::Null);
            v["radius"] = json!(e.radius);
            if let Some((a0, a1)) = s.arc_angles(id) {
                v["start_deg"] = json!(a0.to_degrees());
                v["end_deg"] = json!(a1.to_degrees());
            }
        }
        "ellipse" | "elliptic_arc" => {
            if let Some((c, a, b, rot)) = s.ellipse_frame(id) {
                v["center"] = json!(c);
                v["major_radius"] = json!(a);
                v["minor_radius"] = json!(b);
                v["rotation_deg"] = json!(rot.to_degrees());
            }
            if let Some((t0, t1)) = s.elliptic_angles(id) {
                v["start_deg"] = json!(t0.to_degrees());
                v["end_deg"] = json!(t1.to_degrees());
            }
        }
        "parabola" | "hyperbola" => {
            if let Some(f) = s.conic_frame(id) {
                let first = if e.kind == "parabola" {
                    "vertex"
                } else {
                    "center"
                };
                v[first] = json!(f.origin);
                if e.kind == "parabola" {
                    v["focus"] = json!(f.focus());
                    v["focal_length"] = json!(f.size);
                } else {
                    v["vertex"] = e.points.get(1).and_then(xy).unwrap_or(Value::Null);
                    v["major_radius"] = json!(f.size);
                    v["minor_radius"] = json!(f.b);
                    v["focus"] = json!(f.focus());
                }
                v["rotation_deg"] = json!(f.axis[1].atan2(f.axis[0]).to_degrees());
                if let Some((v0, v1)) = s.conic_range(id) {
                    v["start"] = json!(v0);
                    v["end"] = json!(v1);
                    // the curve cut fine, for the window to draw and pick
                    v["samples"] = json!(f.samples(v0, v1, 64));
                }
            }
        }
        "point" => {
            v["at"] = e.points.first().and_then(xy).unwrap_or(Value::Null);
        }
        "spline" => {
            v["through"] = Value::Array(e.points.iter().filter_map(xy).collect());
        }
        _ => {}
    }
    v
}

fn info(session: &mut Session, i: InfoInput) -> CommandResult {
    let (doc, built) = rebuilt(session, i.doc.as_deref())?;
    let (_, entry) = session.entry(Some(&doc))?;
    let list = features(&entry.doc.model);
    let at = find(list, &i.sketch)?;
    let f = &list[at];
    if feature_type(f) != "sketch" {
        return Err(CommandError::new(
            "not_a_sketch",
            format!("`{}` is not a sketch.", i.sketch),
        ));
    }
    let id = feature_id(f);
    let mut s = Sketch::from_json(f.get("sketch").unwrap_or(&Value::Null)).map_err(sketch_error)?;
    // what is projected from the model has moved with it since the sketch was drawn: show it
    // where the last rebuild put it, and whether it could be followed
    if !s.projections.is_empty()
        && let Some(b) = built.sketches.get(&id)
    {
        s = b.clone();
    }
    let options = SolveOptions {
        scope: entry.doc.parameters().scope(),
        ..SolveOptions::default()
    };
    let converged = s.solve(&options);
    let regions = built
        .sketches
        .get(&id)
        .map(|b| sf_profile::sketch_regions(b).len());
    let mut v = info_value(&s, id, converged, regions);
    problems_value(&mut v, &s, converged, &options);
    v["used_by"] = used_by(list, id);
    Ok(Output::new(v))
}

/// The features built from the sketch `id` (a profile, a path, a section, the points of a
/// pattern ...), in the order of the part: one sketch can be shared by several. A suppressed one
/// says so.
pub(super) fn used_by(list: &[Value], id: i64) -> Value {
    list.iter()
        .filter(|g| {
            super::state::depends_on(g).contains(&id)
                || g.get("sketch_id").and_then(Value::as_i64) == Some(id)
        })
        .map(|g| {
            json!({"id": feature_id(g), "name": g["name"].as_str().unwrap_or(""),
                   "type": feature_type(g),
                   "suppressed": g["suppressed"].as_bool().unwrap_or(false)})
        })
        .collect::<Vec<_>>()
        .into()
}

/// What the sketch problems list reads beside the conflicts (P1 error UX): the driving
/// constraints that repeat the others (`status.redundant`, only for a sketch that solves) and the
/// loose ends of the outline (`open_ends`, with the gap to the nearest other one). Only
/// `sketch.info` says it: the scene's outlines of every sketch do not need the extra solves.
fn problems_value(v: &mut Value, s: &Sketch, converged: bool, options: &SolveOptions) {
    let redundant = if converged && s.conflicting.is_empty() {
        s.redundant(options)
    } else {
        vec![]
    };
    v["status"]["redundant"] = redundant
        .iter()
        .filter_map(|id| s.constraints.get(id))
        .map(|c| {
            json!({"constraint": c.id, "name": c.name, "kind": c.kind,
                   "description": s.describe_constraint(c)})
        })
        .collect::<Vec<_>>()
        .into();
    v["open_ends"] = s
        .open_ends()
        .iter()
        .map(|e| {
            json!({"point": e.point, "curve": e.curve, "at": e.at,
                   "nearest": e.nearest, "gap": e.gap})
        })
        .collect::<Vec<_>>()
        .into();
}

/// What `sketch.info` says of a solved sketch: its plane, points, curves, constraints and status.
/// The window draws a finished sketch in the 3D view from the same description.
pub fn info_value(s: &Sketch, id: i64, converged: bool, regions: Option<usize>) -> Value {
    let points: Vec<Value> = s
        .points
        .values()
        .map(|p| json!({"id": p.id, "at": [p.x, p.y], "fixed": p.fixed, "origin": p.origin}))
        .collect();
    let entities: Vec<Value> = s.entities.keys().map(|e| describe_entity(s, *e)).collect();
    let constraints: Vec<Value> = s
        .constraints
        .values()
        .map(|c| {
            let mut v = json!({"id": c.id, "kind": c.kind, "points": c.points, "entities": c.entities,
                               "driving": c.driving, "conflicting": s.conflicting.contains(&c.id),
                               "description": s.describe_constraint(c)});
            if c.is_dimension() {
                v["name"] = json!(c.name);
                v["value"] = json!(c.value);
                if let Some(q) = sf_sketch::angle::stored(c) {
                    v["quadrant"] = json!(q);
                }
                if !c.expression.is_empty() {
                    v["expression"] = json!(c.expression);
                }
                if c.label_offset != [0.0, 0.0] {
                    v["label"] = json!(c.label_offset);
                }
            }
            v
        })
        .collect();
    let p = &s.plane;
    json!({
        "sketch": id, "name": s.name, "plane": {"name": p.name, "origin": p.origin, "normal": p.normal, "x_direction": p.xdir},
        "points": points, "entities": entities, "constraints": constraints,
        "underlays": super::sketch_image::underlays_value(s),
        "status": sketch_status(s, converged),
        "closed_regions": regions,
        "projections": s.projections.iter().map(|r| json!({
            "id": r.id, "entities": r.entities, "construction": r.construction, "stale": r.stale,
        })).collect::<Vec<_>>(),
    })
}

fn project_edges(session: &mut Session, i: ProjectInput) -> CommandResult {
    use sf_naming::{RefKind, ShapeRef};
    use sf_profile::Projected;
    if i.edges.is_empty() {
        return Err(invalid("Say which edges to project, with `edges`.")
            .with_hint("Find them with model.edges, or describe them: {\"where\": {...}}."));
    }
    let doc = part_id(session, i.doc.as_deref())?;
    let (at, id) = {
        let (_, e) = session.entry(Some(&doc))?;
        let list = features(&e.doc.model);
        let at = find(list, &i.sketch)?;
        if feature_type(&list[at]) != "sketch" {
            return Err(CommandError::new(
                "not_a_sketch",
                format!("`{}` is not a sketch.", i.sketch),
            ));
        }
        (at, feature_id(&list[at]))
    };
    // the edges are those of the part as it is when the sketch is built, and the plane
    // is the one the sketch has then
    let before = rebuilt_first(session, Some(&doc), at)?;
    let Some(part) = PartShape::new(&before)? else {
        return Err(CommandError::new(
            "no_body",
            "The part has no body before this sketch, so there is nothing to project.",
        )
        .with_hint("Move the sketch after the feature that makes the body (feature.move)."));
    };
    let chosen = resolve_edges(&part, &i.edges)?;
    let plane = rebuilt_first(session, Some(&doc), at + 1)?
        .sketches
        .get(&id)
        .map(|s| s.plane.clone())
        .ok_or_else(|| {
            CommandError::new(
                "sketch_does_not_build",
                "The sketch does not build, so it has no plane yet.",
            )
        })?;
    let mut casts = Vec::new();
    let mut skipped = Vec::new();
    for n in chosen {
        let edge = &part.edge_pool[n];
        let cast = sf_profile::project_for_sketch(edge, &plane);
        if cast.is_empty() {
            skipped.push(n);
            continue;
        }
        let reference = ShapeRef::capture(edge, RefKind::Edge, n, Some(&part.shape))
            .map_err(|e| CommandError::new("render_failed", e.to_string()))?;
        casts.push((n, reference.to_json(), cast));
    }
    if casts.is_empty() {
        return Err(CommandError::new(
            "nothing_to_project",
            "None of those edges leaves a shadow on this sketch's plane (seen edge-on, a straight edge is a point).",
        ));
    }
    let construction = i.construction;
    let mut out = edit(session, Some(&doc), &i.sketch, |sk, _| {
        let mut made_all = Vec::new();
        let mut records = Vec::new();
        for (n, reference, cast) in casts {
            let mut created = Vec::new();
            for piece in cast {
                match piece {
                    Projected::Line(a, b) => created.push(sk.add_line(a, b, construction, true)),
                    Projected::Circle { centre, radius } => {
                        created.push(sk.add_circle(centre, radius, construction));
                    }
                    Projected::Arc {
                        centre,
                        radius,
                        start,
                        end,
                    } => {
                        created.push(sk.add_arc(centre, radius, start, end, construction));
                    }
                    Projected::Polyline(points) => {
                        for w in points.windows(2) {
                            if (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) > 1e-7 {
                                created.push(sk.add_line(w[0], w[1], construction, true));
                            }
                        }
                    }
                }
            }
            // reference geometry: the solver is told where it is, not asked to work it out
            for eid in &created {
                let points = sk.entities[eid].points.clone();
                for p in points {
                    if let Some(p) = sk.points.get_mut(&p) {
                        p.fixed = true;
                    }
                }
            }
            let Value::Object(source) = reference else {
                continue;
            };
            let record = sk.add_projection(source, created.clone(), construction);
            records.push(json!({"edge": n, "projection": record, "entities": created}));
            made_all.extend(created);
        }
        let mut v = made(sk, &made_all);
        v["projected"] = Value::Array(records);
        Ok(v)
    })?;
    if !skipped.is_empty() {
        out.value["skipped_edges"] = json!(skipped);
        out.warnings.push(format!(
            "Edges {skipped:?} were seen edge-on and left nothing to project."
        ));
    }
    Ok(out)
}

fn import_dxf(session: &mut Session, i: ImportDxfInput) -> CommandResult {
    let path = session.resolve_path(&i.path, false)?;
    let text = std::fs::read_to_string(&path).map_err(|e| {
        CommandError::new(
            "read_failed",
            format!("Cannot read {}: {e}", path.display()),
        )
    })?;
    let drawing = sf_dxf::read::read(&text).map_err(|e| CommandError::new("not_dxf", e))?;
    let unit = i.units.as_deref().unwrap_or("auto");
    let mm_per_unit = match unit {
        "auto" => drawing.mm_per_unit.unwrap_or(1.0),
        "mm" => 1.0,
        "cm" => 10.0,
        "m" => 1000.0,
        "in" => 25.4,
        "ft" => 304.8,
        other => {
            return Err(invalid(format!(
                "Unknown unit `{other}`: use auto, mm, cm, m, in or ft."
            )));
        }
    };
    let factor = i.scale.unwrap_or(1.0);
    positive("`scale`", factor)?;
    let offset = i.offset.unwrap_or([0.0, 0.0]);
    finite("`offset`", offset)?;
    // everything in one command: one step to undo
    edit(session, i.doc.as_deref(), &i.sketch, |sk, _| {
        let got = sf_dxf::read::import(sk, &drawing, mm_per_unit * factor, offset, &i.layers);
        if got.entities.is_empty() {
            return Err(CommandError::new(
                "nothing_to_import",
                "The file has no lines, circles, arcs or polylines to read (on those layers).",
            )
            .with_hint(format!("Left out: {:?}.", drawing.skipped)));
        }
        let mut v = made(sk, &got.entities);
        v["lines"] = json!(got.lines);
        v["circles"] = json!(got.circles);
        v["arcs"] = json!(got.arcs);
        v["unit_mm"] = json!(mm_per_unit * factor);
        v["skipped"] = json!(drawing.skipped);
        Ok(v)
    })
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "sketch.import_dxf", CommandKind::Write,
        "Read a DXF file into the sketch: lines, circles, arcs and polylines (with arc segments) become sketch geometry, in millimetres. The drawing's unit comes from the file ($INSUNITS) unless `units` says; `scale` and `offset` place it. Ends that meet are joined, so a closed outline is a profile. Splines, ellipses, text and hatches are not read; the answer counts what was left out. One undo step.",
        import_dxf);
    r.add(MODULE, "sketch.project_edges", CommandKind::Write,
        "Project edges of the part onto the sketch's plane as real sketch geometry (lines, circles, arcs; other curves as short lines), looking straight down the plane's normal. The shadow is pinned, and it moves with the part when the part changes; if the edge changes so that it casts a different number of pieces it is marked `stale` (see sketch.info) and left where it was. Use it to draw a profile round something that exists.",
        project_edges);
    r.add(MODULE, "sketch.new", CommandKind::Write,
        "Start a sketch on a plane: XY, XZ, YZ or a work plane, or on a flat face of the part (`face`, see model.faces). Returns the sketch's feature id, to draw into with the sketch.add_… commands and then use as the profile of an extrude, revolve, sweep, loft or hole. The sketch begins with a fixed origin point.",
        new_sketch);
    r.add(MODULE, "sketch.set_plane", CommandKind::Write,
        "Move a sketch to another plane (Redefine Sketch Plane): XY, XZ, YZ or a work plane built before it (`plane`), or a flat face of the part as it is before the sketch (`face`). The curves, constraints and dimensions keep their place in the sketch's own X and Y; the features built from the sketch follow it. One undo step.",
        set_plane);
    r.add(
        MODULE,
        "sketch.add_point",
        CommandKind::Write,
        "Add a point to the sketch (the Point tool): a sketch point of its own that can be picked, deleted, moved, mirrored and repeated, and that constraints and dimensions can use through its point id. Give `at` for a free point (`fixed` holds it), or put it on a curve with `on_entity` (held by a point-on-curve constraint), at the middle of a line with `midpoint_of` (held by a midpoint constraint), on the centre of a circle, arc or ellipse with `centre_of`, or on a point that is already there with `on_point`. `entity: false` adds a bare point with no entity, only for dimensions to measure between. Returns the entity and point ids.",
        |s: &mut Session, i: PointInput| {
            let helpers = [i.on_entity, i.midpoint_of, i.centre_of, i.on_point].iter().flatten().count();
            if helpers > 1 {
                return Err(invalid("Give only one of `on_entity`, `midpoint_of`, `centre_of` and `on_point`."));
            }
            if helpers == 0 && i.at.is_none() {
                return Err(invalid("Say where the point goes with `at`."));
            }
            if let Some(at) = i.at {
                finite("`at`", at)?;
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let kind_of = |sk: &Sketch, id: u64| -> Result<String, CommandError> {
                    sk.entities.get(&id).map(|e| e.kind.clone()).ok_or_else(|| {
                        invalid(format!("There is no entity {id}.")).with_hint("List them with sketch.info.")
                    })
                };
                if let Some(line) = i.midpoint_of {
                    if kind_of(sk, line)? != "line" {
                        return Err(invalid(format!("Entity {line} is not a line, so it has no midpoint.")));
                    }
                    let (ent, pid, c) = sk.add_midpoint_entity(line, i.construction).map_err(sketch_error)?;
                    return Ok(json!({"entities": [ent], "points": [pid], "constraint": c}));
                }
                if let Some(round) = i.centre_of {
                    if !matches!(kind_of(sk, round)?.as_str(), "circle" | "arc" | "ellipse" | "elliptic_arc") {
                        return Err(invalid(format!("Entity {round} has no centre: use a circle, arc or ellipse.")));
                    }
                    let centre = sk.entities[&round].points[0];
                    let ent = sk.add_point_entity_on(centre, i.construction).map_err(sketch_error)?;
                    return Ok(json!({"entities": [ent], "points": [centre]}));
                }
                if let Some(pid) = i.on_point {
                    let ent = sk.add_point_entity_on(pid, i.construction).map_err(sketch_error)?;
                    return Ok(json!({"entities": [ent], "points": [pid]}));
                }
                let at = i.at.unwrap_or_default();
                let (ent, pid) = if i.entity {
                    let ent = sk.add_point_entity(at[0], at[1], i.fixed, i.construction);
                    (Some(ent), sk.entities[&ent].points[0])
                } else {
                    (None, sk.add_point(at[0], at[1], i.fixed))
                };
                let mut out = json!({"points": [pid], "entities": ent.map(|e| vec![e]).unwrap_or_default()});
                if let Some(curve) = i.on_entity {
                    if !matches!(kind_of(sk, curve)?.as_str(), "line" | "circle" | "arc" | "ellipse" | "elliptic_arc" | "parabola" | "hyperbola") {
                        return Err(invalid(format!("A point cannot be put on entity {curve}: use a line, circle, arc, ellipse, parabola or hyperbola.")));
                    }
                    let c = sk.add_constraint("point_on", &[pid], &[curve], 0.0, "").map_err(sketch_error)?;
                    out["constraint"] = json!(c);
                }
                Ok(out)
            })
        },
    );
    r.add(MODULE, "sketch.add_arc_three_points", CommandKind::Write,
        "Draw an arc through three points (Arc: 3 points): it starts at `start`, passes through `through` and ends at `end`, on the circle that fits them. Returns the arc id and its centre, start and end points. The three points must not lie on one line.",
        |s: &mut Session, i: Arc3Input| {
            finite("`start`", i.start)?;
            finite("`through`", i.through)?;
            finite("`end`", i.end)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_arc_three_points(i.start, i.through, i.end, i.construction).map_err(sketch_error)?;
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_arc_tangent", CommandKind::Write,
        "Draw an arc that continues a line or arc smoothly (Arc: tangent): it leaves the chosen end of `from_entity` along that curve's direction, bends towards `to` and ends there. The new arc shares that end point and is held tangent to the curve. Returns the arc id, its points and the tangent constraint.",
        |s: &mut Session, i: ArcTangentInput| {
            finite("`to`", i.to)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                if !sk.entities.contains_key(&i.from_entity) {
                    return Err(invalid(format!("There is no entity {}.", i.from_entity)).with_hint("List them with sketch.info."));
                }
                let (id, tangent) = sk.add_arc_tangent(i.from_entity, i.at_end, i.to, i.construction).map_err(sketch_error)?;
                let mut v = made(sk, &[id]);
                v["constraint"] = json!(tangent);
                Ok(v)
            })
        });
    r.add(MODULE, "sketch.add_line", CommandKind::Write,
        "Draw a line. Coordinates are millimetres on the sketch's plane. Ends that meet a point already there are joined to it. Returns the ids of the line and its two points, to constrain.",
        |s: &mut Session, i: LineInput| {
            finite("`from`", i.from)?;
            finite("`to`", i.to)?;
            if (i.from[0] - i.to[0]).hypot(i.from[1] - i.to[1]) < sf_sketch::TOL {
                return Err(invalid("A line needs two different ends."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, options| {
                let id = sk.add_line(i.from, i.to, i.construction, i.weld);
                if i.auto_constrain {
                    sk.auto_constrain_new(&[id], 2.0);
                }
                made_with(sk, &[id], &i.infer, options)
            })
        });
    r.add(MODULE, "sketch.add_polyline", CommandKind::Write,
        "Draw lines through a list of points, joined end to end, optionally closed. A closed polyline of three or more points encloses a region that can be extruded.",
        |s: &mut Session, i: PolylineInput| {
            if i.points.len() < 2 || (i.closed && i.points.len() < 3) {
                return Err(invalid(if i.closed { "A closed polyline needs at least 3 points." } else { "A polyline needs at least 2 points." }));
            }
            i.points.iter().try_for_each(|p| finite("each point", *p))?;
            let mut pairs: Vec<(Pt, Pt)> = i.points.windows(2).map(|w| (w[0], w[1])).collect();
            if i.closed {
                pairs.push((i.points[i.points.len() - 1], i.points[0]));
            }
            if pairs.iter().any(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < sf_sketch::TOL) {
                return Err(invalid("Two points in a row are at the same place."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, options| {
                let ids: Vec<u64> = pairs.iter().map(|(a, b)| sk.add_line(*a, *b, i.construction, true)).collect();
                if i.auto_constrain {
                    sk.auto_constrain_new(&ids, 2.0);
                }
                made_with(sk, &ids, &i.infer, options)
            })
        });
    r.add(
        MODULE,
        "sketch.add_circle",
        CommandKind::Write,
        "Draw a circle. Returns the circle's id and its centre point.",
        |s: &mut Session, i: CircleInput| {
            finite("`center`", i.center)?;
            positive("`radius`", i.radius)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, options| {
                let since = sk.next_id();
                let id = sk.add_circle(i.center, i.radius, i.construction);
                if i.weld {
                    sk.weld_new_points(since);
                }
                made_with(sk, &[id], &i.infer, options)
            })
        },
    );
    r.add(MODULE, "sketch.add_arc", CommandKind::Write,
        "Draw an arc about a centre, counter-clockwise from the start angle to the end angle (degrees from the sketch X axis). Returns the arc's id and its centre, start and end points, in that order.",
        |s: &mut Session, i: ArcInput| {
            finite("`center`", i.center)?;
            positive("`radius`", i.radius)?;
            if (i.end_deg - i.start_deg).abs() < 1e-9 || !i.start_deg.is_finite() || !i.end_deg.is_finite() {
                return Err(invalid("The start and end angles must be different numbers."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, options| {
                let since = sk.next_id();
                let id = sk.add_arc(i.center, i.radius, i.start_deg.to_radians(), i.end_deg.to_radians(), i.construction);
                if i.weld {
                    sk.weld_new_points(since);
                }
                made_with(sk, &[id], &i.infer, options)
            })
        });
    r.add(MODULE, "sketch.add_ellipse", CommandKind::Write,
        "Draw an ellipse by its centre, major and minor semi-axes, and the angle of the major axis. Closed, so it can be extruded or cut: its area is pi*a*b. Returns the ellipse id and its two points (the centre, then the end of the major axis, which together with the minor radius give it five degrees of freedom). Dimension it with the constraint kinds radius_major and radius_minor.",
        |s: &mut Session, i: EllipseInput| {
            finite("`center`", i.center)?;
            positive("`major_radius`", i.major_radius)?;
            positive("`minor_radius`", i.minor_radius)?;
            finite("`rotation_deg`", [i.rotation_deg, 0.0])?;
            if i.minor_radius > i.major_radius {
                return Err(invalid(format!(
                    "`minor_radius` ({}) is larger than `major_radius` ({}): give the longer one as the major radius and turn the ellipse with `rotation_deg`.",
                    i.minor_radius, i.major_radius
                )));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let since = sk.next_id();
                let id = sk.add_ellipse(i.center, i.major_radius, i.minor_radius, i.rotation_deg.to_radians(), i.construction);
                if i.weld {
                    // only the centre: the end of the major axis is a place of the ellipse, not a click
                    let centre = sk.entities[&id].points[0];
                    sk.weld_points(&[centre], since);
                }
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_elliptic_arc", CommandKind::Write,
        "Draw part of an ellipse, counter-clockwise from a start angle to an end angle. The angles are parametric: the point at angle t is (a cos t, b sin t) along the ellipse's own axes (they equal the geometric angles on the axes). Returns the arc's id and its points: centre, end of the major axis, start, end.",
        |s: &mut Session, i: EllipticArcInput| {
            finite("`center`", i.center)?;
            positive("`major_radius`", i.major_radius)?;
            positive("`minor_radius`", i.minor_radius)?;
            finite("`rotation_deg`", [i.rotation_deg, 0.0])?;
            if i.minor_radius > i.major_radius {
                return Err(invalid("`minor_radius` is larger than `major_radius`: give the longer one as the major radius and turn the ellipse with `rotation_deg`."));
            }
            finite("the angles", [i.start_deg, i.end_deg])?;
            if (i.end_deg - i.start_deg).rem_euclid(360.0) < 1e-9 {
                return Err(invalid("The start and end angles must differ, and not by a whole turn."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let since = sk.next_id();
                let id = sk.add_elliptic_arc(i.center, i.major_radius, i.minor_radius, i.rotation_deg.to_radians(), i.start_deg.to_radians(), i.end_deg.to_radians(), i.construction);
                if i.weld {
                    let centre = sk.entities[&id].points[0];
                    sk.weld_points(&[centre], since);
                }
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_parabola", CommandKind::Write,
        "Draw a piece of a parabola by its vertex and focus: along its own axes (u from the vertex towards the focus, v across) it is u = v^2 / (4 f), f the focal length (the distance vertex to focus). `start` and `end` say where the piece begins and ends across the axis. Its ends stay on the curve when it is solved; dimension the focal length as the distance between its first two points, and use point_on and tangent (with a line) as for other curves. Closed by a line it is a profile that can be extruded. Returns the id and its points: vertex, focus, start, end. Example: {\"sketch\": 1, \"vertex\": [0, 0], \"focus\": [0, 2], \"start\": -6, \"end\": 6}",
        |s: &mut Session, i: ParabolaInput| {
            finite("`vertex`", i.vertex)?;
            finite("`focus`", i.focus)?;
            finite("`start` and `end`", [i.start, i.end])?;
            if (i.vertex[0] - i.focus[0]).hypot(i.vertex[1] - i.focus[1]) < sf_sketch::TOL {
                return Err(invalid("The focus must be away from the vertex: their distance is the focal length."));
            }
            if (i.end - i.start).abs() < 1e-9 {
                return Err(invalid("`start` and `end` must be different: they are where the curve begins and ends across its axis."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_parabola(i.vertex, i.focus, i.start, i.end, i.construction)
                    .ok_or_else(|| invalid("That parabola has no size."))?;
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_hyperbola", CommandKind::Write,
        "Draw a piece of one branch of a hyperbola by its centre, its vertex (the end of the real semi-axis a, on the branch that is drawn) and the conjugate semi-axis b (`minor_radius`): along its own axes it is (u/a)^2 - (v/b)^2 = 1, and every point of it is 2a further from the far focus than from the near one (foci sqrt(a^2 + b^2) from the centre). `start` and `end` say where the piece begins and ends across the axis. Dimension it with radius_major (a) and radius_minor (b); point_on and tangent (with a line) work as for other curves. Returns the id and its points: centre, vertex, start, end. Example: {\"sketch\": 1, \"center\": [0, 0], \"vertex\": [3, 0], \"minor_radius\": 2, \"start\": -4, \"end\": 4}",
        |s: &mut Session, i: HyperbolaInput| {
            finite("`center`", i.center)?;
            finite("`vertex`", i.vertex)?;
            positive("`minor_radius`", i.minor_radius)?;
            finite("`start` and `end`", [i.start, i.end])?;
            if (i.vertex[0] - i.center[0]).hypot(i.vertex[1] - i.center[1]) < sf_sketch::TOL {
                return Err(invalid("The vertex must be away from the centre: their distance is the semi-axis a."));
            }
            if (i.end - i.start).abs() < 1e-9 {
                return Err(invalid("`start` and `end` must be different: they are where the branch begins and ends across its axis."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_hyperbola(i.center, i.vertex, i.minor_radius, i.start, i.end, i.construction)
                    .ok_or_else(|| invalid("That hyperbola has no size."))?;
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.add_text", CommandKind::Write,
        "Put text in the sketch. The letters are closed outlines (the holes of an o or an R are holes), so the text can be extruded, cut, embossed and engraved like any closed shape, and it is dimensioned by its height, a capital letter's height in mm. It is held by two points: the start of its baseline and a handle that gives the direction (always one text height away), so it can be moved, fixed, tied to other points, and its baseline given horizontal, vertical, parallel, perpendicular or angle constraints like a line. The letters themselves are not solver unknowns, so long texts cost nothing. Letters are set by the font's advance widths (no kerning), on a straight baseline; `\\n` starts a new line. Fonts: Liberation Sans (bold, italic) and Noto Sans (italic only). Returns the entity id, its two points, and the size of the text.",
        |s: &mut Session, i: TextInput| {
            finite("`at`", i.at)?;
            finite("`angle_deg`", [i.angle_deg, 0.0])?;
            let style = text_style(&i.text, i.height, i.font.as_deref(), i.bold, i.italic)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let (id, _) = sk.add_text(i.at, i.angle_deg.to_radians(), &style).map_err(sketch_error)?;
                let mut out = made(sk, &[id]);
                out["text"] = text_value(sk, id);
                Ok(out)
            })
        });
    r.add(MODULE, "sketch.set_text", CommandKind::Write,
        "Change a text of the sketch: its string, height, font, bold or italic. Leave out what stays. The handle point follows when the height changes, then the sketch is solved again.",
        |s: &mut Session, i: SetTextInput| {
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let old = sk.text_style(i.entity).ok_or_else(|| {
                    invalid(format!("Entity {} is not a text.", i.entity)).with_hint("Find texts with sketch.info.")
                })?;
                let style = text_style(
                    i.text.as_deref().unwrap_or(&old.string),
                    i.height.unwrap_or(old.height),
                    Some(i.font.as_deref().unwrap_or(&old.font)),
                    i.bold.unwrap_or(old.bold),
                    i.italic.unwrap_or(old.italic),
                )?;
                sk.set_text(i.entity, &style).map_err(sketch_error)?;
                Ok(json!({"entity": i.entity, "text": text_value(sk, i.entity)}))
            })
        });
    r.add(MODULE, "sketch.add_rectangle", CommandKind::Write,
        "Draw a rectangle from two opposite corners: four joined lines with horizontal and vertical constraints. Returns the four line ids in order (bottom, right, top, left for corner1 at the lower left) and their four corner points.",
        |s: &mut Session, i: RectangleInput| {
            finite("`corner1`", i.corner1)?;
            finite("`corner2`", i.corner2)?;
            if (i.corner1[0] - i.corner2[0]).abs() < sf_sketch::TOL || (i.corner1[1] - i.corner2[1]).abs() < sf_sketch::TOL {
                return Err(invalid("The corners must differ in both x and y."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, options| {
                let since = sk.next_id();
                let ids = sk.add_rectangle(i.corner1, i.corner2, false);
                if i.weld {
                    sk.weld_new_points(since);
                }
                made_with(sk, &ids, &i.infer, options)
            })
        });
    r.add(MODULE, "sketch.add_rectangle_center", CommandKind::Write,
        "Draw a rectangle from its centre and one corner, with the centre held at the middle. Returns the four line ids and the corner points.",
        |s: &mut Session, i: RectangleCentreInput| {
            finite("`center`", i.center)?;
            finite("`corner`", i.corner)?;
            if (i.center[0] - i.corner[0]).abs() < sf_sketch::TOL || (i.center[1] - i.corner[1]).abs() < sf_sketch::TOL {
                return Err(invalid("The corner must differ from the centre in both x and y."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, options| {
                let since = sk.next_id();
                let (lines, _centre) = sk.add_rectangle_center(i.center, i.corner, false);
                if i.weld {
                    sk.weld_new_points(since);
                }
                made_with(sk, &lines, &i.infer, options)
            })
        });
    r.add(MODULE, "sketch.add_slot", CommandKind::Write,
        "Draw a straight slot with round ends, `width` across; closed, so it can be extruded or cut. It is held as a slot: each side is tangent to both round ends and the ends are equal, so it keeps its shape when a dimension changes. `kind` says what `from` and `to` are: `center_to_center` (default) the centres of the two ends; `overall` the two outermost points; `center_point` the middle of the slot and the centre of one end. A construction line is drawn along the slot to be dimensioned (the distance between the centres, or for `overall` the overall length). Five degrees of freedom remain: the position of the two centres and the width. Returns the four curves of the outline (the two sides, then the round ends at `to` and at `from`) and the construction line.",
        |s: &mut Session, i: SlotInput| {
            finite("`from`", i.from)?;
            finite("`to`", i.to)?;
            positive("`width`", i.width)?;
            let kind = match i.kind.as_deref() {
                None => sf_sketch::SlotKind::CentreToCentre,
                Some(k) => sf_sketch::SlotKind::parse(k).ok_or_else(|| {
                    invalid(format!("Unknown slot kind `{k}`.")).with_hint("Use center_to_center, overall or center_point.")
                })?,
            };
            if (i.from[0] - i.to[0]).hypot(i.from[1] - i.to[1]) < sf_sketch::TOL {
                return Err(invalid("The ends of a slot must be at different places."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let since = sk.next_id();
                let slot = sk.add_slot_of(kind, i.from, i.to, i.width).map_err(sketch_error)?;
                if i.weld {
                    sk.weld_points(&slot.anchors, since);
                }
                let mut out = made(sk, &slot.profile);
                out["construction"] = json!(slot.construction);
                Ok(out)
            })
        });
    r.add(MODULE, "sketch.add_arc_slot", CommandKind::Write,
        "Draw a slot bent round an arc: the middle line is an arc about `center` of the given radius that runs counter-clockwise from `start_deg` to `end_deg`, and the slot is `width` across with round ends. Closed, so it can be extruded or cut. Held as a slot: each round end is tangent to both side arcs. An arc along the middle is drawn as construction geometry to be dimensioned (its radius, its length). Six degrees of freedom remain: the centre, the two radii of the sides and where it starts and ends. Returns the four curves (outer arc, inner arc, the round ends at the start and at the end) and the construction arc.",
        |s: &mut Session, i: ArcSlotInput| {
            finite("`center`", i.center)?;
            positive("`radius`", i.radius)?;
            positive("`width`", i.width)?;
            finite("the angles", [i.start_deg, i.end_deg])?;
            let sweep = (i.end_deg - i.start_deg).rem_euclid(360.0);
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let since = sk.next_id();
                let slot = sk
                    .add_arc_slot_of(i.center, i.radius, i.start_deg.to_radians(), sweep.to_radians(), i.width)
                    .map_err(sketch_error)?;
                if i.weld {
                    sk.weld_points(&slot.anchors, since);
                }
                let mut out = made(sk, &slot.profile);
                out["construction"] = json!(slot.construction);
                Ok(out)
            })
        });
    r.add(MODULE, "sketch.add_arc_slot_three_points", CommandKind::Write,
        "Draw a slot bent round an arc whose middle line starts at `start`, passes through `through` and ends at `end` (three points on a circle), `width` across with round ends. Held as a slot like sketch.add_arc_slot, with the same construction arc and the same six degrees of freedom. The three points must not be on one line.",
        |s: &mut Session, i: ArcSlot3Input| {
            finite("`start`", i.start)?;
            finite("`through`", i.through)?;
            finite("`end`", i.end)?;
            positive("`width`", i.width)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let since = sk.next_id();
                let slot = sk
                    .add_arc_slot_three_points(i.start, i.through, i.end, i.width)
                    .map_err(sketch_error)?;
                if i.weld {
                    sk.weld_points(&slot.anchors, since);
                }
                let mut out = made(sk, &slot.profile);
                out["construction"] = json!(slot.construction);
                Ok(out)
            })
        });
    r.add(MODULE, "sketch.add_polygon", CommandKind::Write,
        "Draw a regular polygon with a given number of sides, its corners on a circle of the given radius.",
        |s: &mut Session, i: PolygonInput| {
            finite("`center`", i.center)?;
            positive("`radius`", i.radius)?;
            if i.sides < 3 || i.sides > 256 {
                return Err(invalid("A polygon has from 3 to 256 sides."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let since = sk.next_id();
                let ids = sk.add_polygon(i.center, i.radius, i.sides, i.rotation_deg.to_radians(), false);
                if i.weld {
                    sk.weld_new_points(since);
                }
                Ok(made(sk, &ids))
            })
        });
    r.add(MODULE, "sketch.add_spline", CommandKind::Write,
        "Draw a smooth curve through points. Open; it can be part of a profile when lines close it, or be a sweep path.",
        |s: &mut Session, i: SplineInput| {
            if i.points.len() < 2 {
                return Err(invalid("A spline needs at least 2 points."));
            }
            i.points.iter().try_for_each(|p| finite("each point", *p))?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let id = sk.add_spline(&i.points, i.construction);
                Ok(made(sk, &[id]))
            })
        });
    r.add(MODULE, "sketch.constrain", CommandKind::Write,
        "Add a constraint or a dimension between points and entities of a sketch, then solve. The input schema says what each kind takes. Dimensions are given a name (d1, d2 …) that other dimensions can use in expressions. The answer says how many degrees of freedom are left (0 means fully constrained) and warns about conflicts.",
        |s: &mut Session, mut i: ConstrainInput| {
            let (doc, sketch) = (i.doc.clone(), i.sketch.clone());
            edit(s, doc.as_deref(), &sketch, |sk, options| {
                if let Some(axis) = i.axis {
                    let line = axis_line(sk, axis);
                    i.entities.push(line);
                }
                let mut answer = constrain(sk, &i)?;
                let choice = i.if_over.or(i.reference_if_over.then_some(IfOver::Reference));
                if let Some(choice) = choice
                    && answer["driving"] == json!(true)
                    && let Some(id) = answer["constraint"].as_u64()
                    && sk.constraints.get(&id).is_some_and(sf_sketch::Constraint::is_dimension)
                    && sk.over_constrains(id, options)
                {
                    match choice {
                        IfOver::Reference => {
                            if let Some(c) = sk.constraints.get_mut(&id) {
                                c.driving = false;
                            }
                            sk.refresh_reference_values();
                            answer["driving"] = json!(false);
                            answer["made_reference"] = json!(true);
                        }
                        IfOver::Ask => {
                            let others: Vec<String> = over_culprits(sk, id, options)
                                .into_iter()
                                .map(|c| constraint_words(sk, c))
                                .collect();
                            let with = if others.is_empty() {
                                "the other constraints".to_owned()
                            } else {
                                others.join(", ")
                            };
                            return Err(CommandError::new(
                                "would_over_constrain",
                                format!(
                                    "This dimension would over-constrain the sketch: it repeats or fights {with}."
                                ),
                            )
                            .with_hint(
                                "Send it again with if_over `reference` (it shows the size and does not drive it) or `replace` (it drives, and the constraints it meets are taken out).",
                            )
                            .with_details(json!({"others": others})));
                        }
                        IfOver::Replace => {
                            // take out what it repeats or fights, one at a time, until it no
                            // longer over-constrains (a few rounds at most)
                            let mut replaced = Vec::new();
                            for _ in 0..8 {
                                if !sk.over_constrains(id, options) {
                                    break;
                                }
                                let Some(c) = over_culprits(sk, id, options).into_iter().next()
                                else {
                                    break;
                                };
                                replaced.push(constraint_words(sk, c));
                                sk.remove_constraint(c);
                            }
                            if sk.over_constrains(id, options) {
                                return Err(CommandError::new(
                                    "would_over_constrain",
                                    "This dimension cannot drive the sketch: taking out the constraints it meets did not make room for it.",
                                )
                                .with_hint("Make it a reference dimension (if_over `reference`), or delete a constraint yourself."));
                            }
                            answer["replaced"] = json!(replaced);
                        }
                    }
                }
                Ok(answer)
            })
        });
    r.add(MODULE, "sketch.set_dimension", CommandKind::Write,
        "Change the number or expression of a dimension, then solve. The geometry moves to satisfy it.",
        |s: &mut Session, i: DimensionInput| {
            if i.value.is_none() && i.expression.is_none() && i.quadrant.is_none() && i.label.is_none() {
                return Err(invalid("Give `value`, `expression`, `quadrant` or `label`."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let c = sk.constraints.get_mut(&i.constraint).ok_or_else(|| {
                    invalid(format!("There is no constraint {}.", i.constraint)).with_hint("List them with sketch.info.")
                })?;
                if !c.is_dimension() {
                    return Err(invalid(format!("Constraint {} is a {}, which carries no number.", i.constraint, c.kind)));
                }
                if let Some(q) = i.quadrant {
                    if c.kind != "angle" || q > 3 {
                        return Err(invalid("`quadrant` (0 to 3) only belongs to an angle."));
                    }
                    c.extra.insert("quadrant".into(), json!(q));
                }
                if let Some(l) = i.label {
                    c.label_offset = l;
                }
                if i.value.is_some() || i.expression.is_some() {
                    c.extra.remove(sf_sketch::KEPT_EXPRESSION);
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
        });
    r.add(MODULE, "sketch.set_driving", CommandKind::Write,
        "Make a dimension drive the geometry (true) or only report it (false: a reference dimension).",
        |s: &mut Session, i: DrivingInput| {
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let c = sk.constraints.get_mut(&i.constraint).ok_or_else(|| invalid(format!("There is no constraint {}.", i.constraint)))?;
                c.driving = i.driving;
                if i.driving
                    && let Some(kept) = c.extra.remove(sf_sketch::KEPT_EXPRESSION)
                    && let Some(kept) = kept.as_str()
                {
                    c.expression = kept.to_owned();
                }
                Ok(json!({"constraint": i.constraint, "driving": i.driving}))
            })
        });
    r.add(
        MODULE,
        "sketch.remove_entity",
        CommandKind::Write,
        "Remove a line, circle, arc or spline, with the constraints that used it.",
        |s: &mut Session, i: RemoveEntityInput| {
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                if !sk.entities.contains_key(&i.entity) {
                    return Err(invalid(format!("There is no entity {}.", i.entity))
                        .with_hint("List them with sketch.info."));
                }
                sk.remove_entity(i.entity);
                Ok(json!({"removed": i.entity}))
            })
        },
    );
    r.add(
        MODULE,
        "sketch.remove_constraint",
        CommandKind::Write,
        "Remove a constraint or dimension.",
        |s: &mut Session, i: RemoveConstraintInput| {
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                if !sk.constraints.contains_key(&i.constraint) {
                    return Err(invalid(format!("There is no constraint {}.", i.constraint))
                        .with_hint("List them with sketch.info."));
                }
                sk.remove_constraint(i.constraint);
                Ok(json!({"removed": i.constraint}))
            })
        },
    );
    r.add(MODULE, "sketch.move_point", CommandKind::Write,
        "Drag a point to a place, as with a mouse. The constraints still hold, so the point and what is tied to it go as close as they allow. A fixed point cannot be moved.",
        |s: &mut Session, i: MoveInput| {
            finite("`to`", i.to)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, options| {
                let p = sk.points.get_mut(&i.point).ok_or_else(|| invalid(format!("There is no point {}.", i.point)).with_hint("List them with sketch.info."))?;
                if p.fixed {
                    return Err(CommandError::new("fixed_point", format!("Point {} is fixed.", i.point))
                        .with_hint("Remove the fix constraint first, or drag another point."));
                }
                (p.x, p.y) = (i.to[0], i.to[1]);
                options.anchors.insert(i.point, (i.to[0], i.to[1]));
                Ok(json!({"point": i.point}))
            })
        });
    r.add(MODULE, "sketch.info", CommandKind::Read,
        "Describe a sketch: its plane, every point with its coordinates, every entity with its geometry (line ends and length, circle centre and radius, arc angles in degrees), every constraint and dimension, the degrees of freedom left, and the number of closed regions. `used_by` lists the features built from it (a sketch can be shared: give its id as the sketch of more than one feature, as Extrude1 and Revolve2 from one sketch).",
        info);
    r.mark_destructive("sketch.remove_entity");
}
