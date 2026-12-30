#![allow(clippy::unwrap_used, clippy::expect_used)]
//! P2 error UX: the problems the part says, with their catalogue codes and words
//! (`sf_part::problems`, `docs/STUDY-MODELLING-ERRORS.md` section 5): a fillet or a chamfer that
//! does not fit, a profile that is not closed (with where it is open), a change that stops a
//! later feature from building (`broke_later` in the answer), and the over-constraining dimension
//! choice of `sketch.constrain` (`if_over`: reference, replace, ask). Fault injection: each case
//! builds the failing model with the real kernel.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_part::problems;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    let made = r.call(&mut s, "part.new", json!({})).0;
    assert_eq!(made["ok"], json!(true));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

/// A 40 x 30 x 20 box from the origin.
fn block(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ))["feature"]
        .as_i64()
        .unwrap()
}

/// The error of the rebuild for feature `id`.
fn error_of(r: &CommandRegistry, s: &mut Session, id: i64) -> Value {
    let rebuilt = ok(&run(r, s, "part.rebuild", json!({})));
    rebuilt["errors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["feature"] == json!(id))
        .cloned()
        .unwrap_or(Value::Null)
}

#[test]
fn a_fillet_and_a_chamfer_that_do_not_fit_say_so_with_the_number() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let f = ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 0, 20]}], "radius": 45}),
    ));
    assert_eq!(f["built"], json!(false), "{f}");
    assert_eq!(f["error_code"], problems::FILLET_TOO_LARGE, "{f}");
    let e = error_of(&r, &mut s, f["feature"].as_i64().unwrap());
    assert_eq!(e["code"], problems::FILLET_TOO_LARGE, "{e}");
    assert!(
        e["words"].as_str().unwrap().contains("(45 mm)"),
        "the number with its unit: {e}"
    );
    // the kernel's own words are kept for agents and the tests that read them
    assert!(e["message"].as_str().unwrap().contains("fillet failed"));

    let (r, mut s) = setup();
    block(&r, &mut s);
    let c = ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [20, 0, 20]}], "distance": 35}),
    ));
    assert_eq!(c["built"], json!(false), "{c}");
    let e = error_of(&r, &mut s, c["feature"].as_i64().unwrap());
    assert_eq!(e["code"], problems::CHAMFER_TOO_LARGE, "{e}");
    assert!(e["words"].as_str().unwrap().contains("(35 mm)"), "{e}");
}

#[test]
fn an_extrude_of_an_outline_with_a_gap_says_where_it_is_open() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    // a rectangle with its last corner 0.4 mm short of the first
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[0.4, 0], [30, 0], [30, 20], [0, 20], [0, 0]]}),
    ));
    let x = ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10}),
    ));
    assert_eq!(x["built"], json!(false), "{x}");
    let e = error_of(&r, &mut s, x["feature"].as_i64().unwrap());
    assert_eq!(e["code"], problems::PROFILE_OPEN, "{e}");
    let message = e["message"].as_str().unwrap();
    assert!(
        message.contains("has no closed profile: 2 ends do not meet, 0.4 mm apart at"),
        "{message}"
    );
    let words = e["words"].as_str().unwrap();
    assert!(words.contains("0.4 mm apart"), "{words}");
    assert!(words.ends_with("draw the missing line."), "{words}");
}

#[test]
fn a_change_that_stops_a_later_feature_from_building_names_it() {
    let (r, mut s) = setup();
    let b = block(&r, &mut s);
    let f = ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 0, 20]}], "radius": 6}),
    ));
    assert_eq!(f["built"], json!(true), "{f}");
    let fillet = f["feature"].as_i64().unwrap();
    // the program has built the part as it is (as the window does after every change)
    ok(&run(&r, &mut s, "part.rebuild", json!({})));
    let changed = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": b, "set": {"c": 5}}),
    );
    let res = ok(&changed);
    assert_eq!(res["built"], json!(true), "the box itself builds: {res}");
    let later = res["broke_later"].as_array().expect("broke_later");
    assert_eq!(later.len(), 1, "{res}");
    assert_eq!(later[0]["feature"], json!(fillet));
    assert_eq!(later[0]["code"], problems::FILLET_TOO_LARGE);
    assert!(later[0]["changed"].as_str().is_some_and(|n| !n.is_empty()));
    assert!(later[0]["doc"].is_string());
    let warned = changed["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .any(|w| w.contains("stopped") && w.contains("from building"));
    assert!(warned, "{changed}");
    // a change that breaks nothing new says nothing of it
    ok(&run(&r, &mut s, "part.rebuild", json!({})));
    let again = ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": b, "set": {"a": 41}}),
    ));
    assert!(again["broke_later"].is_null(), "{again}");
}

/// A welded centre rectangle held by its width (d1) and height (d2): fully constrained.
fn held_rectangle(r: &CommandRegistry, s: &mut Session) -> (i64, Vec<u64>) {
    let sk = ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    let v = ok(&run(
        r,
        s,
        "sketch.add_rectangle_center",
        json!({"sketch": sk, "center": [0, 0], "corner": [20, 10], "weld": true}),
    ));
    let c: Vec<u64> = v["points"]
        .as_array()
        .unwrap()
        .iter()
        .take(4)
        .map(|p| p.as_u64().unwrap())
        .collect();
    for (a, b, value) in [(0, 1, 50), (1, 2, 30)] {
        ok(&run(
            r,
            s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "distance", "points": [c[a], c[b]], "value": value}),
        ));
    }
    (sk, c)
}

fn constraint_count(r: &CommandRegistry, s: &mut Session, sk: i64) -> usize {
    ok(&run(r, s, "sketch.info", json!({"sketch": sk})))["constraints"]
        .as_array()
        .unwrap()
        .len()
}

#[test]
fn an_over_constraining_dimension_can_be_asked_about_made_a_reference_or_kept_driving() {
    let (r, mut s) = setup();
    let (sk, c) = held_rectangle(&r, &mut s);
    let before = constraint_count(&r, &mut s, sk);
    let top = |extra: Value| {
        let mut a = json!({"sketch": sk, "kind": "distance", "points": [c[2], c[3]], "value": 70});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    // ask: nothing changes, the answer says what it meets
    let asked = run(
        &r,
        &mut s,
        "sketch.constrain",
        top(json!({"if_over": "ask"})),
    );
    assert_eq!(asked["ok"], json!(false), "{asked}");
    assert_eq!(asked["error"]["code"], "would_over_constrain");
    let others = asked["error"]["details"]["others"].as_array().unwrap();
    assert!(!others.is_empty(), "{asked}");
    assert_eq!(
        constraint_count(&r, &mut s, sk),
        before,
        "nothing was added"
    );
    // reference: as `reference_if_over`
    let refd = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        top(json!({"if_over": "reference"})),
    ));
    assert_eq!(refd["made_reference"], json!(true), "{refd}");
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(constraint_count(&r, &mut s, sk), before);
    // replace: it drives, and what it fought is taken out and named
    let kept = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        top(json!({"if_over": "replace"})),
    ));
    assert_eq!(kept["driving"], json!(true), "{kept}");
    let replaced: Vec<&str> = kept["replaced"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(!replaced.is_empty(), "{kept}");
    assert!(
        replaced.contains(&"d1"),
        "the width it fights is the dimension taken out: {replaced:?}"
    );
    assert_eq!(kept["status"]["solved"], json!(true), "{kept}");
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    let made = info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["id"] == kept["constraint"])
        .unwrap()
        .clone();
    assert_eq!(made["driving"], json!(true), "{made}");
    // without either flag it is as before: added, and the sketch conflicts
    let (r, mut s) = setup();
    let (sk, c) = held_rectangle(&r, &mut s);
    let fight = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": [c[2], c[3]], "value": 70}),
    ));
    assert_eq!(fight["driving"], json!(true));
    assert!(fight["replaced"].is_null() && fight["made_reference"].is_null());
}

/// Run 6: a dimension that only repeats the others (a horizontal distance of 40 on a
/// horizontal line already 40 long) is asked about as one that fights them, and made a
/// reference it takes no degree of freedom away.
#[test]
fn a_repeating_dimension_is_asked_about_and_as_a_reference_leaves_the_freedoms() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    let line = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [-30.125, 7.625], "to": [9.875, 7.9]}),
    ));
    let id = line["entities"][0].as_u64().unwrap();
    let ends: Vec<u64> = line["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap())
        .collect();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "horizontal", "entities": [id]}),
    ));
    let d1 = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": ends, "value": 40, "if_over": "ask"}),
    ));
    let dof = d1["status"]["degrees_of_freedom"].clone();
    assert_eq!(dof, json!(2), "{d1}");
    let again = |extra: &str| json!({"sketch": sk, "kind": "distance_x", "points": ends, "value": 40, "if_over": extra});
    let asked = run(&r, &mut s, "sketch.constrain", again("ask"));
    assert_eq!(asked["error"]["code"], "would_over_constrain", "{asked}");
    let others = asked["error"]["details"]["others"].as_array().unwrap();
    assert!(others.contains(&json!("d1")), "{asked}");
    let refd = ok(&run(&r, &mut s, "sketch.constrain", again("reference")));
    assert_eq!(refd["made_reference"], json!(true), "{refd}");
    assert_eq!(refd["status"]["degrees_of_freedom"], dof, "{refd}");
}
