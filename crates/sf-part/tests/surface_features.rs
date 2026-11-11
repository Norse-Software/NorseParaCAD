#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Surface modelling as features (F13.6), driven as an agent drives them: a patch over the loop
//! of a box's top edges, copies of its other faces, the two stitched into a closed solid with the
//! box's volume; an open stitch refused with the count of open edges; extend, trim and thicken
//! of a surface; a surface sweep. Areas and volumes are worked out here from the sizes.

mod common;

use std::f64::consts::PI;

use common::sketch_feature;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4 * b.abs().max(1.0)
}

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    (r, Session::new())
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn body(r: &CommandRegistry, s: &mut Session, name: &str) -> Value {
    let m = ok(&run(r, s, "part.measure", json!({}))).clone();
    m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name} in {m}"))
        .clone()
}

fn errors(v: &Value) -> String {
    assert_eq!(v["built"], false, "{v}");
    v["error"].as_str().unwrap_or("").to_owned()
}

/// A box 10 x 20 x 30 at the origin, and a patch `Lid` over the loop of its top edges.
fn box_and_lid(r: &CommandRegistry, s: &mut Session) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    ));
    let top = [
        [5.0, 0.0, 30.0],
        [10.0, 10.0, 30.0],
        [5.0, 20.0, 30.0],
        [0.0, 10.0, 30.0],
    ];
    let v = run(
        r,
        s,
        "feature.add_surface",
        json!({"kind": "patch", "body_name": "Lid",
               "edges": top.iter().map(|p| json!({"near": p})).collect::<Vec<_>>()}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
}

#[test]
fn a_patch_and_the_copied_sides_are_stitched_into_a_closed_solid_of_the_box_volume() {
    let (r, mut s) = setup();
    box_and_lid(&r, &mut s);
    let lid = body(&r, &mut s, "Lid");
    // the patch is the top: 10 x 20, and it is a surface
    assert!(near(lid["area"].as_f64().unwrap(), 200.0), "{lid}");
    assert!(lid["volume"].as_f64().unwrap().abs() < 1e-9);
    assert_eq!(lid["solids"], 0);
    // the five other faces copied as one surface body
    let sides = [
        [5.0, 10.0, 0.0],
        [0.0, 10.0, 15.0],
        [10.0, 10.0, 15.0],
        [5.0, 0.0, 15.0],
        [5.0, 20.0, 15.0],
    ];
    let v = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "copy", "body_name": "Skin",
               "faces": sides.iter().map(|p| json!({"near": p})).collect::<Vec<_>>()}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    // open at the top: a solid is refused, saying four edges are open
    let open = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "stitch", "bodies": ["Skin"]}),
    );
    let e = errors(ok(&open));
    assert!(e.contains("not closed") && e.contains("4 edge"), "{e}");
    ok(&run(&r, &mut s, "session.undo", json!({})));
    // with the lid it closes: a solid of 10 x 20 x 30
    let v = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "stitch", "bodies": ["Skin", "Lid"]}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    let skin = body(&r, &mut s, "Skin");
    assert!(near(skin["volume"].as_f64().unwrap(), 6000.0), "{skin}");
    assert_eq!(skin["solids"], 1);
    // the lid was used up by the stitch
    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    assert!(
        m["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b["name"] != "Lid")
    );
    // without `solid` it stays a closed surface
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "stitch", "bodies": ["Skin", "Lid"], "solid": false}),
    ));
    let skin = body(&r, &mut s, "Skin");
    assert_eq!(skin["solids"], 0);
    assert!(near(
        skin["area"].as_f64().unwrap(),
        2.0 * (200.0 + 300.0 + 600.0)
    ));
}

#[test]
fn a_surface_is_extended_trimmed_by_a_cylinder_and_thickened_into_a_slab() {
    let (r, mut s) = setup();
    box_and_lid(&r, &mut s);
    // 5 past every edge: 10 x 20 becomes 20 x 30
    ok(&run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "extend", "body": "Lid", "length": 5}),
    ));
    assert!(near(
        body(&r, &mut s, "Lid")["area"].as_f64().unwrap(),
        600.0
    ));
    // a pin of radius 3 through the middle trims a round hole out of it
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 40, "origin": [5, 10, 10], "operation": "new", "body_name": "Pin"}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "trim", "body": "Lid", "tool": "Pin"}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    assert!(near(
        body(&r, &mut s, "Lid")["area"].as_f64().unwrap(),
        600.0 - PI * 9.0
    ));
    // keeping the inside instead leaves the disc
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "trim", "body": "Lid", "tool": "Pin", "keep": "inside"}),
    ));
    assert!(near(
        body(&r, &mut s, "Lid")["area"].as_f64().unwrap(),
        PI * 9.0
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    // the extended lid 3 thick: a slab of 600 x 3
    let v = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "thicken", "body": "Lid", "thickness": 3}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    let slab = body(&r, &mut s, "Lid");
    assert!(near(slab["volume"].as_f64().unwrap(), 1800.0), "{slab}");
    assert_eq!(slab["solids"], 1);
    // a solid cannot be extended or thickened as a surface
    let v = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "extend", "body": "Solid1", "length": 2}),
    );
    assert!(errors(ok(&v)).contains("is a solid"), "{v}");
    // and what is asked for must be given
    let v = run(&r, &mut s, "feature.add_surface", json!({"kind": "stitch"}));
    assert_eq!(v["error"]["code"], "invalid_input");
}

#[test]
fn a_surface_sweep_is_the_rim_of_the_circle_along_the_path() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    let profile = sketch_feature(
        1,
        "XY",
        json!([{"op": "circle", "center": [0.0, 0.0], "radius": 5.0}]),
    );
    let path = sketch_feature(
        2,
        "XZ",
        json!([{"op": "line", "p1": [0.0, 0.0], "p2": [0.0, 40.0]}]),
    );
    let model = &mut s.document_mut(None).unwrap().model;
    model.insert("features".into(), json!([profile, path]));
    model.insert("next_id".into(), json!(3));
    let v = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "sweep", "sketch_id": 1, "path_id": 2, "body_name": "Tube"}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    let tube = body(&r, &mut s, "Tube");
    // an open tube: 2 pi r x length, no volume
    assert!(
        near(tube["area"].as_f64().unwrap(), 2.0 * PI * 5.0 * 40.0),
        "{tube}"
    );
    assert_eq!(tube["solids"], 0);
    // it depends on both its sketches
    let v = run(&r, &mut s, "feature.remove", json!({"feature": 2}));
    assert_eq!(v["error"]["code"], "has_dependents");
}

#[test]
fn a_surface_feature_is_saved_and_opened_and_builds_the_same() {
    let (r, mut s) = setup();
    box_and_lid(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "extend", "body": "Lid", "length": 2}),
    ));
    let before = body(&r, &mut s, "Lid");
    let dir = std::env::temp_dir().join(format!("sf-surface-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("lid.sforge");
    let doc = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": file.display().to_string()}),
    ))["doc"]
        .clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": file.display().to_string()}),
    ));
    let after = body(&r, &mut s, "Lid");
    assert!(near(
        after["area"].as_f64().unwrap(),
        before["area"].as_f64().unwrap()
    ));
    assert!(near(after["area"].as_f64().unwrap(), 14.0 * 24.0));
}
