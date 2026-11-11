#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A rule in Rhai does to a part what the same rule in Python did in the old program: the same
//! parameters and values, features, properties, material, sketch dimensions, the same list of
//! what it changed, the same log, and the same line where it failed. And the events (a rebuild,
//! opening, saving) run the same rules, once, in the same order. Cases are in
//! `oracle/rules.json`, made by `oracle/export_rules.py` with the old program.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::model::{DocKind, Document};
use sf_script::{Event, FormMode, Limits, Rule, RuleResult, RuleSet, run_rule_with};

fn fixture() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/rules.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn part(model: &Value) -> Document {
    document("part", model)
}

fn document(kind: &str, model: &Value) -> Document {
    let kind = match kind {
        "assembly" => DocKind::Assembly,
        "drawing" => DocKind::Drawing,
        "cam" => DocKind::Cam,
        _ => DocKind::Part,
    };
    let mut doc = Document::new(kind);
    doc.model = model.as_object().unwrap().clone();
    doc.units = model["units"].as_str().unwrap_or("mm").to_owned();
    doc
}

fn parameters_of(doc: &Document) -> Vec<Value> {
    doc.parameters()
        .iter()
        .map(|p| {
            json!({"name": p.name, "expression": p.expression, "unit": p.unit,
                   "comment": p.comment, "value": p.value})
        })
        .collect()
}

/// The same facts about a document that the old program's exporter wrote down.
fn state(doc: &Document) -> Value {
    match doc.kind {
        DocKind::Assembly => {
            let components: Vec<Value> = sf_assembly::Assembly::from_model(&doc.model)
                .occurrences
                .iter()
                .map(|o| o.to_json())
                .map(|o| {
                    json!({"name": o["name"], "position": o["placement"]["position"],
                           "rotation": o["placement"]["rotation"], "grounded": o["grounded"],
                           "suppressed": o["suppressed"], "visible": o["visible"],
                           "grounded_placement": o.get("grounded_placement").cloned().unwrap_or(Value::Null)})
                })
                .collect();
            return json!({
                "parameters": parameters_of(doc), "components": components,
                "properties": doc.model.get("properties").cloned().unwrap_or(json!({})),
                "material": doc.model.get("material").cloned().unwrap_or(json!("Generic")),
                "appearance": doc.model.get("appearance").cloned().unwrap_or(json!("")),
                "density": doc.model.get("density").cloned().unwrap_or(Value::Null),
            });
        }
        DocKind::Drawing | DocKind::Cam => {
            return json!({"parameters": parameters_of(doc),
                          "properties": doc.model.get("properties").cloned().unwrap_or(json!({}))});
        }
        _ => {}
    }
    let parameters = parameters_of(doc);
    let features = doc.model["features"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut dims = Vec::new();
    for f in &features {
        if let Some(cs) = f["sketch"]["constraints"].as_array() {
            for c in cs {
                if c["name"].as_str().is_some_and(|n| !n.is_empty()) {
                    dims.push(json!({"feature": f["name"], "name": c["name"],
                                     "expression": c["expression"].as_str().unwrap_or(""),
                                     "value": c["value"].as_f64().unwrap_or(0.0)}));
                }
            }
        }
    }
    json!({
        "parameters": parameters,
        "features": features.iter().map(|f| json!({"name": f["name"], "suppressed": f["suppressed"].as_bool().unwrap_or(false)})).collect::<Vec<_>>(),
        "properties": doc.model.get("properties").cloned().unwrap_or(json!({})),
        "material": doc.model.get("material").cloned().unwrap_or(json!("Generic")),
        "appearance": doc.model.get("appearance").cloned().unwrap_or(json!("")),
        "density": doc.model.get("density").cloned().unwrap_or(Value::Null),
        "dims": dims,
    })
}

/// Equal, with numbers compared as the numbers they are and objects without their order.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            // a rotation worked out by the old program's linear algebra library may differ from
            // ours in the last digits
            x.to_bits() == y.to_bits() || (x == y) || (x - y).abs() <= 1e-12
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn limits() -> Limits {
    Limits::rule()
}

#[test]
fn every_rule_does_what_the_old_programs_rule_did() {
    let f = fixture();
    let mut checked = 0;
    for c in f["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let want = &c["python_result"];
        let mut doc = document(c["kind"].as_str().unwrap_or("part"), &c["model"]);
        let rule = Rule::new(1, name, c["rhai"].as_str().unwrap());
        let forms = match c.get("answers") {
            Some(a) => FormMode::Answers(a.as_object().unwrap().clone()),
            None => FormMode::Headless,
        };
        let got: RuleResult = run_rule_with(&rule, &mut doc, limits(), forms);

        assert_eq!(
            got.ok,
            want["ok"].as_bool().unwrap(),
            "{name}: ok; {}",
            got.error
        );
        if !got.ok {
            assert_eq!(
                got.line as i64,
                want["line"].as_i64().unwrap(),
                "{name}: line; {}",
                got.error
            );
            assert!(!got.error.is_empty(), "{name}: no message");
        }
        assert_eq!(got.output, want["output"].as_str().unwrap(), "{name}: log");
        let changed: Vec<&str> = want["changed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        if c.get("answers").is_some() {
            // what a window sets is noted here when it happens and by the old program's
            // exporter after the rule's own: the same things, in another order
            let (mut a, mut b) = (got.changed.clone(), changed.clone());
            a.sort();
            b.sort();
            assert_eq!(a, b, "{name}: changed");
        } else {
            assert_eq!(got.changed, changed, "{name}: changed");
        }
        let (a, b) = (state(&doc), want["state"].clone());
        assert!(
            same(&a, &b),
            "{name}: the document differs\nrust:   {a}\npython: {b}"
        );
        checked += 1;
    }
    assert!(checked >= 61, "{checked}");
}

fn rule_set(spec: &Value) -> RuleSet {
    let mut set = RuleSet::default();
    for r in spec.as_array().unwrap() {
        let rule = set.add(r["name"].as_str().unwrap(), r["rhai"].as_str().unwrap());
        // a rule made here runs on a rebuild unless it says it does not, as in the old program
        for (key, field) in [
            ("enabled", 0),
            ("on_rebuild", 1),
            ("on_open", 2),
            ("before_save", 3),
        ] {
            if let Some(v) = r.get(key).and_then(Value::as_bool) {
                match field {
                    0 => rule.enabled = v,
                    1 => rule.on_rebuild = v,
                    2 => rule.on_open = v,
                    _ => rule.before_save = v,
                }
            }
        }
        if let Some(w) = r.get("watch").and_then(Value::as_array) {
            rule.watch = w.iter().map(|x| x.as_str().unwrap().to_owned()).collect();
        }
    }
    set
}

#[test]
fn events_run_the_rules_the_old_program_ran() {
    let f = fixture();
    for ev in f["events"].as_array().unwrap() {
        let name = ev["name"].as_str().unwrap();
        let mut doc = part(&ev["model"]);
        let mut set = rule_set(&ev["rules"]);
        let mut trusted = true;
        let want = &ev["python_result"]["log"];
        for (i, step) in ev["steps"].as_array().unwrap().iter().enumerate() {
            let wanted = &want[i];
            if let Some(sets) = step.get("set") {
                let mut table = doc.parameters();
                for (k, v) in sets.as_object().unwrap() {
                    table.set_expression(k, v.as_str().unwrap()).unwrap();
                }
                doc.set_parameters(&table);
            } else if let Some(u) = step.get("untrusted") {
                trusted = !u.as_bool().unwrap();
            } else {
                let event = match step["event"].as_str().unwrap() {
                    "on_rebuild" => Event::Rebuild,
                    "on_open" => Event::Open,
                    _ => Event::BeforeSave,
                };
                let ran = set.run_event(&mut doc, event, trusted, limits());
                let got: Vec<Value> = ran
                    .iter()
                    .map(|r| json!({"rule": r.rule, "ok": r.ok, "changed": r.changed, "output": r.output}))
                    .collect();
                assert!(
                    same(&Value::Array(got.clone()), &wanted["ran"]),
                    "{name}, step {i} ({step}):\nrust:   {}\npython: {}",
                    Value::Array(got),
                    wanted["ran"]
                );
            }
        }
        let (a, b) = (state(&doc), ev["python_result"]["state"].clone());
        assert!(
            same(&a, &b),
            "{name}: the document differs\nrust:   {a}\npython: {b}"
        );
    }
}
