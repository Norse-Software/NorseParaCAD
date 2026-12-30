//! The dialogs of Rib, Emboss, Scale, Bend Part and the face functions, in the same pattern as the other
//! feature dialogs: pick a sketch or faces, type the values, see the preview, OK. Each is the
//! command an agent would give (`feature.add_rib`, `feature.add_emboss`, `feature.add_scale`,
//! `feature.add_face_edit` with its `kind`).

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

const fn and(mut s: FieldSpec, key: &'static str, value: &'static str) -> FieldSpec {
    s.and = Some((key, value));
    s
}

const RIB_PLACEMENT: &[(&str, &str)] = &[
    ("symmetric", "Centred on the sketch plane (mid-plane)"),
    ("normal", "On the side the sketch plane faces (flush)"),
    ("reverse", "On the other side (flush)"),
];

const RIB_DIRECTION: &[(&str, &str)] = &[
    ("auto", "Towards the body"),
    ("forward", "One way along the sketch plane"),
    ("backward", "The other way"),
];

const RIB_EXTENT: &[(&str, &str)] = &[
    ("to_body", "Up to the body (next face)"),
    ("distance", "A distance"),
];

const EMBOSS_MODE: &[(&str, &str)] = &[
    ("emboss", "Raised from the face (emboss)"),
    ("engrave", "Sunk into the face (engrave)"),
];

const SCALE_MODE: &[(&str, &str)] = &[
    ("uniform", "The same all round"),
    ("axes", "A different factor on each axis"),
    ("stretch", "Along one axis only (stretch)"),
];

const SCALE_ABOUT: &[(&str, &str)] = &[
    ("origin", "The origin"),
    ("centre", "The middle of the bodies"),
    ("point", "A point"),
];

const LIMIT_SIDE: &[(&str, &str)] = &[
    ("above", "Above the level (larger coordinates)"),
    ("below", "Below the level (smaller coordinates)"),
];

const STRETCH_AXIS: &[(&str, &str)] = &[("Z", "Z"), ("X", "X"), ("Y", "Y")];

pub const WAVE_SPECS: &[Spec] = &[
    Spec {
        button: "Rib",
        feature_type: "rib",
        command: "feature.add_rib",
        fixed: &[],
        fields: &[
            req("sketch_id", "Open profile sketch", FieldKind::Sketch),
            f("thickness", "Thickness (mm)", FieldKind::Expr("2")),
            f("placement", "Thickness", FieldKind::Choice(RIB_PLACEMENT)),
            f("direction", "Direction", FieldKind::Choice(RIB_DIRECTION)),
            f("extent", "Extent", FieldKind::Choice(RIB_EXTENT)),
            when(
                f("distance", "Distance (mm)", FieldKind::Expr("10")),
                "extent",
                "distance",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Emboss",
        feature_type: "emboss",
        command: "feature.add_emboss",
        fixed: &[],
        fields: &[
            req("sketch_id", "Sketch with closed shapes", FieldKind::Sketch),
            req("face", "Face to work on", FieldKind::Face),
            f("depth", "Depth (mm)", FieldKind::Expr("1")),
            f("mode", "Relief", FieldKind::Choice(EMBOSS_MODE)),
            f("wrap", "Wrap round a cylinder", FieldKind::Check(false)),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Scale",
        feature_type: "scale",
        command: "feature.add_scale",
        fixed: &[],
        fields: &[
            f("mode", "Scale", FieldKind::Choice(SCALE_MODE)),
            when(
                f("factor", "Factor", FieldKind::Expr("2")),
                "mode",
                "uniform|stretch",
            ),
            when(
                f("axis", "Stretch along", FieldKind::Choice(STRETCH_AXIS)),
                "mode",
                "stretch",
            ),
            when(
                f(
                    "limit",
                    "Only beyond this level (mm, blank: all)",
                    FieldKind::OptNumber,
                ),
                "mode",
                "stretch",
            ),
            and(
                when(
                    f(
                        "limit_side",
                        "Stretch the part",
                        FieldKind::Choice(LIMIT_SIDE),
                    ),
                    "mode",
                    "stretch",
                ),
                "limit",
                "*",
            ),
            when(
                f("sx", "Factor along X", FieldKind::Expr("1")),
                "mode",
                "axes",
            ),
            when(
                f("sy", "Factor along Y", FieldKind::Expr("1")),
                "mode",
                "axes",
            ),
            when(
                f("sz", "Factor along Z", FieldKind::Expr("1")),
                "mode",
                "axes",
            ),
            f("about", "About", FieldKind::Choice(SCALE_ABOUT)),
            when(f("point", "Point (mm)", FieldKind::Vec3), "about", "point"),
            f("body_name", "Body to scale (empty: all)", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Delete Face",
        feature_type: "face_edit:delete",
        command: "feature.add_face_edit",
        fixed: &[("kind", "delete")],
        fields: &[req("faces", "Faces to delete", FieldKind::Faces)],
        target: Target::Part,
    },
    Spec {
        button: "Move Face",
        feature_type: "face_edit:move",
        command: "feature.add_face_edit",
        fixed: &[("kind", "move")],
        fields: &[
            req("faces", "Faces to move", FieldKind::Faces),
            f("distance", "Distance (mm)", FieldKind::Expr("1")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Rotate Face",
        feature_type: "face_edit:rotate",
        command: "feature.add_face_edit",
        fixed: &[("kind", "rotate")],
        fields: &[
            req("faces", "Flat face to turn", FieldKind::Faces),
            req("axis_edge", "Turn about the edge", FieldKind::Edge),
            f("angle", "Angle (degrees)", FieldKind::Expr("5")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Bend Part",
        feature_type: "bend_body",
        command: "feature.add_bend_body",
        fixed: &[],
        fields: &[
            req("sketch_id", "Sketch with the bend line", FieldKind::Sketch),
            f(
                "radius",
                "Radius at the sketch plane (mm)",
                FieldKind::Expr("10"),
            ),
            f("angle", "Angle (degrees)", FieldKind::Expr("90")),
            f(
                "other_side",
                "Bend the other side of the line",
                FieldKind::Check(false),
            ),
            f(
                "flip",
                "Bend the other way (behind the sketch plane)",
                FieldKind::Check(false),
            ),
            f(
                "body_name",
                "Body to bend (empty: the only one)",
                FieldKind::Text,
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Replace Face",
        feature_type: "face_edit:replace",
        command: "feature.add_face_edit",
        fixed: &[("kind", "replace")],
        fields: &[
            req("faces", "Flat faces to replace", FieldKind::Faces),
            req("target_face", "Replace with the face", FieldKind::Face),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Split Face",
        feature_type: "face_edit:split",
        command: "feature.add_face_edit",
        fixed: &[("kind", "split")],
        fields: &[
            req("faces", "Faces to split", FieldKind::Faces),
            f("by", "Split by", FieldKind::Choice(SPLIT_BY)),
            when(
                req(
                    "sketch_id",
                    "Sketch with the cutting line",
                    FieldKind::Sketch,
                ),
                "by",
                "sketch",
            ),
            when(
                f("plane", "Plane", FieldKind::Choice(SPLIT_PLANE)),
                "by",
                "plane",
            ),
            when(
                f("offset", "Plane offset (mm)", FieldKind::Expr("0")),
                "by",
                "plane",
            ),
        ],
        target: Target::Part,
    },
];

const SPLIT_BY: &[(&str, &str)] = &[("sketch", "A sketch line"), ("plane", "A plane")];

const SPLIT_PLANE: &[(&str, &str)] = &[("XY", "XY plane"), ("XZ", "XZ plane"), ("YZ", "YZ plane")];
