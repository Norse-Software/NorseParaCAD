//! The Sheet Cut dialog: holes through a sheet-metal part from a sketch of closed outlines, cut
//! square to the sheet as if in the flat blank, so they follow the bends. It is under the arrow
//! of the Flange button, beside Cut-out, in the same pattern as the other sheet-metal dialogs.

use crate::featuredlg::{FieldKind, FieldSpec, Spec, Target};

pub const SHEET_CUT_SPECS: &[Spec] = &[Spec {
    button: "Sheet Cut",
    feature_type: "sheet_cut",
    command: "feature.add_sheet_cut",
    fixed: &[],
    fields: &[FieldSpec {
        key: "sketch_id",
        label: "Sketch of the outlines to cut",
        kind: FieldKind::Sketch,
        when: None,
        and: None,
        required: true,
    }],
    target: Target::Part,
}];
