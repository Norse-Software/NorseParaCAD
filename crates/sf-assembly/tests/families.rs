#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Part families (F13.7): a table of named variants of a part, activated on the part, and placed
//! as different variants in an assembly. Volumes are worked out here from the table: a box of
//! w x d x h.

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
    let dir = std::env::temp_dir().join(format!("sf-family-{}-{name}", std::process::id()));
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

const TABLE: [(&str, f64, f64, f64); 3] = [
    ("small", 10.0, 10.0, 5.0),
    ("wide", 40.0, 10.0, 5.0),
    ("tall", 10.0, 10.0, 30.0),
];

/// A box w x d x h (parameters 20, 10, 5) with the three variants of `TABLE` (and `tall`'s depth
/// written as an expression, `d = w`).
fn block(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.new", json!({})));
    for (n, v) in [("w", 20), ("d", 10), ("h", 5)] {
        ok(&run(r, s, "param.set", json!({"name": n, "expression": v})));
    }
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": "d", "c": "h"}),
    ));
    let rows: Vec<Value> = TABLE
        .iter()
        .map(|(name, w, d, h)| {
            let d = if *name == "tall" {
                json!("w")
            } else {
                json!(d)
            };
            json!({"name": name, "values": {"w": w, "d": d, "h": h}})
        })
        .collect();
    run(
        r,
        s,
        "part.family_set",
        json!({"columns": ["w", "d", "h"], "rows": rows}),
    )
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

#[test]
fn activating_a_variant_sets_the_parameters_and_the_volume_follows_the_table() {
    let (r, mut s, _) = project("activate");
    let v = block(&r, &mut s);
    let v = ok(&v);
    assert_eq!(v["variants"], json!(["small", "wide", "tall"]));
    assert!(v["active"].is_null());
    // the part as it was: 20 x 10 x 5
    assert!(near(volume(&r, &mut s), 1000.0));
    for (name, w, d, h) in TABLE {
        let a = run(&r, &mut s, "part.family_activate", json!({"variant": name}));
        assert_eq!(ok(&a)["active"], name);
        assert_eq!(ok(&a)["active_matches"], true);
        assert!(near(volume(&r, &mut s), w * d * h), "{name}");
    }
    // the parameters say what the row says; changing one by hand is noticed
    let l = ok(&run(&r, &mut s, "param.list", json!({}))).clone();
    let w = l["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "w")
        .unwrap()
        .clone();
    assert!(near(w["value"].as_f64().unwrap(), 10.0));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": 33}),
    ));
    let f = ok(&run(&r, &mut s, "part.family_list", json!({}))).clone();
    assert_eq!(f["active"], "tall");
    assert_eq!(f["active_matches"], false);
    // what cannot be
    let bad = run(
        &r,
        &mut s,
        "part.family_activate",
        json!({"variant": "huge"}),
    );
    assert_eq!(code(&bad), "unknown_variant");
    let bad = run(
        &r,
        &mut s,
        "part.family_set",
        json!({"columns": ["w", "nope"], "rows": [{"name": "a", "values": {"w": 1, "nope": 2}}]}),
    );
    assert_eq!(code(&bad), "unknown_parameter");
    let bad = run(
        &r,
        &mut s,
        "part.family_set",
        json!({"columns": ["w"], "rows": [{"name": "a", "values": {"w": 1}}, {"name": "a", "values": {"w": 2}}]}),
    );
    assert_eq!(code(&bad), "invalid_input");
    let bad = run(
        &r,
        &mut s,
        "part.family_set",
        json!({"columns": ["w", "d"], "rows": [{"name": "a", "values": {"w": 1}}]}),
    );
    assert_eq!(code(&bad), "invalid_input");
    // a cell that does not evaluate (an unknown name) is refused
    let bad = run(
        &r,
        &mut s,
        "part.family_set",
        json!({"columns": ["w"], "rows": [{"name": "a", "values": {"w": "nonsense +"}}]}),
    );
    assert_eq!(code(&bad), "invalid_input");
    // an empty table takes it away
    let gone = ok(&run(
        &r,
        &mut s,
        "part.family_set",
        json!({"columns": [], "rows": []}),
    ))
    .clone();
    assert!(gone["family"].is_null());
    let bad = run(
        &r,
        &mut s,
        "part.family_activate",
        json!({"variant": "wide"}),
    );
    assert_eq!(code(&bad), "no_family");
}

#[test]
fn the_table_is_undone_saved_and_opened_again() {
    let (r, mut s, _) = project("save");
    ok(&block(&r, &mut s));
    ok(&run(
        &r,
        &mut s,
        "part.family_activate",
        json!({"variant": "wide"}),
    ));
    assert!(near(volume(&r, &mut s), 2000.0));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), 1000.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume(&r, &mut s), 2000.0));
    let doc = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "block.sforge"}),
    ))["doc"]
        .clone();
    let before = ok(&run(&r, &mut s, "part.family_list", json!({}))).clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "block.sforge"}),
    ));
    let after = ok(&run(&r, &mut s, "part.family_list", json!({}))).clone();
    assert_eq!(before["family"], after["family"]);
    assert_eq!(after["active"], "wide");
    assert!(near(volume(&r, &mut s), 2000.0));
    // activate with the table in one go
    let v = run(
        &r,
        &mut s,
        "part.family_set",
        json!({"columns": ["h"], "rows": [{"name": "flat", "values": {"h": 1}}], "activate": "flat"}),
    );
    assert_eq!(ok(&v)["active"], "flat");
    assert!(near(volume(&r, &mut s), 40.0 * 10.0 * 1.0));
}

#[test]
fn an_assembly_places_the_same_file_as_two_variants_and_counts_them_apart() {
    let (r, mut s, dir) = project("assembly");
    ok(&block(&r, &mut s));
    let doc = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "block.sforge"}),
    ))["doc"]
        .clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [100, 0, 0]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [200, 0, 0]}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.set_variant",
        json!({"occurrence": "block:2", "variant": "wide"}),
    );
    let v = ok(&v);
    assert_eq!(v["variants"], json!(["small", "wide", "tall"]));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_variant",
        json!({"occurrence": "block:3", "variant": "tall"}),
    ));
    // the file's own 20 x 10 x 5, wide 40 x 10 x 5, tall 10 x 10 x 30
    let m = ok(&run(&r, &mut s, "assembly.measure", json!({}))).clone();
    let parts = m["parts"].as_array().unwrap();
    for (name, want) in [
        ("block:1", 1000.0),
        ("block:2", 2000.0),
        ("block:3", 3000.0),
    ] {
        let p = parts.iter().find(|p| p["occurrence"] == name).unwrap();
        assert!(near(p["volume"].as_f64().unwrap(), want), "{name}: {p}");
    }
    let i = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(i["occurrences"][1]["variant"], "wide");
    // three rows in the parts list: the plain block, block [wide], block [tall]
    let b = ok(&run(&r, &mut s, "assembly.bom", json!({}))).clone();
    let numbers: Vec<&str> = b["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["part_number"].as_str().unwrap())
        .collect();
    assert_eq!(numbers, ["block", "block [wide]", "block [tall]"]);
    // the part file is not changed by it: no variant active there
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("block.sforge").display().to_string()}),
    ));
    let f = ok(&run(&r, &mut s, "part.family_list", json!({}))).clone();
    assert!(f["active"].is_null(), "{f}");
    // what cannot be
    let docs = ok(&run(&r, &mut s, "document.list", json!({}))).clone();
    let asm = docs["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["kind"] == "assembly")
        .unwrap()["id"]
        .clone();
    let bad = run(
        &r,
        &mut s,
        "assembly.set_variant",
        json!({"doc": asm, "occurrence": "block:1", "variant": "huge"}),
    );
    assert_eq!(code(&bad), "unknown_variant");
    // back to the file's own
    ok(&run(
        &r,
        &mut s,
        "assembly.set_variant",
        json!({"doc": asm, "occurrence": "block:2"}),
    ));
    let m = ok(&run(&r, &mut s, "assembly.measure", json!({"doc": asm}))).clone();
    assert!(near(m["parts"][1]["volume"].as_f64().unwrap(), 1000.0));
}

#[test]
fn an_occurrence_lists_the_variants_it_can_be_and_the_one_it_is() {
    let (r, mut s, _dir) = project("variants-list");
    ok(&block(&r, &mut s));
    let doc = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "block.sforge"}),
    ))["doc"]
        .clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    for at in [[0, 0, 0], [100, 0, 0]] {
        ok(&run(
            &r,
            &mut s,
            "assembly.place",
            json!({"path": "block.sforge", "position": at}),
        ));
    }
    ok(&run(
        &r,
        &mut s,
        "assembly.set_variant",
        json!({"occurrence": "block:2", "variant": "wide"}),
    ));
    let one = run(
        &r,
        &mut s,
        "assembly.variants",
        json!({"occurrence": "block:1"}),
    );
    assert_eq!(ok(&one)["variants"], json!(["small", "wide", "tall"]));
    assert_eq!(ok(&one)["current"], json!(null));
    let two = run(
        &r,
        &mut s,
        "assembly.variants",
        json!({"occurrence": "block:2"}),
    );
    assert_eq!(ok(&two)["current"], json!("wide"));
    assert_eq!(ok(&two)["occurrence"], json!("block:2"));
    // reading changes nothing: one undo takes the variant back
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let again = run(
        &r,
        &mut s,
        "assembly.variants",
        json!({"occurrence": "block:2"}),
    );
    assert_eq!(ok(&again)["current"], json!(null));
    // a missing occurrence is an error
    assert_eq!(
        run(
            &r,
            &mut s,
            "assembly.variants",
            json!({"occurrence": "nope"})
        )["ok"],
        json!(false)
    );
}
