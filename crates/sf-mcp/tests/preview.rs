#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Trying a command and taking it back: the command sees its own effect, and afterwards the
//! document, the undo and redo steps and the generation are exactly as they were.

use serde_json::{Value, json};
use sf_core::host::SessionHost;
use sf_mcp::start_session;

fn volume(a: &Value) -> f64 {
    a["result"]["bodies"][0]["volume"].as_f64().unwrap()
}

fn state(h: &SessionHost) -> (Vec<String>, Vec<String>, u64, bool) {
    h.run(|s, _| {
        let (u, r) = s.history();
        let (_, e) = s.entry(None).unwrap();
        (u, r, e.generation, e.dirty())
    })
    .unwrap()
}

#[test]
fn a_command_tried_in_a_preview_is_seen_by_the_code_and_leaves_nothing_behind() {
    let h = start_session(None);
    for (n, a) in [
        ("part.new", json!({})),
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
        ),
        (
            "feature.add_primitive",
            json!({"kind": "cylinder", "a": 5, "b": 10}),
        ),
    ] {
        assert_eq!(h.call(n, a)["ok"], json!(true));
    }
    // something to redo, so that it can be seen that the preview leaves it alone
    assert_eq!(h.call("session.undo", json!({}))["ok"], json!(true));
    let box_v = volume(&h.call("part.measure", json!({})));
    assert!((box_v - 24000.0).abs() < 1e-6);
    let before = state(&h);
    assert_eq!(before.1.len(), 1, "one step to redo");
    let seen = h
        .run(|s, r| {
            s.preview(|s| {
                let a = r.call(
                    s,
                    "feature.add_primitive",
                    json!({"kind": "sphere", "a": 40}),
                );
                let v = r.call(s, "part.measure", json!({}));
                (a.0["ok"].clone(), volume(&v.0))
            })
        })
        .unwrap();
    assert_eq!(seen.0, json!(true));
    assert!(
        seen.1 > box_v + 1000.0,
        "the preview saw the sphere: {}",
        seen.1
    );
    // afterwards: the box, the same steps, the same generation, not marked as changed
    assert!((volume(&h.call("part.measure", json!({}))) - box_v).abs() < 1e-6);
    assert_eq!(state(&h), before);
    // and a failing command inside it takes nothing with it either
    let failed = h
        .run(|s, r| {
            s.preview(|s| {
                r.call(s, "feature.add_primitive", json!({"kind": "nonsense"}))
                    .0["ok"]
                    .clone()
            })
        })
        .unwrap();
    assert_eq!(failed, json!(false));
    assert_eq!(state(&h), before);
    // the redo step still works
    assert_eq!(h.call("session.redo", json!({}))["ok"], json!(true));
}
