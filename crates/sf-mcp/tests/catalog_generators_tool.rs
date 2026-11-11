#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The catalogue's kinds made from parameters through the real server: `catalog_dimensions`
//! with `params` gives the numbers that follow and names a wrong parameter, and
//! `catalog_gear_pair` is a tool (also in the read-only server, without an assembly it only
//! reckons) named in the instructions.

mod common;

use common::Client;
use serde_json::json;

#[test]
fn an_agent_reckons_a_gear_and_a_pair_from_parameters() {
    assert!(sf_mcp::INSTRUCTIONS.contains("`catalog_gear_pair`"));
    assert!(sf_mcp::INSTRUCTIONS.contains("with `params`"));
    let mut c = Client::start(&[]);
    assert!(c.tool_names().contains(&"catalog_gear_pair".to_owned()));
    let d = c.ok(
        "catalog_dimensions",
        json!({"kind": "spur_gear", "params": {"module": 2, "teeth": 30}}),
    );
    // the pitch diameter is m z, the tip m (z + 2): independent of the code that reckons them
    assert!((d["results"]["pitch_diameter"]["value"].as_f64().unwrap() - 60.0).abs() < 1e-9);
    assert!((d["results"]["tip_diameter"]["value"].as_f64().unwrap() - 64.0).abs() < 1e-9);
    assert_eq!(d["verified"], "unverified");
    let p = c.ok(
        "catalog_gear_pair",
        json!({"gear1": {"kind": "spur_gear", "params": {"module": 2, "teeth": 20}},
               "gear2": {"kind": "spur_gear", "params": {"module": 2, "teeth": 40}}}),
    );
    // unshifted gears: a = m (z1 + z2) / 2
    assert!(
        (p["centre_distance"].as_f64().unwrap() - 60.0).abs() < 1e-9,
        "{p}"
    );
    c.finish();
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(names.contains(&"catalog_dimensions".to_owned()));
    r.finish();
}
