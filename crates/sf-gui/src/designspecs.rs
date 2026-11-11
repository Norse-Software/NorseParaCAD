//! The dialogs of the Design tab and of Weld: welds and weld preparations, frames of structural
//! profiles, the plastic-part features and the mould split. Each is the command an agent would
//! give (`feature.add_weld`, `feature.add_frame`, `feature.add_plastic` with its `kind`,
//! `feature.add_mould_split`), in the same pattern as the other feature dialogs: pick faces, edges
//! or a sketch, type the values, see the preview, OK.

use crate::featuredlg::{FieldKind, FieldSpec, Spec, Target};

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

const WELD_OPERATION: &[(&str, &str)] =
    &[("new", "A body of its own"), ("join", "Joined to the part")];

const SYMBOL_SIDE: &[(&str, &str)] = &[
    ("arrow", "Arrow side"),
    ("other", "Other side"),
    ("both", "Both sides"),
];

pub const PROFILE_KINDS: &[(&str, &str)] = &[
    ("rhs", "Square or rectangular hollow section"),
    ("chs", "Round tube"),
    ("en10056", "Equal angle"),
    ("en10058", "Flat bar"),
    ("ipe", "I-beam (IPE)"),
    ("upn", "Channel (UPN)"),
];

// The sizes of the tables of `sf-standards` (a test checks that they are the same).
pub const SIZES_RHS: &[(&str, &str)] = &[
    ("20x20x2", "20x20x2"),
    ("30x30x3", "30x30x3"),
    ("40x40x3", "40x40x3"),
    ("40x40x4", "40x40x4"),
    ("50x50x3", "50x50x3"),
    ("50x50x4", "50x50x4"),
    ("60x60x4", "60x60x4"),
    ("80x80x4", "80x80x4"),
    ("100x100x5", "100x100x5"),
    ("40x20x2", "40x20x2"),
    ("50x30x3", "50x30x3"),
    ("60x40x3", "60x40x3"),
    ("60x40x4", "60x40x4"),
    ("80x40x4", "80x40x4"),
    ("100x50x4", "100x50x4"),
];
pub const SIZES_CHS: &[(&str, &str)] = &[
    ("33.7x3.2", "33.7x3.2"),
    ("42.4x3.2", "42.4x3.2"),
    ("48.3x3.2", "48.3x3.2"),
    ("60.3x4", "60.3x4"),
    ("76.1x4", "76.1x4"),
    ("88.9x5", "88.9x5"),
];
pub const SIZES_ANGLE: &[(&str, &str)] = &[
    ("20x20x3", "20x20x3"),
    ("25x25x3", "25x25x3"),
    ("30x30x3", "30x30x3"),
    ("40x40x4", "40x40x4"),
    ("50x50x5", "50x50x5"),
    ("60x60x6", "60x60x6"),
    ("70x70x7", "70x70x7"),
    ("80x80x8", "80x80x8"),
    ("100x100x10", "100x100x10"),
];
pub const SIZES_FLAT: &[(&str, &str)] = &[
    ("20x5", "20x5"),
    ("30x5", "30x5"),
    ("40x5", "40x5"),
    ("40x10", "40x10"),
    ("50x5", "50x5"),
    ("50x10", "50x10"),
    ("60x10", "60x10"),
    ("80x10", "80x10"),
    ("100x10", "100x10"),
];
pub const SIZES_IPE: &[(&str, &str)] = &[
    ("80", "IPE 80"),
    ("100", "IPE 100"),
    ("120", "IPE 120"),
    ("140", "IPE 140"),
    ("160", "IPE 160"),
    ("180", "IPE 180"),
    ("200", "IPE 200"),
];
pub const SIZES_UPN: &[(&str, &str)] = &[
    ("80", "UPN 80"),
    ("100", "UPN 100"),
    ("120", "UPN 120"),
    ("140", "UPN 140"),
    ("160", "UPN 160"),
];

const FRAME_ENDS: &[(&str, &str)] = &[
    ("auto", "Mitre corners, cope joints"),
    ("square", "All ends square"),
    ("mitre", "Mitre corners only"),
    ("cope", "Cope joints, no mitres"),
];

const REST_SHAPE: &[(&str, &str)] = &[("round", "Round"), ("square", "Square")];

const PARTING: &[(&str, &str)] = &[
    ("plane", "A plane"),
    ("surface", "A surface or a face"),
    ("sketch", "A line drawn in a sketch"),
];

const RUNNER_SHAPE: &[(&str, &str)] = &[("round", "Round"), ("trapezoid", "Trapezoid")];

const RUNNER_SIDE: &[(&str, &str)] = &[("core", "In the core"), ("cavity", "In the cavity")];

const GATE_STYLE: &[(&str, &str)] = &[
    ("none", "No gate"),
    ("edge", "Edge (a flat slot)"),
    ("pin", "Pin (a round hole along the pull)"),
    ("submarine", "Submarine (a leaning tunnel)"),
];

const GATE_SIDE: &[(&str, &str)] = &[("cavity", "In the cavity"), ("core", "In the core")];

const COOLING_AXIS: &[(&str, &str)] = &[
    ("auto", "The first axis across the pull"),
    ("x", "Along X"),
    ("y", "Along Y"),
    ("z", "Along Z"),
];

const COOLING_SIDES: &[(&str, &str)] = &[
    ("both", "Both halves"),
    ("cavity", "The cavity only"),
    ("core", "The core only"),
];

const fn and(mut s: FieldSpec, key: &'static str, value: &'static str) -> FieldSpec {
    s.and = Some((key, value));
    s
}

pub const DESIGN_SPECS: &[Spec] = &[
    Spec {
        button: "Weld",
        feature_type: "weld:fillet",
        command: "feature.add_weld",
        fixed: &[("kind", "fillet")],
        fields: &[
            req("edges", "Joint edges", FieldKind::Edges),
            req("face1", "First face", FieldKind::Face),
            req("face2", "Second face", FieldKind::Face),
            f("more_faces", "More first-side faces", FieldKind::Faces),
            f("leg", "Leg size (mm)", FieldKind::Expr("3")),
            f(
                "length",
                "Piece length (mm, 0 = whole edge)",
                FieldKind::Expr("0"),
            ),
            f("pitch", "Pitch (mm, 0 = continuous)", FieldKind::Expr("0")),
            f("operation", "Weld bead", FieldKind::Choice(WELD_OPERATION)),
            f("symbol_side", "Symbol side", FieldKind::Choice(SYMBOL_SIDE)),
            f("all_around", "Weld all round", FieldKind::Check(false)),
            f("field_weld", "Field weld", FieldKind::Check(false)),
            f("tail", "Symbol tail", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Weld Prep",
        feature_type: "weld:groove",
        command: "feature.add_weld",
        fixed: &[("kind", "groove")],
        fields: &[
            req("edges", "Joint edges", FieldKind::Edges),
            req("face", "Groove face", FieldKind::Face),
            f(
                "bevel_angle",
                "Bevel angle (degrees)",
                FieldKind::Expr("30"),
            ),
            f("root_face", "Root face (mm)", FieldKind::Expr("1.5")),
            f("root_gap", "Root gap (mm)", FieldKind::Expr("2")),
            f(
                "bead",
                "Keep the wedge as the weld body",
                FieldKind::Check(false),
            ),
            f("symbol_side", "Symbol side", FieldKind::Choice(SYMBOL_SIDE)),
            f("all_around", "Weld all round", FieldKind::Check(false)),
            f("field_weld", "Field weld", FieldKind::Check(false)),
            f("tail", "Symbol tail", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Frame",
        feature_type: "frame",
        command: "feature.add_frame",
        fixed: &[],
        fields: &[
            f(
                "sketch_id",
                "Sketch with the lines",
                FieldKind::SketchOrSpace,
            ),
            f("edges", "Straight edges", FieldKind::Edges),
            f("profile", "Profile", FieldKind::Choice(PROFILE_KINDS)),
            when(
                f("size_rhs", "Size", FieldKind::Choice(SIZES_RHS)),
                "profile",
                "rhs",
            ),
            when(
                f("size_chs", "Size", FieldKind::Choice(SIZES_CHS)),
                "profile",
                "chs",
            ),
            when(
                f("size_en10056", "Size", FieldKind::Choice(SIZES_ANGLE)),
                "profile",
                "en10056",
            ),
            when(
                f("size_en10058", "Size", FieldKind::Choice(SIZES_FLAT)),
                "profile",
                "en10058",
            ),
            when(
                f("size_ipe", "Size", FieldKind::Choice(SIZES_IPE)),
                "profile",
                "ipe",
            ),
            when(
                f("size_upn", "Size", FieldKind::Choice(SIZES_UPN)),
                "profile",
                "upn",
            ),
            f("ends", "Ends", FieldKind::Choice(FRAME_ENDS)),
            f("roll", "Roll (degrees)", FieldKind::Expr("0")),
            f("member_name", "Member name", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Boss",
        feature_type: "plastic:boss",
        command: "feature.add_plastic",
        fixed: &[("kind", "boss")],
        fields: &[
            req("sketch_id", "Sketch with the places", FieldKind::Sketch),
            f(
                "outer_diameter",
                "Outside diameter (mm)",
                FieldKind::Expr("8"),
            ),
            f(
                "hole_diameter",
                "Hole diameter (mm, 0 = solid)",
                FieldKind::Expr("3"),
            ),
            f("height", "Height (mm)", FieldKind::Expr("10")),
            f(
                "hole_depth",
                "Hole depth (mm, 0 = the height)",
                FieldKind::Expr("0"),
            ),
            f("draft", "Draft (degrees)", FieldKind::Expr("0")),
            f("gussets", "Gussets (0 to 12)", FieldKind::Expr("0")),
            when(
                f(
                    "gusset_thickness",
                    "Gusset thickness (mm)",
                    FieldKind::Expr("1.5"),
                ),
                "gussets",
                "!0",
            ),
            when(
                f(
                    "gusset_height",
                    "Gusset height (mm, 0 = the boss)",
                    FieldKind::Expr("0"),
                ),
                "gussets",
                "!0",
            ),
            when(
                f(
                    "gusset_length",
                    "Gusset reach (mm, 0 = its height)",
                    FieldKind::Expr("0"),
                ),
                "gussets",
                "!0",
            ),
            f("angle", "Turn (degrees)", FieldKind::Expr("0")),
            f(
                "flip",
                "Grow against the sketch normal",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Rest",
        feature_type: "plastic:rest",
        command: "feature.add_plastic",
        fixed: &[("kind", "rest")],
        fields: &[
            req("sketch_id", "Sketch with the places", FieldKind::Sketch),
            f("shape", "Shape", FieldKind::Choice(REST_SHAPE)),
            f("size", "Diameter or side (mm)", FieldKind::Expr("6")),
            f("height", "Height (mm)", FieldKind::Expr("2")),
            f("draft", "Draft (degrees)", FieldKind::Expr("0")),
            f("angle", "Turn (degrees)", FieldKind::Expr("0")),
            f(
                "flip",
                "Grow against the sketch normal",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Snap Hook",
        feature_type: "plastic:snap_hook",
        command: "feature.add_plastic",
        fixed: &[("kind", "snap_hook")],
        fields: &[
            req("sketch_id", "Sketch with the places", FieldKind::Sketch),
            f("length", "Beam length (mm)", FieldKind::Expr("12")),
            f("thickness", "Beam thickness (mm)", FieldKind::Expr("1.5")),
            f("width", "Beam width (mm)", FieldKind::Expr("6")),
            f("hook_height", "Hook height (mm)", FieldKind::Expr("1")),
            f(
                "hook_angle",
                "Lead-in angle (degrees)",
                FieldKind::Expr("30"),
            ),
            f("angle", "Turn (degrees)", FieldKind::Expr("0")),
            f(
                "flip",
                "Grow against the sketch normal",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Lip",
        feature_type: "plastic:lip",
        command: "feature.add_plastic",
        fixed: &[("kind", "lip")],
        fields: &[
            req("face", "Face to follow", FieldKind::Face),
            f("inset", "Distance from the edge (mm)", FieldKind::Expr("1")),
            f("width", "Lip width (mm)", FieldKind::Expr("1.2")),
            f("height", "Lip height (mm)", FieldKind::Expr("1")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Groove",
        feature_type: "plastic:groove",
        command: "feature.add_plastic",
        fixed: &[("kind", "groove")],
        fields: &[
            req("face", "Face to follow", FieldKind::Face),
            f("inset", "Distance from the edge (mm)", FieldKind::Expr("1")),
            f(
                "width",
                "Width of the lip it takes (mm)",
                FieldKind::Expr("1.2"),
            ),
            f(
                "height",
                "Height of the lip it takes (mm)",
                FieldKind::Expr("1"),
            ),
            f("clearance", "Clearance (mm)", FieldKind::Expr("0.1")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Vent",
        feature_type: "plastic:vent",
        command: "feature.add_plastic",
        fixed: &[("kind", "vent")],
        fields: &[
            req("sketch_id", "Sketch with the places", FieldKind::Sketch),
            f("slot_length", "Slot length (mm)", FieldKind::Expr("12")),
            f("slot_width", "Slot width (mm)", FieldKind::Expr("2")),
            f("count", "Slots side by side", FieldKind::Expr("5")),
            f("pitch", "Pitch across (mm)", FieldKind::Expr("4")),
            f("rows", "Rows", FieldKind::Expr("1")),
            f(
                "row_pitch",
                "Pitch between rows (mm)",
                FieldKind::Expr("16"),
            ),
            f("round_ends", "Round ends", FieldKind::Check(true)),
            f("depth", "Depth (mm, 0 = through)", FieldKind::Expr("0")),
            f("angle", "Turn (degrees)", FieldKind::Expr("0")),
            f("flip", "Cut the other way", FieldKind::Check(false)),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Mould Split",
        feature_type: "mould_split",
        command: "feature.add_mould_split",
        fixed: &[],
        fields: &[
            f("parting", "Parted at", FieldKind::Choice(PARTING)),
            f("plane", "Parting plane", FieldKind::Named("plane")),
            when(
                f("offset", "Plane offset (mm)", FieldKind::Expr("0")),
                "parting",
                "|plane",
            ),
            when(
                f("surface_body", "Surface body", FieldKind::Body),
                "parting",
                "surface",
            ),
            when(
                f("parting_face", "Or a face", FieldKind::Face),
                "parting",
                "surface",
            ),
            when(
                f("parting_sketch", "Sketch with the line", FieldKind::Sketch),
                "parting",
                "sketch",
            ),
            f("body_name", "Body (empty: the first)", FieldKind::Body),
            f(
                "margin",
                "Margin round the part (mm)",
                FieldKind::Expr("10"),
            ),
            f("shrink", "Shrink (fraction)", FieldKind::Expr("0")),
            f("min_draft", "Least draft (degrees)", FieldKind::Expr("1")),
            f(
                "sprue_diameter",
                "Sprue diameter (mm, 0 = none)",
                FieldKind::Expr("0"),
            ),
            when(
                f(
                    "sprue_at",
                    "Sprue position (x, y, z)",
                    FieldKind::Numbers(3),
                ),
                "sprue_diameter",
                "!0",
            ),
            f("runner", "Cut a runner", FieldKind::Check(false)),
            when(
                f("runner_sketch", "Runner path", FieldKind::Sketch),
                "runner",
                "true",
            ),
            when(
                f(
                    "runner_shape",
                    "Runner section",
                    FieldKind::Choice(RUNNER_SHAPE),
                ),
                "runner",
                "true",
            ),
            when(
                f("runner_size", "Runner size (mm)", FieldKind::Expr("6")),
                "runner",
                "true",
            ),
            and(
                when(
                    f("runner_depth", "Runner depth (mm)", FieldKind::Expr("4")),
                    "runner_shape",
                    "trapezoid",
                ),
                "runner",
                "true",
            ),
            and(
                when(
                    f(
                        "runner_angle",
                        "Runner wall angle (degrees)",
                        FieldKind::Expr("10"),
                    ),
                    "runner_shape",
                    "trapezoid",
                ),
                "runner",
                "true",
            ),
            and(
                when(
                    f("runner_side", "Runner in", FieldKind::Choice(RUNNER_SIDE)),
                    "runner_shape",
                    "trapezoid",
                ),
                "runner",
                "true",
            ),
            when(
                f("runner_branches", "Branch paths", FieldKind::Sketches),
                "runner",
                "true",
            ),
            when(
                f(
                    "branch_size",
                    "Branch size (mm, blank: as the runner)",
                    FieldKind::OptNumber,
                ),
                "runner",
                "true",
            ),
            when(
                f("gate_style", "Gate style", FieldKind::Choice(GATE_STYLE)),
                "runner",
                "true",
            ),
            and(
                when(
                    f("gate_width", "Gate width (mm)", FieldKind::Expr("2")),
                    "gate_style",
                    "edge|pin|submarine",
                ),
                "runner",
                "true",
            ),
            and(
                when(
                    f("gate_depth", "Gate depth (mm)", FieldKind::Expr("1")),
                    "gate_style",
                    "edge",
                ),
                "runner",
                "true",
            ),
            and(
                when(
                    f(
                        "gate_length",
                        "Gate length (mm, 0 = to the part)",
                        FieldKind::Expr("0"),
                    ),
                    "gate_style",
                    "edge|pin|submarine",
                ),
                "runner",
                "true",
            ),
            and(
                when(
                    f("gate_angle", "Gate lean (degrees)", FieldKind::Expr("30")),
                    "gate_style",
                    "submarine",
                ),
                "runner",
                "true",
            ),
            and(
                when(
                    f("gate_side", "Gate in", FieldKind::Choice(GATE_SIDE)),
                    "gate_style",
                    "edge|pin|submarine",
                ),
                "runner",
                "true",
            ),
            f(
                "cooling_diameter",
                "Cooling channel diameter (mm, 0 = none)",
                FieldKind::Expr("0"),
            ),
            when(
                f(
                    "cooling_count",
                    "Cooling channels in each half",
                    FieldKind::Expr("2"),
                ),
                "cooling_diameter",
                "!0",
            ),
            when(
                f(
                    "cooling_offset",
                    "Cooling distance from the cavity (mm)",
                    FieldKind::Expr("8"),
                ),
                "cooling_diameter",
                "!0",
            ),
            when(
                f(
                    "cooling_axis",
                    "Cooling drilled along",
                    FieldKind::Choice(COOLING_AXIS),
                ),
                "cooling_diameter",
                "!0",
            ),
            when(
                f(
                    "cooling_sides",
                    "Cooling in",
                    FieldKind::Choice(COOLING_SIDES),
                ),
                "cooling_diameter",
                "!0",
            ),
            when(
                f(
                    "cooling_link",
                    "Link the cooling channels",
                    FieldKind::Check(false),
                ),
                "cooling_diameter",
                "!0",
            ),
            f("keep_part", "Keep the part", FieldKind::Check(true)),
        ],
        target: Target::Part,
    },
];
