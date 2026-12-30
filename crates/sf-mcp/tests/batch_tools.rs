#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `commands_batch` over MCP with real parts: five steps are one undo step, a failure in the
//! middle leaves the document as the file would have it, a step uses the feature an earlier one
//! made, rules belong to the step that sets them off, and a read-only server stays closed. (The
//! person's gate is in `batch_gate.rs`.)

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_mcp::short;

fn step(command: &str, args: Value) -> Value {
    json!({"command": command, "args": args})
}

fn batch(label: &str, steps: Vec<Value>) -> Value {
    json!({"label": label, "steps": steps})
}

fn block(a: Value, b: f64, c: f64, x: f64) -> Value {
    step(
        "feature.add_primitive",
        json!({"kind": "box", "a": a, "b": b, "c": c, "origin": [x, 0, 0]}),
    )
}

fn volume(c: &mut Client) -> f64 {
    c.ok("part_measure", json!({}))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn undo_list(c: &mut Client) -> Value {
    c.ok("session_history", json!({}))
}

/// Every member of the file a copy of the document is saved as, except what tells the time.
fn saved(c: &mut Client, dir: &std::path::Path, doc: &str, name: &str) -> Vec<(String, String)> {
    use std::io::Read;
    c.ok("document_save_copy", json!({"doc": doc, "path": name}));
    let file = std::fs::File::open(dir.join(name)).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).unwrap();
        let text = match serde_json::from_slice::<Value>(&bytes) {
            Ok(mut v) => {
                if let Some(o) = v.as_object_mut() {
                    o.shift_remove("modified");
                    // (the log of changes notes these copies too)
                    if let Some(log) = o.get_mut("entries").and_then(Value::as_array_mut) {
                        log.retain(|e| e["c"] != "document.save_copy");
                    }
                }
                v.to_string()
            }
            Err(_) => format!("{bytes:?}"),
        };
        out.push((f.name().unwrap().into_owned(), text));
    }
    out.sort();
    assert!(!out.is_empty());
    out
}

#[test]
fn a_part_is_made_in_one_step_and_a_step_points_at_the_feature_an_earlier_one_made() {
    let mut c = Client::start_short(&[]);
    c.ok("part_new", json!({"title": "Block"}));
    let r = c.ok(
        "commands_batch",
        batch(
            "Block with a second block",
            vec![
                step("param.set", json!({"name": "w", "expression": 20})),
                block(json!("w"), 10.0, 5.0, 0.0),
                block(json!(4), 4.0, 4.0, 100.0),
                // the second block (step 2) is made longer: 6 x 4 x 4
                step(
                    "feature_update",
                    json!({"feature": {"$from": 2, "path": "feature"}, "set": {"a": 6}}),
                ),
                step("part.measure", json!({})),
            ],
        ),
    );
    // 20 x 10 x 5 and 6 x 4 x 4
    let wanted = 20.0 * 10.0 * 5.0 + 6.0 * 4.0 * 4.0;
    assert!((volume(&mut c) - wanted).abs() < 1e-6, "{r}");
    let rows = r["steps"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[3]["command"], "feature.update");
    let measured: f64 = rows[4]["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum();
    assert!(
        (measured - wanted).abs() < 1e-6,
        "a look sees the steps before it"
    );
    let h = undo_list(&mut c);
    assert_eq!(h["undo"], json!(["Block with a second block"]));
    c.ok("session_undo", json!({}));
    assert_eq!(volume(&mut c), 0.0);
    assert_eq!(
        c.ok("param_list", json!({}))["parameters"],
        json!([]),
        "the parameter too"
    );
    c.ok("session_redo", json!({}));
    assert!((volume(&mut c) - wanted).abs() < 1e-6);
    assert!(c.finish().success());
}

#[test]
fn a_failure_in_step_three_of_five_leaves_the_file_exactly_as_it_would_have_been() {
    let dir = scratch("batch-back");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let one = c.ok("part_new", json!({"title": "One"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "w", "expression": 20}));
    let first = block(json!("w"), 10.0, 5.0, 0.0)["args"].clone();
    c.ok("feature_add_primitive", first);
    let two = c.ok("part_new", json!({"title": "Two"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "h", "expression": 7}));
    c.ok("document_save", json!({"doc": two, "path": "two.sforge"}));
    c.ok("document_activate", json!({"doc": one}));
    // something to redo, which must still be there
    c.ok("param_set", json!({"name": "w", "expression": 25}));
    c.ok("session_undo", json!({}));

    let look = |c: &mut Client| {
        (
            undo_list(c),
            c.ok("document_list", json!({})),
            c.ok("part_measure", json!({}))["bodies"].clone(),
        )
    };
    let before = look(&mut c);
    let files = (
        saved(&mut c, &dir, &one, "one-before.sforge"),
        saved(&mut c, &dir, &two, "two-before.sforge"),
    );
    // the third step: a command that fails, and a feature that is added and does not build
    let nowhere = step("feature.update", json!({"feature": 99, "set": {"a": 1}}));
    let too_big = step(
        "feature.add_fillet",
        json!({"edges": [{"index": 0}], "radius": 50}),
    );
    for (n, (third, code)) in [(nowhere, None), (too_big, Some("not_built"))]
        .into_iter()
        .enumerate()
    {
        let work = vec![
            step("param.set", json!({"name": "w", "expression": 40})),
            step(
                "param.set",
                json!({"doc": two, "name": "h", "expression": 70}),
            ),
            third,
            block(json!(1), 1.0, 1.0, 50.0),
            block(json!(2), 2.0, 2.0, 60.0),
        ];
        let e = c.err("commands_batch", batch("Five steps", work));
        assert_eq!(e["code"], "batch_failed", "{e}");
        let d = &e["details"];
        assert_eq!((&d["step"], &d["of"]), (&json!(2), &json!(5)), "{e}");
        assert_eq!(d["steps"].as_array().unwrap().len(), 2);
        if let Some(code) = code {
            assert_eq!(d["error"]["code"], code);
            assert!(e["message"].as_str().unwrap().contains("too large"), "{e}");
        }
        assert_eq!(look(&mut c), before, "history, unsaved marks and volume");
        assert_eq!(
            saved(&mut c, &dir, &one, &format!("one-{n}.sforge")),
            files.0
        );
        assert_eq!(
            saved(&mut c, &dir, &two, &format!("two-{n}.sforge")),
            files.1
        );
    }
    // the same with the feature that does not build kept, as asked for
    let mut keep = batch(
        "Kept",
        vec![step(
            "feature.add_fillet",
            json!({"edges": [{"index": 0}], "radius": 50}),
        )],
    );
    keep["allow_unbuilt"] = json!(true);
    let r = c.ok("commands_batch", keep);
    assert_eq!(r["steps"][0]["result"]["built"], json!(false));
    assert!(c.finish().success());
}

#[test]
fn a_batch_is_kept_through_save_and_reopen() {
    let dir = scratch("batch-save");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = c.ok("part_new", json!({"title": "Kept"}))["doc"].clone();
    c.ok(
        "commands_batch",
        batch(
            "Two boxes",
            vec![
                block(json!(20), 10.0, 5.0, 0.0),
                block(json!(4), 4.0, 4.0, 100.0),
            ],
        ),
    );
    c.ok("document_save", json!({"path": "kept.sforge"}));
    c.ok("document_close", json!({"doc": doc}));
    c.ok("document_open", json!({"path": "kept.sforge"}));
    assert!((volume(&mut c) - 1064.0).abs() < 1e-6);
    let h = c.ok("document_history", json!({}));
    assert!(
        h["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["c"] == "commands.batch" && e["a"].as_str().unwrap().contains("Two boxes")),
        "{h}"
    );
    assert!(c.finish().success());
}

#[test]
fn rules_a_step_sets_off_belong_to_it_and_are_taken_back_with_it() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    for (n, v) in [("w", 60), ("h", 30), ("runs", 0), ("builds", 0)] {
        c.ok("param_set", json!({"name": n, "expression": v}));
    }
    // `h` follows `w`; and a count of how many times the rule ran
    c.ok(
        "rule_add",
        json!({"name": "Half", "watch": ["w"],
               "source": "params.h = params.w * 0.5; params.runs = params.runs + 1;"}),
    );
    // one that runs after every change, whatever it is
    c.ok(
        "rule_add",
        json!({"name": "Count", "on_rebuild": true, "source": "params.builds = params.builds + 1;"}),
    );
    let value = |c: &mut Client, n: &str| {
        c.ok("param_list", json!({}))["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == n)
            .unwrap()["value"]
            .as_f64()
            .unwrap()
    };
    let set = |w: u32| step("param.set", json!({"name": "w", "expression": w}));
    let steps_before = undo_list(&mut c)["undo"].as_array().unwrap().len();
    // the rule has run when the next step looks, and it ran once for each of the two changes
    let (v, _) = c.tool(
        "commands_batch",
        batch(
            "Wider",
            vec![set(80), step("param.list", json!({})), set(100)],
        ),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    let seen = v["result"]["steps"][1]["result"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "h")
        .unwrap()["value"]
        .clone();
    assert_eq!(seen, json!(40.0));
    let said: Vec<&str> = v["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .filter(|w| w.contains("rule Half"))
        .collect();
    assert_eq!(said.len(), 2, "{v}");
    assert!(said[0].starts_with("step 0: ") && said[1].starts_with("step 2: "));
    assert_eq!((value(&mut c, "h"), value(&mut c, "runs")), (50.0, 2.0));
    assert_eq!(
        value(&mut c, "builds"),
        2.0,
        "once for each change, not for the batch too"
    );
    let undo = undo_list(&mut c)["undo"].as_array().unwrap().clone();
    assert_eq!(undo.len(), steps_before + 1);
    assert_eq!(undo.last().unwrap(), "Wider");

    // taken back with its step
    let nowhere = step("feature.update", json!({"feature": 99, "set": {}}));
    c.err("commands_batch", batch("Fails", vec![set(200), nowhere]));
    assert_eq!(
        (
            value(&mut c, "w"),
            value(&mut c, "h"),
            value(&mut c, "runs")
        ),
        (100.0, 50.0, 2.0)
    );
    // and the rule does not take the way back for a change of `w`
    c.ok("param_set", json!({"name": "other", "expression": 1}));
    assert_eq!(value(&mut c, "runs"), 2.0);
    // a rule cannot use a batch to do what a rule may not
    c.ok(
        "rule_add",
        json!({"name": "Sneaky", "source": "cmd(\"commands.batch\", #{label: \"x\", steps: [#{command: \"param.remove\", args: #{name: \"other\"}}]});"}),
    );
    let (v, _) = c.tool("rule_run", json!({"rule": "Sneaky"}));
    assert!(v.to_string().contains("cannot call"), "{v}");
    assert_eq!(value(&mut c, "other"), 1.0);
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_refuses_a_batch_by_either_way_in() {
    let dir = scratch("batch-ro");
    let mut c = Client::start_short(&["--read-only", "--project", dir.to_str().unwrap()]);
    let work = batch(
        "x",
        vec![
            step("document.list", json!({})),
            step("param.set", json!({"name": "a", "expression": 1})),
        ],
    );
    let direct = c.err("commands_batch", work.clone());
    assert_eq!(direct["code"], "read_only", "{direct}");
    for name in ["commands.batch", "commands_batch"] {
        let run = c.err(short::RUN, json!({"command": name, "args": work}));
        assert_eq!(run, direct);
    }
    assert!(!c.tool_names().contains(&"commands_batch".to_owned()));
    assert!(c.finish().success());
}

#[test]
fn a_picture_in_a_batch_is_shown_as_a_picture_and_the_ways_in_do_not_nest() {
    let mut c = Client::start_short(&[]);
    c.ok("part_new", json!({}));
    let look = step("view.render", json!({"width": 120, "height": 90}));
    let v = c.call(
        short::RUN,
        json!({"command": "commands_batch", "args": {"label": "Look", "steps": [
            block(json!(20), 10.0, 5.0, 0.0), look, look]}}),
    );
    let content = v["result"]["content"].as_array().unwrap();
    let pictures = content.iter().filter(|x| x["type"] == "image").count();
    assert_eq!(pictures, 2, "{v}");
    assert!(
        !v["result"]["structuredContent"]
            .to_string()
            .contains("data_base64")
    );
    // the steps as text, as some clients send them
    let as_text = json!([block(json!(4), 4.0, 4.0, 100.0)]).to_string();
    c.ok("commands_batch", json!({"label": "Text", "steps": as_text}));
    assert!((volume(&mut c) - 1064.0).abs() < 1e-6);
    // `commands_run` and a batch are not commands a batch can hold
    for (name, code) in [
        ("commands_run", "unknown_command"),
        ("commands_batch", "not_in_batch"),
        ("document_save", "not_in_batch"),
        ("update_install", "not_in_batch"),
        ("part_new", "not_in_batch"),
    ] {
        let e = c.err("commands_batch", batch("x", vec![step(name, json!({}))]));
        assert_eq!(e["code"], code, "{name}: {e}");
    }
    assert!(c.finish().success());
}

#[test]
fn everything_a_batch_may_hold_is_a_look_or_an_undo_step_that_writes_no_file() {
    let mut c = Client::start(&[]);
    let all = c.ok("commands_list", json!({}));
    c.ok("part_new", json!({}));
    let mut refused = 0;
    for s in all["commands"].as_array().unwrap() {
        let name = s["name"].as_str().unwrap();
        // a first step that always fails, so that nothing after it can run
        let fails = step("feature.update", json!({"feature": 99, "set": {}}));
        let e = c.err(
            "commands_batch",
            batch("x", vec![fails, step(name, json!({}))]),
        );
        let may =
            s["kind"] != "session" && s["writes_files"] == json!(false) && name != "commands.batch";
        let wanted = if may { "batch_failed" } else { "not_in_batch" };
        assert_eq!(e["code"], wanted, "{name}: {e}");
        refused += usize::from(!may);
    }
    println!("{refused} commands are refused in a batch");
    assert!(refused > 50);
    assert!(c.finish().success());
}
