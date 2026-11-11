//! Named parameters: an ordered table whose expressions may refer to each
//! other. Evaluation order follows the dependencies, whatever order the
//! parameters were written in; circular references and unknown names are
//! reported per parameter and never stop the others.
//!
//! The rules (what counts as a valid name, how cycles are marked, how
//! dependency order is found) follow the old app, because documents on disk
//! were saved under them.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::expr::{self, CONSTANTS, ExprError, FUNCTIONS};

/// One named parameter as stored in a document.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub expression: String,
    pub unit: String,
    pub comment: String,
    /// Result of the last evaluation, in document units.
    pub value: f64,
    /// Why the last evaluation failed, or empty.
    pub error: String,
    /// Keys the file had that this version does not know. Kept so a save
    /// writes them back untouched.
    pub extra: Map<String, Value>,
}

impl Parameter {
    fn new(name: &str, expression: &str, unit: &str, comment: &str) -> Self {
        Self {
            name: name.to_owned(),
            expression: expression.to_owned(),
            unit: unit.to_owned(),
            comment: comment.to_owned(),
            value: 0.0,
            error: String::new(),
            extra: Map::new(),
        }
    }
}

/// Valid names: a letter or underscore, then letters, digits or underscores.
pub fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn reserved(name: &str) -> bool {
    FUNCTIONS.contains(&name) || CONSTANTS.iter().any(|(n, _)| *n == name)
}

/// Replace whole-word occurrences of `old` with `new`.
fn replace_word(text: &str, old: &str, new: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let pat: Vec<char> = old.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let fits = chars[i..].starts_with(&pat)
            && (i == 0 || !word(chars[i - 1]))
            && chars.get(i + pat.len()).is_none_or(|c| !word(*c));
        if fits && !pat.is_empty() {
            out.push_str(new);
            i += pat.len();
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Ordered parameter set with dependency-aware evaluation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParameterTable {
    params: IndexMap<String, Parameter>,
}

impl ParameterTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn params_mut(&mut self) -> &mut IndexMap<String, Parameter> {
        &mut self.params
    }

    pub fn len(&self) -> usize {
        self.params.len()
    }

    pub fn is_empty(&self) -> bool {
        self.params.is_empty()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.params.contains_key(name)
    }

    pub fn get(&self, name: &str) -> Option<&Parameter> {
        self.params.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Parameter> {
        self.params.values()
    }

    pub fn names(&self) -> Vec<String> {
        self.params.keys().cloned().collect()
    }

    /// Add a parameter and re-evaluate.
    pub fn add(
        &mut self,
        name: &str,
        expression: &str,
        unit: &str,
        comment: &str,
    ) -> Result<(), ExprError> {
        if !is_identifier(name) {
            return Err(ExprError(format!("'{name}' is not a valid parameter name")));
        }
        if reserved(name) {
            return Err(ExprError(format!("'{name}' is a reserved name")));
        }
        if self.params.contains_key(name) {
            return Err(ExprError(format!("parameter '{name}' already exists")));
        }
        self.params.insert(
            name.to_owned(),
            Parameter::new(name, expression, unit, comment),
        );
        self.evaluate_all();
        Ok(())
    }

    /// Change one expression and re-evaluate. Unknown names are an error.
    pub fn set_expression(&mut self, name: &str, expression: &str) -> Result<(), ExprError> {
        let p = self
            .params
            .get_mut(name)
            .ok_or_else(|| ExprError(format!("no parameter '{name}'")))?;
        p.expression = expression.to_owned();
        self.evaluate_all();
        Ok(())
    }

    /// Change the unit and comment of a parameter. Unknown names are an error.
    pub fn set_meta(
        &mut self,
        name: &str,
        unit: Option<&str>,
        comment: Option<&str>,
    ) -> Result<(), ExprError> {
        let p = self
            .params
            .get_mut(name)
            .ok_or_else(|| ExprError(format!("no parameter '{name}'")))?;
        if let Some(u) = unit {
            p.unit = u.to_owned();
        }
        if let Some(c) = comment {
            p.comment = c.to_owned();
        }
        Ok(())
    }

    /// Rename a parameter and every expression that mentions it, keeping order.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), ExprError> {
        if old == new {
            return Ok(());
        }
        if !is_identifier(new) {
            return Err(ExprError(format!("'{new}' is not a valid parameter name")));
        }
        if self.params.contains_key(new) {
            return Err(ExprError(format!("parameter '{new}' already exists")));
        }
        if !self.params.contains_key(old) {
            return Err(ExprError(format!("no parameter '{old}'")));
        }
        let items: Vec<(String, Parameter)> =
            std::mem::take(&mut self.params).into_iter().collect();
        for (key, mut p) in items {
            if key == old {
                p.name = new.to_owned();
                self.params.insert(new.to_owned(), p);
            } else {
                p.expression = replace_word(&p.expression, old, new);
                self.params.insert(key, p);
            }
        }
        self.evaluate_all();
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.params.shift_remove(name);
        self.evaluate_all();
    }

    /// Parameters whose expressions refer to `name`.
    pub fn dependents(&self, name: &str) -> Vec<String> {
        self.params
            .values()
            .filter(|p| {
                expr::referenced_names(&p.expression)
                    .iter()
                    .any(|n| n == name)
            })
            .map(|p| p.name.clone())
            .collect()
    }

    /// Resolve every parameter, marking cycles and unknown references.
    pub fn evaluate_all(&mut self) {
        let (order, cyclic) = self.topological_order();
        let mut scope: HashMap<String, f64> = HashMap::new();
        for name in &order {
            let Some(p) = self.params.get_mut(name) else {
                continue;
            };
            if cyclic.contains(name) {
                p.error = "circular reference".to_owned();
                p.value = 0.0;
                continue;
            }
            match expr::evaluate_lists(&p.expression, &scope) {
                Ok(v) => {
                    p.value = v;
                    p.error.clear();
                }
                Err(e) => {
                    p.error = e.0;
                    p.value = 0.0;
                }
            }
            scope.insert(name.clone(), p.value);
        }
        for name in &cyclic {
            if let Some(p) = self.params.get_mut(name) {
                p.error = "circular reference".to_owned();
            }
        }
    }

    /// Depth-first order, dependencies first. Same traversal as the old app,
    /// so the same parameters are called circular.
    fn topological_order(&self) -> (Vec<String>, HashSet<String>) {
        fn visit(
            table: &IndexMap<String, Parameter>,
            name: &str,
            stack: &mut Vec<String>,
            state: &mut HashMap<String, u8>,
            order: &mut Vec<String>,
            cyclic: &mut HashSet<String>,
        ) {
            match state.get(name).copied().unwrap_or(0) {
                2 => return,
                1 => {
                    if let Some(at) = stack.iter().position(|s| s == name) {
                        cyclic.extend(stack[at..].iter().cloned());
                    }
                    return;
                }
                _ => {}
            }
            state.insert(name.to_owned(), 1);
            stack.push(name.to_owned());
            let deps = table
                .get(name)
                .map(|p| expr::referenced_names(&p.expression))
                .unwrap_or_default();
            for dep in deps {
                if table.contains_key(&dep) {
                    visit(table, &dep, stack, state, order, cyclic);
                }
            }
            stack.pop();
            state.insert(name.to_owned(), 2);
            order.push(name.to_owned());
        }

        let mut state = HashMap::new();
        let mut order = Vec::new();
        let mut cyclic = HashSet::new();
        for name in self.params.keys() {
            visit(
                &self.params,
                name,
                &mut Vec::new(),
                &mut state,
                &mut order,
                &mut cyclic,
            );
        }
        (order, cyclic)
    }

    /// Name to value, as used to evaluate feature expressions.
    pub fn scope(&self) -> HashMap<String, f64> {
        self.params
            .values()
            .map(|p| (p.name.clone(), p.value))
            .collect()
    }

    /// Evaluate an expression in this table's scope.
    pub fn eval(&self, expression: &str) -> Result<f64, ExprError> {
        expr::evaluate_lists(expression, &self.scope())
    }

    pub fn errors(&self) -> Vec<String> {
        self.params
            .values()
            .filter(|p| !p.error.is_empty())
            .map(|p| format!("{}: {}", p.name, p.error))
            .collect()
    }

    /// Load from the stored list. A repeated name keeps its first position
    /// and takes the later entry, like the old table did.
    pub fn from_json(list: &[Value]) -> Self {
        let mut table = Self::new();
        for entry in list {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let Some(name) = obj.get("name").and_then(Value::as_str) else {
                continue;
            };
            let mut p = Parameter::new(
                name,
                &obj.get("expression").map_or_else(|| "0".to_owned(), py_str),
                obj.get("unit").and_then(Value::as_str).unwrap_or("mm"),
                obj.get("comment").and_then(Value::as_str).unwrap_or(""),
            );
            for (k, v) in obj {
                if !matches!(k.as_str(), "name" | "expression" | "unit" | "comment") {
                    p.extra.insert(k.clone(), v.clone());
                }
            }
            table.params.insert(name.to_owned(), p);
        }
        table.evaluate_all();
        table
    }

    /// The stored form: known keys first in the old order, then any others.
    pub fn to_json(&self) -> Vec<Value> {
        self.params
            .values()
            .map(|p| {
                let mut m = Map::new();
                m.insert("name".into(), Value::String(p.name.clone()));
                m.insert("expression".into(), Value::String(p.expression.clone()));
                m.insert("unit".into(), Value::String(p.unit.clone()));
                m.insert("comment".into(), Value::String(p.comment.clone()));
                for (k, v) in &p.extra {
                    m.insert(k.clone(), v.clone());
                }
                Value::Object(m)
            })
            .collect()
    }
}

/// What `str()` gave for a stored JSON value in the old app, so an expression
/// saved as a bare number (12, 1.5) reads back as the same text.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Null => "None".to_owned(),
        Value::Number(n) => {
            let text = n.to_string();
            if text.contains(['.', 'e', 'E']) {
                n.as_f64().map_or(text, py_float_repr)
            } else {
                text
            }
        }
        other => other.to_string(),
    }
}

/// `repr(float)`: shortest digits that round-trip, exponent form outside 1e-4..1e16.
pub fn py_float_repr(x: f64) -> String {
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let sci = format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let neg = mantissa.starts_with('-');
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let sign = if neg { "-" } else { "" };
    if (-4..16).contains(&exp) {
        let point = exp + 1;
        if point <= 0 {
            format!("{sign}0.{}{digits}", "0".repeat((-point) as usize))
        } else if (point as usize) >= digits.len() {
            format!(
                "{sign}{digits}{}.0",
                "0".repeat(point as usize - digits.len())
            )
        } else {
            format!(
                "{sign}{}.{}",
                &digits[..point as usize],
                &digits[point as usize..]
            )
        }
    } else {
        let frac = if digits.len() > 1 {
            format!(".{}", &digits[1..])
        } else {
            String::new()
        };
        format!(
            "{sign}{}{frac}e{}{:02}",
            &digits[..1],
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn float_text_follows_the_old_repr() {
        for (x, want) in [
            (1.0, "1.0"),
            (1.5, "1.5"),
            (100.0, "100.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (12345.678, "12345.678"),
            (-0.5, "-0.5"),
            (1.2345678901234568e17, "1.2345678901234568e+17"),
            (0.0, "0.0"),
            (2.5e-7, "2.5e-07"),
        ] {
            assert_eq!(py_float_repr(x), want);
        }
    }

    #[test]
    fn stored_numbers_read_as_the_old_str() {
        let v: Value =
            serde_json::from_str(r#"[12, 1.5, 1e3, 1.0, true, false, null, "w/2"]"#).unwrap();
        let got: Vec<String> = v.as_array().unwrap().iter().map(py_str).collect();
        assert_eq!(
            got,
            ["12", "1.5", "1000.0", "1.0", "True", "False", "None", "w/2"]
        );
    }

    #[test]
    fn a_repeated_name_keeps_its_first_place_and_takes_the_later_entry() {
        let list = [
            json!({"name":"a","expression":"1"}),
            json!({"name":"b","expression":"2"}),
            json!({"name":"a","expression":"3"}),
        ];
        let t = ParameterTable::from_json(&list);
        assert_eq!(t.names(), ["a", "b"]);
        assert_eq!(t.get("a").unwrap().value, 3.0);
    }

    #[test]
    fn names_are_checked_and_renames_follow_the_references() {
        let mut t = ParameterTable::new();
        t.add("w", "10", "mm", "").unwrap();
        t.add("h", "w * 2 + wide", "mm", "").unwrap();
        t.add("wide", "1", "mm", "").unwrap();
        assert!(t.add("1x", "1", "mm", "").is_err());
        assert!(t.add("sin", "1", "mm", "").is_err());
        assert!(t.add("pi", "1", "mm", "").is_err());
        assert!(t.add("w", "1", "mm", "").is_err());
        assert_eq!(t.dependents("w"), ["h"]);
        t.rename("w", "width").unwrap();
        assert_eq!(
            t.get("h").unwrap().expression,
            "width * 2 + wide",
            "'wide' must not be touched"
        );
        assert_eq!(t.get("h").unwrap().value, 21.0);
        t.remove("width");
        assert!(t.get("h").unwrap().error.contains("not defined"));
    }
}
