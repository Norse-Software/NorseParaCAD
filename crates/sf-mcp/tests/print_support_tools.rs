#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Supports (F16.4-F16.6) as MCP tools: listed with schemas and examples, hidden from the
//! read-only server where they write, and an agent gets the same supports through the real
//! server as the commands give in this process; it suggests, moves, exports and undoes a step.

mod common;

use std::rc::Rc;

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_core::session::Session;

const TOOLS: [&str; 6] = [
    "print_support_suggest",
    "print_support_add",
    "print_support_move",
    "print_support_set",
    "print_support_remove",
    "print_support_list",
];

#[test]
fn the_support_commands_are_tools_with_schemas_and_examples() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    assert_eq!(
        names
            .iter()
            .filter(|n| n.starts_with("print_support_"))
            .count(),
        TOOLS.len()
    );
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
        .find(|s| s["name"] == "print.support_add")
        .unwrap();
    for p in [
        "type",
        "at",
        "near",
        "gap",
        "length",
        "foot_diameter",
        "count",
    ] {
        assert!(add["input_schema"]["properties"][p].is_object(), "{p}");
    }
    let list = specs
        .iter()
        .find(|s| s["name"] == "print.support_list")
        .unwrap();
    assert_eq!(list["kind"], json!("read"));
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_keeps_only_the_support_list() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    assert!(names.contains(&"print_support_list".to_owned()));
    for t in &TOOLS[..5] {
        assert!(!names.contains(&(*t).to_owned()), "{t}");
    }
    c.finish();
}

/// The steps of the agent below, as (command, arguments).
fn steps() -> Vec<(&'static str, Value)> {
    vec![
        ("part.new", json!({})),
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
        ),
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
        ),
        ("print.place", json!({"at": [100, 100]})),
        ("print.support_suggest", json!({})),
        (
            "print.support_add",
            json!({"type": "thumbtack", "at": [112, 100], "gap": 0.18}),
        ),
    ]
}

#[test]
fn an_agent_gets_the_same_supports_as_the_commands_and_exports_them() {
    // in this process, with the same registry the server has
    let r = Rc::new(sf_mcp::build_registry());
    let mut s = Session::new();
    s.project_dir = Some(scratch("support-here"));
    s.attach_registry(Rc::clone(&r));
    for (name, args) in steps() {
        let v = r.call(&mut s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
    }
    let here = r.call(&mut s, "print.support_list", json!({})).0["result"].clone();

    let dir = scratch("support");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    for (name, args) in steps() {
        c.ok(&name.replacen('.', "_", 1), args);
    }
    let there = c.ok("print_support_list", json!({}));
    assert_eq!(there["supports"], here["supports"]);
    let list = there["supports"].as_array().unwrap();
    assert!(list.len() >= 3, "{there}");
    let tack = list.last().unwrap();
    assert_eq!(tack["type"], json!("thumbtack"));
    assert!(
        (tack["top"].as_f64().unwrap() - 19.82).abs() < 1e-9,
        "{tack}"
    );
    // moved by the agent, then undone
    let id = tack["id"].as_u64().unwrap();
    let m = c.ok("print_support_move", json!({"id": id, "by": [2, 0]}));
    assert_eq!(m["supports"][0]["at"], json!([114.0, 100.0]));
    c.ok("session_undo", json!({}));
    let back = c.ok("print_support_list", json!({}));
    assert_eq!(back["supports"], here["supports"]);
    // exported: the body and every support as an object
    let e = c.ok("print_export", json!({"path": "supported.3mf"}));
    let objects = e["objects"].as_array().unwrap();
    assert_eq!(objects.len(), 1 + list.len());
    assert_eq!(
        objects
            .iter()
            .filter(|o| o["role"] == json!("support"))
            .count(),
        list.len()
    );
    assert!(dir.join("supported.3mf").exists());
    c.finish();
}
