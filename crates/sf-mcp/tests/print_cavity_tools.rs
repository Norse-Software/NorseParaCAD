#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The three experimental cavity switches (F16.10k) as MCP tools: listed with schemas and
//! examples, hidden from the read-only server (the list one is a read), and an agent cuts a
//! checkerboard into a box, reads the strength, exports the plate and undoes a step through the
//! real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 4] = [
    "print_cavity_add",
    "print_cavity_set",
    "print_cavity_remove",
    "print_cavity_list",
];

#[test]
fn the_cavity_commands_are_tools_with_schemas_and_examples() {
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
        assert_eq!(spec["module"], json!("print"));
        let kind = if t == "print_cavity_list" {
            "read"
        } else {
            "write"
        };
        assert_eq!(spec["kind"], kind, "{name}");
    }
    let add = specs
        .iter()
        .find(|s| s["name"] == "print.cavity_add")
        .unwrap();
    for f in [
        "type",
        "slit_width",
        "diameter",
        "depth",
        "side",
        "positions",
    ] {
        assert!(add["input_schema"]["properties"][f].is_object(), "{f}");
    }
    assert!(
        add["description"]
            .as_str()
            .unwrap()
            .contains("EXPERIMENTAL")
    );
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in TOOLS {
        assert_eq!(
            names.contains(&t.to_owned()),
            t == "print_cavity_list",
            "{t} in the read-only server"
        );
    }
    r.finish();
}

#[test]
fn an_agent_cuts_a_checkerboard_reads_the_strength_exports_and_undoes() {
    let dir = scratch("print-cavity");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10}),
    );
    c.ok("print_place", json!({"at": [100, 100]}));
    let r = c.ok("print_cavity_add", json!({"type": "checkerboard"}));
    let w = &r["worked_out"][0]["cavities"][0];
    assert_eq!(w["type"], json!("checkerboard"));
    assert_eq!(w["count"], json!(3));
    // 3 x 2 squares: h sw ((nx-1)(B-2w) + (ny-1)(A-2w) - crossings)
    let expect = 0.5 * 0.6 * (2.0 * 47.6 + 57.6 - 2.0 * 0.6);
    assert!(
        (w["removed_mm3"].as_f64().unwrap() - expect).abs() < 2e-4,
        "{w}"
    );
    let f = r["worked_out"][0]["strength"]["remaining_fraction"]
        .as_f64()
        .unwrap();
    assert!(f > 0.9 && f < 1.0, "{f}");
    let check = c.ok("print_check", json!({}));
    assert!(check["bodies"][0]["cavities"]["strength"].is_object());
    c.ok("print_export", json!({"path": "plate", "overwrite": true}));
    assert!(dir.join("plate.3mf").exists());
    c.ok("print_cavity_remove", json!({"type": "checkerboard"}));
    let l = c.ok("print_cavity_list", json!({}));
    assert!(l["cavities"].as_array().unwrap().is_empty());
    c.ok("session_undo", json!({}));
    let l = c.ok("print_cavity_list", json!({}));
    assert_eq!(l["cavities"].as_array().unwrap().len(), 1);
    assert!(c.finish().success());
}
