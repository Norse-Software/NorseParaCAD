#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The assembly commands of F13.8b as MCP tools: listed with schemas and examples, the read kept
//! in the read-only server and the writes hidden from it, and an agent makes a distance, drives
//! it into the plate with collision detection and a gear, through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 4] = [
    "assembly_drive",
    "assembly_contact_set",
    "assembly_conflicts",
    "assembly_flexible",
];

#[test]
fn the_new_assembly_commands_are_tools_with_schemas_and_the_read_only_split() {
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
        assert_eq!(spec["module"], json!("assembly"));
    }
    let drive = specs
        .iter()
        .find(|s| s["name"] == "assembly.drive")
        .unwrap();
    for f in [
        "constraint",
        "joint",
        "parameter",
        "from",
        "to",
        "steps",
        "collision",
        "contact_set",
    ] {
        assert!(drive["input_schema"]["properties"][f].is_object(), "{f}");
    }
    let constrain = specs
        .iter()
        .find(|s| s["name"] == "assembly.constrain")
        .unwrap();
    for f in ["mid", "least", "most"] {
        assert!(
            constrain["input_schema"]["properties"][f].is_object(),
            "{f}"
        );
    }
    let kinds = serde_json::to_string(&constrain["input_schema"]).unwrap();
    for k in [
        "parallel",
        "perpendicular",
        "distance",
        "symmetric",
        "gear",
        "rack",
    ] {
        assert!(kinds.contains(&format!("\"{k}\"")), "{k}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in TOOLS {
        assert_eq!(
            names.contains(&t.to_owned()),
            t == "assembly_conflicts",
            "{t} in the read-only server"
        );
    }
    r.finish();
}

#[test]
fn an_agent_drives_a_block_into_the_plate_and_is_stopped_at_the_touch() {
    let dir = scratch("asm-drive");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    for (name, size) in [("plate", [20, 20, 10]), ("block", [10, 10, 10])] {
        c.ok("part_new", json!({}));
        c.ok(
            "feature_add_primitive",
            json!({"kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        c.ok("document_save", json!({"path": format!("{name}.sforge")}));
    }
    c.ok("assembly_new", json!({}));
    c.ok("assembly_place", json!({"path": "plate.sforge"}));
    c.ok(
        "assembly_place",
        json!({"path": "block.sforge", "position": [40, 0, 0]}),
    );
    c.ok(
        "assembly_constrain",
        json!({"kind": "distance", "offset": 20, "name": "Gap",
               "a": {"occurrence": "plate:1", "face": {"where": {"facing": "right"}}},
               "b": {"occurrence": "block:1", "face": {"where": {"facing": "left"}}}}),
    );
    // 20 to -10 in steps of 2: the block touches at 0 and is 2 x 10 x 10 into the plate at -2
    let v = c.ok(
        "assembly_drive",
        json!({"constraint": "Gap", "to": -10, "steps": 15, "collision": true}),
    );
    assert!((v["reached"].as_f64().unwrap()).abs() < 1e-9, "{v}");
    assert!(
        (v["stopped"]["value"].as_f64().unwrap() + 2.0).abs() < 1e-9,
        "{v}"
    );
    assert!(
        (v["stopped"]["volume"].as_f64().unwrap() - 200.0).abs() < 1e-6,
        "{v}"
    );
    let f = c.ok("assembly_conflicts", json!({}));
    assert_eq!(f["ok"], true);
    c.finish();
}
