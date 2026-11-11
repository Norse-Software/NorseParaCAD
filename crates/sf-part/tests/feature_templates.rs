#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Feature templates: a sketch and an extrude saved with their parameters, inserted twice with
//! different values. Every expected volume is worked out here from the sizes.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    r
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5 * b.abs().max(1.0)
}

fn folder(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf_templates_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn volumes(r: &CommandRegistry, s: &mut Session) -> Vec<f64> {
    bodies(r, s)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect()
}

/// A part with parameters w, d, h and a w x d rectangle on XY, extruded h as a body of its own.
/// Returns the session and the ids of the sketch and the extrude.
fn boss_part(r: &CommandRegistry) -> (Session, i64, i64) {
    let mut s = Session::new();
    ok(&run(r, &mut s, "part.new", json!({})));
    for (n, v) in [("w", 40), ("d", 20), ("h", 10)] {
        ok(&run(
            r,
            &mut s,
            "param.set",
            json!({"name": n, "expression": v}),
        ));
    }
    let sk = ok(&run(r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    let rect = ok(&run(
        r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    ))
    .clone();
    let pts: Vec<u64> = rect["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap())
        .collect();
    let origin = ok(&run(r, &mut s, "sketch.info", json!({"sketch": sk})))["points"][0]["id"]
        .as_u64()
        .unwrap();
    for c in [
        json!({"kind": "coincident", "points": [pts[0], origin]}),
        json!({"kind": "distance_x", "points": [pts[0], pts[1]], "expression": "w"}),
        json!({"kind": "distance_y", "points": [pts[1], pts[2]], "expression": "d"}),
    ] {
        let mut a = c;
        a["sketch"] = json!(sk);
        ok(&run(r, &mut s, "sketch.constrain", a));
    }
    let ex = ok(&run(
        r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": "h", "operation": "new"}),
    ))["feature"]
        .as_i64()
        .unwrap();
    (s, sk, ex)
}

fn save_boss(r: &CommandRegistry, s: &mut Session, dir: &std::path::Path) -> Value {
    run(
        r,
        s,
        "feature.template_save",
        json!({"features": ["Sketch", "Extrude"], "name": "Boss", "description": "A block",
               "folder": dir.display().to_string()}),
    )
}

#[test]
fn saving_lists_the_parameters_the_features_use_and_one_input_for_the_sketch() {
    let r = registry();
    let dir = folder("save");
    let (mut s, _, _) = boss_part(&r);
    let out = save_boss(&r, &mut s, &dir);
    let t = ok(&out);
    let names: Vec<&str> = t["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["w", "d", "h"], "{out}");
    assert_eq!(t["parameters"][0]["default"], json!("40"));
    assert_eq!(t["inputs"].as_array().unwrap().len(), 1);
    assert_eq!(t["inputs"][0]["default"], json!("XY"));
    assert!(dir.join("Boss.sftemplate").is_file());
    let listed = run(
        &r,
        &mut s,
        "feature.template_list",
        json!({"folder": dir.display().to_string()}),
    );
    assert_eq!(
        ok(&listed)["templates"][0]["name"],
        json!("Boss"),
        "{listed}"
    );
    assert_eq!(ok(&listed)["templates"][0]["description"], json!("A block"));
    // the same name again is refused unless asked for
    let again = save_boss(&r, &mut s, &dir);
    assert_eq!(again["error"]["code"], json!("template_exists"), "{again}");
}

#[test]
fn inserted_twice_with_different_values_the_volumes_follow_the_formula() {
    let r = registry();
    let dir = folder("twice");
    let (mut s, _, _) = boss_part(&r);
    ok(&save_boss(&r, &mut s, &dir));
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    let f = dir.display().to_string();
    let a = run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Boss", "folder": f, "values": {"w": 30, "d": 10, "h": 5}, "inputs": {"Sketch": "XY"}}),
    );
    assert_eq!(ok(&a)["group"], json!("Boss"), "{a}");
    assert!(
        ok(&a)["features"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["built"] == json!(true)),
        "{a}"
    );
    let b = run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Boss", "folder": f, "values": {"w": 12, "d": "2 * 5", "h": 7}, "inputs": {"Sketch": "XZ"}}),
    );
    assert_eq!(ok(&b)["group"], json!("Boss2"), "{b}");
    let mut v = volumes(&r, &mut t);
    v.sort_by(f64::total_cmp);
    let mut want = vec![30.0 * 10.0 * 5.0, 12.0 * 10.0 * 7.0];
    want.sort_by(f64::total_cmp);
    assert_eq!(v.len(), 2, "{v:?}");
    for (x, y) in v.iter().zip(&want) {
        assert!(near(*x, *y), "{v:?} vs {want:?}");
    }
    // the first block stands on the XY plane: 30 along x, 10 along y, 5 up
    let blocks = bodies(&r, &mut t);
    let first = blocks
        .iter()
        .find(|b| near(b["volume"].as_f64().unwrap(), 1500.0))
        .expect("the first block");
    let span = |b: &Value, k: usize| {
        b["bbox"]["max"][k].as_f64().unwrap() - b["bbox"]["min"][k].as_f64().unwrap()
    };
    assert!((span(first, 0) - 30.0).abs() < 1e-4, "{first}");
    assert!((span(first, 1) - 10.0).abs() < 1e-4, "{first}");
    assert!((span(first, 2) - 5.0).abs() < 1e-4, "{first}");
    // the second on the XZ plane: 12 along x, 10 along z, 7 along y
    let second = blocks
        .iter()
        .find(|b| near(b["volume"].as_f64().unwrap(), 840.0))
        .expect("the second block");
    assert!((span(second, 0) - 12.0).abs() < 1e-4, "{second}");
    assert!((span(second, 1) - 7.0).abs() < 1e-4, "{second}");
    assert!((span(second, 2) - 10.0).abs() < 1e-4, "{second}");
    // the parameters of the two insertions are apart
    let p = ok(&run(&r, &mut t, "param.list", json!({})))["parameters"].clone();
    let names: Vec<&str> = p
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"Boss_w") && names.contains(&"Boss2_w"),
        "{names:?}"
    );
}

#[test]
fn a_parameter_the_features_do_not_use_can_be_offered_too() {
    let r = registry();
    let dir = folder("extra_param");
    let (mut s, _, _) = boss_part(&r);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "spare", "expression": 3}),
    ));
    let out = run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": ["Sketch", "Extrude"], "name": "Spare", "folder": dir.display().to_string(),
               "parameters": ["spare"]}),
    );
    let names: Vec<&str> = ok(&out)["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"spare"), "{out}");
    let bad = run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": ["Sketch", "Extrude"], "name": "Bad", "folder": dir.display().to_string(),
               "parameters": ["nope"]}),
    );
    assert_eq!(bad["error"]["code"], json!("unknown_parameter"), "{bad}");
}

#[test]
fn defaults_are_used_for_what_is_left_out() {
    let r = registry();
    let dir = folder("defaults");
    let (mut s, _, _) = boss_part(&r);
    ok(&save_boss(&r, &mut s, &dir));
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    ok(&run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Boss", "folder": dir.display().to_string()}),
    ));
    assert!(near(volumes(&r, &mut t)[0], 40.0 * 20.0 * 10.0));
}

#[test]
fn inserted_features_keep_working_after_a_parameter_changes() {
    let r = registry();
    let dir = folder("rebuild");
    let (mut s, _, _) = boss_part(&r);
    ok(&save_boss(&r, &mut s, &dir));
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    ok(&run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Boss", "folder": dir.display().to_string(), "values": {"w": 30}}),
    ));
    assert!(near(volumes(&r, &mut t)[0], 30.0 * 20.0 * 10.0));
    ok(&run(
        &r,
        &mut t,
        "param.set",
        json!({"name": "Boss_w", "expression": 50}),
    ));
    ok(&run(
        &r,
        &mut t,
        "param.set",
        json!({"name": "Boss_h", "expression": 4}),
    ));
    assert!(near(volumes(&r, &mut t)[0], 50.0 * 20.0 * 4.0));
    // a value may follow a parameter of the part
    ok(&run(
        &r,
        &mut t,
        "param.set",
        json!({"name": "k", "expression": 3}),
    ));
    ok(&run(
        &r,
        &mut t,
        "param.set",
        json!({"name": "Boss_d", "expression": "k * 5"}),
    ));
    assert!(near(volumes(&r, &mut t)[0], 50.0 * 15.0 * 4.0));
}

#[test]
fn a_literal_can_be_lifted_into_a_parameter() {
    let r = registry();
    let dir = folder("lift");
    let (mut s, _, _) = boss_part(&r);
    // the extrude's distance is `h`; a second extrude with a plain number is lifted
    let out = run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": ["Sketch", "Extrude"], "name": "Lifted", "folder": dir.display().to_string(),
               "lift": ["Extrude.distance=depth"]}),
    );
    let names: Vec<&str> = ok(&out)["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"depth") && !names.contains(&"h"), "{out}");
    assert_eq!(
        ok(&out)["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "depth")
            .unwrap()["default"],
        json!("h")
    );
}

#[test]
fn a_literal_value_becomes_a_parameter_with_that_default() {
    let r = registry();
    let dir = folder("lift2");
    let mut s = Session::new();
    ok(&run(&r, &mut s, "part.new", json!({})));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 5}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 8, "operation": "new"}),
    ));
    let out = run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": [sk, "Extrude"], "name": "Pin", "folder": dir.display().to_string(),
               "lift": ["Extrude.distance=length"]}),
    );
    assert_eq!(ok(&out)["parameters"][0]["name"], json!("length"), "{out}");
    assert_eq!(ok(&out)["parameters"][0]["default"], json!("8"));
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    ok(&run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Pin", "folder": dir.display().to_string(), "values": {"length": 20}}),
    ));
    assert!(near(
        volumes(&r, &mut t)[0],
        std::f64::consts::PI * 25.0 * 20.0
    ));
}

#[test]
fn undo_redo_save_and_reopen() {
    let r = registry();
    let dir = folder("undo");
    let (mut s, _, _) = boss_part(&r);
    ok(&save_boss(&r, &mut s, &dir));
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    ok(&run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Boss", "folder": dir.display().to_string(), "values": {"w": 30, "h": 5}}),
    ));
    ok(&run(&r, &mut t, "session.undo", json!({})));
    assert!(bodies(&r, &mut t).is_empty());
    let p = ok(&run(&r, &mut t, "param.list", json!({})))["parameters"].clone();
    assert!(
        p.as_array().unwrap().is_empty(),
        "undo took the parameters too: {p}"
    );
    ok(&run(&r, &mut t, "session.redo", json!({})));
    assert!(near(volumes(&r, &mut t)[0], 30.0 * 20.0 * 5.0));
    let file = dir.join("boss_part.sforge");
    ok(&run(
        &r,
        &mut t,
        "document.save",
        json!({"path": file.display().to_string()}),
    ));
    let mut u = Session::new();
    ok(&run(
        &r,
        &mut u,
        "document.open",
        json!({"path": file.display().to_string()}),
    ));
    assert!(near(volumes(&r, &mut u)[0], 30.0 * 20.0 * 5.0));
    ok(&run(
        &r,
        &mut u,
        "param.set",
        json!({"name": "Boss_w", "expression": 60}),
    ));
    assert!(
        near(volumes(&r, &mut u)[0], 60.0 * 20.0 * 5.0),
        "the reopened features follow their parameters"
    );
    // the group name is kept in the file
    let info = ok(&run(
        &r,
        &mut u,
        "feature.get",
        json!({"feature": "Boss Extrude"}),
    ))
    .clone();
    assert_eq!(info["feature"]["group"], json!("Boss"), "{info}");
}

#[test]
fn a_sketch_can_be_placed_on_a_face_of_the_part() {
    let r = registry();
    let dir = folder("face");
    let (mut s, _, _) = boss_part(&r);
    ok(&run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": ["Sketch", "Extrude"], "name": "Pad", "folder": dir.display().to_string()}),
    ));
    // a 100 x 100 x 10 plate, and the pad inserted on its top face (z = 10), joined
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    ok(&run(
        &r,
        &mut t,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": 10}),
    ));
    let out = run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Pad", "folder": dir.display().to_string(),
               "values": {"w": 20, "d": 10, "h": 6},
               "inputs": {"Sketch": {"near": [50, 50, 10]}}}),
    );
    assert!(
        ok(&out)["features"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["built"] == json!(true)),
        "{out}"
    );
    // the extrude made a separate body (operation new): the pad stands on the top face
    let b = bodies(&r, &mut t);
    assert_eq!(b.len(), 2, "{b:?}");
    let pad = b
        .iter()
        .find(|x| near(x["volume"].as_f64().unwrap(), 20.0 * 10.0 * 6.0))
        .expect("the pad");
    let zmin = pad["bbox"]["min"][2].as_f64().unwrap();
    let zmax = pad["bbox"]["max"][2].as_f64().unwrap();
    assert!((zmax - zmin - 6.0).abs() < 1e-4, "{pad}");
    assert!(
        (zmin - 10.0).abs() < 1e-4 || (zmax - 10.0).abs() < 1e-4,
        "starts at the face: {pad}"
    );
}

#[test]
fn a_template_with_a_work_plane_keeps_its_own_plane() {
    let r = registry();
    let dir = folder("workplane");
    let mut s = Session::new();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "lift", "expression": 15}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": "lift"}),
    ));
    let sk = ok(&run(
        &r,
        &mut s,
        "sketch.new",
        json!({"plane": "Work Plane"}),
    ))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 10]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 3, "operation": "new"}),
    ));
    let wp = s_features(&r, &mut s);
    let out = run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": wp, "name": "Lifted Slab", "folder": dir.display().to_string()}),
    );
    assert_eq!(ok(&out)["inputs"].as_array().unwrap().len(), 0, "{out}");
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    ok(&run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Lifted Slab", "folder": dir.display().to_string(), "values": {"lift": 25}}),
    ));
    ok(&run(
        &r,
        &mut t,
        "feature.template_insert",
        json!({"template": "Lifted Slab", "folder": dir.display().to_string(), "values": {"lift": 40}}),
    ));
    let b = bodies(&r, &mut t);
    let mut zs: Vec<f64> = b
        .iter()
        .map(|x| x["bbox"]["min"][2].as_f64().unwrap())
        .collect();
    zs.sort_by(f64::total_cmp);
    assert!(
        (zs[0] - 25.0).abs() < 1e-4 && (zs[1] - 40.0).abs() < 1e-4,
        "{zs:?}"
    );
}

fn s_features(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    ok(&run(r, s, "part.rebuild", json!({})))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn bad_requests_are_refused_with_a_reason() {
    let r = registry();
    let dir = folder("bad");
    let (mut s, _, _) = boss_part(&r);
    let f = dir.display().to_string();
    // an extrude without its sketch
    let out = run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": ["Extrude"], "name": "X", "folder": f}),
    );
    assert_eq!(out["ok"], json!(false), "{out}");
    assert!(
        out["error"]["message"].as_str().unwrap().contains("Sketch"),
        "{out}"
    );
    ok(&save_boss(&r, &mut s, &dir));
    let mut t = Session::new();
    ok(&run(&r, &mut t, "part.new", json!({})));
    for (args, code) in [
        (json!({"template": "Nope", "folder": f}), "unknown_template"),
        (
            json!({"template": "Boss", "folder": f, "values": {"zz": 1}}),
            "unknown_parameter",
        ),
        (
            json!({"template": "Boss", "folder": f, "inputs": {"Sketch": "NoSuchPlane"}}),
            "unknown_plane",
        ),
        (
            json!({"template": "Boss", "folder": f, "values": {"w": "1 +"}}),
            "invalid_input",
        ),
    ] {
        let out = run(&r, &mut t, "feature.template_insert", args.clone());
        assert_eq!(out["error"]["code"], json!(code), "{args} {out}");
    }
    // nothing was left behind by the refusals
    assert!(
        ok(&run(&r, &mut t, "param.list", json!({})))["parameters"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn deleting_removes_the_file() {
    let r = registry();
    let dir = folder("delete");
    let (mut s, _, _) = boss_part(&r);
    ok(&save_boss(&r, &mut s, &dir));
    let out = run(
        &r,
        &mut s,
        "feature.template_delete",
        json!({"name": "boss", "folder": dir.display().to_string()}),
    );
    assert_eq!(ok(&out)["deleted"], json!("Boss"), "{out}");
    assert!(!dir.join("Boss.sftemplate").exists());
    let listed = run(
        &r,
        &mut s,
        "feature.template_list",
        json!({"folder": dir.display().to_string()}),
    );
    assert!(ok(&listed)["templates"].as_array().unwrap().is_empty());
}
