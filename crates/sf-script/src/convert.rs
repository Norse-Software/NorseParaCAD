//! JSON to and from what a script holds: a map in the script is an object, a list an array.

use rhai::Dynamic;
use serde_json::{Map, Number, Value};

pub fn to_json(d: &Dynamic) -> Value {
    if d.is_unit() {
        Value::Null
    } else if let Ok(b) = d.as_bool() {
        Value::Bool(b)
    } else if let Ok(i) = d.as_int() {
        Value::from(i)
    } else if let Ok(f) = d.as_float() {
        Number::from_f64(f).map_or(Value::Null, Value::Number)
    } else if d.is_string() {
        Value::String(d.clone().into_string().unwrap_or_default())
    } else if let Some(a) = d.read_lock::<rhai::Array>() {
        Value::Array(a.iter().map(to_json).collect())
    } else if let Some(m) = d.read_lock::<rhai::Map>() {
        Value::Object(
            m.iter()
                .map(|(k, v)| (k.to_string(), to_json(v)))
                .collect::<Map<_, _>>(),
        )
    } else {
        Value::String(d.to_string())
    }
}

pub fn from_json(v: &Value) -> Dynamic {
    match v {
        Value::Null => Dynamic::UNIT,
        Value::Bool(b) => Dynamic::from(*b),
        Value::Number(n) => {
            if let Some(i) = n
                .as_i64()
                .filter(|_| !n.to_string().contains(['.', 'e', 'E']))
            {
                Dynamic::from(i)
            } else {
                Dynamic::from(n.as_f64().unwrap_or(f64::NAN))
            }
        }
        Value::String(s) => Dynamic::from(s.clone()),
        Value::Array(a) => Dynamic::from_array(a.iter().map(from_json).collect()),
        Value::Object(o) => {
            let mut m = rhai::Map::new();
            for (k, v) in o {
                m.insert(k.as_str().into(), from_json(v));
            }
            Dynamic::from_map(m)
        }
    }
}
