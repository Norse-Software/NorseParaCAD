#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tables of pins, bearings, retaining rings, keys, O-rings and profiles. What is checked is
//! what must hold of any right table (sizes rise, a bearing's bore follows its number, the shaft
//! ranges of keys join up, a ring's free diameter lies beyond its groove), that the size names
//! say the same as the values, the areas of the beam and angle sections against the areas the
//! tables publish (a column not used here, so a value typed wrongly shows), and a few rows typed
//! again from the standards. A row copied wrongly that still looks right cannot be found this
//! way: a person compares the tables with the documents (the release checklist).

use std::collections::HashSet;

use sf_standards::parts::{
    self, GROUPS, Lengths, designation, dimensions, free_length, has_length, kind, kinds, lengths,
    rows, sizes,
};

#[test]
fn every_kind_has_a_unique_id_a_standard_and_a_group_and_is_found_by_either_name() {
    let all = kinds();
    // 14 of P0, the two slotted spring pins of P2 and the nine kinds of wave 3
    assert_eq!(all.len(), 25);
    let ids: HashSet<&str> = all.iter().map(|k| k.id).collect();
    assert_eq!(ids.len(), all.len());
    for k in all {
        assert!(GROUPS.contains(&k.group), "{k:?}");
        assert!(
            ["ISO ", "DIN ", "EN "]
                .iter()
                .any(|p| k.standard.starts_with(p)),
            "{k:?}"
        );
        assert_eq!(kind(k.id), Some(k));
        assert_eq!(kind(&k.id.to_uppercase()), Some(k));
        assert!(!k.name.is_empty());
        assert!(!rows(k.id).is_empty(), "{}", k.id);
    }
    // every group has a kind
    for g in GROUPS {
        assert!(all.iter().any(|k| k.group == g), "{g}");
    }
    assert_eq!(kind("ISO 15").unwrap().id, "iso15");
    assert_eq!(kind("din 6885-1").unwrap().id, "din6885");
    assert_eq!(kind("Iso_2338").unwrap().id, "iso2338");
    // a standard two kinds share finds the first
    assert_eq!(kind("EN 10219-2").unwrap().id, "rhs");
    assert!(kind("ISO 9999").is_none() && kind("").is_none() && kind("  ").is_none());
    assert!(has_length("iso2338") && has_length("din6885") && has_length("ipe"));
    assert!(!has_length("iso15") && !has_length("din471") && !has_length("iso3601"));
    assert!(!has_length("nothing"));
    assert!(free_length("ipe") && free_length("rhs") && !free_length("iso2338"));
    assert!(!free_length("iso15") && !free_length("nothing"));
    assert!(sizes("nothing").is_empty() && lengths("nothing", "6").is_empty());
}

#[test]
fn sizes_are_unique_found_whatever_the_case_and_spaces_and_their_values_are_positive() {
    for k in kinds() {
        let list = sizes(k.id);
        let set: HashSet<&String> = list.iter().collect();
        assert_eq!(set.len(), list.len(), "{} repeats a size", k.id);
        for s in &list {
            let row = dimensions(k.id, s).unwrap();
            assert_eq!(row.size, s);
            assert!(row.values.iter().all(|v| v.1 > 0.0), "{} {s}", k.id);
            assert_eq!(dimensions(k.id, &s.to_uppercase()), Some(row.clone()));
            assert_eq!(dimensions(k.id, &format!(" {s} ")), Some(row));
            assert!(designation(k.id, s).unwrap().contains(s.as_str()));
        }
    }
    assert!(dimensions("din6885", " 8 X 7 ").is_some());
    assert!(dimensions("iso15", "6213").is_none());
    assert!(dimensions("nothing", "6204").is_none());
    assert!(designation("iso15", "7204").is_none());
}

#[test]
fn a_bearing_bore_follows_its_number_and_the_heavier_series_are_bigger() {
    for s in sizes("iso15") {
        let r = dimensions("iso15", &s).unwrap();
        let (d, od, b) = (
            r.get("d").unwrap(),
            r.get("D").unwrap(),
            r.get("B").unwrap(),
        );
        // the bore code: 00 10, 01 12, 02 15, 03 17, from 04 on five times the number
        let code: u32 = s[2..].parse().unwrap();
        let bore = match code {
            0 => 10.0,
            1 => 12.0,
            2 => 15.0,
            3 => 17.0,
            c => 5.0 * f64::from(c),
        };
        assert_eq!(d, bore, "{s}");
        assert!(od > d && b < od - d, "{s}");
        // the next series up (60, 62, 63) has the same bore, a bigger outside and is wider
        let up = match &s[..2] {
            "60" => Some(format!("62{}", &s[2..])),
            "62" => Some(format!("63{}", &s[2..])),
            _ => None,
        };
        if let Some(u) = up {
            let q = dimensions("iso15", &u).unwrap();
            assert_eq!(q.get("d"), Some(d));
            assert!(
                q.get("D").unwrap() > od && q.get("B").unwrap() > b,
                "{s} {u}"
            );
        }
    }
    assert_eq!(sizes("iso15").len(), 39);
    // rows typed again: 6204 20 x 47 x 14, 6000 10 x 26 x 8, 6312 60 x 130 x 31
    for (s, d, od, b) in [
        ("6204", 20.0, 47.0, 14.0),
        ("6000", 10.0, 26.0, 8.0),
        ("6312", 60.0, 130.0, 31.0),
        ("6010", 50.0, 80.0, 16.0),
    ] {
        let r = dimensions("iso15", s).unwrap();
        assert_eq!(
            (r.get("d"), r.get("D"), r.get("B")),
            (Some(d), Some(od), Some(b))
        );
    }
    assert_eq!(designation("iso15", "6204").unwrap(), "ISO 15 6204");
    assert!(lengths("iso15", "6204").is_empty());
}

#[test]
fn pins_come_in_the_lengths_of_their_series_and_rise() {
    let series = [
        2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0,
        30.0, 32.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 85.0, 90.0, 95.0,
        100.0, 120.0, 140.0, 160.0, 180.0, 200.0,
    ];
    for id in ["iso2338", "iso8734", "iso2339"] {
        assert_eq!(kind(id).unwrap().lengths, Lengths::Series);
        let mut last = 0.0;
        for s in sizes(id) {
            let r = dimensions(id, &s).unwrap();
            let d = r.get("d").unwrap();
            assert_eq!(s.parse::<f64>().unwrap(), d, "{id} {s}");
            assert!(d > last);
            last = d;
            let l = lengths(id, &s);
            assert!(l.len() >= 3, "{id} {s}: {l:?}");
            assert!(l.windows(2).all(|w| w[0] < w[1]));
            assert!(l.iter().all(|x| series.contains(x)), "{id} {s}: {l:?}");
            assert_eq!(l[0], r.get("l_min").unwrap(), "{id} {s}");
            assert_eq!(*l.last().unwrap(), r.get("l_max").unwrap(), "{id} {s}");
            // at least as long as the pin is thick, at most 20 times
            assert!(
                l[0] >= d && *l.last().unwrap() <= 20.0 * d,
                "{id} {s}: {l:?}"
            );
        }
    }
    // ISO 2338 6 m6: 12 to 60; ISO 8734 6: 14 to 60; ISO 2339 6: 22 to 90
    let l = lengths("iso2338", "6");
    assert_eq!((l[0], *l.last().unwrap()), (12.0, 60.0));
    assert_eq!(l[..4], [12.0, 14.0, 16.0, 18.0]);
    assert_eq!(lengths("iso8734", "6")[0], 14.0);
    assert_eq!(*lengths("iso2339", "6").last().unwrap(), 90.0);
    assert_eq!(designation("iso2338", "6").unwrap(), "ISO 2338 6 m6");
    assert_eq!(designation("iso8734", "6").unwrap(), "ISO 8734 6");
    assert_eq!(parts::TAPER, 50.0);
}

#[test]
fn a_retaining_ring_lies_beyond_its_groove_when_free() {
    for id in ["din471", "din472"] {
        let mut last = (0.0, 0.0);
        for s in sizes(id) {
            let r = dimensions(id, &s).unwrap();
            let g = |n: &str| r.get(n).unwrap();
            let (d1, th, d3, b, d2) = (g("d1"), g("s"), g("d3"), g("b"), g("d2"));
            assert_eq!(s.parse::<f64>().unwrap(), d1);
            if id == "din471" {
                // a shaft ring is sprung open onto the groove: free it is smaller than the groove
                assert!(d3 < d2 && d2 < d1, "{id} {s}");
            } else {
                assert!(d3 > d2 && d2 > d1, "{id} {s}");
            }
            // the groove is shallow: under a tenth of the diameter
            assert!((d1 - d2).abs() < 0.1 * d1, "{id} {s}");
            // (the smallest rings of P2 are a little wider: DIN 471 3 is 0.8 wide)
            assert!(b > 0.0 && b < 0.3 * d1 && th < b, "{id} {s}");
            assert!(d1 > last.0 && th >= last.1, "{id} {s}");
            last = (d1, th);
        }
    }
    let r = dimensions("din471", "20").unwrap();
    assert_eq!((r.get("s"), r.get("d3")), (Some(1.2), Some(18.5)));
    let r = dimensions("din472", "30").unwrap();
    assert_eq!((r.get("s"), r.get("d3")), (Some(1.2), Some(32.1)));
    assert_eq!(designation("din471", "20").unwrap(), "DIN 471 20x1.2");
    assert_eq!(designation("din472", "40").unwrap(), "DIN 472 40x1.75");
}

#[test]
fn keys_cover_the_shafts_without_a_gap_and_come_in_their_lengths() {
    let series = [
        6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 28.0, 32.0, 36.0, 40.0, 45.0,
        50.0, 56.0, 63.0, 70.0, 80.0, 90.0, 100.0, 110.0, 125.0, 140.0, 160.0, 180.0, 200.0, 220.0,
        250.0,
    ];
    let mut shaft = 6.0;
    let mut last_b = 0.0;
    for s in sizes("din6885") {
        let r = dimensions("din6885", &s).unwrap();
        let g = |n: &str| r.get(n).unwrap();
        let (b, h) = (g("b"), g("h"));
        assert_eq!(s, format!("{b}x{h}"));
        assert!(h <= b && b > last_b, "{s}");
        last_b = b;
        // each key takes over the shafts where the last one stopped
        assert_eq!(g("shaft_from"), shaft, "{s}");
        assert!(g("shaft_to") > g("shaft_from"));
        shaft = g("shaft_to");
        let l = lengths("din6885", &s);
        assert!(l.iter().all(|x| series.contains(x)), "{s}: {l:?}");
        assert_eq!(l[0], g("l_min"));
        assert_eq!(*l.last().unwrap(), g("l_max"));
        // a form A key is longer than it is wide, its ends being half circles
        assert!(l[0] > b, "{s}");
    }
    assert_eq!(shaft, 85.0);
    let r = dimensions("din6885", "8x7").unwrap();
    assert_eq!(
        (r.get("shaft_from"), r.get("shaft_to")),
        (Some(22.0), Some(30.0))
    );
    assert_eq!(designation("din6885", "8x7").unwrap(), "DIN 6885-1 A 8x7");
}

#[test]
fn o_rings_are_named_by_their_sizes_and_rise_in_each_cross_section() {
    let mut last: Vec<(f64, f64)> = Vec::new();
    for s in sizes("iso3601") {
        let r = dimensions("iso3601", &s).unwrap();
        let (d1, d2) = (r.get("d1").unwrap(), r.get("d2").unwrap());
        assert_eq!(s, format!("{d1}x{d2}"));
        assert!([1.78, 2.62, 3.53, 5.33].contains(&d2), "{s}");
        if let Some(p) = last.iter().find(|p| p.1 == d2) {
            assert!(d1 > p.0, "{s}");
        }
        last.retain(|p| p.1 != d2);
        last.push((d1, d2));
        assert!(d1 > 2.0 * d2, "{s}");
    }
    assert_eq!(sizes("iso3601").len(), 37);
}

/// The numbers a size is written with: `60x40x4` is 60, 40 and 4.
fn numbers(size: &str) -> Vec<f64> {
    size.split('x').map(|n| n.parse().unwrap()).collect()
}

#[test]
fn profile_sizes_say_what_their_values_are_and_the_sections_have_the_published_areas() {
    for s in sizes("rhs") {
        let r = dimensions("rhs", &s).unwrap();
        let n = numbers(&s);
        assert_eq!(
            n,
            [
                r.get("h").unwrap(),
                r.get("b").unwrap(),
                r.get("t").unwrap()
            ]
        );
        assert!(n[0] >= n[1] && n[2] < n[1] / 4.0, "{s}");
    }
    for s in sizes("chs") {
        let r = dimensions("chs", &s).unwrap();
        assert_eq!(numbers(&s), [r.get("D").unwrap(), r.get("t").unwrap()]);
    }
    for s in sizes("en10058") {
        let r = dimensions("en10058", &s).unwrap();
        assert_eq!(numbers(&s), [r.get("b").unwrap(), r.get("t").unwrap()]);
    }
    // equal angles: the area of two legs less the corner counted twice, against the areas the
    // standard publishes (cm^2), which include the root and toe radii left out here
    let angle_areas = [
        ("20x20x3", 1.12),
        ("25x25x3", 1.42),
        ("30x30x3", 1.74),
        ("40x40x4", 3.08),
        ("50x50x5", 4.80),
        ("60x60x6", 6.91),
        ("70x70x7", 9.40),
        ("80x80x8", 12.3),
        ("100x100x10", 19.2),
    ];
    assert_eq!(sizes("en10056").len(), angle_areas.len());
    for (s, published) in angle_areas {
        let r = dimensions("en10056", s).unwrap();
        let (a, t) = (r.get("a").unwrap(), r.get("t").unwrap());
        assert_eq!(numbers(s), [a, a, t]);
        let area = (2.0 * a * t - t * t) / 100.0;
        assert!((area - published).abs() < 0.02 * published, "{s}: {area}");
    }
    // IPE: flanges and web, with the four root radii r (each adds r^2 (1 - pi / 4)), against the
    // published areas
    let ipe_areas = [
        ("80", 7.64),
        ("100", 10.3),
        ("120", 13.2),
        ("140", 16.4),
        ("160", 20.1),
        ("180", 23.9),
        ("200", 28.5),
    ];
    assert_eq!(sizes("ipe").len(), ipe_areas.len());
    for (s, published) in ipe_areas {
        let r = dimensions("ipe", s).unwrap();
        let g = |n: &str| r.get(n).unwrap();
        assert_eq!(s.parse::<f64>().unwrap(), g("h"));
        let sharp = 2.0 * g("b") * g("tf") + (g("h") - 2.0 * g("tf")) * g("tw");
        let area = (sharp + 4.0 * g("r") * g("r") * (1.0 - std::f64::consts::PI / 4.0)) / 100.0;
        assert!(
            (area - published).abs() < 0.005 * published,
            "IPE {s}: {area}"
        );
    }
    // UPN: parallel flanges as thick as t (the mean of the tapered flange), against the published
    // areas (the radii nearly cancel)
    let upn_areas = [
        ("80", 11.0),
        ("100", 13.5),
        ("120", 17.0),
        ("140", 20.4),
        ("160", 24.0),
    ];
    assert_eq!(sizes("upn").len(), upn_areas.len());
    for (s, published) in upn_areas {
        let r = dimensions("upn", s).unwrap();
        let g = |n: &str| r.get(n).unwrap();
        assert_eq!(s.parse::<f64>().unwrap(), g("h"));
        let area = (2.0 * g("b") * g("tf") + (g("h") - 2.0 * g("tf")) * g("tw")) / 100.0;
        assert!(
            (area - published).abs() < 0.01 * published,
            "UPN {s}: {area}"
        );
    }
    // profiles are cut to any length; the lengths are suggestions
    let l = lengths("ipe", "100");
    assert!(l.contains(&1000.0) && l.contains(&6000.0));
    assert!(lengths("ipe", "90").is_empty());
    assert_eq!(designation("ipe", "100").unwrap(), "IPE 100");
    assert_eq!(designation("upn", "80").unwrap(), "UPN 80");
    assert_eq!(designation("rhs", "60x40x4").unwrap(), "EN 10219-2 60x40x4");
    assert_eq!(parts::MAX_FREE_LENGTH, 12000.0);
}
