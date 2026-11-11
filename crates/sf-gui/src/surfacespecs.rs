//! The dialogs of the surface tools (F13.6), in the same pattern as the other feature dialogs:
//! pick in the view (edges, faces) or choose bodies, type the value, see the preview, OK. Each is
//! `feature.add_surface` with its `kind`.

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

const KEEP: &[(&str, &str)] = &[
    ("outside", "What is outside the tool"),
    ("inside", "What is inside the tool"),
];
const SIDE: &[(&str, &str)] = &[
    ("outward", "Along the surface's normal"),
    ("inward", "Against the normal"),
];

const NAME: FieldSpec = f("body_name", "Name of the surface", FieldKind::Text);

pub const SURFACE_SPECS: &[Spec] = &[
    Spec {
        button: "Patch",
        feature_type: "surface:patch",
        command: "feature.add_surface",
        fixed: &[("kind", "patch")],
        fields: &[
            req("edges", "Edges of a closed loop", FieldKind::Edges),
            NAME,
        ],
        target: Target::Part,
    },
    Spec {
        button: "Copy Surface",
        feature_type: "surface:copy",
        command: "feature.add_surface",
        fixed: &[("kind", "copy")],
        fields: &[req("faces", "Faces to copy", FieldKind::Faces), NAME],
        target: Target::Part,
    },
    Spec {
        button: "Extend Surface",
        feature_type: "surface:extend",
        command: "feature.add_surface",
        fixed: &[("kind", "extend")],
        fields: &[
            req("body", "Surface", FieldKind::Body),
            f("length", "Extend by (mm)", FieldKind::Expr("5")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Trim Surface",
        feature_type: "surface:trim",
        command: "feature.add_surface",
        fixed: &[("kind", "trim")],
        fields: &[
            req("body", "Surface", FieldKind::Body),
            req("tool", "Trimmed by", FieldKind::Body),
            f("keep", "Keep", FieldKind::Choice(KEEP)),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Stitch",
        feature_type: "surface:stitch",
        command: "feature.add_surface",
        fixed: &[("kind", "stitch")],
        fields: &[
            req("bodies", "Surfaces to stitch", FieldKind::Bodies),
            f(
                "solid",
                "Make a solid when they close",
                FieldKind::Check(true),
            ),
            f("tolerance", "Gap to close (mm)", FieldKind::Expr("0.01")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Thicken Surface",
        feature_type: "surface:thicken",
        command: "feature.add_surface",
        fixed: &[("kind", "thicken")],
        fields: &[
            req("body", "Surface", FieldKind::Body),
            f("thickness", "Thickness (mm)", FieldKind::Expr("2")),
            f("direction", "Side", FieldKind::Choice(SIDE)),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Surface Sweep",
        feature_type: "surface:sweep",
        command: "feature.add_surface",
        fixed: &[("kind", "sweep")],
        fields: &[
            req("sketch_id", "Profile", FieldKind::Sketch),
            req("path_id", "Path", FieldKind::Sketch),
            NAME,
        ],
        target: Target::Part,
    },
];
