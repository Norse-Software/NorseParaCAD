//! `feature.add_combine`: join, cut or intersect whole bodies with each other.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sf_core::command::{CommandError, CommandRegistry};

use super::fields::FeatureFields;

/// How the tool bodies meet the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum CombineOperation {
    /// The tool bodies are added to the target.
    #[default]
    Join,
    /// The tool bodies are taken out of the target.
    Cut,
    /// Only what the target and the tools have in common is kept.
    Intersect,
}

/// Combine bodies of the part: the target body is joined with, cut by, or intersected with the
/// tool bodies. The names of the bodies are in the answer of part.measure.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombineFields {
    /// The name of the body that is changed and stays.
    #[serde(default)]
    pub target: String,
    /// The names of the bodies that act on the target (one or more).
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub operation: CombineOperation,
    /// Keep the tool bodies as bodies of their own after the operation. Left out, they are used up.
    #[serde(default)]
    pub keep_tools: bool,
}

impl FeatureFields for CombineFields {
    const TYPE: &'static str = "combine";
    const NAME: &'static str = "Combine";

    fn check(&self) -> Result<(), CommandError> {
        let bad = |m: &str| CommandError::new("invalid_input", m.to_owned());
        if self.target.is_empty() {
            return Err(bad("`target` needs the name of the body to change.")
                .with_hint("The names of the bodies are in the answer of part.measure."));
        }
        if self.tools.is_empty() {
            return Err(bad("`tools` needs at least one body name.")
                .with_hint("The names of the bodies are in the answer of part.measure."));
        }
        if self.tools.contains(&self.target) {
            return Err(bad("The target body cannot also be a tool.")
                .with_hint("Give the target once in `target` and the other bodies in `tools`."));
        }
        Ok(())
    }
}

pub fn register(r: &mut CommandRegistry) {
    super::add::register_add::<CombineFields>(
        r,
        "feature.add_combine",
        "Combine whole bodies of a part with each other: `target` is joined with, cut by or intersected with the bodies in `tools` (names as in part.measure). The tool bodies are used up unless `keep_tools` is true. Needs a part with at least two bodies (make a second with operation `new`).",
    );
}
