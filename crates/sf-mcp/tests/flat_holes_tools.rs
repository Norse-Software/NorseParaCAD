#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An agent drills an ordinary hole in a sheet-metal part through the real server: it is in the
//! flat pattern and in the DXF; and a cut across the bend, which cannot be laid flat, comes back as
//! a warning from both, so that an agent never sends a wrong blank to a laser without a word.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};

fn warnings(answer: &Value) -> Vec<String> {
    answer["warnings"]
        .as_array()
        .map(|a| a.iter().map(|w| w.as_str().unwrap().to_owned()).collect())
        .unwrap_or_default()
}

fn cut(c: &mut Client, centre: [f64; 2], radius: f64) {
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_circle",
        json!({"sketch": sk, "center": centre, "radius": radius}),
    );
    let v = c.ok(
        "feature_add_extrude",
        json!({"sketch_id": sk, "distance": 100, "extent": "symmetric", "operation": "cut", "name": "Port"}),
    );
    assert_eq!(v["built"], json!(true), "{v}");
}

#[test]
fn an_agent_sees_ordinary_holes_in_the_flat_pattern_and_is_warned_of_what_is_not_there() {
    let dir = scratch("flat_holes");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "sheetmetal_define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    c.ok(
        "feature_add_sheet_base",
        json!({"points": [[0, 0], [100, 0], [100, 50], [0, 50]]}),
    );
    c.ok(
        "feature_add_flange",
        json!({"edge": {"index": 1}, "length": 30}),
    );
    cut(&mut c, [40.0, 20.0], 6.0);
    // by hand: the plate, the bend zone of 90 degrees and the leg, less the hole
    let blank = 50.0 * (100.0 + std::f64::consts::FRAC_PI_2 * 2.8 + 30.0);
    let hole = std::f64::consts::PI * 36.0;
    let (v, failed) = c.tool("sheetmetal_flat_pattern", json!({}));
    assert!(!failed, "{v}");
    let p = &v["result"];
    assert!(
        (p["area"].as_f64().unwrap() - (blank - hole)).abs() < 1e-6,
        "{p}"
    );
    let round = &p["holes"][0]["circle"];
    assert!((round["diameter"].as_f64().unwrap() - 12.0).abs() < 1e-9);
    assert!((round["centre"][0].as_f64().unwrap() - 40.0).abs() < 1e-9);
    assert!(warnings(&v).is_empty(), "{v}");

    // now one over the bend, which begins at x = 100
    cut(&mut c, [101.0, 25.0], 4.0);
    let (v, _) = c.tool("sheetmetal_flat_pattern", json!({}));
    let said = warnings(&v);
    assert_eq!(said.len(), 1, "{v}");
    assert!(said[0].contains("crosses the bend of Flange"), "{said:?}");
    assert_eq!(v["result"]["holes"].as_array().unwrap().len(), 1);
    let (v, failed) = c.tool("sheetmetal_export_dxf", json!({"path": "blank"}));
    assert!(!failed, "{v}");
    assert_eq!(warnings(&v), said);
    let text = std::fs::read_to_string(dir.join("blank.dxf")).unwrap();
    assert_eq!(text.lines().filter(|l| l.trim() == "CIRCLE").count(), 1);
    c.finish();
    let _ = std::fs::remove_dir_all(dir);
}
