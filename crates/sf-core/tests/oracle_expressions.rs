//! Differential test (F1): the Rust evaluator against the Python reference.
//!
//! `oracle/expressions.json` holds 210 expressions with the value or error the
//! old evaluator gave, and 17 parameter tables with the values and errors it
//! gave after evaluating them. Every one must agree here. Fixtures are never
//! edited to make a test pass.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;
use sf_core::expr;
use sf_core::params::ParameterTable;

fn fixture() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../oracle/expressions.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read fixture"))
        .expect("parse fixture")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

/// Messages that come from Python's own runtime rather than the old checker.
/// Only the fact that it is an error is compared for these.
fn python_internal(message: &str) -> bool {
    message.starts_with("math.")
        || message.starts_with("unsupported operand")
        || message.starts_with("abs()")
        || message.starts_with("<lambda>")
}

#[test]
fn expressions_match_the_python_reference() {
    let fx = fixture();
    let scope: HashMap<String, f64> = fx["scope"]
        .as_object()
        .expect("scope")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_f64().expect("number")))
        .collect();
    let mut wrong = Vec::new();
    let cases = fx["cases"].as_array().expect("cases");
    for case in cases {
        let text = case["expression"].as_str().expect("expression");
        let got = expr::evaluate(text, &scope);
        if let Some(want) = case.get("value") {
            let want = want.as_f64().expect("value");
            match got {
                Ok(v) if close(v, want) => {}
                other => wrong.push(format!("{text:?}: want {want}, got {other:?}")),
            }
        } else {
            let want = case["error"].as_str().expect("error");
            match got {
                Err(e) if e.0 == want || python_internal(want) => {}
                other => wrong.push(format!("{text:?}: want error {want:?}, got {other:?}")),
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

#[test]
fn parameter_tables_match_the_python_reference() {
    let fx = fixture();
    let mut wrong = Vec::new();
    for (name, table) in fx["tables"].as_object().expect("tables") {
        let rows: Vec<Value> = table["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|r| serde_json::json!({"name": r[0], "expression": r[1]}))
            .collect();
        let got = ParameterTable::from_json(&rows);
        let want = table["result"].as_array().expect("result");
        if got.len() != want.len() {
            wrong.push(format!(
                "{name}: {} parameters, want {}",
                got.len(),
                want.len()
            ));
            continue;
        }
        for (g, w) in got.iter().zip(want) {
            let (wn, wv, we) = (
                w["name"].as_str().unwrap(),
                w["value"].as_f64().unwrap(),
                w["error"].as_str().unwrap(),
            );
            if g.name != wn || !close(g.value, wv) || g.error != we {
                wrong.push(format!(
                    "{name}.{wn}: got {} = {} [{}], want {wv} [{we}]",
                    g.name, g.value, g.error
                ));
            }
        }
        for (pname, refs) in table["references"].as_object().expect("references") {
            let want: Vec<&str> = refs
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let expression = got
                .get(pname)
                .map(|p| p.expression.clone())
                .unwrap_or_default();
            if expr::referenced_names(&expression) != want {
                wrong.push(format!(
                    "{name}.{pname}: references {:?}, want {want:?}",
                    expr::referenced_names(&expression)
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
