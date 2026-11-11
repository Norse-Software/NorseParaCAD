//! `feature.add_bend_body`: bend a bar or plate about a line drawn in a sketch.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sf_core::command::{CommandError, CommandRegistry};

use super::fields::FeatureFields;
use super::types::Expr;

/// Bend a body about the one line of a sketch. The sketch plane is the neutral surface: it keeps
/// its length through the bend. The stretch from the line to `radius x angle` further on (the bend
/// zone) is turned about an axis parallel to the line, `radius` from the sketch plane, and the rest
/// of the body beyond it is carried round. In the bend zone the body must keep one plain outline:
/// the same section all along (a bar, a plate) or one that changes smoothly (a taper, a loft);
/// holes, steps and sections that fall apart there are refused with the reason.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BendBodyFields {
    /// The sketch with the bend line: exactly one (non-construction) line.
    #[serde(default)]
    pub sketch_id: i64,
    /// The radius of the bend at the sketch plane, in millimetres.
    #[serde(default = "ten")]
    pub radius: Expr,
    /// How far it is bent, in degrees (above 0, below 360).
    #[serde(default = "ninety")]
    pub angle: Expr,
    /// Bend the other part of the body (the one on the other side of the line).
    #[serde(default)]
    pub other_side: bool,
    /// Bend towards the back of the sketch plane instead of the side it faces.
    #[serde(default)]
    pub flip: bool,
    /// The body to bend, by name. The only body when left out.
    #[serde(default)]
    pub body_name: String,
}

fn ten() -> Expr {
    Expr::of("10")
}

fn ninety() -> Expr {
    Expr::of("90")
}

impl FeatureFields for BendBodyFields {
    const TYPE: &'static str = "bend_body";
    const NAME: &'static str = "Bend Part";

    fn check(&self) -> Result<(), CommandError> {
        if self.sketch_id == 0 {
            return Err(CommandError::new(
                "invalid_input",
                "Say which sketch holds the bend line, with `sketch_id`.",
            )
            .with_hint("Draw one line in a sketch where the body is to bend."));
        }
        Ok(())
    }
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<BendBodyFields>(
        r,
        "feature.add_bend_body",
        "Bend a bar or plate about the one line of the sketch `sketch_id` by `angle` degrees with `radius` (at the sketch plane, which keeps its length): the stretch radius x angle long past the line is turned round an axis parallel to the line, on the side the sketch plane faces (`flip` for the other), and the part of the body beyond it is carried round; `other_side` bends the other part. In that stretch the body must keep one plain outline, the same all along or changing smoothly (a taper, a loft), and the radius must be larger than the body is thick on the inside of the bend; other shapes are refused with the reason. Example: {\"sketch_id\": 3, \"radius\": 20, \"angle\": 90}",
    );
}
