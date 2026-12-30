#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A new part starts in the default material of the open project, with its density, so that its
//! mass is right from the first feature. The expected mass is worked out by hand: a box of
//! 10 x 20 x 30 mm is 6 cm3, and oak has 0.74 g/cm3 in the library, 4.44 g.

mod common;

use common::{Client, scratch};
use serde_json::json;

fn block(c: &mut Client) -> (serde_json::Value, f64) {
    let made = c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10.0, "b": 20.0, "c": 30.0}),
    );
    let m = c.ok("part_measure", json!({}));
    (made, m["bodies"][0]["mass_g"].as_f64().unwrap())
}

#[test]
fn a_new_part_takes_the_material_of_the_open_project() {
    let dir = scratch("project-material");
    let cfg = dir.join("cfg");
    let mut c = Client::start_env(
        &["--project", dir.to_str().unwrap()],
        &[("SF_CONFIG_DIR", cfg.to_str().unwrap())],
    );
    std::fs::create_dir_all(dir.join("shop")).unwrap();

    let (made, mass) = block(&mut c);
    assert!(made.get("material").is_none());
    assert!((mass - 6.0).abs() < 1e-6, "Generic, 1 g/cm3: {mass}");

    c.ok(
        "project_new",
        json!({"folder": "shop", "name": "Shop", "default_material": "Oak"}),
    );
    let (made, mass) = block(&mut c);
    assert_eq!(made["material"], "Oak");
    assert!((mass - 4.44).abs() < 1e-6, "{mass}");

    // an unknown name is said and the part starts as usual
    c.ok("project_set", json!({"default_material": "Unobtanium"}));
    let (made, mass) = block(&mut c);
    assert!(made.get("material").is_none(), "{made}");
    assert!((mass - 6.0).abs() < 1e-6, "{mass}");

    // no project: no default
    c.ok("project_set", json!({"default_material": "Oak"}));
    c.ok("project_close", json!({}));
    let (made, mass) = block(&mut c);
    assert!(made.get("material").is_none());
    assert!((mass - 6.0).abs() < 1e-6, "{mass}");
    c.finish();
}
