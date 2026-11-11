#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The comb, the tunnel / bridge block, the sprue ear and the tree support (F16.10c, e, d,
//! F16.8 / F16.10f) through the real MCP server: the tools take their sizes, and an agent gets
//! the same supports as the commands give in this process.

mod common;

use std::rc::Rc;

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_core::session::Session;

#[test]
fn the_support_tools_take_the_new_kinds_and_their_sizes() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let spec = |n: &str| {
        specs
            .iter()
            .find(|s| s["name"] == json!(n))
            .unwrap()
            .clone()
    };
    let add = spec("print.support_add");
    for p in [
        "depth",
        "lamella",
        "lamella_gap",
        "side_gap",
        "grip_spacing",
        "removal",
        "wall",
        "hex",
        "sprue_width",
        "sprue_length",
        "branch_angle",
        "trunk_diameter",
    ] {
        assert!(add["input_schema"]["properties"][p].is_object(), "{p}");
    }
    let text = add["description"].as_str().unwrap();
    for k in ["`comb`", "`tunnel`", "`sprue_ear`", "`tree`"] {
        assert!(text.contains(k), "{k}");
    }
    let set = spec("print.support_set");
    assert!(set["input_schema"]["properties"]["removal"].is_object());
    let suggest = spec("print.support_suggest");
    for p in ["combs", "tunnels", "sprue_ears", "tree"] {
        assert!(suggest["input_schema"]["properties"][p].is_object(), "{p}");
    }
    assert!(c.finish().success());
}

/// A bridge (legs 5 x 10 x 10, an opening of 40, a deck 50 x 10 x 4 at z = 10) with the four
/// kinds.
fn steps() -> Vec<(&'static str, Value)> {
    vec![
        ("part.new", json!({})),
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 5, "b": 10, "c": 10}),
        ),
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 5, "b": 10, "c": 10, "origin": [45, 0, 0]}),
        ),
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 50, "b": 10, "c": 4, "origin": [0, 0, 10]}),
        ),
        ("print.place", json!({"at": [100, 100]})),
        (
            "print.support_add",
            json!({"type": "tunnel", "near": [12, 5, 10], "length": 10, "width": 10, "removal": "crushable"}),
        ),
        (
            "print.support_add",
            json!({"type": "comb", "near": [30, 5, 10], "length": 8, "width": 8}),
        ),
        (
            "print.support_add",
            json!({"type": "sprue_ear", "near": [0, 0, 0]}),
        ),
        (
            "print.support_add",
            json!({"type": "tree", "near": [42, 5, 10]}),
        ),
    ]
}

#[test]
fn an_agent_gets_the_same_comb_tunnel_sprue_and_tree_as_the_commands() {
    let r = Rc::new(sf_mcp::build_registry());
    let mut s = Session::new();
    s.project_dir = Some(scratch("contour-here"));
    s.attach_registry(Rc::clone(&r));
    for (name, args) in steps() {
        let v = r.call(&mut s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
    }
    let here = r.call(&mut s, "print.support_list", json!({})).0["result"].clone();
    let kinds: Vec<&str> = here["supports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["tunnel", "comb", "sprue_ear", "tree"]);
    assert!(
        here["supports"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["made"] == json!(true)),
        "{here}"
    );

    let dir = scratch("contour");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    for (name, args) in steps() {
        c.ok(&name.replacen('.', "_", 1), args);
    }
    let there = c.ok("print_support_list", json!({}));
    assert_eq!(there["supports"], here["supports"]);
    // changed by the agent, then undone
    c.ok("print_support_set", json!({"id": 1, "removal": "labeled"}));
    let changed = c.ok("print_support_list", json!({}));
    assert_eq!(changed["supports"][0]["removal"], json!("labeled"));
    c.ok("session_undo", json!({}));
    let back = c.ok("print_support_list", json!({}));
    assert_eq!(back["supports"], here["supports"]);
    let e = c.ok("print_export", json!({"path": "contour.3mf"}));
    let objects = e["objects"].as_array().unwrap();
    assert_eq!(
        objects
            .iter()
            .filter(|o| o["role"] == json!("support"))
            .count(),
        4
    );
    c.finish();
}
