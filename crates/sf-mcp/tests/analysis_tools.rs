#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The stress check (F17) as MCP tools: listed with schemas and examples, the read-only server
//! keeps only the ones that look, and an agent sets up and runs a cantilever check through the
//! real server and gets the indicative result with its disclaimer.

mod common;

use common::Client;
use serde_json::json;

const TOOLS: [&str; 13] = [
    "analysis_materials",
    "analysis_material",
    "analysis_setup",
    "analysis_set_options",
    "analysis_set_body_material",
    "analysis_add_support",
    "analysis_add_load",
    "analysis_remove",
    "analysis_clear",
    "analysis_check",
    "analysis_report",
    "analysis_frequency",
    "analysis_stackup",
];

#[test]
fn the_analysis_commands_are_tools_with_schemas() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    assert_eq!(
        names.iter().filter(|n| n.starts_with("analysis_")).count(),
        TOOLS.len()
    );
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name} has no example"
        );
        assert!(spec["input_schema"].is_object());
    }
    let load = specs
        .iter()
        .find(|s| s["name"] == "analysis.add_load")
        .unwrap();
    assert_eq!(load["kind"], "write");
    assert!(load["input_schema"]["properties"]["kind"].is_object());
    assert!(load["input_schema"]["properties"]["face"].is_object());
    let check = specs
        .iter()
        .find(|s| s["name"] == "analysis.check")
        .unwrap();
    assert_eq!(check["kind"], "read");
    assert!(
        check["description"]
            .as_str()
            .unwrap()
            .contains("not a certification")
    );
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_lists_the_check_but_not_the_setup_changes() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in [
        "analysis_materials",
        "analysis_material",
        "analysis_setup",
        "analysis_check",
    ] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    for t in [
        "analysis_set_body_material",
        "analysis_add_support",
        "analysis_add_load",
        "analysis_set_options",
        "analysis_clear",
        "analysis_report",
    ] {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    c.finish();
}

#[test]
fn an_agent_checks_a_cantilever_through_the_server() {
    let dir = std::env::temp_dir().join(format!("sf-mcp-analysis-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 100, "b": 10, "c": 5}),
    );
    c.ok("analysis_set_options", json!({"material": "Steel S235"}));
    let s = c.ok(
        "analysis_add_support",
        json!({"face": {"near": [0, 5, 2.5]}}),
    );
    assert_eq!(s["id"], "S1");
    c.ok(
        "analysis_add_load",
        json!({"kind": "force", "face": {"near": [100, 5, 2.5]}, "magnitude": 50, "direction": [0, 0, -1]}),
    );
    let r = c.ok("analysis_check", json!({}));
    // sigma = 6 F L / (b h^2) = 6 * 50 * 100 / (10 * 25) = 120 MPa, n = 235 / 120
    let sigma = r["beam"]["max_sigma_mpa"].as_f64().unwrap();
    assert!((sigma - 120.0).abs() < 1.2, "{sigma}");
    assert_eq!(r["status"], "marginal");
    assert_eq!(r["disclaimer"], "Indicative result, not a certification");
    // the report (F17.3): a text file and a picture in the project folder
    let rep = c.ok("analysis_report", json!({"path": "agent-report"}));
    assert_eq!(rep["status"], "marginal");
    let text = std::fs::read_to_string(dir.join("agent-report.txt")).unwrap();
    assert!(
        text.matches("Indicative result, not a certification")
            .count()
            >= 2
    );
    assert!(
        text.contains("Largest stress:         120.00 MPa"),
        "{text}"
    );
    assert!(dir.join("agent-report.png").exists());
    // undone through the session: no load, so the check says what is missing
    c.ok("session_undo", json!({}));
    let e = c.err("analysis_check", json!({}));
    assert_eq!(e["code"], "no_load");
    assert!(c.finish().success());
}

#[test]
fn an_agent_chooses_the_method_and_runs_a_finite_element_check_through_the_server() {
    let dir = std::env::temp_dir().join(format!("sf-mcp-analysis-fem-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    // the method is in the schemas of the tools
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let props = |name: &str| {
        specs.iter().find(|s| s["name"] == json!(name)).unwrap()["input_schema"]["properties"]
            .clone()
    };
    assert!(props("analysis.check")["method"].is_object());
    assert!(props("analysis.report")["method"].is_object());
    assert!(props("analysis.set_options")["method"].is_object());
    assert!(props("analysis.set_options")["mesh_size"].is_object());
    // the cantilever 200 x 20 x 10 of S235 with 100 N at its tip
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 200, "b": 20, "c": 10}),
    );
    c.ok(
        "analysis_set_options",
        json!({"material": "Steel S235", "method": "fem"}),
    );
    c.ok(
        "analysis_add_support",
        json!({"face": {"near": [0, 10, 5]}}),
    );
    c.ok(
        "analysis_add_load",
        json!({"kind": "force", "face": {"near": [200, 10, 5]}, "magnitude": 100, "direction": [0, 0, -1]}),
    );
    let (v, is_error) = c.tool("analysis_check", json!({}));
    if is_error && v["error"]["code"] == "mesher_unavailable" {
        assert!(
            std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
            "the mesher is required: {v}"
        );
        assert!(
            v["error"]["message"]
                .as_str()
                .unwrap()
                .contains("mesher not available")
        );
        eprintln!("SKIPPED: {v}");
        assert!(c.finish().success());
        return;
    }
    assert!(!is_error, "{v}");
    let r = &v["result"];
    assert_eq!(r["method"], "fem");
    assert_eq!(r["disclaimer"], "Indicative result, not a certification");
    // F L^3 / (3 E I) = 0.762 mm (the finite elements within 1.5 %)
    let delta = r["max_deflection"]["mm"].as_f64().unwrap();
    assert!((delta - 0.762).abs() < 0.015 * 0.762, "{delta}");
    assert!(r["fem"]["max_von_mises_mpa"].as_f64().unwrap() > 55.0);
    assert!(r["fem"]["nodes"].as_u64().unwrap() <= 100_000);
    // the beam check for this one run, by the argument
    let b = c.ok("analysis_check", json!({"method": "beam"}));
    assert_eq!(b["method"], "beam");
    let sigma = b["beam"]["max_sigma_mpa"].as_f64().unwrap();
    assert!((sigma - 60.0).abs() < 0.6, "{sigma}");
    // the report of the finite element check
    c.ok("analysis_report", json!({"path": "fem-report"}));
    let text = std::fs::read_to_string(dir.join("fem-report.txt")).unwrap();
    assert!(
        text.contains("Linear static finite element analysis"),
        "{text}"
    );
    assert!(c.finish().success());
}
