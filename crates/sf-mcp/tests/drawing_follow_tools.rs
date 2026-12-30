#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Notes that follow the model, over MCP: an agent changes a part, draws its drawing again, reads
//! which notes went with it and which are marked, and ties the marked one to the model again.

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};

fn note(info: &Value, id: &Value) -> Value {
    info["sheets"][0]["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == *id)
        .unwrap()
        .clone()
}

#[test]
fn an_agent_reads_which_notes_followed_and_ties_the_one_that_did_not() {
    let dir = scratch("drawing-follow");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let part = c.ok("part_new", json!({}))["doc"].clone();
    c.ok(
        "feature_add_primitive",
        json!({"doc": part, "kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    let mut holes = vec![];
    for (x, d) in [(10.0, 9.0), (50.0, 6.0)] {
        let sk = c.ok("sketch_new", json!({"doc": part, "plane": "XY"}))["sketch"].clone();
        c.ok(
            "sketch_add_circle",
            json!({"doc": part, "sketch": sk, "center": [x, 20.0], "radius": 1.0}),
        );
        let made = c.ok(
            "feature_add_hole",
            json!({"doc": part, "sketch_id": sk, "diameter": d}),
        );
        holes.push(made["feature"].clone());
    }
    let save = json!({"doc": part, "path": "plate.sforge", "overwrite": true});
    c.ok("document_save", save.clone());
    let doc = c.ok("drawing_new", json!({"title": "Plate"}))["doc"].clone();
    let view = c.ok(
        "drawing_add_view",
        json!({"doc": doc, "kind": "base", "file": "plate.sforge", "orientation": "top", "scale": 1}),
    )["view"]
        .clone();
    let ids: Vec<Value> = [-20.0, 20.0]
        .iter()
        .map(|x| {
            c.ok(
                "drawing_add_hole_note",
                json!({"doc": doc, "view": view, "at": [x, 0.0]}),
            )["annotation"]
                .clone()
        })
        .collect();
    // one hole grows, the other is taken away
    c.ok(
        "feature_update",
        json!({"doc": part, "feature": holes[0], "set": {"diameter": 11}}),
    );
    c.ok("feature_remove", json!({"doc": part, "feature": holes[1]}));
    c.ok("document_save", save);
    let done = c.ok("drawing_update", json!({"doc": doc}));
    assert_eq!(note(&done, &ids[0])["caption"], "\u{d8}11 THRU", "{done}");
    let sick = done["report"]["sick"].as_array().unwrap();
    assert_eq!(sick.len(), 1, "{done}");
    assert_eq!(sick[0]["id"], ids[1]);
    assert!(
        sick[0]["why"]
            .as_str()
            .unwrap()
            .contains("no longer on the model")
    );
    let tied = c.ok(
        "drawing_tie_annotation",
        json!({"doc": doc, "annotation": ids[1], "at": [-20.0, 0.0]}),
    );
    assert_eq!(tied["report"]["sick"], json!([]), "{tied}");
    assert_eq!(note(&tied, &ids[1])["caption"], "\u{d8}11 THRU");
}
