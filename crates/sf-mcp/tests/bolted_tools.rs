#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bolted connections as MCP tools: listed with schemas and examples, the reads kept in the
//! read-only server and the writes hidden from it; an agent bolts two plates, makes one thicker,
//! is told the bolt is too short and has it changed, through the real server.
//!
//! M6 by hand: washers 1.6, nut 5.2, two pitches of 1, so the stack + 10.4: 22 -> 35, 28 -> 40.

mod common;

use common::{Client, scratch};
use serde_json::json;

const READS: [&str; 2] = ["assembly_bolt_propose", "assembly_bolt_check"];
const WRITES: [&str; 2] = ["assembly_bolt_add", "assembly_bolt_update"];

#[test]
fn the_bolt_commands_are_tools_with_schemas_and_the_read_only_split() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in READS.iter().chain(&WRITES) {
        assert!(names.contains(&(*t).to_owned()), "{t} is not listed");
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name}"
        );
        assert_eq!(spec["module"], json!("assembly"));
    }
    let add = specs
        .iter()
        .find(|s| s["name"] == "assembly.bolt_add")
        .unwrap();
    for f in ["holes", "alike", "flip", "choice"] {
        let p = &add["input_schema"]["properties"][f];
        assert!(p["description"].is_string(), "{f}: {p}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in READS {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    for t in WRITES {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    r.finish();
}

fn plate(c: &mut Client, file: &str, thick: f64) {
    let d = c.ok("part_new", json!({}))["doc"].clone();
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": thick}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 3.3, "b": thick + 2.0, "operation": "cut",
               "origin": [20, 20, -1]}),
    );
    c.ok("document_save", json!({"path": file, "overwrite": true}));
    c.ok("document_close", json!({"doc": d}));
}

#[test]
fn an_agent_bolts_two_plates_and_makes_the_bolt_longer_when_one_grows() {
    let dir = scratch("bolted");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    plate(&mut c, "a.sforge", 10.0);
    plate(&mut c, "b.sforge", 12.0);
    let doc = c.ok("assembly_new", json!({}))["doc"].clone();
    c.ok(
        "assembly_place",
        json!({"path": "a.sforge", "grounded": true}),
    );
    c.ok(
        "assembly_place",
        json!({"path": "b.sforge", "position": [0, 0, 10], "grounded": true}),
    );
    let holes = json!({"holes": [{"occurrence": "b:1", "face": {"near": [23.3, 20, 6]}}]});
    let p = c.ok("assembly_bolt_propose", holes.clone());
    assert_eq!(
        p["connections"][0]["bolt"]["title"], "ISO 4017 M6x35",
        "{p}"
    );
    for n in p["connections"][0]["numbers"].as_array().unwrap() {
        assert!(n["source"].is_string() && n["verified"].is_string(), "{n}");
    }
    let made = c.ok("assembly_bolt_add", holes.clone());
    assert_eq!(made["connections"][0]["name"], "Bolted:1", "{made}");
    assert!(dir.join("ISO 4017 M6x35.sforge").exists());
    let e = c.err("assembly_bolt_add", holes);
    assert_eq!(e["code"], "hole_in_use", "{e}");

    std::thread::sleep(std::time::Duration::from_millis(20));
    plate(&mut c, "b.sforge", 18.0);
    c.ok("document_activate", json!({"doc": doc}));
    let k = c.ok("assembly_bolt_check", json!({}));
    assert_eq!(k["wrong"], 1, "{k}");
    assert_eq!(k["connections"][0]["state"], "too_short", "{k}");
    let u = c.ok("assembly_bolt_update", json!({}));
    assert_eq!(u["updated"][0]["title"], "ISO 4017 M6x40", "{u}");
    let rows = c.ok("assembly_bom", json!({}));
    let bolt = rows["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["part_number"] == "ISO 4017 M6x40")
        .unwrap_or_else(|| panic!("no bolt in {rows}"));
    assert_eq!(bolt["quantity"], 1);
    assert!(c.finish().success());
}
