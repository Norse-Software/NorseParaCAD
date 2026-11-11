#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F9, step 5): the toolpath as DXF, from the rules.

mod common;

use common::root;
use serde_json::{Map, Value};
use sf_assembly::{Library, scope_of};
use sf_cam::{Cam, ToolpathReport, export_document, rebuild, toolpath_document};

fn nest(change: impl FnOnce(&mut Map<String, Value>)) -> ToolpathReport {
    sf_kernel::init();
    let text = std::fs::read_to_string(root().join("oracle/nests.json")).unwrap();
    let all: Value = serde_json::from_str(&text).unwrap();
    let mut model = all["the_example_nest"]["input"]
        .as_object()
        .unwrap()
        .clone();
    change(&mut model);
    let mut cam = Cam::from_model(&model);
    let base = root().join("oracle/examples/plywood-tote");
    rebuild(&mut cam, &scope_of(&model), &base, &mut Library::new())
        .report
        .toolpath
}

/// The layer of each entity in the file, in order.
fn layers(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let pairs: Vec<(&str, &str)> = lines.chunks(2).map(|c| (c[0].trim(), c[1])).collect();
    let at = pairs.iter().position(|p| *p == ("2", "ENTITIES")).unwrap();
    pairs[at..]
        .windows(2)
        .filter(|w| w[0].0 == "0" && w[1].0 == "8")
        .map(|w| w[1].1.to_owned())
        .collect()
}

#[test]
fn holes_are_cut_before_the_outline_that_frees_the_part() {
    let report = nest(|_| {});
    let doc = toolpath_document(&report).unwrap();
    let text = doc.render();
    assert_eq!(doc.layers().len(), 3);
    assert!(
        doc.layers().contains(&"CUT_INNER".to_owned())
            && doc.layers().contains(&"CUT_OUTER".to_owned())
    );
    // per part, every inner entity comes before the first outer one
    let cuts = report.cuts();
    let mut expected: Vec<&str> = Vec::new();
    let mut by_order = cuts.clone();
    by_order.sort_by_key(|c| c.order);
    for c in by_order {
        expected.extend(std::iter::repeat_n(
            if c.outer { "CUT_OUTER" } else { "CUT_INNER" },
            c.edges().len(),
        ));
    }
    let got = layers(&text);
    assert_eq!(got.len(), expected.len());
    assert_eq!(got.iter().map(String::as_str).collect::<Vec<_>>(), expected);
    assert!(got.iter().any(|l| l == "CUT_INNER") && got.iter().any(|l| l == "CUT_OUTER"));
    // within one part the holes come first: no hole follows its own part's outline
    let mut by_order = report.cuts();
    by_order.sort_by_key(|c| c.order);
    let mut freed: Vec<i64> = Vec::new();
    for c in by_order {
        assert!(
            c.outer || !freed.contains(&c.part_id),
            "a hole of part {} after its outline",
            c.part_id
        );
        if c.outer {
            freed.push(c.part_id);
        }
    }
}

#[test]
fn a_nest_with_a_cut_that_failed_is_refused_unless_forced() {
    let report = nest(|m| {
        m["sheet"]["width"] = "500".into();
    });
    assert!(!report.errors.is_empty() && !report.cuts().is_empty());
    let e = export_document(&report, false).unwrap_err();
    assert!(
        e.starts_with(&format!(
            "{} cut(s) could not be generated, so this nest is incomplete:\n\n  ",
            report.errors.len()
        )),
        "{e}"
    );
    // at most six reasons are given
    assert!(e.matches("\n  ").count() <= 7, "{e}");
    let forced = export_document(&report, true);
    assert_eq!(forced.is_ok(), !report.cuts().is_empty());
}

#[test]
fn a_sheet_with_nothing_cut_has_nothing_to_export() {
    let report = nest(|m| m["parts"] = Value::Array(vec![]));
    let want = "there is no toolpath to export - lay out at least one part that generates a cut";
    assert_eq!(export_document(&report, false).unwrap_err(), want);
    assert_eq!(export_document(&report, true).unwrap_err(), want);
    assert_eq!(
        toolpath_document(&report).unwrap_err(),
        "this toolpath produced no curves to export"
    );
}
