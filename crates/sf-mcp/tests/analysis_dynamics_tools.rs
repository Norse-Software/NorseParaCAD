#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Natural frequencies and the tolerance stack-up (wave 6) as MCP tools: listed with schemas
//! and examples, kept by the read-only server (they only look), and run through the real
//! server: a simply supported round bar against `n^2 pi / (2 L^2) sqrt(E I / (rho A))` and a
//! two-dimension stack-up against its hand sums.

mod common;

use common::Client;
use serde_json::json;
use std::f64::consts::PI;

#[test]
fn frequency_and_stackup_are_read_only_tools_with_schemas() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in ["analysis_frequency", "analysis_stackup"] {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for n in ["analysis.frequency", "analysis.stackup"] {
        let spec = specs.iter().find(|s| s["name"] == json!(n)).unwrap();
        assert_eq!(spec["kind"], "read");
        assert!(spec["description"].as_str().unwrap().contains("Example: {"));
        assert!(spec["description"].as_str().unwrap().contains("ndicative"));
    }
    let f = specs
        .iter()
        .find(|s| s["name"] == "analysis.frequency")
        .unwrap();
    assert!(f["input_schema"]["properties"]["frame"].is_object());
    let s = specs
        .iter()
        .find(|s| s["name"] == "analysis.stackup")
        .unwrap();
    assert!(s["input_schema"]["properties"]["dimensions"].is_object());
    assert!(s["input_schema"]["properties"]["seed"].is_object());
    c.finish();
}

#[test]
fn an_agent_gets_the_frequency_of_a_frame_and_a_stackup_through_the_server() {
    let mut c = Client::start(&[]);
    // a round steel bar 600 long, d = 16, pinned at both ends (one end also held from twisting)
    let r = c.ok(
        "analysis_frequency",
        json!({
            "frame": {
                "nodes": [[0, 0, 0], [600, 0, 0]],
                "members": [{"nodes": [0, 1], "section": {"shape": "circle", "d": 16},
                             "material": "Steel S355", "e_mpa": 210000, "density_g_per_cm3": 7.85}],
                "supports": [{"node": 0, "kind": "pinned", "hold": ["rx"]}, {"node": 1, "kind": "pinned"}],
            },
            "modes": 2,
            "elements_per_member": 12,
        }),
    );
    let (l, d) = (600.0_f64, 16.0_f64);
    let (i, a) = (PI * d.powi(4) / 64.0, PI * d * d / 4.0);
    let want = PI / (2.0 * l * l) * (210_000.0 * i / (7.85e-9 * a)).sqrt();
    for k in 0..2 {
        let got = r["modes"][k]["frequency_hz"].as_f64().unwrap();
        assert!((got - want).abs() < 1e-3 * want, "{got} vs {want}");
    }
    assert_eq!(r["rigid_modes"], 0);
    let s = c.ok(
        "analysis_stackup",
        json!({
            "dimensions": [
                {"name": "Plate", "nominal": 12, "tolerance": 0.2},
                {"name": "Washer", "nominal": 2, "upper": 0.1, "lower": -0.1},
                {"name": "Bolt length", "nominal": 20, "tolerance": 0.5, "direction": "-"},
            ],
            "upper_limit": 0,
        }),
    );
    // 12 + 2 - 20 = -6; worst case -6 +- (0.2 + 0.1 + 0.5)
    assert!((s["nominal"].as_f64().unwrap() + 6.0).abs() < 1e-9);
    assert!((s["worst_case"]["max"].as_f64().unwrap() + 5.2).abs() < 1e-9);
    assert!((s["worst_case"]["min"].as_f64().unwrap() + 6.8).abs() < 1e-9);
    assert_eq!(s["worst_case"]["within_limits"], true);
    assert!(c.finish().success());
}
