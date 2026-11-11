#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Representations of an assembly (`assembly.representation_*`): design views (shown or not, and a
//! colour per component), position representations (constraint values driven by name: `Open`,
//! `Closed`) and levels of detail (Full, Simplified, Box). A block (10 cube) stands on a plate
//! (80 x 60 x 6, a hole 6 across at 20, 30), its side flush with the plate's at a distance; a pin
//! (radius 4, 40 long) stands beside. What is drawn is measured: a pin as its box is 8 x 8 x 40, the
//! plate simplified has its hole filled (80 x 60 x 6). The parts list never changes.

use std::f64::consts::PI;
use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3 * b.abs().max(1.0)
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
    let dir = std::env::temp_dir().join(format!("sf-reps-{}-{name}", std::process::id()));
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

const FLUSH_AT: f64 = 10.0;

/// The plate, the block on it flush at `FLUSH_AT` and the pin; returns the assembly's doc.
fn assembly(r: &CommandRegistry, s: &mut Session) -> String {
    part(
        r,
        s,
        "plate.sforge",
        &[
            json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
            json!({"kind": "cylinder", "a": 3, "b": 8, "operation": "cut", "origin": [20, 30, -1]}),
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
        "pin.sforge",
        &[json!({"kind": "cylinder", "a": 4, "b": 40})],
    );
    let doc = ok(&run(r, s, "assembly.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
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
        json!({"path": "block.sforge", "position": [5, 5, 20]}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [150, 0, 0], "grounded": true}),
    ));
    for (kind, a, b, off) in [
        (
            "mate",
            json!({"occurrence": "plate:1", "face": {"near": [5, 5, 6]}}),
            json!({"occurrence": "block:1", "face": {"near": [5, 5, 0]}}),
            "0",
        ),
        (
            "flush",
            json!({"occurrence": "plate:1", "face": {"near": [40, 0, 3]}}),
            json!({"occurrence": "block:1", "face": {"near": [5, 0, 5]}}),
            "0",
        ),
        (
            "flush",
            json!({"occurrence": "plate:1", "face": {"near": [0, 30, 3]}}),
            json!({"occurrence": "block:1", "face": {"near": [0, 5, 5]}}),
            "10",
        ),
    ] {
        ok(&run(
            r,
            s,
            "assembly.constrain",
            json!({"kind": kind, "a": a, "b": b, "offset": off}),
        ));
    }
    doc
}

fn occ<'a>(info: &'a Value, name: &str) -> &'a Value {
    info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap()
}

fn block_x(r: &CommandRegistry, s: &mut Session) -> f64 {
    let info = ok(&run(r, s, "assembly.info", json!({}))).clone();
    occ(&info, "block:1")["bbox"]["min"][0].as_f64().unwrap()
}

/// What is drawn of each component, and its volume.
fn drawn(s: &mut Session, doc: &str) -> Vec<(String, f64)> {
    sf_assembly::commands::placed_bodies(s, Some(doc))
        .unwrap()
        .into_iter()
        .map(|(n, b)| (n, b.properties().unwrap().volume))
        .collect()
}

fn volume_of(list: &[(String, f64)], name: &str) -> f64 {
    list.iter().find(|(n, _)| n == name).unwrap().1
}

#[test]
fn positions_drive_the_constraint_to_their_values_and_master_puts_it_back() {
    let (r, mut s, _) = project("positions");
    assembly(&r, &mut s);
    // which way the flush offset moves the block, from where the master puts it
    let x10 = block_x(&r, &mut s);
    assert!(near(x10.abs(), FLUSH_AT), "{x10}");
    let way = x10 / FLUSH_AT;
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "position", "name": "Open"}),
    ));
    // a new position drives nothing yet
    assert!(near(block_x(&r, &mut s), x10));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "position", "name": "Open", "constraint": "Flush:2", "value": 30}),
    ));
    assert!(near(block_x(&r, &mut s), way * 30.0));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "position", "name": "Closed"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "position", "name": "Closed", "constraint": "Flush:2", "value": "5 * 0"}),
    ));
    assert!(near(block_x(&r, &mut s), 0.0));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_activate",
        json!({"kind": "position", "name": "Open"}),
    ));
    assert!(near(block_x(&r, &mut s), way * 30.0));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_activate",
        json!({"kind": "position", "name": "master"}),
    ));
    assert!(near(block_x(&r, &mut s), x10));
    // the constraint's own value is the master's again
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let c = info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Flush:2")
        .unwrap();
    assert_eq!(c["offset"], "10");
    // undone, Open again; redone, the master
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(block_x(&r, &mut s), way * 30.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(block_x(&r, &mut s), x10));
    let list = ok(&run(&r, &mut s, "assembly.representation_list", json!({}))).clone();
    assert_eq!(list["positions"][0]["constraints"]["Flush:2"], "30");
    assert_eq!(list["active"]["position"], "Master");
}

#[test]
fn a_design_view_hides_and_colours_and_the_parts_list_stays() {
    let (r, mut s, _) = project("views");
    let doc = assembly(&r, &mut s);
    let bom_before = ok(&run(&r, &mut s, "assembly.bom", json!({})))["rows"].clone();
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "design_view", "name": "Inside"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "design_view", "name": "Inside", "component": "plate:1", "visible": false}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "design_view", "name": "Inside", "component": "block:1", "colour": "#FF0000"}),
    ));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(occ(&info, "plate:1")["visible"], json!(false));
    assert_eq!(occ(&info, "block:1")["colour"], "#ff0000");
    assert_eq!(info["representations"]["active"]["design_view"], "Inside");
    let names: Vec<String> = drawn(&mut s, &doc).into_iter().map(|d| d.0).collect();
    assert_eq!(names, ["block:1", "pin:1"]);
    let colours = sf_assembly::commands::view_colours(&mut s, Some(&doc)).unwrap();
    assert_eq!(colours, vec![("block:1".to_owned(), [255, 0, 0])]);
    // the parts list counts what is hidden
    let bom = ok(&run(&r, &mut s, "assembly.bom", json!({})))["rows"].clone();
    assert_eq!(bom, bom_before);
    // master shows all in their own colours
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_activate",
        json!({"kind": "design_view", "name": "Master"}),
    ));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(occ(&info, "plate:1")["visible"], json!(true));
    assert!(occ(&info, "block:1").get("colour").is_none());
    assert_eq!(drawn(&mut s, &doc).len(), 3);
    // deleting the active one gives way to master
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_activate",
        json!({"kind": "design_view", "name": "Inside"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_delete",
        json!({"kind": "design_view", "name": "Inside"}),
    ));
    let list = ok(&run(&r, &mut s, "assembly.representation_list", json!({}))).clone();
    assert_eq!(list["design_views"], json!([]));
    assert_eq!(drawn(&mut s, &doc).len(), 3);
}

#[test]
fn a_level_of_detail_draws_a_box_and_a_simplified_body_and_opens_again() {
    let (r, mut s, dir) = project("lod");
    let doc = assembly(&r, &mut s);
    let full = drawn(&mut s, &doc);
    let plate = 80.0 * 60.0 * 6.0;
    let hole = PI * 3.0 * 3.0 * 6.0;
    let pin = PI * 16.0 * 40.0;
    assert!(near(volume_of(&full, "plate:1"), plate - hole));
    assert!(near(volume_of(&full, "pin:1"), pin));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "lod", "name": "Light"}),
    ));
    for (c, l) in [("pin:1", "Box"), ("plate:1", "simplified")] {
        ok(&run(
            &r,
            &mut s,
            "assembly.representation_set",
            json!({"kind": "lod", "name": "Light", "component": c, "level": l}),
        ));
    }
    let light = drawn(&mut s, &doc);
    assert!(near(volume_of(&light, "pin:1"), 8.0 * 8.0 * 40.0));
    assert!(near(volume_of(&light, "plate:1"), plate));
    assert!(near(volume_of(&light, "block:1"), 1000.0));
    // a hole limit below the hole leaves it
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "lod", "name": "Light", "component": "plate:1", "level": "Simplified", "hole_limit": 5}),
    ));
    assert!(near(
        volume_of(&drawn(&mut s, &doc), "plate:1"),
        plate - hole
    ));
    // the measure and the parts list are of the real parts
    let m = ok(&run(&r, &mut s, "assembly.measure", json!({}))).clone();
    let pin_m = m["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["occurrence"] == "pin:1")
        .unwrap()["volume"]
        .as_f64()
        .unwrap();
    assert!(near(pin_m, pin));
    // saved and opened again: still Light, still a box
    let saved = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "light.sforge"}),
    ))["doc"]
        .clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": saved})));
    let opened = ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("light.sforge").display().to_string()}),
    ))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let list = ok(&run(&r, &mut s, "assembly.representation_list", json!({}))).clone();
    assert_eq!(list["active"]["lod"], "Light");
    assert_eq!(list["lods"][0]["components"]["pin:1"], "Box");
    assert!(near(
        volume_of(&drawn(&mut s, &opened), "pin:1"),
        8.0 * 8.0 * 40.0
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_activate",
        json!({"kind": "lod", "name": "Master"}),
    ));
    assert!(near(volume_of(&drawn(&mut s, &opened), "pin:1"), pin));
}

#[test]
fn what_cannot_be_is_said_in_words() {
    let (r, mut s, _) = project("errors");
    assembly(&r, &mut s);
    let e = run(
        &r,
        &mut s,
        "assembly.representation_activate",
        json!({"kind": "design_view", "name": "Nope"}),
    );
    assert_eq!(code(&e), "unknown_representation");
    let e = run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "lod", "name": "Master"}),
    );
    assert_eq!(code(&e), "invalid_input");
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "lod", "name": "L"}),
    ));
    let e = run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "lod", "name": "L"}),
    );
    assert_eq!(code(&e), "name_taken");
    let e = run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "lod", "name": "L", "component": "pin:1", "level": "Tiny"}),
    );
    assert_eq!(code(&e), "unknown_level");
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "design_view", "name": "V"}),
    ));
    let e = run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "design_view", "name": "V", "component": "pin:1", "colour": "not a colour"}),
    );
    assert_eq!(code(&e), "unknown_colour");
    let e = run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "position", "name": "Master", "constraint": "Flush:2", "value": 3}),
    );
    assert_eq!(code(&e), "invalid_input");
    ok(&run(
        &r,
        &mut s,
        "assembly.representation_create",
        json!({"kind": "position", "name": "P"}),
    ));
    let e = run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "position", "name": "P", "constraint": "Nope", "value": 3}),
    );
    assert_eq!(code(&e), "unknown_constraint");
    let e = run(
        &r,
        &mut s,
        "assembly.representation_set",
        json!({"kind": "position", "name": "P", "constraint": "Flush:2", "value": "width +"}),
    );
    assert_eq!(code(&e), "bad_expression");
}
