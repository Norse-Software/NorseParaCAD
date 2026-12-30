//! `feature.add_sheet_cut`: a cut through a sheet-metal part from a drawn outline, square to the
//! sheet and following the bends as if cut in the flat blank (see `features::sheet_cut`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::session::Session;

use super::fields::FeatureFields;
use super::state::part_id;

const MODULE: &str = "sheetmetal";

/// The fields of a sheet cut as the part file keeps them.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetCutFields {
    /// A sketch of closed outlines (lines, arcs, circles, curves): each is a hole. Drawn on a plane
    /// parallel to the base it is read as the flat pattern; drawn on the face of a flange's leg
    /// it is carried into that flange's flat blank.
    #[serde(default)]
    pub sketch_id: Option<i64>,
    /// Or one outline as points `[[x, y], ...]` in the flat pattern (the base's coordinates seen
    /// from the top face).
    #[serde(default)]
    pub points: Option<Vec<[f64; 2]>>,
}

impl FeatureFields for SheetCutFields {
    const TYPE: &'static str = "sheet_cut";
    const NAME: &'static str = "Sheet Cut";
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddSheetCutInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The feature's name. `Sheet Cut` when left out.
    name: Option<String>,
    /// Where in the feature list to put it. At the end when left out.
    index: Option<usize>,
    /// A sketch of closed outlines, each a hole (see the fields of `sheet_cut`).
    sketch_id: Option<i64>,
    /// Or one outline as points `[[x, y], ...]` in the flat pattern.
    points: Option<Vec<[f64; 2]>>,
}

fn add_sheet_cut(session: &mut Session, i: AddSheetCutInput) -> CommandResult {
    let doc = part_id(session, i.doc.as_deref())?;
    let mut fields = Map::new();
    match (i.sketch_id, &i.points) {
        (Some(s), None) => {
            fields.insert("sketch_id".into(), json!(s));
        }
        (None, Some(p)) if p.len() >= 3 => {
            fields.insert("points".into(), json!(p));
        }
        (None, Some(_)) => {
            return Err(CommandError::new(
                "invalid_input",
                "An outline needs at least 3 points.",
            ));
        }
        _ => {
            return Err(CommandError::new(
                "invalid_input",
                "Give the outline as either `sketch_id` or `points`, not both and not neither.",
            ));
        }
    }
    super::sheetmetal::add_checked(
        session,
        &doc,
        i.name,
        i.index,
        SheetCutFields::NAME,
        SheetCutFields::TYPE,
        fields,
    )
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "feature.add_sheet_cut",
        CommandKind::Write,
        "Cut holes through a sheet-metal part from drawn outlines, square to the sheet and through it, as if cut in the flat blank before bending: where an outline runs over a bend the hole follows the bend (a point y into a bend zone of allowance BA and angle A sits at the angle A * y / BA), on a leg it goes straight through the leg. `sketch_id`: a sketch of closed outlines (lines, arcs, circles, curves; arcs drawn with 96 straight pieces per full turn), drawn on a plane parallel to the base (read as the flat pattern, which on the plate is the plate itself) or on the face of a flange's leg. Or `points`: one outline [[x, y], ...] in the flat pattern. Each outline is a hole in the flat pattern and the DXF, and its area is taken from the blank. The material removed is the area times the thickness on the plate and the legs, and the area times thickness * (r + t/2) / (r + K t) in a bend. Refused when an outline is not wholly inside the blank (a hole, not a notch), meets another cut, or runs from one place (plate, bend, leg) into another without being convex. Example: {\"points\": [[40, 20], [60, 20], [60, 30], [40, 30]]}",
        add_sheet_cut,
    );
}
