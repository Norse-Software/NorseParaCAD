#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Parameters shared through a file are used by the assembly when it rebuilds its parts, and the
//! custom properties of a part are in the parts list. A box 20 x 10 x thickness is the part.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::paramlink::{SourceParam, shared_json};
use sf_core::session::Session;

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    sf_kernel::init();
    let dir = std::env::temp_dir().join(format!("sf-shared-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (r, s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn write_shared(dir: &std::path::Path, thickness: &str) {
    std::fs::write(
        dir.join("shared.sfparams"),
        shared_json(&[SourceParam {
            name: "thickness".into(),
            expression: thickness.into(),
            unit: "mm".into(),
            comment: String::new(),
        }]),
    )
    .unwrap();
}

/// A part file whose box thickness is the shared parameter.
fn part_file(r: &CommandRegistry, s: &mut Session, file: &str, props: Value) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "param.link", json!({"path": "shared.sfparams"})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": "thickness"}),
    ));
    for (k, v) in props.as_object().unwrap() {
        ok(&run(
            r,
            s,
            "part.property_set",
            json!({"key": k, "value": v}),
        ));
    }
    let doc = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": doc})));
}

fn total_volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "assembly.measure", json!({})))["volume"]
        .as_f64()
        .unwrap()
}

#[test]
fn two_parts_sharing_a_parameter_file_both_follow_it_when_the_assembly_is_rebuilt() {
    let (r, mut s, dir) = project("rebuild");
    write_shared(&dir, "2");
    part_file(&r, &mut s, "a.sforge", json!({}));
    part_file(&r, &mut s, "b.sforge", json!({}));
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "a.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "b.sforge", "position": [100, 0, 0]}),
    ));
    // two boxes of 20 x 10 x 2
    assert!((total_volume(&r, &mut s) - 2.0 * 400.0).abs() < 1e-6);
    // the shared file changes; the assembly is rebuilt: both parts follow, though neither was saved again
    write_shared(&dir, "5");
    assert!((total_volume(&r, &mut s) - 2.0 * 1000.0).abs() < 1e-6);
    // and a formula in the file is worked out in each part
    write_shared(&dir, "10 / 4");
    assert!((total_volume(&r, &mut s) - 2.0 * 500.0).abs() < 1e-6);
}

#[test]
fn the_parts_list_carries_the_custom_properties_of_each_part() {
    let (r, mut s, dir) = project("bom");
    write_shared(&dir, "2");
    part_file(
        &r,
        &mut s,
        "a.sforge",
        json!({"Supplier": "Acme AS", "Finish": "zinc"}),
    );
    part_file(&r, &mut s, "b.sforge", json!({}));
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "a.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "b.sforge", "position": [100, 0, 0]}),
    ));
    let b = ok(&run(&r, &mut s, "assembly.bom", json!({}))).clone();
    let rows = b["rows"].as_array().unwrap();
    let a = rows.iter().find(|x| x["part_number"] == "a").unwrap();
    assert_eq!(a["properties"]["Supplier"], json!("Acme AS"));
    assert_eq!(a["properties"]["Finish"], json!("zinc"));
    let bb = rows.iter().find(|x| x["part_number"] == "b").unwrap();
    assert!(bb.get("properties").is_none(), "{bb}");
}
