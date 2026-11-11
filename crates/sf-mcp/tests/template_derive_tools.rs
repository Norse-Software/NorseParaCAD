#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Feature templates and derived parts as MCP tools: listed with their schemas and examples, and
//! used through the real server. A 40 x 20 x 10 block saved as a template is inserted into a new
//! part twice (30 x 10 x 5 is 1500, 12 x 10 x 7 is 840); a 40 x 30 x 20 box file derived at one
//! half has the volume 3000 and, mirrored across YZ, stands on the minus side of x.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};

const TOOLS: &[&str] = &[
    "feature_template_save",
    "feature_template_list",
    "feature_template_insert",
    "feature_template_delete",
    "part_derive",
    "part_derive_refresh",
];

fn volumes(c: &mut Client) -> Vec<f64> {
    let mut v: Vec<f64> = c.ok("part_measure", json!({}))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect();
    v.sort_by(f64::total_cmp);
    v
}

#[test]
fn the_tools_are_listed_with_examples_and_the_writing_ones_are_hidden_from_the_read_only_server() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&(*t).to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    for cmd in [
        "feature.template_save",
        "feature.template_insert",
        "part.derive",
    ] {
        let spec = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == cmd)
            .unwrap_or_else(|| panic!("{cmd}"))
            .clone();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{cmd}"
        );
        assert!(spec["input_schema"].is_object(), "{cmd}");
    }
    let schema = serde_json::to_string(
        &listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "part.derive")
            .unwrap()["input_schema"],
    )
    .unwrap();
    for k in [
        "source",
        "scale",
        "mirror",
        "auto_refresh",
        "include_parameters",
    ] {
        assert!(schema.contains(&format!("\"{k}\"")), "{k}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(names.contains(&"feature_template_list".to_owned()));
    for t in [
        "feature_template_insert",
        "part_derive",
        "part_derive_refresh",
    ] {
        assert!(!names.contains(&(*t).to_owned()), "{t}");
    }
    r.finish();
}

#[test]
fn an_agent_saves_a_block_as_a_template_and_inserts_it_twice() {
    let dir = scratch("templates");
    let lib = dir.join("library");
    let lib = lib.to_str().unwrap();
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    for (n, v) in [("w", 40), ("d", 20), ("h", 10)] {
        c.ok("param_set", json!({"name": n, "expression": v}));
    }
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    let rect = c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    );
    let pts: Vec<u64> = rect["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap())
        .collect();
    let origin = c.ok("sketch_info", json!({"sketch": sk}))["points"][0]["id"]
        .as_u64()
        .unwrap();
    for k in [
        json!({"kind": "coincident", "points": [pts[0], origin]}),
        json!({"kind": "distance_x", "points": [pts[0], pts[1]], "expression": "w"}),
        json!({"kind": "distance_y", "points": [pts[1], pts[2]], "expression": "d"}),
    ] {
        let mut a = k;
        a["sketch"] = json!(sk);
        c.ok("sketch_constrain", a);
    }
    c.ok(
        "feature_add_extrude",
        json!({"sketch_id": sk, "distance": "h", "operation": "new"}),
    );
    let saved = c.ok(
        "feature_template_save",
        json!({"features": ["Sketch", "Extrude"], "name": "Block", "folder": lib,
               "description": "w by d by h"}),
    );
    assert_eq!(saved["parameters"].as_array().unwrap().len(), 3, "{saved}");
    assert_eq!(saved["inputs"][0]["name"], json!("Sketch"));
    let listed = c.ok("feature_template_list", json!({"folder": lib}));
    assert_eq!(listed["templates"][0]["name"], json!("Block"), "{listed}");
    // a part of its own
    c.ok("part_new", json!({}));
    let a = c.ok(
        "feature_template_insert",
        json!({"template": "Block", "folder": lib, "values": {"w": 30, "d": 10, "h": 5},
               "inputs": {"Sketch": "XZ"}}),
    );
    assert_eq!(a["group"], json!("Block"), "{a}");
    let b = c.ok(
        "feature_template_insert",
        json!({"template": "Block", "folder": lib, "values": {"w": 12, "d": 10, "h": 7}}),
    );
    assert_eq!(b["group"], json!("Block2"), "{b}");
    let v = volumes(&mut c);
    assert!(
        (v[0] - 840.0).abs() < 1e-6 && (v[1] - 1500.0).abs() < 1e-6,
        "{v:?}"
    );
    c.ok("param_set", json!({"name": "Block_h", "expression": 8}));
    let v = volumes(&mut c);
    assert!(
        (v[0] - 840.0).abs() < 1e-6 && (v[1] - 2400.0).abs() < 1e-6,
        "{v:?}"
    );
    // undo the parameter, then the second insertion
    c.ok("session_undo", json!({}));
    c.ok("session_undo", json!({}));
    let v = volumes(&mut c);
    assert_eq!(v.len(), 1);
    assert!((v[0] - 1500.0).abs() < 1e-6, "{v:?}");
    let gone = c.ok(
        "feature_template_delete",
        json!({"name": "Block", "folder": lib}),
    );
    assert_eq!(gone["deleted"], json!("Block"));
    let listed = c.ok("feature_template_list", json!({"folder": lib}));
    assert!(listed["templates"].as_array().unwrap().is_empty());
    assert!(c.finish().success());
}

#[test]
fn an_agent_derives_a_part_scaled_and_mirrored_and_refreshes_it() {
    let dir = scratch("derive");
    let src = dir.join("box.sforge");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    c.ok(
        "document_save",
        json!({"path": src.to_str().unwrap(), "overwrite": true}),
    );
    c.ok("part_new", json!({}));
    let d: Value = c.ok(
        "part_derive",
        json!({"source": src.to_str().unwrap(), "scale": 0.5, "mirror": "YZ"}),
    );
    assert_eq!(d["built"], json!(true), "{d}");
    let m = c.ok("part_measure", json!({}));
    let b = &m["bodies"][0];
    assert!((b["volume"].as_f64().unwrap() - 3000.0).abs() < 1e-3, "{b}");
    assert!(
        (b["bbox"]["min"][0].as_f64().unwrap() + 20.0).abs() < 1e-4,
        "{b}"
    );
    assert!(b["bbox"]["max"][0].as_f64().unwrap().abs() < 1e-4, "{b}");
    // the source grows; refresh reads it
    c.ok("document_activate", json!({"doc": "doc1"}));
    c.ok("feature_update", json!({"feature": 1, "set": {"a": 50}}));
    c.ok(
        "document_save",
        json!({"doc": "doc1", "path": src.to_str().unwrap(), "overwrite": true}),
    );
    c.ok("document_activate", json!({"doc": "doc2"}));
    let r = c.ok("part_derive_refresh", json!({}));
    assert_eq!(r["refreshed"][0]["changed"], json!(true), "{r}");
    let m = c.ok("part_measure", json!({}));
    let v = m["bodies"][0]["volume"].as_f64().unwrap();
    assert!((v - 0.125 * 50.0 * 30.0 * 20.0).abs() < 1e-3, "{v}");
    assert!(c.finish().success());
}
