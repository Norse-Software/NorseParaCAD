#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The fastener tables of phase P2 held to what must be true of any right table, with the
//! oracles written here and not taken from the crate: the coarse and fine pitches of ISO 261,
//! the across-corners of a hexagon from its flats, the holes of washers against the clearance
//! holes of ISO 273, the order of the washer series, the metal ends of studs, the stress areas
//! and proof loads of ISO 898-1 as its tables print them, and the relations of the retaining
//! rings and spring pins. A row typed wrongly that still keeps these relations cannot be found
//! this way: a person compares the tables with the documents (the release checklist).

use sf_standards::fasteners::{self, dimensions, kinds, sizes};
use sf_standards::{Family, Fit, Thread, clearance_hole, data, parts};

/// ISO 261, coarse pitch of every size the tables use (typed here again).
const COARSE: [(f64, f64); 25] = [
    (1.6, 0.35),
    (2.0, 0.4),
    (2.5, 0.45),
    (3.0, 0.5),
    (4.0, 0.7),
    (5.0, 0.8),
    (6.0, 1.0),
    (8.0, 1.25),
    (10.0, 1.5),
    (12.0, 1.75),
    (14.0, 2.0),
    (16.0, 2.0),
    (18.0, 2.5),
    (20.0, 2.5),
    (22.0, 2.5),
    (24.0, 3.0),
    (27.0, 3.0),
    (30.0, 3.5),
    (33.0, 3.5),
    (36.0, 4.0),
    (39.0, 4.0),
    (42.0, 4.5),
    (48.0, 5.0),
    (56.0, 5.5),
    (64.0, 6.0),
];

/// ISO 261, the fine pitches a size may have (first and second choice, typed here again).
const FINE: [(f64, &[f64]); 16] = [
    (8.0, &[1.0, 0.75]),
    (10.0, &[1.25, 1.0, 0.75]),
    (12.0, &[1.5, 1.25, 1.0]),
    (14.0, &[1.5, 1.25, 1.0]),
    (16.0, &[1.5, 1.0]),
    (18.0, &[2.0, 1.5, 1.0]),
    (20.0, &[2.0, 1.5, 1.0]),
    (22.0, &[2.0, 1.5, 1.0]),
    (24.0, &[2.0, 1.5, 1.0]),
    (27.0, &[2.0, 1.5, 1.0]),
    (30.0, &[3.0, 2.0, 1.5, 1.0]),
    (33.0, &[3.0, 2.0, 1.5]),
    (36.0, &[3.0, 2.0, 1.5]),
    (42.0, &[4.0, 3.0, 2.0, 1.5]),
    (48.0, &[4.0, 3.0, 2.0, 1.5]),
    (56.0, &[4.0, 3.0, 2.0, 1.5]),
];

fn coarse(d: f64) -> f64 {
    COARSE
        .iter()
        .find(|(x, _)| (x - d).abs() < 1e-9)
        .unwrap_or_else(|| panic!("no coarse pitch for {d} in the test's table"))
        .1
}

fn get(id: &str, size: &str) -> fasteners::Dimensions {
    dimensions(id, size).unwrap_or_else(|| panic!("{id} {size}"))
}

#[test]
fn every_size_has_the_coarse_pitch_of_iso_261_and_the_fine_threads_are_finer_ones_of_it() {
    let mut n = 0;
    for k in kinds() {
        for s in sizes(k.id) {
            let d = get(k.id, &s);
            assert_eq!(d.pitch, coarse(d.d), "{} {s}", k.id);
            n += 1;
        }
    }
    assert!(n > 350, "{n} rows");
    // the fine threads of the thread table: a size of the coarse table, a pitch finer than the
    // coarse one, and one ISO 261 has for that size
    let fine = Thread::of(Family::MetricFine);
    assert!(fine.len() >= 15);
    for t in fine {
        let allowed = FINE
            .iter()
            .find(|(d, _)| (d - t.major).abs() < 1e-9)
            .unwrap_or_else(|| panic!("{}: not a size with fine pitches", t.designation))
            .1;
        assert!(t.pitch < coarse(t.major), "{}", t.designation);
        assert!(allowed.contains(&t.pitch), "{}", t.designation);
        assert_eq!(
            t.designation,
            format!("M{}x{}", t.major, t.pitch),
            "the designation names size and pitch"
        );
        // the tap drill of a fine thread is about d - P
        assert!(
            (t.tap_drill - (t.major - t.pitch)).abs() < 0.11,
            "{}",
            t.designation
        );
    }
    // and the coarse threads of the table are the test's
    for t in Thread::of(Family::MetricCoarse) {
        if t.major >= 1.6 {
            assert_eq!(t.pitch, coarse(t.major), "{}", t.designation);
        }
    }
}

#[test]
fn across_corners_follows_from_across_flats_and_the_nuts_of_one_size_share_their_hexagon() {
    let hexes = [
        "iso4017", "iso4014", "iso4032", "iso4033", "iso4035", "iso7040",
    ];
    for id in hexes {
        for size in sizes(id) {
            let d = get(id, &size);
            let (s, e) = (d.s.unwrap(), d.e.unwrap());
            // a sharp hexagon is s / cos 30 across the corners; the least the standards allow is
            // 92 to 99 per cent of that (more is turned off the small ones)
            let sharp = s / (std::f64::consts::PI / 6.0).cos();
            let r = e / sharp;
            assert!(r > 0.92 && r < 0.99, "{id} {size}: e {e} is {r} of {sharp}");
            // ISO 272: s grows with d, between 1.45 d and 2 d (M1.6: 3.2)
            assert!(s >= 1.45 * d.d && s <= 2.0 * d.d, "{id} {size}: s {s}");
        }
    }
    for id in ["iso4033", "iso4035", "iso7040"] {
        for size in sizes(id) {
            let a = get(id, &size);
            let n = get("iso4032", &size);
            assert_eq!((a.s, a.e), (n.s, n.e), "{id} {size}");
        }
    }
    // a style 2 nut and a nut with an insert are higher than a style 1 nut, a thin nut lower
    for size in sizes("iso4033") {
        assert!(get("iso4033", &size).m > get("iso4032", &size).m, "{size}");
    }
    for size in sizes("iso7040") {
        let h = get("iso7040", &size).m.unwrap();
        let m = get("iso4032", &size).m.unwrap();
        // the insert adds most to the small ones (M3: 4.5 on 2.4)
        assert!(h > m && h < 2.0 * m + 0.5, "{size}: {h} on {m}");
    }
    // the heads of the bolts are those of ISO 4017 and ISO 4014 in every size
    assert_eq!(sizes("iso4017"), sizes("iso4014"));
}

#[test]
fn washer_holes_are_iso_273_clearance_holes_and_the_series_are_in_order() {
    let close = |d: f64| clearance_hole(d, Fit::Close);
    let medium = |d: f64| clearance_hole(d, Fit::Medium);
    for (id, grade_a) in [
        ("iso7089", true),
        ("iso7090", true),
        ("iso7092", true),
        ("iso7091", false),
        ("iso7094", false),
    ] {
        for size in sizes(id) {
            let w = get(id, &size);
            let want = if grade_a { close(w.d) } else { medium(w.d) };
            assert_eq!(w.d1, Some(want), "{id} {size}");
            assert!(w.d2.unwrap() > w.d1.unwrap() + 1.0, "{id} {size}");
            assert!(w.h.unwrap() > 0.0, "{id} {size}");
        }
    }
    for size in sizes("iso7093-1") {
        let w = get("iso7093-1", &size);
        let d1 = w.d1.unwrap();
        assert!(d1 == close(w.d) || d1 == medium(w.d), "{size}: {d1}");
    }
    // the chamfered washer is the normal one with a chamfer
    for size in sizes("iso7090") {
        let (a, b) = (get("iso7090", &size), get("iso7089", &size));
        assert_eq!((a.d1, a.d2, a.h), (b.d1, b.d2, b.h), "{size}");
    }
    // small < normal < large < extra large outside, where the sizes meet
    let d2 = |id: &str, size: &str| dimensions(id, size).and_then(|d| d.d2);
    for size in sizes("iso7089") {
        let row = [
            d2("iso7092", &size),
            d2("iso7089", &size),
            d2("iso7093-1", &size),
            d2("iso7094", &size),
        ];
        let set: Vec<f64> = row.iter().flatten().copied().collect();
        assert!(set.windows(2).all(|w| w[0] < w[1]), "{size}: {row:?}");
    }
    // a spring washer's hole is just over the thread, its section is wider than thick and the
    // outside holds the section
    for size in sizes("din127") {
        let w = get("din127", &size);
        let (d1, d2, b, h) = (w.d1.unwrap(), w.d2.unwrap(), w.b.unwrap(), w.h.unwrap());
        assert!(d1 > w.d && d1 < w.d + 0.6, "{size}: d1 {d1}");
        assert!(d2 >= d1 + 2.0 * b, "{size}: d2 {d2}");
        assert!(h < b && h > 0.15 * b, "{size}: {h} by {b}");
    }
}

#[test]
fn screw_heads_hold_their_recess_and_set_screws_their_socket() {
    for id in ["iso7380-1", "iso1207", "iso1580"] {
        for size in sizes(id) {
            let d = get(id, &size);
            let (dk, k, t) = (d.dk.unwrap(), d.k.unwrap(), d.t.unwrap());
            assert!(dk >= 1.55 * d.d && dk < 2.1 * d.d, "{id} {size}: dk {dk}");
            assert!(t < k && t > 0.25 * k, "{id} {size}: t {t} in {k}");
            if id == "iso7380-1" {
                // a low dome, with the socket's corners inside it
                assert!(k < 0.6 * d.d, "{size}");
                assert!(2.0 * d.s.unwrap() / 3f64.sqrt() < dk * 0.7, "{size}");
            } else {
                // a slot narrower than a third of the head
                assert!(d.n.unwrap() < dk / 3.0, "{id} {size}");
            }
        }
    }
    // a pan head is no higher than a cheese head and wider
    for size in sizes("iso1580") {
        let (p, c) = (get("iso1580", &size), get("iso1207", &size));
        assert!(p.k <= c.k && p.dk >= c.dk, "{size}");
    }
    for (id, other) in [("iso4026", "iso4029"), ("iso4029", "iso4026")] {
        for size in sizes(id) {
            let d = get(id, &size);
            let (s, t, dp) = (d.s.unwrap(), d.t.unwrap(), d.dp.unwrap());
            // the socket fits inside the thread, the point is smaller than it
            assert!(2.0 * s / 3f64.sqrt() < d.d && dp < d.d, "{id} {size}");
            assert!(dp >= 0.4 * d.d, "{id} {size}: dp {dp}");
            // the shortest length takes the whole socket and the point under it
            let l = fasteners::lengths(id, &size)[0];
            assert!(l >= t + (d.d - dp) / 2.0, "{id} {size}: {l}");
            // both have the same socket
            let o = get(other, &size);
            assert_eq!((o.s, o.t), (d.s, d.t), "{size}");
        }
    }
    // a cup is no wider than a flat point
    for size in sizes("iso4029") {
        assert!(
            get("iso4029", &size).dp <= get("iso4026", &size).dp,
            "{size}"
        );
    }
}

#[test]
fn studs_have_a_metal_end_of_their_factor_and_a_nut_end_of_a_bolt() {
    for (id, factor) in [("din938", 1.0), ("din835", 2.0)] {
        for size in sizes(id) {
            let d = get(id, &size);
            assert_eq!(d.bm, Some(factor * d.d), "{id} {size}");
            for l in fasteners::lengths(id, &size) {
                let b = if l <= 125.0 {
                    2.0 * d.d + 6.0
                } else if l <= 200.0 {
                    2.0 * d.d + 12.0
                } else {
                    2.0 * d.d + 25.0
                };
                assert_eq!(
                    fasteners::thread_length(id, &size, l),
                    Some(b.min(l)),
                    "{id} {size} x {l}"
                );
            }
        }
    }
    // threaded rod and set screws are threaded all along
    assert_eq!(
        fasteners::thread_length("din976-1", "M10", 1000.0),
        Some(1000.0)
    );
    assert_eq!(fasteners::thread_length("iso4026", "M6", 10.0), Some(10.0));
    // slotted screws to the head up to 40 (30 for M3 and under), then b = 38 (25)
    assert_eq!(fasteners::thread_length("iso1207", "M5", 40.0), Some(40.0));
    assert_eq!(fasteners::thread_length("iso1207", "M5", 45.0), Some(38.0));
    assert_eq!(fasteners::thread_length("iso1580", "M3", 30.0), Some(30.0));
    assert_eq!(fasteners::thread_length("iso1580", "M3", 35.0), Some(25.0));
    assert_eq!(fasteners::thread_length("iso1207", "M2", 25.0), Some(25.0));
}

#[test]
fn a_flange_nut_has_its_flange_outside_its_hexagon() {
    for size in sizes("en1661") {
        let d = get("en1661", &size);
        let (s, m, dc, c) = (d.s.unwrap(), d.m.unwrap(), d.dc.unwrap(), d.c.unwrap());
        assert!(dc > 2.0 * s / 3f64.sqrt(), "{size}: dc {dc}");
        assert!(c < m / 3.0 && c > 0.0, "{size}");
        assert_eq!(m, d.d, "{size}: the nut is as high as the thread is wide");
    }
}

/// ISO 898-1 prints the stress area of each coarse thread (mm2, three figures), typed here.
const STRESS_AREA: [(&str, f64); 18] = [
    ("M3", 5.03),
    ("M4", 8.78),
    ("M5", 14.2),
    ("M6", 20.1),
    ("M8", 36.6),
    ("M10", 58.0),
    ("M12", 84.3),
    ("M14", 115.0),
    ("M16", 157.0),
    ("M18", 192.0),
    ("M20", 245.0),
    ("M22", 303.0),
    ("M24", 353.0),
    ("M27", 459.0),
    ("M30", 561.0),
    ("M33", 694.0),
    ("M36", 817.0),
    ("M39", 976.0),
];

#[test]
fn the_stress_area_and_the_loads_of_a_property_class_are_those_iso_898_1_prints() {
    for (size, want) in STRESS_AREA {
        let t = Thread::find(size).unwrap();
        let a = fasteners::stress_area(t.major, t.pitch);
        assert!(
            (a - want).abs() / want < 0.006,
            "{size}: {a} against {want}"
        );
    }
    let class = |kind: &str, size: &str, c: &str| {
        fasteners::strength(kind, size)
            .into_iter()
            .find(|s| s.class == c)
            .unwrap_or_else(|| panic!("{kind} {size} {c}"))
    };
    // proof loads as the standard prints them (N): M8 8.8 21 200, M20 8.8 147 000,
    // M12 10.9 70 000, M16 12.9 152 000; least breaking load M8 8.8 29 200
    for (kind, size, c, proof) in [
        ("iso4017", "M8", "8.8", 21_200.0),
        ("iso4014", "M20", "8.8", 147_000.0),
        ("iso4762", "M12", "10.9", 70_000.0),
        ("iso4762", "M16", "12.9", 152_000.0),
    ] {
        let s = class(kind, size, c);
        assert!(
            (s.proof_load - proof).abs() / proof < 0.005,
            "{kind} {size} {c}: {}",
            s.proof_load
        );
    }
    let m8 = class("iso4017", "M8", "8.8");
    assert!((m8.min_tensile_load - 29_200.0).abs() < 150.0, "{m8:?}");
    // above M16 class 8.8 is stronger
    assert!(class("iso4017", "M20", "8.8").rm_min > m8.rm_min);
    // ISO 898-1 ends at M39: no class for M42
    assert!(fasteners::strength("iso4017", "M42").is_empty());
    assert_eq!(fasteners::strength("iso4017", "M39").len(), 3);
    // nuts, washers and set screws have none
    assert!(fasteners::strength("iso4032", "M8").is_empty());
    assert!(fasteners::strength("iso4026", "M8").is_empty());
    // every class a kind names has a row for every size up to M39
    for k in kinds() {
        for size in sizes(k.id) {
            let d = get(k.id, &size).d;
            let n = fasteners::strength(k.id, &size).len();
            let want = if d <= 39.0 {
                fasteners::property_classes(k.id).len()
            } else {
                0
            };
            assert_eq!(n, want, "{} {size}", k.id);
        }
    }
    assert_eq!(data::classes().names().len(), 9);
}

#[test]
fn retaining_rings_sit_in_their_grooves_and_spring_pins_have_their_walls() {
    for (id, shaft) in [("din471", true), ("din472", false)] {
        let mut last_s = 0.0;
        let mut last_d = 0.0;
        for r in parts::rows(id) {
            let (d1, s, d3, b, d2) = (
                r.get("d1").unwrap(),
                r.get("s").unwrap(),
                r.get("d3").unwrap(),
                r.get("b").unwrap(),
                r.get("d2").unwrap(),
            );
            assert!(d1 > last_d && s >= last_s, "{id} {d1}");
            (last_d, last_s) = (d1, s);
            // a shaft ring is smaller than its groove when free, the groove smaller than the
            // shaft; a bore ring the other way round
            if shaft {
                assert!(d3 < d2 && d2 < d1, "{id} {d1}");
            } else {
                assert!(d3 > d2 && d2 > d1, "{id} {d1}");
            }
            // the groove is shallow: under 6 per cent of the diameter (and at least 0.1 mm)
            let depth = (d1 - d2).abs() / 2.0;
            assert!(
                depth >= 0.1 && depth < 0.06 * d1 + 0.05,
                "{id} {d1}: {depth}"
            );
            assert!(b > s && b < 0.3 * d1, "{id} {d1}: b {b}");
        }
    }
    let wall = |id: &str| -> Vec<(f64, f64)> {
        parts::rows(id)
            .iter()
            .map(|r| (r.get("d").unwrap(), r.get("s").unwrap()))
            .collect()
    };
    for (d, s) in wall("iso8752") {
        let r = s / d;
        assert!(r > 0.14 && r < 0.22, "heavy {d}: {r}");
    }
    for (d, s) in wall("iso13337") {
        let r = s / d;
        assert!(r > 0.06 && r < 0.126, "light {d}: {r}");
    }
    let heavy = wall("iso8752");
    for (d, s) in wall("iso13337") {
        if let Some((_, h)) = heavy.iter().find(|(x, _)| *x == d) {
            assert!(s < *h, "{d}: light {s} heavy {h}");
        }
    }
}
