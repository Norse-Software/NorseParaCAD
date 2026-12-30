//! The fields of each kind of feature, as the part file keeps them. Each struct
//! is both what a command accepts and what is written, in the order and with the
//! names the old program used, so files stay readable by both. The doc comments
//! are what an agent reads in the command's schema.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::model::{EdgeFilter, FaceFilter, Pick};
use super::types::{Expr, Operation};
use super::workgeo_cmd::PointArg;

/// What a kind of feature needs to be created and edited through commands.
pub trait FeatureFields: Serialize + for<'de> Deserialize<'de> + JsonSchema + 'static {
    const TYPE: &'static str;
    const NAME: &'static str;

    /// The name a new feature gets when none is given.
    fn base_name(&self) -> String {
        Self::NAME.to_owned()
    }

    /// The sketch the profile comes from, when there is one.
    fn sketch_id(&self) -> Option<i64> {
        None
    }

    /// Regions of that sketch to use as the profile, by index (see `part.regions`).
    fn regions(&self) -> Option<&[usize]> {
        None
    }

    /// The faces or edges the feature points at, as given by a caller. They are turned
    /// into references that are kept in the part (see `sf-naming`).
    fn picks(&self) -> Option<Picks<'_>> {
        None
    }

    /// The single faces the feature points at, by the key each is stored under (`face_ref`,
    /// `end_ref` …). Each becomes a reference kept in the part, like `picks`.
    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        Vec::new()
    }

    /// The single straight or curved edges the feature points at, by the key each is stored
    /// under (`axis_ref`). Each becomes a reference kept in the part, like `face_picks`.
    fn edge_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        Vec::new()
    }

    /// The edges of any kind (a path, an axis to turn about) the feature points at, by the key
    /// each is stored under. Each becomes a reference kept in the part, like `edge_picks`.
    fn curve_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        Vec::new()
    }

    /// Checks of what was given that need no part to be built.
    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        Ok(())
    }

    /// More lists of faces the feature points at, each kept under its own key as references.
    fn extra_face_lists(&self) -> Vec<(&'static str, &[Pick<FaceFilter>])> {
        Vec::new()
    }

    /// Last touches on the written fields.
    fn finish(_: &mut Map<String, Value>) {}
}

/// What a feature that changes a body where it was pointed at is pointed at.
pub enum Picks<'a> {
    Edges {
        picks: &'a [Pick<EdgeFilter>],
        /// Every edge of the body; nothing needs to be remembered.
        all: bool,
    },
    Faces(&'a [Pick<FaceFilter>]),
}

fn e(text: &str) -> Expr {
    Expr::of(text)
}
fn yes() -> bool {
    true
}
fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn d_ten() -> Expr {
    e("10")
}
fn d_zero() -> Expr {
    e("0")
}
fn d_xy() -> String {
    "XY".to_owned()
}
fn d_x() -> String {
    "X".to_owned()
}
fn d_y() -> String {
    "Y".to_owned()
}
fn d_z() -> String {
    "Z".to_owned()
}
fn d_origin() -> [Expr; 3] {
    [e("0"), e("0"), e("0")]
}

// ---------------------------------------------------------------- primitive

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum PrimitiveKind {
    #[default]
    Box,
    Cylinder,
    Sphere,
    Cone,
    Torus,
}

/// A solid built by a script, rebuilt with the part whenever a parameter moves.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeFields {
    /// The script, in Rhai. It reads the parameters as `params.width` (it cannot set them: a
    /// rule does that), builds with `box`, `cylinder`, `circle(..).extrude(..)`, `a + b` and the
    /// rest of the toolkit (`script.help`), and hands the solid back with `result(solid)` or
    /// leaves it in a variable called `body`.
    pub source: String,
    /// How the solid meets the part. A new body when left out.
    #[serde(default = "d_new")]
    pub operation: Operation,
    /// Name of the body, when the operation is `new`.
    #[serde(default)]
    pub body_name: String,
    /// The language of the script: `rhai`. A feature from the old program says nothing here
    /// (it is Python) and does not build until its script is written again in Rhai.
    #[serde(default = "d_rhai", deserialize_with = "only_rhai")]
    pub language: String,
}
fn only_rhai<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let text = String::deserialize(d)?;
    if text == "rhai" {
        Ok(text)
    } else {
        Err(serde::de::Error::custom(
            "the language of a code feature is `rhai`; code from the old program is Python and does not run",
        ))
    }
}
fn d_new() -> Operation {
    Operation::New
}
fn d_rhai() -> String {
    "rhai".to_owned()
}

impl FeatureFields for CodeFields {
    const TYPE: &'static str = "code";
    const NAME: &'static str = "Code";
}

/// A box, cylinder, sphere, cone or torus.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrimitiveFields {
    /// Which shape. Sizes a, b and c mean: box = x, y and z lengths; cylinder = radius a, height b
    /// (standing on the XY plane, along Z); sphere = radius a; cone = bottom radius a, top radius b,
    /// height c; torus = ring radius a, tube radius b.
    #[serde(default)]
    pub kind: PrimitiveKind,
    #[serde(default = "d_forty")]
    pub a: Expr,
    #[serde(default = "d_thirty")]
    pub b: Expr,
    #[serde(default = "d_twenty")]
    pub c: Expr,
    #[serde(default)]
    pub operation: Operation,
    /// Name of the body, when the operation is `new`. Left out, it is called Solid1, Solid2 …
    #[serde(default)]
    pub body_name: String,
    /// Centre the box on the origin (or the cylinder along its height) instead of starting there.
    #[serde(default)]
    pub centred: bool,
    /// Where it is placed: x, y, z.
    #[serde(default = "d_origin")]
    pub origin: [Expr; 3],
}
fn d_forty() -> Expr {
    e("40")
}
fn d_thirty() -> Expr {
    e("30")
}
fn d_twenty() -> Expr {
    e("20")
}

impl FeatureFields for PrimitiveFields {
    const TYPE: &'static str = "primitive";
    const NAME: &'static str = "Box";
    fn base_name(&self) -> String {
        match self.kind {
            PrimitiveKind::Box => "Box",
            PrimitiveKind::Cylinder => "Cylinder",
            PrimitiveKind::Sphere => "Sphere",
            PrimitiveKind::Cone => "Cone",
            PrimitiveKind::Torus => "Torus",
        }
        .to_owned()
    }
}

// ---------------------------------------------------------------- work plane

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlaneKind {
    /// Offset from a plane or a flat face (the default), optionally tilted.
    #[default]
    Offset,
    /// Through three points (`p1`, `p2`, `p3`).
    ThreePoints,
    /// The plane `base` (or the flat `face`) turned by `angle` about an axis (`about_axis`) or an
    /// edge (`about_edge`).
    Angle,
    /// Touching the round `face` (a cylinder) along a line, at the side of the place `at`.
    Tangent,
    /// Halfway between two planes (`plane1`, `plane2`) or two flat faces (`face`, `face2`).
    Midplane,
}

impl PlaneKind {
    fn is_offset(&self) -> bool {
        *self == PlaneKind::Offset
    }
}

/// A construction plane: offset from another plane, or through three points, at an angle about an
/// axis or an edge, tangent to a cylinder, or halfway between two planes (`kind`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkPlaneFields {
    /// How the plane is made: `offset` (the default), `three_points`, `angle`, `tangent` or
    /// `midplane`.
    #[serde(default, skip_serializing_if = "PlaneKind::is_offset")]
    pub kind: PlaneKind,
    /// The plane it is measured from: `XY`, `XZ`, `YZ`, or the name of an earlier work plane (or a
    /// plane of a coordinate system, such as `UCS1 XY`).
    #[serde(default = "d_xy")]
    pub base: String,
    /// Distance along the base plane's normal.
    #[serde(default = "d_ten")]
    pub offset: Expr,
    /// Degrees to tilt it about the base plane's X axis, after offsetting. For `kind` angle: the
    /// angle to turn the base plane by about the axis or edge.
    #[serde(default = "d_zero")]
    pub angle: Expr,
    /// Offset the other way (for kind angle: turn the normal round).
    #[serde(default)]
    pub flip: bool,
    /// Measure from a flat face of the part instead of `base`: by number (`{"index": 3}`), by a
    /// point near it (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in
    /// model.faces), read against the part as it is just before this feature. The plane follows
    /// the face when the part changes. For kind tangent: the round face to touch.
    #[serde(default, skip_serializing)]
    pub face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face_ref: Option<Value>,
    /// Kind midplane: the second flat face, when the planes are faces.
    #[serde(default, skip_serializing)]
    pub face2: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face2_ref: Option<Value>,
    /// Kind three_points: the points, each `[x, y, z]` or the name of a work point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p1: Option<PointArg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p2: Option<PointArg>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p3: Option<PointArg>,
    /// Kind angle: the work axis to turn about, `X`, `Y`, `Z` or the name of a work axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about_axis: Option<String>,
    /// Kind angle: a straight or circular edge to turn about instead of an axis.
    #[serde(default, skip_serializing)]
    pub about_edge: Option<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub about_ref: Option<Value>,
    /// Kind tangent: a place near where the plane should touch the cylinder, `[x, y, z]` or the
    /// name of a work point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<PointArg>,
    /// Kind midplane: the names of the two planes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane2: Option<String>,
    /// A plane the program made for its own construction (a loft section, the top of a screw
    /// head): it is not drawn in the 3D view unless the eye in the Model tree is turned on. It
    /// works like any other plane.
    #[serde(default, skip_serializing_if = "is_false")]
    pub internal: bool,
}

impl FeatureFields for WorkPlaneFields {
    const TYPE: &'static str = "workplane";
    const NAME: &'static str = "Work Plane";

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.face
            .iter()
            .map(|p| ("face_ref", p))
            .chain(self.face2.iter().map(|p| ("face2_ref", p)))
            .collect()
    }

    fn curve_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        self.about_edge.iter().map(|p| ("about_ref", p)).collect()
    }
}

// ---------------------------------------------------------------- extrude

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum Extent {
    /// The given distance along the sketch normal.
    #[default]
    Distance,
    /// The distance, shared half each way from the sketch plane.
    Symmetric,
    /// `distance` on one side of the sketch plane and `distance2` on the other.
    TwoDistances,
    /// Clear through the whole part, in both directions.
    ThroughAll,
    /// Up to the next flat face in the way.
    ToNext,
    /// Up to the face given as `end_face`, carried on as the surface it lies on.
    ToFace,
    /// From the face `start_face` to the face `end_face`.
    Between,
}

/// Push a sketch's closed regions into a solid.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtrudeFields {
    /// Id of the sketch feature that holds the profile.
    #[serde(default)]
    pub sketch_id: i64,
    /// The regions to extrude, as `[sketch id, u, v]` points that lie on them. Left empty, the whole
    /// sketch is used: outer loops with the loops inside them as holes. Prefer `regions`.
    #[serde(default)]
    pub profiles: Vec<[f64; 3]>,
    #[serde(default = "d_ten")]
    pub distance: Expr,
    #[serde(default)]
    pub extent: Extent,
    #[serde(default)]
    pub operation: Operation,
    #[serde(default)]
    pub body_name: String,
    /// Extrude the other way.
    #[serde(default)]
    pub reversed: bool,
    /// Degrees the sides lean: positive opens the shape outward as it goes.
    #[serde(default = "d_zero")]
    pub taper: Expr,
    /// For `two_distances`: the distance on the other side of the sketch plane, against the direction of `distance`.
    #[serde(default = "d_five")]
    pub distance2: Expr,
    /// Taper of the second side (`symmetric` and `two_distances`), in degrees. Left out, it is the same as `taper`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper2: Option<Expr>,
    /// Region numbers of the sketch to use (from `part.regions`). Replaces `profiles`.
    #[serde(default, skip_serializing)]
    pub regions: Option<Vec<usize>>,
    /// For `to_face` and `between`: the face to end on, by number, point or description as in
    /// model.faces, read against the part as it is just before this feature.
    #[serde(default, skip_serializing)]
    pub end_face: Option<Pick<FaceFilter>>,
    /// For `between`: the face to start from.
    #[serde(default, skip_serializing)]
    pub start_face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub end_ref: Option<Value>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub start_ref: Option<Value>,
}

impl FeatureFields for ExtrudeFields {
    const TYPE: &'static str = "extrude";
    const NAME: &'static str = "Extrude";

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        let mut v = Vec::new();
        if let Some(p) = &self.end_face {
            v.push(("end_ref", p));
        }
        if let Some(p) = &self.start_face {
            v.push(("start_ref", p));
        }
        v
    }

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        let bad = |m: &str| sf_core::command::CommandError::new("invalid_input", m.to_owned());
        match self.extent {
            Extent::ToFace if self.end_face.is_none() => Err(bad(
                "`to_face` needs `end_face`: the face to end on.",
            )
            .with_hint("Find the face with model.faces, or describe it: {\"where\": {...}}.")),
            Extent::Between if self.end_face.is_none() || self.start_face.is_none() => Err(bad(
                "`between` needs both `start_face` and `end_face`.",
            )
            .with_hint("Find the faces with model.faces, or describe them: {\"where\": {...}}.")),
            Extent::ToFace | Extent::Between => Ok(()),
            _ if self.end_face.is_some() || self.start_face.is_some() => Err(bad(
                "`end_face` and `start_face` are only used with the extents `to_face` and `between`.",
            )),
            _ => Ok(()),
        }
    }
    fn sketch_id(&self) -> Option<i64> {
        Some(self.sketch_id)
    }
    fn regions(&self) -> Option<&[usize]> {
        self.regions.as_deref()
    }
}

// ---------------------------------------------------------------- revolve

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
pub enum Axis {
    /// The sketch's X axis.
    #[default]
    X,
    /// The sketch's Y axis.
    Y,
    /// A line of the sketch, named by `axis_entity`. Older form of `axis_line`.
    #[serde(rename = "entity")]
    Entity,
    /// The line through the origin along the world X direction.
    #[serde(rename = "world_x")]
    WorldX,
    /// The line through the origin along the world Y direction.
    #[serde(rename = "world_y")]
    WorldY,
    /// The line through the origin along the world Z direction.
    #[serde(rename = "world_z")]
    WorldZ,
}

/// Turn a sketch's closed regions about an axis.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevolveFields {
    #[serde(default)]
    pub sketch_id: i64,
    /// See `extrude`: points on the regions to use. Prefer `regions`.
    #[serde(default)]
    pub profiles: Vec<[f64; 3]>,
    /// Degrees of turn.
    #[serde(default = "d_360")]
    pub angle: Expr,
    #[serde(default)]
    pub operation: Operation,
    #[serde(default)]
    pub body_name: String,
    /// What to turn about: `X` or `Y` (the sketch's own axes), `world_x`, `world_y`, `world_z`
    /// (the line through the origin along that direction). Left out, the sketch's one
    /// construction line is used when it has one (two or more: say which with `axis_line`),
    /// else the sketch's X axis. Give only one of `axis`, `axis_line` and `axis_edge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<Axis>,
    /// Id of the sketch line to turn about, when `axis` is `entity`. Older form of `axis_line`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub axis_entity: i64,
    /// Turn about a line of the profile's sketch (a construction line or an ordinary one),
    /// by its entity id: the line, carried on without end, is the axis. The profile must not
    /// cross it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_line: Option<i64>,
    /// Turn about a straight edge of the part as it stands before this feature: by number
    /// (`{"index": n}`), by a point near it (`{"near": [x, y, z]}`) or by a description
    /// (`{"where": {...}}`, as in model.edges); it must fit one straight edge. The axis follows
    /// the edge when the part changes. The profile must not cross it.
    #[serde(default, skip_serializing)]
    pub axis_edge: Option<Pick<EdgeFilter>>,
    /// The kept reference to `axis_edge`; written by the program.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub axis_ref: Option<Value>,
    #[serde(default)]
    pub reversed: bool,
    /// Share the angle half each way from the sketch plane.
    #[serde(default)]
    pub both: bool,
    /// Region numbers of the sketch to use (from `part.regions`). Replaces `profiles`.
    #[serde(default, skip_serializing)]
    pub regions: Option<Vec<usize>>,
}
fn d_360() -> Expr {
    e("360")
}

impl FeatureFields for RevolveFields {
    const TYPE: &'static str = "revolve";
    const NAME: &'static str = "Revolve";
    fn sketch_id(&self) -> Option<i64> {
        Some(self.sketch_id)
    }
    fn regions(&self) -> Option<&[usize]> {
        self.regions.as_deref()
    }
    fn edge_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        self.axis_edge.iter().map(|p| ("axis_ref", p)).collect()
    }
    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        let given = [
            self.axis.is_some() || self.axis_entity != 0,
            self.axis_line.is_some(),
            self.axis_edge.is_some(),
        ];
        if given.iter().filter(|g| **g).count() > 1 {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "Give one way to name the axis: `axis`, `axis_line` or `axis_edge`, not several.",
            )
            .with_hint("To change from one to another, give the new one only when editing."));
        }
        Ok(())
    }
    fn finish(m: &mut Map<String, Value>) {
        // written only when set, as the old program did
        if m.get("both") == Some(&Value::Bool(false)) {
            m.shift_remove("both");
        }
        // a feature made now never turns a missing cut round by itself
        m.insert("explicit_direction".into(), Value::Bool(true));
    }
}

// ---------------------------------------------------------------- sweep, loft

/// Drag a profile along a path drawn in another sketch.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SweepFields {
    /// Id of the sketch with the profile.
    #[serde(default)]
    pub sketch_id: i64,
    /// Id of the sketch with the path: its longest open chain (or a closed loop). A different sketch.
    #[serde(default)]
    pub path_id: i64,
    #[serde(default)]
    pub profiles: Vec<[f64; 3]>,
    #[serde(default)]
    pub operation: Operation,
    #[serde(default)]
    pub body_name: String,
    /// Region numbers of the profile sketch to use. Replaces `profiles`.
    #[serde(default, skip_serializing)]
    pub regions: Option<Vec<usize>>,
    /// Turn the profile this many degrees about the path from start to end, evenly by length
    /// (positive is counter-clockwise looking along the path). The path must be smooth. Not with
    /// a guide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twist: Option<Expr>,
    /// Id of a sketch or 3D sketch with a guide curve beside the path: the profile turns to keep
    /// pointing at it (and with `guide_mode` scale, is also sized so that its rim keeps touching it).
    #[serde(default, skip_serializing_if = "no_guide")]
    pub guide_id: Option<i64>,
    /// What the guide does: orient (the default: turns the profile, its size stays) or scale (also
    /// sizes the profile about the path so that its rim stays on the guide; the guide must start on
    /// the rim).
    #[serde(default, skip_serializing_if = "SweepGuideMode::left_out")]
    pub guide_mode: Option<SweepGuideMode>,
}

/// What a sweep's guide curve does to the profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum SweepGuideMode {
    #[default]
    Orient,
    Scale,
}

impl SweepGuideMode {
    fn left_out(v: &Option<SweepGuideMode>) -> bool {
        v.is_none_or(|m| m == SweepGuideMode::Orient)
    }
}

fn no_guide(v: &Option<i64>) -> bool {
    v.is_none_or(|id| id == 0)
}

impl FeatureFields for SweepFields {
    const TYPE: &'static str = "sweep";
    const NAME: &'static str = "Sweep";
    fn sketch_id(&self) -> Option<i64> {
        Some(self.sketch_id)
    }
    fn regions(&self) -> Option<&[usize]> {
        self.regions.as_deref()
    }
    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        let guide = self.guide_id.unwrap_or(0);
        if guide != 0 && self.twist.is_some() {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "A sweep is turned either by a twist or by a guide curve, not both.",
            )
            .with_hint("Leave out `twist` to follow the guide, or `guide_id` to twist evenly."));
        }
        if guide != 0 && (guide == self.path_id || guide == self.sketch_id) {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "The guide must be a sketch of its own, not the path or the profile.",
            ));
        }
        if guide == 0 && !SweepGuideMode::left_out(&self.guide_mode) {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "`guide_mode` scale needs a guide curve: `guide_id`.",
            ));
        }
        Ok(())
    }
}

/// Blend between two or more sketches.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoftFields {
    /// Ids of the sketches to blend between, in order. At least two, each with a closed profile.
    #[serde(default)]
    pub sections: Vec<i64>,
    #[serde(default)]
    pub operation: Operation,
    #[serde(default)]
    pub body_name: String,
    /// Straight between sections instead of a smooth blend.
    #[serde(default)]
    pub ruled: bool,
    /// Make a solid. False gives only the skin.
    #[serde(default = "yes")]
    pub closed: bool,
    /// Rails that guide the skin: none (the default), one (`rail1`) or two (`rail1` and `rail2`).
    /// A rail is a sketch or 3D sketch with one curve that touches the outline of every section and
    /// runs from the first section to the last; with two, the section turns and is scaled so that it
    /// keeps touching the second rail.
    #[serde(default, skip_serializing_if = "LoftRails::is_none")]
    pub rails: LoftRails,
    /// The sketch (or 3D sketch) of the first rail.
    #[serde(default, skip_serializing_if = "is_zero_id")]
    pub rail1: i64,
    /// The sketch (or 3D sketch) of the second rail.
    #[serde(default, skip_serializing_if = "is_zero_id")]
    pub rail2: i64,
    /// How smooth the skin is between the sections when there are no rails and `smoothing` is on:
    /// c2 curvature continuous (the default), c1 tangent continuous, c0 only joined. (Without
    /// smoothing the kernel interpolates the sections exactly and this makes no difference.)
    #[serde(default, skip_serializing_if = "LoftContinuity::is_c2")]
    pub continuity: LoftContinuity,
    /// Let the kernel smooth the skin (it then passes the sections a little less exactly).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smoothing: bool,
    /// How the skin leaves the first section: free (the default, wherever the blend takes it),
    /// normal (square to the sketch's plane) or tangent (along `start_direction`). Not with
    /// rails or straight (ruled) lofts.
    #[serde(default, skip_serializing_if = "LoftEnd::is_free")]
    pub start: LoftEnd,
    /// How the skin reaches the last section: free, normal or tangent (along `end_direction`).
    #[serde(default, skip_serializing_if = "LoftEnd::is_free")]
    pub end: LoftEnd,
    /// For a tangent start: the direction the skin runs in at the first section, an axis
    /// (`x`, `-y`, `z`) or three numbers (`1, 0, 1`). It may not lie in the sketch's plane; it is
    /// turned to point towards the next section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_direction: Option<String>,
    /// For a tangent end: the direction the skin runs in at the last section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_direction: Option<String>,
    /// How strongly the start direction pulls the skin, above 0 and at most 4 (1 when left out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_weight: Option<Expr>,
    /// How strongly the end direction pulls the skin, above 0 and at most 4 (1 when left out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_weight: Option<Expr>,
}

/// How a loft leaves its first section or reaches its last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoftEnd {
    #[default]
    Free,
    Normal,
    Tangent,
}

impl LoftEnd {
    fn is_free(&self) -> bool {
        *self == LoftEnd::Free
    }
}

/// How many rails guide a loft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoftRails {
    #[default]
    None,
    One,
    Two,
}

impl LoftRails {
    fn is_none(&self) -> bool {
        *self == LoftRails::None
    }
}

/// The continuity of a loft's skin between its sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum LoftContinuity {
    #[default]
    C2,
    C1,
    C0,
}

impl LoftContinuity {
    fn is_c2(&self) -> bool {
        *self == LoftContinuity::C2
    }
}

fn is_zero_id(v: &i64) -> bool {
    *v == 0
}

impl FeatureFields for LoftFields {
    const TYPE: &'static str = "loft";
    const NAME: &'static str = "Loft";

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        let need = match self.rails {
            LoftRails::None => 0,
            LoftRails::One => 1,
            LoftRails::Two => 2,
        };
        if need >= 1 && self.rail1 == 0 || need == 2 && self.rail2 == 0 {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                format!(
                    "A loft with {} rail{} needs the sketch of each: `rail1`{}.",
                    if need == 1 { "one" } else { "two" },
                    if need == 1 { "" } else { "s" },
                    if need == 2 { " and `rail2`" } else { "" }
                ),
            )
            .with_hint("Draw each rail as one curve that touches every section, from the first to the last."));
        }
        if need == 2 && self.rail1 == self.rail2 {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "The two rails must be different sketches.",
            ));
        }
        let ends = [
            (self.start, &self.start_direction, "start"),
            (self.end, &self.end_direction, "end"),
        ];
        for (end, direction, which) in ends {
            if end == LoftEnd::Tangent
                && direction
                    .as_deref()
                    .and_then(crate::features::loft::parse_direction)
                    .is_none()
            {
                return Err(sf_core::command::CommandError::new(
                    "invalid_input",
                    format!(
                        "A tangent {which} needs `{which}_direction`: an axis (x, -y, z) or three numbers (1, 0, 1)."
                    ),
                )
                .with_hint("Or set it to normal, square to the sketch."));
            }
        }
        if (self.start != LoftEnd::Free || self.end != LoftEnd::Free) && (self.ruled || need > 0) {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "End conditions (normal, tangent) are for a smooth loft between the sketches only, not a straight one or one along rails.",
            )
            .with_hint("Set start and end to free, or untick straight and choose no rails."));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- hole

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum HoleType {
    #[default]
    Simple,
    Counterbore,
    Countersink,
}

/// What a hole made for a thread is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum HolePurpose {
    /// A bolt goes through it: the clearance hole of the table.
    #[default]
    Clearance,
    /// A thread is cut in it: drilled for the tap.
    Tapped,
}

/// How loose a clearance hole is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum HoleFit {
    Close,
    #[default]
    Medium,
    Coarse,
}

/// The head of the screw a clearance hole is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScrewHead {
    /// No recess: the head sits on the surface.
    #[default]
    None,
    /// A socket head (ISO 4762): a counterbore of the table's size.
    SocketCap,
    /// A flat countersunk head (ISO 10642): a 90 degree countersink of the table's size.
    Countersunk,
}

/// Holes at the centres of the circles in a sketch.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HoleFields {
    /// Id of the sketch whose (non-construction) circles mark the hole centres.
    #[serde(default)]
    pub sketch_id: i64,
    /// Hole diameter.
    #[serde(default = "d_five")]
    pub diameter: Expr,
    /// Depth, when `through` is false.
    #[serde(default = "d_ten")]
    pub depth: Expr,
    /// Right through the part.
    #[serde(default = "yes")]
    pub through: bool,
    #[serde(default)]
    pub hole_type: HoleType,
    /// Counterbore or countersink diameter.
    #[serde(default = "d_ten")]
    pub cb_diameter: Expr,
    /// Counterbore depth.
    #[serde(default = "d_four")]
    pub cb_depth: Expr,
    /// Countersink angle in degrees.
    #[serde(default = "d_ninety")]
    pub cs_angle: Expr,
    /// Drill the other way. By default a hole goes into the material.
    #[serde(default)]
    pub flip: bool,
    /// Where the holes go: `circles` (the centres of the sketch's circles, the default),
    /// `sketch_points` (the sketch's points), `two_edges` (on the flat `face`, `distance1` from
    /// `edge1` and `distance2` from `edge2`, measured square to each edge in the face's plane) or
    /// `work_point` (on the flat `face`, where the work point `point` falls on it, e.g. one made
    /// at a vertex). With `two_edges` and `work_point` no sketch is needed and the hole is
    /// drilled square to the face, into the part.
    #[serde(default, skip_serializing_if = "HolePlacement::is_circles")]
    pub placement: HolePlacement,
    /// `two_edges` and `work_point`: the flat face the hole starts on, by number
    /// (`{"index": 3}`), by a point near it (`{"near": [x, y, z]}`) or by a description
    /// (`{"where": {...}}`), as the part is just before this feature.
    #[serde(default, skip_serializing)]
    pub face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face_ref: Option<Value>,
    /// `two_edges`: the first straight edge the centre is measured from.
    #[serde(default, skip_serializing)]
    pub edge1: Option<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub edge1_ref: Option<Value>,
    /// `two_edges`: the second straight edge; it must not run the same way as the first.
    #[serde(default, skip_serializing)]
    pub edge2: Option<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub edge2_ref: Option<Value>,
    /// `two_edges`: how far the centre is from `edge1`, into the face (10 when left out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance1: Option<Expr>,
    /// `two_edges`: how far the centre is from `edge2`, into the face (10 when left out).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance2: Option<Expr>,
    /// `work_point`: the name of the work point the hole is centred on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub point: String,
    /// A conical (tapered) hole: the angle in degrees between the wall and the axis, the hole
    /// getting narrower as it goes in. `diameter` is the size where the hole starts. 0, the
    /// default, is a straight hole. Not for a tapped hole.
    #[serde(default = "zero_text", skip_serializing_if = "is_zero_text")]
    pub taper: Expr,
    /// A blind hole with a drill point: `shoulder` (the default) when `depth` is the depth of the
    /// full diameter and the point goes beyond it, `tip` when `depth` goes to the tip of the point.
    #[serde(default, skip_serializing_if = "DepthTo::is_shoulder")]
    pub depth_to: DepthTo,
    /// A thread from the tables (`M6`, `M8x1`, `1/4-20 UNC`, `G1/2`; see `thread.list`). The hole
    /// is then made for that thread, and `diameter`, `cb_diameter`, `cb_depth` and `cs_angle` are
    /// not used: the sizes come from the tables.
    #[serde(default)]
    pub standard: String,
    /// With a thread: a hole a bolt goes through, or one that is tapped.
    #[serde(default)]
    pub purpose: HolePurpose,
    /// A clearance hole: how loose.
    #[serde(default)]
    pub fit: HoleFit,
    /// A clearance hole: the head of the screw, which gets its recess.
    #[serde(default)]
    pub head: ScrewHead,
    /// A tapped hole: how far from the surface the thread goes. Left blank it goes as far as the
    /// hole does.
    #[serde(default = "blank")]
    pub thread_length: Expr,
    /// A tapped hole: cut the thread as geometry, so that it can be seen and measured. Otherwise
    /// it is only noted (see `part.threads`), as a drawing needs it.
    #[serde(default)]
    pub modelled: bool,
    /// A blind hole (`through` false): end in the cone a twist drill leaves instead of a flat
    /// bottom. `depth` is still the depth of the full diameter; the point goes beyond it.
    #[serde(default)]
    pub drill_point: bool,
    /// The included angle of the drill point in degrees (118 for the usual twist drill).
    #[serde(default = "d_point_angle")]
    pub point_angle: Expr,
    /// A tapped hole: a left-hand thread instead of the usual right-hand one.
    #[serde(default)]
    pub left_hand: bool,
    /// A tapped hole: how many starts the thread has (1 to 8). The lead, how far it climbs a
    /// turn, is the pitch times this.
    #[serde(default = "d_starts")]
    pub starts: Expr,
}
fn d_point_angle() -> Expr {
    e("118")
}
fn d_starts() -> Expr {
    e("1")
}
fn blank() -> Expr {
    e("")
}
fn d_five() -> Expr {
    e("5")
}
fn d_four() -> Expr {
    e("4")
}
fn d_ninety() -> Expr {
    e("90")
}

/// Where the holes of a hole feature are placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum HolePlacement {
    /// At the centres of the circles of the sketch.
    #[default]
    Circles,
    /// At the points of the sketch.
    SketchPoints,
    /// On a flat face, at a distance from each of two straight edges.
    TwoEdges,
    /// On a flat face, at a work point (made at a vertex, a midpoint, ...).
    WorkPoint,
}

impl HolePlacement {
    fn is_circles(&self) -> bool {
        *self == HolePlacement::Circles
    }
}

/// What the depth of a blind hole with a drill point is measured to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum DepthTo {
    /// To the shoulder: where the full diameter ends and the point begins.
    #[default]
    Shoulder,
    /// To the tip of the drill point.
    Tip,
}

impl DepthTo {
    fn is_shoulder(&self) -> bool {
        *self == DepthTo::Shoulder
    }
}

fn zero_text() -> Expr {
    e("0")
}
fn is_zero_text(x: &Expr) -> bool {
    x.0.trim() == "0"
}

impl FeatureFields for HoleFields {
    const TYPE: &'static str = "hole";
    const NAME: &'static str = "Hole";
    fn sketch_id(&self) -> Option<i64> {
        Some(self.sketch_id)
    }

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.face.iter().map(|p| ("face_ref", p)).collect()
    }

    fn curve_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        let mut out = Vec::new();
        out.extend(self.edge1.iter().map(|p| ("edge1_ref", p)));
        out.extend(self.edge2.iter().map(|p| ("edge2_ref", p)));
        out
    }

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        let bad = |m: &str| sf_core::command::CommandError::new("invalid_input", m.to_owned());
        match self.placement {
            HolePlacement::Circles | HolePlacement::SketchPoints if self.sketch_id == 0 => Err(
                bad("Say which sketch marks the holes, with `sketch_id`.").with_hint(
                    "Or place the hole on a face with `placement`: two_edges or work_point.",
                ),
            ),
            HolePlacement::TwoEdges if self.face.is_none() => Err(bad(
                "`two_edges` needs `face`: the flat face the hole starts on.",
            )),
            HolePlacement::TwoEdges if self.edge1.is_none() || self.edge2.is_none() => Err(bad(
                "`two_edges` needs `edge1` and `edge2`: the two straight edges the centre is measured from.",
            )),
            HolePlacement::WorkPoint if self.face.is_none() => Err(bad(
                "`work_point` needs `face`: the flat face the hole starts on.",
            )),
            HolePlacement::WorkPoint if self.point.trim().is_empty() => Err(bad(
                "`work_point` needs `point`: the name of the work point (see part.work_geometry).",
            )
            .with_hint("Make one at a vertex with feature.add_work_point, mode vertex.")),
            _ => Ok(()),
        }
    }
}

// ---------------------------------------------------------------- thread

/// A thread on a round face: on a shaft (external) or in a hole (internal). The face must be a
/// cylinder; whether it is a shaft or a hole is read from which way its outside points.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThreadFields {
    /// The cylindrical face: by number (`{"index": 3}`), by a point near it (`{"near": [x, y, z]}`)
    /// or by a description (`{"where": {...}}`, as in model.faces), as the part is just before
    /// this feature. It is found again when the part changes.
    #[serde(default, skip_serializing)]
    pub face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face_ref: Option<Value>,
    /// The thread, from the tables (see thread.list): `M6`, `M8x1`, `1/4-20 UNC`. Tapered pipe
    /// threads are modelled on a cone (1 in 16 on the diameter): `NPT 1/2` (or `1/2 NPT`), and
    /// `R 1/2` on a pipe or `Rc 1/2` in a fitting (ISO 7-1, the sizes of G).
    #[serde(default)]
    pub standard: String,
    /// A metric thread's tolerance class (ISO 965-1): `6g`, `4h`, `5g6g` on a shaft, `6H`, `7H`,
    /// `5H6H` in a hole. The thread is then modelled in the middle of the class's zone (the shaft
    /// turned to the middle of the major diameter's zone, the hole opened to the middle of the
    /// minor one's) and part.threads gives its limits. Blank: the basic profile.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tolerance_class: String,
    /// How far along the face the thread goes, from its lower end along the axis. Blank: the whole
    /// face (for a tapered pipe thread: its standard length, as far as the face goes).
    #[serde(default = "blank")]
    pub length: Expr,
    /// Start from the upper end instead of the lower.
    #[serde(default)]
    pub from_top: bool,
    /// Cut the thread as geometry, so that it can be seen and measured. Otherwise it is only noted
    /// (see `part.threads`), as a drawing needs it.
    #[serde(default)]
    pub modelled: bool,
    /// A left-hand thread instead of the usual right-hand one.
    #[serde(default)]
    pub left_hand: bool,
    /// How many starts the thread has (1 to 8). The lead, how far it climbs a turn, is the pitch
    /// times this.
    #[serde(default = "d_starts")]
    pub starts: Expr,
}

impl FeatureFields for ThreadFields {
    const TYPE: &'static str = "thread";
    const NAME: &'static str = "Thread";

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.face.iter().map(|p| ("face_ref", p)).collect()
    }
}

// ---------------------------------------------------------------- coil

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum CoilShape {
    /// A round wire of `wire_diameter`.
    #[default]
    Round,
    /// A rectangular wire, `width` across the coil's radius and `height` along its axis.
    Rectangular,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum Handedness {
    /// Counter-clockwise going up the axis, seen from the tip of the axis (a normal screw).
    #[default]
    Right,
    /// Clockwise going up the axis: the right-handed coil mirrored in the plane through the axis
    /// and the coil's start direction.
    Left,
}

/// A helical solid: a spring, a worm or a helical rib. A wire (round, or a rectangle in the plane
/// through the axis) is carried along a helix. The axis of the coil is the line through `origin`
/// along `axis` (the Z axis from the origin by default). The helix starts at `radius` from the
/// axis, in the plane through `origin` square to it, in the direction +X (for a Z axis; for another
/// axis, the +X direction turned along with the Z axis by the shortest turn onto it), and climbs
/// `pitch` along `axis` for every turn. Seen from the tip of the axis, a right-handed coil runs
/// counter-clockwise going up. The wire stays in the plane through the axis, so the volume is
/// the wire's area times 2 pi `radius` times `turns`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoilFields {
    /// The wire's section.
    #[serde(default)]
    pub shape: CoilShape,
    /// Diameter of a round wire. It must be below `pitch`, or the turns would overlap.
    #[serde(default = "d_coil_two")]
    pub wire_diameter: Expr,
    /// Width of a rectangular wire, across the coil's radius.
    #[serde(default = "d_coil_three")]
    pub width: Expr,
    /// Height of a rectangular wire, along the axis. It must be below `pitch`.
    #[serde(default = "d_coil_two")]
    pub height: Expr,
    /// Radius of the helix: from the axis to the centre of the wire. It must exceed half the
    /// wire's diameter (or width), so that the coil does not cross its own axis.
    #[serde(default = "d_coil_ten")]
    pub radius: Expr,
    /// How far the coil climbs in one turn.
    #[serde(default = "d_coil_five")]
    pub pitch: Expr,
    /// Number of turns, fractions allowed. Above 0 and below 200.
    #[serde(default = "d_coil_five")]
    pub turns: Expr,
    #[serde(default)]
    pub handedness: Handedness,
    /// Cut the two ends flat and square to the axis, at the planes through the helix's first and
    /// last points (so half the wire at each end is ground away), instead of leaving the wire's
    /// end square to the helix.
    #[serde(default)]
    pub ground_ends: bool,
    /// How the coil meets the part: `join` (the default), `cut`, `intersect` or `new`.
    #[serde(default)]
    pub operation: Operation,
    /// Name of the body, when the operation is `new`.
    #[serde(default)]
    pub body_name: String,
    /// A point on the coil's axis where the coil starts: x, y, z.
    #[serde(default = "d_origin")]
    pub origin: [Expr; 3],
    /// The direction the coil climbs along: x, y, z (any length, not all zero). Z when left out.
    #[serde(default = "d_coil_axis")]
    pub axis: [Expr; 3],
}
fn d_coil_two() -> Expr {
    e("2")
}
fn d_coil_three() -> Expr {
    e("3")
}
fn d_coil_ten() -> Expr {
    e("10")
}
fn d_coil_five() -> Expr {
    e("5")
}
fn d_coil_axis() -> [Expr; 3] {
    [e("0"), e("0"), e("1")]
}

impl FeatureFields for CoilFields {
    const TYPE: &'static str = "coil";
    const NAME: &'static str = "Coil";
}

// ---------------------------------------------------------------- move, mirror, pattern

/// Turn and shift the whole part, which becomes one body. Turns are about the world X, then Y,
/// then Z axis through the origin, in degrees; then the shift.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveFields {
    #[serde(default = "d_zero")]
    pub dx: Expr,
    #[serde(default = "d_zero")]
    pub dy: Expr,
    #[serde(default = "d_zero")]
    pub dz: Expr,
    #[serde(default = "d_zero")]
    pub rx: Expr,
    #[serde(default = "d_zero")]
    pub ry: Expr,
    #[serde(default = "d_zero")]
    pub rz: Expr,
}

impl FeatureFields for MoveFields {
    const TYPE: &'static str = "move";
    const NAME: &'static str = "Move Body";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum MirrorScope {
    /// The whole part.
    #[default]
    Body,
    /// What the features in `parents` made.
    Features,
}

/// Copy across a plane.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MirrorFields {
    /// The plane to mirror in: `XY`, `XZ`, `YZ`, or the name of a work plane.
    #[serde(default = "d_xy")]
    pub plane: String,
    #[serde(default)]
    pub scope: MirrorScope,
    /// Ids of the features to mirror, when `scope` is `features`.
    #[serde(default)]
    pub parents: Vec<i64>,
}

impl FeatureFields for MirrorFields {
    const TYPE: &'static str = "mirror";
    const NAME: &'static str = "Mirror";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum PatternMode {
    /// Copies in a grid along two axes.
    #[default]
    Rectangular,
    /// Copies turned about an axis through the origin.
    Circular,
    /// Copies along a path: a curve of a sketch (`path_id`) or an edge of the part (`path`).
    Path,
    /// Copies at the points of a sketch (`points_id`).
    Points,
}

/// Copies of what earlier features made.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternFields {
    #[serde(default)]
    pub mode: PatternMode,
    /// Ids of the features to copy.
    #[serde(default)]
    pub parents: Vec<i64>,
    /// Number of copies in the first direction (rectangular) or in all (circular), counting the original.
    #[serde(default = "d_three")]
    pub count1: Expr,
    #[serde(default = "d_twenty")]
    pub spacing1: Expr,
    /// `X`, `Y` or `Z`.
    #[serde(default = "d_x")]
    pub dir1: String,
    #[serde(default = "d_one")]
    pub count2: Expr,
    #[serde(default = "d_twenty")]
    pub spacing2: Expr,
    #[serde(default = "d_y")]
    pub dir2: String,
    /// Circular: the axis through the origin, `X`, `Y` or `Z`.
    #[serde(default = "d_z")]
    pub axis: String,
    /// Circular, when `full_circle` is false: degrees from first to last copy.
    #[serde(default = "d_360")]
    pub angle: Expr,
    /// Circular: spread the copies evenly round a whole turn.
    #[serde(default = "yes")]
    pub full_circle: bool,
    /// Circular: turn about a work axis (its name) instead of `axis`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Place the pattern in a coordinate system (its name): `dir1`, `dir2` and `axis` are then
    /// its X, Y and Z, and a circular pattern turns about its origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>,
    /// Path: id of the sketch whose curve is the path (copies are `count1` of them, `spacing1`
    /// apart along it).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub path_id: i64,
    /// Path: an edge of the part as the path, instead of a sketch.
    #[serde(default, skip_serializing)]
    pub path: Option<Pick<EdgeFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub path_ref: Option<Value>,
    /// Path: spread the `count1` copies over the whole length of the path instead of `spacing1` apart.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spread: bool,
    /// Path: `keep` the direction of the original (only moved), or `follow` the path (turned with it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<String>,
    /// Points: id of the sketch whose points are the places.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub points_id: i64,
    /// Points: where the original is, `first_point` (the default: one copy for every point) or
    /// `origin` (the sketch's origin: a copy at every point besides the original).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Faces whose features are copied: a pattern of a face is a pattern of the feature that made
    /// it (an extrude, revolve, hole …), found again after every rebuild, alongside `parents`.
    /// Picked as the part is just before the pattern; see model.face_owner. A face made by a
    /// feature that adds or cuts no solid of its own (fillet, shell, moved body) is refused.
    #[serde(default, skip_serializing)]
    pub faces: Vec<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
}
fn d_three() -> Expr {
    e("3")
}
fn d_one() -> Expr {
    e("1")
}

impl FeatureFields for PatternFields {
    const TYPE: &'static str = "pattern";
    const NAME: &'static str = "Pattern";

    fn picks(&self) -> Option<Picks<'_>> {
        (!self.faces.is_empty()).then_some(Picks::Faces(&self.faces))
    }

    fn curve_picks(&self) -> Vec<(&'static str, &Pick<EdgeFilter>)> {
        self.path.iter().map(|p| ("path_ref", p)).collect()
    }
}

// ---------------------------------------------------------------- import

/// A STEP, IGES or BREP file brought in as a body.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportFields {
    /// The file, relative to the folder the part is saved in (or the project folder).
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub operation: Operation,
    #[serde(default)]
    pub body_name: String,
}

impl FeatureFields for ImportFields {
    const TYPE: &'static str = "import";
    const NAME: &'static str = "Imported Body";
}

fn d_two() -> Expr {
    e("2")
}

/// Round edges with a constant radius. Say which edges with `edges`, or use `all_edges`.
/// The edges are remembered by what they are like (where, how long, which surfaces meet),
/// not by their numbers, so they are found again when earlier features change the part.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilletFields {
    /// The radius in millimetres.
    #[serde(default = "d_two")]
    pub radius: Expr,
    /// The edges to round: by number (`{"index": 3}`), by a point near the edge
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.edges),
    /// all as the part is just before this feature. See model.edges.
    #[serde(default, skip_serializing)]
    pub edges: Vec<Pick<EdgeFilter>>,
    /// Round every edge of the body.
    #[serde(default)]
    pub all_edges: bool,
    /// A radius that grows in a straight line along each edge, from `radius` to this one. The
    /// `radius` is at the end of the edge that comes first when the ends are compared by x, then
    /// y, then z (so the same end every time the part is built); this one is at the other end.
    /// Meant for a few picked edges, not for `all_edges`. Left out, the radius is constant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius_end: Option<Expr>,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
    /// What is rounded: `edges` (the default: the picked edges, constant or variable radius),
    /// `full_round` (the face `middle_face` between the two opposite faces `side_face1` and
    /// `side_face2` becomes a half round whose radius is half the gap between them) or `face`
    /// (the edges where `face1` meets `face2`, rounded with `radius`).
    #[serde(default, skip_serializing_if = "is_edges_kind")]
    pub kind: FilletKind,
    /// For `full_round`: the first of the two side faces (parallel planes facing away from or towards each other).
    #[serde(default, skip_serializing)]
    pub side_face1: Option<Pick<FaceFilter>>,
    /// For `full_round`: the face between them that is rounded away (a plane across the two sides).
    #[serde(default, skip_serializing)]
    pub middle_face: Option<Pick<FaceFilter>>,
    /// For `full_round`: the second side face.
    #[serde(default, skip_serializing)]
    pub side_face2: Option<Pick<FaceFilter>>,
    /// For `face`: the first face.
    #[serde(default, skip_serializing)]
    pub face1: Option<Pick<FaceFilter>>,
    /// For `face`: the second face; the edges the two share are rounded.
    #[serde(default, skip_serializing)]
    pub face2: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub side1_ref: Option<Value>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub middle_ref: Option<Value>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub side2_ref: Option<Value>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face1_ref: Option<Value>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face2_ref: Option<Value>,
}

/// What a fillet rounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum FilletKind {
    /// The picked edges.
    #[default]
    Edges,
    /// A face between two opposite faces, rounded all the way across.
    FullRound,
    /// The edges two chosen faces share.
    Face,
}

fn is_edges_kind(k: &FilletKind) -> bool {
    *k == FilletKind::Edges
}

impl FeatureFields for FilletFields {
    const TYPE: &'static str = "fillet";
    const NAME: &'static str = "Fillet";

    fn picks(&self) -> Option<Picks<'_>> {
        (self.kind == FilletKind::Edges).then_some(Picks::Edges {
            picks: &self.edges,
            all: self.all_edges,
        })
    }

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        let all = [
            ("side1_ref", &self.side_face1),
            ("middle_ref", &self.middle_face),
            ("side2_ref", &self.side_face2),
            ("face1_ref", &self.face1),
            ("face2_ref", &self.face2),
        ];
        all.into_iter()
            .filter_map(|(k, p)| p.as_ref().map(|p| (k, p)))
            .collect()
    }

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        let bad = |m: &str| sf_core::command::CommandError::new("invalid_input", m.to_owned());
        match self.kind {
            FilletKind::FullRound
                if self.side_face1.is_none()
                    || self.middle_face.is_none()
                    || self.side_face2.is_none() =>
            {
                return Err(bad(
                    "`full_round` needs `side_face1`, `middle_face` and `side_face2`.",
                )
                .with_hint(
                    "The middle face lies between the two side faces; find them with model.faces.",
                ));
            }
            FilletKind::Face if self.face1.is_none() || self.face2.is_none() => {
                return Err(bad("`face` needs `face1` and `face2`.").with_hint(
                    "The edges these two faces share are rounded; find the faces with model.faces.",
                ));
            }
            FilletKind::Edges
                if self.side_face1.is_some()
                    || self.middle_face.is_some()
                    || self.side_face2.is_some()
                    || self.face1.is_some()
                    || self.face2.is_some() =>
            {
                return Err(bad(
                    "`side_face1`, `middle_face`, `side_face2`, `face1` and `face2` need `kind` to be `full_round` or `face`.",
                ));
            }
            _ => {}
        }
        if self.radius_end.is_some() && self.all_edges {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "A radius that changes along the edge (`radius_end`) needs picked `edges`, not `all_edges`.",
            ));
        }
        Ok(())
    }
}

/// How the two sides of a chamfer are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChamferMode {
    /// `distance` along both faces.
    #[default]
    Equal,
    /// `distance` on the edge's reference face and `distance2` on the other face.
    TwoDistances,
    /// `distance` along the reference face, and the cut leaning `angle` degrees to that face.
    DistanceAngle,
}

fn is_default_mode(m: &ChamferMode) -> bool {
    *m == ChamferMode::Equal
}
fn is_false(b: &bool) -> bool {
    !*b
}

/// Cut edges with a chamfer. Say which edges with `edges`, or use `all_edges`. With `mode`
/// `equal` (the default) the cut is `distance` along both faces. With `two_distances` and
/// `distance_angle` the two sides differ, and the REFERENCE FACE of each edge says which side
/// `distance` is on: of the two faces that meet at the edge it is the one whose outward normal
/// points more upwards (larger z); when both are equally upright (a vertical edge) it is the
/// face with the lower index (see model.faces). `flip` takes the other face instead.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChamferFields {
    /// The distance from the edge along both faces, in millimetres (`equal`), or along the
    /// reference face (`two_distances`, `distance_angle`).
    #[serde(default = "d_one")]
    pub distance: Expr,
    /// `equal`, `two_distances` (needs `distance2`) or `distance_angle` (needs `angle`).
    #[serde(default, skip_serializing_if = "is_default_mode")]
    pub mode: ChamferMode,
    /// `two_distances`: the distance from the edge along the other face, in millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance2: Option<Expr>,
    /// `distance_angle`: the angle in degrees between the cut and the reference face, above 0
    /// and below 90. The cut then reaches `distance * tan(angle)` along the other face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Expr>,
    /// Measure `distance` on the other face of each edge than the reference face.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
    /// The edges to cut: by number (`{"index": 3}`), by a point near the edge
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.edges),
    /// all as the part is just before this feature.
    #[serde(default, skip_serializing)]
    pub edges: Vec<Pick<EdgeFilter>>,
    /// Cut every edge of the body.
    #[serde(default)]
    pub all_edges: bool,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
}

impl FeatureFields for ChamferFields {
    const TYPE: &'static str = "chamfer";
    const NAME: &'static str = "Chamfer";

    fn picks(&self) -> Option<Picks<'_>> {
        Some(Picks::Edges {
            picks: &self.edges,
            all: self.all_edges,
        })
    }

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        let bad = |m: &str| Err(sf_core::command::CommandError::new("invalid_input", m));
        match self.mode {
            ChamferMode::Equal => {
                if self.distance2.is_some() || self.angle.is_some() || self.flip {
                    return bad(
                        "`distance2`, `angle` and `flip` belong to the modes two_distances and distance_angle; set `mode`.",
                    );
                }
            }
            ChamferMode::TwoDistances => {
                if self.distance2.is_none() {
                    return bad(
                        "Mode two_distances needs `distance2`, the distance on the other face.",
                    );
                }
                if self.angle.is_some() {
                    return bad("`angle` belongs to the mode distance_angle.");
                }
            }
            ChamferMode::DistanceAngle => {
                if self.angle.is_none() {
                    return bad("Mode distance_angle needs `angle`, in degrees.");
                }
                if self.distance2.is_some() {
                    return bad("`distance2` belongs to the mode two_distances.");
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- draft

fn d_pull() -> Value {
    Value::String("z".to_owned())
}
fn d_bottom() -> String {
    "bottom".to_owned()
}

/// Tilt flat (or round, conical) faces about a neutral plane, the way a moulded part is given
/// draft so it can be pulled out of the mould. Pick the faces with `faces`. A positive angle
/// makes the body narrower going along `pull_direction` away from the neutral plane (and wider
/// the other way); a negative angle does the opposite. The neutral plane keeps its size.
/// A face perpendicular to the pull direction (the top and bottom of a box pulled along z)
/// cannot be drafted; faces parallel to it (the sides) are the ones to pick.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftFields {
    /// The faces to tilt: by number (`{"index": 3}`), by a point near the face
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.faces),
    /// all as the part is just before this feature. They are found again after a rebuild.
    #[serde(default, skip_serializing)]
    pub faces: Vec<Pick<FaceFilter>>,
    /// The direction the part is pulled out in: `x`, `y`, `z`, `-x`, `-y`, `-z` or `[x, y, z]`.
    #[serde(default = "d_pull")]
    pub pull_direction: Value,
    /// The draft angle in degrees, above 0 and below 89 (negative to widen instead).
    #[serde(default = "d_five")]
    pub angle_deg: Expr,
    /// The neutral plane: `bottom` or `top` (the lowest or highest point of the body along the
    /// pull direction), `XY`, `XZ`, `YZ`, or the name of a work plane (moved `neutral_offset`
    /// along its normal). `neutral_face` overrides it.
    #[serde(default = "d_bottom")]
    pub neutral: String,
    /// How far a named plane is moved along its normal, in millimetres.
    #[serde(default = "d_zero")]
    pub neutral_offset: Expr,
    /// A flat face of the part to use as the neutral plane (picked like `faces`, but one face).
    #[serde(default, skip_serializing)]
    pub neutral_face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub neutral_ref: Option<Value>,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
}

impl FeatureFields for DraftFields {
    const TYPE: &'static str = "draft";
    const NAME: &'static str = "Draft";

    fn picks(&self) -> Option<Picks<'_>> {
        Some(Picks::Faces(&self.faces))
    }

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.neutral_face
            .iter()
            .map(|p| ("neutral_ref", p))
            .collect()
    }

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        if self.faces.is_empty() {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "Say which faces to draft, with `faces`.",
            )
            .with_hint(
                "Find the numbers with model.faces, or describe them: {\"where\": {...}}.",
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- split

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum SplitKeep {
    /// Both sides stay, as two bodies.
    #[default]
    Both,
    /// Only the side the plane's normal points to.
    Above,
    /// Only the side the plane's normal points away from.
    Below,
}

/// Cut the body in two at a plane: keep both halves as separate bodies, or throw one side away.
/// The plane is XY, XZ, YZ or the name of a work plane, moved `offset` along its normal. `above`
/// is the side the plane's normal points to: +z for XY, +x for YZ and -y for XZ (that plane's normal
/// points to -y). Without `body_name` every body the plane cuts is split.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitFields {
    /// `XY`, `XZ`, `YZ` or a work plane's name.
    #[serde(default = "d_xy")]
    pub plane: String,
    /// Distance along the plane's normal, in millimetres.
    #[serde(default = "d_zero")]
    pub offset: Expr,
    /// `both` (two bodies), `above` or `below`.
    #[serde(default)]
    pub keep: SplitKeep,
    /// The body to split. Every body the plane cuts when left out.
    #[serde(default)]
    pub body_name: String,
}

impl FeatureFields for SplitFields {
    const TYPE: &'static str = "split";
    const NAME: &'static str = "Split";
}

// ---------------------------------------------------------------- thicken

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThickenDirection {
    /// Out of the material, the way the face looks.
    #[default]
    Outward,
    /// Into the material.
    Inward,
    /// Half the thickness each way.
    Both,
}

/// Make a solid from flat faces of the part by giving each a thickness along its normal: the
/// slab is `area * thickness` big. `operation` says what happens to the slab: `new` (the default)
/// leaves it as a body of its own, `join` adds it to the body (outward gives a boss), `cut` takes
/// it out of the body (inward gives a pocket of that depth). Only flat faces can be thickened.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThickenFields {
    /// The faces to thicken: by number (`{"index": 3}`), by a point near the face
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.faces),
    /// all as the part is just before this feature. They are found again after a rebuild.
    #[serde(default, skip_serializing)]
    pub faces: Vec<Pick<FaceFilter>>,
    /// The thickness in millimetres (the total, also for `both`).
    #[serde(default = "d_two")]
    pub thickness: Expr,
    /// `outward`, `inward` or `both`.
    #[serde(default)]
    pub direction: ThickenDirection,
    /// `new`, `join`, `cut` or `intersect`.
    #[serde(default = "d_new")]
    pub operation: Operation,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
}

impl FeatureFields for ThickenFields {
    const TYPE: &'static str = "thicken";
    const NAME: &'static str = "Thicken";

    fn picks(&self) -> Option<Picks<'_>> {
        Some(Picks::Faces(&self.faces))
    }

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        if self.faces.is_empty() {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "Say which faces to thicken, with `faces`.",
            )
            .with_hint(
                "Find the numbers with model.faces, or describe them: {\"where\": {...}}.",
            ));
        }
        Ok(())
    }
}

/// Hollow a solid out, leaving walls of the given thickness. The faces in `faces` are left
/// open. With none given the kernel does not hollow the body: it shrinks it inwards by the
/// thickness, so name at least one face to get a cavity.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellFields {
    /// The wall thickness in millimetres.
    #[serde(default = "d_two")]
    pub thickness: Expr,
    /// The faces to leave open: by number (`{"index": 3}`), by a point near the face
    /// (`{"near": [x, y, z]}`) or by a description (`{"where": {...}}`, as in model.faces),
    /// all as the part is just before this feature.
    #[serde(default, skip_serializing)]
    pub faces: Vec<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub refs: Vec<Value>,
    /// Which side of the surface the wall grows on: `inward` (the default; the outside of the part
    /// stays), `outward` (the inside stays) or `both` (half the thickness each way).
    #[serde(default)]
    pub direction: ShellDirection,
    /// Faces whose wall has the thickness `thick_thickness` instead of `thickness`, picked like
    /// `faces`. Not with `both`.
    #[serde(default, skip_serializing)]
    pub thick_faces: Vec<Pick<FaceFilter>>,
    /// The wall thickness of the faces in `thick_faces`.
    #[serde(default = "d_four")]
    pub thick_thickness: Expr,
    #[serde(default, skip_deserializing)]
    #[schemars(skip)]
    pub thick_refs: Vec<Value>,
}

/// Which side of the surface a shell's wall grows on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ShellDirection {
    /// Into the part.
    #[default]
    Inward,
    /// Out of the part.
    Outward,
    /// Half the thickness each way from the surface.
    Both,
}

impl FeatureFields for ShellFields {
    const TYPE: &'static str = "shell";
    const NAME: &'static str = "Shell";

    fn picks(&self) -> Option<Picks<'_>> {
        Some(Picks::Faces(&self.faces))
    }

    fn extra_face_lists(&self) -> Vec<(&'static str, &[Pick<FaceFilter>])> {
        vec![("thick_refs", &self.thick_faces)]
    }

    fn check(&self) -> Result<(), sf_core::command::CommandError> {
        if self.direction == ShellDirection::Both && !self.thick_faces.is_empty() {
            return Err(sf_core::command::CommandError::new(
                "invalid_input",
                "`thick_faces` cannot be used with the direction `both`.",
            )
            .with_hint("Use `inward` or `outward` to give some faces a wall of their own."));
        }
        Ok(())
    }
}
