//! What goes into a script and what comes out, without Rhai's own types in the way.

use indexmap::IndexMap;
use rhai::Dynamic;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<Value>),
    Map(IndexMap<String, Value>),
}

impl Value {
    pub(crate) fn to_dynamic(&self) -> Dynamic {
        match self {
            Value::Unit => Dynamic::UNIT,
            Value::Bool(b) => Dynamic::from(*b),
            Value::Int(i) => Dynamic::from(*i),
            Value::Float(f) => Dynamic::from(*f),
            Value::Str(s) => Dynamic::from(s.clone()),
            Value::Array(a) => Dynamic::from_array(a.iter().map(Value::to_dynamic).collect()),
            Value::Map(m) => {
                let mut out = rhai::Map::new();
                for (k, v) in m {
                    out.insert(k.as_str().into(), v.to_dynamic());
                }
                Dynamic::from_map(out)
            }
        }
    }

    pub(crate) fn from_dynamic(d: &Dynamic) -> Value {
        if d.is_unit() {
            Value::Unit
        } else if let Ok(b) = d.as_bool() {
            Value::Bool(b)
        } else if let Ok(i) = d.as_int() {
            Value::Int(i)
        } else if let Ok(f) = d.as_float() {
            Value::Float(f)
        } else if d.is_string() {
            Value::Str(d.clone().into_string().unwrap_or_default())
        } else if let Some(a) = d.read_lock::<rhai::Array>() {
            Value::Array(a.iter().map(Value::from_dynamic).collect())
        } else if let Some(m) = d.read_lock::<rhai::Map>() {
            Value::Map(
                m.iter()
                    .map(|(k, v)| (k.to_string(), Value::from_dynamic(v)))
                    .collect(),
            )
        } else {
            Value::Str(d.to_string())
        }
    }
}
