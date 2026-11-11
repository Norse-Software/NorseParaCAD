#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The `print.*` commands on real parts: the recipe is kept in the document, undo carries it,
//! a save writes it as `extra/print.json` and a file without it opens as before. Expected places
//! are worked out from the box sizes in each test.

mod common;

use common::{Rig, f, near};
use serde_json::json;

fn footprint(v: &serde_json::Value) -> [f64; 4] {
    [
        f(&v["footprint"]["min"][0]),
        f(&v["footprint"]["min"][1]),
        f(&v["footprint"]["max"][0]),
        f(&v["footprint"]["max"][1]),
    ]
}

fn same(a: [f64; 4], b: [f64; 4]) -> bool {
    (0..4).all(|k| near(a[k], b[k], 1e-6))
}

#[test]
fn a_recipe_is_made_placed_turned_coloured_and_undone_step_by_step() {
    let mut rig = Rig::new("flow");
    rig.boxed(10.0, 20.0, 30.0);
    // before a recipe: the defaults, the body in the middle of the 256 mm plate
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["exists"], json!(false));
    let name = g["bodies"][0]["body"].as_str().unwrap().to_owned();
    let b = Rig::body(&g, &name);
    assert!(same(footprint(b), [123.0, 118.0, 133.0, 138.0]));
    assert!(near(f(&b["height"]), 30.0, 1e-6));
    assert_eq!(b["slot"], json!(1));
    assert_eq!(b["role"], json!("model"));
    // create, and only once
    let c = rig.ok(
        "print.create",
        json!({"plate": {"width": 200, "depth": 180}}),
    );
    assert_eq!(c["exists"], json!(true));
    assert_eq!(c["plate"]["width"], json!(200.0));
    assert_eq!(c["plate"]["height"], json!(256.0));
    assert_eq!(rig.err("print.create", json!({})).0, "print_exists");
    // the plate
    let p = rig.ok("print.set_plate", json!({"height": 150}));
    assert_eq!(p["plate"]["height"], json!(150.0));
    assert_eq!(p["plate"]["width"], json!(200.0));
    assert_eq!(
        rig.err("print.set_plate", json!({"width": -5})).0,
        "invalid_input"
    );
    assert_eq!(rig.err("print.set_plate", json!({})).0, "invalid_input");
    // place: the footprint's middle at (50, 60)
    let p = rig.ok("print.place", json!({"at": [50, 60]}));
    let b = Rig::body(&p, &name);
    assert!(same(footprint(b), [45.0, 50.0, 55.0, 70.0]));
    assert_eq!(b["auto_place"], json!(false));
    // a quarter turn about X: 10 wide, 30 deep, 20 high, still resting on the plate
    let o = rig.ok("print.orient", json!({"set": [90, 0, 0]}));
    let b = Rig::body(&o, &name);
    assert!(same(footprint(b), [45.0, 45.0, 55.0, 75.0]));
    assert!(near(f(&b["height"]), 20.0, 1e-6));
    assert!(near(f(&b["translation"][2]), 0.0, 1e-6));
    // lay it flat on its front face (y = 0, normal -Y) from the model as it is: that face goes
    // down, so the 20 mm side is the height
    rig.ok("print.orient", json!({"reset": true}));
    let o = rig.ok("print.orient", json!({"face": {"near": [5.0, 0.0, 15.0]}}));
    let b = Rig::body(&o, &name);
    assert!(near(f(&b["height"]), 20.0, 1e-6));
    let fp = footprint(b);
    assert!(near(fp[2] - fp[0], 10.0, 1e-6) && near(fp[3] - fp[1], 30.0, 1e-6));
    // rotate on top: a quarter about Z swaps width and depth
    let o = rig.ok("print.orient", json!({"rotate": [0, 0, 90]}));
    let fp = footprint(Rig::body(&o, &name));
    assert!(near(fp[2] - fp[0], 30.0, 1e-6) && near(fp[3] - fp[1], 10.0, 1e-6));
    // down: the top (+Z as modelled) down is upside down, 30 high again
    rig.ok("print.orient", json!({"reset": true}));
    let o = rig.ok("print.orient", json!({"down": [0, 0, 1]}));
    assert!(near(f(&Rig::body(&o, &name)["height"]), 30.0, 1e-6));
    // colour: slot 2 in green, which adds the slot
    let s = rig.ok(
        "print.set_colour",
        json!({"body": name, "slot": 6, "colour": "#00ff00"}),
    );
    let b = Rig::body(&s, &name);
    assert_eq!(b["slot"], json!(6));
    assert_eq!(b["colour"], json!("#00FF00"));
    assert_eq!(s["filaments"].as_array().unwrap().len(), 6);
    assert_eq!(s["filaments"][5]["colour"], json!("#00FF00"));
    // a slot's name and colour without a body
    let s = rig.ok(
        "print.set_colour",
        json!({"slot": 1, "name": "White PLA", "colour": "#FFFFFF"}),
    );
    assert_eq!(s["filaments"][0]["name"], json!("White PLA"));
    // role
    let r = rig.ok("print.set_role", json!({"role": "support"}));
    assert_eq!(Rig::body(&r, &name)["role"], json!("support"));
    // list
    let l = rig.ok("print.list", json!({}));
    assert_eq!(l["count"], json!(1));
    assert_eq!(l["bodies"][0]["slot"], json!(6));
    // undo goes back one command at a time
    rig.s.undo().unwrap();
    assert_eq!(
        Rig::body(&rig.ok("print.get", json!({})), &name)["role"],
        json!("model")
    );
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("print.get", json!({}))["filaments"][0]["name"],
        json!("Filament 1")
    );
    rig.s.redo().unwrap();
    assert_eq!(
        rig.ok("print.get", json!({}))["filaments"][0]["name"],
        json!("White PLA")
    );
    // clear, and undo brings it back
    rig.ok("print.clear", json!({}));
    assert_eq!(rig.ok("print.get", json!({}))["exists"], json!(false));
    assert_eq!(rig.err("print.clear", json!({})).0, "no_print");
    rig.s.undo().unwrap();
    assert_eq!(rig.ok("print.get", json!({}))["exists"], json!(true));
}

#[test]
fn bad_input_is_refused_and_changes_nothing() {
    let mut rig = Rig::new("bad");
    rig.boxed(10.0, 10.0, 10.0);
    rig.add_box("Second", 5.0, 5.0, 5.0, [40.0, 0.0, 0.0]);
    let before = rig.ok("print.get", json!({}));
    assert_eq!(
        rig.err("print.place", json!({"at": [1, 2]})).0,
        "ambiguous_body"
    );
    assert_eq!(
        rig.err("print.place", json!({"body": "Nope", "at": [1, 2]}))
            .0,
        "unknown_body"
    );
    assert_eq!(
        rig.err("print.place", json!({"body": "Second"})).0,
        "invalid_input"
    );
    assert_eq!(
        rig.err(
            "print.orient",
            json!({"body": "Second", "rotate": [1, 0, 0], "reset": true})
        )
        .0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.orient", json!({"body": "Second", "down": [0, 0, 0]}))
            .0,
        "invalid_input"
    );
    assert_eq!(
        rig.err(
            "print.set_colour",
            json!({"body": "Second", "colour": "green"})
        )
        .0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.set_colour", json!({"body": "Second", "slot": 17}))
            .0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.set_role", json!({"body": "Second", "role": "brim"}))
            .0,
        "invalid_input"
    );
    // a face on the other body than the one named
    assert_eq!(
        rig.err(
            "print.orient",
            json!({"body": "Second", "face": {"near": [5.0, 5.0, 10.0]}})
        )
        .0,
        "invalid_input"
    );
    assert_eq!(rig.ok("print.get", json!({})), before);
    // the face picks the body by itself
    let o = rig.ok("print.orient", json!({"face": {"near": [42.0, 2.0, 5.0]}}));
    assert!(near(f(&Rig::body(&o, "Second")["height"]), 5.0, 1e-6));
    assert_eq!(o["exists"], json!(true));
}

#[test]
fn a_saved_part_keeps_its_recipe_and_an_old_file_opens_without_one() {
    let mut rig = Rig::new("save");
    rig.boxed(10.0, 20.0, 30.0);
    rig.add_cylinder("Peg", 4.0, 12.0, [40.0, 0.0, 0.0]);
    rig.ok("document.save", json!({"path": "old.sforge"}));
    rig.ok("print.create", json!({}));
    rig.ok(
        "print.place",
        json!({"body": "Peg", "at": [0.1 + 0.2, 77.7]}),
    );
    rig.ok(
        "print.orient",
        json!({"body": "Peg", "set": [12.5, 33.3, 71.0]}),
    );
    rig.ok(
        "print.set_colour",
        json!({"body": "Peg", "slot": 3, "colour": "#123456"}),
    );
    rig.ok("print.set_role", json!({"body": "Peg", "role": "support"}));
    let want = rig.ok("print.get", json!({}));
    rig.ok("document.save", json!({"path": "new.sforge"}));
    let names = zip_names(&rig.dir.join("new.sforge"));
    assert!(names.iter().any(|n| n == "extra/print.json"), "{names:?}");
    assert!(
        !zip_names(&rig.dir.join("old.sforge"))
            .iter()
            .any(|n| n == "extra/print.json")
    );

    let mut other = Rig::new("save2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "new.sforge"}));
    let got = other.ok("print.get", json!({}));
    assert_eq!(got["bodies"], want["bodies"]);
    assert_eq!(got["filaments"], want["filaments"]);
    assert_eq!(got["plate"], want["plate"]);
    assert_eq!(Rig::body(&got, "Peg")["at"], json!([0.1 + 0.2, 77.7]));
    other.ok("document.open", json!({"path": "old.sforge"}));
    assert_eq!(other.ok("print.get", json!({}))["exists"], json!(false));
}

fn zip_names(path: &std::path::Path) -> Vec<String> {
    let z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    z.file_names()
        .filter_map(|n| n.ok().map(|c| c.into_owned()))
        .collect()
}

#[test]
fn a_recipe_from_a_newer_version_or_damaged_is_refused_with_a_clear_code() {
    let mut rig = Rig::new("newer");
    rig.boxed(10.0, 10.0, 10.0);
    rig.ok("print.create", json!({}));
    let mut v = rig.s.document_mut(None).unwrap().extra["print.json"].clone();
    v["version"] = json!(99);
    rig.s
        .document_mut(None)
        .unwrap()
        .extra
        .insert("print.json".to_owned(), v.clone());
    assert_eq!(rig.err("print.get", json!({})).0, "bad_print_data");
    v["version"] = json!(1);
    v["plate"]["width"] = json!(-1.0);
    rig.s
        .document_mut(None)
        .unwrap()
        .extra
        .insert("print.json".to_owned(), v);
    assert_eq!(rig.err("print.get", json!({})).0, "bad_print_data");
}
