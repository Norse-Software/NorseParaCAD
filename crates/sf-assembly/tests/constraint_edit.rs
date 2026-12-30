#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Editing, suppressing and deleting a constraint of an assembly. A grounded plate (80 x 60 x 6,
//! z from 0 to 6) and a free post (6 x 6 x 40) mated bottom face to the plate's top face. Where
//! the post must stand is worked out here from the sizes: a mate with offset `d` on the top face
//! puts its bottom at z = 6 + d; on the plate's bottom face (picked again) the post is turned
//! over under the plate, from z = -d - 40 to -d.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const PLATE_T: f64 = 6.0;
const POST_H: f64 = 40.0;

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
    let dir = std::env::temp_dir().join(format!("sf-cedit-{}-{name}", std::process::id()));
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

fn part(r: &CommandRegistry, s: &mut Session, file: &str, size: [f64; 3]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
    ));
    let d = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
}

/// The plate, the post and the mate (offset 0) between them.
fn setup(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let (r, mut s, dir) = project(name);
    part(&r, &mut s, "plate", [80.0, 60.0, PLATE_T]);
    part(&r, &mut s, "post", [6.0, 6.0, POST_H]);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "plate.sforge", "grounded": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "post.sforge", "position": [100, 0, 20]}),
    ));
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "name": "Seat",
               "a": {"occurrence": "plate:1", "face": {"near": [40, 30, 6]}},
               "b": {"occurrence": "post:1", "face": {"near": [3, 3, 0]}}}),
    ))
    .clone();
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    (r, s, dir)
}

/// The post's lowest and highest z.
fn post_z(r: &CommandRegistry, s: &mut Session) -> (f64, f64) {
    let info = ok(&run(r, s, "assembly.info", json!({}))).clone();
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "post:1")
        .unwrap()
        .clone();
    (
        o["bbox"]["min"][2].as_f64().unwrap(),
        o["bbox"]["max"][2].as_f64().unwrap(),
    )
}

fn seat(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "assembly.info", json!({})))["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Seat")
        .cloned()
        .unwrap_or(Value::Null)
}

fn on_top(d: f64) -> (f64, f64) {
    (PLATE_T + d, PLATE_T + d + POST_H)
}

fn under(d: f64) -> (f64, f64) {
    (-d - POST_H, -d)
}

fn same(got: (f64, f64), want: (f64, f64)) {
    assert!(
        near(got.0, want.0) && near(got.1, want.1),
        "{got:?} want {want:?}"
    );
}

#[test]
fn an_edited_offset_and_a_piece_picked_again_move_the_post_where_the_formula_says() {
    let (r, mut s, _) = setup("edit");
    same(post_z(&r, &mut s), on_top(0.0));
    let id = seat(&r, &mut s)["id"].clone();
    // the offset
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "offset": 4}),
    ));
    same(post_z(&r, &mut s), on_top(4.0));
    // what it holds, as a window that changes it reads it: the same pieces given back change nothing
    let picks = seat(&r, &mut s)["picks"].clone();
    assert_eq!(picks["a"]["occurrence"], json!("plate:1"), "{picks}");
    assert!(picks["a"]["face"]["index"].is_u64(), "{picks}");
    assert_eq!(picks["offset"], json!("4"));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "a": picks["a"], "b": picks["b"]}),
    ));
    same(post_z(&r, &mut s), on_top(4.0));
    // the plate's bottom face instead: the post is turned over under the plate
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "a": {"occurrence": "plate:1", "face": {"near": [40, 30, 0]}}}),
    ))
    .clone();
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    same(post_z(&r, &mut s), under(4.0));
    let c = seat(&r, &mut s);
    assert_eq!(c["id"], id, "the same constraint, kept its id: {c}");
    // undone, back on top; once more, the offset 0 (the same pieces given back changed nothing,
    // so they made no step to undo); redone, under
    ok(&run(&r, &mut s, "session.undo", json!({})));
    same(post_z(&r, &mut s), on_top(4.0));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    same(post_z(&r, &mut s), on_top(0.0));
    for _ in 0..2 {
        ok(&run(&r, &mut s, "session.redo", json!({})));
    }
    same(post_z(&r, &mut s), under(4.0));
}

#[test]
fn a_piece_that_cannot_pair_or_a_limit_on_a_mate_is_refused_and_changes_nothing() {
    let (r, mut s, _) = setup("refuse");
    // an edge of the post against the plate's face for an insert: not a pair
    let v = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "kind": "insert"}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    let v = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "least": 2}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    let v = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "b": {"occurrence": "plate:1", "face": {"near": [40, 30, 6]}}}),
    );
    assert_eq!(
        v["ok"],
        json!(false),
        "the plate's face held to itself: {v}"
    );
    let c = seat(&r, &mut s);
    assert_eq!(c["kind"], json!("mate"));
    assert_eq!(c["b"]["name"], json!("post:1"));
    same(post_z(&r, &mut s), on_top(0.0));
}

#[test]
fn a_suppressed_constraint_lets_the_post_go_and_back_it_comes_when_put_back() {
    let (r, mut s, dir) = setup("suppress");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "suppressed": true}),
    ));
    // left out, the post stays where it is put
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "post:1", "position": [100, 0, 70]}),
    ));
    same(post_z(&r, &mut s), (70.0, 70.0 + POST_H));
    assert_eq!(seat(&r, &mut s)["suppressed"], json!(true));
    // and a change to it does nothing while it is out
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "offset": 9}),
    ));
    same(post_z(&r, &mut s), (70.0, 70.0 + POST_H));
    // kept in the file
    let d = ok(&run(&r, &mut s, "document.save", json!({"path": "asm"})))["doc"].clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": d})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("asm.sforge").display().to_string()}),
    ));
    assert_eq!(seat(&r, &mut s)["suppressed"], json!(true));
    same(post_z(&r, &mut s), (70.0, 70.0 + POST_H));
    // put back, it holds the post again, at the offset it was given meanwhile
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "suppressed": false}),
    ));
    same(post_z(&r, &mut s), on_top(9.0));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    same(post_z(&r, &mut s), (70.0, 70.0 + POST_H));
}

#[test]
fn a_deleted_constraint_is_gone_and_undo_brings_it_back() {
    let (r, mut s, _) = setup("delete");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Seat", "offset": 2}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.remove_constraint",
        json!({"constraint": "Seat"}),
    ));
    assert!(seat(&r, &mut s).is_null());
    // nothing holds the post now: it goes where it is put
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "post:1", "position": [100, 0, 50]}),
    ));
    same(post_z(&r, &mut s), (50.0, 50.0 + POST_H));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let c = seat(&r, &mut s);
    assert_eq!(c["offset"], json!("2"), "{c}");
    same(post_z(&r, &mut s), on_top(2.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(seat(&r, &mut s).is_null());
}
