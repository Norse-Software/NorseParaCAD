#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sculpt in the document: undo and redo, save and load, files without sculpts, damaged
//! data, and the schema of every command.

mod cmd_common;

use cmd_common::{Rig, close, num, scratch};
use serde_json::{Value, json};
use sf_core::model::{DocKind, Document};

const COMMANDS: [&str; 23] = [
    "sculpt.create",
    "sculpt.strokes",
    "sculpt.delete",
    "sculpt.list",
    "sculpt.layer_add",
    "sculpt.layer_remove",
    "sculpt.layer_rename",
    "sculpt.layer_set_weight",
    "sculpt.layer_set_visible",
    "sculpt.layer_set_mode",
    "sculpt.stroke",
    "sculpt.resize_frame",
    "sculpt.loose_list",
    "sculpt.loose_reattach",
    "sculpt.loose_delete",
    "sculpt.rebake",
    "sculpt.retarget",
    "sculpt.remesh",
    "sculpt.voxel_remesh",
    "sculpt.mesh",
    "sculpt.health",
    "sculpt.mask_set",
    "sculpt.heat",
];

fn build(rig: &mut Rig) {
    rig.ok(
        "sculpt.create",
        json!({"name": "vase", "shape": "cylinder", "radius": 12, "height": 40, "resolution": 6}),
    );
    rig.ok(
        "sculpt.layer_add",
        json!({"name": "dents", "mode": "keep_proportions", "weight": 0.75}),
    );
    rig.ok(
        "sculpt.layer_add",
        json!({"name": "hidden", "visible": false}),
    );
    rig.ok("sculpt.stroke", json!({"layer": "dents", "centre": [0.25, 0.5, 1], "radius": 6, "depth": -2, "drag": [1, 0.5, 0]}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "hidden", "centre": [0.0, 0.0, 0.0], "radius": 5, "depth": 3}),
    );
    rig.ok(
        "sculpt.resize_frame",
        json!({"radius": 15, "removed_faces": ["bottom"]}),
    );
}

fn members(path: &std::path::Path) -> Vec<String> {
    let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    zip.file_names().map(|n| n.unwrap().into_owned()).collect()
}

fn points(rig: &mut Rig) -> Value {
    rig.ok("sculpt.mesh", json!({"include_mesh": true}))["points"].clone()
}

#[test]
fn every_command_is_in_the_catalogue_with_a_schema_an_example_and_english_words() {
    let mut rig = Rig::new();
    let listed = rig.ok("commands.list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    let ours: Vec<&Value> = specs.iter().filter(|c| c["module"] == "sculpt").collect();
    let mut names: Vec<&str> = ours.iter().map(|c| c["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    let mut want = COMMANDS.to_vec();
    want.sort_unstable();
    assert_eq!(names, want);
    for c in ours {
        let name = c["name"].as_str().unwrap();
        let text = c["description"].as_str().unwrap();
        assert!(text.len() > 40, "{name}: description is short");
        assert!(text.contains("Example: {"), "{name}: no example");
        assert!(text.is_ascii(), "{name}: not plain English");
        // the example is valid JSON and names fields of the schema
        let json_text = &text[text.find("Example: ").unwrap() + 9..];
        let json_text = json_text.trim_end_matches('.');
        let example: Value = serde_json::from_str(json_text)
            .unwrap_or_else(|e| panic!("{name}: the example is not JSON: {e}: {json_text}"));
        let props = &c["input_schema"]["properties"];
        for key in example.as_object().unwrap().keys() {
            assert!(
                props.get(key).is_some(),
                "{name}: example field `{key}` is not in the schema"
            );
        }
        assert_eq!(c["input_schema"]["type"], "object", "{name}");
        // every field of the schema says what it is for
        for (k, v) in props.as_object().unwrap() {
            let doc = v["description"].as_str().unwrap_or("");
            let is_ref =
                v.get("$ref").is_some() || v.get("anyOf").is_some() || v.get("oneOf").is_some();
            assert!(
                !doc.is_empty() || is_ref || k == "doc" || k == "sculpt" || k == "layer",
                "{name}: field `{k}` has no description"
            );
        }
    }
    // reads look, writes change, the one that writes a file says so
    let kind = |n: &str| specs.iter().find(|c| c["name"] == n).unwrap()["kind"].clone();
    assert_eq!(kind("sculpt.list"), "read");
    assert_eq!(kind("sculpt.health"), "read");
    assert_eq!(kind("sculpt.loose_list"), "read");
    assert_eq!(kind("sculpt.stroke"), "write");
    assert_eq!(kind("sculpt.mesh"), "session");
    let mesh = specs.iter().find(|c| c["name"] == "sculpt.mesh").unwrap();
    assert_eq!(mesh["writes_files"], json!(true));
    let delete = specs.iter().find(|c| c["name"] == "sculpt.delete").unwrap();
    assert_eq!(delete["destructive"], json!(true));
}

#[test]
fn the_examples_run() {
    // the example of sculpt.create makes a sculpt, and the ones that follow it work on it
    let mut rig = Rig::new();
    let listed = rig.ok("commands.list", json!({}));
    let example = |name: &str| -> Value {
        let c = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap();
        let text = c["description"].as_str().unwrap();
        let tail = &text[text.find("Example: ").unwrap() + 9..];
        serde_json::from_str(tail.trim_end_matches('.')).unwrap()
    };
    rig.ok("sculpt.create", example("sculpt.create"));
    // the examples that name a layer or sculpt: `dents` and `vase`
    rig.ok("sculpt.layer_add", example("sculpt.layer_add"));
    for name in [
        "sculpt.list",
        "sculpt.layer_set_weight",
        "sculpt.layer_set_visible",
        "sculpt.layer_set_mode",
        "sculpt.loose_list",
        "sculpt.loose_reattach",
        "sculpt.loose_delete",
        "sculpt.health",
    ] {
        let v = rig.call(name, example(name));
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
    }
}

#[test]
fn undo_and_redo_carry_the_sculpt() {
    let mut rig = Rig::new();
    let (_, e) = rig.s.entry(None).unwrap();
    assert!(e.doc.extra.is_empty(), "a new document has no sculpt data");
    rig.ok("sculpt.create", json!({"name": "s", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": 20}));
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    let v0 = rig.volume();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "centre": [0.5, 0.5, 1], "radius": 10, "depth": 3}),
    );
    let v1 = rig.volume();
    assert!(v1 > v0 + 100.0);
    let p1 = points(&mut rig);
    rig.ok("sculpt.resize_frame", json!({"width": 60}));
    let v2 = rig.volume();
    let (done, _) = rig.s.history();
    assert_eq!(
        done,
        [
            "sculpt.create",
            "sculpt.layer_add",
            "sculpt.stroke",
            "sculpt.resize_frame"
        ],
        "one step for each command"
    );
    // back, step by step, to exactly what it was
    assert_eq!(rig.undo(), "sculpt.resize_frame");
    assert_eq!(rig.volume().to_bits(), v1.to_bits());
    assert_eq!(points(&mut rig), p1);
    assert_eq!(rig.undo(), "sculpt.stroke");
    assert_eq!(rig.volume().to_bits(), v0.to_bits());
    assert_eq!(rig.undo(), "sculpt.layer_add");
    assert_eq!(
        rig.ok("sculpt.list", json!({}))["sculpts"][0]["layers"],
        json!([])
    );
    assert_eq!(rig.undo(), "sculpt.create");
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(0));
    let (_, e) = rig.s.entry(None).unwrap();
    assert!(
        !e.doc.extra.contains_key("sculpt.json"),
        "nothing left in the document"
    );
    // and forward again
    for _ in 0..4 {
        rig.redo();
    }
    assert_eq!(rig.volume().to_bits(), v2.to_bits());
    // the bump rides on the top face, which is now half as wide again, so it is 1.5 times the volume
    close(
        v2 - 60.0 * 40.0 * 40.0,
        1.5 * (v1 - 64000.0),
        1e-6,
        "the bump went along",
    );
}

#[test]
fn a_refused_command_is_no_step_and_changes_nothing() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "s", "shape": "sphere", "radius": 5, "resolution": 3}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    let steps = rig.s.history().0.len();
    let before = rig.s.entry(None).unwrap().1.doc.clone();
    rig.err("sculpt.layer_add", json!({"name": "a"}));
    rig.err(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 0.5], "radius": 1, "depth": 1}),
    );
    rig.err("sculpt.resize_frame", json!({"width": 3}));
    rig.err("sculpt.remesh", json!({"resolution": 0}));
    assert_eq!(rig.s.history().0.len(), steps);
    assert_eq!(rig.s.entry(None).unwrap().1.doc, before);
    // reads are not steps either
    rig.ok("sculpt.list", json!({}));
    rig.ok("sculpt.health", json!({}));
    rig.ok("sculpt.loose_list", json!({}));
    assert_eq!(rig.s.history().0.len(), steps);
}

#[test]
fn a_group_of_sculpt_commands_is_one_step() {
    let mut rig = Rig::new();
    rig.ok("session.begin_group", json!({"label": "make a bumpy cube"}));
    rig.ok("sculpt.create", json!({"name": "s", "shape": "box", "width": 10, "depth": 10, "height": 10, "resolution": 5}));
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 3, "depth": 1}),
    );
    rig.ok("session.end_group", json!({}));
    assert_eq!(rig.s.history().0.len(), 1);
    rig.undo();
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(0));
}

#[test]
fn a_saved_project_keeps_the_sculpt_and_opens_to_the_same_shape() {
    let dir = scratch("roundtrip");
    let mut rig = Rig::new();
    rig.s.project_dir = Some(dir.clone());
    build(&mut rig);
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 7, "resolution": 4}),
    );
    let list = rig.ok("sculpt.list", json!({}));
    let shape = rig.ok(
        "sculpt.mesh",
        json!({"sculpt": "vase", "include_mesh": true}),
    );
    let saved = rig.ok("document.save", json!({"path": "vase.sforge"}));
    assert!(saved["path"].as_str().unwrap().ends_with("vase.sforge"));

    // it is a member of the file of its own
    let names = members(&dir.join("vase.sforge"));
    assert!(names.iter().any(|n| n == "extra/sculpt.json"), "{names:?}");

    // a fresh session opens it and finds the same sculpts, layers and shape, to the bit
    let mut other = Rig::new();
    other.s.project_dir = Some(dir.clone());
    other.ok("document.open", json!({"path": "vase.sforge"}));
    assert_eq!(other.ok("sculpt.list", json!({})), list);
    let again = other.ok(
        "sculpt.mesh",
        json!({"sculpt": "vase", "include_mesh": true}),
    );
    assert_eq!(again["points"], shape["points"]);
    assert_eq!(again["triangle_indices"], shape["triangle_indices"]);
    // and it can be worked on: the loose offsets of the removed bottom face are still there
    // (the second layer's bump on the bottom cap centre)
    let loose = other.ok("sculpt.loose_list", json!({"sculpt": "vase"}));
    assert!(loose["total"].as_u64().unwrap() > 0, "{loose}");
    other.ok("sculpt.stroke", json!({"sculpt": "vase", "layer": "dents", "centre": [0.5, 0.5, 1], "radius": 3, "depth": 1}));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_from_before_sculpts_opens_and_gets_none() {
    let dir = scratch("old");
    let mut doc = Document::new(DocKind::Part);
    doc.model.insert("features".to_owned(), json!([]));
    sf_io::sforge::write(&dir.join("old.sforge"), &doc).unwrap();
    let mut rig = Rig::new();
    rig.s.project_dir = Some(dir.clone());
    let opened = rig.ok("document.open", json!({"path": "old.sforge"}));
    assert_eq!(opened["kind"], "part");
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(0));
    assert_eq!(
        rig.err(
            "sculpt.stroke",
            json!({"layer": "a", "centre": [0, 0, 1], "radius": 1, "depth": 1})
        )["code"],
        "no_sculpt"
    );
    // a sculpt can be added to it and saved
    rig.ok(
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 5, "depth": 5, "height": 5, "resolution": 2}),
    );
    rig.ok("document.save", json!({}));
    // a file that never had one is written without the member
    let mut plain = Rig::new();
    plain.s.project_dir = Some(dir.clone());
    plain.ok("document.save", json!({"path": "plain.sforge"}));
    assert!(
        !members(&dir.join("plain.sforge"))
            .iter()
            .any(|n| n.contains("sculpt"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn damaged_or_newer_sculpt_data_is_refused_not_guessed() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 5, "depth": 5, "height": 5, "resolution": 2}),
    );
    let good = rig.s.entry(None).unwrap().1.doc.extra["sculpt.json"].clone();
    let set = |rig: &mut Rig, v: Value| {
        rig.s
            .document_mut(None)
            .unwrap()
            .extra
            .insert("sculpt.json".to_owned(), v);
    };
    let mut newer = good.clone();
    newer["version"] = json!(99);
    set(&mut rig, newer);
    let e = rig.err("sculpt.list", json!({}));
    assert_eq!(e["code"], "bad_sculpt_data");
    assert!(e["message"].as_str().unwrap().contains("newer"), "{e}");
    set(&mut rig, json!({"version": 1, "sculpts": "nope"}));
    assert_eq!(rig.err("sculpt.list", json!({}))["code"], "bad_sculpt_data");
    let mut zero = good.clone();
    zero["sculpts"][0]["sculpt"]["n"] = json!(0);
    set(&mut rig, zero);
    assert_eq!(
        rig.err("sculpt.health", json!({}))["code"],
        "bad_sculpt_data"
    );
    // a write command on such a document fails and leaves it alone
    set(&mut rig, json!([1, 2, 3]));
    assert_eq!(
        rig.err(
            "sculpt.create",
            json!({"name": "t", "shape": "sphere", "radius": 1})
        )["code"],
        "bad_sculpt_data"
    );
    set(&mut rig, good);
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(1));
    let _ = num(&json!(1));
}

#[test]
fn each_document_keeps_its_own_sculpts() {
    let mut rig = Rig::new();
    let second = rig.s.add_document(Document::new(DocKind::Part), None);
    rig.ok(
        "sculpt.create",
        json!({"name": "in_second", "shape": "sphere", "radius": 3, "resolution": 2}),
    );
    let first = rig.s.ids()[0].clone();
    assert_eq!(
        rig.ok("sculpt.list", json!({"doc": first}))["count"],
        json!(0)
    );
    assert_eq!(
        rig.ok("sculpt.list", json!({"doc": second}))["count"],
        json!(1)
    );
    rig.ok(
        "sculpt.create",
        json!({"doc": first, "name": "in_first", "shape": "sphere", "radius": 3, "resolution": 2}),
    );
    assert_eq!(
        rig.ok("sculpt.list", json!({"doc": first}))["sculpts"][0]["sculpt"],
        json!("in_first")
    );
    assert_eq!(
        rig.ok("sculpt.list", json!({"doc": second}))["sculpts"][0]["sculpt"],
        json!("in_second")
    );
}

#[test]
fn deleting_the_last_sculpt_leaves_no_member_in_the_document_or_the_file() {
    let dir = scratch("lastone");
    let mut rig = Rig::new();
    rig.s.project_dir = Some(dir.clone());
    rig.ok(
        "sculpt.create",
        json!({"name": "a", "shape": "sphere", "radius": 3, "resolution": 2}),
    );
    rig.ok(
        "sculpt.create",
        json!({"name": "b", "shape": "sphere", "radius": 3, "resolution": 2}),
    );
    rig.ok("sculpt.delete", json!({"sculpt": "a"}));
    assert!(
        rig.s
            .entry(None)
            .unwrap()
            .1
            .doc
            .extra
            .contains_key("sculpt.json")
    );
    rig.ok("sculpt.delete", json!({"sculpt": "b"}));
    assert!(
        !rig.s
            .entry(None)
            .unwrap()
            .1
            .doc
            .extra
            .contains_key("sculpt.json")
    );
    rig.ok("document.save", json!({"path": "none.sforge"}));
    assert!(
        !members(&dir.join("none.sforge"))
            .iter()
            .any(|n| n.contains("sculpt"))
    );
    // the delete can be undone, and then the member is back
    rig.undo();
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(1));
    let _ = std::fs::remove_dir_all(&dir);
}
