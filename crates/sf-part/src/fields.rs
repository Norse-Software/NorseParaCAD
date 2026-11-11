//! Reading the fields of a feature, the way the old program's loader did:
//! numbers kept as text, a missing field meaning its default.

use serde_json::{Map, Value};
use sf_core::params::py_str;

pub(crate) type Fields = Map<String, Value>;

/// `str(data.get(key, default))`.
pub(crate) fn text(f: &Fields, key: &str, default: &str) -> String {
    f.get(key).map_or_else(|| default.to_owned(), py_str)
}

pub(crate) fn flag(f: &Fields, key: &str, default: bool) -> bool {
    match f.get(key) {
        None => default,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Null) => false,
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

pub(crate) fn int(f: &Fields, key: &str, default: i64) -> i64 {
    match f.get(key) {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|x| x as i64))
            .unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => default,
    }
}
