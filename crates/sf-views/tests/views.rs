#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Saved views and user cameras (`view.save`, `view.camera_create`, `view.restore`, `view.rename`,
//! `view.delete`, `view.list`, `view.set_home`, `view.standard`). The numbers in the expectations
//! are worked out by hand: a camera at the eye (300, -300, 200) looking at the origin is
//! 300^2 + 300^2 + 200^2 = 220000 away squared, and so on.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_views::register(&mut r);
    r
}

fn project(name: &str) -> (Rc<CommandRegistry>, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-views-{}-{name}", std::process::id()));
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

/// The model of a saved file: the JSON member `model/document.json` of its archive.
fn model_of(file: &std::path::Path) -> Value {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    let mut text = String::new();
    z.by_name("model/document.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn near3(a: &Value, b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i].as_f64().unwrap(), b[i]))
}

const CAM: &str = r#"{"target": [10, 20, 30], "distance": 250, "towards": [0, 3, 4], "up": [0, 0, 1],
                      "perspective": false, "fov_deg": 50}"#;

fn cam() -> Value {
    serde_json::from_str(CAM).unwrap()
}

#[test]
fn a_saved_view_comes_back_as_it_was_saved() {
    let (r, mut s, _) = project("restore");
    ok(&run(&r, &mut s, "part.new", json!({})));
    let a = run(
        &r,
        &mut s,
        "view.save",
        json!({"name": "Detail", "camera": cam()}),
    );
    assert_eq!(ok(&a)["replaced"], json!(false));
    let v = &run(&r, &mut s, "view.restore", json!({"name": "Detail"}))["result"]["view"];
    // towards (0, 3, 4) is made a unit vector: (0, 0.6, 0.8); up (0, 0, 1) square to it:
    // (0,0,1) - 0.8 * (0, 0.6, 0.8) = (0, -0.48, 0.36), length 0.6, so (0, -0.8, 0.6)
    assert!(near3(&v["target"], [10.0, 20.0, 30.0]));
    assert!(near(v["distance"].as_f64().unwrap(), 250.0));
    assert!(near3(&v["towards"], [0.0, 0.6, 0.8]));
    assert!(near3(&v["up"], [0.0, -0.8, 0.6]));
    assert_eq!(v["perspective"], json!(false));
    assert!(near(v["fov_deg"].as_f64().unwrap(), 50.0));
    // the eye is the target plus 250 along towards: (10, 20 + 150, 30 + 200)
    assert!(near3(&v["eye"], [10.0, 170.0, 230.0]));
    assert_eq!(v["user_camera"], json!(false));
}

#[test]
fn a_user_camera_is_made_from_the_eye_and_the_target() {
    let (r, mut s, _) = project("camera");
    ok(&run(&r, &mut s, "part.new", json!({})));
    let a = run(
        &r,
        &mut s,
        "view.camera_create",
        json!({"name": "Inspector", "eye": [300, -300, 200], "target": [0, 0, 0], "fov_deg": 60}),
    );
    let c = &ok(&a)["camera"];
    // 300^2 + 300^2 + 200^2 = 220000: the distance is sqrt(220000) = 469.0415...
    let d = 220000f64.sqrt();
    assert!(near(c["distance"].as_f64().unwrap(), d));
    assert!(near3(&c["towards"], [300.0 / d, -300.0 / d, 200.0 / d]));
    assert!(near(c["fov_deg"].as_f64().unwrap(), 60.0));
    assert_eq!(c["perspective"], json!(true));
    assert_eq!(c["user_camera"], json!(true));
    // up is square to the line of sight and has a positive Z part
    let up: Vec<f64> = (0..3).map(|i| c["up"][i].as_f64().unwrap()).collect();
    let t: Vec<f64> = (0..3).map(|i| c["towards"][i].as_f64().unwrap()).collect();
    let dotp: f64 = (0..3).map(|i| up[i] * t[i]).sum();
    assert!(dotp.abs() < 1e-9);
    assert!(up[2] > 0.0);
    // it is restored like any view, as a camera of the same numbers
    let v = &run(&r, &mut s, "view.restore", json!({"name": "Inspector"}))["result"]["view"];
    assert!(near3(&v["eye"], [300.0, -300.0, 200.0]));
    // bad input is refused with a reason
    for bad in [
        json!({"name": "x", "eye": [1, 1, 1], "target": [1, 1, 1]}),
        json!({"name": "x", "eye": [1, 1, 1], "target": [0, 0, 0], "fov_deg": 2}),
        json!({"name": "x", "eye": [1, 1, 1], "target": [0, 0, 0], "fov_deg": 170}),
        json!({"name": "  ", "eye": [1, 1, 1], "target": [0, 0, 0]}),
    ] {
        assert_eq!(
            code(&run(&r, &mut s, "view.camera_create", bad)),
            "invalid_input"
        );
    }
}

#[test]
fn rename_delete_and_replace_keep_the_order_and_the_names_straight() {
    let (r, mut s, _) = project("rename");
    ok(&run(&r, &mut s, "part.new", json!({})));
    for n in ["A", "B", "C"] {
        ok(&run(
            &r,
            &mut s,
            "view.save",
            json!({"name": n, "camera": cam()}),
        ));
    }
    let names = |s: &mut Session| -> Vec<String> {
        run(&r, s, "view.list", json!({}))["result"]["views"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&mut s), ["A", "B", "C"]);
    // a name that is taken is refused, the one it has is kept
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "view.rename",
            json!({"name": "A", "new_name": "C"})
        )),
        "name_taken"
    );
    ok(&run(
        &r,
        &mut s,
        "view.rename",
        json!({"name": "B", "new_name": " Middle "}),
    ));
    assert_eq!(names(&mut s), ["A", "Middle", "C"]);
    // saving under a name that exists replaces it where it stands
    let again = run(
        &r,
        &mut s,
        "view.save",
        json!({"name": "A", "camera": cam()}),
    );
    assert_eq!(ok(&again)["replaced"], json!(true));
    assert_eq!(names(&mut s), ["A", "Middle", "C"]);
    ok(&run(&r, &mut s, "view.delete", json!({"name": "Middle"})));
    assert_eq!(names(&mut s), ["A", "C"]);
    assert_eq!(
        code(&run(&r, &mut s, "view.delete", json!({"name": "Middle"}))),
        "unknown_view"
    );
    assert_eq!(
        code(&run(&r, &mut s, "view.restore", json!({"name": "B"}))),
        "unknown_view"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "view.rename",
            json!({"name": "nope", "new_name": "Z"})
        )),
        "unknown_view"
    );
}

#[test]
fn one_undo_step_takes_a_save_back() {
    let (r, mut s, _) = project("undo");
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "view.save",
        json!({"name": "A", "camera": cam()}),
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let l = run(&r, &mut s, "view.list", json!({}));
    assert_eq!(ok(&l)["views"], json!([]));
}

/// The file: saved views, a user camera and a home view are written under `views`, a file that
/// has none has no such key (so an old file is read as before), and after save, close and open
/// everything is as it was.
#[test]
fn views_survive_save_and_reopen_and_old_files_load() {
    let (r, mut s, dir) = project("roundtrip");
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    ));
    // a file written before there were saved views has no `views` key
    let saved = ok(&run(&r, &mut s, "document.save", json!({"path": "plain"}))).clone();
    let doc = saved["doc"].as_str().unwrap().to_owned();
    let file = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.file_stem().and_then(|f| f.to_str()) == Some("plain"))
        .expect("the saved file");
    assert!(
        model_of(&file).get("views").is_none(),
        "no views key before any is saved"
    );
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    // opened: no views, and the part is as it was
    let o = ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": file.to_str().unwrap()}),
    ))
    .clone();
    let doc = o["doc"].as_str().unwrap().to_owned();
    let l = run(&r, &mut s, "view.list", json!({"doc": doc}));
    assert_eq!(ok(&l)["views"], json!([]));
    assert_eq!(ok(&l)["home"], Value::Null);
    // now save two views, a user camera and a home view
    ok(&run(
        &r,
        &mut s,
        "view.save",
        json!({"doc": doc, "name": "Detail", "camera": cam()}),
    ));
    ok(&run(
        &r,
        &mut s,
        "view.camera_create",
        json!({"doc": doc, "name": "Inspector", "eye": [300, -300, 200],
               "target": [0, 0, 0], "fov_deg": 60, "up": [0, 0, 1]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "view.set_home",
        json!({"doc": doc, "name": "Detail"}),
    ));
    let before = run(&r, &mut s, "view.list", json!({"doc": doc}))["result"].clone();
    ok(&run(&r, &mut s, "document.save", json!({"doc": doc})));
    // the file holds them under `views`, in the order they were made, with the home view
    let m = model_of(&file);
    assert_eq!(m["views"]["items"][0]["name"], json!("Detail"));
    assert_eq!(m["views"]["items"][1]["name"], json!("Inspector"));
    assert_eq!(m["views"]["items"][1]["user_camera"], json!(true));
    assert!(near3(&m["views"]["home"]["towards"], [0.0, 0.6, 0.8]));
    assert!(
        m["features"].is_array(),
        "the rest of the model is still there"
    );
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    let o = ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": file.to_str().unwrap()}),
    ))
    .clone();
    let doc2 = o["doc"].as_str().unwrap().to_owned();
    let after = run(&r, &mut s, "view.list", json!({"doc": doc2}))["result"].clone();
    // everything but the document's id is as it was
    let strip = |mut v: Value| {
        v.as_object_mut().unwrap().remove("doc");
        v
    };
    assert_eq!(strip(before), strip(after.clone()));
    assert_eq!(after["views"].as_array().unwrap().len(), 2);
    assert_eq!(after["views"][1]["user_camera"], json!(true));
    assert!(near3(&after["home"]["towards"], [0.0, 0.6, 0.8]));
    // the part is still there and builds
    let info = run(&r, &mut s, "model.faces", json!({"doc": doc2}));
    assert_eq!(info["ok"], json!(true), "{info}");
    // deleting the last view and the home view leaves no key in the file again
    ok(&run(
        &r,
        &mut s,
        "view.delete",
        json!({"doc": doc2, "name": "Detail"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "view.delete",
        json!({"doc": doc2, "name": "Inspector"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "view.set_home",
        json!({"doc": doc2, "clear": true}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({"doc": doc2})));
    assert!(
        model_of(&file).get("views").is_none(),
        "the key goes when it is empty"
    );
}

#[test]
fn the_home_view_is_the_isometric_corner_until_one_is_set() {
    let (r, mut s, _) = project("home");
    ok(&run(&r, &mut s, "part.new", json!({})));
    let h = ok(&run(&r, &mut s, "view.list", json!({}))).clone();
    assert_eq!(h["home"], Value::Null);
    assert_eq!(
        code(&run(&r, &mut s, "view.set_home", json!({}))),
        "invalid_input"
    );
    assert_eq!(
        code(&run(&r, &mut s, "view.set_home", json!({"name": "None"}))),
        "unknown_view"
    );
    ok(&run(
        &r,
        &mut s,
        "view.set_home",
        json!({"camera": {"target": [0, 0, 0], "distance": 5, "towards": [1, 0, 0]}}),
    ));
    let h = ok(&run(&r, &mut s, "view.list", json!({}))).clone();
    assert!(near3(&h["home"]["towards"], [1.0, 0.0, 0.0]));
}

/// The directions of the standard views, each worked out by hand: the unit vector from the
/// target to the eye, the up on the screen (Z, or Y looking along Z) and the screen's right as
/// up x towards.
#[test]
fn the_standard_views_look_from_the_hand_computed_directions() {
    let (r, mut s, _) = project("standard");
    let r3 = 3f64.sqrt();
    let r2 = 2f64.sqrt();
    let r6 = 6f64.sqrt();
    type Case = (Value, [f64; 3], [f64; 3], [f64; 3]);
    let cases: [Case; 9] = [
        // front: from -Y, Z up, X to the right
        (
            json!({"name": "front"}),
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
        ),
        (
            json!({"name": "back"}),
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0],
        ),
        (
            json!({"name": "right"}),
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
        ),
        (
            json!({"name": "left"}),
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, -1.0, 0.0],
        ),
        // top: from +Z, Y up on the screen, X to the right
        (
            json!({"name": "top"}),
            [0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
        ),
        (
            json!({"name": "bottom"}),
            [0.0, 0.0, -1.0],
            [0.0, 1.0, 0.0],
            [-1.0, 0.0, 0.0],
        ),
        // the isometric corner of this program: (1, -1, 1) / sqrt 3. Up: Z less its part along
        // the line of sight: (0,0,1) - (1/3)(1,-1,1) = (-1/3, 1/3, 2/3), length sqrt 6 / 3,
        // so (-1, 1, 2) / sqrt 6. Right: up x towards = (-1, 1, 2) x (1, -1, 1) / (sqrt 6 sqrt 3)
        // = (3, 3, 0) / sqrt 18 = (1, 1, 0) / sqrt 2.
        (
            json!({"name": "iso"}),
            [1.0 / r3, -1.0 / r3, 1.0 / r3],
            [-1.0 / r6, 1.0 / r6, 2.0 / r6],
            [1.0 / r2, 1.0 / r2, 0.0],
        ),
        // the corner (1, 1, 1) / sqrt 3: up (-1, -1, 2) / sqrt 6, right (-1, 1, 0) / sqrt 2
        (
            json!({"facet": [1, 1, 1]}),
            [1.0 / r3, 1.0 / r3, 1.0 / r3],
            [-1.0 / r6, -1.0 / r6, 2.0 / r6],
            [-1.0 / r2, 1.0 / r2, 0.0],
        ),
        // the edge (1, -1, 0) / sqrt 2: up Z, right = Z x (1,-1,0)/sqrt 2 = (1, 1, 0) / sqrt 2
        (
            json!({"facet": [1, -1, 0]}),
            [1.0 / r2, -1.0 / r2, 0.0],
            [0.0, 0.0, 1.0],
            [1.0 / r2, 1.0 / r2, 0.0],
        ),
    ];
    for (input, towards, up, right) in cases {
        let o = run(&r, &mut s, "view.standard", input.clone());
        let o = ok(&o);
        assert!(near3(&o["towards"], towards), "{input}: towards {o}");
        assert!(near3(&o["up"], up), "{input}: up {o}");
        assert!(near3(&o["right"], right), "{input}: right {o}");
    }
    for bad in [
        json!({}),
        json!({"name": "side"}),
        json!({"facet": [0, 0, 0]}),
        json!({"facet": [2, 0, 0]}),
    ] {
        assert!(matches!(
            code(&run(&r, &mut s, "view.standard", bad)),
            "unknown_view" | "invalid_input"
        ));
    }
}

/// An assembly keeps its views in its file the same way.
#[test]
fn an_assembly_keeps_views_too() {
    let (r, mut s, _) = project("assembly");
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "view.save",
        json!({"name": "Side", "camera": cam()}),
    ));
    let v = ok(&run(&r, &mut s, "view.list", json!({}))).clone();
    assert_eq!(v["views"].as_array().unwrap().len(), 1);
}
