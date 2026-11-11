//! `feature.add_rib`: a web of material from an open profile sketch.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sf_core::command::{CommandError, CommandRegistry};

use super::fields::FeatureFields;
use super::types::Expr;

/// Where the thickness lies, seen from the sketch plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum RibPlacement {
    /// Half the thickness on each side of the sketch plane (mid-plane).
    #[default]
    Symmetric,
    /// All of it on the side the sketch plane's normal points to (flush with the plane on the other).
    Normal,
    /// All of it on the other side.
    Reverse,
}

/// Which way, in the sketch plane, the ends of the profile are carried on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum RibDirection {
    /// Towards the body: the side on which the profile meets it (the shorter one if both do).
    #[default]
    Auto,
    /// Along the sketch normal crossed with the line from the first to the last end of the profile.
    Forward,
    /// The opposite way.
    Backward,
}

/// How far the ends are carried on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum RibExtent {
    /// Until the web meets the body (up to the next face).
    #[default]
    ToBody,
    /// A fixed `distance`.
    Distance,
}

/// A rib: the open profile of a sketch (a line, or lines and arcs joined end to end, not a closed
/// loop) given a `thickness` at right angles to the sketch plane, its ends carried on in the plane
/// until they meet the body, and joined to it. The profile can be placed over a gap between two
/// walls, on a face, or inside a box.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RibFields {
    /// Id of the sketch feature that holds the open profile.
    #[serde(default)]
    pub sketch_id: i64,
    /// The thickness of the web, in millimetres.
    #[serde(default = "two")]
    pub thickness: Expr,
    #[serde(default)]
    pub placement: RibPlacement,
    #[serde(default)]
    pub direction: RibDirection,
    #[serde(default)]
    pub extent: RibExtent,
    /// For extent `distance`: how far the ends are carried on, in millimetres.
    #[serde(default = "ten")]
    pub distance: Expr,
}

fn two() -> Expr {
    Expr::of("2")
}

fn ten() -> Expr {
    Expr::of("10")
}

impl FeatureFields for RibFields {
    const TYPE: &'static str = "rib";
    const NAME: &'static str = "Rib";

    fn check(&self) -> Result<(), CommandError> {
        if self.sketch_id == 0 {
            return Err(CommandError::new(
                "invalid_input",
                "Say which sketch holds the profile, with `sketch_id`.",
            )
            .with_hint("Draw an open line or chain of curves in a sketch first (sketch.new, sketch.add_line)."));
        }
        Ok(())
    }
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<RibFields>(
        r,
        "feature.add_rib",
        "Add a rib (web): the open profile of the sketch `sketch_id` (a line, or curves joined end to end; not a closed loop) is given a `thickness` at right angles to the sketch plane (`placement`: symmetric is mid-plane, normal or reverse puts all of it on one side, flush with the sketch plane), its ends are carried on in the sketch plane until they meet the body (`extent` to_body, the default; or a fixed `distance`) and the web is joined to the body. `direction` auto goes towards the body; forward or backward force the side. Needs a body for to_body. Example: {\"sketch_id\": 3, \"thickness\": 2, \"placement\": \"reverse\"}",
    );
}
