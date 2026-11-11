#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Use sculpt shape" through the real MCP server: the tool is listed with a schema and an
//! example, the read-only server hides it, and an agent gets the same numbers from the tools as
//! from the commands: the sculpted shape by default (volume = plate + bump, worked out from the
//! points of the sculpt), the CAD body when it is switched off, in print.get, print.check and
//! the 3MF.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_print::threemf;

fn volume(top: &Value) -> f64 {
    // the area seen from above times the mean lift of the corners, on the points of the answer
    let pts: Vec<[f64; 3]> = serde_json::from_value(top["points"].clone()).unwrap();
    let tris: Vec<[usize; 3]> = serde_json::from_value(top["triangle_indices"].clone()).unwrap();
    let mut v = 0.0;
    for t in tris {
        let p = t.map(|i| pts[i]);
        if p.iter().all(|q| q[2] >= 7.0) {
            let area = 0.5
                * ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]));
            v += area * ((p[0][2] + p[1][2] + p[2][2]) / 3.0 - 10.0);
        }
    }
    24000.0 + v
}

#[test]
fn the_tool_is_listed_and_a_read_only_server_does_not_have_it() {
    let mut c = Client::start(&[]);
    assert!(c.tool_names().contains(&"print_set_sculpt".to_owned()));
    let listed = c.ok("commands_list", json!({}));
    let spec = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "print.set_sculpt")
        .unwrap()
        .clone();
    assert!(spec["description"].as_str().unwrap().contains("Example: {"));
    assert_eq!(spec["kind"], json!("write"));
    assert!(spec["input_schema"]["properties"]["use_sculpt"].is_object());
    c.finish();
    let mut c = Client::start(&["--read-only"]);
    assert!(!c.tool_names().contains(&"print_set_sculpt".to_owned()));
    c.finish();
}

#[test]
fn an_agent_prints_the_sculpted_shape_and_switches_back_to_the_cad_body() {
    let dir = scratch("print-sculpt");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    c.ok(
        "sculpt_create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 24}),
    );
    c.ok("sculpt_layer_add", json!({"name": "dents"}));
    c.ok(
        "sculpt_stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    let m = c.ok("sculpt_mesh", json!({"include_mesh": true}));
    let want = volume(&m);
    assert!(want > 24050.0);

    let g = c.ok("print_get", json!({}));
    assert_eq!(g["bodies"][0]["shape"], json!("sculpt"));
    assert_eq!(g["bodies"][0]["has_sculpt"], json!(true));
    let r = c.ok("print_check", json!({}));
    let v = r["bodies"][0]["volume_mm3"].as_f64().unwrap();
    assert!((v - want).abs() < 2e-3, "{v} against {want}");
    c.ok("print_set_options", json!({"writer": "norse_paracad"}));
    c.ok("print_export", json!({"path": "on.3mf"}));
    let t = threemf::read(&std::fs::read(dir.join("on.3mf")).unwrap()).unwrap();
    let vol = t.placed_mesh(&t.items[0]).unwrap().signed_volume();
    assert!((vol - want).abs() < 2e-3, "{vol} against {want}");

    // off: the plain box
    let o = c.ok("print_set_sculpt", json!({"use_sculpt": false}));
    assert_eq!(o["bodies"][0]["shape"], json!("cad"));
    let r = c.ok("print_check", json!({}));
    assert!((r["bodies"][0]["volume_mm3"].as_f64().unwrap() - 24000.0).abs() < 1e-6);
    c.ok("print_export", json!({"path": "off.3mf"}));
    let t = threemf::read(&std::fs::read(dir.join("off.3mf")).unwrap()).unwrap();
    assert!((t.placed_mesh(&t.items[0]).unwrap().signed_volume() - 24000.0).abs() < 1e-6);
    // undo brings the sculpt back
    c.ok("session_undo", json!({}));
    assert_eq!(
        c.ok("print_list", json!({}))["bodies"][0]["shape"],
        json!("sculpt")
    );
    c.finish();
}
