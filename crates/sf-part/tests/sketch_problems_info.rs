#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What `sketch.info` says for the sketch problems list (P1 error UX): `status.redundant` names
//! the constraints that repeat the others, `open_ends` the loose ends with the gap between them.
//! The fields are new; nothing that was there before changes.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    let made = r.call(&mut s, "part.new", json!({})).0;
    assert_eq!(made["ok"], json!(true));
    (r, s)
}

fn ok(v: Value) -> Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

#[test]
fn a_repeated_constraint_and_an_open_corner_are_told_by_sketch_info() {
    let (r, mut s) = setup();
    let sk = ok(r.call(&mut s, "sketch.new", json!({})).0)["sketch"]
        .as_i64()
        .unwrap();
    let line = ok(r
        .call(
            &mut s,
            "sketch.add_polyline",
            json!({"sketch": sk, "points": [[0, 0], [10, 0], [10, 5]]}),
        )
        .0);
    let lines: Vec<u64> = line["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    let info = ok(r.call(&mut s, "sketch.info", json!({"sketch": sk})).0);
    assert_eq!(info["status"]["redundant"], json!([]));
    let ends = info["open_ends"].as_array().unwrap();
    assert_eq!(ends.len(), 2, "{info}");
    assert_eq!(ends[0]["curve"], json!(lines[0]));
    let gap = ends[0]["gap"].as_f64().unwrap();
    assert!((gap - 125.0_f64.sqrt()).abs() < 1e-6, "{gap}");

    // horizontal twice on the first line: both repeat each other
    for _ in 0..2 {
        ok(r.call(
            &mut s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "horizontal", "entities": [lines[0]]}),
        )
        .0);
    }
    let info = ok(r.call(&mut s, "sketch.info", json!({"sketch": sk})).0);
    let red = info["status"]["redundant"].as_array().unwrap();
    assert_eq!(red.len(), 2, "{info}");
    for c in red {
        assert_eq!(c["kind"], "horizontal");
        assert!(c["description"].as_str().is_some_and(|d| !d.is_empty()));
    }
    // the conflicts are as before (none)
    assert_eq!(info["status"]["conflicts"], json!([]));
}
