//! The dialogs of Save Template, Insert Template and Derive Part, in the same pattern as the
//! other feature dialogs: pick, type, see the result, OK. Each is the command an agent would give
//! (`feature.template_save`, `feature.template_insert`, `part.derive`).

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

/// The plane a derived part is mirrored across.
const DERIVE_MIRROR: &[(&str, &str)] = &[
    ("none", "Not mirrored"),
    ("YZ", "Across the YZ plane (X changes sign)"),
    ("XZ", "Across the XZ plane (Y changes sign)"),
    ("XY", "Across the XY plane (Z changes sign)"),
];

pub const TEMPLATE_SPECS: &[Spec] = &[
    Spec {
        button: "Save Template",
        feature_type: "template_save",
        command: "feature.template_save",
        fixed: &[],
        fields: &[
            req("features", "Features to save", FieldKind::Features),
            req("name", "Template name", FieldKind::Text),
            f("description", "Description", FieldKind::Text),
            f(
                "lift",
                "Values to make parameters (Feature.field=name, ...)",
                FieldKind::Text,
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Insert Template",
        feature_type: "template",
        command: "feature.template_insert",
        fixed: &[],
        fields: &[
            req("template", "Template", FieldKind::Template),
            f("name", "Name of this insertion", FieldKind::Text),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Derive Part",
        feature_type: "derived",
        command: "part.derive",
        fixed: &[],
        fields: &[
            req("source", "Source part", FieldKind::File),
            f("scale", "Scale (all directions)", FieldKind::Expr("1")),
            f("scale_x", "Scale X (empty: as above)", FieldKind::OptNumber),
            f("scale_y", "Scale Y (empty: as above)", FieldKind::OptNumber),
            f("scale_z", "Scale Z (empty: as above)", FieldKind::OptNumber),
            f("mirror", "Mirror", FieldKind::Choice(DERIVE_MIRROR)),
            f(
                "auto_refresh",
                "Follow the file when it changes",
                FieldKind::Check(true),
            ),
        ],
        target: Target::Part,
    },
];
