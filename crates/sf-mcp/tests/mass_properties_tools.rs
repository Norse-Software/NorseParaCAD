#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The mass properties commands as MCP tools: listed with schemas, kept in the read-only server,
//! and answered through the real server with the figures of a box worked out here.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 2] = ["part_mass_properties", "assembly_mass_properties"];

#[test]
fn the_mass_properties_are_read_tools() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for (name, field) in [
        ("part.mass_properties", "bodies"),
        ("assembly.mass_properties", "components"),
    ] {
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(spec["description"].as_str().unwrap().contains("inertia"));
        let p = &spec["input_schema"]["properties"][field];
        assert!(p["description"].is_string(), "{name}: {p}");
    }
    assert!(c.finish().success());
}

#[test]
fn an_agent_reads_the_inertia_of_a_box() {
    let dir = scratch("mass");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    c.ok("part_set_material", json!({"material": "Steel, Mild"}));
    let r = c.ok("part_mass_properties", json!({}));
    let m = 6.0 * 7.85;
    let got = |v: &serde_json::Value| v.as_f64().unwrap();
    assert!((got(&r["mass_g"]) - m).abs() < 1e-6, "{r}");
    let izz = m * (100.0 + 400.0) / 12.0;
    assert!(
        (got(&r["inertia_at_centre"]["zz"]) - izz).abs() < 1e-6,
        "{r}"
    );
    assert!(
        (got(&r["principal"]["moments"][0]) - izz).abs() < 1e-6,
        "{r}"
    );
    assert!(r["text"].as_str().unwrap().contains("Mass: 47.1 g"), "{r}");
    c.ok("document_save", json!({"path": "box.sforge"}));
    c.ok("assembly_new", json!({}));
    c.ok("assembly_place", json!({"path": "box.sforge"}));
    let a = c.ok("assembly_mass_properties", json!({"components": ["box:1"]}));
    assert!((got(&a["mass_g"]) - m).abs() < 1e-6, "{a}");
    assert!(c.finish().success());
}
