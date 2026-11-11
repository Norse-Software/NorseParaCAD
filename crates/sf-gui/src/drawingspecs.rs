//! The dialogs of the view options of a drawing (a break in a long part, a crop, a broken-out
//! section, shading and an exploded view), in the same pattern as the dialogs of the views: pick
//! the view, type the numbers, OK. Each sends one `drawing.*` command, the one an agent gives.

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

const AXIS: &[(&str, &str)] = &[
    ("horizontal", "Across its width"),
    ("vertical", "Across its height"),
];
const CROP: &[(&str, &str)] = &[
    ("rect", "A rectangle"),
    ("circle", "A circle"),
    ("none", "No crop (draw it whole)"),
];
const OUTLINE: &[(&str, &str)] = &[("rect", "A rectangle"), ("circle", "A circle")];
const KEEP_ORIENTATION: &[(&str, &str)] = &[
    ("", "Keep the direction"),
    ("iso", "A corner (isometric)"),
    ("front", "The front"),
    ("top", "Above"),
    ("right", "The right"),
    ("left", "The left"),
    ("back", "Behind"),
    ("bottom", "Below"),
];
const KEEP_LINES: &[(&str, &str)] = &[
    ("", "Keep the lines as they are"),
    ("visible", "Only what is seen"),
    ("hidden", "Hidden lines dashed"),
];
const EXPLODED_ORIENTATION: &[(&str, &str)] = &[
    ("iso", "A corner (isometric)"),
    ("front", "The front"),
    ("top", "Above"),
    ("right", "The right"),
    ("left", "The left"),
    ("back", "Behind"),
    ("bottom", "Below"),
];
const DISPLAY: &[(&str, &str)] = &[
    ("visible", "Only what is seen"),
    ("hidden", "Hidden lines dashed"),
];

pub const DRAWING_SPECS: &[Spec] = &[
    Spec {
        button: "Broken View",
        feature_type: "view:break",
        command: "drawing.set_break",
        fixed: &[],
        fields: &[
            req("view", "Break the view", FieldKind::View),
            f("axis", "Cut", FieldKind::Choice(AXIS)),
            f(
                "from",
                "Cut out from (mm from the middle)",
                FieldKind::OptNumber,
            ),
            f(
                "to",
                "Cut out to (mm from the middle)",
                FieldKind::OptNumber,
            ),
            f(
                "gap",
                "Room left between the edges (blank: 3 mm)",
                FieldKind::OptNumber,
            ),
            f(
                "remove",
                "Take the break off instead",
                FieldKind::Check(false),
            ),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Crop View",
        feature_type: "view:crop",
        command: "drawing.set_crop",
        fixed: &[],
        fields: &[
            req("view", "Crop the view", FieldKind::View),
            req("shape", "Keep", FieldKind::Choice(CROP)),
            when(
                f(
                    "box",
                    "Rectangle x0, y0, x1, y1 (mm from the middle)",
                    FieldKind::Numbers(4),
                ),
                "shape",
                "rect",
            ),
            when(
                f(
                    "centre",
                    "Middle of the circle x, y (mm from the middle)",
                    FieldKind::Numbers(2),
                ),
                "shape",
                "circle",
            ),
            when(
                f("radius", "Radius of the circle", FieldKind::OptNumber),
                "shape",
                "circle",
            ),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Broken-out Section",
        feature_type: "view:brokenout",
        command: "drawing.add_broken_out_section",
        fixed: &[],
        fields: &[
            req("parent", "Cut into the view", FieldKind::View),
            req("shape", "Inside", FieldKind::Choice(OUTLINE)),
            when(
                f(
                    "box",
                    "Rectangle x0, y0, x1, y1 (mm from the middle)",
                    FieldKind::Numbers(4),
                ),
                "shape",
                "rect",
            ),
            when(
                f(
                    "centre",
                    "Middle of the circle x, y (mm from the middle)",
                    FieldKind::Numbers(2),
                ),
                "shape",
                "circle",
            ),
            when(
                f("radius", "Radius of the circle", FieldKind::OptNumber),
                "shape",
                "circle",
            ),
            f(
                "depth",
                "Cut this deep (mm from the front, blank: half way)",
                FieldKind::OptNumber,
            ),
            f("hatch", "Fill what is cut", FieldKind::Check(true)),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Shading",
        feature_type: "view:shading",
        command: "drawing.set_shading",
        fixed: &[],
        fields: &[
            req("view", "Shade the view", FieldKind::View),
            f(
                "orientation",
                "Look from",
                FieldKind::Choice(KEEP_ORIENTATION),
            ),
            f("display", "Lines", FieldKind::Choice(KEEP_LINES)),
            f("shaded", "Paint the faces in greys", FieldKind::Check(true)),
        ],
        target: Target::Drawing,
    },
    Spec {
        button: "Exploded View",
        feature_type: "view:exploded",
        command: "drawing.add_exploded_view",
        fixed: &[],
        fields: &[
            req("file", "Assembly", FieldKind::File),
            req("explosion", "Exploded view (its name)", FieldKind::Text),
            f(
                "t",
                "How far apart, 0 to 1 (blank: 1)",
                FieldKind::OptNumber,
            ),
            f(
                "orientation",
                "Seen from",
                FieldKind::Choice(EXPLODED_ORIENTATION),
            ),
            f(
                "scale",
                "Scale (blank: fits the sheet)",
                FieldKind::OptNumber,
            ),
            f("display", "Lines", FieldKind::Choice(DISPLAY)),
            f(
                "shaded",
                "Paint the faces in greys",
                FieldKind::Check(false),
            ),
            f(
                "balloons",
                "Parts list and a balloon on every part",
                FieldKind::Check(true),
            ),
            f(
                "trails",
                "Dashed trails with the step numbers",
                FieldKind::Check(true),
            ),
        ],
        target: Target::Drawing,
    },
];
