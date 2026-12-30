//! `feature.add_emboss`: raise or sink the closed loops of a sketch on a face.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sf_core::command::{CommandError, CommandRegistry};

use super::fields::FeatureFields;
use super::model::{FaceFilter, Pick};
use super::types::Expr;

/// Whether the relief stands up from the face or goes into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum EmbossMode {
    /// Raised: material is added on the outside of the face.
    #[default]
    Emboss,
    /// Engraved: material is taken away from the inside of the face.
    Engrave,
}

/// Emboss or engrave: the closed loops of a sketch are projected along the sketch's normal onto
/// one face of a body and raised from it, or sunk into it, by `depth` (measured along the face's
/// own normal, so on a curved face the relief follows the surface). The relief stops at the edges
/// of the face. Loops that sketch text will make (a later addition) are used the same way: any
/// closed loop of a sketch works today.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EmbossFields {
    /// Id of the sketch that holds the closed loops.
    #[serde(default)]
    pub sketch_id: i64,
    /// The regions to use, as `[sketch id, u, v]` points that lie on them. Left empty, the whole
    /// sketch is used. Prefer `regions`.
    #[serde(default)]
    pub profiles: Vec<[f64; 3]>,
    /// Region numbers of the sketch to use (from `part.regions`). Replaces `profiles`.
    #[serde(default, skip_serializing)]
    pub regions: Option<Vec<usize>>,
    /// The face to work on: by number (`{"index": 3}`), by a point near it (`{"near": [x, y, z]}`)
    /// or by a description (`{"where": {...}}`, as in model.faces), read against the part as it
    /// is just before this feature. It is found again after a rebuild.
    #[serde(default, skip_serializing)]
    pub face: Option<Pick<FaceFilter>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub face_ref: Option<Value>,
    /// How far the relief stands out of the face or goes into it, in millimetres.
    #[serde(default = "one")]
    pub depth: Expr,
    #[serde(default)]
    pub mode: EmbossMode,
    /// Wrap the loops round a cylindrical `face` instead of projecting them: the sketch, on a
    /// plane parallel to the cylinder's axis, is rolled onto the cylinder from the line where the
    /// plane faces it, so a width across the axis becomes the same length of arc (a loop 2 pi r
    /// wide would go once round). Less than a full turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wrap: bool,
}

fn one() -> Expr {
    Expr::of("1")
}

impl FeatureFields for EmbossFields {
    const TYPE: &'static str = "emboss";
    const NAME: &'static str = "Emboss";

    fn base_name(&self) -> String {
        match self.mode {
            EmbossMode::Emboss => "Emboss".to_owned(),
            EmbossMode::Engrave => "Engrave".to_owned(),
        }
    }

    fn sketch_id(&self) -> Option<i64> {
        Some(self.sketch_id)
    }

    fn regions(&self) -> Option<&[usize]> {
        self.regions.as_deref()
    }

    fn face_picks(&self) -> Vec<(&'static str, &Pick<FaceFilter>)> {
        self.face.iter().map(|p| ("face_ref", p)).collect()
    }

    fn check(&self) -> Result<(), CommandError> {
        let bad = |m: &str| CommandError::new("invalid_input", m.to_owned());
        if self.sketch_id == 0 {
            return Err(
                bad("Say which sketch holds the loops, with `sketch_id`.").with_hint(
                    "Draw closed shapes (rectangles, circles, closed outlines) in a sketch first.",
                ),
            );
        }
        if self.face.is_none() {
            return Err(bad("Say which face to work on, with `face`.")
                .with_hint("Find the face with model.faces, or describe it: {\"where\": {...}}."));
        }
        Ok(())
    }
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<EmbossFields>(
        r,
        "feature.add_emboss",
        "Emboss or engrave: the closed loops of the sketch `sketch_id` (pick regions with `regions`) are projected along the sketch's normal onto the `face` and raised from it (`mode` emboss, the default) or sunk into it (`mode` engrave) by `depth`, measured along the face's normal. Works on a flat face and on a curved one; the relief stops at the face's edges. With `wrap` true on a cylindrical face the loops are rolled round it instead (a width across the axis becomes the same length of arc; the sketch plane must be parallel to the axis). The name of the feature is Emboss or Engrave. Sketch text will give loops the same way once it exists. Example: {\"sketch_id\": 4, \"face\": {\"near\": [20, 15, 20]}, \"depth\": 1.5, \"mode\": \"engrave\"}",
    );
}
