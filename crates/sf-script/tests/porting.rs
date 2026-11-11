#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The porting guide (`docs/PORTING-DLOGIC.md`): every example in it marked `rhai` runs, and
//! says what the guide says it says.

use sf_core::model::{DocKind, Document};
use sf_script::{Limits, RhaiHost, Rule, run_rule};

fn guide() -> String {
    let path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/PORTING-DLOGIC.md");
    std::fs::read_to_string(path).unwrap()
}

fn blocks(tag: &str) -> Vec<String> {
    let text = guide();
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        if l.trim_end() != format!("```{tag}") {
            continue;
        }
        let mut body = String::new();
        for l in lines.by_ref() {
            if l.starts_with("```") {
                break;
            }
            body.push_str(l);
            body.push('\n');
        }
        out.push(body);
    }
    out
}

fn part() -> Document {
    let mut doc = Document::new(DocKind::Part);
    doc.model = serde_json::json!({
        "units": "mm", "properties": {},
        "parameters": [
            {"name": "steps", "expression": "6", "unit": "mm", "comment": ""},
            {"name": "rise", "expression": "175", "unit": "mm", "comment": ""},
            {"name": "going", "expression": "250", "unit": "mm", "comment": ""},
            {"name": "width", "expression": "900", "unit": "mm", "comment": ""}],
        "features": [{"id": 1, "name": "Gusset", "type": "extrude", "suppressed": false}]
    })
    .as_object()
    .unwrap()
    .clone();
    doc
}

#[test]
fn every_rhai_example_in_the_guide_runs() {
    sf_kernel::init();
    let all = blocks("rhai");
    assert!(all.len() >= 3, "{} examples", all.len());
    for source in all {
        if source.contains("result(") {
            // a code feature, with the parameters of the part
            let params = sf_script::ReadParams::new([
                ("steps".to_owned(), 6.0),
                ("rise".to_owned(), 175.0),
                ("going".to_owned(), 250.0),
                ("width".to_owned(), 900.0),
            ]);
            let built = RhaiHost::new(Limits::code_feature())
                .build_solid_with(&source, &[], Some(&params))
                .unwrap_or_else(|e| panic!("{e}\n{source}"));
            assert!(built.solid.is_some(), "{source}");
        } else {
            let r = run_rule(
                &Rule::new(1, "Example", &source),
                &mut part(),
                Limits::rule(),
            );
            assert!(r.ok, "line {}: {}\n{source}", r.line, r.error);
        }
    }
}

#[test]
fn the_guide_s_stair_treads_are_the_old_stair_s() {
    sf_kernel::init();
    // six treads of 275 x 900 x 40, one rise apart
    let params = sf_script::ReadParams::new([
        ("steps".to_owned(), 6.0),
        ("rise".to_owned(), 175.0),
        ("going".to_owned(), 250.0),
        ("width".to_owned(), 900.0),
    ]);
    let code = blocks("rhai")
        .into_iter()
        .find(|b| b.contains("params.steps.to_int()"))
        .unwrap();
    let built = RhaiHost::new(Limits::code_feature())
        .build_solid_with(&code, &[], Some(&params))
        .unwrap();
    let v = built.solid.unwrap().volume().unwrap();
    assert!((v - 6.0 * 275.0 * 900.0 * 40.0).abs() < 1.0, "{v}");
    // and the function example gives the old numbers
    let pitch = blocks("rhai")
        .into_iter()
        .find(|b| b.contains("fn pitch"))
        .unwrap();
    let mut doc = part();
    let r = run_rule(&Rule::new(1, "Pitch", &pitch), &mut doc, Limits::rule());
    assert_eq!(r.output, "[175.0, 350.0, 525.0, 700.0]");
}
