#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The catalogue of standard parts, called the way an agent calls it. What is checked is the part
//! that comes out: its volume against the formulas of hexagonal prisms, cylinders, cones, the
//! chamfer ring and the thread profile, worked out here and not taken from the crate, its box
//! against the sizes of the standard, and that it can be changed through its parameters, saved,
//! opened again and placed in an assembly.

use std::f64::consts::PI;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_standards::Thread;
use sf_standards::fasteners;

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

// ------------------------------------------------------------------ formulas

/// A regular hexagon s across the flats: six triangles of base s / sqrt 3 and height s / 2.
fn hex_area(s: f64) -> f64 {
    6.0 * 0.5 * (s / 3f64.sqrt()) * (s / 2.0)
}

fn cyl(d: f64, h: f64) -> f64 {
    PI * d * d / 4.0 * h
}

/// A cone cut off: radii r1 and r2, height h.
fn frustum(r1: f64, r2: f64, h: f64) -> f64 {
    PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

/// What a 45 degree chamfer of c takes off the end of a cylinder of diameter d: a right triangle
/// of legs c turned round the axis (Pappus: area c^2 / 2, its centre c / 3 in from the surface).
fn chamfer_ring(d: f64, c: f64) -> f64 {
    2.0 * PI * (d / 2.0 - c / 3.0) * (c * c / 2.0)
}

/// What the groove of an external metric thread takes out of a shaft in one turn: the space
/// between the ridges of the basic profile (root flat P/4 at the minor diameter d - 1.0825 P,
/// 30 degree flanks), from the root to the shaft's surface, turned round the axis.
/// A spherical cap of base diameter dk and height k.
fn cap(dk: f64, k: f64) -> f64 {
    let r = (dk * dk / 4.0 + k * k) / (2.0 * k);
    PI * k * k * (3.0 * r - k) / 3.0
}

/// The area of a circle of radius r on one side of the line x = 0 and between y = -a and y = a
/// (a strip of half-width a, the half of it with x > 0).
fn half_strip(r: f64, a: f64) -> f64 {
    a * (r * r - a * a).sqrt() + r * r * (a / r).asin()
}

/// What a hexagonal socket s across, t deep, cut down from the top of a spherical cap of base dk
/// and height k takes out: the prism less the part of it above the dome, by summing over a fine
/// grid of the hexagon (the dome is lower than the top away from the axis).
fn socket_in_dome(dk: f64, k: f64, s: f64, t: f64) -> f64 {
    let r = (dk * dk / 4.0 + k * k) / (2.0 * k);
    let corner = s / 3f64.sqrt();
    let n = 600;
    let step = 2.0 * corner / f64::from(n);
    let mut v = 0.0;
    for i in 0..n {
        for j in 0..n {
            let x = -corner + (f64::from(i) + 0.5) * step;
            let y = -corner + (f64::from(j) + 0.5) * step;
            // inside the hexagon with corners on X: |y| <= s/2 and the slanted flats
            if y.abs() > s / 2.0 || 3f64.sqrt() * x.abs() + y.abs() > 3f64.sqrt() * corner {
                continue;
            }
            let drop = r - (r * r - x * x - y * y).sqrt();
            v += (t - drop).max(0.0) * step * step;
        }
    }
    v
}

fn space_per_turn(d: f64, p: f64) -> f64 {
    let r1 = (d - 1.0825 * p) / 2.0;
    let k = 2.0 * (PI / 6.0).tan();
    let ridge = |r: f64| 0.75 * p - (r - r1) * k;
    let n = 100_000;
    let mut moment = 0.0;
    for i in 0..n {
        let r = r1 + (d / 2.0 - r1) * (f64::from(i) + 0.5) / f64::from(n);
        moment += r * (p - ridge(r)) * (d / 2.0 - r1) / f64::from(n);
    }
    2.0 * PI * moment
}

// ------------------------------------------------------------------ helpers

fn make(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    run(r, s, "catalog.make", args)
}

fn body(made: &Value) -> Value {
    let bodies = made["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 1, "{made}");
    bodies[0].clone()
}

fn volume(made: &Value) -> f64 {
    body(made)["volume"].as_f64().unwrap()
}

fn bbox(made: &Value) -> ([f64; 3], [f64; 3]) {
    let b = body(made);
    let v = |k: &str, i: usize| b["bbox"][k][i].as_f64().unwrap();
    (
        [v("min", 0), v("min", 1), v("min", 2)],
        [v("max", 0), v("max", 1), v("max", 2)],
    )
}

fn assert_box(made: &Value, min: [f64; 3], max: [f64; 3], what: &str) {
    assert_box_within(made, min, max, what, 1e-3);
}

fn assert_box_within(made: &Value, min: [f64; 3], max: [f64; 3], what: &str, tol: f64) {
    let (lo, hi) = bbox(made);
    for i in 0..3 {
        assert!(
            (lo[i] - min[i]).abs() < tol && (hi[i] - max[i]).abs() < tol,
            "{what}: box {lo:?} {hi:?}, wanted {min:?} {max:?}"
        );
    }
}

/// The volume and box a part of the standard must have, from the formulas and the table's row.
fn expected(kind: &str, size: &str, l: f64) -> (f64, [f64; 3], [f64; 3]) {
    let t = fasteners::dimensions(kind, size).unwrap();
    let (d, p) = (t.d, t.pitch);
    match kind {
        "iso4017" | "iso4014" => {
            let (s, k) = (t.s.unwrap(), t.k.unwrap());
            let v = hex_area(s) * k + cyl(d, l) - chamfer_ring(d, p);
            let e = s / 3f64.sqrt();
            (v, [-e, -s / 2.0, -l], [e, s / 2.0, k])
        }
        "iso4762" => {
            let (dk, k, sk, tk) = (t.dk.unwrap(), t.k.unwrap(), t.s.unwrap(), t.t.unwrap());
            let v = cyl(dk, k) + cyl(d, l) - hex_area(sk) * tk - chamfer_ring(d, p);
            (v, [-dk / 2.0, -dk / 2.0, -l], [dk / 2.0, dk / 2.0, k])
        }
        "iso10642" => {
            let (dk, k, sk, tk) = (t.dk.unwrap(), t.k.unwrap(), t.s.unwrap(), t.t.unwrap());
            let v = frustum(d / 2.0, dk / 2.0, k) + cyl(d, l - k)
                - hex_area(sk) * tk
                - chamfer_ring(d, p);
            (v, [-dk / 2.0, -dk / 2.0, -l], [dk / 2.0, dk / 2.0, 0.0])
        }
        "iso4032" | "iso4033" | "iso4035" | "iso7040" => {
            let (s, m) = (t.s.unwrap(), t.m.unwrap());
            let drill = Thread::find(size).unwrap().tap_drill;
            let v = hex_area(s) * m - cyl(drill, m);
            let e = s / 3f64.sqrt();
            (v, [-e, -s / 2.0, 0.0], [e, s / 2.0, m])
        }
        "en1661" => {
            // a disc dc across and c thick under a hexagon m high
            let (s, m, dc, c) = (t.s.unwrap(), t.m.unwrap(), t.dc.unwrap(), t.c.unwrap());
            let drill = Thread::find(size).unwrap().tap_drill;
            let v = cyl(dc, c) + hex_area(s) * (m - c) - cyl(drill, m);
            (v, [-dc / 2.0, -dc / 2.0, 0.0], [dc / 2.0, dc / 2.0, m])
        }
        "din976-1" => {
            let v = cyl(d, l) - 2.0 * chamfer_ring(d, p);
            (v, [-d / 2.0, -d / 2.0, 0.0], [d / 2.0, d / 2.0, l])
        }
        "din938" | "din835" => {
            let bm = t.bm.unwrap();
            let v = cyl(d, l + bm) - 2.0 * chamfer_ring(d, p);
            (v, [-d / 2.0, -d / 2.0, -bm], [d / 2.0, d / 2.0, l])
        }
        "iso7380-1" => {
            let (dk, k, sk, tk) = (t.dk.unwrap(), t.k.unwrap(), t.s.unwrap(), t.t.unwrap());
            let v = cap(dk, k) + cyl(d, l) - socket_in_dome(dk, k, sk, tk) - chamfer_ring(d, p);
            // the socket takes the top of the dome away: the highest point left is on the dome
            // over the middle of a socket flat, s / 2 from the axis
            let r = ((dk / 2.0).powi(2) + k * k) / (2.0 * k);
            let top = k - r + (r * r - (sk / 2.0).powi(2)).sqrt();
            (v, [-dk / 2.0, -dk / 2.0, -l], [dk / 2.0, dk / 2.0, top])
        }
        "iso1207" | "iso1580" => {
            // a cylinder head with a slot n wide and t deep across it
            let (dk, k, n, tk) = (t.dk.unwrap(), t.k.unwrap(), t.n.unwrap(), t.t.unwrap());
            let slot = 2.0 * half_strip(dk / 2.0, n / 2.0) * tk;
            let v = cyl(dk, k) + cyl(d, l) - slot - chamfer_ring(d, p);
            (v, [-dk / 2.0, -dk / 2.0, -l], [dk / 2.0, dk / 2.0, k])
        }
        "iso4026" | "iso4029" => {
            // the socket from the top, the point chamfered down to dp at 45 degrees, and for a
            // cup point a cone a quarter of dp across and deep
            let (sk, tk, dp) = (t.s.unwrap(), t.t.unwrap(), t.dp.unwrap());
            let mut v = cyl(d, l) - hex_area(sk) * tk - chamfer_ring(d, (d - dp) / 2.0);
            if kind == "iso4029" {
                v -= PI * (dp / 4.0).powi(2) * (dp / 4.0) / 3.0;
            }
            (v, [-d / 2.0, -d / 2.0, -l], [d / 2.0, d / 2.0, 0.0])
        }
        "din127" => {
            // a flat ring d1 to d1 + 2 b, h thick, with a gap h wide on the +X side
            let (d1, b, h) = (t.d1.unwrap(), t.b.unwrap(), t.h.unwrap());
            let outer = d1 + 2.0 * b;
            // the gap is h wide (y from -h/2 to h/2) on the x > 0 side only, through all h
            let gap = (half_strip(outer / 2.0, h / 2.0) - half_strip(d1 / 2.0, h / 2.0)) * h;
            let v = (cyl(outer, h) - cyl(d1, h)) - gap;
            // the gap is on +X: the ring still reaches -outer/2 on X, and +/- outer/2 on Y
            let x_max = ((outer / 2.0).powi(2) - (h / 2.0).powi(2)).sqrt();
            (
                v,
                [-outer / 2.0, -outer / 2.0, 0.0],
                [x_max, outer / 2.0, h],
            )
        }
        "iso7089" | "iso7090" | "iso7091" | "iso7092" | "iso7093-1" | "iso7094" => {
            let (d1, d2, h) = (t.d1.unwrap(), t.d2.unwrap(), t.h.unwrap());
            let v = cyl(d2, h) - cyl(d1, h);
            (v, [-d2 / 2.0, -d2 / 2.0, 0.0], [d2 / 2.0, d2 / 2.0, h])
        }
        other => panic!("no formula for {other}"),
    }
}

// ------------------------------------------------------------------ tests

#[test]
fn every_kind_in_every_size_and_length_builds_one_solid_of_the_right_volume_and_box() {
    let (r, mut s) = setup();
    let mut count = 0;
    for k in fasteners::kinds() {
        for size in fasteners::sizes(k.id) {
            let all = fasteners::lengths(k.id, &size);
            let picks: Vec<Option<f64>> = if all.is_empty() {
                vec![None]
            } else {
                vec![
                    Some(all[0]),
                    Some(all[all.len() / 2]),
                    Some(*all.last().unwrap()),
                ]
            };
            for l in picks {
                let made = make(&r, &mut s, json!({"kind": k.id, "size": size, "length": l}));
                let made = ok(&made).clone();
                let what = format!("{} {size} {l:?}", k.id);
                let b = body(&made);
                assert_eq!(b["solids"], 1, "{what}: {b}");
                let (want, min, max) = expected(k.id, &size, l.unwrap_or(0.0));
                let got = volume(&made);
                assert!(
                    got > 0.0 && near(got, want, 5e-3),
                    "{what}: {got} against {want}"
                );
                // the box of a sphere's face cut by the socket is not drawn tight by the
                // kernel: a few thousandths over (the top it is checked against is 0.1 to 0.6
                // under the head height, so the cut is still seen)
                let tol = if k.id == "iso7380-1" { 0.01 } else { 1e-3 };
                assert_box_within(&made, min, max, &what, tol);
                s.close_document(made["doc"].as_str().unwrap());
                count += 1;
            }
        }
    }
    // every size of every kind: three lengths of those made in lengths, one part of the others
    // (P2 grew the tables from 7 kinds and 75 sizes to these)
    let want: usize = fasteners::kinds()
        .iter()
        .map(|k| {
            fasteners::sizes(k.id)
                .iter()
                .map(|z| {
                    if fasteners::lengths(k.id, z).is_empty() {
                        1
                    } else {
                        3
                    }
                })
                .sum::<usize>()
        })
        .sum();
    assert_eq!(count, want);
    assert!(count > 650, "{count} parts made");
}

#[test]
fn a_hex_bolt_m8x30_has_the_volume_of_its_head_and_shank_less_the_chamfer() {
    let (r, mut s) = setup();
    let made = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4017", "size": "M8", "length": 30}),
    ))
    .clone();
    // ISO 4017 M8: s 13, k 5.3, pitch 1.25 (the chamfer at the tip is one pitch)
    let head = 3f64.sqrt() / 2.0 * 13.0 * 13.0 * 5.3;
    let shank = PI * 4.0 * 4.0 * 30.0;
    let tip = 2.0 * PI * (4.0 - 1.25 / 3.0) * (1.25 * 1.25 / 2.0);
    let got = volume(&made);
    assert!(
        near(got, head + shank - tip, 5e-3),
        "{got} against {}",
        head + shank - tip
    );
    // the chamfer is small but there: without it the volume is too large
    assert!(got < head + shank - 0.5 * tip, "{got}");
    // two corners of the hexagon lie on X: across the corners along X, across the flats along Y
    let (lo, hi) = bbox(&made);
    assert!(
        near(hi[0] - lo[0], 2.0 * 13.0 / 3f64.sqrt(), 1e-4),
        "{lo:?} {hi:?}"
    );
    assert!(near(hi[1] - lo[1], 13.0, 1e-4), "{lo:?} {hi:?}");
    // the head stands on z = 0, the shank goes down 30
    assert!(near(lo[2], -30.0, 1e-5) && near(hi[2], 5.3, 1e-5));
    // steel
    assert!(near(
        body(&made)["mass_g"].as_f64().unwrap(),
        got * 7.85 / 1000.0,
        1e-6
    ));
}

#[test]
fn a_nut_m10_a_washer_m6_and_a_cap_screw_m6x20_have_the_volumes_of_their_formulas() {
    let (r, mut s) = setup();
    // ISO 4032 M10: s 16, m 8.4, drilled for the tap at 8.5
    let nut = ok(&make(
        &r,
        &mut s,
        json!({"kind": "ISO 4032", "size": "m10"}),
    ))
    .clone();
    let want = 3f64.sqrt() / 2.0 * 16.0 * 16.0 * 8.4 - PI * 4.25 * 4.25 * 8.4;
    assert!(
        near(volume(&nut), want, 5e-3),
        "{} against {want}",
        volume(&nut)
    );
    assert_eq!(nut["title"], "ISO 4032 M10");
    // ISO 7089 M6: 6.4 inside, 12 outside, 1.6 thick
    let washer = ok(&make(&r, &mut s, json!({"kind": "iso7089", "size": "M6"}))).clone();
    let want = PI * (6.0 * 6.0 - 3.2 * 3.2) * 1.6;
    assert!(
        near(volume(&washer), want, 5e-3),
        "{} against {want}",
        volume(&washer)
    );
    assert_box(&washer, [-6.0, -6.0, 0.0], [6.0, 6.0, 1.6], "washer");
    // ISO 4762 M6x20: head 10 across and 6 high, socket 5 across the flats and 3 deep, pitch 1
    let screw = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4762", "size": "M6", "length": 20}),
    ))
    .clone();
    let socket = 3f64.sqrt() / 2.0 * 25.0 * 3.0;
    let want = PI * 25.0 * 6.0 + PI * 9.0 * 20.0 - socket - 2.0 * PI * (3.0 - 1.0 / 3.0) * 0.5;
    assert!(
        near(volume(&screw), want, 5e-3),
        "{} against {want}",
        volume(&screw)
    );
    // the socket is cut out of the head: without it the screw would be heavier by its prism
    assert!(volume(&screw) < want + socket / 2.0);
    assert_box(&screw, [-5.0, -5.0, -20.0], [5.0, 5.0, 6.0], "cap screw");
}

#[test]
fn a_modelled_thread_takes_the_grooves_of_the_profile_out_of_the_shank() {
    let (r, mut s) = setup();
    // ISO 4014 M8x60: thread b = 2 x 8 + 6 = 22 from the tip, the first 1.25 of it the chamfer
    let plain = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4014", "size": "M8", "length": 60, "thread": "none"}),
    ))
    .clone();
    let cut = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4014", "size": "M8", "length": 60, "thread": "modelled"}),
    ))
    .clone();
    let removed = volume(&plain) - volume(&cut);
    let turns = (22.0 - 1.25) / 1.25;
    let want = turns * space_per_turn(8.0, 1.25);
    assert!(near(removed, want, 2e-2), "{removed} against {want}");
    // a cosmetic thread changes nothing
    let cosmetic = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4014", "size": "M8", "length": 60}),
    ))
    .clone();
    assert!(near(volume(&cosmetic), volume(&plain), 1e-9));
    assert_eq!(cosmetic["thread"], "cosmetic");
    // and the thread is noted on the part, modelled or not
    let t = ok(&run(
        &r,
        &mut s,
        "part.threads",
        json!({"doc": cosmetic["doc"]}),
    ))
    .clone();
    assert_eq!(t["threads"][0]["designation"], "M8", "{t}");
    assert_eq!(t["threads"][0]["modelled"], false);
    let t = ok(&run(&r, &mut s, "part.threads", json!({"doc": cut["doc"]}))).clone();
    assert_eq!(t["threads"][0]["modelled"], true, "{t}");
    let t = ok(&run(
        &r,
        &mut s,
        "part.threads",
        json!({"doc": plain["doc"]}),
    ))
    .clone();
    assert_eq!(t["threads"], json!([]));
}

#[test]
fn a_nut_with_a_modelled_thread_has_grooves_in_its_hole_and_a_cosmetic_one_notes_it() {
    let (r, mut s) = setup();
    let plain = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4032", "size": "M10", "thread": "none"}),
    ))
    .clone();
    let cosmetic = ok(&make(&r, &mut s, json!({"kind": "iso4032", "size": "M10"}))).clone();
    let modelled = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4032", "size": "M10", "thread": "modelled"}),
    ))
    .clone();
    // the plain hole and the tapped hole are drilled alike
    assert!(near(volume(&plain), volume(&cosmetic), 1e-9));
    let grooves = volume(&plain) - volume(&modelled);
    // an internal groove reaches from the drill (8.5) to the major diameter (10): over 8.4 high
    // it is a few per cent of the nut, and less than the ring between the drill and 10
    assert!(grooves > 10.0, "{grooves}");
    assert!(grooves < PI * (25.0 - 4.25 * 4.25) * 8.4, "{grooves}");
    let t = ok(&run(
        &r,
        &mut s,
        "part.threads",
        json!({"doc": cosmetic["doc"]}),
    ))
    .clone();
    assert_eq!(t["threads"][0]["purpose"], "tapped", "{t}");
    assert_eq!(t["threads"][0]["designation"], "M10");
    let t = ok(&run(
        &r,
        &mut s,
        "part.threads",
        json!({"doc": plain["doc"]}),
    ))
    .clone();
    assert_eq!(t["threads"], json!([]));
}

#[test]
fn what_is_not_in_the_catalogue_is_refused_in_words() {
    let (r, mut s) = setup();
    let before = s.ids().len();
    let (code, msg, hint) = err(&make(&r, &mut s, json!({"kind": "iso9999", "size": "M8"})));
    assert_eq!(code, "unknown_kind");
    assert!(msg.contains("no standard part `iso9999`"), "{msg}");
    assert!(
        hint.contains("iso4017") && hint.contains("Hex nut"),
        "{hint}"
    );
    let (code, msg, hint) = err(&make(
        &r,
        &mut s,
        json!({"kind": "iso4017", "size": "M7", "length": 30}),
    ));
    assert_eq!(code, "unknown_size");
    assert!(msg.contains("ISO 4017") && msg.contains("`M7`"), "{msg}");
    assert!(hint.contains("M3, M4, M5"), "{hint}");
    // a size the standard has not got
    let (code, _, _) = err(&make(
        &r,
        &mut s,
        json!({"kind": "iso10642", "size": "M24", "length": 60}),
    ));
    assert_eq!(code, "unknown_size");
    let (code, msg, hint) = err(&make(&r, &mut s, json!({"kind": "iso4017", "size": "M8"})));
    assert_eq!(code, "missing_length");
    assert!(msg.contains("give `length`"), "{msg}");
    assert!(hint.contains("16, 20, 25"), "{hint}");
    let (code, msg, _) = err(&make(
        &r,
        &mut s,
        json!({"kind": "iso4017", "size": "M8", "length": 33}),
    ));
    assert_eq!(code, "unknown_length");
    assert!(msg.contains("not made 33 long"), "{msg}");
    let (code, msg, _) = err(&make(
        &r,
        &mut s,
        json!({"kind": "iso4032", "size": "M8", "length": 30}),
    ));
    assert_eq!(code, "invalid_input");
    assert!(msg.contains("has no length"), "{msg}");
    let (code, _, _) = err(&make(
        &r,
        &mut s,
        json!({"kind": "iso4032", "size": "M8", "thread": "painted"}),
    ));
    assert_eq!(code, "invalid_input");
    // nothing was left open by a refusal
    assert_eq!(s.ids().len(), before);
    // the same words from catalog.dimensions
    let (code, _, _) = err(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "iso4017", "size": "M9"}),
    ));
    assert_eq!(code, "unknown_size");
}

#[test]
fn a_session_without_a_registry_is_told_why_nothing_was_made() {
    sf_kernel::init();
    let r = registry();
    let mut s = Session::new();
    let (code, msg, hint) = err(&run(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "iso4032", "size": "M8"}),
    ));
    assert_eq!(code, "no_registry");
    assert!(msg.contains("catalog.make"), "{msg}");
    assert!(hint.contains("attach_registry"), "{hint}");
    assert!(s.ids().is_empty());
}

fn ids_of(list: &Value) -> Vec<String> {
    list["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["id"].as_str().unwrap().to_owned())
        .collect()
}

fn sizes_of(list: &Value, id: &str) -> Vec<String> {
    list["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["id"] == id)
        .unwrap()["sizes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["size"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_list_is_filtered_by_group_standard_size_and_words() {
    let (r, mut s) = setup();
    let list = |s: &mut Session, args: Value| ok(&run(&r, s, "catalog.list", args)).clone();
    let all = list(&mut s, json!({}));
    // 24 fasteners (7 of P0, 17 of P2), then 25 other standard parts (tests/parts.rs; 9 of them
    // wave 3), then the 8 generator kinds made from parameters (tests/generators.rs; P1)
    assert_eq!(ids_of(&all).len(), 24 + 25 + 8);
    assert_eq!(
        all["groups"],
        json!([
            "Bolts", "Screws", "Nuts", "Washers", "Pins", "Bearings", "Rings", "Keys", "Seals",
            "Profiles", "Gears", "Springs", "Drives"
        ])
    );
    assert_eq!(
        ids_of(&all)[..24],
        fasteners::kinds()
            .iter()
            .map(|k| k.id.to_owned())
            .collect::<Vec<_>>()[..]
    );
    let bolt = &all["kinds"][0];
    assert_eq!(bolt["id"], "iso4017");
    assert_eq!(bolt["standard"], "ISO 4017");
    assert_eq!(bolt["has_length"], true);
    let m8 = bolt["sizes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["size"] == "M8")
        .unwrap();
    assert_eq!(m8["lengths"][0], 16.0);
    assert_eq!(
        ids_of(&list(&mut s, json!({"group": "nuts"}))),
        ["iso4032", "iso4033", "iso4035", "iso7040", "en1661"]
    );
    assert_eq!(
        ids_of(&list(&mut s, json!({"standard": "ISO 4762"}))),
        ["iso4762"]
    );
    // ISO 10642 stops at M20
    let m30 = list(&mut s, json!({"size": "M30"}));
    assert!(!ids_of(&m30).contains(&"iso10642".to_owned()));
    assert_eq!(sizes_of(&m30, "iso4017"), ["M30"]);
    // words: a size and a word of the name
    let q = list(&mut s, json!({"query": "M8 hex"}));
    assert_eq!(
        ids_of(&q),
        [
            "iso4017", "iso4014", "iso4032", "iso4033", "iso4035", "en1661"
        ]
    );
    for id in ids_of(&q) {
        assert_eq!(sizes_of(&q, &id), ["M8"]);
    }
    // a number of a standard, in any case
    let q = list(&mut s, json!({"query": "4762"}));
    assert_eq!(ids_of(&q), ["iso4762"]);
    assert_eq!(sizes_of(&q, "iso4762").len(), 20);
    assert_eq!(
        ids_of(&list(&mut s, json!({"query": "WASHER"}))),
        [
            "iso7089",
            "iso7090",
            "iso7091",
            "iso7092",
            "iso7093-1",
            "iso7094",
            "din127"
        ]
    );
    // a size and a length: only what is made 20 long in M6 (ISO 4014 M6 starts at 30, threaded
    // rod at 50)
    let q = list(&mut s, json!({"query": "m6x20"}));
    assert_eq!(
        ids_of(&q),
        [
            "iso4017",
            "din938",
            "iso4762",
            "iso10642",
            "iso7380-1",
            "iso1207",
            "iso1580",
            "iso4026",
            "iso4029"
        ]
    );
    assert_eq!(q["kinds"][0]["sizes"][0]["lengths"], json!([20.0]));
    // words that fit nothing
    assert!(ids_of(&list(&mut s, json!({"query": "hex rivet"}))).is_empty());
    assert!(ids_of(&list(&mut s, json!({"group": "Nuts", "query": "washer"}))).is_empty());
}

#[test]
fn the_dimensions_are_read_from_the_tables() {
    let (r, mut s) = setup();
    let d = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "iso4017", "size": "m8"}),
    ))
    .clone();
    assert_eq!(d["size"], "M8");
    assert_eq!(d["dimensions"]["s"], 13.0);
    assert_eq!(d["dimensions"]["k"], 5.3);
    assert_eq!(d["dimensions"]["pitch"], 1.25);
    assert!(d["dimensions"].get("m").is_none());
    let d = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "iso4014", "size": "M20", "length": 150}),
    ))
    .clone();
    // b = 2 x 20 + 12 between 125 and 200 long
    assert_eq!(d["thread_length"], 52.0);
}

#[test]
fn older_numbers_and_common_names_find_their_kinds() {
    let (r, mut s) = setup();
    let mut list = |args: Value| ids_of(ok(&run(&r, &mut s, "catalog.list", args)));
    // the DIN numbers the ISO standards replaced, as a standard and as words
    assert_eq!(list(json!({"standard": "DIN 933"})), ["iso4017"]);
    assert_eq!(list(json!({"standard": "din 912"})), ["iso4762"]);
    assert_eq!(list(json!({"query": "DIN 912"})), ["iso4762"]);
    assert_eq!(list(json!({"query": "DIN 934 M10"})), ["iso4032"]);
    // a common name and a size
    assert_eq!(list(json!({"query": "grub M5"})), ["iso4026", "iso4029"]);
    assert!(list(json!({"query": "stud M12"})).contains(&"din938".to_owned()));
    // the alias is listed with the kind
    let q = ok(&run(
        &r,
        &mut s,
        "catalog.list",
        json!({"standard": "iso4762"}),
    ))
    .clone();
    let aliases = q["kinds"][0]["aliases"].as_array().unwrap();
    assert!(aliases.contains(&json!("DIN 912")), "{aliases:?}");
    assert_eq!(
        q["kinds"][0]["property_classes"],
        json!(["8.8", "10.9", "12.9"])
    );
}

#[test]
fn a_bolt_gives_the_strength_of_its_classes_and_a_part_keeps_its_class() {
    let (r, mut s) = setup();
    let d = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "iso4017", "size": "M12"}),
    ))
    .clone();
    let st = d["strength"].as_array().unwrap();
    let c88 = st.iter().find(|c| c["class"] == "8.8").unwrap();
    // ISO 898-1: As of M12 is 84.3 mm2, the proof load of 8.8 is 48.9 kN, the least breaking
    // load 67.4 kN (the oracle is the standard's own table, not our formula)
    assert!(
        (c88["stress_area"].as_f64().unwrap() - 84.3).abs() < 0.05,
        "{c88}"
    );
    assert!(
        (c88["proof_load_kn"].as_f64().unwrap() - 48.9).abs() < 0.1,
        "{c88}"
    );
    assert!(
        (c88["min_tensile_load_kn"].as_f64().unwrap() - 67.4).abs() < 0.1,
        "{c88}"
    );
    assert_eq!(d["strength_source"]["licence"], "facts");
    // a nut has no classes of ISO 898-1, and above M39 there is no strength
    let nut = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "iso4032", "size": "M12"}),
    ))
    .clone();
    assert!(nut.get("strength").is_none(), "{nut}");
    let big = ok(&run(
        &r,
        &mut s,
        "catalog.dimensions",
        json!({"kind": "iso4014", "size": "M48"}),
    ))
    .clone();
    assert!(big.get("strength").is_none(), "{big}");
    // the class is kept in the part
    let made = make(
        &r,
        &mut s,
        json!({"kind": "iso4017", "size": "M8", "length": 30, "property_class": "10.9"}),
    );
    assert_eq!(ok(&made)["property_class"], "10.9");
    // a class the kind is not made in, and a class for a nut, are refused with the classes there are
    let before = s.ids().len();
    let (code, msg, hint) = err(&run(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "iso4017", "size": "M8", "length": 30, "property_class": "12.9"}),
    ));
    assert_eq!(code, "invalid_input");
    assert!(msg.contains("12.9") && hint.contains("8.8"), "{msg} {hint}");
    let (code, _, hint) = err(&run(
        &r,
        &mut s,
        "catalog.make",
        json!({"kind": "iso4032", "size": "M8", "property_class": "8.8"}),
    ));
    assert_eq!(code, "invalid_input");
    assert!(hint.contains("Leave `property_class` out"), "{hint}");
    assert_eq!(s.ids().len(), before);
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

#[test]
fn the_part_has_its_title_steel_and_parameters_that_change_it() {
    let (r, mut s) = setup();
    let made = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4017", "size": "M8", "length": 30}),
    ))
    .clone();
    let doc = made["doc"].clone();
    assert_eq!(made["title"], "ISO 4017 M8x30");
    assert_eq!(s.active(), doc.as_str());
    let model = s.entry(doc.as_str()).unwrap().1.doc.model.clone();
    assert_eq!(model["properties"]["Title"], "ISO 4017 M8x30");
    assert_eq!(model["properties"]["Standard"], "ISO 4017");
    assert_eq!(model["material"], "Steel, Mild");
    assert_eq!(measure(&r, &mut s, &doc)["density_g_per_cm3"], 7.85);
    for (n, v) in [
        ("diameter", 8.0),
        ("length", 30.0),
        ("across_flats", 13.0),
        ("head_height", 5.3),
    ] {
        assert_eq!(param(&r, &mut s, &doc, n), v, "{n}");
    }
    // a longer bolt: the shank grows by its cylinder and the box follows
    let before = volume(&made);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"doc": doc, "name": "length", "expression": "40"}),
    ));
    let m = measure(&r, &mut s, &doc);
    let after = m["bodies"][0]["volume"].as_f64().unwrap();
    assert!(
        near(after - before, cyl(8.0, 10.0), 1e-4),
        "{}",
        after - before
    );
    assert!(near(
        m["bodies"][0]["bbox"]["min"][2].as_f64().unwrap(),
        -40.0,
        1e-5
    ));
    // a bigger head: the hexagon follows its parameter
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"doc": doc, "name": "across_flats", "expression": "14"}),
    ));
    let m = measure(&r, &mut s, &doc);
    let b = &m["bodies"][0]["bbox"];
    let wide = b["max"][1].as_f64().unwrap() - b["min"][1].as_f64().unwrap();
    assert!(near(wide, 14.0, 1e-4), "{wide}");
    let v = m["bodies"][0]["volume"].as_f64().unwrap();
    assert!(
        near(v - after, (hex_area(14.0) - hex_area(13.0)) * 5.3, 1e-3),
        "{}",
        v - after
    );
    // a name of its own
    let named = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso7089", "size": "M8", "name": "Washer under the motor"}),
    ))
    .clone();
    assert_eq!(named["title"], "Washer under the motor");
    let model = &s.entry(named["doc"].as_str()).unwrap().1.doc.model;
    assert_eq!(model["properties"]["Title"], "Washer under the motor");
}

#[test]
fn making_a_part_is_not_undone_piece_by_piece_and_a_change_to_it_is_one_step() {
    let (r, mut s) = setup();
    let steps = s.history().0.len();
    let made = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4762", "size": "M5", "length": 16}),
    ))
    .clone();
    let doc = made["doc"].clone();
    // like opening a document: no steps of its own
    assert_eq!(s.history().0.len(), steps, "{:?}", s.history());
    let before = volume(&made);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"doc": doc, "name": "length", "expression": "20"}),
    ));
    assert_eq!(s.history().0.len(), steps + 1);
    let longer = measure(&r, &mut s, &doc)["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    assert!(near(longer - before, cyl(5.0, 4.0), 1e-4));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let back = measure(&r, &mut s, &doc)["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    assert!(near(back, before, 1e-9), "{back} against {before}");
    // the part is still whole after the undo: all its features are there
    assert_eq!(param(&r, &mut s, &doc, "length"), 16.0);
}

fn project() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sf-catalog-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_part_saved_with_a_path_opens_again_and_is_placed_in_an_assembly() {
    let (r, mut s) = setup();
    let dir = project();
    s.project_dir = Some(dir.clone());
    let made = ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4017", "size": "M10", "length": 40, "path": "bolt"}),
    ))
    .clone();
    let file = dir.join("bolt.sforge");
    assert!(file.exists(), "{made}");
    assert!(made["saved"].is_object(), "{made}");
    let v = volume(&made);
    s.close_document(made["doc"].as_str().unwrap());
    let opened = ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "bolt.sforge"}),
    ))
    .clone();
    let doc = opened["doc"].clone();
    let m = measure(&r, &mut s, &doc);
    assert!(near(m["bodies"][0]["volume"].as_f64().unwrap(), v, 1e-9));
    assert_eq!(param(&r, &mut s, &doc, "length"), 40.0);
    // an assembly takes it
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    let placed = ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "bolt.sforge"}),
    ))
    .clone();
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(
        info["occurrences"].as_array().unwrap().len(),
        1,
        "{placed} {info}"
    );
    // a file that is there already is not replaced unless asked, and nothing is left open
    let open = s.ids().len();
    let (_, msg, _) = err(&make(
        &r,
        &mut s,
        json!({"kind": "iso4032", "size": "M10", "path": "bolt"}),
    ));
    assert!(msg.contains("could not be saved"), "{msg}");
    assert_eq!(s.ids().len(), open);
    ok(&make(
        &r,
        &mut s,
        json!({"kind": "iso4032", "size": "M10", "path": "bolt", "overwrite": true}),
    ));
    std::fs::remove_dir_all(&dir).ok();
}
