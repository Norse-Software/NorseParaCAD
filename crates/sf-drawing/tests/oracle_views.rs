#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F8, step 3): the views of a drawing, generated, against the Python reference.
//!
//! 34 drawings of the plywood tote's parts and assembly: every base view and custom direction;
//! projected views dragged to each side in first and third angle; auxiliary views; sections
//! (cut lines across four models, hatched or not, with hidden lines, at scale) and details
//! (circles on views and sections); views that cannot be drawn and say why; and the cache, stale
//! and force flows. For each step the report, each view's state, lines and direction, and the
//! hashes the drawing keeps.

mod common;

use common::{compare, first_difference, from_json, report_in_todays_words, root};
use serde_json::{Value, json};
use sf_drawing::{Drawing, Generator, cache_from_json, resolved_orientation, state_from_cache};

const PLACE: &str = "{root}";

fn replace(v: &Value, from: &str, to: &str) -> Value {
    match v {
        Value::String(s) => Value::String(s.replace(from, to)),
        Value::Array(a) => Value::Array(a.iter().map(|x| replace(x, from, to)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| (k.replace(from, to), replace(x, from, to)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn read() -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join("oracle/views.json")).unwrap())
        .unwrap()
}

fn facts(d: &Drawing, state: &sf_drawing::State) -> Value {
    let mut out = serde_json::Map::new();
    for sh in &d.sheets {
        for v in &sh.views {
            // The Python app gave a section and an auxiliary view the directions of their parent
            // (and so a detail of a section those of the section's parent), so a model point on
            // them was read with the wrong frame. Here they have their own (checked in
            // tests/drawing_fixes.rs); what is compared with the recording is the look it holds:
            // the first view up the chain that is a base or a projected view.
            let mut of = v;
            while matches!(
                of.kind.as_str(),
                "section" | "auxiliary" | "detail" | "broken_out"
            ) {
                match sh.view(of.parent) {
                    Some(parent) => of = parent,
                    None => break,
                }
            }
            let (dir, up) = resolved_orientation(d, sh, of);
            let s = state.get(&v.id).cloned().unwrap_or_default();
            out.insert(
                v.id.to_string(),
                json!({"error": s.error, "stale": s.stale, "look": [dir, up]}),
            );
        }
    }
    Value::Object(out)
}

#[test]
fn every_drawing_is_generated_as_the_python_app_generated_it() {
    sf_kernel::init();
    let fx = read();
    let scenarios = fx.as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        35,
        "the fixture changed size: read why before changing this"
    );
    let here = root().display().to_string();
    let folder = root().join("oracle/examples/plywood-tote");
    let mut generator = Generator::new();
    let (mut wrong, mut lines, mut errors, mut steps) = (Vec::new(), 0, 0, 0);
    for (name, sc) in scenarios {
        let mut input = replace(&sc["input"], PLACE, &here);
        let cache = input
            .as_object_mut()
            .unwrap()
            .remove("cache")
            .unwrap_or(json!({}));
        let mut doc = Drawing::from_model(input.as_object().unwrap());
        let mut state = state_from_cache(&doc, &cache_from_json(&json!({"views": cache})));
        // the ops are applied in order against the steps that recorded them
        steps += sc["ops"].as_array().unwrap().len();
        let mut recorded = sc["steps"].as_array().unwrap().iter();
        for op in sc["ops"].as_array().unwrap() {
            match op[0].as_str().unwrap() {
                "rebuild" => {
                    let step = recorded.next().unwrap();
                    let report =
                        generator.rebuild(&mut doc, &mut state, &folder, op[1].as_bool().unwrap());
                    let at = name.as_str();
                    let got = json!({"ok": report.ok, "generated": report.generated, "cached": report.cached,
                                     "stale": report.stale, "missing": report.missing, "errors": report.errors,
                                     "message": report.message()});
                    wrong.extend(first_difference(
                        &got,
                        &report_in_todays_words(&step["report"]),
                        &format!("{at}.report"),
                        1e-9,
                    ));
                    let mut want_views = step["views"].clone();
                    let mut want_state = serde_json::Map::new();
                    for (id, v) in want_views.as_object_mut().unwrap() {
                        want_state.insert(
                            id.clone(),
                            json!({"error": v["error"], "stale": v["stale"], "look": v["look"]}),
                        );
                        let got_p = state
                            .get(&id.parse::<i64>().unwrap())
                            .and_then(|s| s.projection.clone());
                        match (got_p, v["projection"].is_null()) {
                            (Some(p), false) => {
                                lines += p.lines.len();
                                wrong.extend(compare(
                                    &p,
                                    &from_json(&json!({"result": v["projection"]})),
                                    &format!("{at}.view {id}"),
                                ));
                            }
                            (None, true) => {}
                            (Some(_), true) => {
                                wrong.push(format!("{at}.view {id}: lines, want none"))
                            }
                            (None, false) => wrong.push(format!("{at}.view {id}: no lines")),
                        }
                        errors += usize::from(!v["error"].as_str().unwrap().is_empty());
                    }
                    wrong.extend(first_difference(
                        &facts(&doc, &state),
                        &Value::Object(want_state),
                        &format!("{at}.views"),
                        1e-9,
                    ));
                    let hashes = replace(
                        &json!(
                            doc.hashes
                                .iter()
                                .collect::<std::collections::BTreeMap<_, _>>()
                        ),
                        &here,
                        PLACE,
                    );
                    wrong.extend(first_difference(
                        &hashes,
                        &step["hashes"],
                        &format!("{at}.hashes"),
                        1e-9,
                    ));
                }
                "forget" => state.values_mut().for_each(|s| s.projection = None),
                "move" => {
                    let (id, x, y) = (
                        op[1].as_i64().unwrap(),
                        op[2].as_f64().unwrap(),
                        op[3].as_f64().unwrap(),
                    );
                    for sh in &mut doc.sheets {
                        for v in &mut sh.views {
                            if v.id == id {
                                v.x = x;
                                v.y = y;
                            }
                        }
                    }
                }
                other => panic!("{other}"),
            }
        }
    }
    assert!(
        lines > 3000 && errors >= 15 && steps >= 34,
        "{lines} lines, {errors} errors, {steps} steps"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(20)].join("\n")
    );
}
