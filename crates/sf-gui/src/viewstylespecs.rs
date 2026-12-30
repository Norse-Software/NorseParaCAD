//! The windows for how a view's lines look: the hatching of a section (pattern, angle, spacing,
//! a fill of its own per cut region or component), which components of an assembly a section cuts
//! and which it draws whole, and the display of hidden edges, tangent edges and cosmetic threads. Each sends one `drawing.*` command, the one an agent gives; both open from the arrow
//! under Broken View, beside the other view options.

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

const PATTERNS: &[(&str, &str)] = &[
    ("", "Keep the pattern"),
    ("material", "From the material"),
    ("steel", "Lines at 45 degrees (steel)"),
    ("ansi31", "Lines 1/8 inch apart (ANSI31)"),
    ("cross", "Cross-hatch"),
    ("ansi37", "Cross-hatch 1/8 inch (ANSI37)"),
    ("dots", "Dots"),
    ("solid", "Solid fill (thin part)"),
    ("aluminium", "Aluminium (close lines)"),
    ("plastic", "Plastic"),
    ("plywood", "Wood"),
    ("concrete", "Concrete"),
    ("glass", "Glass"),
    ("none", "No fill"),
];

const COMPONENTS: &[(&str, &str)] = &[
    ("", "Keep as they are"),
    ("different", "Each its own way"),
    ("same", "All the same"),
];

const FASTENERS: &[(&str, &str)] = &[
    ("", "Keep as they are"),
    ("whole", "Drawn whole"),
    ("cut", "Cut like the rest"),
];

const HIDDEN: &[(&str, &str)] = &[
    ("", "Keep as they are"),
    ("off", "Not drawn"),
    ("dashed", "Dashed"),
    ("inherit", "As the sheet or parent"),
];

const TANGENT: &[(&str, &str)] = &[
    ("", "Keep as they are"),
    ("off", "Not drawn"),
    ("thin", "Thin lines"),
    ("shown", "Like seen edges"),
    ("dashed", "Thin and dashed"),
];

pub const VIEW_STYLE_SPECS: &[Spec] = &[
    Spec {
        button: "Hatching",
        feature_type: "view:hatch",
        command: "drawing.set_hatch",
        fixed: &[],
        fields: &[
            req("view", "Hatch the section", FieldKind::View),
            f("pattern", "Pattern", FieldKind::Choice(PATTERNS)),
            f(
                "angle",
                "Angle in degrees (blank: keep)",
                FieldKind::OptNumber,
            ),
            f("scale", "Spacing times (blank: keep)", FieldKind::OptNumber),
            f(
                "region",
                "Only region number (blank: all)",
                FieldKind::OptNumber,
            ),
            f(
                "component",
                "Only component (its name; blank: all)",
                FieldKind::Text,
            ),
            f(
                "components",
                "Components of an assembly",
                FieldKind::Choice(COMPONENTS),
            ),
            f(
                "alternate",
                "Turn every second region",
                FieldKind::Check(false),
            ),
            f(
                "reset",
                "Start from the plain pattern",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Section Parts",
        feature_type: "view:parts",
        command: "drawing.set_section_parts",
        fixed: &[],
        fields: &[
            req("view", "Change the section", FieldKind::View),
            f(
                "fasteners",
                "Bolts, nuts, washers and pins",
                FieldKind::Choice(FASTENERS),
            ),
            f("whole", "Leave whole (names, with commas)", FieldKind::Text),
            f("cut", "Cut after all (names)", FieldKind::Text),
            f("reset", "Forget the names first", FieldKind::Check(false)),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Edge Display",
        feature_type: "view:edges",
        command: "drawing.set_edges",
        fixed: &[],
        fields: &[
            req("view", "Change the view", FieldKind::View),
            f("hidden", "Hidden edges", FieldKind::Choice(HIDDEN)),
            f("tangent", "Tangent edges", FieldKind::Choice(TANGENT)),
            f("threads", "Draw cosmetic threads", FieldKind::Check(true)),
        ],
        target: Target::Drawing,
    },
];

/// The tip keys of the fields of these windows (the buttons' own tips go by their labels).
pub fn tip_keys() -> Vec<String> {
    VIEW_STYLE_SPECS
        .iter()
        .flat_map(|s| {
            s.fields
                .iter()
                .map(move |f| format!("field:{}.{}", s.feature_type, f.key))
        })
        .collect()
}
