//! Types the commands take: an expression that may be written as a number, how a
//! new solid meets the part, and a feature named by id or by name.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use sf_core::params::py_str;

/// A number or an expression over the part's parameters, such as `2 * width`.
/// Kept as text in the document, like the old program did.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr(pub String);

impl Expr {
    pub fn of(text: &str) -> Expr {
        Expr(text.to_owned())
    }
}

impl<'de> Deserialize<'de> for Expr {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Value::deserialize(d)? {
            v @ (Value::String(_) | Value::Number(_)) => Ok(Expr(py_str(&v))),
            other => Err(serde::de::Error::custom(format!(
                "expected a number or an expression written as text, found {other}"
            ))),
        }
    }
}

impl Serialize for Expr {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl JsonSchema for Expr {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Expr".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": ["string", "number"],
            "description": "A number, or an expression over the part's parameters such as `2 * width + 1`."
        })
    }
}

/// How a new solid meets the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    /// Add the material to the body it touches.
    #[default]
    Join,
    /// Remove the material from the body it touches.
    Cut,
    /// Keep only where the new solid and the body overlap.
    Intersect,
    /// Leave it as a separate solid in the same part.
    New,
}

/// A feature, by its id (a number) or its name.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FeatureRef {
    Id(i64),
    Name(String),
}

impl std::fmt::Display for FeatureRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FeatureRef::Id(i) => write!(f, "{i}"),
            FeatureRef::Name(n) => f.write_str(n),
        }
    }
}
