#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sub-assemblies three levels deep, each solved with its own constraints before it is placed;
//! the structured parts list; a flexible copy that stands in a pose of its own. The numbers are
//! worked out here from the sizes of the parts.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-subasm-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (registry(), s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn part(r: &CommandRegistry, s: &mut Session, file: &str, first: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", first));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    ok(&run(r, s, "document.save", json!({"path": file})));
}

fn face(occ: &str, facing: &str) -> Value {
    json!({"occurrence": occ, "face": {"where": {"facing": facing}}})
}

fn save_close(r: &CommandRegistry, s: &mut Session, file: &str) {
    let doc = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    let doc = if doc.is_null() {
        ok(&run(r, s, "document.info", json!({})))["doc"].clone()
    } else {
        doc
    };
    ok(&run(r, s, "document.close", json!({"doc": doc})));
}

fn bbox(v: &Value, name: &str) -> ([f64; 3], [f64; 3]) {
    let o = v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap();
    (
        [0, 1, 2].map(|k| o["bbox"]["min"][k].as_f64().unwrap()),
        [0, 1, 2].map(|k| o["bbox"]["max"][k].as_f64().unwrap()),
    )
}

/// `stack`: a block with a second block mated on top of it (a 10 x 10 x 20 column, built by its
/// own constraint); `pair`: two stacks side by side, flush and 30 apart; `top`: a plate with the
/// pair standing on it.
fn three_levels(r: &CommandRegistry, s: &mut Session) {
    part(r, s, "block", json!({"a": 10, "b": 10, "c": 10}), &[]);
    part(r, s, "plate", json!({"a": 100, "b": 50, "c": 5}), &[]);
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "block.sforge"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [3, 4, 50]}),
    ));
    ok(&run(
        r,
        s,
        "assembly.constrain",
        json!({"kind": "mate", "a": face("block:1", "top"), "b": face("block:2", "bottom")}),
    ));
    for side in ["left", "front"] {
        ok(&run(
            r,
            s,
            "assembly.constrain",
            json!({"kind": "flush", "a": face("block:1", side), "b": face("block:2", side)}),
        ));
    }
    save_close(r, s, "stack.sforge");
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "stack.sforge"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "stack.sforge", "position": [30, 0, 0]}),
    ));
    save_close(r, s, "pair.sforge");
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "plate.sforge"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "pair.sforge", "position": [5, 5, 40]}),
    ));
    ok(&run(
        r,
        s,
        "assembly.constrain",
        json!({"kind": "mate", "a": face("plate:1", "top"),
               "b": {"occurrence": "pair:1", "face": {"near": [5, 5, 0]}}}),
    ));
}

#[test]
fn three_levels_are_each_solved_and_the_whole_has_the_volume_of_its_parts() {
    let (r, mut s, _) = project("three");
    three_levels(&r, &mut s);
    let i = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(i["report"]["ok"], true, "{i}");
    // the pair stands on the plate (z = 5) and is two blocks high: 5 .. 25, 10 + 30 wide
    let (lo, hi) = bbox(&i, "pair:1");
    assert!(near(lo[2], 5.0) && near(hi[2], 25.0), "{lo:?} {hi:?}");
    assert!(near(hi[0] - lo[0], 40.0), "{lo:?} {hi:?}");
    // four blocks of 1000 and the plate of 100 x 50 x 5
    let m = ok(&run(&r, &mut s, "assembly.measure", json!({}))).clone();
    assert!(near(m["volume"].as_f64().unwrap(), 4000.0 + 25000.0), "{m}");
    // the flat list counts the blocks inside; the structured one goes level by level
    let b = ok(&run(&r, &mut s, "assembly.bom", json!({"recurse": true}))).clone();
    let blocks = b["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["part_number"] == "block")
        .unwrap();
    assert_eq!(blocks["quantity"], 4);
    let b = ok(&run(
        &r,
        &mut s,
        "assembly.bom",
        json!({"structured": true}),
    ))
    .clone();
    let rows: Vec<(String, i64, i64, String)> = b["structured_rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["item"].as_str().unwrap().to_owned(),
                row["level"].as_i64().unwrap(),
                row["quantity"].as_i64().unwrap(),
                row["part_number"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("1".to_owned(), 1, 1, "plate".to_owned()),
            ("2".to_owned(), 1, 1, "pair".to_owned()),
            ("2.1".to_owned(), 2, 2, "stack".to_owned()),
            ("2.1.1".to_owned(), 3, 2, "block".to_owned()),
        ]
    );
    assert_eq!(b["structured_rows"][1]["kind"], "assembly");
    assert_eq!(b["structured_rows"][3]["kind"], "part");
}

/// `hinge`: a grounded pin with a lever on a revolute joint (`Hinge`); `machine`: two of them.
fn machine(r: &CommandRegistry, s: &mut Session) {
    part(
        r,
        s,
        "pin",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
    part(
        r,
        s,
        "lever",
        json!({"a": 60, "b": 10, "c": 5}),
        &[json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]})],
    );
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(r, s, "assembly.place", json!({"path": "pin.sforge"})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "lever.sforge", "position": [-5, -5, 10]}),
    ));
    ok(&run(
        r,
        s,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge", "limits": {"min": -120, "max": 120},
               "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    ));
    save_close(r, s, "hinge.sforge");
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "hinge.sforge"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "hinge.sforge", "position": [0, 100, 0], "grounded": true}),
    ));
}

#[test]
fn a_flexible_copy_stands_in_its_own_pose_and_the_other_copy_and_the_file_do_not() {
    let (r, mut s, dir) = project("flexible");
    machine(&r, &mut s);
    // the lever points along x: 60 long from x = -5
    let i = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let (lo, hi) = bbox(&i, "hinge:2");
    assert!(near(hi[0] - lo[0], 60.0), "{lo:?} {hi:?}");
    let v = run(
        &r,
        &mut s,
        "assembly.flexible",
        json!({"occurrence": "hinge:2", "joint": "Hinge", "value": 90}),
    );
    let v = ok(&v);
    assert_eq!(v["flexible"], true);
    // a quarter turn: the lever now runs along y, 60 long, and spans 10 across in x
    let (lo, hi) = bbox(v, "hinge:2");
    assert!(
        near(hi[1] - lo[1], 60.0) && near(hi[0] - lo[0], 10.0),
        "{lo:?} {hi:?}"
    );
    let (lo1, hi1) = bbox(v, "hinge:1");
    assert!(
        near(hi1[0] - lo1[0], 60.0),
        "the other copy is as it was: {lo1:?} {hi1:?}"
    );
    // what cannot be: a joint it does not have, outside its limits, a part
    let bad = run(
        &r,
        &mut s,
        "assembly.flexible",
        json!({"occurrence": "hinge:2", "joint": "Nope", "value": 1}),
    );
    assert_eq!(code(&bad), "unknown_joint");
    let bad = run(
        &r,
        &mut s,
        "assembly.flexible",
        json!({"occurrence": "hinge:2", "joint": "Hinge", "value": 150}),
    );
    assert_eq!(code(&bad), "outside_limits");
    part(&r, &mut s, "lone", json!({"a": 5, "b": 5, "c": 5}), &[]);
    let docs = ok(&run(&r, &mut s, "document.list", json!({}))).clone();
    let asm = docs["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "assembly")
        .unwrap()["id"]
        .clone();
    ok(&run(&r, &mut s, "document.activate", json!({"doc": asm})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "lone.sforge", "position": [200, 0, 0]}),
    ));
    let bad = run(
        &r,
        &mut s,
        "assembly.flexible",
        json!({"occurrence": "lone:1"}),
    );
    assert_eq!(code(&bad), "not_a_subassembly");
    // saved and opened again, undone and redone, and made rigid again
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "machine.sforge"}),
    ));
    ok(&run(&r, &mut s, "document.close", json!({"doc": asm})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "machine.sforge"}),
    ));
    let i = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let (lo, hi) = bbox(&i, "hinge:2");
    assert!(near(hi[1] - lo[1], 60.0), "{lo:?} {hi:?}");
    ok(&run(
        &r,
        &mut s,
        "assembly.flexible",
        json!({"occurrence": "hinge:2", "flexible": false}),
    ));
    let i = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let (lo, hi) = bbox(&i, "hinge:2");
    assert!(near(hi[0] - lo[0], 60.0), "{lo:?} {hi:?}");
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let i = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let (lo, hi) = bbox(&i, "hinge:2");
    assert!(near(hi[1] - lo[1], 60.0), "undone: {lo:?} {hi:?}");
    // the sub-assembly's own file still has its joint at 0
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("hinge.sforge").display().to_string()}),
    ));
    let j = ok(&run(&r, &mut s, "assembly.joints", json!({}))).clone();
    assert_eq!(j["joints"][0]["value"], 0.0, "{j}");
}
