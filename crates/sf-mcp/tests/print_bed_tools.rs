#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bed profiles as MCP tools (the same four commands the Print window gives): listed with
//! schemas, the read-only server keeps only the list, and an agent saves, uses and deletes
//! beds through the real server. The settings folder is a scratch folder for the program.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 4] = [
    "print_bed_list",
    "print_bed_save",
    "print_bed_delete",
    "print_bed_use",
];

#[test]
fn the_bed_commands_are_tools_and_a_read_only_server_only_lists() {
    let cfg = scratch("bed-cfg-ro");
    let mut c = Client::start_env(&[], &[("SF_CONFIG_DIR", cfg.to_str().unwrap())]);
    let names = c.tool_names();
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(spec["description"].as_str().unwrap().contains("Example: {"));
        assert_eq!(spec["module"], json!("print"));
    }
    let kind = |n: &str| {
        specs.iter().find(|s| s["name"] == json!(n)).unwrap()["kind"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(kind("print.bed_list"), "read");
    assert_eq!(kind("print.bed_use"), "write");
    assert_eq!(kind("print.bed_save"), "session");
    c.finish();
    let mut c = Client::start_env(
        &["--read-only"],
        &[("SF_CONFIG_DIR", cfg.to_str().unwrap())],
    );
    let names = c.tool_names();
    assert!(names.contains(&"print_bed_list".to_owned()));
    for t in &TOOLS[1..] {
        assert!(!names.contains(&(*t).to_owned()), "{t}");
    }
    c.finish();
}

#[test]
fn an_agent_saves_uses_and_deletes_beds_and_the_file_is_in_the_settings_folder() {
    let cfg = scratch("bed-cfg");
    let dir = scratch("bed-proj");
    let mut c = Client::start_env(
        &["--project", dir.to_str().unwrap()],
        &[("SF_CONFIG_DIR", cfg.to_str().unwrap())],
    );
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    let l = c.ok("print_bed_list", json!({}));
    assert!(
        l["starters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Bambu Lab A2L" && p["width"] == json!(330.0))
    );
    c.ok(
        "print_bed_save",
        json!({"name": "Shed", "width": 210, "depth": 200, "height": 180, "shape": "round", "front": "west"}),
    );
    let u = c.ok("print_bed_use", json!({"name": "Shed"}));
    assert_eq!(u["plate"]["width"], json!(210.0));
    assert_eq!(u["plate"]["shape"], json!("round"));
    assert_eq!(u["plate"]["front"], json!("west"));
    // the recipe in the document, and the file next to the settings
    let g = c.ok("print_get", json!({}));
    assert_eq!(g["plate"]["front"], json!("west"));
    assert!(cfg.join("print-beds.json").exists());
    let l = c.ok("print_bed_list", json!({}));
    assert_eq!(l["last_used"][0]["name"], json!("Shed"));
    // saved with the part and opened again, the shape and front are kept
    c.ok("document_save", json!({"path": "part.sforge"}));
    c.ok("document_open", json!({"path": "part.sforge"}));
    assert_eq!(
        c.ok("print_get", json!({}))["plate"]["front"],
        json!("west")
    );
    c.ok("print_bed_delete", json!({"name": "Shed"}));
    assert!(
        c.ok("print_bed_list", json!({}))["saved"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        c.err("print_bed_delete", json!({"name": "Shed"}))
            .to_string()
            .contains("unknown_bed")
    );
    c.finish();
}
