#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Over MCP: a screw goes into its hole head first without being told, a screw in its thread is
//! not reported as a collision while one in too small a hole is, and a part is held to the origin
//! planes of the assembly. The plate is 40 x 40 x 14 with a tapped M6 hole at (20, 20); the screw
//! an ISO 4762 M6 x 20, whose head is 6 high.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};

fn height(info: &Value, name: &str) -> (f64, f64) {
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {info}"));
    let z = |k: &str| o["bbox"][k][2].as_f64().unwrap();
    (z("min"), z("max"))
}

fn is(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
}

#[test]
fn an_agent_puts_a_screw_in_its_hole_checks_it_and_holds_a_part_to_the_origin() {
    let dir = scratch("insert-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 14}),
    );
    c.ok(
        "feature_add_workplane",
        json!({"name": "Top", "base": "XY", "offset": 14}),
    );
    let sk = c.ok("sketch_new", json!({"plane": "Top"}))["sketch"].clone();
    c.ok(
        "sketch_add_circle",
        json!({"sketch": sk, "center": [20, 20], "radius": 2}),
    );
    c.ok(
        "feature_add_hole",
        json!({"sketch_id": sk, "standard": "M6", "purpose": "tapped"}),
    );
    c.ok("document_save", json!({"path": "plate.sforge"}));
    c.ok(
        "catalog_make",
        json!({"kind": "iso4762", "size": "M6", "length": 20, "path": "screw.sforge"}),
    );
    let asm = c.ok("assembly_new", json!({}))["doc"].clone();
    c.ok(
        "assembly_place",
        json!({"doc": asm, "path": "plate.sforge", "name": "Plate"}),
    );
    c.ok(
        "assembly_place",
        json!({"doc": asm, "path": "screw.sforge", "name": "Screw", "position": [60, 20, 40]}),
    );
    // the points are each on the component's own model
    let put = c.ok(
        "assembly_constrain",
        json!({"doc": asm, "kind": "insert",
               "a": {"occurrence": "Plate", "edge": {"near": [21.5, 22.0, 14.0]}},
               "b": {"occurrence": "Screw", "edge": {"near": [1.8, 2.4, 0.0]}}}),
    );
    assert_eq!(put["report"]["ok"], true, "{put}");
    let info = c.ok("assembly_info", json!({"doc": asm}));
    assert!(is(height(&info, "Screw"), (-6.0, 20.0)), "{info}");

    // the shared ring, from 5 to 6 across and 14 long: pi (3^2 - 2.5^2) 14 = 120.95
    let v = c.ok("assembly_interference", json!({"doc": asm}));
    assert_eq!(v["overlaps"], json!([]), "{v}");
    let t = v["threads"].as_array().unwrap();
    assert_eq!(t.len(), 1, "{v}");
    assert_eq!(t[0]["thread"], "M6", "{v}");
    assert_eq!(
        (&t[0]["screw"], &t[0]["hole"]),
        (&json!("Screw"), &json!("Plate"))
    );
    let shared = t[0]["volume"].as_f64().unwrap();
    assert!((shared - 120.95).abs() < 1.5, "{v}");

    // flip turns it over: the head goes through the plate, and that is a collision
    c.ok(
        "assembly_set_constraint",
        json!({"doc": asm, "constraint": "Insert:1", "flip": true}),
    );
    let info = c.ok("assembly_info", json!({"doc": asm}));
    assert!(is(height(&info, "Screw"), (8.0, 34.0)), "{info}");
    let v = c.ok("assembly_interference", json!({"doc": asm}));
    assert_eq!(v["overlaps"].as_array().unwrap().len(), 1, "{v}");

    // held to the assembly's own XY plane instead, by the part's own
    c.ok(
        "assembly_remove_constraint",
        json!({"doc": asm, "constraint": "Insert:1"}),
    );
    let held = c.ok(
        "assembly_constrain",
        json!({"doc": asm, "kind": "flush", "offset": 50,
               "a": {"datum": "XY"}, "b": {"occurrence": "Screw", "datum": "XY"}}),
    );
    assert_eq!(held["report"]["ok"], true, "{held}");
    c.ok("document_save", json!({"doc": asm, "path": "held.sforge"}));
    c.ok("document_close", json!({"doc": asm}));
    let again = c.ok("document_open", json!({"path": "held.sforge"}))["doc"].clone();
    let info = c.ok("assembly_info", json!({"doc": again}));
    assert!(is(height(&info, "Screw"), (30.0, 56.0)), "{info}");
    assert_eq!(info["constraints"][0]["a"]["name"], "Assembly", "{info}");
    let no = c.err(
        "assembly_constrain",
        json!({"doc": again, "kind": "flush",
               "a": {"datum": "Nowhere"}, "b": {"occurrence": "Screw", "datum": "XY"}}),
    );
    assert!(no["message"].as_str().unwrap().contains("Nowhere"), "{no}");
}
