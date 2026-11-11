#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F8, step 5): a sheet painted, against the Python reference.
//!
//! The old program painted a sheet with one routine handed a painter; here the painter was a
//! recorder, and what it was asked for is compared with the scene made here: every pen, brush,
//! line, rectangle, path, ellipse, polygon, fill and piece of text, in sheet millimetres, in the
//! order they are asked for. 11 drawings of the tote with every kind of dimension, balloons, parts
//! lists, title blocks, borders, sections with cut lines and hatching, details, stale and sick
//! things, and the on-screen extras.

mod common;

use common::{first_difference, root};
use indexmap::IndexMap;
use serde_json::{Value, json};
use sf_drawing::{
    Context, Drawing, Item, PaintOptions, State, cache_from_json, paint, sheet_dxf,
    state_from_cache,
};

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

/// The items of a sheet without the arrows of section cut lines: after the dashed cut line (long
/// dash, short gap, dot, short gap) come its arrows, lines and filled heads, up to the first word.
fn without_cut_arrows(items: impl Iterator<Item = Value>) -> Vec<Value> {
    let mut out = Vec::new();
    let mut after_cut_line = false;
    for i in items {
        let is_cut_line = i["t"] == "line" && i["pen"]["d"] == json!([10.0, 3.0, 2.0, 3.0]);
        if after_cut_line && (i["t"] == "polygon" || i["t"] == "line") {
            continue;
        }
        after_cut_line = is_cut_line;
        out.push(i);
    }
    out
}

#[test]
fn every_sheet_is_painted_as_the_python_app_painted_it() {
    let fx: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("oracle/paint.json"))
            .unwrap()
            // written on the machine the Python app ran on: its folder is not this one
            // (one text there is the path cut after 17 characters)
            .replace(
                "<root17>\\u2026",
                &format!(
                    "{}\\u2026",
                    root()
                        .to_str()
                        .unwrap()
                        .chars()
                        .take(17)
                        .collect::<String>()
                ),
            )
            .replace("/old/project", root().to_str().unwrap()),
    )
    .unwrap();
    let scenarios = fx.as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        11,
        "the fixture changed size: read why before changing this"
    );
    let ctx = Context {
        file_name: "Scenario.ddat".into(),
        today: "2026-10-10".into(),
    };
    let (mut wrong, mut items, mut kinds, mut dxf_files) =
        (Vec::new(), 0, std::collections::BTreeSet::new(), 0);
    for (name, sc) in scenarios {
        let here = root().display().to_string();
        let input = &replace(&sc["input"], PLACE, &here);
        let doc = Drawing::from_model(input["doc"].as_object().unwrap());
        let mut state: State = state_from_cache(&doc, &cache_from_json(&input["cache"]));
        for id in input["stale"].as_array().unwrap() {
            state.entry(id.as_i64().unwrap()).or_default().stale = true;
        }
        for (id, e) in input["errors"].as_object().unwrap() {
            state.entry(id.parse().unwrap()).or_default().error = e.as_str().unwrap().to_owned();
        }
        for (id, e) in input["list_errors"].as_object().unwrap() {
            state
                .lists
                .insert(id.parse().unwrap(), e.as_str().unwrap().to_owned());
        }
        let model: IndexMap<String, String> = sc["props"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect();
        for (sheet, recorded) in doc.sheets.iter().zip(sc["sheets"].as_array().unwrap()) {
            // the same sheet as DXF: byte for byte (a minus sign on a number that rounds to
            // nothing is not kept)
            let got = sheet_dxf(&doc, sheet, &state, &ctx, &model).file_text();
            let want = recorded["dxf"]
                .as_str()
                .unwrap()
                .replace("-0.000000\r\n", "0.000000\r\n");
            dxf_files += 1;
            if got != want {
                let i = got
                    .bytes()
                    .zip(want.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(got.len().min(want.len()));
                wrong.push(format!(
                    "{name}.sheet {} dxf: differs from byte {i} ({} against {}): {:?} vs {:?}",
                    sheet.id,
                    got.len(),
                    want.len(),
                    &got[i.saturating_sub(40)..(i + 40).min(got.len())],
                    &want[i.saturating_sub(40)..(i + 40).min(want.len())]
                ));
            }
            for variant in recorded["paints"].as_array().unwrap() {
                let o = &variant["opts"];
                let opts = PaintOptions {
                    with_paper: o["with_paper"].as_bool().unwrap_or(false),
                    selection: o["selection"]
                        .as_array()
                        .map_or(vec![], |a| a.iter().map(|x| x.as_i64().unwrap()).collect()),
                    on_screen: o["on_screen"].as_bool().unwrap_or(false),
                };
                let scene = paint(&doc, sheet, &state, &ctx, &model, &opts);
                // The arrows of a section's cut line are the one thing painted differently on
                // purpose: the Python app drew their heads at the line's ends pointing along the
                // line (a fault: arrows point across it, the way the section looks); here they
                // stand on short shafts across the line (checked in tests/drawing_fixes.rs). Both
                // sides are compared without them.
                let got: Vec<Value> = without_cut_arrows(scene.items.iter().map(Item::to_json));
                let want = without_cut_arrows(variant["items"].as_array().unwrap().iter().cloned());
                let at = format!("{name}.sheet {} {o}", sheet.id);
                items += want.len();
                if got.len() != want.len() {
                    // show where they part
                    let n = got
                        .iter()
                        .zip(&want)
                        .take_while(|(g, w)| first_difference(g, w, "", 1e-9).is_none())
                        .count();
                    wrong.push(format!(
                        "{at}: {} items, want {}; the first {n} agree; then {:?} vs {}",
                        got.len(),
                        want.len(),
                        got.get(n),
                        want.get(n).unwrap_or(&json!(null))
                    ));
                    continue;
                }
                for (i, (g, w)) in got.iter().zip(&want).enumerate() {
                    kinds.insert(w["t"].as_str().unwrap().to_owned());
                    if let Some(d) =
                        first_difference(&replace(g, "", ""), w, &format!("{at} item {i}"), 1e-9)
                    {
                        wrong.push(d);
                        break;
                    }
                }
            }
        }
    }
    assert!(dxf_files >= 15, "{dxf_files} DXF files");
    assert!(items > 2500, "{items} items");
    assert_eq!(kinds.len(), 8, "{kinds:?}");
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(15)].join("\n")
    );
}
