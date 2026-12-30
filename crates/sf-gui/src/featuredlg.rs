//! The dialogs of the features: which fields each kind of feature has, what the person has typed,
//! and the command that makes. It is plain data. A dialog gives the same command an agent would
//! give, so the part it makes is the part the command makes.

use serde_json::{Map, Value, json};

/// What a field is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// One of the sketches of the part (by number).
    Sketch,
    /// One of the sketches of the part, flat or 3D (by number).
    SketchOrSpace,
    /// Several sketches, in order.
    Sketches,
    /// A number or an expression over the parameters; the text is the starting one.
    Expr(&'static str),
    /// One of a few words: (value, what the person reads).
    Choice(&'static [(&'static str, &'static str)]),
    /// A tick box; the starting value.
    Check(bool),
    /// Edges, taken from what is selected in the 3D view.
    Edges,
    /// Faces, taken the same way.
    Faces,
    /// One face, taken the same way.
    Face,
    /// One edge, taken the same way (a revolve's axis).
    Edge,
    /// Features (by number), whose result is copied or mirrored.
    Features,
    /// Free text.
    Text,
    /// A thread of the tables (`M6`, `1/4-20 UNC`), or none.
    Thread,
    /// A face or an edge of a component of an assembly, taken from what is selected in the view.
    Side,
    /// One of the components of the assembly.
    Component,
    /// Three numbers: x, y and z.
    Vec3,
    /// A view of the sheet in front, by number.
    View,
    /// A script: text of many lines, in a code editor.
    Code,
    /// A number that may be left out.
    OptNumber,
    /// Some numbers (a point, a line) that may all be left out.
    Numbers(usize),
    /// A file: a path, typed or chosen.
    File,
    /// One body of the part, by name.
    Body,
    /// Some bodies of the part, by name.
    Bodies,
    /// A plane, axis, work point or coordinate system of the part, by name; the word says which
    /// list the names are from: `plane` (the standard planes, work planes, planes of a coordinate
    /// system), `axis` (X, Y, Z and the work axes), `work_axis`, `work_point` or `ucs`.
    Named(&'static str),
    /// A point: typed coordinates, or the name of a work point.
    Point,
    /// A template of the library with its parameters and the places for its inputs (Insert
    /// Template). The field holds the template's name; the values typed for its parameters and
    /// the places picked for its inputs are kept beside it under `values` and `inputs`.
    Template,
}

#[derive(Debug, Clone, Copy)]
pub struct FieldSpec {
    /// The name of the field in the command.
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    /// The field is asked for only when another field has this value (`"true"` for a tick box).
    pub when: Option<(&'static str, &'static str)>,
    /// And another field has this value too. A value of `*` means "is not empty", `!` means "is empty".
    pub and: Option<(&'static str, &'static str)>,
    /// The command needs it.
    pub required: bool,
}

const fn f(key: &'static str, label: &'static str, kind: FieldKind) -> FieldSpec {
    FieldSpec {
        key,
        label,
        kind,
        when: None,
        and: None,
        required: false,
    }
}

const fn req(key: &'static str, label: &'static str, kind: FieldKind) -> FieldSpec {
    FieldSpec {
        key,
        label,
        kind,
        when: None,
        and: None,
        required: true,
    }
}

const fn when(mut s: FieldSpec, key: &'static str, value: &'static str) -> FieldSpec {
    s.when = Some((key, value));
    s
}

const fn and(mut s: FieldSpec, key: &'static str, value: &'static str) -> FieldSpec {
    s.and = Some((key, value));
    s
}

pub const OPERATION: &[(&str, &str)] = &[
    ("join", "Add to the part"),
    ("cut", "Cut from the part"),
    ("intersect", "Keep only where they overlap"),
    ("new", "Make a separate body"),
];

const EXTENT: &[(&str, &str)] = &[
    ("distance", "A distance"),
    ("symmetric", "A distance, half each way"),
    ("two_distances", "Two distances"),
    ("through_all", "Through everything"),
    ("to_next", "Up to the next face"),
    ("to_face", "Up to a face"),
    ("between", "Between two faces"),
];

const SHELL_DIRECTION: &[(&str, &str)] = &[
    ("inward", "Inside (the outside stays)"),
    ("outward", "Outside (the inside stays)"),
    ("both", "Both sides, half each way"),
];

const SHELL_WALLS: &[(&str, &str)] = &[
    ("same", "The same all round"),
    ("own", "Some faces have a wall of their own"),
];

/// What a pattern copies: features chosen in the list, or the features that made faces picked in
/// the 3D view. A word of the window only.
const PATTERN_SOURCE: &[(&str, &str)] = &[
    ("features", "Features chosen in the list"),
    ("faces", "The features that made the picked faces"),
];

const FILLET_KIND: &[(&str, &str)] = &[
    ("edges", "Edges"),
    ("full_round", "Full round"),
    ("face", "Between two faces"),
];

const COMBINE_OPERATION: &[(&str, &str)] = &[
    ("join", "Join (add the tools)"),
    ("cut", "Cut (take the tools away)"),
    ("intersect", "Intersect (keep what they share)"),
];

const PURPOSE: &[(&str, &str)] = &[
    ("clearance", "A bolt goes through it"),
    ("tapped", "A thread is cut in it"),
];

const FIT: &[(&str, &str)] = &[
    ("medium", "Medium (the usual)"),
    ("close", "Close"),
    ("coarse", "Coarse"),
];

const HEAD: &[(&str, &str)] = &[
    ("none", "No recess"),
    ("socket_cap", "Socket head (counterbore)"),
    ("countersunk", "Flat head (countersink)"),
];

const AXIS: &[(&str, &str)] = &[
    ("X", "The sketch's X axis"),
    ("Y", "The sketch's Y axis"),
    ("world_x", "The world X axis"),
    ("world_y", "The world Y axis"),
    ("world_z", "The world Z axis"),
    // words of the window, not of the command: none of them is sent as `axis`
    ("construction", "The construction line of the sketch"),
    ("line", "A line of the sketch (by its number)"),
    ("edge", "A straight edge of the part"),
];

/// The values of "Turn about" that are only words of the window: the axis is then named by
/// another field, or by the sketch's one construction line.
const AXIS_WORDS: &[&str] = &["construction", "line", "edge"];

const CHAMFER_MODE: &[(&str, &str)] = &[
    ("equal", "The same distance on both faces"),
    ("two_distances", "Two distances"),
    ("distance_angle", "A distance and an angle"),
];

const PULL: &[(&str, &str)] = &[
    ("z", "Up (+Z)"),
    ("-z", "Down (-Z)"),
    ("x", "Along +X"),
    ("-x", "Along -X"),
    ("y", "Along +Y"),
    ("-y", "Along -Y"),
];

const NEUTRAL: &[(&str, &str)] = &[
    ("bottom", "The lowest point of the part"),
    ("top", "The highest point of the part"),
    ("XY", "The XY plane"),
    ("XZ", "The XZ plane"),
    ("YZ", "The YZ plane"),
];

const KEEP: &[(&str, &str)] = &[
    ("both", "Both sides, as two bodies"),
    ("above", "Only the side above the plane"),
    ("below", "Only the side below the plane"),
];

const THICKEN_DIRECTION: &[(&str, &str)] = &[
    ("outward", "Outward, the way the face looks"),
    ("inward", "Into the part"),
    ("both", "Half each way"),
];

/// The materials of the sheet rules table (`sf_sheet::rules`), first the usual one.
pub const SHEET_MATERIAL: &[(&str, &str)] = &[
    ("steel", "Steel"),
    ("stainless", "Stainless steel"),
    ("aluminium", "Aluminium"),
    ("copper", "Copper"),
    ("brass", "Brass"),
];

const BEND_DIRECTION: &[(&str, &str)] = &[
    ("up", "Up, towards the top face"),
    ("down", "Down, towards the bottom face"),
];

const HEM_KIND: &[(&str, &str)] = &[
    ("closed", "Closed, flat against the sheet"),
    ("open", "Open, with a gap angle"),
];

const COIL_SHAPE: &[(&str, &str)] = &[("round", "Round wire"), ("rectangular", "Rectangular wire")];

const HANDEDNESS: &[(&str, &str)] = &[("right", "Right-handed"), ("left", "Left-handed")];

const HOLE_PLACEMENT: &[(&str, &str)] = &[
    ("circles", "At the circles of a sketch"),
    ("sketch_points", "At the points of a sketch"),
    ("two_edges", "On a face, measured from two edges"),
    ("work_point", "On a face, at a work point"),
];

const DEPTH_TO: &[(&str, &str)] = &[
    ("shoulder", "The end of the full diameter"),
    ("tip", "The tip of the drill point"),
];

const HOLE: &[(&str, &str)] = &[
    ("simple", "Simple"),
    ("counterbore", "Counterbore"),
    ("countersink", "Countersink"),
];

const PLANES: &[(&str, &str)] = &[("XY", "XY plane"), ("XZ", "XZ plane"), ("YZ", "YZ plane")];

const SCOPE: &[(&str, &str)] = &[("body", "The whole part"), ("features", "Chosen features")];

const PRIMITIVE_KIND: &[(&str, &str)] = &[
    ("box", "Box"),
    ("cylinder", "Cylinder"),
    ("sphere", "Sphere"),
    ("cone", "Cone"),
    ("torus", "Torus"),
];

const LOFT_RAILS: &[(&str, &str)] = &[
    ("none", "The sketches only"),
    ("one", "One rail"),
    ("two", "Two rails"),
];

const SWEEP_TURN: &[(&str, &str)] = &[
    ("none", "Not turned"),
    ("twist", "Twisted"),
    ("guide", "Turned by a guide curve"),
];

const SWEEP_GUIDE: &[(&str, &str)] = &[
    ("orient", "Turn the profile towards it"),
    ("scale", "Turn and size the profile to touch it"),
];

const LOFT_END: &[(&str, &str)] = &[
    ("free", "Free"),
    ("normal", "Square to the sketch"),
    ("tangent", "Along a direction"),
];

const LOFT_DIRECTION: &[(&str, &str)] = &[
    ("z", "Up (+Z)"),
    ("-z", "Down (-Z)"),
    ("x", "Along +X"),
    ("-x", "Along -X"),
    ("y", "Along +Y"),
    ("-y", "Along -Y"),
];

const LOFT_CONTINUITY: &[(&str, &str)] = &[
    ("c2", "Curvature continuous (C2)"),
    ("c1", "Tangent continuous (C1)"),
    ("c0", "Joined only (C0)"),
];

pub const OPERATION_NEW: &[(&str, &str)] = &[
    ("new", "Make a separate body"),
    ("join", "Add to the part"),
    ("cut", "Cut from the part"),
    ("intersect", "Keep only where they overlap"),
];
const ORIENTATION: &[(&str, &str)] = &[
    ("front", "The front"),
    ("top", "Above"),
    ("right", "The right"),
    ("left", "The left"),
    ("back", "Behind"),
    ("bottom", "Below"),
    ("iso", "A corner (isometric)"),
];
const DISPLAY: &[(&str, &str)] = &[
    ("visible", "Only what is seen"),
    ("hidden", "Hidden lines dashed"),
];
const SIDE: &[(&str, &str)] = &[
    ("below", "Below it"),
    ("above", "Above it"),
    ("right", "To its right"),
    ("left", "To its left"),
    ("diagonal", "Up and to the right"),
];
const BALLOON_SHAPE: &[(&str, &str)] = &[
    ("round", "Round"),
    ("hex", "Six-sided"),
    ("square", "Square"),
];
const CORNER: &[(&str, &str)] = &[
    ("bottom-right", "Bottom right corner"),
    ("bottom-left", "Bottom left corner"),
    ("top-right", "Top right corner"),
    ("top-left", "Top left corner"),
];

const PLANE_KIND: &[(&str, &str)] = &[
    ("offset", "Offset from a plane"),
    ("three_points", "Through three points"),
    ("angle", "At an angle to a plane"),
    ("tangent", "Tangent to a round face"),
    ("midplane", "Halfway between two planes"),
];
const AXIS_MODE: &[(&str, &str)] = &[
    ("two_points", "Through two points"),
    ("edge", "Along an edge"),
    ("cylinder", "Axis of a round face"),
    ("planes", "Where two planes meet"),
    ("face_normal", "Square to a face at a point"),
];
const POINT_MODE: &[(&str, &str)] = &[
    ("vertex", "At the end of an edge"),
    ("midpoint", "Halfway along an edge"),
    ("on_edge", "On an edge, at a distance"),
    ("axis_plane", "Where an axis meets a plane"),
    ("xyz", "At typed coordinates"),
];
const EDGE_END: &[(&str, &str)] = &[("start", "The start"), ("end", "The end")];
const PATTERN_RECT: &[(&str, &str)] = &[
    ("rectangular", "Rectangular (a grid)"),
    ("circular", "Circular (round an axis)"),
    ("path", "Along a path"),
    ("points", "At the points of a sketch"),
];
const PATTERN_CIRC: &[(&str, &str)] = &[
    ("circular", "Circular (round an axis)"),
    ("rectangular", "Rectangular (a grid)"),
    ("path", "Along a path"),
    ("points", "At the points of a sketch"),
];
const ORIENT: &[(&str, &str)] = &[
    ("keep", "Keep the direction of the original"),
    ("follow", "Turn with the path"),
];
const POINTS_REF: &[(&str, &str)] = &[
    ("first_point", "The first point is where the original is"),
    ("origin", "The sketch origin is where the original is"),
];

// the first of each is what the command starts with
const DIR1: &[(&str, &str)] = &[("X", "X"), ("Y", "Y"), ("Z", "Z")];
const DIR2: &[(&str, &str)] = &[("Y", "Y"), ("X", "X"), ("Z", "Z")];
const AXIS_Z: &[(&str, &str)] = &[("Z", "Z"), ("X", "X"), ("Y", "Y")];

/// A dialog.
#[derive(Debug, Clone, Copy)]
pub struct Spec {
    /// The label of the button that opens it.
    pub button: &'static str,
    /// The kind of feature, as the part file calls it.
    pub feature_type: &'static str,
    /// The command that adds one.
    pub command: &'static str,
    /// Fixed fields of the command.
    pub fixed: &'static [(&'static str, &'static str)],
    pub fields: &'static [FieldSpec],
    /// What kind of document it works on.
    pub target: Target,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Part,
    Assembly,
    Drawing,
    Cam,
}

/// The fields of the two pattern windows: the same, with the kind of pattern each starts as. The
/// number of copies starts as `$n` in the window it is for, whatever the kind is changed to.
macro_rules! pattern_fields {
    ($modes:expr, $n_rect:expr, $n_other:expr) => {
        &[
            f("mode", "Pattern type", FieldKind::Choice($modes)),
            // what is copied: the list of features, or faces picked in the view. The choice is not
            // a row of its own (the window would grow past the view): a small button beside the
            // label of the list switches it (`featureui`)
            when(
                f("source", "Copy", FieldKind::Choice(PATTERN_SOURCE)),
                "source",
                "-",
            ),
            when(
                req("parents", "Features to copy", FieldKind::Features),
                "source",
                "features",
            ),
            when(
                req("faces", "Faces of the features to copy", FieldKind::Faces),
                "source",
                "faces",
            ),
            when(
                f(
                    "count1",
                    "Copies in the first direction",
                    FieldKind::Expr($n_rect),
                ),
                "mode",
                "rectangular",
            ),
            when(
                f("count1", "Number of copies", FieldKind::Expr($n_other)),
                "mode",
                "circular|path",
            ),
            when(
                f(
                    "spacing1",
                    "Distance, first direction (mm)",
                    FieldKind::Expr("20"),
                ),
                "mode",
                "rectangular",
            ),
            when(
                f("dir1", "First direction", FieldKind::Choice(DIR1)),
                "mode",
                "rectangular",
            ),
            when(
                f(
                    "count2",
                    "Copies in the second direction",
                    FieldKind::Expr("1"),
                ),
                "mode",
                "rectangular",
            ),
            when(
                f(
                    "spacing2",
                    "Distance, second direction (mm)",
                    FieldKind::Expr("20"),
                ),
                "mode",
                "rectangular",
            ),
            when(
                f("dir2", "Second direction", FieldKind::Choice(DIR2)),
                "mode",
                "rectangular",
            ),
            when(
                f("axis", "Round the axis", FieldKind::Choice(AXIS_Z)),
                "mode",
                "circular",
            ),
            when(
                f(
                    "about",
                    "Or round the work axis",
                    FieldKind::Named("work_axis"),
                ),
                "mode",
                "circular",
            ),
            when(
                f(
                    "full_circle",
                    "Spread over a whole turn",
                    FieldKind::Check(true),
                ),
                "mode",
                "circular",
            ),
            and(
                when(
                    f(
                        "angle",
                        "Angle from first to last (degrees)",
                        FieldKind::Expr("90"),
                    ),
                    "full_circle",
                    "false",
                ),
                "mode",
                "circular",
            ),
            when(
                f(
                    "placement",
                    "Placed in the coordinate system",
                    FieldKind::Named("ucs"),
                ),
                "mode",
                "rectangular|circular",
            ),
            when(
                f("path_id", "Path: a sketch", FieldKind::Sketch),
                "mode",
                "path",
            ),
            when(
                f("path", "Or an edge of the part", FieldKind::Edge),
                "mode",
                "path",
            ),
            when(
                f(
                    "spacing1",
                    "Distance along the path (mm)",
                    FieldKind::Expr("20"),
                ),
                "mode",
                "path",
            ),
            and(
                when(
                    f(
                        "spread",
                        "Spread over the whole path",
                        FieldKind::Check(false),
                    ),
                    "mode",
                    "path",
                ),
                "mode",
                "path",
            ),
            when(
                f(
                    "orientation",
                    "Direction of the copies",
                    FieldKind::Choice(ORIENT),
                ),
                "mode",
                "path",
            ),
            when(
                req("points_id", "Sketch with the points", FieldKind::Sketch),
                "mode",
                "points",
            ),
            when(
                f(
                    "reference",
                    "Where the original is",
                    FieldKind::Choice(POINTS_REF),
                ),
                "mode",
                "points",
            ),
        ]
    };
}

pub const SPECS: &[Spec] = &[
    Spec {
        button: "Extrude",
        feature_type: "extrude",
        command: "feature.add_extrude",
        fixed: &[],
        fields: &[
            req("sketch_id", "Sketch", FieldKind::Sketch),
            f("distance", "Distance (mm)", FieldKind::Expr("10")),
            f("reversed", "Reverse the direction", FieldKind::Check(false)),
            f("extent", "Extent", FieldKind::Choice(EXTENT)),
            when(
                f("distance2", "Second distance (mm)", FieldKind::Expr("5")),
                "extent",
                "two_distances",
            ),
            when(
                f("end_face", "End face", FieldKind::Face),
                "extent",
                "to_face",
            ),
            when(
                f("end_face", "End face", FieldKind::Face),
                "extent",
                "between",
            ),
            when(
                f("start_face", "Start face", FieldKind::Face),
                "extent",
                "between",
            ),
            f("operation", "Operation", FieldKind::Choice(OPERATION)),
            f("taper", "Taper angle (degrees)", FieldKind::Expr("0")),
            when(
                f("taper2", "Taper of the second side", FieldKind::OptNumber),
                "extent",
                "two_distances",
            ),
            f("body_name", "Name of the body", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Revolve",
        feature_type: "revolve",
        command: "feature.add_revolve",
        fixed: &[],
        fields: &[
            req("sketch_id", "Sketch", FieldKind::Sketch),
            f("angle", "Angle (degrees)", FieldKind::Expr("360")),
            f("axis", "Turn about", FieldKind::Choice(AXIS)),
            when(
                req(
                    "axis_line",
                    "Line of the sketch to turn about (number)",
                    FieldKind::OptNumber,
                ),
                "axis",
                "line",
            ),
            when(
                req("axis_edge", "Edge to turn about", FieldKind::Edge),
                "axis",
                "edge",
            ),
            f("operation", "Operation", FieldKind::Choice(OPERATION)),
            f("reversed", "Reverse the direction", FieldKind::Check(false)),
            f("both", "Half the angle each way", FieldKind::Check(false)),
            f("body_name", "Name of the body", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Sweep",
        feature_type: "sweep",
        command: "feature.add_sweep",
        fixed: &[],
        fields: &[
            req("sketch_id", "Profile sketch", FieldKind::Sketch),
            req("path_id", "Path sketch", FieldKind::SketchOrSpace),
            f(
                "turn",
                "Turning along the path",
                FieldKind::Choice(SWEEP_TURN),
            ),
            when(
                f("twist", "Twist (degrees)", FieldKind::Expr("90")),
                "turn",
                "twist",
            ),
            when(
                req("guide_id", "Guide curve", FieldKind::SketchOrSpace),
                "turn",
                "guide",
            ),
            when(
                f("guide_mode", "The guide", FieldKind::Choice(SWEEP_GUIDE)),
                "turn",
                "guide",
            ),
            f("operation", "Operation", FieldKind::Choice(OPERATION)),
            f("body_name", "Name of the body", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Loft",
        feature_type: "loft",
        command: "feature.add_loft",
        fixed: &[],
        fields: &[
            req("sections", "Sketches to blend between", FieldKind::Sketches),
            f("operation", "Operation", FieldKind::Choice(OPERATION)),
            f(
                "ruled",
                "Straight between the sketches",
                FieldKind::Check(false),
            ),
            f("closed", "Make a solid", FieldKind::Check(true)),
            f("rails", "Guided by", FieldKind::Choice(LOFT_RAILS)),
            when(
                f("rail1", "Rail", FieldKind::SketchOrSpace),
                "rails",
                "one|two",
            ),
            when(
                f("rail2", "Second rail", FieldKind::SketchOrSpace),
                "rails",
                "two",
            ),
            and(
                when(
                    f("smoothing", "Smooth out the skin", FieldKind::Check(false)),
                    "rails",
                    "none",
                ),
                "ruled",
                "false",
            ),
            // the kernel only uses the continuity when it smooths the skin
            and(
                when(
                    f(
                        "continuity",
                        "Smoothness",
                        FieldKind::Choice(LOFT_CONTINUITY),
                    ),
                    "smoothing",
                    "true",
                ),
                "ruled",
                "false",
            ),
            // how the skin leaves the first sketch and reaches the last (a smooth loft only)
            and(
                when(
                    f("start", "Start", FieldKind::Choice(LOFT_END)),
                    "rails",
                    "none",
                ),
                "ruled",
                "false",
            ),
            when(
                f(
                    "start_direction",
                    "Start direction",
                    FieldKind::Choice(LOFT_DIRECTION),
                ),
                "start",
                "tangent",
            ),
            when(
                f("start_weight", "Start weight", FieldKind::Expr("1")),
                "start",
                "normal|tangent",
            ),
            and(
                when(
                    f("end", "End", FieldKind::Choice(LOFT_END)),
                    "rails",
                    "none",
                ),
                "ruled",
                "false",
            ),
            when(
                f(
                    "end_direction",
                    "End direction",
                    FieldKind::Choice(LOFT_DIRECTION),
                ),
                "end",
                "tangent",
            ),
            when(
                f("end_weight", "End weight", FieldKind::Expr("1")),
                "end",
                "normal|tangent",
            ),
            f("body_name", "Name of the body", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Hole",
        feature_type: "hole",
        command: "feature.add_hole",
        fixed: &[],
        fields: &[
            f(
                "placement",
                "Place the hole",
                FieldKind::Choice(HOLE_PLACEMENT),
            ),
            when(
                req(
                    "sketch_id",
                    "Sketch with the hole centres",
                    FieldKind::Sketch,
                ),
                "placement",
                "circles|sketch_points",
            ),
            when(
                f("face", "Face the hole starts on", FieldKind::Face),
                "placement",
                "two_edges|work_point",
            ),
            when(
                f("edge1", "First edge", FieldKind::Edge),
                "placement",
                "two_edges",
            ),
            when(
                f(
                    "distance1",
                    "Distance from the first edge (mm)",
                    FieldKind::Expr("10"),
                ),
                "placement",
                "two_edges",
            ),
            when(
                f("edge2", "Second edge", FieldKind::Edge),
                "placement",
                "two_edges",
            ),
            when(
                f(
                    "distance2",
                    "Distance from the second edge (mm)",
                    FieldKind::Expr("10"),
                ),
                "placement",
                "two_edges",
            ),
            when(
                f("point", "Work point", FieldKind::Named("work_point")),
                "placement",
                "work_point",
            ),
            // (the depth comes before the size, so that a short window shows a tick box early)
            f("through", "Through the whole part", FieldKind::Check(true)),
            when(
                f("depth", "Depth (mm)", FieldKind::Expr("10")),
                "through",
                "false",
            ),
            when(
                f(
                    "drill_point",
                    "Drill point at the bottom",
                    FieldKind::Check(false),
                ),
                "through",
                "false",
            ),
            and(
                when(
                    f(
                        "point_angle",
                        "Drill point angle (degrees)",
                        FieldKind::Expr("118"),
                    ),
                    "drill_point",
                    "true",
                ),
                "through",
                "false",
            ),
            and(
                when(
                    f("depth_to", "Depth measured to", FieldKind::Choice(DEPTH_TO)),
                    "drill_point",
                    "true",
                ),
                "through",
                "false",
            ),
            when(
                f("taper", "Taper (degrees each side)", FieldKind::Expr("0")),
                "purpose",
                "!tapped",
            ),
            f("standard", "Thread or screw size", FieldKind::Thread),
            and(
                when(
                    f("diameter", "Diameter (mm)", FieldKind::Expr("5")),
                    "standard",
                    "!",
                ),
                "standard",
                "!",
            ),
            when(
                f("purpose", "The hole is for", FieldKind::Choice(PURPOSE)),
                "standard",
                "*",
            ),
            and(
                when(
                    f("fit", "How loose", FieldKind::Choice(FIT)),
                    "standard",
                    "*",
                ),
                "purpose",
                "clearance",
            ),
            and(
                when(
                    f("head", "Screw head", FieldKind::Choice(HEAD)),
                    "standard",
                    "*",
                ),
                "purpose",
                "clearance",
            ),
            and(
                when(
                    f(
                        "thread_length",
                        "Thread length (blank: all the way)",
                        FieldKind::OptNumber,
                    ),
                    "standard",
                    "*",
                ),
                "purpose",
                "tapped",
            ),
            and(
                when(
                    f(
                        "modelled",
                        "Cut the thread as shape",
                        FieldKind::Check(false),
                    ),
                    "standard",
                    "*",
                ),
                "purpose",
                "tapped",
            ),
            and(
                when(
                    f("left_hand", "Left-hand thread", FieldKind::Check(false)),
                    "standard",
                    "*",
                ),
                "purpose",
                "tapped",
            ),
            and(
                when(
                    f("starts", "Number of starts", FieldKind::Expr("1")),
                    "standard",
                    "*",
                ),
                "purpose",
                "tapped",
            ),
            when(
                f("hole_type", "Kind of hole", FieldKind::Choice(HOLE)),
                "standard",
                "!",
            ),
            and(
                when(
                    f(
                        "cb_diameter",
                        "Counterbore diameter (mm)",
                        FieldKind::Expr("10"),
                    ),
                    "hole_type",
                    "counterbore",
                ),
                "standard",
                "!",
            ),
            and(
                when(
                    f("cb_depth", "Counterbore depth (mm)", FieldKind::Expr("4")),
                    "hole_type",
                    "counterbore",
                ),
                "standard",
                "!",
            ),
            and(
                when(
                    f(
                        "cb_diameter",
                        "Countersink diameter (mm)",
                        FieldKind::Expr("10"),
                    ),
                    "hole_type",
                    "countersink",
                ),
                "standard",
                "!",
            ),
            and(
                when(
                    f(
                        "cs_angle",
                        "Countersink angle (degrees)",
                        FieldKind::Expr("90"),
                    ),
                    "hole_type",
                    "countersink",
                ),
                "standard",
                "!",
            ),
            f("flip", "Drill the other way", FieldKind::Check(false)),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Thread",
        feature_type: "thread",
        command: "feature.add_thread",
        fixed: &[],
        fields: &[
            req("face", "Round face", FieldKind::Face),
            req("standard", "Thread", FieldKind::Thread),
            f(
                "tolerance_class",
                "Tolerance class (blank: basic)",
                FieldKind::Text,
            ),
            f(
                "length",
                "Length (blank: the whole face)",
                FieldKind::OptNumber,
            ),
            f(
                "from_top",
                "Start from the upper end",
                FieldKind::Check(false),
            ),
            f(
                "modelled",
                "Cut the thread as shape",
                FieldKind::Check(false),
            ),
            f("left_hand", "Left-hand thread", FieldKind::Check(false)),
            f("starts", "Number of starts", FieldKind::Expr("1")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Coil",
        feature_type: "coil",
        command: "feature.add_coil",
        fixed: &[],
        fields: &[
            f("shape", "Wire", FieldKind::Choice(COIL_SHAPE)),
            when(
                f("wire_diameter", "Wire diameter (mm)", FieldKind::Expr("2")),
                "shape",
                "round",
            ),
            when(
                f("width", "Wire width (mm)", FieldKind::Expr("3")),
                "shape",
                "rectangular",
            ),
            when(
                f(
                    "height",
                    "Wire height along the axis (mm)",
                    FieldKind::Expr("2"),
                ),
                "shape",
                "rectangular",
            ),
            f("radius", "Radius of the coil (mm)", FieldKind::Expr("10")),
            f("pitch", "Pitch: rise per turn (mm)", FieldKind::Expr("5")),
            f("turns", "Turns", FieldKind::Expr("5")),
            f("handedness", "Winding", FieldKind::Choice(HANDEDNESS)),
            f("ground_ends", "Ground (flat) ends", FieldKind::Check(false)),
            f("operation", "Operation", FieldKind::Choice(OPERATION_NEW)),
            f("origin", "Starts at (mm)", FieldKind::Vec3),
            f("axis", "Axis direction", FieldKind::Vec3),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Fillet",
        feature_type: "fillet",
        command: "feature.add_fillet",
        fixed: &[],
        fields: &[
            f("kind", "Fillet type", FieldKind::Choice(FILLET_KIND)),
            when(
                f("radius", "Radius (mm)", FieldKind::Expr("2")),
                "kind",
                "edges|face",
            ),
            when(
                f("all_edges", "Every edge", FieldKind::Check(false)),
                "kind",
                "edges",
            ),
            and(
                when(
                    f(
                        "radius_end",
                        "Radius at the other end (blank: the same)",
                        FieldKind::OptNumber,
                    ),
                    "all_edges",
                    "false",
                ),
                "kind",
                "edges",
            ),
            and(
                when(
                    req("edges", "Edges", FieldKind::Edges),
                    "all_edges",
                    "false",
                ),
                "kind",
                "edges",
            ),
            when(
                f("side_face1", "First side face", FieldKind::Face),
                "kind",
                "full_round",
            ),
            when(
                f("middle_face", "Face to round away", FieldKind::Face),
                "kind",
                "full_round",
            ),
            when(
                f("side_face2", "Second side face", FieldKind::Face),
                "kind",
                "full_round",
            ),
            when(f("face1", "First face", FieldKind::Face), "kind", "face"),
            when(f("face2", "Second face", FieldKind::Face), "kind", "face"),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Chamfer",
        feature_type: "chamfer",
        command: "feature.add_chamfer",
        fixed: &[],
        fields: &[
            f("mode", "Measured as", FieldKind::Choice(CHAMFER_MODE)),
            f("distance", "Distance (mm)", FieldKind::Expr("1")),
            when(
                f(
                    "distance2",
                    "Distance on the other face (mm)",
                    FieldKind::Expr("1"),
                ),
                "mode",
                "two_distances",
            ),
            when(
                f(
                    "angle",
                    "Angle to the first face (degrees)",
                    FieldKind::Expr("45"),
                ),
                "mode",
                "distance_angle",
            ),
            when(
                f("flip", "Measure on the other face", FieldKind::Check(false)),
                "mode",
                "!equal",
            ),
            f("all_edges", "Every edge", FieldKind::Check(false)),
            when(
                req("edges", "Edges", FieldKind::Edges),
                "all_edges",
                "false",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Draft",
        feature_type: "draft",
        command: "feature.add_draft",
        fixed: &[],
        fields: &[
            req("faces", "Faces to tilt", FieldKind::Faces),
            f("pull_direction", "Pulled out", FieldKind::Choice(PULL)),
            f("angle_deg", "Draft angle (degrees)", FieldKind::Expr("5")),
            f(
                "neutral",
                "The faces stay put at",
                FieldKind::Choice(NEUTRAL),
            ),
            when(
                f(
                    "neutral_offset",
                    "Plane moved along its normal (mm)",
                    FieldKind::Expr("0"),
                ),
                "neutral",
                "XY|XZ|YZ",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Split",
        feature_type: "split",
        command: "feature.add_split",
        fixed: &[],
        fields: &[
            f("plane", "Cut at the plane", FieldKind::Choice(PLANES)),
            f(
                "offset",
                "Plane moved along its normal (mm)",
                FieldKind::Expr("0"),
            ),
            f("keep", "Keep", FieldKind::Choice(KEEP)),
            f(
                "body_name",
                "Body to split (blank: every body it cuts)",
                FieldKind::Text,
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Thicken",
        feature_type: "thicken",
        command: "feature.add_thicken",
        fixed: &[],
        fields: &[
            req("faces", "Flat faces to thicken", FieldKind::Faces),
            f("thickness", "Thickness (mm)", FieldKind::Expr("2")),
            f("direction", "Grow", FieldKind::Choice(THICKEN_DIRECTION)),
            f("operation", "Result", FieldKind::Choice(OPERATION_NEW)),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Shell",
        feature_type: "shell",
        command: "feature.add_shell",
        fixed: &[],
        fields: &[
            f("thickness", "Wall thickness (mm)", FieldKind::Expr("2")),
            f("direction", "Wall on", FieldKind::Choice(SHELL_DIRECTION)),
            req("faces", "Faces to leave open", FieldKind::Faces),
            when(
                f("walls", "Wall thickness", FieldKind::Choice(SHELL_WALLS)),
                "direction",
                "inward|outward",
            ),
            and(
                when(
                    f(
                        "thick_faces",
                        "Faces with a wall of their own",
                        FieldKind::Faces,
                    ),
                    "direction",
                    "inward|outward",
                ),
                "walls",
                "own",
            ),
            and(
                when(
                    f(
                        "thick_thickness",
                        "Wall of those faces (mm)",
                        FieldKind::Expr("4"),
                    ),
                    "direction",
                    "inward|outward",
                ),
                "walls",
                "own",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Combine",
        feature_type: "combine",
        command: "feature.add_combine",
        fixed: &[],
        fields: &[
            req("target", "Body to change", FieldKind::Body),
            req("tools", "Tool bodies", FieldKind::Bodies),
            f(
                "operation",
                "Operation",
                FieldKind::Choice(COMBINE_OPERATION),
            ),
            f(
                "keep_tools",
                "Keep the tool bodies",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Mirror",
        feature_type: "mirror",
        command: "feature.add_mirror",
        fixed: &[],
        fields: &[
            f("plane", "Mirror in", FieldKind::Choice(PLANES)),
            f("scope", "Mirror", FieldKind::Choice(SCOPE)),
            when(
                f("parents", "Features", FieldKind::Features),
                "scope",
                "features",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Rectangular Pattern",
        feature_type: "pattern",
        command: "feature.add_pattern",
        fixed: &[],
        fields: pattern_fields!(PATTERN_RECT, "3", "4"),
        target: Target::Part,
    },
    Spec {
        button: "Circular Pattern",
        feature_type: "pattern",
        command: "feature.add_pattern",
        fixed: &[],
        fields: pattern_fields!(PATTERN_CIRC, "4", "3"),
        target: Target::Part,
    },
    Spec {
        button: "Plane",
        feature_type: "workplane",
        command: "feature.add_workplane",
        fixed: &[],
        fields: &[
            f("kind", "Kind of plane", FieldKind::Choice(PLANE_KIND)),
            when(
                f("base", "Measured from", FieldKind::Named("plane")),
                "kind",
                "offset|angle",
            ),
            when(
                f("offset", "Distance (mm)", FieldKind::Expr("10")),
                "kind",
                "offset",
            ),
            when(
                f("angle", "Tilt (degrees)", FieldKind::Expr("0")),
                "kind",
                "offset",
            ),
            when(
                f("flip", "The other way", FieldKind::Check(false)),
                "kind",
                "offset|angle",
            ),
            when(
                f("face", "Or from this face", FieldKind::Face),
                "kind",
                "offset|angle|tangent|midplane",
            ),
            when(
                f("p1", "First point", FieldKind::Point),
                "kind",
                "three_points",
            ),
            when(
                f("p2", "Second point", FieldKind::Point),
                "kind",
                "three_points",
            ),
            when(
                f("p3", "Third point", FieldKind::Point),
                "kind",
                "three_points",
            ),
            when(
                f("angle", "Angle (degrees)", FieldKind::Expr("30")),
                "kind",
                "angle",
            ),
            when(
                f(
                    "about_axis",
                    "Turn about the axis",
                    FieldKind::Named("axis"),
                ),
                "kind",
                "angle",
            ),
            when(
                f("about_edge", "Or about this edge", FieldKind::Edge),
                "kind",
                "angle",
            ),
            when(
                f("at", "Near this place", FieldKind::Point),
                "kind",
                "tangent",
            ),
            when(
                f("plane1", "First plane", FieldKind::Named("plane")),
                "kind",
                "midplane",
            ),
            when(
                f("plane2", "Second plane", FieldKind::Named("plane")),
                "kind",
                "midplane",
            ),
            when(
                f("face2", "Or second face", FieldKind::Face),
                "kind",
                "midplane",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Plane from 3 Points",
        feature_type: "workplane",
        command: "feature.add_workplane",
        fixed: &[("kind", "three_points")],
        fields: &[
            f("p1", "First point", FieldKind::Point),
            f("p2", "Second point", FieldKind::Point),
            f("p3", "Third point", FieldKind::Point),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Angle Plane",
        feature_type: "workplane",
        command: "feature.add_workplane",
        fixed: &[("kind", "angle")],
        fields: &[
            f("base", "Plane to turn", FieldKind::Named("plane")),
            f("face", "Or this face", FieldKind::Face),
            f("angle", "Angle (degrees)", FieldKind::Expr("30")),
            f(
                "about_axis",
                "Turn about the axis",
                FieldKind::Named("axis"),
            ),
            f("about_edge", "Or about this edge", FieldKind::Edge),
            f("flip", "The other way", FieldKind::Check(false)),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Tangent Plane",
        feature_type: "workplane",
        command: "feature.add_workplane",
        fixed: &[("kind", "tangent")],
        fields: &[
            req("face", "Round face", FieldKind::Face),
            f("at", "Near this place", FieldKind::Point),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Mid-plane",
        feature_type: "workplane",
        command: "feature.add_workplane",
        fixed: &[("kind", "midplane")],
        fields: &[
            f("plane1", "First plane", FieldKind::Named("plane")),
            f("plane2", "Second plane", FieldKind::Named("plane")),
            f("face", "Or first face", FieldKind::Face),
            f("face2", "Or second face", FieldKind::Face),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Work Axis",
        feature_type: "work_axis",
        command: "feature.add_work_axis",
        fixed: &[],
        fields: &[
            f("mode", "Make the axis", FieldKind::Choice(AXIS_MODE)),
            when(
                f("from", "From the point", FieldKind::Point),
                "mode",
                "two_points",
            ),
            when(
                f("to", "To the point", FieldKind::Point),
                "mode",
                "two_points",
            ),
            when(req("edge", "Edge", FieldKind::Edge), "mode", "edge"),
            when(
                req("face", "Face", FieldKind::Face),
                "mode",
                "cylinder|face_normal",
            ),
            when(
                f("at", "At the place nearest", FieldKind::Point),
                "mode",
                "face_normal",
            ),
            when(
                f("plane1", "First plane", FieldKind::Named("plane")),
                "mode",
                "planes",
            ),
            when(
                f("plane2", "Second plane", FieldKind::Named("plane")),
                "mode",
                "planes",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Work Point",
        feature_type: "work_point",
        command: "feature.add_work_point",
        fixed: &[],
        fields: &[
            f("mode", "Make the point", FieldKind::Choice(POINT_MODE)),
            when(
                req("edge", "Edge", FieldKind::Edge),
                "mode",
                "vertex|midpoint|on_edge",
            ),
            when(
                f("end", "At the end", FieldKind::Choice(EDGE_END)),
                "mode",
                "vertex",
            ),
            when(
                f(
                    "distance",
                    "Distance along the edge (mm)",
                    FieldKind::Expr("10"),
                ),
                "mode",
                "on_edge",
            ),
            when(
                f(
                    "from_end",
                    "Measure from the other end",
                    FieldKind::Check(false),
                ),
                "mode",
                "on_edge",
            ),
            when(
                f("axis", "Axis", FieldKind::Named("axis")),
                "mode",
                "axis_plane",
            ),
            when(
                f("plane", "Plane", FieldKind::Named("plane")),
                "mode",
                "axis_plane",
            ),
            when(f("xyz", "Position", FieldKind::Vec3), "mode", "xyz"),
        ],
        target: Target::Part,
    },
    Spec {
        button: "UCS",
        feature_type: "ucs",
        command: "feature.add_ucs",
        fixed: &[],
        fields: &[
            f("origin", "Origin", FieldKind::Point),
            f("x_dir", "Direction of X", FieldKind::Vec3),
            f("y_dir", "Direction of Y", FieldKind::Vec3),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Move Body",
        feature_type: "move",
        command: "feature.add_move",
        fixed: &[],
        fields: &[
            f("dx", "Shift in X (mm)", FieldKind::Expr("0")),
            f("dy", "Shift in Y (mm)", FieldKind::Expr("0")),
            f("dz", "Shift in Z (mm)", FieldKind::Expr("0")),
            f("rx", "Turn about X (degrees)", FieldKind::Expr("0")),
            f("ry", "Turn about Y (degrees)", FieldKind::Expr("0")),
            f("rz", "Turn about Z (degrees)", FieldKind::Expr("0")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Imported body",
        feature_type: "import",
        command: "feature.add_import",
        fixed: &[],
        fields: &[
            req("path", "File", FieldKind::Text),
            f("operation", "Operation", FieldKind::Choice(OPERATION)),
            f("body_name", "Name of the body", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Mate",
        feature_type: "constraint:mate",
        command: "assembly.constrain",
        fixed: &[("kind", "mate")],
        fields: &[
            req("a", "First face or edge (stays)", FieldKind::Side),
            req("b", "Second face or edge (moves)", FieldKind::Side),
            f(
                "offset",
                "Distance between the faces (mm)",
                FieldKind::Expr("0"),
            ),
            f("flip", "The other way round", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Flush",
        feature_type: "constraint:flush",
        command: "assembly.constrain",
        fixed: &[("kind", "flush")],
        fields: &[
            req("a", "First face or edge (stays)", FieldKind::Side),
            req("b", "Second face or edge (moves)", FieldKind::Side),
            f(
                "offset",
                "Distance between the planes (mm)",
                FieldKind::Expr("0"),
            ),
            f("flip", "The other way round", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Angle",
        feature_type: "constraint:angle",
        command: "assembly.constrain",
        fixed: &[("kind", "angle")],
        fields: &[
            req("a", "First face or edge (stays)", FieldKind::Side),
            req("b", "Second face or edge (moves)", FieldKind::Side),
            f("offset", "Angle (degrees)", FieldKind::Expr("90")),
            f("flip", "The other way round", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Tangent",
        feature_type: "constraint:tangent",
        command: "assembly.constrain",
        fixed: &[("kind", "tangent")],
        fields: &[
            req("a", "First face (stays)", FieldKind::Side),
            req("b", "Second face (moves)", FieldKind::Side),
            f("offset", "Clearance (mm)", FieldKind::Expr("0")),
            f("flip", "Put it inside", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Insert",
        feature_type: "constraint:insert",
        command: "assembly.constrain",
        fixed: &[("kind", "insert")],
        fields: &[
            req("a", "First round edge (stays)", FieldKind::Side),
            req("b", "Second round edge (moves)", FieldKind::Side),
            f(
                "offset",
                "Distance between the circles (mm)",
                FieldKind::Expr("0"),
            ),
            f("flip", "Turn it over", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Move Component",
        feature_type: "component:move",
        command: "assembly.move",
        fixed: &[],
        fields: &[
            req("occurrence", "Component", FieldKind::Component),
            req("position", "Place its origin at (mm)", FieldKind::Vec3),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Base View",
        feature_type: "view:base",
        command: "drawing.add_view",
        fixed: &[("kind", "base")],
        fields: &[
            req("file", "Part or assembly", FieldKind::File),
            f(
                "variant",
                "Variant (blank: as the file has it)",
                FieldKind::Text,
            ),
            f("orientation", "Seen from", FieldKind::Choice(ORIENTATION)),
            f(
                "scale",
                "Scale (blank: fits the sheet)",
                FieldKind::OptNumber,
            ),
            f("display", "Lines", FieldKind::Choice(DISPLAY)),
            f("name", "Name", FieldKind::Text),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Standard Views",
        feature_type: "view:standard",
        command: "drawing.add_standard_views",
        fixed: &[],
        fields: &[
            req("file", "Part or assembly", FieldKind::File),
            f(
                "orientation",
                "The main view looks from",
                FieldKind::Choice(ORIENTATION),
            ),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Projected",
        feature_type: "view:projected",
        command: "drawing.add_view",
        fixed: &[("kind", "projected")],
        fields: &[
            req("parent", "From the view", FieldKind::View),
            f("side", "Put it", FieldKind::Choice(SIDE)),
            f("scale", "Scale (blank: the same)", FieldKind::OptNumber),
            f("display", "Lines", FieldKind::Choice(DISPLAY)),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Section View",
        feature_type: "view:section",
        command: "drawing.add_view",
        fixed: &[("kind", "section")],
        fields: &[
            req("parent", "Cut the view", FieldKind::View),
            f(
                "cut",
                "Cut line x1, y1, x2, y2 (blank: across the middle)",
                FieldKind::Numbers(4),
            ),
            f("hatch", "Fill what is cut", FieldKind::Check(true)),
            f("scale", "Scale (blank: the same)", FieldKind::OptNumber),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Detail View",
        feature_type: "view:detail",
        command: "drawing.add_view",
        fixed: &[("kind", "detail")],
        fields: &[
            req("parent", "Enlarge a part of the view", FieldKind::View),
            f(
                "centre",
                "Middle of the circle x, y (blank: found)",
                FieldKind::Numbers(2),
            ),
            f(
                "radius",
                "Radius of the circle (blank: found)",
                FieldKind::OptNumber,
            ),
            f(
                "scale",
                "Scale (blank: twice the parent's)",
                FieldKind::OptNumber,
            ),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Auxiliary View",
        feature_type: "view:auxiliary",
        command: "drawing.add_view",
        fixed: &[("kind", "auxiliary")],
        fields: &[
            req("parent", "Look at the view", FieldKind::View),
            f(
                "angle",
                "Angle of the edge (degrees)",
                FieldKind::Expr("45"),
            ),
            f("scale", "Scale (blank: the same)", FieldKind::OptNumber),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Balloon",
        feature_type: "balloon",
        command: "drawing.add_balloon",
        fixed: &[],
        fields: &[
            req("view", "On the view of the assembly", FieldKind::View),
            req(
                "component",
                "The part's file, as in the parts list",
                FieldKind::File,
            ),
            f(
                "text",
                "Say this instead of the item number",
                FieldKind::Text,
            ),
            f("shape", "Shape", FieldKind::Choice(BALLOON_SHAPE)),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Code",
        feature_type: "code",
        command: "feature.add_code",
        fixed: &[],
        fields: &[
            req("source", "The script (Rhai)", FieldKind::Code),
            f("operation", "Operation", FieldKind::Choice(OPERATION_NEW)),
            f("body_name", "Name of the body", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Sheet",
        feature_type: "cam:sheet",
        command: "cam.set_sheet",
        fixed: &[],
        fields: &[
            f("width", "Width of the stock (mm)", FieldKind::Expr("1000")),
            f("height", "Length of the stock (mm)", FieldKind::Expr("500")),
            f("thickness", "Thickness (mm)", FieldKind::Expr("5")),
            f("margin", "Margin for the clamps (mm)", FieldKind::Expr("5")),
        ],
        target: Target::Cam,
    },
    Spec {
        button: "Tool",
        feature_type: "cam:tool",
        command: "cam.set_tool",
        fixed: &[],
        fields: &[
            f(
                "diameter",
                "Diameter of the cutter (mm)",
                FieldKind::Expr("4"),
            ),
            f("name", "Name", FieldKind::Text),
            f(
                "plunge",
                "It can plunge into the material",
                FieldKind::Check(true),
            ),
            f(
                "lead_length",
                "Run in and out of each cut (mm)",
                FieldKind::Expr("3"),
            ),
        ],
        target: Target::Cam,
    },
    Spec {
        button: "Sheet Base",
        feature_type: "sheet_base",
        command: "feature.add_sheet_base",
        fixed: &[],
        fields: &[
            req("sketch_id", "Sketch of the plate", FieldKind::Sketch),
            f("thickness", "Sheet thickness (mm)", FieldKind::Expr("2")),
            f(
                "material",
                "Sheet material",
                FieldKind::Choice(SHEET_MATERIAL),
            ),
            f(
                "radius",
                "Bend radius (mm, empty: the thickness)",
                FieldKind::OptNumber,
            ),
            f(
                "k_factor",
                "K-factor (0 to 0.5, empty: from the rules table)",
                FieldKind::OptNumber,
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Flange",
        feature_type: "sheet_flange",
        command: "feature.add_flange",
        fixed: &[],
        fields: &[
            f("parent", "Flange it sits on", FieldKind::Named("flange")),
            when(
                req("edge", "Edge of the plate to fold", FieldKind::Edge),
                "parent",
                "!",
            ),
            f("length", "Flange height (mm)", FieldKind::Expr("20")),
            f("angle", "Bend angle (degrees)", FieldKind::Expr("90")),
            f(
                "radius",
                "Bend radius (mm, empty: the sheet's)",
                FieldKind::OptNumber,
            ),
            f(
                "direction",
                "Bend direction",
                FieldKind::Choice(BEND_DIRECTION),
            ),
            f("offset", "Start along the edge (mm)", FieldKind::Expr("0")),
            f(
                "width",
                "Width along the edge (mm, empty: the rest)",
                FieldKind::OptNumber,
            ),
            f(
                "relief",
                "Bend relief",
                FieldKind::Choice(crate::sheetspecs::RELIEF_WITH_STYLE),
            ),
            when(
                f(
                    "relief_width",
                    "Relief width (mm, empty: the thickness)",
                    FieldKind::OptNumber,
                ),
                "relief",
                "rectangular|round",
            ),
            when(
                f(
                    "relief_depth",
                    "Relief depth (mm, empty: the thickness)",
                    FieldKind::OptNumber,
                ),
                "relief",
                "rectangular|round",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Hem",
        feature_type: "sheet_hem",
        command: "feature.add_hem",
        fixed: &[],
        fields: &[
            req("edge", "Edge of the plate to fold back", FieldKind::Edge),
            f("kind", "Hem kind", FieldKind::Choice(HEM_KIND)),
            f("length", "Return leg length (mm)", FieldKind::Expr("10")),
            when(
                f("gap_angle", "Gap angle (degrees)", FieldKind::Expr("30")),
                "kind",
                "open",
            ),
            f(
                "radius",
                "Bend radius (mm, empty: 0 closed, the sheet's open)",
                FieldKind::OptNumber,
            ),
            f(
                "direction",
                "Bend direction",
                FieldKind::Choice(BEND_DIRECTION),
            ),
            f("offset", "Start along the edge (mm)", FieldKind::Expr("0")),
            f(
                "width",
                "Width along the edge (mm, empty: the rest)",
                FieldKind::OptNumber,
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Bend",
        feature_type: "sheet_bend",
        command: "feature.add_bend",
        fixed: &[],
        fields: &[
            req("sketch_id", "Sketch with the bend line", FieldKind::Sketch),
            f("angle", "Bend angle (degrees)", FieldKind::Expr("90")),
            f(
                "radius",
                "Bend radius (mm, empty: the sheet's)",
                FieldKind::OptNumber,
            ),
            f(
                "direction",
                "Bend direction",
                FieldKind::Choice(BEND_DIRECTION),
            ),
            f(
                "other_side",
                "Fold the far side of the plate",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Parts List",
        feature_type: "list",
        command: "drawing.add_parts_list",
        fixed: &[],
        fields: &[
            f("view", "Of the assembly in the view", FieldKind::View),
            f("corner", "Fixed at its", FieldKind::Choice(CORNER)),
            f(
                "recurse",
                "Count the parts inside sub-assemblies",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Drawing,
    },
    // the sizes of a box, cylinder, sphere, cone or torus: made by their own buttons with fixed
    // sizes, changed here (double-click it in the tree, or Edit in its menu)
    Spec {
        button: "Primitive",
        feature_type: "primitive",
        command: "feature.add_primitive",
        fixed: &[],
        fields: &[
            f("kind", "Shape", FieldKind::Choice(PRIMITIVE_KIND)),
            when(
                f("a", "Length X (mm)", FieldKind::Expr("40")),
                "kind",
                "box",
            ),
            when(f("b", "Width Y (mm)", FieldKind::Expr("30")), "kind", "box"),
            when(
                f("c", "Height Z (mm)", FieldKind::Expr("20")),
                "kind",
                "box",
            ),
            when(
                f("a", "Radius (mm)", FieldKind::Expr("10")),
                "kind",
                "cylinder",
            ),
            when(
                f("b", "Height (mm)", FieldKind::Expr("30")),
                "kind",
                "cylinder",
            ),
            when(
                f("a", "Radius (mm)", FieldKind::Expr("15")),
                "kind",
                "sphere",
            ),
            when(
                f("a", "Bottom radius (mm)", FieldKind::Expr("15")),
                "kind",
                "cone",
            ),
            when(
                f("b", "Top radius (mm)", FieldKind::Expr("5")),
                "kind",
                "cone",
            ),
            when(f("c", "Height (mm)", FieldKind::Expr("30")), "kind", "cone"),
            when(
                f("a", "Ring radius (mm)", FieldKind::Expr("20")),
                "kind",
                "torus",
            ),
            when(
                f("b", "Tube radius (mm)", FieldKind::Expr("5")),
                "kind",
                "torus",
            ),
            f("centred", "Centred on its place", FieldKind::Check(false)),
            f("origin", "Placed at (mm)", FieldKind::Vec3),
            f("operation", "Result", FieldKind::Choice(OPERATION)),
        ],
        target: Target::Part,
    },
];

/// The dialog a button opens. (The Import buttons choose a file; the dialog of an imported body is
/// for changing it afterwards.)
pub fn spec_for(button: &str) -> Option<&'static Spec> {
    SPECS
        .iter()
        .chain(crate::asmspecs::MORE_SPECS)
        .chain(crate::surfacespecs::SURFACE_SPECS)
        .chain(crate::wavespecs::WAVE_SPECS)
        .chain(crate::meshui::MESH_SPECS)
        .chain(crate::designspecs::DESIGN_SPECS)
        .chain(crate::sheetspecs::SHEET_SPECS)
        .chain(crate::sheetcutspecs::SHEET_CUT_SPECS)
        .chain(crate::templatespecs::TEMPLATE_SPECS)
        .chain(crate::drawingspecs::DRAWING_SPECS)
        .chain(crate::viewstylespecs::VIEW_STYLE_SPECS)
        .chain(crate::presentspecs::PRESENT_SPECS)
        .find(|s| s.button == button)
}

/// The dialog that edits a kind of feature (a kind with two dialogs gives the first).
pub fn spec_of_type(feature_type: &str) -> Option<&'static Spec> {
    // the face functions are five dialogs of one kind of feature
    let wanted = match feature_type {
        "face_edit" => "face_edit:delete",
        // a weld and a plastic-part feature have a dialog for each kind (see `feature_edit_open`)
        "weld" => "weld:fillet",
        "plastic" => "plastic:boss",
        other => other,
    };
    SPECS
        .iter()
        .chain(crate::asmspecs::MORE_SPECS)
        .chain(crate::surfacespecs::SURFACE_SPECS)
        .chain(crate::wavespecs::WAVE_SPECS)
        .chain(crate::meshui::MESH_SPECS)
        .chain(crate::designspecs::DESIGN_SPECS)
        .chain(crate::sheetspecs::SHEET_SPECS)
        .chain(crate::sheetcutspecs::SHEET_CUT_SPECS)
        .chain(crate::templatespecs::TEMPLATE_SPECS)
        .chain(crate::drawingspecs::DRAWING_SPECS)
        .chain(crate::viewstylespecs::VIEW_STYLE_SPECS)
        .chain(crate::presentspecs::PRESENT_SPECS)
        .find(|s| s.feature_type == wanted)
}

/// What the person has chosen so far, by field.
pub type Values = Map<String, Value>;

/// The plane of a sketch: where its origin is and the way it faces.
pub type PlaneOf = ([f64; 3], [f64; 3]);

/// What is wrong with the sketches a loft blends between, from their planes alone (`None` when
/// they look fine). Sketches that are not roughly parallel cross each other, and a loft between
/// them twists; two in the same plane leave no height to blend over.
pub fn loft_warning(planes: &[PlaneOf]) -> Option<String> {
    let unit = |v: [f64; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if n < 1e-12 { v } else { v.map(|c| c / n) }
    };
    for pair in planes.windows(2) {
        let (oa, na) = (pair[0].0, unit(pair[0].1));
        let (ob, nb) = (pair[1].0, unit(pair[1].1));
        let cos = (na[0] * nb[0] + na[1] * nb[1] + na[2] * nb[2])
            .abs()
            .min(1.0);
        let angle = cos.acos().to_degrees();
        if angle > 20.0 {
            return Some(format!(
                "The sketches cross: they are {angle:.0} degrees from parallel, so the loft may twist."
            ));
        }
        // how far apart along the first one's normal
        let gap =
            ((ob[0] - oa[0]) * na[0] + (ob[1] - oa[1]) * na[1] + (ob[2] - oa[2]) * na[2]).abs();
        if gap < 1e-6 {
            return Some(
                "Two of the sketches lie in the same plane: there is no height to blend over."
                    .into(),
            );
        }
    }
    None
}

/// The profile and the path a sweep starts with: the profile is the first sketch that has a
/// closed region, the path the first that has none (an open line or curve). Each is `None` when
/// there is no such sketch. `sketches` are `(id, closed regions)` in order.
pub fn sweep_defaults(sketches: &[(i64, Option<usize>)]) -> (Option<i64>, Option<i64>) {
    let profile = sketches
        .iter()
        .find(|(_, n)| n.is_some_and(|n| n > 0))
        .map(|(id, _)| *id);
    let path = sketches
        .iter()
        .find(|(_, n)| n == &Some(0))
        .map(|(id, _)| *id);
    (profile, path)
}

/// The first values of a dialog.
pub fn initial(spec: &Spec) -> Values {
    let mut v = Values::new();
    for fs in spec.fields {
        if v.contains_key(fs.key) {
            continue;
        }
        let x = match fs.kind {
            FieldKind::Sketch
            | FieldKind::SketchOrSpace
            | FieldKind::Face
            | FieldKind::Edge
            | FieldKind::Body => Value::Null,
            FieldKind::Sketches | FieldKind::Features | FieldKind::Bodies => json!([]),
            FieldKind::Expr(d) => json!(d),
            FieldKind::Choice(o) => json!(o[0].0),
            FieldKind::Check(d) => json!(d),
            FieldKind::Edges | FieldKind::Faces => json!([]),
            FieldKind::Text | FieldKind::Thread => json!(""),
            FieldKind::Side | FieldKind::Component => Value::Null,
            // a direction needs a length: an axis starts up
            FieldKind::Vec3 if fs.key == "axis" => json!(["0", "0", "1"]),
            FieldKind::Vec3 if fs.key == "x_dir" => json!(["1", "0", "0"]),
            FieldKind::Vec3 if fs.key == "y_dir" => json!(["0", "1", "0"]),
            FieldKind::Vec3 => json!(["0", "0", "0"]),
            FieldKind::View => Value::Null,
            FieldKind::OptNumber | FieldKind::File | FieldKind::Code => json!(""),
            FieldKind::Numbers(n) => json!(vec![""; n]),
            // the first of the list: the standard plane or axis
            FieldKind::Named(list) => json!(match list {
                "plane" if fs.key == "plane2" => "YZ",
                "plane" => "XY",
                "axis" => "Z",
                _ => "",
            }),
            FieldKind::Point => json!(["0", "0", "0"]),
            FieldKind::Template => {
                v.insert("values".to_owned(), json!({}));
                v.insert("inputs".to_owned(), json!({}));
                Value::Null
            }
        };
        v.insert(fs.key.to_owned(), x);
    }
    v
}

/// The text a field is compared with in `when`.
fn word(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

/// Whether a field is asked for, given the values.
pub fn shown(fs: &FieldSpec, values: &Values) -> bool {
    let holds = |c: Option<(&str, &str)>| match c {
        None => true,
        Some((key, want)) => {
            let have = values.get(key).map(word).unwrap_or_default();
            match want {
                "*" => !have.is_empty() && have != "null",
                "!" => have.is_empty() || have == "null",
                // `!equal`: anything but that; `XY|XZ`: either of these
                _ if want.len() > 1 && want.starts_with('!') => have != want[1..],
                _ => want.split('|').any(|w| have == w),
            }
        }
    };
    holds(fs.when) && holds(fs.and)
}

/// Every set of fields a dialog can show: the keys of the fields shown for each combination of
/// the values that other fields ask about (`when` and `and`). A tick box is on or off; a choice
/// is each word that is asked for, and a word that is none of them. At most 4096 combinations are
/// looked at; the same set is listed once.
pub fn visible_states(spec: &Spec) -> Vec<Vec<&'static str>> {
    // the words asked about, by the key of the field they are asked of
    let mut words: Vec<(&'static str, Vec<String>)> = Vec::new();
    for (key, want) in spec
        .fields
        .iter()
        .flat_map(|fs| [fs.when, fs.and])
        .flatten()
    {
        let slot = match words.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                words.push((key, vec![String::new(), "true".into(), "false".into()]));
                words.len() - 1
            }
        };
        for w in want.split('|') {
            let w = w.strip_prefix('!').unwrap_or(w);
            if !words[slot].1.iter().any(|x| x == w) {
                words[slot].1.push(w.to_owned());
            }
        }
        // (anything else: a word that is none of those asked for)
        if !words[slot].1.iter().any(|x| x == "\u{1}other") {
            words[slot].1.push("\u{1}other".into());
        }
    }
    let mut out: Vec<Vec<&'static str>> = Vec::new();
    let mut at = vec![0usize; words.len()];
    for _ in 0..4096 {
        let mut values = Values::new();
        for (i, (key, list)) in words.iter().enumerate() {
            let w = &list[at[i]];
            values.insert((*key).to_owned(), json!(w));
        }
        let keys: Vec<&'static str> = visible(spec, &values).iter().map(|fs| fs.key).collect();
        if !out.contains(&keys) {
            out.push(keys);
        }
        // the next combination (an odometer)
        let mut i = 0;
        loop {
            if i == at.len() {
                return out;
            }
            at[i] += 1;
            if at[i] < words[i].1.len() {
                break;
            }
            at[i] = 0;
            i += 1;
        }
    }
    out
}

/// The fields that are asked for now.
pub fn visible<'a>(spec: &'a Spec, values: &Values) -> Vec<&'a FieldSpec> {
    spec.fields.iter().filter(|fs| shown(fs, values)).collect()
}

/// A number the person typed, as a number; anything else as the expression it is.
fn expr(text: &str) -> Value {
    let t = text.trim();
    match t.parse::<f64>() {
        // 25, not 25.0: the same file an agent's command makes
        Ok(n) if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 => json!(n as i64),
        Ok(n) if n.is_finite() => json!(n),
        _ => json!(t),
    }
}

/// The arguments of the command for these values, or what is missing.
pub fn args(spec: &Spec, values: &Values) -> Result<Value, String> {
    let mut a = Map::new();
    for (k, v) in spec.fixed {
        a.insert((*k).to_owned(), json!(v));
    }
    for fs in visible(spec, values) {
        let v = values.get(fs.key).cloned().unwrap_or(Value::Null);
        match fs.kind {
            FieldKind::Sketch | FieldKind::SketchOrSpace => match v.as_i64() {
                Some(id) => {
                    a.insert(fs.key.into(), json!(id));
                }
                None if fs.required => return Err(format!("Choose: {}.", fs.label)),
                None => {}
            },
            FieldKind::Sketches => {
                let ids: Vec<i64> = v
                    .as_array()
                    .map(|l| l.iter().filter_map(Value::as_i64).collect())
                    .unwrap_or_default();
                if ids.len() < 2 && fs.required {
                    return Err("Choose at least two sketches.".into());
                }
                a.insert(fs.key.into(), json!(ids));
            }
            FieldKind::Expr(_) => {
                let t = v.as_str().unwrap_or("").trim().to_owned();
                if t.is_empty() {
                    return Err(format!("{} needs a number.", fs.label));
                }
                a.insert(fs.key.into(), expr(&t));
            }
            // "construction", "line" and "edge" name the axis by other means: no `axis`
            // a word of the window only: the command has no such field
            FieldKind::Choice(_) if spec.feature_type == "shell" && fs.key == "walls" => {}
            // a frame has a list of sizes for each kind of profile, and the command one `size`
            FieldKind::Choice(_) if spec.feature_type == "frame" && fs.key.starts_with("size_") => {
                a.insert("size".into(), v);
            }
            FieldKind::Choice(_) if spec.feature_type == "pattern" && fs.key == "source" => {}
            FieldKind::Choice(_) if spec.feature_type == "sweep" && fs.key == "turn" => {}
            FieldKind::Choice(_)
                if spec.feature_type == "revolve"
                    && fs.key == "axis"
                    && v.as_str().is_some_and(|w| AXIS_WORDS.contains(&w)) => {}
            FieldKind::Choice(_) | FieldKind::Check(_) => {
                a.insert(fs.key.into(), v);
            }
            FieldKind::Edges | FieldKind::Faces => {
                // Null: left as the feature has it (editing); a list: these
                if let Some(l) = v.as_array() {
                    if l.is_empty() && fs.required {
                        return Err(format!("Choose: {}.", fs.label));
                    }
                    let picks: Vec<Value> = l.iter().map(|p| json!({"near": p})).collect();
                    a.insert(fs.key.into(), json!(picks));
                }
            }
            FieldKind::Face => {
                if v.is_array() {
                    a.insert(fs.key.into(), json!({"near": v}));
                }
            }
            FieldKind::Edge => {
                // a place: the edge just chosen; a word: the edge the feature has, kept
                if v.is_array() {
                    a.insert(fs.key.into(), json!({"near": v}));
                } else if v.is_null() && fs.required {
                    return Err(format!("Choose: {}.", fs.label));
                }
            }
            FieldKind::Body => match v.as_str() {
                Some(n) => {
                    a.insert(fs.key.into(), json!(n));
                }
                None if fs.required => return Err(format!("Choose: {}.", fs.label)),
                None => {}
            },
            FieldKind::Bodies => {
                let names: Vec<&str> = v
                    .as_array()
                    .map(|l| l.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if names.is_empty() && fs.required {
                    return Err(format!("Choose: {}.", fs.label));
                }
                a.insert(fs.key.into(), json!(names));
            }
            FieldKind::Features => {
                let ids: Vec<i64> = v
                    .as_array()
                    .map(|l| l.iter().filter_map(Value::as_i64).collect())
                    .unwrap_or_default();
                if ids.is_empty() && fs.required {
                    return Err(format!("Choose: {}.", fs.label));
                }
                a.insert(fs.key.into(), json!(ids));
            }
            // one entry for each comma: `Extrude1.distance=depth`
            FieldKind::Text if spec.feature_type == "template_save" && fs.key == "lift" => {
                let list: Vec<&str> = v
                    .as_str()
                    .unwrap_or("")
                    .split(',')
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .collect();
                if !list.is_empty() {
                    a.insert(fs.key.into(), json!(list));
                }
            }
            FieldKind::Text | FieldKind::Thread => {
                let t = v.as_str().unwrap_or("").trim().to_owned();
                if t.is_empty() {
                    if fs.required {
                        return Err(format!("{} is needed.", fs.label));
                    }
                } else {
                    a.insert(fs.key.into(), json!(t));
                }
            }
            FieldKind::Side | FieldKind::Component => {
                if v.is_null() {
                    if fs.required {
                        return Err(format!("Choose: {}.", fs.label));
                    }
                } else {
                    a.insert(fs.key.into(), v);
                }
            }
            FieldKind::View => match v.as_i64() {
                Some(id) => {
                    a.insert(fs.key.into(), json!(id));
                }
                None if fs.required => return Err(format!("Choose: {}.", fs.label)),
                None => {}
            },
            FieldKind::OptNumber => {
                let t = v.as_str().unwrap_or("").trim().to_owned();
                if t.is_empty() && fs.required {
                    return Err(format!("{} needs a number.", fs.label));
                }
                if !t.is_empty() {
                    // the level of a stretch may be a parameter, kept as the text typed
                    if spec.feature_type == "scale" && fs.key == "limit" {
                        a.insert(fs.key.into(), expr(&t));
                    } else {
                        match t.parse::<f64>() {
                            Ok(n) if n.is_finite() => {
                                a.insert(fs.key.into(), expr(&t).clone());
                                let _ = n;
                            }
                            _ => return Err(format!("{} needs a number.", fs.label)),
                        }
                    }
                }
            }
            FieldKind::Numbers(count) => {
                let texts: Vec<String> = v
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .map(|x| x.as_str().unwrap_or("").trim().to_owned())
                            .collect()
                    })
                    .unwrap_or_default();
                if texts.iter().all(String::is_empty) {
                    if fs.required {
                        return Err(format!("{} needs {count} numbers.", fs.label));
                    }
                } else {
                    let nums: Vec<f64> =
                        texts.iter().filter_map(|t| t.parse::<f64>().ok()).collect();
                    if nums.len() != count || texts.len() != count {
                        return Err(format!("{} needs {count} numbers, or none.", fs.label));
                    }
                    a.insert(fs.key.into(), json!(nums));
                }
            }
            FieldKind::Code => {
                let t = v.as_str().unwrap_or("").to_owned();
                if t.trim().is_empty() {
                    if fs.required {
                        return Err(format!("{} is needed.", fs.label));
                    }
                } else {
                    a.insert(fs.key.into(), json!(t));
                }
            }
            FieldKind::File => {
                let t = v.as_str().unwrap_or("").trim().to_owned();
                if t.is_empty() {
                    if fs.required {
                        return Err(format!("Choose: {}.", fs.label));
                    }
                } else {
                    a.insert(fs.key.into(), json!(t));
                }
            }
            FieldKind::Template => {
                let Some(name) = v.as_str().filter(|n| !n.is_empty()) else {
                    return Err(format!("Choose: {}.", fs.label));
                };
                a.insert(fs.key.into(), json!(name));
                // only what was typed: a parameter left alone has its default
                let typed: Map<String, Value> = values
                    .get("values")
                    .and_then(Value::as_object)
                    .map(|m| {
                        m.iter()
                            .filter(|(_, t)| t.as_str().is_some_and(|t| !t.trim().is_empty()))
                            .map(|(k, t)| (k.clone(), expr(t.as_str().unwrap_or(""))))
                            .collect()
                    })
                    .unwrap_or_default();
                if !typed.is_empty() {
                    a.insert("values".into(), Value::Object(typed));
                }
                if let Some(m) = values.get("inputs").and_then(Value::as_object)
                    && !m.is_empty()
                {
                    a.insert("inputs".into(), Value::Object(m.clone()));
                }
            }
            FieldKind::Named(list) => {
                let name = v.as_str().unwrap_or("").trim().to_owned();
                if name.is_empty() {
                    if fs.required {
                        return Err(format!("Choose: {}.", fs.label));
                    }
                } else if list.starts_with("flange") {
                    // a flange is named by its number, as the part file keeps it
                    match name.parse::<i64>() {
                        Ok(id) => a.insert(fs.key.into(), json!(id)),
                        Err(_) => a.insert(fs.key.into(), json!(name)),
                    };
                } else {
                    a.insert(fs.key.into(), json!(name));
                }
            }
            FieldKind::Point => match &v {
                // the name of a work point
                Value::String(name) if !name.is_empty() => {
                    a.insert(fs.key.into(), json!(name));
                }
                Value::Array(l) => {
                    let texts: Vec<String> = l
                        .iter()
                        .map(|x| x.as_str().unwrap_or("").trim().to_owned())
                        .collect();
                    if texts.len() != 3 || texts.iter().any(String::is_empty) {
                        return Err(format!("{} needs three numbers.", fs.label));
                    }
                    a.insert(
                        fs.key.into(),
                        Value::Array(texts.iter().map(|t| expr(t)).collect()),
                    );
                }
                _ => return Err(format!("Choose: {}.", fs.label)),
            },
            FieldKind::Vec3 => {
                let parts: Vec<f64> = v
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .filter_map(|x| x.as_str().and_then(|t| t.trim().parse::<f64>().ok()))
                            .collect()
                    })
                    .unwrap_or_default();
                if parts.len() != 3 {
                    return Err(format!("{} needs three numbers.", fs.label));
                }
                // (a direction or a position of a part is written as typed: 1, not 1.0)
                if matches!(fs.key, "x_dir" | "y_dir" | "xyz") {
                    let typed: Vec<Value> = parts.iter().map(|n| expr(&n.to_string())).collect();
                    a.insert(fs.key.into(), Value::Array(typed));
                } else {
                    a.insert(fs.key.into(), json!(parts));
                }
            }
        }
    }
    // the diameter of a countersink is the counterbore's field in the command
    Ok(Value::Object(a))
}

/// The values a feature has, from the feature as the part file keeps it (`feature.get`). Picks of
/// edges and faces are not in the file as they were chosen, so they are left as they are.
pub fn from_feature(spec: &Spec, feature: &Value) -> Values {
    let mut v = initial(spec);
    for fs in spec.fields {
        let Some(x) = feature.get(fs.key).filter(|x| !x.is_null()) else {
            continue;
        };
        let set = match fs.kind {
            FieldKind::Expr(_) => match x {
                Value::String(s) => Some(json!(s)),
                Value::Number(n) => Some(json!(n.to_string())),
                _ => None,
            },
            FieldKind::Sketch | FieldKind::SketchOrSpace => x.as_i64().map(|i| json!(i)),
            FieldKind::Sketches | FieldKind::Features | FieldKind::Bodies => {
                x.as_array().map(|_| x.clone())
            }
            FieldKind::Body => x.as_str().map(|s| json!(s)),
            FieldKind::Choice(_) | FieldKind::Text | FieldKind::Thread => {
                x.as_str().map(|s| json!(s))
            }
            FieldKind::Check(_) => x.as_bool().map(|b| json!(b)),
            FieldKind::Edges | FieldKind::Faces | FieldKind::Face | FieldKind::Edge => None,
            FieldKind::Vec3 if matches!(fs.key, "x_dir" | "y_dir" | "xyz") => {
                x.as_array().map(|l| {
                    Value::Array(
                        l.iter()
                            .map(|c| match c {
                                Value::String(t) => json!(t),
                                other => json!(other.to_string()),
                            })
                            .collect(),
                    )
                })
            }
            // a piece of a constraint being changed: the component and the face or edge it holds
            FieldKind::Side => x.is_object().then(|| x.clone()),
            FieldKind::Component | FieldKind::Vec3 => None,
            FieldKind::View | FieldKind::Numbers(_) | FieldKind::Template => None,
            FieldKind::Named(_) => match x {
                Value::Number(n) => n.as_i64().map(|i| json!(i.to_string())),
                other => other.as_str().map(|s| json!(s)),
            },
            FieldKind::Point => match x {
                Value::String(s) => Some(json!(s)),
                Value::Array(l) => Some(Value::Array(
                    l.iter()
                        .map(|c| match c {
                            Value::String(t) => json!(t),
                            other => json!(other.to_string()),
                        })
                        .collect(),
                )),
                _ => None,
            },
            FieldKind::OptNumber if x.is_number() => Some(json!(x.to_string())),
            FieldKind::OptNumber | FieldKind::File | FieldKind::Code => {
                x.as_str().map(|s| json!(s))
            }
        };
        if let Some(s) = set {
            v.insert(fs.key.to_owned(), s);
        }
    }
    if spec.feature_type == "revolve" {
        revolve_axis(&mut v, feature);
    }
    // a frame's size is in the list of its profile
    if spec.feature_type == "frame"
        && let Some(p) = feature["profile"].as_str()
    {
        v.insert("profile".to_owned(), json!(p));
        if let Some(size) = feature["size"].as_str() {
            v.insert(format!("size_{p}"), json!(size));
        }
    }
    // a turned face keeps the edge it turns about until another is chosen
    if spec.feature_type == "face_edit:rotate" && feature["axis_ref"].is_object() {
        v.insert("axis_edge".into(), json!("kept"));
    }
    // a pattern of the features that made picked faces shows that
    if spec.feature_type == "pattern"
        && feature["refs"].as_array().is_some_and(|l| !l.is_empty())
        && feature["parents"].as_array().is_none_or(|l| l.is_empty())
    {
        v.insert("source".to_owned(), json!("faces"));
    }
    // a sweep that turns says how
    if spec.feature_type == "sweep" {
        let turn = if feature
            .get("guide_id")
            .and_then(Value::as_i64)
            .is_some_and(|g| g != 0)
        {
            "guide"
        } else if feature.get("twist").is_some_and(|t| !t.is_null()) {
            "twist"
        } else {
            "none"
        };
        v.insert("turn".to_owned(), json!(turn));
    }
    // a shell with faces of their own thickness shows them
    if spec.feature_type == "shell"
        && feature["thick_refs"]
            .as_array()
            .is_some_and(|l| !l.is_empty())
    {
        v.insert("walls".to_owned(), json!("own"));
    }
    // a flange keeps the edge it sits on until another is chosen
    if matches!(
        spec.feature_type,
        "sheet_flange" | "sheet_hem" | "sheet_contour"
    ) && feature.get("edge").is_some_and(|e| !e.is_null())
    {
        v.insert("edge".to_owned(), json!("kept"));
    }
    // edges and faces the feature has stay as they are until the person picks others
    for fs in spec.fields {
        if matches!(fs.kind, FieldKind::Edges | FieldKind::Faces) {
            v.insert(fs.key.to_owned(), Value::Null);
        }
    }
    v
}

/// "Turn about" of a revolve as the feature keeps it: the file names the axis in one of four
/// ways, or in none (the sketch's one construction line).
fn revolve_axis(v: &mut Values, feature: &Value) {
    let line = feature["axis_line"].as_i64().or_else(|| {
        feature["axis_entity"]
            .as_i64()
            .filter(|n| *n != 0 && feature["axis"].as_str().is_none_or(|a| a == "entity"))
    });
    let word = if let Some(n) = line {
        v.insert("axis_line".into(), json!(n.to_string()));
        "line"
    } else if feature["axis_ref"].is_object() {
        // the edge is kept as the part file has it: not asked for again unless chosen anew
        v.insert("axis_edge".into(), json!("kept"));
        "edge"
    } else {
        match feature["axis"].as_str() {
            Some(a) if a != "entity" => a,
            _ => "construction",
        }
    };
    v.insert("axis".into(), json!(word));
}

/// What the command leaves in a feature when a field is dropped from the dialog (a mode that
/// no longer asks for it): (kind of feature, field).
const DROPPED: &[(&str, &str)] = &[
    ("chamfer", "distance2"),
    ("chamfer", "angle"),
    ("chamfer", "flip"),
    ("fillet", "radius_end"),
    // a hem made closed keeps no gap angle; a flange without relief keeps no relief size
    ("scale", "limit"),
    ("thread", "tolerance_class"),
    ("sweep", "twist"),
    ("sweep", "guide_id"),
    ("sweep", "guide_mode"),
    ("sheet_hem", "gap_angle"),
    ("sheet_corner", "gap"),
    ("sheet_corner", "relief_size"),
    ("sheet_flange", "relief_width"),
    ("sheet_flange", "relief_depth"),
];

/// What a field is when a feature made before the field existed does not have it: the dialog
/// sends the value, but it is not a change.
const OLD_DEFAULTS: &[(&str, &str, &str)] = &[
    ("fillet", "kind", "edges"),
    ("shell", "direction", "inward"),
    ("shell", "thick_thickness", "4"),
    ("extrude", "distance2", "5"),
    ("sheet_corner", "relief", "none"),
];

/// The `set` of `feature.update` for these values: what differs from the feature, so that what
/// is left alone is left alone.
pub fn changes(spec: &Spec, values: &Values, feature: &Value) -> Result<Value, String> {
    let a = args(spec, values)?;
    let mut set = Map::new();
    if let Some(o) = a.as_object() {
        for (k, v) in o {
            if spec.fixed.iter().any(|(fk, _)| fk == k) {
                continue;
            }
            let same = feature.get(k).map_or_else(
                || {
                    OLD_DEFAULTS.iter().any(|(kind, key, d)| {
                        *kind == spec.feature_type && key == k && same_value(&json!(d), v)
                    })
                },
                |old| same_value(old, v),
            );
            if !same {
                set.insert(k.clone(), v.clone());
            }
        }
        // what the dialog no longer gives, the feature must not keep
        for (kind, key) in DROPPED {
            if spec.feature_type == *kind
                && !o.contains_key(*key)
                && feature.get(*key).is_some_and(|x| !x.is_null())
            {
                // a tick box is false, not none; a text is blank
                let off = if *key == "flip" {
                    json!(false)
                } else if *key == "tolerance_class" {
                    json!("")
                } else {
                    Value::Null
                };
                set.insert((*key).to_owned(), off);
            }
        }
        // a pattern copies features or the makers of faces, not both
        if spec.feature_type == "pattern" {
            let faces = values.get("source").and_then(Value::as_str) == Some("faces");
            if faces && feature["parents"].as_array().is_some_and(|l| !l.is_empty()) {
                set.insert("parents".to_owned(), json!([]));
            }
            if !faces && feature["refs"].as_array().is_some_and(|l| !l.is_empty()) {
                set.insert("faces".to_owned(), json!([]));
            }
        }
        // a shell made the same all round forgets the faces that had a wall of their own
        if spec.feature_type == "shell"
            && values.get("walls").and_then(Value::as_str) != Some("own")
            && feature["thick_refs"]
                .as_array()
                .is_some_and(|l| !l.is_empty())
        {
            set.insert("thick_faces".to_owned(), json!([]));
        }
        // a revolve named by its sketch's construction line has no axis of its own
        if spec.feature_type == "revolve"
            && values.get("axis").and_then(Value::as_str) == Some("construction")
        {
            for (old, gone) in [
                ("axis", "axis"),
                ("axis_line", "axis_line"),
                ("axis_ref", "axis_edge"),
            ] {
                if feature.get(old).is_some_and(|x| !x.is_null()) {
                    set.insert(gone.to_owned(), Value::Null);
                }
            }
        }
    }
    Ok(Value::Object(set))
}

fn same_value(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::String(a), Value::Number(b)) => a.parse::<f64>().ok() == b.as_f64(),
        (Value::Number(a), Value::String(b)) => b.parse::<f64>().ok() == a.as_f64(),
        _ => old == new,
    }
}
