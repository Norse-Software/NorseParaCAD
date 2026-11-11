#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Code features over MCP: an agent builds a stair of a number of steps with a script, sees it,
//! changes the number and sees it follow, and rewrites the old program's Python as Rhai.
//!
//! The brief:
//!
//! > A flight of steps: `steps` treads, each 250 deep, 900 wide and 40 thick, the first one rise
//! > high and each of the others another rise up. Make it a part that follows `steps` and `rise`.
//! > Look at it. Then open the old stair railing, see that its code does not run, and write the
//! > stair again.

mod common;

use base64::Engine as _;
use common::{Client, oracle, png_size, raw_call, scratch};
use serde_json::json;

fn volume(c: &mut Client, doc: &str) -> f64 {
    c.ok("part_measure", json!({"doc": doc}))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

const STAIR: &str = r#"
// treads, each on its own rise, with a 25 mm nosing
let n = params.steps.to_int();
let parts = [];
for i in 0..n {
    parts.push(box(params.going + 25, params.width, params.tread).move(i * params.going - 25, 0, (i + 1) * params.rise - params.tread));
}
result(union(parts));
"#;

#[test]
fn an_agent_builds_a_stair_with_a_script_and_the_part_follows_it() {
    let dir = scratch("code-stair");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = c.ok("part_new", json!({"title": "Stair"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for (name, value) in [
        ("steps", 6),
        ("rise", 175),
        ("going", 250),
        ("width", 900),
        ("tread", 40),
    ] {
        c.ok("param_set", json!({"name": name, "expression": value}));
    }
    let added = c.ok(
        "feature_add_code",
        json!({"name": "Stair", "source": STAIR}),
    );
    assert_eq!(added["type"], "code");
    let tread = 275.0 * 900.0 * 40.0;
    // six treads, each a box a rise above the one before
    let first = volume(&mut c, &doc);
    assert!((first - 6.0 * tread).abs() < 1.0, "{first}");

    // see it
    let r = raw_call(&mut c, "view_render", json!({"doc": doc, "view": "iso"}));
    assert_eq!(r["isError"], json!(false), "{r}");
    let png = base64::engine::general_purpose::STANDARD
        .decode(r["content"][1]["data"].as_str().unwrap())
        .unwrap();
    assert!(png_size(&png).0 > 100);
    if let Some(folder) = std::env::var_os("SF_PICTURES") {
        let _ = std::fs::create_dir_all(&folder);
        std::fs::write(std::path::Path::new(&folder).join("40-stair.png"), &png).unwrap();
    }

    // twelve steps instead: the part follows
    c.ok("param_set", json!({"name": "steps", "expression": 12}));
    let second = volume(&mut c, &doc);
    assert!((second - 12.0 * tread).abs() < 1.0, "{second}");
    let b = c.ok("part_measure", json!({"doc": doc}))["bodies"][0]["bbox"].clone();
    assert!(
        (b["max"][2].as_f64().unwrap() - 12.0 * 175.0).abs() < 1e-3,
        "{b}"
    );
}

#[test]
fn the_old_programs_code_is_python_and_does_not_run_and_the_agent_writes_it_again() {
    let dir = scratch("code-old");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    std::fs::copy(
        oracle("examples/railing/Stair Railing.pdat"),
        dir.join("Stair Railing.pdat"),
    )
    .unwrap();
    let doc = c.ok("document_open", json!({"path": "Stair Railing.pdat"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let rebuilt = c.ok("part_rebuild", json!({"doc": doc}));
    let errors = rebuilt["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 2, "{rebuilt}");
    assert!(
        errors
            .iter()
            .all(|e| e["message"].as_str().unwrap().contains("Python")),
        "{errors:?}"
    );
    // what they are
    let legacy = c.ok("script_legacy", json!({"doc": doc}));
    let old = legacy["python_code_features"].as_array().unwrap();
    assert_eq!(old.len(), 2);
    assert!(
        old[0]["source"].as_str().unwrap().contains("def pitch"),
        "{}",
        old[0]["source"]
    );
    assert_eq!(
        c.ok("script_status", json!({}))["documents"][0]["python_code_features"],
        2
    );
    // the first written again; the second still waits
    c.ok(
        "feature_update",
        json!({"doc": doc, "feature": "Stair", "set": {"source": STAIR}}),
    );
    let errors = c.ok("part_rebuild", json!({"doc": doc}))["errors"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(errors, 1, "only the railing is left");
    assert!(volume(&mut c, &doc) > 1e6);
    // a feature of the old kind cannot be made
    assert_eq!(
        c.err(
            "feature_add_code",
            json!({"source": "1", "language": "python"})
        )["code"],
        "invalid_input"
    );
}

#[test]
fn a_part_from_a_file_keeps_its_code_to_itself_until_the_server_is_told_to_run_it() {
    let dir = scratch("code-trust");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_code",
        json!({"source": "result(box(10, 10, 10));"}),
    );
    c.ok("document_save", json!({"path": "box"}));
    drop(c);
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = c.ok("document_open", json!({"path": "box.sforge"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let errors = c.ok("part_rebuild", json!({"doc": doc}))["errors"].clone();
    assert!(
        errors[0]["message"]
            .as_str()
            .unwrap()
            .contains("does not run until"),
        "{errors}"
    );
    assert_eq!(
        c.err("script_allow", json!({"doc": doc}))["code"],
        "needs_the_user"
    );
    drop(c);
    let mut c = Client::start(&["--project", dir.to_str().unwrap(), "--allow-scripts"]);
    let doc = c.ok("document_open", json!({"path": "box.sforge"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!((volume(&mut c, &doc) - 1000.0).abs() < 1e-6);
}
