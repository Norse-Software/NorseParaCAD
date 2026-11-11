#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A part derived from another part file: scale, mirror, following the file, and a missing source.
//! Every expected number is worked out here from the 40 x 30 x 20 box.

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
    let d = std::env::temp_dir().join(format!("sf_derive_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A part file with one box of the given size, saved at `path`.
fn save_box(r: &CommandRegistry, path: &std::path::Path, size: [f64; 3]) {
    let mut s = Session::new();
    ok(&run(r, &mut s, "part.new", json!({})));
    ok(&run(
        r,
        &mut s,
        "feature.add_primitive",
        json!({"a": size[0], "b": size[1], "c": size[2]}),
    ));
    ok(&run(
        r,
        &mut s,
        "document.save",
        json!({"path": path.display().to_string(), "overwrite": true}),
    ));
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn bbox(b: &Value) -> ([f64; 3], [f64; 3]) {
    let v = |k: &str| [0, 1, 2].map(|i| b["bbox"][k][i].as_f64().unwrap());
    (v("min"), v("max"))
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
}

fn derived(r: &CommandRegistry, source: &std::path::Path, extra: Value) -> (Session, Value) {
    let mut s = Session::new();
    ok(&run(r, &mut s, "part.new", json!({})));
    let mut args = json!({"source": source.display().to_string()});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    let out = run(r, &mut s, "part.derive", args);
    (s, out)
}

#[test]
fn scale_one_half_of_a_40_30_20_box_has_volume_3000() {
    let r = registry();
    let dir = folder("scale");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({"scale": 0.5}));
    assert_eq!(ok(&out)["built"], json!(true), "{out}");
    let b = bodies(&r, &mut s);
    assert_eq!(b.len(), 1);
    // formula: 0.5^3 * 40 * 30 * 20
    let want = 0.5_f64.powi(3) * 40.0 * 30.0 * 20.0;
    assert!(near(b[0]["volume"].as_f64().unwrap(), want), "{}", b[0]);
    let (lo, hi) = bbox(&b[0]);
    assert!(
        close3(lo, [0.0; 3]) && close3(hi, [20.0, 15.0, 10.0]),
        "{}",
        b[0]
    );
}

#[test]
fn per_axis_scale_multiplies_the_three_sides() {
    let r = registry();
    let dir = folder("axes");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(
        &r,
        &src,
        json!({"scale_x": 2, "scale_y": 1, "scale_z": 0.25}),
    );
    ok(&out);
    let b = &bodies(&r, &mut s)[0];
    assert!(
        near(
            b["volume"].as_f64().unwrap(),
            40.0 * 2.0 * 30.0 * 20.0 * 0.25
        ),
        "{b}"
    );
    let (_, hi) = bbox(b);
    assert!(close3(hi, [80.0, 30.0, 5.0]), "{b}");
}

#[test]
fn mirror_puts_the_body_on_the_other_side_of_the_plane() {
    let r = registry();
    let dir = folder("mirror");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    for (plane, lo, hi) in [
        ("YZ", [-40.0, 0.0, 0.0], [0.0, 30.0, 20.0]),
        ("XZ", [0.0, -30.0, 0.0], [40.0, 0.0, 20.0]),
        ("XY", [0.0, 0.0, -20.0], [40.0, 30.0, 0.0]),
    ] {
        let (mut s, out) = derived(&r, &src, json!({"mirror": plane}));
        ok(&out);
        let b = &bodies(&r, &mut s)[0];
        assert!(near(b["volume"].as_f64().unwrap(), 24000.0), "{plane} {b}");
        let (l, h) = bbox(b);
        assert!(close3(l, lo) && close3(h, hi), "{plane} {b}");
    }
}

#[test]
fn scale_and_mirror_together() {
    let r = registry();
    let dir = folder("both");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({"scale": 0.5, "mirror": "YZ"}));
    ok(&out);
    let b = &bodies(&r, &mut s)[0];
    assert!(near(b["volume"].as_f64().unwrap(), 3000.0), "{b}");
    let (lo, hi) = bbox(b);
    assert!(
        close3(lo, [-20.0, 0.0, 0.0]) && close3(hi, [0.0, 15.0, 10.0]),
        "{b}"
    );
}

#[test]
fn a_changed_source_is_followed_on_rebuild_and_on_refresh() {
    let r = registry();
    let dir = folder("follow");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({"scale": 0.5}));
    ok(&out);
    // the source grows to 50 long
    save_box(&r, &src, [50.0, 30.0, 20.0]);
    let refreshed = run(&r, &mut s, "part.derive_refresh", json!({}));
    assert_eq!(
        ok(&refreshed)["refreshed"][0]["changed"],
        json!(true),
        "{refreshed}"
    );
    let b = &bodies(&r, &mut s)[0];
    assert!(
        near(b["volume"].as_f64().unwrap(), 0.125 * 50.0 * 30.0 * 20.0),
        "{b}"
    );
    // nothing changed since: refresh says so
    let again = run(&r, &mut s, "part.derive_refresh", json!({}));
    assert_eq!(
        ok(&again)["refreshed"][0]["changed"],
        json!(false),
        "{again}"
    );
    // the file grows again and nobody asks: the next rebuild (any change) follows it
    save_box(&r, &src, [60.0, 30.0, 20.0]);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "unrelated", "expression": 1}),
    ));
    let b = &bodies(&r, &mut s)[0];
    assert!(
        near(b["volume"].as_f64().unwrap(), 0.125 * 60.0 * 30.0 * 20.0),
        "{b}"
    );
}

#[test]
fn with_auto_refresh_off_only_refresh_reads_the_file_again() {
    let r = registry();
    let dir = folder("manual");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({"auto_refresh": false}));
    ok(&out);
    save_box(&r, &src, [10.0, 10.0, 10.0]);
    // a rebuild (any command that rebuilds) keeps the old result and says why
    let rebuilt = run(&r, &mut s, "part.rebuild", json!({}));
    assert!(
        near(bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(), 24000.0),
        "{rebuilt}"
    );
    run(&r, &mut s, "part.derive_refresh", json!({}));
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        1000.0
    ));
}

#[test]
fn a_missing_source_keeps_the_last_result_and_warns() {
    let r = registry();
    let dir = folder("missing");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({"scale": 0.5}));
    ok(&out);
    std::fs::remove_file(&src).unwrap();
    let refreshed = run(&r, &mut s, "part.derive_refresh", json!({}));
    assert_eq!(
        ok(&refreshed)["refreshed"][0]["missing"],
        json!(true),
        "{refreshed}"
    );
    let warnings = refreshed["warnings"].to_string();
    assert!(warnings.contains("missing"), "{refreshed}");
    // the part is still there
    let b = &bodies(&r, &mut s)[0];
    assert!(near(b["volume"].as_f64().unwrap(), 3000.0), "{b}");
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert!(
        rebuilt["log"].to_string().contains("missing") || rebuilt.to_string().contains("missing"),
        "{rebuilt}"
    );
}

#[test]
fn deriving_from_a_file_that_is_not_there_is_refused() {
    let r = registry();
    let dir = folder("none");
    let (_, out) = derived(&r, &dir.join("nothing.sforge"), json!({}));
    assert_eq!(out["ok"], json!(false), "{out}");
    assert_eq!(out["error"]["code"], json!("source_unreadable"), "{out}");
}

#[test]
fn undo_redo_save_and_reopen() {
    let r = registry();
    let dir = folder("undo");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({"scale": 0.5, "mirror": "YZ"}));
    ok(&out);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(bodies(&r, &mut s).is_empty());
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        3000.0
    ));
    // save, delete the source, reopen: the cached result carries the part
    let mine = dir.join("mine.sforge");
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": mine.display().to_string()}),
    ));
    std::fs::remove_file(&src).unwrap();
    let mut s2 = Session::new();
    ok(&run(
        &r,
        &mut s2,
        "document.open",
        json!({"path": mine.display().to_string()}),
    ));
    let b = &bodies(&r, &mut s2)[0];
    assert!(near(b["volume"].as_f64().unwrap(), 3000.0), "{b}");
    let (lo, hi) = bbox(b);
    assert!(
        close3(lo, [-20.0, 0.0, 0.0]) && close3(hi, [0.0, 15.0, 10.0]),
        "{b}"
    );
}

#[test]
fn the_feature_is_one_derived_entry_named_for_the_source() {
    let r = registry();
    let dir = folder("tree");
    let src = dir.join("bracket.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({}));
    let name = ok(&out)["name"].as_str().unwrap().to_owned();
    assert_eq!(name, "Derived (bracket)");
    let info = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    let list = info["features"].as_array().unwrap();
    assert_eq!(list.len(), 1, "{info}");
    assert_eq!(list[0]["type"], json!("derived"));
}

#[test]
fn a_scale_expression_follows_a_parameter() {
    let r = registry();
    let dir = folder("param");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let (mut s, out) = derived(&r, &src, json!({"scale": "k"}));
    // no parameter k yet: the feature is there but does not build
    assert_eq!(ok(&out)["built"], json!(false), "{out}");
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "k", "expression": "0.5"}),
    ));
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        3000.0
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "k", "expression": "2"}),
    ));
    assert!(near(
        bodies(&r, &mut s)[0]["volume"].as_f64().unwrap(),
        8.0 * 24000.0
    ));
}

#[test]
fn a_part_cannot_be_derived_from_itself() {
    let r = registry();
    let dir = folder("self");
    let src = dir.join("box.sforge");
    save_box(&r, &src, [40.0, 30.0, 20.0]);
    let mut s = Session::new();
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": src.display().to_string()}),
    ));
    let out = run(
        &r,
        &mut s,
        "part.derive",
        json!({"source": src.display().to_string()}),
    );
    assert_eq!(out["ok"], json!(false), "{out}");
}

#[test]
fn parameters_of_the_source_can_be_copied_as_plain_values() {
    let r = registry();
    let dir = folder("copyparams");
    let src = dir.join("plate.sforge");
    let mut s0 = Session::new();
    ok(&run(&r, &mut s0, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s0,
        "param.set",
        json!({"name": "width", "expression": "42"}),
    ));
    ok(&run(
        &r,
        &mut s0,
        "feature.add_primitive",
        json!({"a": "width", "b": 10, "c": 5}),
    ));
    ok(&run(
        &r,
        &mut s0,
        "document.save",
        json!({"path": src.display().to_string()}),
    ));
    let (mut s, out) = derived(&r, &src, json!({"include_parameters": true}));
    assert_eq!(
        ok(&out)["parameters_copied"],
        json!(["plate_width"]),
        "{out}"
    );
    let p = ok(&run(&r, &mut s, "param.list", json!({}))).clone();
    assert_eq!(p["parameters"][0]["name"], json!("plate_width"));
    assert!(near(p["parameters"][0]["value"].as_f64().unwrap(), 42.0));
    // sketches are not carried
    let bad = run(
        &r,
        &mut s,
        "part.derive",
        json!({"source": src.display().to_string(), "include_sketches": true}),
    );
    assert_eq!(bad["ok"], json!(false));
}
