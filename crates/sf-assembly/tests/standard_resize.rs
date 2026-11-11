#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Changing the size of a placed standard part (`assembly.resize_standard`): a hex head bolt
//! M6x30 stands in the hole of a plate (40 x 40 x 10, hole at 20, 20), held by three constraints:
//! the underside of its head mated to the top of the plate, its shank's axis mated to the hole's,
//! a flat of its head parallel to the side of the plate. Made M8 it stands in the same place with
//! the M8 head: every expected box is worked out here from the standard's sizes (a hexagon `s`
//! across the flats is `2 s / sqrt 3` across the corners; the tip is `length` under the plate's
//! top, the head `k` above it).

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_catalog::register(&mut r);
    r
}

fn project(name: &str) -> (Rc<CommandRegistry>, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-resize-{}-{name}", std::process::id()));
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

/// A size of the standard's table.
fn dim(r: &CommandRegistry, s: &mut Session, kind: &str, size: &str, name: &str) -> f64 {
    ok(&run(
        r,
        s,
        "catalog.dimensions",
        json!({"kind": kind, "size": size}),
    ))["dimensions"][name]
        .as_f64()
        .unwrap()
}

/// The plate and the bolt saved, the assembly with the bolt held in the hole. Returns the doc of
/// the assembly.
fn bolted(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 10}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3.3, "b": 12, "operation": "cut", "origin": [20, 20, -1]}),
    ));
    let d = ok(&run(r, s, "document.save", json!({"path": "plate.sforge"})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
    let made = ok(&run(
        r,
        s,
        "catalog.make",
        json!({"kind": "iso4017", "size": "M6", "length": 30, "path": "ISO 4017 M6x30.sforge"}),
    ))
    .clone();
    ok(&run(r, s, "document.close", json!({"doc": made["doc"]})));
    let asm = ok(&run(r, s, "assembly.new", json!({})))["doc"]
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
        json!({"path": "ISO 4017 M6x30.sforge", "position": [60, 0, 0]}),
    ));
    let bolt = "ISO 4017 M6x30:1";
    let s6 = dim(r, s, "iso4017", "M6", "s");
    for (kind, a, b) in [
        // the underside of the head on the top of the plate
        (
            "mate",
            json!({"occurrence": "plate:1", "face": {"near": [5, 5, 10]}}),
            json!({"occurrence": bolt, "face": {"near": [4.5, 0, 0]}}),
        ),
        // the shank in the hole
        (
            "mate",
            json!({"occurrence": "plate:1", "face": {"near": [23.3, 20, 5]}}),
            json!({"occurrence": bolt, "face": {"near": [3, 0, -15]}}),
        ),
        // a flat of the head square to the plate's side
        (
            "parallel",
            json!({"occurrence": "plate:1", "face": {"near": [20, 0, 5]}}),
            json!({"occurrence": bolt, "face": {"near": [0, s6 / 2.0, 2]}}),
        ),
    ] {
        ok(&run(
            r,
            s,
            "assembly.constrain",
            json!({"kind": kind, "a": a, "b": b}),
        ));
    }
    asm
}

fn bbox(info: &Value, name: &str) -> ([f64; 3], [f64; 3]) {
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {info}"));
    let v = |k: &str| {
        let a = o["bbox"][k].as_array().unwrap();
        [0, 1, 2].map(|i| a[i].as_f64().unwrap())
    };
    (v("min"), v("max"))
}

/// The bolt's box as the formula has it: centred on the hole, the tip `length` under the plate's
/// top, the head `k` above it, the hexagon `s` across the flats along Y (a flat is parallel to the
/// plate's side) and `2 s / sqrt 3` across the corners along X.
fn hex_bolt_box(s: f64, k: f64, length: f64) -> ([f64; 3], [f64; 3]) {
    let e = 2.0 * s / 3f64.sqrt();
    (
        [20.0 - e / 2.0, 20.0 - s / 2.0, 10.0 - length],
        [20.0 + e / 2.0, 20.0 + s / 2.0, 10.0 + k],
    )
}

fn same_box(got: ([f64; 3], [f64; 3]), want: ([f64; 3], [f64; 3])) {
    for k in 0..3 {
        assert!(
            near(got.0[k], want.0[k]) && near(got.1[k], want.1[k]),
            "box {got:?}, want {want:?}"
        );
    }
}

#[test]
fn a_bolt_made_m8_keeps_its_constraints_and_stands_where_the_formula_says() {
    let (r, mut s, dir) = project("m8");
    bolted(&r, &mut s);
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let (s6, k6) = (
        dim(&r, &mut s, "iso4017", "M6", "s"),
        dim(&r, &mut s, "iso4017", "M6", "k"),
    );
    same_box(bbox(&info, "ISO 4017 M6x30:1"), hex_bolt_box(s6, k6, 30.0));

    // what it can be
    let sizes = ok(&run(
        &r,
        &mut s,
        "assembly.standard_sizes",
        json!({"component": "ISO 4017 M6x30:1"}),
    ))
    .clone();
    assert_eq!(sizes["kind"], "iso4017");
    assert_eq!(sizes["size"], "M6");
    assert_eq!(sizes["length"], json!(30.0));
    assert!(sizes["sizes"].as_array().unwrap().contains(&json!("M8")));
    let similar: Vec<&str> = sizes["similar"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["kind"].as_str().unwrap())
        .collect();
    assert!(similar.contains(&"iso4762") && !similar.contains(&"iso4032"));

    let out = ok(&run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": "ISO 4017 M6x30:1", "size": "M8"}),
    ))
    .clone();
    assert_eq!(out["to"], "ISO 4017 M8x30");
    assert_eq!(out["component"], "ISO 4017 M8x30:1");
    assert_eq!(out["constraints_kept"].as_array().unwrap().len(), 3);
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    assert!(dir.join("ISO 4017 M8x30.sforge").exists());
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let (s8, k8) = (
        dim(&r, &mut s, "iso4017", "M8", "s"),
        dim(&r, &mut s, "iso4017", "M8", "k"),
    );
    assert!(s8 > s6 && k8 > k6);
    same_box(bbox(&info, "ISO 4017 M8x30:1"), hex_bolt_box(s8, k8, 30.0));
    // the plate has not moved
    same_box(bbox(&info, "plate:1"), ([0.0; 3], [40.0, 40.0, 10.0]));
    // the parts list has the new size
    let bom = ok(&run(&r, &mut s, "assembly.bom", json!({}))).clone();
    let text = bom.to_string();
    assert!(text.contains("M8x30") && !text.contains("M6x30"), "{text}");

    // a longer one: the tip goes down
    ok(&run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": "ISO 4017 M8x30:1", "length": 40}),
    ));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    same_box(bbox(&info, "ISO 4017 M8x40:1"), hex_bolt_box(s8, k8, 40.0));

    // undone twice it is the M6 again, redone the M8x30
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    same_box(bbox(&info, "ISO 4017 M6x30:1"), hex_bolt_box(s6, k6, 30.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    same_box(bbox(&info, "ISO 4017 M8x30:1"), hex_bolt_box(s8, k8, 30.0));

    // saved and opened again
    let d = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "bolted.sforge"}),
    ))["doc"]
        .clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": d})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("bolted.sforge").display().to_string()}),
    ));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    same_box(bbox(&info, "ISO 4017 M8x30:1"), hex_bolt_box(s8, k8, 30.0));
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
}

#[test]
fn a_preview_changes_nothing_and_writes_nothing_in_the_project() {
    let (r, mut s, dir) = project("preview");
    let asm = bolted(&r, &mut s);
    let before = s.entry(Some(asm.as_str())).unwrap().1.doc.clone();
    let answer = s.preview(|s| {
        r.call(
            s,
            "assembly.resize_standard",
            json!({"component": "ISO 4017 M6x30:1", "size": "M10"}),
        )
        .0
    });
    assert_eq!(answer["result"]["to"], "ISO 4017 M10x30", "{answer}");
    assert_eq!(s.entry(Some(asm.as_str())).unwrap().1.doc, before);
    assert!(!dir.join("ISO 4017 M10x30.sforge").exists());
}

#[test]
fn a_similar_part_takes_its_place_unless_a_constraint_no_longer_fits() {
    let (r, mut s, dir) = project("similar");
    let asm = bolted(&r, &mut s);
    let before = s.entry(Some(asm.as_str())).unwrap().1.doc.clone();
    // a cap screw has a round head: the flat held parallel to the plate is not there
    let bad = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": "ISO 4017 M6x30:1", "kind": "iso4762"}),
    );
    assert_eq!(code(&bad), "constraint_does_not_fit");
    let msg = bad["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("Parallel:1") && msg.contains("Nothing was changed"),
        "{msg}"
    );
    assert_eq!(s.entry(Some(asm.as_str())).unwrap().1.doc, before);
    // with that constraint suppressed it goes in, its head on the plate
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Parallel:1", "suppressed": true}),
    ));
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": "ISO 4017 M6x30:1", "kind": "ISO 4762", "size": "M8"}),
    ))
    .clone();
    assert_eq!(out["to"], "ISO 4762 M8x30", "{out}");
    assert!(dir.join("ISO 4762 M8x30.sforge").exists());
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let dk = dim(&r, &mut s, "iso4762", "M8", "dk");
    let k = dim(&r, &mut s, "iso4762", "M8", "k");
    same_box(
        bbox(&info, "ISO 4762 M8x30:1"),
        (
            [20.0 - dk / 2.0, 20.0 - dk / 2.0, -20.0],
            [20.0 + dk / 2.0, 20.0 + dk / 2.0, 10.0 + k],
        ),
    );
}

#[test]
fn what_cannot_be_is_said_in_words() {
    let (r, mut s, _) = project("errors");
    bolted(&r, &mut s);
    let b = "ISO 4017 M6x30:1";
    let e = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": "plate:1", "size": "M8"}),
    );
    assert_eq!(code(&e), "not_standard");
    let e = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": b, "size": "M7"}),
    );
    assert_eq!(code(&e), "unknown_size");
    assert!(e["error"]["hint"].as_str().unwrap().contains("M8"));
    let e = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": b, "kind": "iso4032"}),
    );
    assert_eq!(code(&e), "not_similar");
    let e = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": b, "size": "M6"}),
    );
    assert_eq!(code(&e), "same_size");
    let e = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": b, "length": 33}),
    );
    assert_eq!(code(&e), "unknown_length");
    let e = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": b}),
    );
    assert_eq!(code(&e), "invalid_input");
}

#[test]
fn a_size_whose_head_stands_higher_than_a_constraint_allows_is_refused() {
    let (r, mut s, _) = project("toohigh");
    let asm = bolted(&r, &mut s);
    let k6 = dim(&r, &mut s, "iso4017", "M6", "k");
    let k8 = dim(&r, &mut s, "iso4017", "M8", "k");
    let k5 = dim(&r, &mut s, "iso4017", "M5", "k");
    // the top of the head at most halfway between the M6's and the M8's above the plate
    let most = (k6 + k8) / 2.0;
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "distance",
               "a": {"occurrence": "plate:1", "face": {"near": [5, 5, 10]}},
               "b": {"occurrence": "ISO 4017 M6x30:1", "face": {"near": [1, 1, k6]}},
               "most": most}),
    ));
    let before = s.entry(Some(asm.as_str())).unwrap().1.doc.clone();
    let bad = run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": "ISO 4017 M6x30:1", "size": "M8"}),
    );
    assert_eq!(code(&bad), "constraint_does_not_fit");
    let msg = bad["error"]["message"].as_str().unwrap();
    assert!(msg.contains("Distance:1"), "{msg}");
    assert_eq!(s.entry(Some(asm.as_str())).unwrap().1.doc, before);
    // a smaller one is lower and goes in
    assert!(k5 < most);
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.resize_standard",
        json!({"component": "ISO 4017 M6x30:1", "size": "M5"}),
    ))
    .clone();
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    let s5 = dim(&r, &mut s, "iso4017", "M5", "s");
    same_box(bbox(&info, "ISO 4017 M5x30:1"), hex_bolt_box(s5, k5, 30.0));
}
