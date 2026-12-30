#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Document properties with types, units and expressions, called the way an agent calls them.
//! The part is a box 40 x 30 x 20 of density 7.85 g/cm³; mass and cost are worked out here:
//! 40 * 30 * 20 = 24000 mm³ = 24 cm³, 24 * 7.85 = 188.4 g = 0.1884 kg.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup(tag: &str) -> (CommandRegistry, Session, std::path::PathBuf) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let dir = std::env::temp_dir().join(format!("sf-docprops-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (r, s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

fn refused(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    format!("{} {}", v["error"]["code"], v["error"]["message"])
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": "width", "expression": 40}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    ));
    ok(&run(
        r,
        s,
        "part.set_material",
        json!({"material": "Test steel", "density": 7.85}),
    ));
}

fn get(r: &CommandRegistry, s: &mut Session, key: &str) -> Value {
    ok(&run(r, s, "part.property_get", json!({"key": key})))["property"].clone()
}

#[test]
fn mass_from_the_model_drives_a_cost_and_follows_a_parameter() {
    let (r, mut s, _) = setup("mass");
    block(&r, &mut s);
    // the standard Mass, never set, is the model's: 0.1884 kg
    let m = get(&r, &mut s, "Mass");
    assert!(near(m["number"].as_f64().unwrap(), 0.1884), "{m}");
    assert_eq!(m["unit"], json!("kg"));
    assert_eq!(m["from_model"], json!(true));
    // a cost of 4 EUR per kg
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Cost", "unit": "EUR", "expression": "Mass * 4"}),
    ));
    let c = get(&r, &mut s, "Cost");
    assert!(near(c["number"].as_f64().unwrap(), 0.1884 * 4.0), "{c}");
    assert_eq!(c["type"], json!("number"));
    // mass in grams as a property of its own
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Grams", "type": "number", "unit": "g", "expression": "Mass"}),
    ));
    assert_eq!(get(&r, &mut s, "Grams")["value"], json!("188.4 g"));
    // width 40 -> 50: 50 * 30 * 20 = 30000 mm³ = 30 cm³ x 7.85 = 235.5 g
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "width", "expression": 50}),
    ));
    // the stored text (what the parts list and older readers see) followed too
    let stored = s.entry(None).unwrap().1.doc.model["properties"]["Grams"].clone();
    assert_eq!(stored, json!("235.5 g"));
    assert_eq!(get(&r, &mut s, "Grams")["value"], json!("235.5 g"));
    let c = get(&r, &mut s, "Cost");
    assert!(near(c["number"].as_f64().unwrap(), 0.2355 * 4.0), "{c}");
    // a length from a parameter, in cm
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Span", "type": "number", "unit": "cm", "expression": "width + 5"}),
    ));
    assert_eq!(get(&r, &mut s, "Span")["value"], json!("5.5 cm"));
    // a template for the title block
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "PartNumber", "value": "BR-7"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Revision", "value": "B"}),
    ));
    let t = ok(&run(
        &r,
        &mut s,
        "part.property_resolve",
        json!({"expression": "{PartNumber}/{Revision} {width}"}),
    ));
    assert_eq!(t["text"], json!("BR-7/B 50"));
    // the full list: standard ones first, then the document's own
    let l = ok(&run(&r, &mut s, "part.property_list", json!({})));
    let names: Vec<&str> = l["all"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(&names[..3], ["Title", "PartNumber", "Description"]);
    assert!(names.ends_with(&["Grams", "Span"]), "{names:?}");
    assert_eq!(
        l["all"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "Material")
            .unwrap()["value"],
        json!("Test steel")
    );
}

#[test]
fn types_are_checked_and_kept_through_save_and_open() {
    let (r, mut s, dir) = setup("file");
    ok(&run(&r, &mut s, "part.new", json!({})));
    for (args, why) in [
        (
            json!({"key": "Due", "type": "date", "value": "2026-02-30"}),
            "not a date",
        ),
        (
            json!({"key": "N", "type": "number", "value": "ten"}),
            "not a number",
        ),
        (
            json!({"key": "Ok", "type": "yes_no", "value": "perhaps"}),
            "not yes or no",
        ),
        (
            json!({"key": "X", "type": "colour", "value": "red"}),
            "not a property type",
        ),
        (
            json!({"key": "T", "value": "x", "unit": "kg"}),
            "Only a number",
        ),
    ] {
        let e = refused(&run(&r, &mut s, "part.property_set", args));
        assert!(e.contains(why), "{e}");
    }
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Due", "type": "date", "value": "2026-12-24"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Weight", "type": "number", "unit": "kg", "value": "750 g"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Heavy", "type": "yes_no", "expression": "Weight > 0.5"}),
    ));
    // a plain value without a type keeps the type it has
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Weight", "value": "0.25"}),
    ));
    assert_eq!(get(&r, &mut s, "Weight")["value"], json!("0.25 kg"));
    assert_eq!(get(&r, &mut s, "Heavy")["value"], json!("No"));
    ok(&run(
        &r,
        &mut s,
        "part.property_set",
        json!({"key": "Weight", "value": "1.5"}),
    ));
    assert_eq!(get(&r, &mut s, "Heavy")["value"], json!("Yes"));
    let path = dir.join("props.sforge");
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": path.display().to_string()}),
    ));
    let mut s2 = Session::new();
    ok(&run(
        &r,
        &mut s2,
        "document.open",
        json!({"path": path.display().to_string()}),
    ));
    let w = get(&r, &mut s2, "Weight");
    assert_eq!(w["type"], json!("number"));
    assert_eq!(w["number"], json!(1.5));
    let h = get(&r, &mut s2, "Heavy");
    assert_eq!(h["expression"], json!("Weight > 0.5"));
    assert_eq!(h["value"], json!("Yes"));
    assert_eq!(get(&r, &mut s2, "Due")["type"], json!("date"));
    // a loop is refused
    let e = refused(&run(
        &r,
        &mut s2,
        "part.property_set",
        json!({"key": "Weight", "expression": "Heavy + 1"}),
    ));
    assert!(e.contains("refers to itself"), "{e}");
    // removing gives the list back without it
    let l = ok(&run(
        &r,
        &mut s2,
        "part.property_remove",
        json!({"key": "Due"}),
    ));
    assert!(
        l["properties"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["key"] != "Due")
    );
}
