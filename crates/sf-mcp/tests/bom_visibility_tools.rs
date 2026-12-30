#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bill of materials table and the components' visibility (wave 3, agent 3.3) as MCP tools:
//! listed with schemas and examples, the reads kept in the read-only server and the writes hidden
//! from it; an agent counts a list, writes it as CSV, hides, isolates and cuts an assembly
//! through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 9] = [
    "assembly_bom_table",
    "assembly_bom_export",
    "assembly_set_bom_type",
    "assembly_visibility",
    "assembly_hide",
    "assembly_isolate",
    "assembly_show_all",
    "assembly_transparency",
    "assembly_section",
];
const READS: [&str; 2] = ["assembly_bom_table", "assembly_visibility"];

#[test]
fn the_tools_are_listed_with_schemas_and_the_read_only_split() {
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
        if !READS.contains(&t) {
            assert!(
                spec["description"].as_str().unwrap().contains("Example: {"),
                "{name}"
            );
        }
    }
    let table = specs
        .iter()
        .find(|s| s["name"] == "assembly.bom_table")
        .unwrap();
    for f in [
        "view",
        "columns",
        "sort",
        "descending",
        "renumber",
        "csv",
        "separator",
    ] {
        assert!(table["input_schema"]["properties"][f].is_object(), "{f}");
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
fn an_agent_counts_a_list_writes_it_and_hides_isolates_and_cuts() {
    let dir = scratch("bom-vis");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    c.ok(
        "part_property_set",
        json!({"key": "Supplier", "value": "Nordic; Steel"}),
    );
    c.ok("document_save", json!({"path": "block.sforge"}));
    c.ok("assembly_new", json!({}));
    for x in [0, 20, 40] {
        c.ok(
            "assembly_place",
            json!({"path": "block.sforge", "position": [x, 0, 0], "grounded": true}),
        );
    }
    // three of one block, 1000 mm3 each at 1 g/cm3
    let t = c.ok(
        "assembly_bom_table",
        json!({"view": "parts", "csv": true, "separator": ";"}),
    );
    assert_eq!(t["rows"][0]["total"], 3);
    assert!((t["rows"][0]["total_mass_g"].as_f64().unwrap() - 3.0).abs() < 1e-9);
    assert!(
        t["csv"].as_str().unwrap().contains("\"Nordic; Steel\""),
        "{t}"
    );
    let w = c.ok("assembly_bom_export", json!({"path": "blocks.csv"}));
    assert!(
        std::fs::read_to_string(w["path"].as_str().unwrap())
            .unwrap()
            .contains("block")
    );
    c.ok("assembly_isolate", json!({"components": ["block:2"]}));
    let v = c.ok("assembly_visibility", json!({}));
    assert_eq!(v["isolate"]["hidden"], json!(["block:1", "block:3"]));
    c.ok("assembly_show_all", json!({}));
    c.ok("assembly_hide", json!({"components": ["block:3"]}));
    c.ok(
        "assembly_transparency",
        json!({"components": ["block:1"], "opacity": 0.5}),
    );
    // x = 25 keeps all of the first block and half of the second; the third is hidden
    let s = c.ok("assembly_section", json!({"axis": "x", "position": 25}));
    let kept: Vec<f64> = s["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kept_volume"].as_f64().unwrap())
        .collect();
    assert_eq!(kept.len(), 2);
    assert!(
        (kept[0] - 1000.0).abs() < 1e-6 && (kept[1] - 500.0).abs() < 1e-6,
        "{kept:?}"
    );
    let e = c.err(
        "assembly_transparency",
        json!({"components": ["block:1"], "opacity": 3}),
    );
    assert!(e.to_string().contains("opacity"), "{e}");
    c.finish();
}
