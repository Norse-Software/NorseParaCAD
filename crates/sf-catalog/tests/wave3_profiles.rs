#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 3, agent 3.5: profiles made with their radii, and the section as a sketch that can be
//! swept. Expected numbers are worked here from textbook formulas (area of a section with its
//! root or corner radii) and from areas typed from the standards' tables by hand, not from the
//! crate. Both the tables and those published areas are unchecked by a person.

use std::f64::consts::PI;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (Rc<CommandRegistry>, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_catalog::register(&mut r);
    let r = Rc::new(r);
    let mut s = Session::new();
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn ok(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let v = r.call(s, name, args).0;
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

fn volume(r: &CommandRegistry, s: &mut Session, doc: &Value) -> f64 {
    ok(r, s, "part.measure", json!({"doc": doc}))["total_volume"]
        .as_f64()
        .unwrap()
}

#[test]
fn an_h_beam_has_the_published_area_and_mass_per_metre() {
    let (r, mut s) = setup();
    // HEA 200 and HEB 200, 1 m: the published areas (53.8 and 78.1 cm^2) with the root radii
    for (kind, area_cm2) in [("hea", 53.8), ("heb", 78.1)] {
        let made = ok(
            &r,
            &mut s,
            "catalog.make",
            json!({"kind": kind, "size": "200", "length": 1000}),
        );
        let v = volume(&r, &mut s, &made["doc"]);
        assert!(
            (v - area_cm2 * 100.0 * 1000.0).abs() < 0.003 * v,
            "{kind}: {v}"
        );
        // steel at 7.85 g/cm^3: 42.3 and 61.3 kg per metre
        let kg = v * 7.85e-6;
        let want = if kind == "hea" { 42.3 } else { 61.3 };
        assert!((kg - want).abs() < 0.01 * want, "{kind}: {kg} kg");
    }
}

#[test]
fn the_root_radius_adds_exactly_what_the_fillet_formula_says() {
    let (r, mut s) = setup();
    // HEA 200: h 190, b 200, tw 6.5, tf 10, r 18. Sharp: 2 b tf + (h - 2 tf) tw = 5105; the four
    // fillets add (4 - pi) r^2 = 278.1: a bar 250 long differs by that much per mm
    let made = ok(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "hea", "size": "200", "length": 250}),
    );
    let v = volume(&r, &mut s, &made["doc"]);
    let sharp = 2.0 * 200.0 * 10.0 + (190.0 - 20.0) * 6.5;
    let fillets = (4.0 - PI) * 18.0 * 18.0;
    assert!((v - (sharp + fillets) * 250.0).abs() < 1e-3 * v, "{v}");
    assert!(v > sharp * 250.0 + 0.9 * fillets * 250.0);
}

#[test]
fn a_rolled_angle_and_a_hollow_section_lose_and_gain_by_their_radii() {
    let (r, mut s) = setup();
    // 50x50x5, r1 7, r2 3.5: 475 + (1 - pi/4)(49 - 24.5) = 480.26 mm^2 (published 4.80 cm^2)
    let a = ok(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "angle_rolled", "size": "50x50x5", "length": 100}),
    );
    let want = (475.0 + (1.0 - PI / 4.0) * (49.0 - 2.0 * 12.25)) * 100.0;
    assert!((volume(&r, &mut s, &a["doc"]) - want).abs() < 1e-3 * want);
    // 100x100x5 hollow: ro = 10, ri = 5: 10000 - (4 - pi) 100 - (8100 - (4 - pi) 25)
    let h = ok(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "rhs", "size": "100x100x5", "length": 100}),
    );
    let area = 10000.0 - (4.0 - PI) * 100.0 - (90.0 * 90.0 - (4.0 - PI) * 25.0);
    let want = area * 100.0;
    assert!((volume(&r, &mut s, &h["doc"]) - want).abs() < 1e-3 * want);
    // a round bar and a square bar
    let rb = ok(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "en10060", "size": "20", "length": 50}),
    );
    assert!((volume(&r, &mut s, &rb["doc"]) - PI * 100.0 * 50.0).abs() < 1e-3 * PI * 5000.0);
    let sb = ok(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "en10059", "size": "20", "length": 50}),
    );
    assert!((volume(&r, &mut s, &sb["doc"]) - 20000.0).abs() < 1.0);
}

#[test]
fn the_section_sketch_of_a_profile_can_be_swept_along_a_path() {
    let (r, mut s) = setup();
    // IPE 100 (h 100, b 55, tw 4.1, tf 5.7, r 7): area 1032.3 mm^2 = 10.3 cm^2 published
    let made = ok(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "ipe", "size": "100", "length": 10}),
    );
    let doc = made["doc"].clone();
    // the profile's own sketch is the first one of the document
    let id = (1..=20)
        .find(|n| {
            r.call(&mut s, "sketch.info", json!({"doc": doc, "sketch": n}))
                .0["ok"]
                == json!(true)
        })
        .expect("a sketch in the part");
    let path = ok(&r, &mut s, "sketch.new_space", json!({"doc": doc}))["sketch"]
        .as_i64()
        .unwrap();
    ok(
        &r,
        &mut s,
        "sketch.add_space_polyline",
        json!({"doc": doc, "sketch": path, "points": [[0, 0, 0], [0, 0, 300]]}),
    );
    let sw = ok(
        &r,
        &mut s,
        "feature.add_sweep",
        json!({"doc": doc, "sketch_id": id, "path_id": path, "operation": "new",
               "body_name": "Swept"}),
    );
    assert_eq!(sw["built"], json!(true), "{sw}");
    let m = ok(&r, &mut s, "part.measure", json!({"doc": doc}));
    let swept = m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Swept")
        .unwrap();
    let area = 2.0 * 55.0 * 5.7 + (100.0 - 11.4) * 4.1 + (4.0 - PI) * 49.0;
    let v = swept["volume"].as_f64().unwrap();
    assert!(
        (v - area * 300.0).abs() < 2e-3 * v,
        "{v} against {}",
        area * 300.0
    );
}
