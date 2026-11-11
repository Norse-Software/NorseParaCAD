#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies together, second part (F17.6), as MCP tools: `analysis_set_body_material`
//! gives a body its own material, `analysis_set_options` takes `contact_gap` and
//! `contact_stabilise`, and an agent checks two bars of different materials stacked end to end
//! through the real server: in series the top moves `sigma (L / E1 + L / E2)` (10 MPa, L = 50,
//! steel 210000 and aluminium 68900 MPa). The run skips (with `SKIPPED`) when the mesher library
//! is not there; `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use common::Client;
use serde_json::json;

#[test]
fn the_body_material_and_the_gap_options_are_in_the_schemas() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let spec = |name: &str| specs.iter().find(|s| s["name"] == json!(name)).unwrap();
    let body = spec("analysis.set_body_material");
    for k in ["body", "material"] {
        assert!(
            body["input_schema"]["properties"][k].is_object(),
            "{k}: {body}"
        );
    }
    assert!(body["description"].as_str().unwrap().contains("Example: {"));
    let options = spec("analysis.set_options");
    for k in ["contact_gap", "contact_stabilise"] {
        assert!(
            options["input_schema"]["properties"][k].is_object(),
            "{k}: {options}"
        );
        assert!(options["description"].as_str().unwrap().contains(k), "{k}");
    }
    assert!(c.finish().success());
}

#[test]
fn an_agent_checks_two_bars_of_different_materials_through_the_server() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 50}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 50, "origin": [0, 0, 50], "operation": "new"}),
    );
    c.ok(
        "analysis_set_options",
        json!({"material": "Steel S235", "mesh_size": 2.5}),
    );
    let v = c.ok(
        "analysis_set_body_material",
        json!({"body": "Solid2", "material": "Aluminium 6061-T6"}),
    );
    assert_eq!(v["body_materials"]["Solid2"], "Aluminium 6061-T6");
    let e = c.err(
        "analysis_set_body_material",
        json!({"body": "Solid7", "material": "Brass"}),
    );
    assert_eq!(e["code"], "unknown_body");
    c.ok("analysis_add_support", json!({"face": {"near": [5, 5, 0]}}));
    c.ok(
        "analysis_add_load",
        json!({"kind": "pressure", "face": {"near": [5, 5, 100]}, "pressure": 10}),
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
    let hand = 10.0 * 50.0 / 210_000.0 + 10.0 * 50.0 / 68_900.0;
    let d = r["max_deflection"]["mm"].as_f64().unwrap();
    assert!((d - hand).abs() < 0.01 * hand, "{d} against {hand}");
    let bodies = r["fem"]["bodies"].as_array().unwrap();
    assert_eq!(bodies[0]["material"], "Steel S235");
    assert_eq!(bodies[1]["material"], "Aluminium 6061-T6");
    assert_eq!(r["materials"].as_array().unwrap().len(), 2);
    assert!(c.finish().success());
}
