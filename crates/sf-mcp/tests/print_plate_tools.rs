#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Several plates as MCP tools (the same commands the Print tab uses): listed with schemas, the
//! read-only server keeps only the list, and an agent adds a plate, assigns a body and exports
//! each plate as its own file through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const WRITES: [&str; 4] = [
    "print_plate_add",
    "print_plate_remove",
    "print_plate_set",
    "print_assign",
];

#[test]
fn the_plate_commands_are_tools_and_a_read_only_server_only_lists() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let kind = |n: &str| {
        let s = specs.iter().find(|s| s["name"] == json!(n)).unwrap();
        assert!(s["description"].as_str().unwrap().contains("Example: {"));
        assert_eq!(s["module"], json!("print"));
        s["kind"].as_str().unwrap().to_owned()
    };
    assert_eq!(kind("print.plate_list"), "read");
    for t in WRITES {
        assert!(names.contains(&t.to_owned()), "{t}");
        assert_eq!(kind(&t.replacen('_', ".", 1)), "write");
    }
    assert!(names.contains(&"print_plate_list".to_owned()));
    c.finish();
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    assert!(names.contains(&"print_plate_list".to_owned()));
    for t in WRITES {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    c.finish();
}

#[test]
fn an_agent_splits_a_part_over_two_plates_and_exports_each() {
    let dir = scratch("plates-proj");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 10, "operation": "new", "body_name": "B", "origin": [100, 0, 0]}),
    );
    c.ok("print_plate_add", json!({"bed": {"width": 180}}));
    let a = c.ok("print_assign", json!({"body": "B", "plate": 2}));
    assert_eq!(a["plates"][1]["bodies"], json!(["B"]));
    let l = c.ok("print_plate_list", json!({}));
    assert_eq!(l["count"], json!(2));
    assert_eq!(l["plates"][1]["bed"]["width"], json!(180.0));
    let e = c.ok("print_export", json!({"path": "job", "all": true}));
    assert_eq!(e["files"].as_array().unwrap().len(), 2);
    assert!(dir.join("job-plate1.3mf").exists() && dir.join("job-plate2.3mf").exists());
    assert!(
        c.err("print_plate_remove", json!({"number": 2}))
            .to_string()
            .contains("plate_not_empty")
    );
    let ch = c.ok("print_check", json!({}));
    assert_eq!(ch["plates"].as_array().unwrap().len(), 2);
    c.finish();
}
