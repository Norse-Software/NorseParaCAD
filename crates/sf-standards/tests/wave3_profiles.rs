#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 3, agent 3.5: the profile tables with radii (HEA, HEB, rolled angles, bars), the roller
//! bearings, the shaft seals and the metric O-rings. The expected numbers are worked here from the
//! textbook formulas (area of a section with its root radii) and from the other tables (the same
//! diameter series has the same d, D and B in ISO 15), not read from the tables under test. The
//! published areas below were typed from memory by the makers and are themselves unchecked: a
//! person must compare them (and the tables) with the standards. All rows stay `unverified`.

use std::f64::consts::PI;

use sf_standards::parts::{dimensions, kind, rows, sizes};

fn g(kind_id: &str, size: &str, name: &str) -> f64 {
    dimensions(kind_id, size)
        .unwrap_or_else(|| panic!("{kind_id} {size}"))
        .get(name)
        .unwrap_or_else(|| panic!("{kind_id} {size} {name}"))
}

/// Area of an I or H section with its four root radii, in cm^2.
fn beam_area(id: &str, s: &str) -> f64 {
    let (h, b, tw, tf, r) = (
        g(id, s, "h"),
        g(id, s, "b"),
        g(id, s, "tw"),
        g(id, s, "tf"),
        g(id, s, "r"),
    );
    (2.0 * b * tf + (h - 2.0 * tf) * tw + (4.0 - PI) * r * r) / 100.0
}

#[test]
fn h_beams_have_the_published_areas_with_their_root_radii() {
    // cm^2 as the tables of the standard print them (typed from memory, unchecked)
    let hea = [
        ("100", 21.2),
        ("120", 25.3),
        ("140", 31.4),
        ("160", 38.8),
        ("180", 45.3),
        ("200", 53.8),
        ("220", 64.3),
        ("240", 76.8),
        ("260", 86.8),
        ("280", 97.3),
        ("300", 112.5),
    ];
    let heb = [
        ("100", 26.0),
        ("120", 34.0),
        ("140", 43.0),
        ("160", 54.3),
        ("180", 65.3),
        ("200", 78.1),
        ("220", 91.0),
        ("240", 106.0),
        ("260", 118.4),
        ("280", 131.4),
        ("300", 149.1),
    ];
    for (id, list) in [("hea", &hea), ("heb", &heb)] {
        assert_eq!(sizes(id).len(), list.len());
        for (s, published) in list.iter() {
            let a = beam_area(id, s);
            assert!(
                (a - published).abs() < 0.006 * published,
                "{id} {s}: {a} against {published}"
            );
        }
    }
    // the same formula holds for the older IPE rows, which already carry r
    assert!((beam_area("ipe", "200") - 28.5).abs() < 0.15);
    // without the root radii the area would be off by (4 - pi) r^2 / 100 cm^2: the radius matters
    // (HEA 300: 6.3 cm^2 of 112.5)
    assert!(((4.0 - PI) * 27.0 * 27.0 / 100.0 - 6.26_f64).abs() < 0.02);
}

#[test]
fn a_beam_has_room_for_its_radii() {
    for id in ["hea", "heb", "ipe"] {
        for row in rows(id) {
            let g = |n: &str| row.get(n).unwrap();
            // the root radius fits between the flange tip and the web, and in the web's height
            assert!(g("r") <= (g("b") - g("tw")) / 2.0, "{id} {}", row.size);
            assert!(g("h") - 2.0 * g("tf") > 2.0 * g("r"), "{id} {}", row.size);
            assert!(g("tw") < g("tf"), "{id} {}", row.size);
        }
    }
    // an HEB is the same height and width as its number, an HEA a little lower
    for s in sizes("heb") {
        assert_eq!(g("heb", &s, "h"), s.parse::<f64>().unwrap());
        assert_eq!(g("heb", &s, "b"), s.parse::<f64>().unwrap());
        assert!(g("hea", &s, "h") <= g("heb", &s, "h"), "{s}");
        assert!(g("hea", &s, "tf") <= g("heb", &s, "tf"), "{s}");
        assert!(g("hea", &s, "tw") <= g("heb", &s, "tw"), "{s}");
    }
}

#[test]
fn rolled_angles_have_the_published_areas_with_root_and_toe_radii() {
    // cm^2 (typed from memory, unchecked)
    let published = [
        ("20x20x3", 1.12),
        ("25x25x3", 1.42),
        ("30x30x3", 1.74),
        ("40x40x4", 3.08),
        ("50x50x5", 4.80),
        ("60x60x6", 6.91),
        ("80x80x8", 12.3),
        ("100x100x10", 19.2),
    ];
    for (s, p) in published {
        let (a, t) = (g("angle_rolled", s, "a"), g("angle_rolled", s, "t"));
        let (r1, r2) = (g("angle_rolled", s, "r1"), g("angle_rolled", s, "r2"));
        // t (2 a - t) + (1 - pi/4) (r1^2 - 2 r2^2)
        let area = (t * (2.0 * a - t) + (1.0 - PI / 4.0) * (r1 * r1 - 2.0 * r2 * r2)) / 100.0;
        assert!((area - p).abs() < 0.01 * p, "{s}: {area} against {p}");
        // the sharp-cornered kind has the same legs
        assert_eq!(g("en10056", s, "a"), a);
        assert_eq!(g("en10056", s, "t"), t);
    }
    for row in rows("angle_rolled") {
        let g = |n: &str| row.get(n).unwrap();
        assert_eq!(row.size, format!("{0}x{0}x{1}", g("a"), g("t")));
        assert!(g("r1") >= g("t") && g("r2") < g("r1"), "{}", row.size);
        // the toe radius must fit inside the leg's thickness
        assert!(g("r2") <= g("t") * 1.01, "{}", row.size);
    }
}

#[test]
fn bars_are_named_by_their_size_and_rise() {
    for (id, col) in [("en10060", "d"), ("en10059", "a")] {
        let mut last = 0.0;
        for row in rows(id) {
            let v = row.get(col).unwrap();
            assert_eq!(row.size, format!("{v}"));
            assert!(v > last, "{id} {}", row.size);
            last = v;
        }
    }
}

#[test]
fn roller_bearings_share_the_boundary_dimensions_of_the_ball_bearings_of_their_series() {
    // ISO 15 gives one boundary plan: NU2xx has the d, D and B of 62xx, NU3xx those of 63xx
    assert_eq!(sizes("iso15_nu").len(), 13);
    for row in rows("iso15_nu") {
        let ball = format!("6{}", &row.size[2..]);
        for n in ["d", "D", "B"] {
            assert_eq!(
                row.get(n).unwrap(),
                g("iso15", &ball, n),
                "{} against {ball} {n}",
                row.size
            );
        }
    }
    // tapered: 302xx has the bore and outside of 62xx (30204 is 20 x 47), 303xx those of 63xx;
    // the total width T lies above the ball bearing's B and rises with the bore in a series
    assert_eq!(sizes("iso355").len(), 13);
    for row in rows("iso355") {
        let series = &row.size[..3];
        let ball = format!(
            "6{}{}",
            if series == "302" { "2" } else { "3" },
            &row.size[3..]
        );
        assert_eq!(row.get("d"), Some(g("iso15", &ball, "d")), "{}", row.size);
        assert_eq!(row.get("D"), Some(g("iso15", &ball, "D")), "{}", row.size);
        let t = row.get("T").unwrap();
        assert!(
            t > g("iso15", &ball, "B") && t < g("iso15", &ball, "B") + 3.0,
            "{}",
            row.size
        );
        // the bore code: 04 is 20 mm, five times the number from there
        let code: f64 = row.size[3..].parse().unwrap();
        assert_eq!(row.get("d").unwrap(), 5.0 * code, "{}", row.size);
    }
    assert!(kind("iso15_nu").is_some() && kind("iso355").is_some());
    // the standard's name finds the older kind first
    assert_eq!(kind("ISO 15").unwrap().id, "iso15");
}

#[test]
fn shaft_seals_and_metric_o_rings_have_sizes_that_say_their_values() {
    for row in rows("iso6194") {
        let (d1, d2, b) = (
            row.get("d1").unwrap(),
            row.get("d2").unwrap(),
            row.get("b").unwrap(),
        );
        assert_eq!(row.size, format!("{d1}x{d2}x{b}"));
        // the wall between shaft and outside is at least 4.5 mm and the seal is 7 or 8 wide
        assert!(d2 - d1 >= 9.0, "{}", row.size);
        assert!(b == 7.0 || b == 8.0, "{}", row.size);
        // up to 35 mm shafts take 7, from 40 mm 8 (the table of preferred sizes)
        assert_eq!(b, if d1 <= 35.0 { 7.0 } else { 8.0 }, "{}", row.size);
    }
    assert_eq!(sizes("iso6194").len(), 20);
    let mut last: Vec<(f64, f64)> = Vec::new();
    for s in sizes("iso3601_metric") {
        let r = dimensions("iso3601_metric", &s).unwrap();
        let (d1, d2) = (r.get("d1").unwrap(), r.get("d2").unwrap());
        assert_eq!(s, format!("{d1}x{d2}"));
        assert!([2.0, 3.0, 4.0, 5.0].contains(&d2), "{s}");
        // the cord must close round a hole: d1 > 2 d2, and none is more than 20 cords across
        assert!(d1 > 2.0 * d2 && d1 <= 20.0 * d2, "{s}");
        if let Some(p) = last.iter().find(|p| p.1 == d2) {
            assert!(d1 > p.0, "{s}");
        }
        last.retain(|p| p.1 != d2);
        last.push((d1, d2));
    }
    assert_eq!(sizes("iso3601_metric").len(), 79);
}
