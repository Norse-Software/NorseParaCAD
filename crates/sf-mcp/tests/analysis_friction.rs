#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies together, third part (F17.6), as MCP tools: `analysis_set_options` takes the
//! `friction` contact and `contact_friction`, the instructions tell an agent about it, and an
//! agent checks a block pressed on a bar (10 MPa on 10 x 10: `N = 1000 N`) and pulled sideways
//! by 100 N through the real server: the block is held only through the joint, so friction
//! carries the 100 N, below its limit `mu N = 300 N`. The run skips (with `SKIPPED`) when the
//! mesher library is not there; `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use common::Client;
use serde_json::json;

#[test]
fn the_friction_contact_is_in_the_schema_the_description_and_the_instructions() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let options = specs
        .iter()
        .find(|s| s["name"] == json!("analysis.set_options"))
        .unwrap();
    assert!(
        options["input_schema"]["properties"]["contact_friction"].is_object(),
        "{options}"
    );
    let text = options["input_schema"].to_string();
    assert!(text.contains("\"friction\""), "{text}");
    let words = options["description"].as_str().unwrap();
    assert!(words.contains("contact_friction") && words.contains("`friction`"));
    assert!(
        sf_mcp::INSTRUCTIONS.contains("contact_friction")
            && sf_mcp::INSTRUCTIONS.contains("`friction`")
    );
    assert!(c.finish().success());
}

#[test]
fn an_agent_checks_a_block_held_by_friction_through_the_server() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 50}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 5, "origin": [0, 0, 50], "operation": "new"}),
    );
    let v = c.ok(
        "analysis_set_options",
        json!({"material": "Steel S235", "mesh_size": 2.5, "contact": "friction", "contact_friction": 0.3}),
    );
    assert_eq!(v["options"]["contact"], "friction");
    let e = c.err("analysis_set_options", json!({"contact_friction": 3}));
    assert_eq!(e["code"], "invalid_input");
    c.ok("analysis_add_support", json!({"face": {"near": [5, 5, 0]}}));
    c.ok(
        "analysis_add_load",
        json!({"kind": "pressure", "face": {"near": [5, 5, 55]}, "pressure": 10}),
    );
    c.ok(
        "analysis_add_load",
        json!({"kind": "force", "face": {"near": [5, 5, 55]}, "magnitude": 100, "direction": [1, 0, 0]}),
    );
    let (v, is_error) = c.tool("analysis_check", json!({"all_bodies": true}));
    if is_error && v["error"]["code"] == "mesher_unavailable" {
        assert!(
            std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
            "the mesher is required: {v}"
        );
        eprintln!("SKIPPED: {v}");
        assert!(c.finish().success());
        return;
    }
    assert!(!is_error, "{v}");
    let r = &v["result"];
    let p = &r["contact"]["pairs"][0];
    let fr = p["friction_force_n"][0].as_f64().unwrap();
    assert!((fr.abs() - 100.0).abs() < 0.1, "{p}");
    let limit = p["friction_limit_n"].as_f64().unwrap();
    assert!((limit - 300.0).abs() < 3.0, "{p}");
    assert_eq!(r["contact"]["settled"], json!(true));
    assert!(c.finish().success());
}
