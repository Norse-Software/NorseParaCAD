#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Colour regions and the zero-gap interface (F16.7, F16.10g, F16.10h) as MCP tools: listed with
//! schemas and examples, hidden from the read-only server where they write, and an agent splits
//! a body by height, lists the parts, exports the 3MF and undoes a step through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 7] = [
    "print_region_add",
    "print_region_set",
    "print_region_stroke_add",
    "print_region_remove",
    "print_region_list",
    "print_region_interface",
    "print_region_preview",
];

#[test]
fn the_region_commands_are_tools_with_schemas_and_examples() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name}"
        );
        assert!(spec["input_schema"].is_object());
        assert_eq!(spec["module"], json!("print"));
    }
    let add = specs
        .iter()
        .find(|s| s["name"] == "print.region_add")
        .unwrap();
    assert!(add["input_schema"]["properties"]["faces"].is_object());
    assert!(add["input_schema"]["properties"]["mode"].is_object());
    assert!(add["input_schema"]["properties"]["stroke"].is_object());
    assert!(add["input_schema"]["properties"]["radius"].is_object());
    let stroke = specs
        .iter()
        .find(|s| s["name"] == "print.region_stroke_add")
        .unwrap();
    assert!(stroke["input_schema"]["properties"]["erase"].is_object());
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_keeps_only_the_region_tools_that_look() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in ["print_region_list", "print_region_preview"] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    for t in [
        "print_region_add",
        "print_region_set",
        "print_region_stroke_add",
        "print_region_remove",
        "print_region_interface",
    ] {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    c.finish();
}

#[test]
fn an_agent_colours_a_band_exports_it_and_undoes_it() {
    let dir = scratch("print-regions");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    let a = c.ok(
        "print_region_add",
        json!({"mode": "height", "from": 12, "to": 30, "slot": 2}),
    );
    assert_eq!(a["added"], json!(1));
    let l = c.ok("print_region_list", json!({}));
    assert!((l["regions"][0]["volume_mm3"].as_f64().unwrap() - 3600.0).abs() < 1e-6);
    let e = c.ok("print_export", json!({"path": "bands.3mf"}));
    assert_eq!(e["objects"].as_array().unwrap().len(), 2);
    assert_eq!(e["objects"][1]["slot"], json!(2));
    assert!(dir.join("bands.3mf").exists());
    c.ok("session_undo", json!({}));
    let l = c.ok("print_region_list", json!({}));
    assert!(l["regions"].as_array().unwrap().is_empty());
    c.finish();
}

#[test]
fn an_agent_paints_a_zone_with_the_brush_erases_part_of_it_and_exports_it() {
    let dir = scratch("print-brush");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 10}),
    );
    // a stroke along the top, radius 2, 1 mm deep: (2 r L + pi r^2) x depth
    let a = c.ok(
        "print_region_add",
        json!({"mode": "brush", "stroke": [[5, 10, 10], [15, 10, 10]], "radius": 2, "depth": 1, "slot": 2}),
    );
    assert_eq!(a["added"], json!(1));
    let cap = 2.0 * 2.0 * 10.0 + std::f64::consts::PI * 4.0;
    let v = a["regions"][0]["volume_mm3"].as_f64().unwrap();
    assert!((v - cap).abs() < 0.01, "{v}");
    let s = c.ok(
        "print_region_stroke_add",
        json!({"id": 1, "stroke": [[10, 10, 10]], "radius": 1, "erase": true}),
    );
    let v = s["regions"][0]["volume_mm3"].as_f64().unwrap();
    assert!((v - (cap - std::f64::consts::PI)).abs() < 0.01, "{v}");
    assert_eq!(s["stroked"], json!(1));
    let e = c.ok("print_export", json!({"path": "brush.3mf"}));
    assert_eq!(e["objects"].as_array().unwrap().len(), 2);
    assert_eq!(e["objects"][1]["slot"], json!(2));
    // each drag is one undo step
    c.ok("session_undo", json!({}));
    let l = c.ok("print_region_list", json!({}));
    let v = l["regions"][0]["volume_mm3"].as_f64().unwrap();
    assert!((v - cap).abs() < 0.01, "{v}");
    c.finish();
}
