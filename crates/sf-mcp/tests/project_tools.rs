#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Projects as MCP tools: listed, kept from the read-only server where they write a file, and
//! used through the real server (make, name folders, open a document inside the folder, recent).

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn the_project_tools_are_listed_and_the_read_only_server_keeps_back_those_that_write() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in [
        "project_new",
        "project_open",
        "project_close",
        "project_info",
        "project_set",
        "project_recent",
    ] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    for t in ["project_new", "project_set"] {
        let e = r.err(t, json!({}));
        assert_eq!(e["code"], "read_only", "{t}: {e}");
    }
    assert_eq!(r.ok("project_info", json!({}))["open"], false);
    r.finish();
}

#[test]
fn an_agent_makes_a_project_and_opening_a_part_inside_it_opens_the_project() {
    let dir = scratch("project-tools");
    let cfg = dir.join("cfg");
    let mut c = Client::start_env(
        &["--project", dir.to_str().unwrap()],
        &[("SF_CONFIG_DIR", cfg.to_str().unwrap())],
    );
    std::fs::create_dir_all(dir.join("shop/lib")).unwrap();
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"a": 4.0, "b": 5.0, "c": 6.0}),
    );
    c.ok("document_save", json!({"path": "shop/lib/block"}));
    let made = c.ok(
        "project_new",
        json!({"folder": "shop", "name": "Shop", "libraries": ["lib"], "default_material": "Oak"}),
    );
    assert_eq!(made["libraries"][0]["files"], json!(["block.sforge"]));
    c.ok("project_close", json!({}));
    assert_eq!(c.ok("project_info", json!({}))["open"], false);
    let opened = c.ok("document_open", json!({"path": "shop/lib/block.sforge"}));
    assert_eq!(
        opened["project"],
        dir.join("shop/Shop.npcproject").display().to_string()
    );
    let info = c.ok("project_info", json!({}));
    assert_eq!(
        (info["name"].clone(), info["default_material"].clone()),
        (json!("Shop"), json!("Oak"))
    );
    // the recent list sits in the settings folder of this run
    let recent = c.ok("project_recent", json!({}));
    assert_eq!(recent["recent"][0]["name"], "Shop");
    assert!(cfg.join("recent-projects.json").is_file());
    c.finish();
}
