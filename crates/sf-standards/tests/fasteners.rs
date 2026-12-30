#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tables of standard parts. What is checked is what must hold of any right table (sizes
//! rise, a head is wider than its bolt, a thin nut is lower than a normal one, a 90 degree
//! countersunk head is as high as half the difference of its diameters), a few rows typed here
//! again from the standards, and the formulas for the thread length. A row copied wrongly from a
//! standard that still looks right cannot be found this way: a person compares the tables with
//! the documents (the release checklist).
//!
//! Phase P2 grew the tables on purpose (M1.6 to M64, and new kinds); the bounds below that the
//! smallest and largest sizes reach were widened for them, each where it is checked, and the new
//! kinds have their own tests in `fasteners_p2.rs`.

use std::collections::HashSet;

use sf_standards::fasteners::{self, dimensions, has_length, kind, kinds, lengths, sizes};
use sf_standards::{Family, Thread};

/// The sizes of ISO 261 the tables use: first and second choice from M1.6 to M64, as far as the
/// thread table goes.
const SIZES: [&str; 25] = [
    "M1.6", "M2", "M2.5", "M3", "M4", "M5", "M6", "M8", "M10", "M12", "M14", "M16", "M18", "M20",
    "M22", "M24", "M27", "M30", "M33", "M36", "M39", "M42", "M48", "M56", "M64",
];

#[test]
fn every_kind_has_a_unique_id_a_standard_and_a_group_and_is_found_by_either_name() {
    let all = kinds();
    assert_eq!(all.len(), 24);
    let ids: HashSet<&str> = all.iter().map(|k| k.id).collect();
    assert_eq!(ids.len(), all.len());
    for k in all {
        assert!(
            ["Bolts", "Screws", "Nuts", "Washers"].contains(&k.group),
            "{k:?}"
        );
        assert!(
            k.standard.starts_with("ISO ")
                || k.standard.starts_with("DIN ")
                || k.standard.starts_with("EN "),
            "{k:?}"
        );
        // the id is the standard written small and without the space
        assert_eq!(k.id, k.standard.to_lowercase().replace(' ', ""));
        assert_eq!(kind(k.id), Some(k));
        assert_eq!(kind(k.standard), Some(k));
        assert_eq!(kind(&k.standard.to_uppercase()), Some(k));
        assert!(!k.name.is_empty());
    }
    assert!(kind("iso 4017").is_some());
    // case does not matter, in the id or in the standard
    assert_eq!(kind("Iso 4017").unwrap().id, "iso4017");
    assert_eq!(kind("ISO4762").unwrap().id, "iso4762");
    assert_eq!(kind("Iso_7089").unwrap().id, "iso7089");
    assert!(kind("ISO 9999").is_none() && kind("").is_none());
    assert!(has_length("iso4017") && has_length("iso10642"));
    assert!(!has_length("iso4032") && !has_length("iso7089") && !has_length("nothing"));
}

#[test]
fn every_size_is_a_metric_coarse_thread_of_iso_261_in_rising_order() {
    for k in kinds() {
        let list = sizes(k.id);
        assert!(list.len() >= 6, "{} has {} sizes", k.id, list.len());
        let mut last = 0.0;
        for s in &list {
            assert!(SIZES.contains(&s.as_str()), "{} {s}", k.id);
            let t = Thread::find(s).unwrap();
            assert_eq!(t.family, Family::MetricCoarse);
            assert!(t.major > last, "{} sizes do not rise at {s}", k.id);
            last = t.major;
            let d = dimensions(k.id, s).unwrap();
            assert_eq!(d.d, t.major);
            assert_eq!(d.pitch, t.pitch);
        }
    }
    assert!(sizes("nothing").is_empty());
    // a size the tables do not have, or not a metric coarse thread
    assert!(dimensions("iso4017", "M7").is_none());
    assert!(dimensions("iso4017", "M8x1").is_none());
    assert!(dimensions("iso10642", "M24").is_none());
    assert!(dimensions("nothing", "M8").is_none());
}

#[test]
fn hexagons_are_wider_than_their_bolts_and_the_corners_lie_between_the_flats_and_the_sharp_corner()
{
    for id in [
        "iso4017", "iso4014", "iso4032", "iso4033", "iso4035", "iso7040",
    ] {
        let mut last_s = 0.0;
        for size in sizes(id) {
            let d = dimensions(id, &size).unwrap();
            let s = d.s.unwrap();
            let e = d.e.unwrap();
            assert!(s > d.d * 1.4, "{id} {size}: s {s}");
            assert!(s > last_s, "{id} {size}");
            last_s = s;
            // a sharp hexagon is 2 s / sqrt 3 across the corners; the standard's minimum is a
            // little under that (the corners are turned off) and well over s (M3: 6.01 on 5.5;
            // the smallest, M1.6, only 3.41 on 3.2)
            let sharp = 2.0 * s / 3f64.sqrt();
            assert!(e < sharp && e > 1.06 * s, "{id} {size}: e {e} s {s}");
            if id.starts_with("iso401") {
                let k = d.k.unwrap();
                assert!(k > 0.5 * d.d && k < 0.75 * d.d, "{id} {size}: k {k}");
                assert!(d.m.is_none() && d.dk.is_none());
            } else {
                assert!(d.m.unwrap() > 0.0 && d.k.is_none());
            }
        }
    }
    // the bolts share their heads
    for size in sizes("iso4017") {
        assert_eq!(
            dimensions("iso4017", &size).unwrap().s,
            dimensions("iso4014", &size).unwrap().s
        );
        assert_eq!(
            dimensions("iso4017", &size).unwrap().k,
            dimensions("iso4014", &size).unwrap().k
        );
    }
}

#[test]
fn a_thin_nut_is_lower_than_a_normal_one_with_the_same_hexagon() {
    assert_eq!(sizes("iso4035"), sizes("iso4032"));
    for size in sizes("iso4032") {
        let n = dimensions("iso4032", &size).unwrap();
        let t = dimensions("iso4035", &size).unwrap();
        assert_eq!(n.s, t.s);
        assert!(t.m.unwrap() < n.m.unwrap(), "{size}");
        // ISO 4035 nuts are about half as high as the thread is wide (the smallest a little
        // more: M1.6 is 1 high); ISO 4032 nuts 0.8 d to 0.9 d
        let slack = if n.d < 3.0 { 0.15 } else { 0.11 };
        assert!(
            (t.m.unwrap() / n.d - 0.5).abs() < slack,
            "{size}: {}",
            t.m.unwrap()
        );
        let r = n.m.unwrap() / n.d;
        assert!(r > 0.79 && r < 0.95, "{size}: m/d {r}");
    }
}

#[test]
fn a_washer_is_wider_than_its_bolt_and_its_hole_lets_the_bolt_through() {
    let mut last = 0.0;
    for size in sizes("iso7089") {
        let d = dimensions("iso7089", &size).unwrap();
        let (d1, d2, h) = (d.d1.unwrap(), d.d2.unwrap(), d.h.unwrap());
        assert!(d1 > d.d && d1 < d.d * 1.1 + 0.3, "{size}: d1 {d1}");
        // M22: 39 on 22; M1.6: 4 on 1.6
        assert!(d2 > 1.75 * d.d && d2 < 2.6 * d.d, "{size}: d2 {d2}");
        assert!(h > 0.0 && h < 0.3 * d.d, "{size}: h {h}");
        assert!(d2 > last);
        last = d2;
    }
}

#[test]
fn socket_heads_hold_their_socket_and_a_countersunk_head_is_a_ninety_degree_cone() {
    for size in sizes("iso4762") {
        let d = dimensions("iso4762", &size).unwrap();
        let (dk, k, s, t) = (d.dk.unwrap(), d.k.unwrap(), d.s.unwrap(), d.t.unwrap());
        // ISO 4762: the head is as high as the thread is wide
        assert_eq!(k, d.d, "{size}");
        // M2: 3.8 on 2
        assert!(dk > 1.4 * d.d && dk < 1.95 * d.d, "{size}: dk {dk}");
        // the socket's corners stay inside the head, and it is less deep than the head is high
        assert!(2.0 * s / 3f64.sqrt() < dk && s < d.d, "{size}");
        assert!(t < k && t > 0.4 * k, "{size}: t {t}");
    }
    for size in sizes("iso10642") {
        let d = dimensions("iso10642", &size).unwrap();
        let (dk, k, s, t) = (d.dk.unwrap(), d.k.unwrap(), d.s.unwrap(), d.t.unwrap());
        // a 90 degree cone from dk down to d is (dk - d) / 2 high
        assert!(((dk - d.d) / 2.0 - k).abs() < 1e-9, "{size}: k {k}");
        assert!(s < d.d && t < k, "{size}");
    }
    // the countersunk heads are those the holes of heads.rs are made for
    let m6 = dimensions("iso10642", "M6").unwrap();
    assert_eq!(
        sf_standards::head_recess(sf_standards::Head::Countersunk, 6.0)
            .unwrap()
            .0,
        m6.dk.unwrap() + 0.2
    );
}

#[test]
fn rows_typed_again_from_the_standards() {
    // ISO 4017 M8: s 13, k 5.3, e min 14.38
    let d = dimensions("ISO 4017", "M8").unwrap();
    assert_eq!((d.s, d.k, d.e), (Some(13.0), Some(5.3), Some(14.38)));
    // ISO 4032 M10: s 16, m 8.4
    let d = dimensions("iso4032", "M10").unwrap();
    assert_eq!((d.s, d.m), (Some(16.0), Some(8.4)));
    // ISO 4035 M10: m 5
    assert_eq!(dimensions("iso4035", "M10").unwrap().m, Some(5.0));
    // ISO 7089 M6: 6.4, 12, 1.6
    let d = dimensions("iso7089", "m6").unwrap();
    assert_eq!((d.d1, d.d2, d.h), (Some(6.4), Some(12.0), Some(1.6)));
    // ISO 4762 M6: dk 10, k 6, s 5, t 3
    let d = dimensions("iso4762", "M6").unwrap();
    assert_eq!(
        (d.dk, d.k, d.s, d.t),
        (Some(10.0), Some(6.0), Some(5.0), Some(3.0))
    );
    // ISO 10642 M8: dk 17.92, k 4.96, s 5
    let d = dimensions("iso10642", "M8").unwrap();
    assert_eq!((d.dk, d.k, d.s), (Some(17.92), Some(4.96), Some(5.0)));
    // M30 hex head bolt: s 46, k 18.7
    let d = dimensions("iso4014", "M30").unwrap();
    assert_eq!((d.s, d.k), (Some(46.0), Some(18.7)));
    // the named values, in order, only those that are set
    let names: Vec<&str> = dimensions("iso7089", "M6")
        .unwrap()
        .named()
        .iter()
        .map(|p| p.0)
        .collect();
    assert_eq!(names, ["d", "pitch", "d1", "d2", "h"]);
}

#[test]
fn lengths_come_from_the_series_and_rise_and_a_partial_thread_bolt_is_longer_than_its_thread() {
    let series = [
        2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0,
        50.0, 55.0, 60.0, 65.0, 70.0, 80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0,
        180.0, 200.0, 220.0, 240.0, 260.0, 280.0, 300.0, 320.0, 340.0, 360.0, 380.0, 400.0, 420.0,
        440.0, 460.0, 480.0, 500.0,
    ];
    let rod = [
        50.0, 100.0, 150.0, 200.0, 250.0, 300.0, 500.0, 1000.0, 2000.0, 3000.0,
    ];
    for k in kinds() {
        for size in sizes(k.id) {
            let l = lengths(k.id, &size);
            if !has_length(k.id) {
                assert!(l.is_empty(), "{} {size}", k.id);
                continue;
            }
            // ISO 4014 M1.6 and M2 come in two lengths only
            assert!(l.len() >= 2, "{} {size}: {l:?}", k.id);
            assert!(l.windows(2).all(|w| w[0] < w[1]));
            let from = if k.id == "din976-1" {
                &rod[..]
            } else {
                &series[..]
            };
            assert!(l.iter().all(|x| from.contains(x)), "{} {size}: {l:?}", k.id);
            if k.id == "din976-1" {
                // threaded rod is sold in metres
                continue;
            }
            let d = dimensions(k.id, &size).unwrap().d;
            // the shortest leaves a shank under the head at least half as long as the bolt is
            // wide (a countersunk head is inside the length: ISO 10642 M10 is 12 long with a head
            // 6.2 high), and the longest is no more than 25 times as long as it is wide
            let head_inside = if k.id == "iso10642" {
                dimensions(k.id, &size).unwrap().k.unwrap()
            } else {
                0.0
            };
            assert!(
                l[0] - head_inside >= 0.5 * d && *l.last().unwrap() <= 25.0 * d,
                "{} {size}: {l:?}",
                k.id
            );
            if k.id == "iso4014" {
                // every length leaves a plain shank under the head: longer than b
                for x in &l {
                    let b = fasteners::thread_length(k.id, &size, *x).unwrap();
                    assert!(b < *x, "{size} x {x}: b {b}");
                }
            }
        }
    }
    // the full thread bolts go from 2d (M8: 16) to 10d
    let m8 = lengths("iso4017", "M8");
    assert_eq!((m8[0], *m8.last().unwrap()), (16.0, 80.0));
    assert!(lengths("iso4017", "M7").is_empty());
    assert!(lengths("iso4032", "M8").is_empty());
}

#[test]
fn the_thread_of_a_bolt_is_as_long_as_its_standard_says() {
    // ISO 4014: b = 2d + 6 to 125 long, 2d + 12 to 200, 2d + 25 over
    assert_eq!(fasteners::thread_length("iso4014", "M8", 60.0), Some(22.0));
    assert_eq!(fasteners::thread_length("iso4014", "M8", 125.0), Some(22.0));
    assert_eq!(
        fasteners::thread_length("iso4014", "M20", 150.0),
        Some(52.0)
    );
    assert_eq!(
        fasteners::thread_length("iso4014", "M20", 200.0),
        Some(52.0)
    );
    assert_eq!(
        fasteners::thread_length("iso4014", "M24", 240.0),
        Some(73.0)
    );
    // ISO 4762: 2d + 12, the whole length of a short screw
    assert_eq!(fasteners::thread_length("iso4762", "M6", 60.0), Some(24.0));
    assert_eq!(fasteners::thread_length("iso4762", "M6", 20.0), Some(20.0));
    // full threads
    assert_eq!(fasteners::thread_length("iso4017", "M8", 30.0), Some(30.0));
    assert_eq!(fasteners::thread_length("iso10642", "M8", 30.0), Some(30.0));
    // nuts and washers have none
    assert_eq!(fasteners::thread_length("iso4032", "M8", 30.0), None);
    assert_eq!(fasteners::thread_length("iso4017", "M7", 30.0), None);
}
