//! `feature.add_scale`: scale or stretch the bodies of the part.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sf_core::command::{CommandError, CommandRegistry};

use super::fields::FeatureFields;
use super::types::Expr;

/// How the part is scaled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScaleMode {
    /// One `factor` in every direction.
    #[default]
    Uniform,
    /// A factor of its own along each world axis: `sx`, `sy`, `sz`.
    Axes,
    /// `factor` along one world `axis` only; the other two directions stay.
    Stretch,
}

/// Where the scaling is centred (the point that does not move).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ScaleAbout {
    /// The origin of the part.
    #[default]
    Origin,
    /// The middle of the box around the bodies that are scaled.
    Centre,
    /// The point `point`.
    Point,
}

/// Scale the bodies of the part about a point: `mode` uniform (`factor`), axes (`sx`, `sy`, `sz`:
/// a different factor along each world axis) or stretch (`factor` along `axis` only). The result
/// replaces the bodies, so everything built after this feature works on the scaled part. Factors
/// are above zero. Flat faces stay flat; the curved faces of a body scaled by different factors
/// become free-form surfaces (a cylinder stretched along its own axis, or scaled alike across it,
/// is measured exactly but is no longer a cylinder for later features).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaleFields {
    #[serde(default)]
    pub mode: ScaleMode,
    /// For uniform and stretch: the factor (2 doubles the size).
    #[serde(default = "two")]
    pub factor: Expr,
    /// For axes: the factor along X.
    #[serde(default = "one")]
    pub sx: Expr,
    /// For axes: the factor along Y.
    #[serde(default = "one")]
    pub sy: Expr,
    /// For axes: the factor along Z.
    #[serde(default = "one")]
    pub sz: Expr,
    /// For stretch: `X`, `Y` or `Z`.
    #[serde(default = "z")]
    pub axis: String,
    #[serde(default)]
    pub about: ScaleAbout,
    /// For `about` point: x, y and z, in millimetres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<[Expr; 3]>,
    /// For stretch: a coordinate along `axis` (mm). Only the material beyond it is stretched, about
    /// that plane, so the cut face keeps its size and place. Everything is stretched when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Expr>,
    /// With `limit`: `above` (the material at larger coordinates, default) or `below`.
    #[serde(default = "above", skip_serializing_if = "is_above")]
    pub limit_side: String,
    /// The body to scale. Every body when left out.
    #[serde(default)]
    pub body_name: String,
}

fn one() -> Expr {
    Expr::of("1")
}

fn two() -> Expr {
    Expr::of("2")
}

fn above() -> String {
    "above".to_owned()
}

fn is_above(s: &String) -> bool {
    s == "above"
}

fn z() -> String {
    "Z".to_owned()
}

impl FeatureFields for ScaleFields {
    const TYPE: &'static str = "scale";
    const NAME: &'static str = "Scale";

    fn base_name(&self) -> String {
        match self.mode {
            ScaleMode::Stretch => "Stretch".to_owned(),
            _ => "Scale".to_owned(),
        }
    }

    fn check(&self) -> Result<(), CommandError> {
        if self.mode == ScaleMode::Stretch
            && !["X", "Y", "Z"].contains(&self.axis.to_uppercase().as_str())
        {
            return Err(CommandError::new(
                "invalid_input",
                "`axis` of a stretch must be X, Y or Z.",
            ));
        }
        if self.limit.is_some() && self.mode != ScaleMode::Stretch {
            return Err(CommandError::new(
                "invalid_input",
                "`limit` goes with the stretch mode only.",
            ));
        }
        if !["above", "below"].contains(&self.limit_side.as_str()) {
            return Err(CommandError::new(
                "invalid_input",
                "`limit_side` must be above or below.",
            ));
        }
        if self.about == ScaleAbout::Point && self.point.is_none() {
            return Err(CommandError::new(
                "invalid_input",
                "`about` point needs `point`: [x, y, z].",
            ));
        }
        Ok(())
    }
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<ScaleFields>(
        r,
        "feature.add_scale",
        "Scale or stretch the part: `mode` uniform (one `factor` all round), axes (`sx`, `sy`, `sz`, a factor on each world axis) or stretch (`factor` along `axis` X, Y or Z only), about the origin, the `centre` of the bodies, or a `point`. `limit` (stretch only, a coordinate along `axis`) stretches just the material beyond that plane, `limit_side` above (default) or below; `body_name` limits it to one body; otherwise every body is scaled. Factors must be above zero. Flat faces stay flat; curved faces of a non-uniformly scaled body become free-form surfaces. Bending a bar or plate is feature.add_bend_body. Example: {\"mode\": \"axes\", \"sx\": 2, \"sy\": 1, \"sz\": 3}",
    );
}
