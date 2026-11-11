#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Multi-value parameters, shared parameter files, CSV imports and document properties, called the
//! way an agent calls them. A box w x d x h is the part; volumes are worked out here.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup(tag: &str) -> (CommandRegistry, Session, PathBuf) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let dir = std::env::temp_dir().join(format!("sf-paramx-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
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

fn refused(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    format!("{} {}", v["error"]["code"], v["error"]["message"])
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

/// A box 20 x 10 x (thickness) where `thickness` is a parameter.
fn slab(r: &CommandRegistry, s: &mut Session, thickness: Value) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": "thickness", "expression": thickness}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": "thickness"}),
    ));
}

#[test]
fn a_multi_value_parameter_drives_the_part_and_a_choice_rebuilds_it() {
    let (r, mut s, _) = setup("multi");
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.set_values",
        json!({"name": "thickness", "values": [1, 1.5, 2], "selected": 1}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": "thickness"}),
    ));
    assert!((volume(&r, &mut s) - 20.0 * 10.0 * 1.5).abs() < 1e-6);
    let a = ok(&run(
        &r,
        &mut s,
        "param.select",
        json!({"name": "thickness", "index": 2}),
    ))
    .clone();
    assert!((volume(&r, &mut s) - 20.0 * 10.0 * 2.0).abs() < 1e-6);
    let row = a["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "thickness")
        .unwrap();
    assert_eq!(row["selected"], json!(2));
    assert_eq!(row["values"], json!(["1", "1.5", "2"]));
    // by value
    ok(&run(
        &r,
        &mut s,
        "param.select",
        json!({"name": "thickness", "value": 1}),
    ));
    assert!((volume(&r, &mut s) - 200.0).abs() < 1e-6);
    // a new expression makes it a plain parameter again
    let b = ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "thickness", "expression": 3}),
    ))
    .clone();
    assert!(b["parameters"][0].get("values").is_none(), "{b}");
    // undo brings the list back
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let l = ok(&run(&r, &mut s, "param.list", json!({}))).clone();
    assert_eq!(l["parameters"][0]["values"], json!(["1", "1.5", "2"]));
}

#[test]
fn an_expression_can_pick_from_a_list_in_a_parameter_and_in_a_feature_field() {
    let (r, mut s, _) = setup("pick");
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "pick", "expression": 2}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "thickness", "expression": "[1, 1.5, 2][pick]"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": "[10, 30][pick - 1]", "c": "thickness"}),
    ));
    assert!((volume(&r, &mut s) - 20.0 * 30.0 * 2.0).abs() < 1e-6);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "pick", "expression": 1}),
    ));
    assert!((volume(&r, &mut s) - 20.0 * 10.0 * 1.5).abs() < 1e-6);
    let v = run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "pick", "expression": 7}),
    );
    let w = v["result"]["errors"].to_string() + &v["warnings"].to_string();
    assert!(w.contains("outside the list"), "{v}");
}

#[test]
fn multi_value_errors_are_plain() {
    let (r, mut s, _) = setup("multi_err");
    ok(&run(&r, &mut s, "part.new", json!({})));
    let e = refused(&run(
        &r,
        &mut s,
        "param.set_values",
        json!({"name": "t", "values": [1]}),
    ));
    assert!(e.contains("at least 2 values"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "param.set_values",
        json!({"name": "t", "values": [1, 2], "selected": 5}),
    ));
    assert!(e.contains("outside the list"), "{e}");
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "plain", "expression": 3}),
    ));
    let e = refused(&run(
        &r,
        &mut s,
        "param.select",
        json!({"name": "plain", "index": 0}),
    ));
    assert!(e.contains("has one value"), "{e}");
    ok(&run(
        &r,
        &mut s,
        "param.set_values",
        json!({"name": "t", "values": [1, 2]}),
    ));
    let e = refused(&run(
        &r,
        &mut s,
        "param.select",
        json!({"name": "t", "value": 9}),
    ));
    assert!(
        e.contains("not one of the values") && e.contains("unknown_value"),
        "{e}"
    );
    let e = refused(&run(&r, &mut s, "param.select", json!({"name": "t"})));
    assert!(e.contains("either `index` or `value`"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "param.select",
        json!({"name": "t", "index": 4}),
    ));
    assert!(e.contains("outside the list"), "{e}");
}

#[test]
fn parameters_shared_through_a_file_are_followed_by_every_part_that_links_to_it() {
    let (r, mut s, dir) = setup("shared");
    // part A defines the shared parameters and writes the file
    slab(&r, &mut s, json!(2));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "gap", "expression": "thickness / 2"}),
    ));
    let saved = ok(&run(
        &r,
        &mut s,
        "param.save_shared",
        json!({"path": "shared", "names": ["thickness"]}),
    ))
    .clone();
    assert!(saved["path"].as_str().unwrap().ends_with("shared.sfparams"));
    // part B links to it
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.link",
        json!({"path": "shared.sfparams"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": "thickness"}),
    ));
    assert!((volume(&r, &mut s) - 400.0).abs() < 1e-6);
    let l = ok(&run(&r, &mut s, "param.list", json!({}))).clone();
    assert_eq!(l["parameters"][0]["link"]["file"], json!("shared.sfparams"));
    assert_eq!(l["parameters"][0]["link"]["name"], json!("thickness"));
    // it is the file's: not changed here
    let e = refused(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "thickness", "expression": 5}),
    ));
    assert!(
        e.contains("linked_parameter") && e.contains("shared.sfparams"),
        "{e}"
    );
    let e = refused(&run(
        &r,
        &mut s,
        "param.rename",
        json!({"name": "thickness", "new_name": "t"}),
    ));
    assert!(e.contains("cannot be renamed"), "{e}");
    // somebody changes the file; reading it again is a command, and a rebuild does it too
    std::fs::write(
        dir.join("shared.sfparams"),
        sf_core::paramlink::shared_json(&[sf_core::paramlink::SourceParam {
            name: "thickness".into(),
            expression: "4".into(),
            unit: "mm".into(),
            comment: String::new(),
        }]),
    )
    .unwrap();
    let rr = ok(&run(&r, &mut s, "param.refresh_links", json!({}))).clone();
    assert_eq!(rr["changed"], json!(["thickness"]));
    assert!((volume(&r, &mut s) - 800.0).abs() < 1e-6);
    // save, open in another session: the part builds from the file as it is then
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "b"})));
    std::fs::write(
        dir.join("shared.sfparams"),
        sf_core::paramlink::shared_json(&[sf_core::paramlink::SourceParam {
            name: "thickness".into(),
            expression: "6".into(),
            unit: "mm".into(),
            comment: String::new(),
        }]),
    )
    .unwrap();
    let mut t = Session::new();
    t.project_dir = Some(dir.clone());
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "b.sforge"}),
    ));
    assert!((volume(&r, &mut t) - 20.0 * 10.0 * 6.0).abs() < 1e-6);
    // cut the link: the last value stays and can be edited
    ok(&run(
        &r,
        &mut t,
        "param.unlink",
        json!({"name": "thickness"}),
    ));
    ok(&run(
        &r,
        &mut t,
        "param.set",
        json!({"name": "thickness", "expression": 1}),
    ));
    assert!((volume(&r, &mut t) - 200.0).abs() < 1e-6);
}

#[test]
fn a_file_that_is_away_leaves_the_last_values_and_says_so() {
    let (r, mut s, dir) = setup("away");
    slab(&r, &mut s, json!(2));
    ok(&run(
        &r,
        &mut s,
        "param.save_shared",
        json!({"path": "p.sfparams"}),
    ));
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.link",
        json!({"path": "p.sfparams"}),
    ));
    std::fs::remove_file(dir.join("p.sfparams")).unwrap();
    let v = run(&r, &mut s, "param.refresh_links", json!({}));
    ok(&v);
    assert!(
        v["warnings"].to_string().contains("last values are kept"),
        "{v}"
    );
    let l = ok(&run(&r, &mut s, "param.list", json!({}))).clone();
    assert_eq!(l["parameters"][0]["value"], json!(2.0));
}

#[test]
fn link_errors_are_plain() {
    let (r, mut s, dir) = setup("link_err");
    ok(&run(&r, &mut s, "part.new", json!({})));
    let e = refused(&run(
        &r,
        &mut s,
        "param.link",
        json!({"path": "nope.sfparams"}),
    ));
    assert!(
        e.contains("cannot_read_parameters") && e.contains("could not read"),
        "{e}"
    );
    let e = refused(&run(&r, &mut s, "param.refresh_links", json!({})));
    assert!(
        e.contains("No parameter of this document is read from a file"),
        "{e}"
    );
    std::fs::write(dir.join("t.csv"), "name,value\nw,1\n").unwrap();
    let e = refused(&run(&r, &mut s, "param.link", json!({"path": "t.csv"})));
    assert!(e.contains("use param.import_csv"), "{e}");
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": 5}),
    ));
    let e = refused(&run(
        &r,
        &mut s,
        "param.import_csv",
        json!({"path": "t.csv"}),
    ));
    assert!(e.contains("already has a parameter `w` of its own"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "param.import_csv",
        json!({"path": "t.csv", "names": ["zz"]}),
    ));
    assert!(e.contains("has no parameter `zz`"), "{e}");
    let e = refused(&run(&r, &mut s, "param.unlink", json!({"name": "w"})));
    assert!(e.contains("not read from a file"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "param.save_shared",
        json!({"path": "x", "names": ["nope"]}),
    ));
    assert!(e.contains("no parameter `nope`"), "{e}");
    ok(&run(&r, &mut s, "param.save_shared", json!({"path": "x"})));
    let e = refused(&run(&r, &mut s, "param.save_shared", json!({"path": "x"})));
    assert!(e.contains("file_exists"), "{e}");
    std::fs::write(dir.join("bad.csv"), "name,value\n3d,1\n").unwrap();
    let e = refused(&run(
        &r,
        &mut s,
        "param.import_csv",
        json!({"path": "bad.csv"}),
    ));
    assert!(
        e.contains("row 2") && e.contains("not a valid parameter name"),
        "{e}"
    );
}

#[test]
fn parameters_from_a_spreadsheet_drive_the_part_and_follow_the_file_when_it_is_read_again() {
    let (r, mut s, dir) = setup("csv");
    std::fs::write(
        dir.join("sizes.csv"),
        "name,value,unit,comment\nwidth,20,mm,box width\ndepth,width / 2,mm,\nthickness,3,mm,\n",
    )
    .unwrap();
    ok(&run(&r, &mut s, "part.new", json!({})));
    let i = ok(&run(
        &r,
        &mut s,
        "param.import_csv",
        json!({"path": "sizes.csv"}),
    ))
    .clone();
    assert_eq!(i["linked"], json!(["width", "depth", "thickness"]));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": "depth", "c": "thickness"}),
    ));
    assert!((volume(&r, &mut s) - 20.0 * 10.0 * 3.0).abs() < 1e-6);
    let l = ok(&run(&r, &mut s, "param.list", json!({}))).clone();
    assert_eq!(l["parameters"][0]["comment"], json!("box width"));
    assert_eq!(l["parameters"][0]["link"]["kind"], json!("csv"));
    // the spreadsheet is edited and read again
    std::fs::write(
        dir.join("sizes.csv"),
        "name,value,unit,comment\nwidth,40,mm,box width\ndepth,width / 2,mm,\nthickness,3,mm,\n",
    )
    .unwrap();
    let rr = ok(&run(&r, &mut s, "param.refresh_links", json!({}))).clone();
    assert_eq!(rr["changed"], json!(["width"]));
    assert!((volume(&r, &mut s) - 40.0 * 20.0 * 3.0).abs() < 1e-6);
    // only some rows
    let (r2, mut s2, dir2) = setup("csv_some");
    std::fs::write(dir2.join("s.csv"), "name,value\nwidth,20\nthickness,3\n").unwrap();
    ok(&run(&r2, &mut s2, "part.new", json!({})));
    let i = ok(&run(
        &r2,
        &mut s2,
        "param.import_csv",
        json!({"path": "s.csv", "names": ["width"]}),
    ))
    .clone();
    assert_eq!(i["linked"], json!(["width"]));
}

#[test]
fn document_properties_are_set_listed_and_removed() {
    let (r, mut s, _) = setup("props");
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Supplier", "value": "Acme AS"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "PartNumber", "value": "BR-7"}),
    ));
    let l = ok(&run(&r, &mut s, "part.property_list", json!({}))).clone();
    let rows = l["properties"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let sup = rows.iter().find(|p| p["key"] == "Supplier").unwrap();
    assert_eq!(sup["value"], json!("Acme AS"));
    assert_eq!(sup["standard"], json!(false));
    assert_eq!(
        rows.iter().find(|p| p["key"] == "PartNumber").unwrap()["standard"],
        json!(true)
    );
    // changing one
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Supplier", "value": "Beta AS"}),
    ));
    let l = ok(&run(&r, &mut s, "part.property_list", json!({}))).clone();
    assert_eq!(l["properties"].as_array().unwrap().len(), 2);
    ok(&run(
        &r,
        &mut s,
        "part.property_remove",
        json!({"key": "Supplier"}),
    ));
    let e = refused(&run(
        &r,
        &mut s,
        "part.property_remove",
        json!({"key": "Supplier"}),
    ));
    assert!(e.contains("no property `Supplier`"), "{e}");
    for bad in ["", "9lives", "has space", "a-b"] {
        let e = refused(&run(
            &r,
            &mut s,
            "part.property_set",
            json!({"key": bad, "value": "x"}),
        ));
        assert!(e.contains("not a valid property name"), "{bad}: {e}");
    }
    let e = refused(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Long", "value": "x".repeat(501)}),
    ));
    assert!(e.contains("at most 500"), "{e}");
    // undo takes the removal back
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Temp", "value": "1"}),
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let l = ok(&run(&r, &mut s, "part.property_list", json!({}))).clone();
    assert!(
        l["properties"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["key"] != "Temp")
    );
}
