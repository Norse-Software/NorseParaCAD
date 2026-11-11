//! `str()` as Python writes it, for what a rule logs: floats by `repr`, `True` and `False`,
//! `None`, lists and maps with their items in `repr`.

use rhai::Dynamic;

use crate::format::py_float_repr_any;

pub(crate) fn quoted(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn item(d: &Dynamic) -> String {
    if d.is_string() {
        quoted(&d.clone().into_string().unwrap_or_default())
    } else {
        text(d)
    }
}

/// `str(value)`.
pub fn text(d: &Dynamic) -> String {
    if d.is_unit() {
        "None".to_owned()
    } else if let Ok(b) = d.as_bool() {
        if b { "True" } else { "False" }.to_owned()
    } else if let Ok(i) = d.as_int() {
        i.to_string()
    } else if let Ok(f) = d.as_float() {
        py_float_repr_any(f)
    } else if d.is_string() {
        d.clone().into_string().unwrap_or_default()
    } else if let Some(a) = d.read_lock::<rhai::Array>() {
        format!("[{}]", a.iter().map(item).collect::<Vec<_>>().join(", "))
    } else if let Some(m) = d.read_lock::<rhai::Map>() {
        format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}: {}", quoted(k), item(v)))
                .collect::<Vec<_>>()
                .join(", ")
        )
    } else {
        d.to_string()
    }
}
