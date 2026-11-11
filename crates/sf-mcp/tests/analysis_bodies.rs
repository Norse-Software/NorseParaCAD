#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies of a part checked together (F17.6) as MCP tools: `analysis_check` and
//! `analysis_report` take `all_bodies`, `analysis_set_options` takes `contact` (`bonded` or
//! `frictionless`) in their schemas, and an agent checks two bars stacked end to end through the
//! real server: the joint carries the push (10 MPa on 10 x 10 mm: 1000 N). The run skips (with
//! `SKIPPED`) when the mesher library is not there; `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use common::Client;
use serde_json::json;

#[test]
fn all_bodies_and_contact_are_in_the_schemas() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let spec = |name: &str| specs.iter().find(|s| s["name"] == json!(name)).unwrap();
    for name in ["analysis.check", "analysis.report"] {
        let s = spec(name);
        assert!(
            s["input_schema"]["properties"]["all_bodies"].is_object(),
            "{name}: {s}"
        );
        assert!(s["description"].as_str().unwrap().contains("all_bodies"));
    }
    let options = spec("analysis.set_options");
    let text = options["input_schema"].to_string();
    assert!(options["input_schema"]["properties"]["contact"].is_object());
    assert!(
        text.contains("bonded") && text.contains("frictionless"),
        "{text}"
    );
    assert!(
        options["description"]
            .as_str()
            .unwrap()
            .contains("`contact`")
    );
    assert!(c.finish().success());
}

#[test]
fn an_agent_checks_two_stacked_bars_together_through_the_server() {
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
        json!({"material": "Steel S235", "mesh_size": 5, "contact": "bonded"}),
    );
    c.ok("analysis_add_support", json!({"face": {"near": [5, 5, 0]}}));
    c.ok(
        "analysis_add_load",
        json!({"kind": "pressure", "face": {"near": [5, 5, 100]}, "pressure": 10}),
    );
    let e = c.err(
        "analysis_check",
        json!({"all_bodies": true, "method": "beam"}),
    );
    assert_eq!(e["code"], "beam_one_body");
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
    assert_eq!(r["all_bodies"], json!(true));
    assert_eq!(r["disclaimer"], "Indicative result, not a certification");
    let p = &r["contact"]["pairs"][0];
    let fz = p["force_n"][2].as_f64().unwrap().abs();
    assert!((fz - 1000.0).abs() < 10.0, "{p}");
    // sigma L / E with L = 100: 4.76 um at the top
    let d = r["max_deflection"]["mm"].as_f64().unwrap();
    assert!((d - 1000.0 / 210_000.0).abs() < 0.01 * d, "{d}");
    assert!(c.finish().success());
}
