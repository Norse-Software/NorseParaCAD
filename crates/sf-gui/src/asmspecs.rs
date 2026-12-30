//! The dialogs of the constraints of F13.8b, in the same pattern as Mate, Flush and Angle: pick
//! the two pieces in the view (and for Symmetric the face to mirror in), type the value, see the
//! preview, OK. They are plain data for `featureui`, like the dialogs in `featuredlg`.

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

const FIRST: FieldSpec = req("a", "First face or edge (stays)", FieldKind::Side);
const SECOND: FieldSpec = req("b", "Second face or edge (moves)", FieldKind::Side);

pub const MORE_SPECS: &[Spec] = &[
    Spec {
        button: "Parallel",
        feature_type: "constraint:parallel",
        command: "assembly.constrain",
        fixed: &[("kind", "parallel")],
        fields: &[FIRST, SECOND],
        target: Target::Assembly,
    },
    Spec {
        button: "Perpendicular",
        feature_type: "constraint:perpendicular",
        command: "assembly.constrain",
        fixed: &[("kind", "perpendicular")],
        fields: &[FIRST, SECOND],
        target: Target::Assembly,
    },
    Spec {
        button: "Distance",
        feature_type: "constraint:distance",
        command: "assembly.constrain",
        fixed: &[("kind", "distance")],
        fields: &[
            FIRST,
            SECOND,
            f("offset", "Distance (mm)", FieldKind::Expr("10")),
            f(
                "least",
                "Least distance (blank: exact)",
                FieldKind::OptNumber,
            ),
            f("most", "Most distance (blank: exact)", FieldKind::OptNumber),
            f("flip", "Measure the other way", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Symmetric",
        feature_type: "constraint:symmetric",
        command: "assembly.constrain",
        fixed: &[("kind", "symmetric")],
        fields: &[
            FIRST,
            SECOND,
            req("mid", "Symmetry plane (a flat face)", FieldKind::Side),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Gear",
        feature_type: "constraint:gear",
        command: "assembly.constrain",
        fixed: &[("kind", "gear")],
        fields: &[
            req("a", "First round face (drives)", FieldKind::Side),
            req("b", "Second round face (turns)", FieldKind::Side),
            f("offset", "Ratio", FieldKind::Expr("1")),
            f("flip", "Reverse", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Rack",
        feature_type: "constraint:rack",
        command: "assembly.constrain",
        fixed: &[("kind", "rack")],
        fields: &[
            req("a", "Round face of the pinion (turns)", FieldKind::Side),
            req("b", "Straight edge of the rack (slides)", FieldKind::Side),
            f(
                "offset",
                "Distance per turn (mm)",
                FieldKind::Expr("31.4159"),
            ),
            f("flip", "Reverse", FieldKind::Check(false)),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Path",
        feature_type: "constraint:path",
        command: "assembly.constrain",
        fixed: &[("kind", "path")],
        fields: &[
            req("a", "Path (an edge of a component)", FieldKind::Side),
            req(
                "b",
                "Point that follows (a vertex, circle or axis)",
                FieldKind::Side,
            ),
            f(
                "offset",
                "Place along the path (0 to 1)",
                FieldKind::Expr("0.5"),
            ),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Cam",
        feature_type: "constraint:cam",
        command: "assembly.constrain",
        fixed: &[("kind", "cam")],
        fields: &[
            req("a", "Cam profile (an edge round the cam)", FieldKind::Side),
            req(
                "b",
                "Follower (a roller's axis, a circle or a tip)",
                FieldKind::Side,
            ),
            f("offset", "Roller radius (mm)", FieldKind::Expr("0")),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Flexible",
        feature_type: "component:flexible",
        command: "assembly.flexible",
        fixed: &[],
        fields: &[
            req("occurrence", "Sub-assembly", FieldKind::Component),
            req("joint", "Joint of the sub-assembly", FieldKind::Text),
            f(
                "value",
                "Where it stands in this copy",
                FieldKind::Expr("0"),
            ),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Adaptive",
        feature_type: "component:adaptive",
        command: "assembly.adaptive",
        fixed: &[],
        fields: &[
            req("occurrence", "Part", FieldKind::Component),
            req(
                "parameter",
                "Parameter the assembly may set",
                FieldKind::Text,
            ),
            f(
                "least",
                "Least value (blank: no limit)",
                FieldKind::OptNumber,
            ),
            f("most", "Most value (blank: no limit)", FieldKind::OptNumber),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Variant",
        feature_type: "component:variant",
        command: "assembly.set_variant",
        fixed: &[],
        fields: &[
            req("occurrence", "Part", FieldKind::Component),
            f(
                "variant",
                "Variant (blank: as the file has it)",
                FieldKind::Text,
            ),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Change Size",
        feature_type: "component:resize_standard",
        command: "assembly.resize_standard",
        fixed: &[],
        fields: &[
            req("component", "Standard part", FieldKind::Component),
            req("size", "New size", FieldKind::Text),
            f(
                "length",
                "Length (blank: as it is, or the nearest)",
                FieldKind::OptNumber,
            ),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Similar Part",
        feature_type: "component:similar_standard",
        command: "assembly.resize_standard",
        fixed: &[],
        fields: &[
            req("component", "Standard part", FieldKind::Component),
            req("kind", "Part to put in its place", FieldKind::Text),
            f("size", "Size (blank: as it is)", FieldKind::Text),
            f(
                "length",
                "Length (blank: as it is, or the nearest)",
                FieldKind::OptNumber,
            ),
        ],
        target: Target::Assembly,
    },
    Spec {
        button: "Simplify",
        feature_type: "assembly:simplify",
        command: "assembly.simplify",
        fixed: &[],
        fields: &[
            f("mode", "Simplified as", FieldKind::Choice(SIMPLIFY_MODES)),
            FieldSpec {
                key: "hole_limit",
                label: "Fill round holes up to (mm across)",
                kind: FieldKind::Expr("10"),
                when: Some(("mode", "shell")),
                and: None,
                required: false,
            },
            f(
                "path",
                "Save as part file (blank: keep as level of detail)",
                FieldKind::Text,
            ),
        ],
        target: Target::Assembly,
    },
];

/// The ways a simplified model is made.
const SIMPLIFY_MODES: &[(&str, &str)] = &[
    ("shell", "Outer shell (voids and small holes filled)"),
    ("hull", "Convex hull"),
    ("box", "Bounding box"),
];
