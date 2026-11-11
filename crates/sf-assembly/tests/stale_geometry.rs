#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An assembly that cannot find the geometry a constraint held on to again (a part made much
//! bigger or smaller) must say so. It used to report itself built, with the constraint quietly
//! holding the parts to where they had been.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

/// A cylinder part whose radius is the parameter `r`, saved as `file`.
fn cylinder(r: &CommandRegistry, s: &mut Session, file: &str) -> String {
    let doc = ok(&run(r, s, "part.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": "r", "expression": 10}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": "r", "b": 20}),
    ));
    ok(&run(r, s, "document.save", json!({"path": file})));
    doc
}

fn set_radius(r: &CommandRegistry, s: &mut Session, doc: &str, file: &str, value: f64) {
    ok(&run(
        r,
        s,
        "param.set",
        json!({"doc": doc, "name": "r", "expression": value}),
    ));
    ok(&run(
        r,
        s,
        "document.save",
        json!({"doc": doc, "path": file, "overwrite": true}),
    ));
}

#[test]
fn a_constraint_that_lost_its_geometry_is_named_in_the_report() {
    sf_kernel::init();
    let dir = std::env::temp_dir().join(format!("sf-stale-geometry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    let mut s = Session::new();
    s.project_dir = Some(dir);

    let a = cylinder(&r, &mut s, "one");
    let b = cylinder(&r, &mut s, "two");
    let asm = ok(&run(&r, &mut s, "assembly.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "one.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "two.sforge", "position": [50, 0, 0]}),
    ));
    let side = |n: &str| json!({"occurrence": n, "face": {"where": {"type": "cylinder"}}});
    let made = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "revolute", "a": side("one:1"), "b": side("two:1"), "name": "Pin"}),
    );
    ok(&made);
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
    assert!(info["report"].get("stale").is_none(), "{info}");

    // a little bigger: the faces are found again
    set_radius(&r, &mut s, &a, "one", 11.0);
    set_radius(&r, &mut s, &b, "two", 11.0);
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert!(info["report"].get("stale").is_none(), "{}", info["report"]);

    // nearly twice as big: they are not, and the report says which constraint stands on
    // what it remembered
    set_radius(&r, &mut s, &a, "one", 20.0);
    set_radius(&r, &mut s, &b, "two", 20.0);
    let info = ok(&run(&r, &mut s, "assembly.info", json!({"doc": asm}))).clone();
    let stale = info["report"]["stale"]
        .as_array()
        .expect("a list of stale constraints");
    assert_eq!(stale.len(), 1, "{}", info["report"]);
    assert!(
        stale[0].as_str().unwrap().starts_with("Pin"),
        "{}",
        info["report"]
    );
}
