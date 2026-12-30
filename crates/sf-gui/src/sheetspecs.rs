//! The sheet-metal dialogs of the second round: Contour Flange, Corner, Cut-out, Form and
//! Convert to Sheet Metal, in the same pattern as Flange and Hem (pick, type, see the preview, OK).
//! Each is the command an agent would give. They are in the Sheet Metal group, under the arrows of
//! the Flange and Sheet Base buttons.

use crate::featuredlg::{FieldKind, FieldSpec, SHEET_MATERIAL, Spec, Target};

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

/// The relief choices of a flange, with the style's (`relief: style`) as the last.
pub const RELIEF_WITH_STYLE: &[(&str, &str)] = &[
    ("none", "None"),
    ("rectangular", "Rectangular notch"),
    ("round", "Round-ended slot"),
    ("style", "As the material's style says"),
];

const CORNER_KIND: &[(&str, &str)] = &[
    ("closed", "Closed, the flanges meet"),
    ("open", "Open, with a seam"),
    ("overlap", "Overlap, the first leg covers the second"),
];

const CORNER_RELIEF: &[(&str, &str)] = &[
    ("none", "No corner relief"),
    ("square", "Square corner relief"),
    ("round", "Round corner relief"),
];

const FORM_KIND: &[(&str, &str)] = &[("dimple", "Dimple"), ("bead", "Bead"), ("louvre", "Louvre")];

const OPEN_FACE: &[(&str, &str)] = &[
    ("top", "Top (the walls rise from the floor)"),
    ("bottom", "Bottom (the walls hang from the roof)"),
];

pub const SHEET_SPECS: &[Spec] = &[
    Spec {
        button: "Contour Flange",
        feature_type: "sheet_contour",
        command: "feature.add_contour_flange",
        fixed: &[],
        fields: &[
            req("edge", "Edge of the plate to sweep along", FieldKind::Edge),
            req("sketch_id", "Sketch of the profile", FieldKind::Sketch),
            f(
                "radius",
                "Bend radius (mm, empty: the sheet's)",
                FieldKind::OptNumber,
            ),
            f("offset", "Start along the edge (mm)", FieldKind::Expr("0")),
            f(
                "width",
                "Width along the edge (mm, empty: the rest)",
                FieldKind::OptNumber,
            ),
            f(
                "relief",
                "Bend relief at the first bend",
                FieldKind::Choice(RELIEF_WITH_STYLE),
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
        button: "Corner",
        feature_type: "sheet_corner",
        command: "feature.add_corner",
        fixed: &[],
        fields: &[
            req("flange1", "First flange", FieldKind::Named("flange_only")),
            req("flange2", "Second flange", FieldKind::Named("flange_only")),
            f("kind", "Corner kind", FieldKind::Choice(CORNER_KIND)),
            when(
                f("gap", "Seam width (mm)", FieldKind::Expr("2")),
                "kind",
                "open|overlap",
            ),
            f("relief", "Corner relief", FieldKind::Choice(CORNER_RELIEF)),
            when(
                f(
                    "relief_size",
                    "Corner relief size (mm, empty: the thickness)",
                    FieldKind::OptNumber,
                ),
                "relief",
                "square|round",
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Cut-out",
        feature_type: "sheet_cutout",
        command: "feature.add_sheet_cutout",
        fixed: &[],
        fields: &[
            req(
                "flange",
                "Flange whose flat blank it is measured in",
                FieldKind::Named("flange_only"),
            ),
            f(
                "s_start",
                "Start along the flange (mm)",
                FieldKind::Expr("0"),
            ),
            f(
                "width",
                "Width along the flange (mm)",
                FieldKind::Expr("10"),
            ),
            f(
                "y_start",
                "Start across the bend (mm, negative: into the plate)",
                FieldKind::Expr("0"),
            ),
            f(
                "length",
                "Length across the flat blank (mm)",
                FieldKind::Expr("10"),
            ),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Form",
        feature_type: "sheet_form",
        command: "feature.add_sheet_form",
        fixed: &[],
        fields: &[
            f("kind", "Form", FieldKind::Choice(FORM_KIND)),
            f("x", "Position x (mm)", FieldKind::Expr("50")),
            f("y", "Position y (mm)", FieldKind::Expr("25")),
            f("size", "Size across (mm)", FieldKind::Expr("12")),
            when(
                f("length", "Length (mm)", FieldKind::Expr("20")),
                "kind",
                "bead|louvre",
            ),
            when(
                f("height", "Height (mm)", FieldKind::Expr("3")),
                "kind",
                "dimple|bead",
            ),
            when(
                f("angle", "Tab angle (degrees)", FieldKind::Expr("30")),
                "kind",
                "louvre",
            ),
            f("rotation", "Turn (degrees)", FieldKind::Expr("0")),
        ],
        target: Target::Part,
    },
    Spec {
        button: "Convert to Sheet Metal",
        feature_type: "sheet_convert",
        command: "feature.convert_to_sheet_metal",
        fixed: &[],
        fields: &[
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
            f("open_face", "Open face", FieldKind::Choice(OPEN_FACE)),
            f(
                "corner_gap",
                "Seam at the corners (mm, 0: closed)",
                FieldKind::Expr("0"),
            ),
        ],
        target: Target::Part,
    },
];
