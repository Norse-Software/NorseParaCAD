#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bend table on a drawing follows the bend deduction table of the part: a bend with a row
//! has the allowance the row gives, not the K-factor's. By hand: 90 degrees on r 2 in 2 mm sheet
//! has 2 (2 + 2) tan 45 = 8 mm of setback, a deduction of 3.2 leaves 4.8; the K-factor would give
//! pi/2 x (2 + 0.4 x 2) = 4.398. (Wave 5, agent 5.4.)

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn bench(tag: &str) -> (CommandRegistry, Session) {
    sf_kernel::init();
    let dir = std::env::temp_dir().join(format!("sf-bendded-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_drawing::commands::register(&mut r);
    let mut s = Session::new();
    s.project_dir = Some(dir);
    (r, s)
}

fn ok(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let v = r.call(s, name, args).0;
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

#[test]
fn the_bend_table_on_the_drawing_uses_the_deduction_of_the_part() {
    let (r, mut s) = bench("table");
    ok(&r, &mut s, "part.new", json!({}));
    ok(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    ok(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
    );
    ok(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 20}),
    );
    ok(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"angle": 90, "deduction": 3.2}),
    );
    ok(
        &r,
        &mut s,
        "document.save",
        json!({"path": "p.sforge", "overwrite": true}),
    );
    ok(&r, &mut s, "drawing.new", json!({"title": "P"}));
    let view = ok(
        &r,
        &mut s,
        "drawing.add_flat_pattern_view",
        json!({"file": "p.sforge", "scale": 1.0, "at": [180, 150]}),
    )["view"]
        .as_i64()
        .unwrap();
    let t = ok(&r, &mut s, "drawing.add_bend_table", json!({"view": view}));
    let got = t["bends"][0]["allowance"].as_f64().unwrap();
    assert!((got - 4.8).abs() < 1e-3, "{got}");
    assert!((got - PI / 2.0 * 2.8).abs() > 0.3, "not the K-factor's");
    // the flat view is 100 + 4.8 + 20 long
    let info = ok(&r, &mut s, "drawing.info", json!({}))["sheets"][0].clone();
    let v = info["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == json!(view))
        .unwrap()
        .clone();
    let (w, h) = (
        v["size"]["width"].as_f64().unwrap(),
        v["size"]["height"].as_f64().unwrap(),
    );
    assert!((w.max(h) - (100.0 + 4.8 + 20.0)).abs() < 1e-3, "{w} x {h}");
}
