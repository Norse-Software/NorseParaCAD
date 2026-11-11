#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A simplified model of an assembly (`assembly.simplify`). A plate (80 x 60 x 6) with two through
//! holes, 6 and 20 across, a block (10 cube) standing on it, and a hollow box (30 cube with a
//! closed void of 10 cube inside) to one side. The volumes are worked out here: the shell fills the
//! void and the holes up to the limit; the convex hull of two cubes 10 apart is the box over both;
//! the box is the box around everything.

use std::f64::consts::PI;
use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4 * b.abs().max(1.0)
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

fn project(name: &str) -> (Rc<CommandRegistry>, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-simplify-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = Rc::new(registry());
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    (r, s, dir)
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

fn part(r: &CommandRegistry, s: &mut Session, file: &str, features: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    for f in features {
        ok(&run(r, s, "feature.add_primitive", f.clone()));
    }
    let d = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
}

fn place(r: &CommandRegistry, s: &mut Session, file: &str, at: [f64; 3]) {
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": file, "position": at, "grounded": true}),
    ));
}

/// The plate, the block on it and the hollow box; returns the assembly's doc.
fn machine(r: &CommandRegistry, s: &mut Session) -> String {
    part(
        r,
        s,
        "plate.sforge",
        &[
            json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
            json!({"kind": "cylinder", "a": 3, "b": 8, "operation": "cut", "origin": [20, 30, -1]}),
            json!({"kind": "cylinder", "a": 10, "b": 8, "operation": "cut", "origin": [60, 30, -1]}),
        ],
    );
    part(
        r,
        s,
        "block.sforge",
        &[json!({"kind": "box", "a": 10, "b": 10, "c": 10})],
    );
    part(
        r,
        s,
        "hollow.sforge",
        &[
            json!({"kind": "box", "a": 30, "b": 30, "c": 30}),
            json!({"kind": "box", "a": 10, "b": 10, "c": 10, "operation": "cut", "origin": [10, 10, 10]}),
        ],
    );
    let doc = ok(&run(r, s, "assembly.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    place(r, s, "plate.sforge", [0.0, 0.0, 0.0]);
    place(r, s, "block.sforge", [0.0, 0.0, 6.0]);
    place(r, s, "hollow.sforge", [200.0, 0.0, 0.0]);
    doc
}

const PLATE: f64 = 80.0 * 60.0 * 6.0;
fn small_hole() -> f64 {
    PI * 3.0 * 3.0 * 6.0
}
fn big_hole() -> f64 {
    PI * 10.0 * 10.0 * 6.0
}
const BLOCK: f64 = 1000.0;
const HOLLOW: f64 = 27000.0 - 1000.0;

#[test]
fn the_shell_fills_the_void_and_the_holes_under_the_limit_and_is_kept_as_a_level_of_detail() {
    let (r, mut s, _) = project("shell");
    let doc = machine(&r, &mut s);
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.simplify",
        json!({"mode": "shell", "hole_limit": 10}),
    ))
    .clone();
    let before = PLATE - small_hole() - big_hole() + BLOCK + HOLLOW;
    assert!(
        near(out["volume_before"].as_f64().unwrap(), before),
        "{out}"
    );
    // the void and the small hole are filled, the big hole is left
    let want = PLATE - big_hole() + BLOCK + 27000.0;
    assert!(near(out["volume"].as_f64().unwrap(), want), "{out}");
    assert_eq!(out["voids_filled"], json!(1));
    assert_eq!(out["holes_filled"], json!(1));
    assert_eq!(out["lod"], "Simplified model");
    // drawn instead of the components
    let drawn = sf_assembly::commands::placed_bodies(&mut s, Some(&doc)).unwrap();
    assert_eq!(drawn.len(), 1);
    assert!(near(drawn[0].1.properties().unwrap().volume, want));
    // the parts list is the parts'
    let bom = ok(&run(&r, &mut s, "assembly.bom", json!({}))).clone();
    assert_eq!(bom["rows"].as_array().unwrap().len(), 3);
    // undone, the components are drawn again
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(
        sf_assembly::commands::placed_bodies(&mut s, Some(&doc))
            .unwrap()
            .len(),
        3
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(
        sf_assembly::commands::placed_bodies(&mut s, Some(&doc))
            .unwrap()
            .len(),
        1
    );
    // Master draws the components
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_activate",
        json!({"kind": "lod", "name": "Master"}),
    ));
    assert_eq!(
        sf_assembly::commands::placed_bodies(&mut s, Some(&doc))
            .unwrap()
            .len(),
        3
    );
    // a larger limit fills the big hole too
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.simplify",
        json!({"mode": "shell", "hole_limit": 25}),
    ))
    .clone();
    assert!(near(
        out["volume"].as_f64().unwrap(),
        PLATE + BLOCK + 27000.0
    ));
    assert_eq!(out["holes_filled"], json!(2));
    // and 0 leaves every hole
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.simplify",
        json!({"mode": "shell", "hole_limit": 0}),
    ))
    .clone();
    assert!(near(
        out["volume"].as_f64().unwrap(),
        PLATE - small_hole() - big_hole() + BLOCK + 27000.0
    ));
}

#[test]
fn the_box_and_the_hull_and_a_part_file_saved_and_opened() {
    let (r, mut s, dir) = project("hull");
    let _ = machine(&r, &mut s);
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.simplify",
        json!({"mode": "box"}),
    ))
    .clone();
    // from the plate's corner to the far corner of the hollow box (the block reaches 16 up)
    assert!(near(out["volume"].as_f64().unwrap(), 230.0 * 60.0 * 30.0));
    // two cubes ten apart: the hull is the box over both
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    place(&r, &mut s, "block.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "block.sforge", [20.0, 0.0, 0.0]);
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.simplify",
        json!({"mode": "hull", "path": "pair hull"}),
    ))
    .clone();
    assert!(near(out["volume"].as_f64().unwrap(), 3000.0), "{out}");
    assert_eq!(out["faces"], json!(6));
    assert!(dir.join("pair hull.sforge").exists() && dir.join("pair hull.brep").exists());
    let opened = ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("pair hull.sforge").display().to_string()}),
    ))
    .clone();
    let m = ok(&run(
        &r,
        &mut s,
        "part.measure",
        json!({"doc": opened["doc"]}),
    ))
    .clone();
    assert!(near(m["total_volume"].as_f64().unwrap(), 3000.0), "{m}");
    // the file is not written over unless asked
    let docs = ok(&run(&r, &mut s, "document.list", json!({}))).clone();
    let asm = docs["documents"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|d| d["kind"] == "assembly")
        .unwrap()["id"]
        .clone();
    let again = run(
        &r,
        &mut s,
        "assembly.simplify",
        json!({"doc": asm, "mode": "hull", "path": "pair hull"}),
    );
    assert_eq!(code(&again), "file_exists");
}

#[test]
fn an_empty_assembly_cannot_be_simplified() {
    let (r, mut s, _) = project("empty");
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    let e = run(&r, &mut s, "assembly.simplify", json!({"mode": "shell"}));
    assert_eq!(code(&e), "cannot_simplify");
    let e = run(
        &r,
        &mut s,
        "assembly.simplify",
        json!({"mode": "shell", "hole_limit": -1}),
    );
    assert_eq!(code(&e), "invalid_input");
}
