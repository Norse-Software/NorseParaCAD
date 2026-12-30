#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The standard parts that are not threaded fasteners (pins, bearings, retaining rings, keys,
//! O-rings, profiles), called the way an agent calls the catalogue. What is checked is the part
//! that comes out: its volume against the formulas of cylinders, cones, tori, rings with a gap,
//! slots and profile sections, worked out here and not taken from the crate, its box against the
//! sizes of the table, its bodies, and that it can be changed through its parameters, saved and
//! placed in an assembly.

use std::f64::consts::PI;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_standards::parts;

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_catalog::register(&mut r);
    r
}

fn setup() -> (Rc<CommandRegistry>, Session) {
    sf_kernel::init();
    let r = Rc::new(registry());
    let mut s = Session::new();
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn err(v: &Value) -> (String, String, String) {
    assert_eq!(v["ok"], json!(false), "{v}");
    let e = &v["error"];
    (
        e["code"].as_str().unwrap().to_owned(),
        e["message"].as_str().unwrap().to_owned(),
        e["hint"].as_str().unwrap_or("").to_owned(),
    )
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

fn make(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    ok(&run(r, s, "catalog.make", args)).clone()
}

// ------------------------------------------------------------------ formulas

fn disc(d: f64) -> f64 {
    PI * d * d / 4.0
}

/// A cone cut off: radii r1 and r2, height h.
fn frustum(r1: f64, r2: f64, h: f64) -> f64 {
    PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

/// A torus: a circle of radius r swept round a circle of radius big (Pappus).
fn torus(big: f64, r: f64) -> f64 {
    2.0 * PI * PI * big * r * r
}

fn ball(d: f64) -> f64 {
    PI * d * d * d / 6.0
}

/// The part of a disc of radius rho that lies in the strip |y| < g / 2 on the side x > 0:
/// the integral of sqrt(rho^2 - y^2) over the strip.
fn strip(rho: f64, g: f64) -> f64 {
    let h = g / 2.0;
    h * (rho * rho - h * h).sqrt() + rho * rho * (h / rho).asin()
}

/// What a part of a kind must be, from the formulas and the table's row: the total volume, the
/// box of all of it, and how many bodies it has.
struct Want {
    volume: f64,
    min: [f64; 3],
    max: [f64; 3],
    bodies: usize,
}

fn want(kind: &str, row: &parts::Row, l: f64, balls: f64) -> Want {
    let g = |n: &str| row.get(n).unwrap();
    let w = |volume: f64, min: [f64; 3], max: [f64; 3]| Want {
        volume,
        min,
        max,
        bodies: 1,
    };
    match kind {
        "iso2338" | "iso8734" => {
            let d = g("d");
            w(
                disc(d) * l,
                [-d / 2.0, -d / 2.0, 0.0],
                [d / 2.0, d / 2.0, l],
            )
        }
        "iso8752" | "iso13337" => {
            // a tube of d with a wall s and a slot as wide as the wall on the +X side
            let (d, s) = (g("d"), g("s"));
            let (big, small) = (d / 2.0, d / 2.0 - s);
            let area = PI * (big * big - small * small) - (strip(big, s) - strip(small, s));
            let x = (big * big - s * s / 4.0).sqrt();
            w(area * l, [-big, -big, 0.0], [x, big, l])
        }
        "iso2339" => {
            let d = g("d");
            let big = d + l / 50.0;
            w(
                frustum(d / 2.0, big / 2.0, l),
                [-big / 2.0, -big / 2.0, 0.0],
                [big / 2.0, big / 2.0, l],
            )
        }
        "iso15" => {
            let (d, od, b) = (g("d"), g("D"), g("B"));
            let t = 0.1 * (od - d);
            let rings = (disc(od) - disc(od - 2.0 * t)) * b + (disc(d + 2.0 * t) - disc(d)) * b;
            Want {
                volume: rings + balls * ball((od - d) / 4.0),
                min: [-od / 2.0, -od / 2.0, 0.0],
                max: [od / 2.0, od / 2.0, b],
                bodies: 3,
            }
        }
        "din471" | "din472" => {
            let (d1, s, d3, b) = (g("d1"), g("s"), g("d3"), g("b"));
            let (big, small) = if kind == "din471" {
                (d3 / 2.0 + b, d3 / 2.0)
            } else {
                (d3 / 2.0, d3 / 2.0 - b)
            };
            let gap = d1 / 4.0;
            let area = PI * (big * big - small * small) - (strip(big, gap) - strip(small, gap));
            let x = (big * big - gap * gap / 4.0).sqrt();
            w(area * s, [-big, -big, 0.0], [x, big, s])
        }
        "din6885" => {
            let (b, h) = (g("b"), g("h"));
            w(
                ((l - b) * b + disc(b)) * h,
                [-l / 2.0, -b / 2.0, 0.0],
                [l / 2.0, b / 2.0, h],
            )
        }
        "iso3601" | "iso3601_metric" => {
            let (d1, d2) = (g("d1"), g("d2"));
            let out = d1 / 2.0 + d2;
            w(
                torus((d1 + d2) / 2.0, d2 / 2.0),
                [-out, -out, 0.0],
                [out, out, d2],
            )
        }
        "rhs" => {
            // EN 10219-2: outer corner radius 2 t up to 6 mm wall, 2.5 t up to 10, 3 t beyond; the
            // inner radius is that less the wall. Area = box less the four corners, less the hole
            // (also with its corners rounded)
            let (h, b, t) = (g("h"), g("b"), g("t"));
            let ro = if t <= 6.0 {
                2.0 * t
            } else if t <= 10.0 {
                2.5 * t
            } else {
                3.0 * t
            };
            let ri = ro - t;
            let outer = b * h - (4.0 - PI) * ro * ro;
            let hole = (b - 2.0 * t) * (h - 2.0 * t) - (4.0 - PI) * ri * ri;
            w(
                (outer - hole) * l,
                [-b / 2.0, -h / 2.0, 0.0],
                [b / 2.0, h / 2.0, l],
            )
        }
        "chs" => {
            let (d, t) = (g("D"), g("t"));
            w(
                (disc(d) - disc(d - 2.0 * t)) * l,
                [-d / 2.0, -d / 2.0, 0.0],
                [d / 2.0, d / 2.0, l],
            )
        }
        "en10056" => {
            let (a, t) = (g("a"), g("t"));
            w((2.0 * a * t - t * t) * l, [0.0, 0.0, 0.0], [a, a, l])
        }
        "en10058" => {
            let (b, t) = (g("b"), g("t"));
            w(b * t * l, [-b / 2.0, -t / 2.0, 0.0], [b / 2.0, t / 2.0, l])
        }
        "ipe" | "hea" | "heb" => {
            // flanges and web plus the four root fillets, each (1 - pi / 4) r^2
            let (h, b, tw, tf, r) = (g("h"), g("b"), g("tw"), g("tf"), g("r"));
            w(
                (2.0 * b * tf + (h - 2.0 * tf) * tw + (4.0 - PI) * r * r) * l,
                [-b / 2.0, -h / 2.0, 0.0],
                [b / 2.0, h / 2.0, l],
            )
        }
        "angle_rolled" => {
            // two legs less the corner counted twice, plus the root fillet, less two toe corners
            let (a, t, r1, r2) = (g("a"), g("t"), g("r1"), g("r2"));
            w(
                (t * (2.0 * a - t) + (1.0 - PI / 4.0) * (r1 * r1 - 2.0 * r2 * r2)) * l,
                [0.0, 0.0, 0.0],
                [a, a, l],
            )
        }
        "en10060" => {
            let d = g("d");
            w(
                disc(d) * l,
                [-d / 2.0, -d / 2.0, 0.0],
                [d / 2.0, d / 2.0, l],
            )
        }
        "en10059" => {
            let a = g("a");
            w(a * a * l, [-a / 2.0, -a / 2.0, 0.0], [a / 2.0, a / 2.0, l])
        }
        "iso15_nu" | "iso355" => {
            // rings as for the ball bearing; rollers 0.28 (D - d) across and 0.7 of the width long
            let (d, od) = (g("d"), g("D"));
            let width = if kind == "iso355" { g("T") } else { g("B") };
            let t = 0.1 * (od - d);
            let rings = (disc(od) - disc(od - 2.0 * t) + disc(d + 2.0 * t) - disc(d)) * width;
            let roller = disc(0.28 * (od - d)) * 0.7 * width;
            Want {
                volume: rings + balls * roller,
                min: [-od / 2.0, -od / 2.0, 0.0],
                max: [od / 2.0, od / 2.0, width],
                bodies: 3,
            }
        }
        "iso6194" => {
            let (d1, d2, b) = (g("d1"), g("d2"), g("b"));
            w(
                (disc(d2) - disc(d1)) * b,
                [-d2 / 2.0, -d2 / 2.0, 0.0],
                [d2 / 2.0, d2 / 2.0, b],
            )
        }
        "upn" => {
            let (h, b, tw, tf) = (g("h"), g("b"), g("tw"), g("tf"));
            w(
                (2.0 * b * tf + (h - 2.0 * tf) * tw) * l,
                [0.0, -h / 2.0, 0.0],
                [b, h / 2.0, l],
            )
        }
        other => panic!("no formula for {other}"),
    }
}

// ------------------------------------------------------------------ helpers

fn bodies(made: &Value) -> Vec<Value> {
    made["bodies"].as_array().unwrap().clone()
}

fn total(made: &Value) -> f64 {
    bodies(made)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

/// The box round every body.
fn bbox_all(made: &Value) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for b in bodies(made) {
        for i in 0..3 {
            lo[i] = lo[i].min(b["bbox"]["min"][i].as_f64().unwrap());
            hi[i] = hi[i].max(b["bbox"]["max"][i].as_f64().unwrap());
        }
    }
    (lo, hi)
}

fn assert_box(made: &Value, min: [f64; 3], max: [f64; 3], what: &str) {
    let (lo, hi) = bbox_all(made);
    if matches!(made["kind"].as_str(), Some("iso3601" | "iso3601_metric")) {
        // the kernel's box of a torus is not tight across: it reaches out by up to the cord's
        // diameter more than the ring does. Up and down it is exact; across it must hold the
        // ring and be no wider than that (the volume pins the sizes down)
        let cord = max[2] - min[2];
        for i in 0..2 {
            assert!(
                lo[i] <= min[i] + 1e-3 && lo[i] >= min[i] - cord - 1e-3,
                "{what}: box {lo:?} {hi:?}, wanted {min:?} {max:?}"
            );
            assert!(
                hi[i] >= max[i] - 1e-3 && hi[i] <= max[i] + cord + 1e-3,
                "{what}: box {lo:?} {hi:?}, wanted {min:?} {max:?}"
            );
        }
        assert!((lo[2] - min[2]).abs() < 1e-3 && (hi[2] - max[2]).abs() < 1e-3);
        return;
    }
    for i in 0..3 {
        assert!(
            (lo[i] - min[i]).abs() < 1e-3 && (hi[i] - max[i]).abs() < 1e-3,
            "{what}: box {lo:?} {hi:?}, wanted {min:?} {max:?}"
        );
    }
}

fn param(r: &CommandRegistry, s: &mut Session, doc: &Value, name: &str) -> f64 {
    let p = ok(&run(r, s, "param.list", json!({"doc": doc}))).clone();
    p["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == name)
        .unwrap_or_else(|| panic!("no parameter {name}: {p}"))["value"]
        .as_f64()
        .unwrap()
}

fn measure(r: &CommandRegistry, s: &mut Session, doc: &Value) -> Value {
    ok(&run(r, s, "part.measure", json!({"doc": doc}))).clone()
}

fn body_named<'a>(made: &'a Value, name: &str) -> &'a Value {
    made["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name}: {made}"))
}

// ------------------------------------------------------------------ tests

#[test]
fn every_row_of_every_new_table_builds_the_right_bodies_volume_and_box() {
    let (r, mut s) = setup();
    let mut count = 0;
    for k in parts::kinds() {
        for row in parts::rows(k.id) {
            let all = parts::lengths(k.id, row.size);
            let picks: Vec<Option<f64>> = match k.lengths {
                parts::Lengths::None => vec![None],
                parts::Lengths::Free => vec![Some(500.0)],
                parts::Lengths::Series => vec![Some(all[0]), Some(*all.last().unwrap())],
            };
            for l in picks {
                let made = make(
                    &r,
                    &mut s,
                    json!({"kind": k.id, "size": row.size, "length": l}),
                );
                let what = format!("{} {} {l:?}", k.id, row.size);
                let doc = made["doc"].clone();
                let balls = match k.id {
                    "iso15" => param(&r, &mut s, &doc, "balls"),
                    "iso15_nu" | "iso355" => param(&r, &mut s, &doc, "rollers"),
                    _ => 0.0,
                };
                let w = want(k.id, &row, l.unwrap_or(0.0), balls);
                let bs = bodies(&made);
                assert_eq!(bs.len(), w.bodies, "{what}: {made}");
                for b in &bs {
                    let v = b["volume"].as_f64().unwrap();
                    assert!(v > 0.0, "{what}: {b}");
                    if (k.id == "iso15" && b["name"] == "Balls")
                        || (matches!(k.id, "iso15_nu" | "iso355") && b["name"] == "Rollers")
                    {
                        assert_eq!(b["solids"].as_f64().unwrap(), balls, "{what}");
                    } else {
                        assert_eq!(b["solids"], 1, "{what}: {b}");
                    }
                }
                let got = total(&made);
                assert!(
                    near(got, w.volume, 5e-3),
                    "{what}: {got} against {}",
                    w.volume
                );
                assert_box(&made, w.min, w.max, &what);
                s.close_document(doc.as_str().unwrap());
                count += 1;
            }
        }
    }
    // the pins (17 + 13 + 17 sizes of the parallel and taper pins and 22 + 22 of the spring pins
    // since P2) x 2 lengths, 39 bearings, 43 + 43 rings (P2), 13 keys x 2 lengths, 37 O-rings,
    // 15 + 6 + 9 + 9 + 7 + 5 profiles, and wave 3: 11 + 11 + 13 + 22 + 19 profiles (HEA, HEB,
    // rolled angles, round and square bars), 13 + 13 roller bearings, 20 shaft seals, 79 O-rings
    assert_eq!(
        count,
        (17 + 13 + 17 + 22 + 22) * 2
            + 39
            + (43 + 43)
            + 13 * 2
            + 37
            + (15 + 6 + 9 + 9 + 7 + 5)
            + (11 + 11 + 13 + 22 + 19)
            + (13 + 13)
            + 20
            + 79
    );
}

#[test]
fn a_bearing_6204_is_two_rings_and_its_balls_with_the_volumes_of_their_formulas() {
    let (r, mut s) = setup();
    let made = make(&r, &mut s, json!({"kind": "iso15", "size": "6204"}));
    assert_eq!(made["title"], "ISO 15 6204");
    assert_eq!(made["group"], "Bearings");
    assert_eq!(made["length"], Value::Null);
    // ISO 15 6204: d 20, D 47, B 14; the rings are (47 - 20) / 10 = 2.7 thick
    let outer = PI / 4.0 * (47.0 * 47.0 - 41.6 * 41.6) * 14.0;
    let inner = PI / 4.0 * (25.4 * 25.4 - 20.0 * 20.0) * 14.0;
    let o = body_named(&made, "Outer ring");
    let i = body_named(&made, "Inner ring");
    assert!(near(o["volume"].as_f64().unwrap(), outer, 5e-3), "{o}");
    assert!(near(i["volume"].as_f64().unwrap(), inner, 5e-3), "{i}");
    // the balls, 6.75 across, on a circle 33.5 across, half way up
    let doc = made["doc"].clone();
    let n = param(&r, &mut s, &doc, "balls");
    let b = body_named(&made, "Balls");
    assert_eq!(b["solids"].as_f64().unwrap(), n);
    assert!(near(
        b["volume"].as_f64().unwrap(),
        n * PI * 6.75f64.powi(3) / 6.0,
        5e-3
    ));
    // they fit: none overlaps the next, and they stay between the rings
    assert!(33.5 * (PI / n).sin() > 6.75, "{n} balls");
    assert!(n >= 6.0);
    let bb = &b["bbox"];
    assert!(near(bb["max"][2].as_f64().unwrap(), 7.0 + 6.75 / 2.0, 1e-4));
    assert!(near(bb["min"][2].as_f64().unwrap(), 7.0 - 6.75 / 2.0, 1e-4));
    let reach = bb["max"][0].as_f64().unwrap();
    assert!(reach > 25.4 / 2.0 && reach < 41.6 / 2.0, "{reach}");
    assert!(near(reach, 33.5 / 2.0 + 6.75 / 2.0, 1e-4), "{reach}");
    // the rings meet nothing: the balls are clear of them on both sides
    let inner_out = i["bbox"]["max"][0].as_f64().unwrap();
    assert!(near(inner_out, 12.7, 1e-4), "{i}");
    assert!(reach - 6.75 > inner_out, "{reach} {inner_out}");
    // the box of the whole bearing is that of the table
    assert_box(&made, [-23.5, -23.5, 0.0], [23.5, 23.5, 14.0], "6204");
    // a wider bearing: every body grows with the width parameter
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"doc": doc, "name": "width", "expression": "28"}),
    ));
    let m = measure(&r, &mut s, &doc);
    assert!(near(
        body_named(&m, "Outer ring")["volume"].as_f64().unwrap(),
        2.0 * outer,
        5e-3
    ));
    assert!(near(
        body_named(&m, "Balls")["bbox"]["max"][2].as_f64().unwrap(),
        14.0 + 3.375,
        1e-4
    ));
    // steel
    assert_eq!(m["density_g_per_cm3"], 7.85);
}

#[test]
fn pins_have_the_volumes_of_a_cylinder_and_of_a_cone_of_one_in_fifty() {
    let (r, mut s) = setup();
    let pin = make(
        &r,
        &mut s,
        json!({"kind": "ISO 2338", "size": "6", "length": 30}),
    );
    assert_eq!(pin["title"], "ISO 2338 6 m6 x 30");
    assert!(near(total(&pin), PI * 9.0 * 30.0, 5e-3), "{}", total(&pin));
    assert_box(&pin, [-3.0, -3.0, 0.0], [3.0, 3.0, 30.0], "pin");
    // longer by a parameter
    let doc = pin["doc"].clone();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"doc": doc, "name": "length", "expression": "40"}),
    ));
    let m = measure(&r, &mut s, &doc);
    assert!(near(
        m["total_volume"].as_f64().unwrap(),
        PI * 9.0 * 40.0,
        5e-3
    ));
    let hard = make(
        &r,
        &mut s,
        json!({"kind": "iso8734", "size": "10", "length": 22}),
    );
    assert_eq!(hard["title"], "ISO 8734 10 x 22");
    assert!(near(total(&hard), PI * 25.0 * 22.0, 5e-3));
    // ISO 2339 10 x 100: 10 at the small end, 12 at the large end
    let taper = make(
        &r,
        &mut s,
        json!({"kind": "iso2339", "size": "10", "length": 100}),
    );
    let want = PI * 100.0 / 3.0 * (25.0 + 30.0 + 36.0);
    assert!(near(total(&taper), want, 5e-3), "{} {want}", total(&taper));
    // not a cylinder of either end
    assert!(total(&taper) > PI * 25.0 * 100.0 * 1.05 && total(&taper) < PI * 36.0 * 100.0);
    assert_box(&taper, [-6.0, -6.0, 0.0], [6.0, 6.0, 100.0], "taper pin");
}

#[test]
fn a_retaining_ring_is_an_annulus_with_a_gap_of_its_thickness() {
    let (r, mut s) = setup();
    // DIN 471 20: s 1.2, d3 18.5, b 2.6: from 9.25 to 11.85 in radius; gap 5
    let ring = make(&r, &mut s, json!({"kind": "din471", "size": "20"}));
    assert_eq!(ring["title"], "DIN 471 20x1.2");
    let (big, small, g) = (11.85f64, 9.25f64, 5.0f64);
    let seg = |rho: f64| 2.5 * (rho * rho - 6.25).sqrt() + rho * rho * (2.5 / rho).asin();
    let want = (PI * (big * big - small * small) - seg(big) + seg(small)) * 1.2;
    assert!(near(total(&ring), want, 5e-3), "{} {want}", total(&ring));
    // the gap is there: the ring is lighter than its whole annulus by more than a sliver
    assert!(total(&ring) < 0.95 * PI * (big * big - small * small) * 1.2);
    let x = (big * big - g * g / 4.0).sqrt();
    assert_box(&ring, [-big, -big, 0.0], [x, big, 1.2], "DIN 471 20");
    // DIN 472 30: s 1.2, d3 32.1, b 3.0: from 13.05 to 16.05; gap 7.5
    let ring = make(&r, &mut s, json!({"kind": "DIN 472", "size": "30"}));
    let (big, small) = (16.05f64, 13.05f64);
    let seg = |rho: f64| 3.75 * (rho * rho - 3.75 * 3.75).sqrt() + rho * rho * (3.75 / rho).asin();
    let want = (PI * (big * big - small * small) - seg(big) + seg(small)) * 1.2;
    assert!(near(total(&ring), want, 5e-3), "{} {want}", total(&ring));
    assert_eq!(bodies(&ring)[0]["solids"], 1);
}

#[test]
fn a_key_is_a_slot_and_an_o_ring_a_torus_of_rubber() {
    let (r, mut s) = setup();
    // DIN 6885 A 8 x 7 x 40: a box 32 x 8 and two half discs of 8, 7 high
    let key = make(
        &r,
        &mut s,
        json!({"kind": "din6885", "size": "8X7", "length": 40}),
    );
    assert_eq!(key["title"], "DIN 6885-1 A 8x7 x 40");
    assert_eq!(key["size"], "8x7");
    let want = (32.0 * 8.0 + PI * 16.0) * 7.0;
    assert!(near(total(&key), want, 5e-3), "{} {want}", total(&key));
    assert_box(&key, [-20.0, -4.0, 0.0], [20.0, 4.0, 7.0], "key");
    // ISO 3601-1 20.35 x 1.78
    let o = make(&r, &mut s, json!({"kind": "iso3601", "size": "20.35x1.78"}));
    let want = 2.0 * PI * PI * (10.175 + 0.89) * 0.89 * 0.89;
    assert!(near(total(&o), want, 5e-3), "{} {want}", total(&o));
    assert_box(
        &o,
        [-11.955, -11.955, 0.0],
        [11.955, 11.955, 1.78],
        "o-ring",
    );
    let doc = o["doc"].clone();
    let model = s.entry(doc.as_str()).unwrap().1.doc.model.clone();
    assert_eq!(model["material"], "Rubber, EPDM");
    let m = measure(&r, &mut s, &doc);
    assert!(m["density_g_per_cm3"].as_f64().unwrap() < 2.0, "{m}");
    // a thicker cord by its parameter
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"doc": doc, "name": "cross_section", "expression": "2"}),
    ));
    let m = measure(&r, &mut s, &doc);
    assert!(near(
        m["total_volume"].as_f64().unwrap(),
        2.0 * PI * PI * 11.175 * 1.0,
        5e-3
    ));
}

#[test]
fn profiles_are_cut_to_length_with_the_sections_of_their_tables() {
    let (r, mut s) = setup();
    // IPE 100: h 100, b 55, tw 4.1, tf 5.7; centred on its axis
    let ipe = make(
        &r,
        &mut s,
        json!({"kind": "ipe", "size": "100", "length": 1000}),
    );
    assert_eq!(ipe["title"], "IPE 100 x 1000");
    // with the four root fillets of r 7: (4 - pi) r^2 more than the sharp section
    let area = 2.0 * 55.0 * 5.7 + (100.0 - 11.4) * 4.1 + (4.0 - PI) * 49.0;
    assert!(near(total(&ipe), area * 1000.0, 5e-3), "{}", total(&ipe));
    assert_box(&ipe, [-27.5, -50.0, 0.0], [27.5, 50.0, 1000.0], "IPE 100");
    let c = &bodies(&ipe)[0]["centre_of_mass"];
    assert!(c[0].as_f64().unwrap().abs() < 1e-6 && c[1].as_f64().unwrap().abs() < 1e-6);
    assert!(near(c[2].as_f64().unwrap(), 500.0, 1e-6));
    // twice as long: twice the volume
    let doc = ipe["doc"].clone();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"doc": doc, "name": "length", "expression": "2000"}),
    ));
    assert!(near(
        measure(&r, &mut s, &doc)["total_volume"].as_f64().unwrap(),
        area * 2000.0,
        5e-3
    ));
    // an equal angle 50 x 50 x 5, corner on the axis: its centre of mass e from the back of each
    // leg, e = (a^2 + a t - t^2) / (2 (2 a - t))
    let angle = make(
        &r,
        &mut s,
        json!({"kind": "en10056", "size": "50x50x5", "length": 300}),
    );
    assert!(near(total(&angle), (500.0 - 25.0) * 300.0, 5e-3));
    let e = (2500.0 + 250.0 - 25.0) / (2.0 * 95.0);
    let c = &bodies(&angle)[0]["centre_of_mass"];
    assert!(near(c[0].as_f64().unwrap(), e, 1e-4), "{c} {e}");
    assert!(near(c[1].as_f64().unwrap(), e, 1e-4), "{c} {e}");
    // a UPN 100: h 100, b 50, tw 6, tf 8.5, the back of the web on x = 0
    let upn = make(
        &r,
        &mut s,
        json!({"kind": "upn", "size": "100", "length": 250}),
    );
    let a = 2.0 * 50.0 * 8.5 + 83.0 * 6.0;
    assert!(near(total(&upn), a * 250.0, 5e-3));
    let cx = (2.0 * 50.0 * 8.5 * 25.0 + 83.0 * 6.0 * 3.0) / a;
    let c = &bodies(&upn)[0]["centre_of_mass"];
    assert!(near(c[0].as_f64().unwrap(), cx, 1e-4), "{c} {cx}");
    // a rectangular tube 60 x 40 x 4 and a round one 48.3 x 3.2, cut to any length
    let rhs = make(
        &r,
        &mut s,
        json!({"kind": "rhs", "size": "60x40x4", "length": 123.5}),
    );
    // outer corner radius 2 t = 8, inner 4: the box less four corners, the hole less four corners
    let hollow = 2400.0 - (4.0 - PI) * 64.0 - (52.0 * 32.0 - (4.0 - PI) * 16.0);
    assert!(near(total(&rhs), hollow * 123.5, 5e-3));
    assert_box(&rhs, [-20.0, -30.0, 0.0], [20.0, 30.0, 123.5], "RHS");
    let chs = make(
        &r,
        &mut s,
        json!({"kind": "chs", "size": "48.3x3.2", "length": 1000}),
    );
    let want = PI / 4.0 * (48.3 * 48.3 - 41.9 * 41.9) * 1000.0;
    assert!(near(total(&chs), want, 5e-3), "{} {want}", total(&chs));
    let flat = make(
        &r,
        &mut s,
        json!({"kind": "en10058", "size": "40x5", "length": 600}),
    );
    assert!(near(total(&flat), 40.0 * 5.0 * 600.0, 5e-3));
    assert_box(&flat, [-20.0, -2.5, 0.0], [20.0, 2.5, 600.0], "flat bar");
}

fn ids_of(list: &Value) -> Vec<String> {
    list["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_new_kinds_are_listed_in_their_groups_and_found_by_words() {
    let (r, mut s) = setup();
    let list = |s: &mut Session, args: Value| ok(&run(&r, s, "catalog.list", args)).clone();
    let all = list(&mut s, json!({}));
    let groups: Vec<&str> = all["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g.as_str().unwrap())
        .collect();
    for g in ["Pins", "Bearings", "Rings", "Keys", "Seals", "Profiles"] {
        assert!(groups.contains(&g), "{groups:?}");
        assert!(
            !ids_of(&list(&mut s, json!({"group": g}))).is_empty(),
            "{g}"
        );
    }
    assert_eq!(
        ids_of(&list(&mut s, json!({"group": "pins"}))),
        ["iso2338", "iso8734", "iso2339", "iso8752", "iso13337"]
    );
    assert_eq!(
        ids_of(&list(&mut s, json!({"group": "Rings"}))),
        ["din471", "din472"]
    );
    assert_eq!(
        ids_of(&list(&mut s, json!({"group": "Profiles"}))),
        [
            "rhs",
            "chs",
            "en10056",
            "en10058",
            "ipe",
            "upn",
            "hea",
            "heb",
            "angle_rolled",
            "en10060",
            "en10059"
        ]
    );
    assert_eq!(
        ids_of(&list(&mut s, json!({"group": "Bearings"}))),
        ["iso15", "iso15_nu", "iso355"]
    );
    assert_eq!(
        ids_of(&list(&mut s, json!({"group": "Seals"}))),
        ["iso3601", "iso6194", "iso3601_metric"]
    );
    // a bearing by its number
    let q = list(&mut s, json!({"query": "bearing 6204"}));
    assert_eq!(ids_of(&q), ["iso15"]);
    assert_eq!(
        q["kinds"][0]["sizes"],
        json!([{"size": "6204", "lengths": []}])
    );
    assert_eq!(q["kinds"][0]["group"], "Bearings");
    assert_eq!(q["kinds"][0]["has_length"], false);
    assert_eq!(ids_of(&list(&mut s, json!({"query": "6204"}))), ["iso15"]);
    // a beam by its name and size
    let q = list(&mut s, json!({"query": "IPE 100"}));
    assert_eq!(ids_of(&q), ["ipe"]);
    assert_eq!(q["kinds"][0]["free_length"], true);
    // a pin 6 x 30: all five pin standards make it
    let q = list(&mut s, json!({"query": "pin 6x30"}));
    assert_eq!(
        ids_of(&q),
        ["iso2338", "iso8734", "iso2339", "iso8752", "iso13337"]
    );
    assert_eq!(q["kinds"][0]["sizes"][0]["lengths"], json!([30.0]));
    // ISO 2339 6 starts at 22
    assert_eq!(
        ids_of(&list(&mut s, json!({"query": "pin 6x16"}))),
        ["iso2338", "iso8734", "iso8752", "iso13337"]
    );
    // a key by size and length; the last x before the length
    let q = list(&mut s, json!({"query": "key 8x7x40"}));
    assert_eq!(ids_of(&q), ["din6885"]);
    assert_eq!(q["kinds"][0]["sizes"][0]["lengths"], json!([40.0]));
    // a profile size with a length of its own: both kinds of that size, cut to it
    let q = list(&mut s, json!({"query": "40x40x4x1234"}));
    assert_eq!(ids_of(&q), ["rhs", "en10056", "angle_rolled"]);
    assert_eq!(q["kinds"][0]["sizes"][0]["lengths"], json!([1234.0]));
    // a standard two kinds share
    assert_eq!(
        ids_of(&list(&mut s, json!({"standard": "EN 10219-2"}))),
        ["rhs", "chs"]
    );
    assert_eq!(
        ids_of(&list(&mut s, json!({"query": "o-ring 20.35x1.78"}))),
        ["iso3601"]
    );
    assert!(ids_of(&list(&mut s, json!({"query": "bearing 6205x10"}))).is_empty());
    assert!(ids_of(&list(&mut s, json!({"query": "bearing 7204"}))).is_empty());
}

#[test]
fn the_dimensions_of_the_new_kinds_are_read_from_their_tables() {
    let (r, mut s) = setup();
    let d = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "ISO 15", "size": "6204"}),
    ))
    .clone();
    assert_eq!(d["designation"], "ISO 15 6204");
    assert_eq!(
        (
            &d["dimensions"]["d"],
            &d["dimensions"]["D"],
            &d["dimensions"]["B"]
        ),
        (&json!(20.0), &json!(47.0), &json!(14.0))
    );
    assert!(d.get("thread").is_none());
    let d = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "din6885", "size": "10x8", "length": 50}),
    ))
    .clone();
    assert_eq!(d["dimensions"]["shaft_from"], 30.0);
    assert_eq!(d["dimensions"]["shaft_to"], 38.0);
    assert_eq!(d["length"], 50.0);
    let d = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "ipe", "size": "200"}),
    ))
    .clone();
    assert_eq!(d["designation"], "IPE 200");
    assert_eq!(d["dimensions"]["tf"], 8.5);
}

#[test]
fn what_the_new_tables_do_not_have_is_refused_in_words() {
    let (r, mut s) = setup();
    let before = s.ids().len();
    let mk = |s: &mut Session, args: Value| run(&r, s, "catalog.make", args);
    let (code, msg, hint) = err(&mk(&mut s, json!({"kind": "iso15", "size": "6213"})));
    assert_eq!(code, "unknown_size");
    assert!(msg.contains("ISO 15") && msg.contains("`6213`"), "{msg}");
    assert!(hint.contains("6000, 6001"), "{hint}");
    let (code, msg, _) = err(&mk(
        &mut s,
        json!({"kind": "iso15", "size": "6204", "length": 20}),
    ));
    assert_eq!(code, "invalid_input");
    assert!(msg.contains("has no length"), "{msg}");
    let (code, msg, hint) = err(&mk(&mut s, json!({"kind": "iso2338", "size": "6"})));
    assert_eq!(code, "missing_length");
    assert!(msg.contains("give `length`"), "{msg}");
    assert!(hint.contains("12, 14, 16"), "{hint}");
    let (code, msg, _) = err(&mk(
        &mut s,
        json!({"kind": "iso2338", "size": "6", "length": 13}),
    ));
    assert_eq!(code, "unknown_length");
    assert!(msg.contains("not made 13 long"), "{msg}");
    let (code, _, hint) = err(&mk(&mut s, json!({"kind": "ipe", "size": "100"})));
    assert_eq!(code, "missing_length");
    assert!(hint.contains("any length"), "{hint}");
    for bad in [0.0, -5.0, 20000.0] {
        let (code, msg, _) = err(&mk(
            &mut s,
            json!({"kind": "ipe", "size": "100", "length": bad}),
        ));
        assert_eq!(code, "unknown_length", "{bad}");
        assert!(msg.contains("cannot be cut"), "{msg}");
    }
    let (code, _, hint) = err(&mk(&mut s, json!({"kind": "din471", "size": "21"})));
    assert_eq!(code, "unknown_size");
    assert!(hint.contains("20, 22, 24"), "{hint}");
    let (code, _, hint) = err(&mk(&mut s, json!({"kind": "bearing", "size": "6204"})));
    assert_eq!(code, "unknown_kind");
    assert!(
        hint.contains("iso15") && hint.contains("Deep groove"),
        "{hint}"
    );
    assert_eq!(s.ids().len(), before);
}

#[test]
fn a_bearing_saved_with_a_path_is_placed_in_an_assembly() {
    let (r, mut s) = setup();
    let dir = std::env::temp_dir().join(format!(
        "sf-catalog-parts-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    let made = make(
        &r,
        &mut s,
        json!({"kind": "iso15", "size": "6204", "path": "bearing"}),
    );
    assert!(dir.join("bearing.sforge").exists(), "{made}");
    let v = total(&made);
    s.close_document(made["doc"].as_str().unwrap());
    let opened = ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "bearing.sforge"}),
    ))
    .clone();
    let m = measure(&r, &mut s, &opened["doc"]);
    assert!(near(m["total_volume"].as_f64().unwrap(), v, 1e-9));
    assert_eq!(m["bodies"].as_array().unwrap().len(), 3);
    assert_eq!(param(&r, &mut s, &opened["doc"], "bore"), 20.0);
    let model = s.entry(opened["doc"].as_str()).unwrap().1.doc.model.clone();
    assert_eq!(model["properties"]["Standard"], "ISO 15");
    assert_eq!(model["properties"]["Catalogue"], "iso15");
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    let placed = ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "bearing.sforge"}),
    ))
    .clone();
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(
        info["occurrences"].as_array().unwrap().len(),
        1,
        "{placed} {info}"
    );
    std::fs::remove_dir_all(&dir).ok();
}
