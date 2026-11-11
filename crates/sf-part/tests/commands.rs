#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The part commands, called the way an agent calls them: by name, with JSON,
//! through the registry. Volumes are checked against formulas.

mod common;

use std::f64::consts::PI;

use common::{circle, near, rect, root, sketch_feature};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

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

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

/// A new part holding one sketch (a 60 x 40 rectangle with a 16 mm hole) as feature 1.
fn part_with_plate_sketch(r: &CommandRegistry, s: &mut Session) {
    ok(&run(r, s, "part.new", json!({})));
    let sketch = sketch_feature(
        1,
        "XY",
        json!([rect([0.0, 0.0], [60.0, 40.0]), circle([30.0, 20.0], 8.0)]),
    );
    let model = &mut s.document_mut(None).unwrap().model;
    model.insert("features".into(), json!([sketch]));
    model.insert("next_id".into(), json!(2));
}

fn volume_of(v: &Value) -> f64 {
    let bodies = v["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 1, "{v}");
    bodies[0]["volume"].as_f64().unwrap()
}

fn plate_volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    volume_of(ok(&run(r, s, "part.rebuild", json!({}))))
}

// --------------------------------------------------------------- making parts

#[test]
fn a_new_part_is_empty_and_active() {
    let (r, mut s) = setup();
    let made = run(&r, &mut s, "part.new", json!({"title": "Bracket"}));
    assert_eq!(ok(&made)["doc"], "doc1");
    let info = ok(&run(&r, &mut s, "document.info", json!({}))).clone();
    assert_eq!(info["kind"], "part");
    assert_eq!(info["features"], json!([]));
    let model = &s.entry(None).unwrap().1.doc.model;
    assert_eq!(model["properties"]["Title"], "Bracket");
    for key in [
        "units",
        "material",
        "density",
        "next_id",
        "rollback",
        "parameters",
        "features",
    ] {
        assert!(model.contains_key(key), "{key}");
    }
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(rebuilt["ok"], json!(true));
    assert_eq!(rebuilt["bodies"], json!([]));
}

#[test]
fn primitives_are_added_built_and_measured() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    let added = run(&r, &mut s, "feature.add_primitive", json!({"kind": "box"}));
    let res = ok(&added);
    assert_eq!(
        (
            res["feature"].clone(),
            res["name"].clone(),
            res["index"].clone()
        ),
        (json!(1), json!("Box"), json!(0))
    );
    assert_eq!(res["built"], json!(true));
    assert!(near(volume_of(res), 40.0 * 30.0 * 20.0));
    // a second one gets the next id and a free name, and numbers may be written as numbers
    let second = run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10, "operation": "new", "origin": [100, 0, 0]}),
    );
    let res = ok(&second);
    assert_eq!(
        (res["feature"].clone(), res["name"].clone()),
        (json!(2), json!("Box1"))
    );
    assert_eq!(res["bodies"].as_array().unwrap().len(), 2);
    let stored = ok(&run(&r, &mut s, "feature.get", json!({"feature": "Box1"}))).clone();
    assert_eq!(
        stored["feature"]["a"], "10",
        "kept as text, as the old program did"
    );
    assert_eq!(stored["feature"]["origin"], json!(["100", "0", "0"]));
    assert_eq!(stored["feature"]["operation"], "new");

    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    assert!(near(m["total_volume"].as_f64().unwrap(), 24000.0 + 1000.0));
    // density 1 g/cm3 and volume in mm3: a litre is a kilogram
    assert!(near(m["bodies"][0]["mass_g"].as_f64().unwrap(), 24.0));
    let one = ok(&run(&r, &mut s, "part.measure", json!({"body": "Solid2"}))).clone();
    assert_eq!(one["bodies"].as_array().unwrap().len(), 1);
    assert_eq!(
        code(&run(&r, &mut s, "part.measure", json!({"body": "Nope"}))),
        "unknown_body"
    );
}

#[test]
fn the_kinds_of_primitive_get_their_own_names_and_shapes() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    let made = ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 10, "c": 0}),
    ))
    .clone();
    assert_eq!(made["name"], "Cylinder");
    assert!(near(volume_of(&made), PI * 25.0 * 10.0));
}

#[test]
fn input_that_does_not_fit_is_refused_with_the_field_named() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    let typo = run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "sise": 3}),
    );
    assert_eq!(code(&typo), "invalid_input");
    assert!(
        typo["error"]["message"].as_str().unwrap().contains("sise"),
        "{typo}"
    );
    let kind = run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "pyramid"}),
    );
    assert!(
        kind["error"]["message"]
            .as_str()
            .unwrap()
            .contains("cylinder"),
        "lists the choices: {kind}"
    );
    let bad = run(&r, &mut s, "feature.add_primitive", json!({"a": [1]}));
    assert_eq!(code(&bad), "invalid_input");
    let far = run(&r, &mut s, "feature.add_primitive", json!({"index": 5}));
    assert_eq!(code(&far), "invalid_input");
    let info = ok(&run(&r, &mut s, "document.info", json!({}))).clone();
    assert_eq!(info["features"], json!([]), "nothing was added");
    assert_eq!(
        ok(&run(&r, &mut s, "session.history", json!({})))["undo"],
        json!([])
    );
}

#[test]
fn a_feature_that_does_not_build_is_added_and_says_so() {
    let (r, mut s) = setup();
    part_with_plate_sketch(&r, &mut s);
    let added = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": 1, "distance": 0}),
    );
    let res = ok(&added);
    assert_eq!(res["built"], json!(false));
    assert_eq!(res["error"], "Extrude: distance must be positive");
    assert!(
        added["warnings"][0]
            .as_str()
            .unwrap()
            .contains("does not build")
    );
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(rebuilt["ok"], json!(false));
    assert_eq!(
        rebuilt["features"][1]["error"],
        "Extrude: distance must be positive"
    );
    assert_eq!(rebuilt["errors"][0]["feature"], 2);
}

// --------------------------------------------------------------- sketches and regions

#[test]
fn regions_are_listed_and_picked_by_number() {
    let (r, mut s) = setup();
    part_with_plate_sketch(&r, &mut s);
    let regions = ok(&run(&r, &mut s, "part.regions", json!({"sketch": 1}))).clone();
    let list = regions["regions"].as_array().unwrap();
    assert_eq!(
        list.len(),
        2,
        "the plate with a hole in it, and the disc that fills the hole"
    );
    let area = |i: usize| list[i]["area"].as_f64().unwrap();
    assert!(near(area(0), 2400.0 - PI * 64.0) && near(area(1), PI * 64.0));
    assert_eq!(
        code(&run(&r, &mut s, "part.regions", json!({"sketch": 9}))),
        "unknown_sketch"
    );

    let ring = ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": 1, "distance": 10, "regions": [0]}),
    ))
    .clone();
    assert!(near(volume_of(&ring), (2400.0 - PI * 64.0) * 10.0));
    let stored = ok(&run(
        &r,
        &mut s,
        "feature.get",
        json!({"feature": ring["feature"]}),
    ))
    .clone();
    assert_eq!(stored["feature"]["profiles"][0][0], 1);
    assert!(
        stored["feature"].get("regions").is_none(),
        "regions are turned into points, not stored"
    );

    let both = ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": 1, "distance": 10, "regions": [0, 1], "operation": "new"}),
    ))
    .clone();
    assert_eq!(both["bodies"].as_array().unwrap().len(), 2);
    let out = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": 1, "regions": [7]}),
    );
    assert_eq!(code(&out), "no_such_region");
    assert!(
        out["error"]["message"]
            .as_str()
            .unwrap()
            .contains("2 closed regions")
    );
}

#[test]
fn an_extrude_without_regions_takes_the_whole_sketch_hole_and_all() {
    let (r, mut s) = setup();
    part_with_plate_sketch(&r, &mut s);
    let res = ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": 1, "distance": "h", "extent": "symmetric"}),
    ))
    .clone();
    assert_eq!(res["built"], json!(false), "h is not a parameter yet");
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": 10}),
    ));
    assert!(near(plate_volume(&r, &mut s), (2400.0 - PI * 64.0) * 10.0));
}

// --------------------------------------------------------------- editing

#[test]
fn a_feature_is_edited_field_by_field_and_checked() {
    let (r, mut s) = setup();
    part_with_plate_sketch(&r, &mut s);
    run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": 1, "distance": 10}),
    );
    let base = (2400.0 - PI * 64.0) * 10.0;
    assert!(near(plate_volume(&r, &mut s), base));

    let edited = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": "Extrude", "set": {"distance": 25}}),
    );
    assert!(near(volume_of(ok(&edited)), base * 2.5));
    assert_eq!(
        ok(&run(&r, &mut s, "feature.get", json!({"feature": 2})))["feature"]["distance"],
        "25"
    );

    for (set, why) in [
        (json!({"dist": 3}), "unknown field"),
        (json!({"extent": "warp"}), "unknown choice"),
        (json!({"reversed": "yes"}), "wrong type"),
        (json!({"name": ""}), "empty name"),
        (json!({"suppressed": 1}), "wrong type"),
    ] {
        let e = run(
            &r,
            &mut s,
            "feature.update",
            json!({"feature": 2, "set": set}),
        );
        assert_eq!(code(&e), "invalid_input", "{why}: {e}");
    }
    assert!(
        near(plate_volume(&r, &mut s), base * 2.5),
        "the failed edits changed nothing"
    );

    run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"name": "Plate", "reversed": true}}),
    );
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": "Plate"}))).clone();
    assert_eq!(f["feature"]["reversed"], json!(true));
    let b = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    assert!(
        near(b["bodies"][0]["bbox"]["max"][2].as_f64().unwrap(), 0.0),
        "now below the sketch plane"
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"name": "Other"}),
    );
    let taken = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 3, "set": {"name": "Plate"}}),
    );
    assert_eq!(code(&taken), "name_taken");
    assert!(taken["error"]["hint"].as_str().unwrap().contains("Plate1"));
}

#[test]
fn a_sketch_cannot_be_edited_field_by_field_but_can_be_renamed_and_suppressed() {
    let (r, mut s) = setup();
    part_with_plate_sketch(&r, &mut s);
    let e = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"sketch": {}}}),
    );
    assert_eq!(code(&e), "not_editable");
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"name": "Outline"}}),
    ));
    assert_eq!(
        ok(&run(
            &r,
            &mut s,
            "feature.get",
            json!({"feature": "Outline"})
        ))["index"],
        0
    );
}

#[test]
fn an_old_revolve_keeps_its_old_direction_rule_when_edited() {
    let (r, mut s) = setup();
    part_with_plate_sketch(&r, &mut s);
    let legacy = json!({"id": 2, "name": "Revolve", "type": "revolve", "suppressed": false, "sketch_id": 1,
                        "profiles": [], "angle": "90", "operation": "join", "body_name": "", "axis": "X",
                        "axis_entity": 0, "reversed": false});
    s.document_mut(None)
        .unwrap()
        .model
        .get_mut("features")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(legacy);
    run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"angle": 180}}),
    );
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert_eq!(f["feature"]["angle"], "180");
    assert!(
        f["feature"].get("explicit_direction").is_none(),
        "an edit must not change what the feature means"
    );
    // a new one is explicit
    run(&r, &mut s, "feature.add_revolve", json!({"sketch_id": 1}));
    let n = ok(&run(&r, &mut s, "feature.get", json!({"feature": 3}))).clone();
    assert_eq!(n["feature"]["explicit_direction"], json!(true));
    assert!(n["feature"].get("both").is_none());
}

#[test]
fn features_are_suppressed_moved_and_the_build_can_stop_part_way() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 10, "c": 10, "name": "Base"}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 5, "operation": "new", "name": "Ball"}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 2, "b": 2, "c": 2, "operation": "new", "origin": [50, 0, 0], "name": "Chip"}),
    );
    let count = |s: &mut Session| {
        ok(&run(&r, s, "part.rebuild", json!({})))["bodies"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(count(&mut s), 3);

    let off = run(&r, &mut s, "feature.suppress", json!({"feature": "Ball"}));
    assert_eq!(ok(&off)["bodies"].as_array().unwrap().len(), 2);
    assert_eq!(count(&mut s), 2);
    run(
        &r,
        &mut s,
        "feature.suppress",
        json!({"feature": "Ball", "suppressed": false}),
    );
    assert_eq!(count(&mut s), 3);

    let moved = run(
        &r,
        &mut s,
        "feature.move",
        json!({"feature": "Chip", "index": 0}),
    );
    ok(&moved);
    let order: Vec<String> = ok(&run(&r, &mut s, "document.info", json!({})))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(order, ["Chip", "Base", "Ball"]);
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.move",
            json!({"feature": "Chip", "index": 9})
        )),
        "invalid_input"
    );

    let rolled = run(&r, &mut s, "part.rollback", json!({"index": 1}));
    assert_eq!(ok(&rolled)["built_features"], 1);
    assert_eq!(count(&mut s), 1);
    run(&r, &mut s, "part.rollback", json!({}));
    // in the new order Chip is the first solid, so it becomes the body, and Base (a join) joins it:
    // what a feature means depends on its place in the list
    assert_eq!(count(&mut s), 2);
    assert_eq!(
        code(&run(&r, &mut s, "part.rollback", json!({"index": 99}))),
        "invalid_input"
    );
}

#[test]
fn removing_a_feature_that_others_use_is_refused_unless_forced() {
    let (r, mut s) = setup();
    part_with_plate_sketch(&r, &mut s);
    run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": 1, "distance": 10, "regions": [0]}),
    );
    let refused = run(&r, &mut s, "feature.remove", json!({"feature": 1}));
    assert_eq!(code(&refused), "has_dependents");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Extrude")
    );
    assert_eq!(refused["error"]["details"]["dependents"][0], "2 (Extrude)");
    let forced = run(
        &r,
        &mut s,
        "feature.remove",
        json!({"feature": 1, "force": true}),
    );
    assert_eq!(forced["ok"], json!(true));
    assert!(forced["warnings"][0].as_str().unwrap().contains("Extrude"));
    assert_eq!(
        ok(&forced)["errors"][0]["feature"],
        2,
        "the extrude is left without its sketch"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.remove",
            json!({"feature": "Gone"})
        )),
        "unknown_feature"
    );
    // a plain feature goes without ceremony
    ok(&run(&r, &mut s, "feature.remove", json!({"feature": 2})));
    assert_eq!(
        ok(&run(&r, &mut s, "document.info", json!({})))["features"],
        json!([])
    );
}

#[test]
fn removing_a_feature_takes_it_out_of_the_patterns_and_mirrors_that_copied_it() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 100, "b": 60, "c": 10}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 10, "origin": [10, 10, 10]}),
    );
    run(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"parents": [2], "count1": 3, "spacing1": 20}),
    );
    let before = plate_volume(&r, &mut s);
    assert!(near(before, 60000.0 + 3.0 * PI * 160.0));
    let blocked = run(&r, &mut s, "feature.remove", json!({"feature": 2}));
    assert_eq!(code(&blocked), "has_dependents");
    run(
        &r,
        &mut s,
        "feature.remove",
        json!({"feature": 2, "force": true}),
    );
    let pat = ok(&run(&r, &mut s, "feature.get", json!({"feature": 3}))).clone();
    assert_eq!(pat["feature"]["parents"], json!([]));
}

// --------------------------------------------------------------- parameters

#[test]
fn parameters_drive_the_features_that_read_them() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    let first = run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": 20}),
    );
    assert_eq!(ok(&first)["parameters"][0]["value"], 20.0);
    run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "w / 2", "unit": "mm", "comment": "half"}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": "w", "b": "w", "c": "h"}),
    );
    assert!(near(plate_volume(&r, &mut s), 20.0 * 20.0 * 10.0));
    let changed = run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": "30"}),
    );
    assert!(
        near(volume_of(ok(&changed)), 30.0 * 30.0 * 15.0),
        "the answer shows the part rebuilt"
    );
    let list = ok(&run(&r, &mut s, "param.list", json!({}))).clone();
    assert_eq!(list["parameters"][1]["comment"], "half");
    assert_eq!(list["parameters"][1]["value"], 15.0);

    for (args, why) in [
        (json!({"name": "1bad", "expression": 1}), "name"),
        (json!({"name": "pi", "expression": 1}), "reserved"),
        (json!({"name": "x", "expression": "1 +"}), "expression"),
    ] {
        let e = run(&r, &mut s, "param.set", args);
        assert!(
            !e["ok"].as_bool().unwrap() || e["warnings"].as_array().is_some_and(|w| !w.is_empty()),
            "{why}: {e}"
        );
    }
}

#[test]
fn a_parameter_with_an_error_is_reported_not_hidden() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    let made = run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "a", "expression": "b + 1"}),
    );
    assert_eq!(made["ok"], json!(true));
    assert!(
        made["warnings"][0]
            .as_str()
            .unwrap()
            .contains("`a` has an error"),
        "{made}"
    );
    assert!(ok(&made)["parameters"][0]["error"].is_string());
}

#[test]
fn renaming_and_removing_parameters_look_after_what_uses_them() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": 20}),
    );
    run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "d", "expression": "w * 2"}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": "w", "b": 10, "c": 10}),
    );

    let renamed = run(
        &r,
        &mut s,
        "param.rename",
        json!({"name": "w", "new_name": "width"}),
    );
    assert_eq!(ok(&renamed)["parameters"][1]["expression"], "width * 2");
    assert!(
        renamed["warnings"][0].as_str().unwrap().contains("Box"),
        "the feature still says w: {renamed}"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "param.rename",
            json!({"name": "width", "new_name": "d"})
        )),
        "invalid_input"
    );

    let blocked = run(&r, &mut s, "param.remove", json!({"name": "width"}));
    assert_eq!(code(&blocked), "has_dependents");
    let forced = run(
        &r,
        &mut s,
        "param.remove",
        json!({"name": "width", "force": true}),
    );
    assert_eq!(forced["ok"], json!(true));
    assert_eq!(
        code(&run(&r, &mut s, "param.remove", json!({"name": "ghost"}))),
        "unknown_parameter"
    );
}

// --------------------------------------------------------------- history, caching, kinds

#[test]
fn every_change_is_one_undo_step_and_a_group_is_one_together() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 10, "c": 10}),
    );
    let v1 = plate_volume(&r, &mut s);
    run(
        &r,
        &mut s,
        "session.begin_group",
        json!({"label": "Add two"}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 4, "operation": "new"}),
    );
    run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "x", "expression": 1}),
    );
    run(&r, &mut s, "session.end_group", json!({}));
    assert_eq!(
        ok(&run(&r, &mut s, "document.info", json!({})))["features"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(
        ok(&run(&r, &mut s, "document.info", json!({})))["features"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ok(&run(&r, &mut s, "param.list", json!({})))["parameters"],
        json!([])
    );
    assert!(
        near(plate_volume(&r, &mut s), v1),
        "rebuilt from the restored part, not remembered"
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(
        ok(&run(&r, &mut s, "part.rebuild", json!({})))["bodies"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn the_rebuild_is_remembered_only_while_the_part_is_unchanged() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 10, "c": 10}),
    );
    let a = plate_volume(&r, &mut s);
    let again = plate_volume(&r, &mut s);
    assert_eq!(a, again);
    run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"a": 20}}),
    );
    let b = plate_volume(&r, &mut s);
    assert!(near(b, 2.0 * a));
    run(&r, &mut s, "session.undo", json!({}));
    assert!(
        near(plate_volume(&r, &mut s), a),
        "undo gives the old part, whatever was remembered"
    );
    run(&r, &mut s, "session.redo", json!({}));
    assert!(near(plate_volume(&r, &mut s), b));
}

#[test]
fn only_parts_are_built() {
    let (r, mut s) = setup();
    s.add_document(Document::new(DocKind::Assembly), None);
    for name in ["part.rebuild", "part.measure"] {
        assert_eq!(
            code(&run(&r, &mut s, name, json!({}))),
            "not_a_part",
            "{name}"
        );
    }
    // an assembly has parameters of its own (its constraints take expressions over them)...
    assert_eq!(run(&r, &mut s, "param.list", json!({}))["ok"], true);
    // ...and a drawing has none
    s.add_document(Document::new(DocKind::Drawing), None);
    assert_eq!(
        code(&run(&r, &mut s, "param.list", json!({}))),
        "not_a_part"
    );
    let e = run(&r, &mut s, "feature.add_primitive", json!({}));
    assert_eq!(code(&e), "not_a_part");
    assert_eq!(
        code(&run(&r, &mut s, "feature.get", json!({"feature": 1}))),
        "not_a_part"
    );
}

#[test]
fn an_old_document_is_rebuilt_and_extended_through_commands() {
    let (r, mut s) = setup();
    let boom = root().join("oracle/examples/excavator/Boom.pdat");
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": boom.display().to_string()}),
    ));
    let base = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(base["ok"], json!(true));
    let v = base["bodies"][0]["volume"].as_f64().unwrap();
    assert!(near(v, 169_440_087.124), "{v}");
    let added = ok(&run(&r, &mut s, "feature.add_primitive", json!({"kind": "box", "a": 10, "b": 10, "c": 10, "operation": "new", "origin": [0, 0, 5000]}))).clone();
    assert_eq!(added["feature"], 16, "ids go on from the file's own");
    assert_eq!(added["bodies"].as_array().unwrap().len(), 2);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(plate_volume(&r, &mut s), v));
}

#[test]
fn every_part_command_has_a_schema_an_agent_can_read() {
    let (r, mut s) = setup();
    let all = ok(&run(&r, &mut s, "commands.list", json!({"module": "part"}))).clone();
    let list = all["commands"].as_array().unwrap();
    let names: Vec<&str> = list.iter().map(|c| c["name"].as_str().unwrap()).collect();
    for n in [
        "part.new",
        "part.rebuild",
        "part.measure",
        "part.regions",
        "part.rollback",
        "feature.add_extrude",
        "feature.add_hole",
        "feature.update",
        "feature.remove",
        "feature.get",
        "param.set",
    ] {
        assert!(names.contains(&n), "{n}");
    }
    for c in list {
        assert!(
            c["description"].as_str().unwrap().len() > 20,
            "{}",
            c["name"]
        );
        assert_eq!(c["input_schema"]["type"], "object", "{}", c["name"]);
    }
    let extrude = list
        .iter()
        .find(|c| c["name"] == "feature.add_extrude")
        .unwrap();
    let props = &extrude["input_schema"]["properties"];
    for p in [
        "doc",
        "name",
        "index",
        "sketch_id",
        "regions",
        "distance",
        "extent",
        "operation",
        "taper",
    ] {
        assert!(props.get(p).is_some(), "extrude lacks {p}: {props}");
    }
    assert!(
        props["regions"]["description"]
            .as_str()
            .unwrap()
            .contains("part.regions")
    );
    assert_eq!(
        extrude["input_schema"]["$defs"]["Expr"]["type"],
        json!(["string", "number"])
    );
    assert!(props["distance"].to_string().contains("Expr"));
    assert_eq!(extrude["kind"], "write");
}

#[test]
fn a_feature_can_be_put_at_a_chosen_place_in_the_list() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    run(&r, &mut s, "feature.add_primitive", json!({"name": "Last"}));
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"name": "First", "index": 0}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"name": "Middle", "index": 1}),
    );
    let names: Vec<String> = ok(&run(&r, &mut s, "document.info", json!({})))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, ["First", "Middle", "Last"]);
    let ids: Vec<i64> = ok(&run(&r, &mut s, "document.info", json!({})))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_i64().unwrap())
        .collect();
    assert_eq!(
        ids,
        [2, 3, 1],
        "an id belongs to the feature, not to its place"
    );
}

#[test]
fn a_sweep_depends_on_both_its_sketches() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    let profile = sketch_feature(1, "XY", json!([circle([0.0, 0.0], 5.0)]));
    let path = sketch_feature(
        2,
        "XZ",
        json!([{"op": "line", "p1": [0.0, 0.0], "p2": [0.0, 40.0]}]),
    );
    let model = &mut s.document_mut(None).unwrap().model;
    model.insert("features".into(), json!([profile, path]));
    model.insert("next_id".into(), json!(3));
    let swept = ok(&run(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"sketch_id": 1, "path_id": 2}),
    ))
    .clone();
    assert!(near(volume_of(&swept), PI * 25.0 * 40.0));
    let on_path = run(&r, &mut s, "feature.remove", json!({"feature": 2}));
    assert_eq!(code(&on_path), "has_dependents");
    let on_profile = run(&r, &mut s, "feature.remove", json!({"feature": 1}));
    assert_eq!(code(&on_profile), "has_dependents");
    // a loft depends on all its sections, and a hole on its sketch
    run(&r, &mut s, "feature.remove", json!({"feature": 3}));
    run(&r, &mut s, "feature.add_loft", json!({"sections": [1, 2]}));
    assert_eq!(
        code(&run(&r, &mut s, "feature.remove", json!({"feature": 2}))),
        "has_dependents"
    );
}

#[test]
fn changing_a_parameter_keeps_its_unit_and_comment_unless_given_new_ones() {
    let (r, mut s) = setup();
    run(&r, &mut s, "part.new", json!({}));
    run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "angle", "expression": 30, "unit": "deg", "comment": "tilt"}),
    );
    let kept = ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "angle", "expression": 45}),
    ))
    .clone();
    assert_eq!(kept["parameters"][0]["unit"], "deg");
    assert_eq!(kept["parameters"][0]["comment"], "tilt");
    assert_eq!(kept["parameters"][0]["value"], 45.0);
    let changed = ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "angle", "expression": 45, "unit": "rad", "comment": "lean"}),
    ))
    .clone();
    assert_eq!(changed["parameters"][0]["unit"], "rad");
    assert_eq!(changed["parameters"][0]["comment"], "lean");
}
