#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The assembly commands of F13.8c as MCP tools: listed with schemas and examples, the reads kept
//! in the read-only server and the writes hidden from it; an agent changes the size of a bolt,
//! makes a design view and a position, and simplifies two blocks to their hull, through the real
//! server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 8] = [
    "assembly_standard_sizes",
    "assembly_resize_standard",
    "assembly_representation_list",
    "assembly_representation_create",
    "assembly_representation_set",
    "assembly_representation_activate",
    "assembly_representation_delete",
    "assembly_simplify",
];
const READS: [&str; 2] = ["assembly_standard_sizes", "assembly_representation_list"];

#[test]
fn the_new_commands_are_tools_with_schemas_and_the_read_only_split() {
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
        assert_eq!(spec["module"], json!("assembly"), "{name}");
        if !READS.contains(&t) && t != "assembly_representation_delete" {
            assert!(
                spec["description"].as_str().unwrap().contains("Example: {"),
                "{name}"
            );
        }
    }
    let resize = specs
        .iter()
        .find(|s| s["name"] == "assembly.resize_standard")
        .unwrap();
    for f in ["component", "size", "length", "kind"] {
        assert!(resize["input_schema"]["properties"][f].is_object(), "{f}");
    }
    // the path and the cam are kinds of assembly.constrain
    let constrain = specs
        .iter()
        .find(|s| s["name"] == "assembly.constrain")
        .unwrap();
    let kinds = serde_json::to_string(&constrain["input_schema"]).unwrap();
    for k in ["path", "cam"] {
        assert!(kinds.contains(&format!("\"{k}\"")), "{k}");
    }
    c.finish();
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in TOOLS {
        assert_eq!(
            names.contains(&t.to_owned()),
            READS.contains(&t),
            "{t} in the read-only server"
        );
    }
    r.finish();
}

#[test]
fn an_agent_resizes_a_bolt_makes_representations_and_simplifies() {
    let dir = scratch("asm-reps");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    c.ok("document_save", json!({"path": "block.sforge"}));
    c.ok(
        "catalog_make",
        json!({"kind": "iso4017", "size": "M6", "length": 30, "path": "ISO 4017 M6x30.sforge"}),
    );
    c.ok("assembly_new", json!({}));
    c.ok("assembly_place", json!({"path": "block.sforge"}));
    c.ok(
        "assembly_place",
        json!({"path": "block.sforge", "position": [20, 0, 0], "grounded": true}),
    );
    c.ok(
        "assembly_place",
        json!({"path": "ISO 4017 M6x30.sforge", "position": [100, 0, 0], "grounded": true}),
    );
    let s = c.ok(
        "assembly_standard_sizes",
        json!({"component": "ISO 4017 M6x30:1"}),
    );
    assert_eq!(s["size"], "M6");
    let v = c.ok(
        "assembly_resize_standard",
        json!({"component": "ISO 4017 M6x30:1", "size": "M10"}),
    );
    assert_eq!(v["to"], "ISO 4017 M10x30");
    c.ok(
        "assembly_representation_create",
        json!({"kind": "design_view", "name": "Blocks"}),
    );
    c.ok(
        "assembly_representation_set",
        json!({"kind": "design_view", "name": "Blocks", "component": "ISO 4017 M10x30:1", "visible": false}),
    );
    let l = c.ok("assembly_representation_list", json!({}));
    assert_eq!(l["active"]["design_view"], "Blocks");
    // the two blocks, ten apart: their hull is 30 x 10 x 10
    let h = c.ok("assembly_simplify", json!({"mode": "hull"}));
    assert!((h["volume"].as_f64().unwrap() - 3000.0).abs() < 1e-6, "{h}");
    // a block follows the far block's front edge half way along
    let p = c.ok(
        "assembly_constrain",
        json!({"kind": "path", "offset": 0.5,
               "a": {"occurrence": "block:2", "edge": {"near": [5, 0, 10]}},
               "b": {"occurrence": "block:1", "edge": {"near": [0, 0, 5]}}}),
    );
    assert_eq!(p["name"], "Path:1", "{p}");
    let e = c.err(
        "assembly_constrain",
        json!({"kind": "path", "offset": 2,
               "a": {"occurrence": "block:2", "edge": {"near": [5, 0, 10]}},
               "b": {"occurrence": "block:1", "edge": {"near": [0, 0, 5]}}}),
    );
    assert!(e.to_string().contains("from 0"), "{e}");
    let e = c.err(
        "assembly_simplify",
        json!({"mode": "shell", "hole_limit": -2}),
    );
    assert!(e.to_string().contains("hole_limit"), "{e}");
    c.finish();
}
