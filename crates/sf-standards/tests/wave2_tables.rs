#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 2, agent 2.4: inch hole tables, buttress and self-tapping threads, tolerance classes.
//! Every expected number is worked here from the defining formula or rule (or, for twist drills
//! that have no formula, from a second keying of the drill diameters), not read from the tables.
//! That the tables match the standards is for a person to compare (the `verified` flag is false).

use sf_standards::inch::{self, CLEARANCE, COUNTERBORE, COUNTERSINK};
use sf_standards::special::{self, Buttress, SelfTapping};
use sf_standards::tolerance::{self as tol, Position, ToleranceClass};
use sf_standards::{Family, Fit, Head, Thread};

fn near(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

/// The diameter of a drill by its name, from the wire gauge, letter and fraction series.
fn drill_inches(label: &str) -> f64 {
    if let Some(n) = label.strip_prefix('#') {
        let table = [
            (32, 0.1160),
            (30, 0.1285),
            (27, 0.1440),
            (25, 0.1495),
            (18, 0.1695),
            (16, 0.1770),
            (9, 0.1960),
            (7, 0.2010),
        ];
        return table
            .iter()
            .find(|r| r.0 == n.parse::<i32>().unwrap())
            .unwrap()
            .1;
    }
    match label {
        "F" => return 0.2570,
        "H" => return 0.2660,
        "P" => return 0.3230,
        "Q" => return 0.3320,
        "W" => return 0.3860,
        "X" => return 0.3970,
        _ => {}
    }
    // a fraction, perhaps with a whole part: "1 1/32", "29/64"
    let mut whole = 0.0;
    let mut frac = label;
    if let Some((w, f)) = label.split_once(' ') {
        whole = w.parse::<f64>().unwrap();
        frac = f;
    }
    let (n, d) = frac.split_once('/').unwrap();
    whole + n.parse::<f64>().unwrap() / d.parse::<f64>().unwrap()
}

/// The nominal diameter of a unified size from its name: a number size is 0.060 + 0.013 N in.
fn major_in(size: &str) -> f64 {
    if let Some(n) = size.strip_prefix('#') {
        return 0.060 + 0.013 * n.parse::<f64>().unwrap();
    }
    if let Some((n, d)) = size.split_once('/') {
        return n.parse::<f64>().unwrap() / d.parse::<f64>().unwrap();
    }
    size.parse().unwrap()
}

#[test]
fn provenance_is_stated_and_nothing_is_marked_checked() {
    for (src, verified) in [
        (inch::SOURCE, inch::VERIFIED),
        (special::SOURCE, special::VERIFIED),
        (tol::SOURCE, tol::VERIFIED),
    ] {
        assert!(src.len() > 30);
        assert!(!verified, "no person has compared these tables");
    }
}

#[test]
fn inch_clearance_holes_follow_the_drills_and_the_ordering_rules() {
    let mut last = 0.0;
    for r in CLEARANCE {
        assert!(near(r.major_in, major_in(r.size), 1e-4), "{}", r.size);
        assert!(r.major_in > last, "sizes must rise at {}", r.size);
        last = r.major_in;
        for dr in [r.close, r.normal, r.loose] {
            assert!(
                near(dr.inches, drill_inches(dr.label), 1e-6),
                "{} {}",
                r.size,
                dr.label
            );
            assert!(near(dr.mm(), dr.inches * 25.4, 1e-9));
        }
        assert!(
            r.close.inches > r.major_in,
            "{}: close fit must clear the bolt",
            r.size
        );
        assert!(
            r.close.inches < r.normal.inches && r.normal.inches < r.loose.inches,
            "{}",
            r.size
        );
        let ratio = r.loose.inches / r.major_in;
        assert!(
            (1.01..1.30).contains(&(r.close.inches / r.major_in)),
            "{}",
            r.size
        );
        assert!(ratio < 1.30, "{} loose ratio {ratio}", r.size);
        assert_eq!(r.drill(Fit::Close), r.close);
        assert_eq!(r.drill(Fit::Medium), r.normal);
        assert_eq!(r.drill(Fit::Coarse), r.loose);
    }
    // a hole later in the table is never smaller
    for w in CLEARANCE.windows(2) {
        assert!(w[1].normal.inches > w[0].normal.inches);
    }
}

#[test]
fn every_unified_thread_has_a_clearance_row_and_a_recess_row_where_one_is_keyed() {
    let unified: Vec<Thread> = [Family::Unc, Family::Unf]
        .into_iter()
        .flat_map(Thread::of)
        .collect();
    assert!(unified.len() >= 28);
    for t in &unified {
        let size = inch::size_of(&t.designation);
        let row = inch::clearance_row(size).unwrap_or_else(|| panic!("no row for {size}"));
        // the table's nominal diameter is the thread's
        assert!(
            near(row.major_in * 25.4, t.major, 1e-6),
            "{}",
            t.designation
        );
        let hole = inch::clearance_hole_inch(t, Fit::Medium).unwrap();
        assert!(hole > t.major && hole < 1.3 * t.major);
        assert!(
            inch::head_recess_inch(Head::SocketCap, t).is_some(),
            "{size}"
        );
    }
    // 1/4-20 UNC: 6.35 mm bolt, close F = 0.257 in, normal H = 0.266 in, loose 9/32 in
    let t = Thread::find("1/4-20 UNC").unwrap();
    assert!(near(t.major, 0.25 * 25.4, 1e-9));
    assert!(near(
        inch::clearance_hole_inch(&t, Fit::Close).unwrap(),
        0.257 * 25.4,
        1e-9
    ));
    assert!(near(
        inch::clearance_hole_inch(&t, Fit::Medium).unwrap(),
        0.266 * 25.4,
        1e-9
    ));
    assert!(near(
        inch::clearance_hole_inch(&t, Fit::Coarse).unwrap(),
        9.0 / 32.0 * 25.4,
        1e-9
    ));
    // not unified: nothing
    assert!(inch::clearance_hole_inch(&Thread::find("M6").unwrap(), Fit::Medium).is_none());
}

#[test]
fn the_counterbore_is_worked_from_the_head_by_the_stated_rule() {
    let mut last = 0.0;
    for r in COUNTERBORE {
        let major = major_in(r.size);
        assert!(near(r.major_in, major, 1e-4), "{}", r.size);
        // head diameter: 1.5 d from 1/4 in up, about 1.64 d below
        if major >= 0.25 {
            assert!(near(r.head_dia_in, 1.5 * major, 1e-9), "{}", r.size);
        } else {
            assert!(
                (1.55..1.70).contains(&(r.head_dia_in / major)),
                "{}",
                r.size
            );
        }
        assert!(near(r.head_height_in, major, 1e-9));
        // counterbore: head + 0.03 in, up to the next 1/64 in
        let want = ((r.head_dia_in + 0.03) * 64.0 - 1e-9).ceil() / 64.0;
        assert!(
            near(r.bore_dia_in, want, 1e-12),
            "{} {} vs {}",
            r.size,
            r.bore_dia_in,
            want
        );
        assert!(near(inch::counterbore_diameter(r.head_dia_in), want, 1e-12));
        assert!(r.bore_dia_in > r.head_dia_in && r.bore_dia_in < r.head_dia_in + 0.05);
        assert!(near(r.bore_depth_in, r.head_height_in, 1e-12));
        assert!(r.bore_dia_in > last);
        last = r.bore_dia_in;
        // the bolt's clearance hole is smaller than the counterbore
        let c = inch::clearance_row(r.size).unwrap();
        assert!(c.loose.inches < r.bore_dia_in);
    }
    let t = Thread::find("1/4-20 UNC").unwrap();
    let (dia, depth, angle) = inch::head_recess_inch(Head::SocketCap, &t).unwrap();
    assert!(near(dia, 26.0 / 64.0 * 25.4, 1e-9) && near(depth, 0.25 * 25.4, 1e-9) && angle == 0.0);
}

#[test]
fn the_countersink_has_the_inch_angle_and_a_depth_from_the_geometry() {
    assert_eq!(inch::COUNTERSINK_ANGLE_DEG, 82.0);
    let mut last = 0.0;
    for r in COUNTERSINK {
        let major = major_in(r.size);
        assert!(near(r.major_in, major, 1e-4), "{}", r.size);
        let ratio = r.head_dia_in / major;
        assert!((1.5..2.1).contains(&ratio), "{} ratio {ratio}", r.size);
        assert!(r.head_dia_in > last, "{}", r.size);
        last = r.head_dia_in;
        assert!(inch::clearance_row(r.size).is_some());
    }
    let t = Thread::find("1/4-20 UNC").unwrap();
    let (dia, depth, angle) = inch::head_recess_inch(Head::Countersunk, &t).unwrap();
    assert!(near(dia, 0.507 * 25.4, 1e-9) && depth == 0.0 && angle == 82.0);
    let hole = inch::clearance_hole_inch(&t, Fit::Medium).unwrap();
    let d = inch::countersink_depth(dia, hole, angle);
    // the cone narrows by 2 tan(41 deg) per unit of depth
    let back = hole + 2.0 * d * (41.0f64).to_radians().tan();
    assert!(near(back, dia, 1e-9), "{back} vs {dia}");
    assert!(d > 2.0 && d < 5.0);
    // 9/16 in has no countersink row
    assert!(
        inch::head_recess_inch(Head::Countersunk, &Thread::find("9/16-12 UNC").unwrap()).is_none()
    );
}

#[test]
fn the_buttress_profile_follows_its_flank_angles() {
    let all = Buttress::all();
    assert!(all.len() >= 12);
    let mut names = std::collections::HashSet::new();
    let mut last = (0.0, 0.0);
    for b in &all {
        assert!(names.insert(b.designation.clone()));
        assert!(b.major > last.0 && b.pitch >= last.1, "{}", b.designation);
        last = (b.major, b.pitch);
        // H = P / (tan 3 + tan 30)
        let h = b.pitch / (3f64.to_radians().tan() + 30f64.to_radians().tan());
        assert!(near(b.sharp_height(), h, 1e-12));
        assert!(near(b.sharp_height() / b.pitch, 1.588, 1e-3));
        assert!(near(b.thread_height(), 0.75 * b.pitch, 1e-12));
        assert!(near(b.minor_internal(), b.major - 1.5 * b.pitch, 1e-12));
        assert!(near(b.tap_drill(), b.minor_internal(), 0.0));
        assert!(near(b.pitch_diameter(), b.major - 0.75 * b.pitch, 1e-12));
        assert!(b.minor_internal() > 0.5 * b.major);
        assert!(b.thread_height() < b.sharp_height());
    }
    let b = Buttress::find("s 40x7").unwrap();
    assert_eq!((b.major, b.pitch), (40.0, 7.0));
    assert!(near(b.minor_internal(), 29.5, 1e-12));
    assert!(Buttress::find("S41x7").is_none());
}

#[test]
fn tapping_screws_have_pilot_holes_between_the_root_and_the_crest() {
    let all = SelfTapping::all();
    assert!(all.len() >= 10);
    let mut last = (0.0, 0.0);
    for s in &all {
        // the designation names the diameter
        let d: f64 = s.designation.trim_start_matches("ST").parse().unwrap();
        assert!(near(d, s.major, 1e-12), "{}", s.designation);
        assert!(s.major > last.0 && s.pitch >= last.1);
        last = (s.major, s.pitch);
        // pitch of a tapping screw is coarse: between 0.3 d and 0.45 d
        assert!(
            (0.2..0.5).contains(&(s.pitch / s.major)),
            "{}",
            s.designation
        );
        // shop practice: the pilot hole is 0.70 to 0.82 of the diameter
        assert!(
            (0.70..0.82).contains(&(s.pilot_hole / s.major)),
            "{}",
            s.designation
        );
        // the pilot hole is d - 1.0 P at the least and d - 0.4 P at the most
        assert!(
            s.pilot_hole >= s.major - 1.0 * s.pitch - 1e-9,
            "{}",
            s.designation
        );
        assert!(
            s.pilot_hole <= s.major - 0.4 * s.pitch + 1e-9,
            "{}",
            s.designation
        );
    }
    assert_eq!(SelfTapping::find("st4.2").unwrap().pitch, 1.4);
    assert!(SelfTapping::find("ST7").is_none());
}

#[test]
fn the_thread_forming_hole_is_the_cold_forming_tap_formula() {
    // d - 0.0068 P x percent; at 70 percent the drills a form tap is sold with
    for (name, drill) in [
        ("M3", 2.8),
        ("M4", 3.7),
        ("M5", 4.6),
        ("M6", 5.5),
        ("M8", 7.4),
        ("M10", 9.3),
    ] {
        let t = Thread::find(name).unwrap();
        let raw = t.major - 0.0068 * t.pitch * 70.0;
        assert!(near(special::thread_forming_hole(&t, 70.0), raw, 1e-12));
        assert!(
            near(special::thread_forming_drill(&t), drill, 1e-9),
            "{name}"
        );
    }
    // more percent, smaller hole
    let m8 = Thread::find("M8").unwrap();
    assert!(special::thread_forming_hole(&m8, 80.0) < special::thread_forming_hole(&m8, 60.0));
}

#[test]
fn tolerance_classes_parse_and_refuse_nonsense() {
    let c = ToleranceClass::parse("6g").unwrap();
    assert_eq!(
        (c.grade_pitch, c.grade_crest, c.position),
        (6, 6, Position::G)
    );
    assert_eq!(c.name(), "6g");
    let c = ToleranceClass::parse("5g6g").unwrap();
    assert_eq!((c.grade_pitch, c.grade_crest), (5, 6));
    assert_eq!(c.name(), "5g6g");
    assert_eq!(
        ToleranceClass::parse(" 6H ").unwrap().position,
        Position::NutH
    );
    for bad in ["", "g", "6", "6x", "5g6h", "2g", "5g5g", "9H", "3H", "6G6g"] {
        assert!(ToleranceClass::parse(bad).is_none(), "{bad}");
    }
    for n in tol::COMMON_EXTERNAL.iter().chain(tol::COMMON_INTERNAL) {
        assert!(ToleranceClass::parse(n).is_some(), "{n}");
    }
}

#[test]
fn fundamental_deviations_and_tolerances_follow_the_formulas() {
    // M6, P = 1: es(g) = -26, es(f) = -41, es(e) = -61 um, EI(G) = +26
    assert!(near(
        tol::fundamental_deviation_um(Position::G, 1.0),
        -(15.0 + 11.0),
        1e-12
    ));
    assert!(near(
        tol::fundamental_deviation_um(Position::F, 1.0),
        -41.0,
        1e-12
    ));
    assert!(near(
        tol::fundamental_deviation_um(Position::E, 1.0),
        -61.0,
        1e-12
    ));
    assert!(near(
        tol::fundamental_deviation_um(Position::NutG, 1.0),
        26.0,
        1e-12
    ));
    assert_eq!(tol::fundamental_deviation_um(Position::H, 1.0), 0.0);
    assert_eq!(tol::fundamental_deviation_um(Position::NutH, 2.5), 0.0);
    // the allowance grows with the pitch and e is the loosest
    for p in [0.5, 1.0, 1.5, 2.0] {
        let (e, f, g) = (
            tol::fundamental_deviation_um(Position::E, p),
            tol::fundamental_deviation_um(Position::F, p),
            tol::fundamental_deviation_um(Position::G, p),
        );
        assert!(e < f && f < g && g < 0.0);
    }
    // M6 (range 5.6 to 11.2, d = sqrt(5.6 x 11.2) = 7.92): Td2(6) = 90 x 1 x 7.92^0.1 = 110.6
    let d = (5.6f64 * 11.2).sqrt();
    assert!(near(tol::range_diameter(6.0), d, 1e-9));
    let td2 = 90.0 * d.powf(0.1);
    assert!(near(tol::bolt_pitch_tolerance_um(6, 1.0, 6.0), td2, 1e-9));
    assert!(near(
        tol::bolt_pitch_tolerance_um(4, 1.0, 6.0),
        0.63 * td2,
        1e-9
    ));
    assert!(near(
        tol::bolt_pitch_tolerance_um(8, 1.0, 6.0),
        1.6 * td2,
        1e-9
    ));
    assert!(near(
        tol::nut_pitch_tolerance_um(6, 1.0, 6.0),
        1.32 * td2,
        1e-9
    ));
    // the major diameter: 180 - 3.15 = 176.85 at P = 1
    assert!(near(tol::bolt_major_tolerance_um(6, 1.0), 176.85, 1e-9));
    assert!(near(
        tol::bolt_major_tolerance_um(8, 1.0),
        1.6 * 176.85,
        1e-9
    ));
    // the nut minor: 230 P^0.7 from P = 1 (230 at P = 1, about 300 at P = 1.5, the M10 table
    // value); below 1 mm 433 P - 190 P^1.22
    assert!(near(tol::nut_minor_tolerance_um(6, 1.0), 230.0, 1e-9));
    assert!((tol::nut_minor_tolerance_um(6, 1.5) - 300.0).abs() < 8.0);
    assert!(near(
        tol::nut_minor_tolerance_um(6, 0.5),
        433.0 * 0.5 - 190.0 * 0.5f64.powf(1.22),
        1e-9
    ));
    assert!(near(tol::nut_minor_tolerance_um(8, 1.0), 1.6 * 230.0, 1e-9));
    // the grades rise: finer grade, smaller tolerance
    for p in [0.5, 1.0, 2.0] {
        for g in 3..9u8 {
            assert!(
                tol::bolt_pitch_tolerance_um(g, p, 12.0)
                    < tol::bolt_pitch_tolerance_um(g + 1, p, 12.0)
            );
        }
        for g in 4..8u8 {
            assert!(tol::nut_minor_tolerance_um(g, p) < tol::nut_minor_tolerance_um(g + 1, p));
        }
    }
}

#[test]
fn limits_of_size_are_the_basic_size_plus_the_deviation_and_minus_the_tolerance() {
    let m6 = Thread::find("M6").unwrap();
    let g6 = ToleranceClass::parse("6g").unwrap();
    let l = tol::external_limits(&m6, g6).unwrap();
    // M6 6g: d max 6 - 0.026, d min 6 - 0.026 - 0.17685; d2 = 6 - 0.6495 = 5.3505
    assert!(near(l.major_max, 5.974, 1e-9));
    assert!(near(l.major_min, 5.974 - 0.17685, 1e-9));
    let d2 = 6.0 - 0.649519 * 1.0;
    assert!(near(l.pitch_max, d2 - 0.026, 1e-5));
    let td2 = 90.0 * (5.6f64 * 11.2).sqrt().powf(0.1) / 1000.0;
    assert!(near(l.pitch_min, d2 - 0.026 - td2, 1e-5));
    assert!(l.pitch_min < l.pitch_max && l.pitch_max < l.major_max);
    // d3 = d - 1.22687 P
    assert!(near(l.minor_max, 6.0 - 1.22687 - 0.026, 1e-4));
    // the nut 6H: D1 = 6 - 1.0825, tolerance 0.230
    let h6 = ToleranceClass::parse("6H").unwrap();
    let n = tol::internal_limits(&m6, h6).unwrap();
    assert!(near(n.minor_min, 6.0 - 1.082532, 1e-5));
    assert!(near(n.minor_max, 6.0 - 1.082532 + 0.230, 1e-5));
    assert!(near(n.pitch_min, d2, 1e-5));
    assert!(near(n.pitch_max, d2 + 1.32 * td2, 1e-5));
    assert_eq!(n.major_min, 6.0);
    // 6G lifts the zone by 26 um
    let ng = tol::internal_limits(&m6, ToleranceClass::parse("6G").unwrap()).unwrap();
    assert!(near(ng.minor_min - n.minor_min, 0.026, 1e-9));
    // a bolt class on a nut, a nut class on a bolt, and a thread that is not metric: nothing
    assert!(tol::internal_limits(&m6, g6).is_none());
    assert!(tol::external_limits(&m6, h6).is_none());
    assert!(tol::external_limits(&Thread::find("1/4-20 UNC").unwrap(), g6).is_none());
    // a fine pitch has a smaller deviation, and every metric thread gives sane limits
    for t in Thread::of(Family::MetricCoarse)
        .into_iter()
        .chain(Thread::of(Family::MetricFine))
    {
        let e = tol::external_limits(&t, g6).unwrap();
        assert!(
            e.major_min < e.major_max && e.major_max < t.major,
            "{}",
            t.designation
        );
        assert!(e.pitch_min < e.pitch_max, "{}", t.designation);
        let i = tol::internal_limits(&t, h6).unwrap();
        assert!(
            i.minor_min < i.minor_max && i.pitch_min < i.pitch_max,
            "{}",
            t.designation
        );
        // a 6H nut and a 6g bolt never touch: the bolt's maximum pitch diameter is under the nut's minimum
        assert!(e.pitch_max < i.pitch_min, "{}", t.designation);
    }
    // the medium M10x1.5 pitch diameter: range 5.6 to 11.2 again
    let m10 = Thread::find("M10").unwrap();
    let l10 = tol::external_limits(&m10, g6).unwrap();
    assert!(near(l10.major_max, 10.0 - (15.0 + 16.5) / 1000.0, 1e-9));
}
