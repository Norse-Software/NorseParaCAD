#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sheet-metal and parameter commands of this round as MCP tools: listed with schemas and
//! examples, the reads in the read-only server and the writes hidden from it, and an agent makes a
//! contour flange, a cut-out and a form, and drives a part from a multi-value parameter and a CSV,
//! through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const WRITES: [&str; 13] = [
    "feature_add_contour_flange",
    "feature_add_corner",
    "feature_add_sheet_cutout",
    "feature_add_sheet_form",
    "feature_convert_to_sheet_metal",
    "sheetmetal_style_set",
    "param_set_values",
    "param_select",
    "param_link",
    "param_import_csv",
    "param_refresh_links",
    "param_unlink",
    "part_property_set",
];
const READS: [&str; 3] = [
    "sheetmetal_form_library",
    "sheetmetal_style_list",
    "part_property_list",
];

#[test]
fn the_new_commands_are_tools_with_examples_and_the_read_only_split() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in WRITES.iter().chain(READS.iter()) {
        assert!(names.contains(&(*t).to_owned()), "{t} is not listed");
    }
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in WRITES.iter().chain(READS.iter()) {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: "),
            "{name}"
        );
    }
    let contour = specs
        .iter()
        .find(|s| s["name"] == "feature.add_contour_flange")
        .unwrap();
    for f in ["edge", "profile", "sketch_id", "relief"] {
        assert!(contour["input_schema"]["properties"][f].is_object(), "{f}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in WRITES {
        assert!(!names.contains(&t.to_owned()), "{t} must be hidden");
    }
    for t in READS {
        assert!(names.contains(&t.to_owned()), "{t} is a read");
    }
    r.finish();
}

#[test]
fn an_agent_folds_a_contour_flange_cuts_across_the_bend_and_stamps_a_dimple() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    c.ok(
        "sheetmetal_define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    c.ok(
        "feature_add_sheet_base",
        json!({"points": [[0, 0], [100, 0], [100, 50], [0, 50]]}),
    );
    let f = c.ok(
        "feature_add_contour_flange",
        json!({"edge": {"index": 0}, "profile": [[0, 0], [0, 20], [10, 20]]}),
    );
    let id = f["feature"].as_i64().unwrap();
    c.ok(
        "feature_add_sheet_cutout",
        json!({"flange": id, "s_start": 40, "width": 10, "y_start": -3, "length": 12}),
    );
    c.ok(
        "feature_add_sheet_form",
        json!({"kind": "dimple", "x": 50, "y": 30, "size": 12, "height": 2}),
    );
    let p = c.ok("sheetmetal_flat_pattern", json!({}));
    // plate + the contour's developed length (two bends of 90 degrees on r = 2, K = 0.4, legs 20 and 10)
    // less the 10 x 12 hole
    let developed = 2.0 * std::f64::consts::FRAC_PI_2 * 2.8 + 30.0;
    let want = 5000.0 + 100.0 * developed - 120.0;
    assert!((p["area"].as_f64().unwrap() - want).abs() < 1e-6, "{p}");
    assert_eq!(p["holes"].as_array().unwrap().len(), 1);
    assert_eq!(p["form_marks"].as_array().unwrap().len(), 1);
    c.finish();
}

#[test]
fn an_agent_drives_a_part_from_a_multi_value_parameter_and_a_spreadsheet() {
    let dir = scratch("sheet_param_tools");
    std::fs::write(
        dir.join("sizes.csv"),
        "name,value,unit,comment\nwidth,20,mm,\ndepth,10,mm,\n",
    )
    .unwrap();
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok("param_import_csv", json!({"path": "sizes.csv"}));
    c.ok(
        "param_set_values",
        json!({"name": "thickness", "values": [1, 1.5, 2], "selected": 0}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": "width", "b": "depth", "c": "thickness"}),
    );
    c.ok("param_select", json!({"name": "thickness", "value": 2}));
    let m = c.ok("part_measure", json!({}));
    assert!((m["bodies"][0]["volume"].as_f64().unwrap() - 400.0).abs() < 1e-6);
    c.ok(
        "part_property_set",
        json!({"key": "Supplier", "value": "Acme AS"}),
    );
    let l = c.ok("part_property_list", json!({}));
    assert_eq!(l["properties"][0]["value"], "Acme AS");
    c.finish();
}
