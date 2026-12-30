#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Assembly instructions from an exploded view, driven as an agent drives them: three exploded
//! steps give three assembly steps in the reverse order, each picture played to the moment worked
//! out here (with n steps, assembly step k shows the view at t = (n - k + 1) / n, every step up to
//! the one it fits pulled apart), notes kept with the file and undone with the rest.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    let dir = std::env::temp_dir().join(format!("sf-presentation-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (r, s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let v = run(r, s, name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

/// A plate with three blocks, and an exploded view "Service" taking off c, then b, then a.
fn fixture(r: &CommandRegistry, s: &mut Session) {
    ok(r, s, "part.new", json!({}));
    ok(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    ok(r, s, "document.save", json!({"path": "block.sforge"}));
    ok(r, s, "assembly.new", json!({}));
    for x in [0, 20, 40, 60] {
        ok(
            r,
            s,
            "assembly.place",
            json!({"path": "block.sforge", "position": [x, 0, 0]}),
        );
    }
    let e = ok(r, s, "explode.new", json!({"name": "Service"}))["explosion"].clone();
    for (c, d) in [("block:4", 30), ("block:3", 20), ("block:2", 10)] {
        ok(
            r,
            s,
            "explode.add_step",
            json!({"explosion": e, "components": [c], "direction": "z", "distance": d}),
        );
    }
}

#[test]
fn the_assembly_order_is_the_exploded_order_turned_round_with_the_moment_of_each_picture() {
    let (r, mut s, _) = project("order");
    fixture(&r, &mut s);
    let out = ok(
        &r,
        &mut s,
        "presentation.steps",
        json!({"explosion": "Service"}),
    );
    let steps = out["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    let n = 3.0;
    for (k, (want, comp)) in [(3, "block:2"), (2, "block:3"), (1, "block:4")]
        .iter()
        .enumerate()
    {
        let st = &steps[k];
        let number = (k + 1) as f64;
        assert_eq!(st["number"], json!(k + 1));
        assert_eq!(st["components"], json!([comp]), "{st}");
        // the trail of the exploded step it is, in playing order
        assert_eq!(st["trail"], json!(want), "{st}");
        // by hand: t = (n - k + 1) / n
        assert!(
            near(st["t"].as_f64().unwrap(), (n - number + 1.0) / n),
            "{st}"
        );
        assert_eq!(st["text"], json!(format!("Step {}: fit {comp}.", k + 1)));
    }
    // reordering the exploded view reorders the assembly steps with it
    let ex = ok(&r, &mut s, "explode.list", json!({}));
    let first = ex["explosions"][0]["steps"][0]["id"].clone();
    ok(
        &r,
        &mut s,
        "explode.reorder_step",
        json!({"explosion": "Service", "step": first, "position": 3}),
    );
    let out = ok(
        &r,
        &mut s,
        "presentation.steps",
        json!({"explosion": "Service"}),
    );
    assert_eq!(out["steps"][0]["components"], json!(["block:4"]));
}

#[test]
fn a_note_is_kept_on_its_step_saved_with_the_file_and_undone() {
    let (r, mut s, dir) = project("notes");
    fixture(&r, &mut s);
    let out = ok(
        &r,
        &mut s,
        "presentation.set_note",
        json!({"explosion": "Service", "number": 2, "note": "  Use the long screws. "}),
    );
    assert_eq!(out["steps"][1]["note"], json!("Use the long screws."));
    assert_eq!(
        out["steps"][1]["text"],
        json!("Step 2: fit block:3. Use the long screws.")
    );
    assert_eq!(out["steps"][0]["note"], json!(""));
    // saved and opened again
    ok(&r, &mut s, "document.save", json!({"path": "stack.sforge"}));
    let doc = s.active().unwrap().to_owned();
    ok(
        &r,
        &mut s,
        "document.close",
        json!({"doc": doc, "discard": true}),
    );
    ok(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("stack.sforge").display().to_string()}),
    );
    let out = ok(
        &r,
        &mut s,
        "presentation.steps",
        json!({"explosion": "Service"}),
    );
    assert_eq!(out["steps"][1]["note"], json!("Use the long screws."));
    // an empty note takes it off; undo brings it back
    ok(
        &r,
        &mut s,
        "presentation.set_note",
        json!({"explosion": "Service", "number": 2, "note": ""}),
    );
    let out = ok(
        &r,
        &mut s,
        "presentation.steps",
        json!({"explosion": "Service"}),
    );
    assert_eq!(out["steps"][1]["note"], json!(""));
    ok(&r, &mut s, "session.undo", json!({}));
    let out = ok(
        &r,
        &mut s,
        "presentation.steps",
        json!({"explosion": "Service"}),
    );
    assert_eq!(out["steps"][1]["note"], json!("Use the long screws."));
    // a step that is not there, a view that is not there
    let v = run(
        &r,
        &mut s,
        "presentation.set_note",
        json!({"explosion": "Service", "number": 4, "note": "x"}),
    );
    assert_eq!(v["ok"], json!(false));
    assert!(
        v["error"]["message"].as_str().unwrap().contains("1 to 3"),
        "{v}"
    );
    let v = run(
        &r,
        &mut s,
        "presentation.steps",
        json!({"explosion": "Nope"}),
    );
    assert_eq!(v["error"]["code"], json!("unknown_explosion"));
}
