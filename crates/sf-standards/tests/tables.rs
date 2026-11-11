#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tables and the thread formulas. The formulas are the public ones (ISO 68-1), written out
//! here again and not taken from the crate; the tables are checked for what must hold of any right
//! table (sizes rise, a finer thread has a smaller pitch, a looser fit is looser, a head is wider
//! than the hole for the bolt). A row copied wrongly from a standard cannot be found this way: a
//! person compares the tables with the documents (the release checklist).

use std::collections::HashSet;

use sf_standards::{Family, Fit, Head, Thread, clearance_hole, head_recess};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 * b.abs().max(1.0)
}

#[test]
fn a_thread_is_found_by_its_name_whatever_the_case_and_spaces_and_names_are_not_repeated() {
    let m6 = Thread::find("M6").unwrap();
    assert_eq!((m6.major, m6.pitch, m6.tap_drill), (6.0, 1.0, 5.0));
    assert_eq!(Thread::find(" m 6 "), Some(m6));
    assert_eq!(Thread::find("M8x1").unwrap().pitch, 1.0);
    assert_eq!(Thread::find("M8").unwrap().pitch, 1.25);
    let u = Thread::find("1/4-20 unc").unwrap();
    assert!(near(u.major, 6.35) && near(u.pitch, 1.27), "{u:?}");
    assert!(near(Thread::find("G1/2").unwrap().pitch, 25.4 / 14.0));
    assert_eq!(Thread::find("Tr16x4").unwrap().major, 16.0);
    assert!(Thread::find("M7").is_none() && Thread::find("").is_none());
    let all = Thread::all();
    let names: HashSet<&str> = all.iter().map(|t| t.designation.as_str()).collect();
    assert_eq!(names.len(), all.len(), "a designation is there twice");
    for f in [
        Family::MetricCoarse,
        Family::MetricFine,
        Family::Unc,
        Family::Unf,
        Family::PipeG,
        Family::Npt,
        Family::Trapezoidal,
    ] {
        assert!(!Thread::of(f).is_empty(), "{f:?} has no rows");
        assert!(!f.label().is_empty());
    }
}

#[test]
fn the_metric_basic_profile_follows_the_formulas_of_the_standard() {
    // M10: H = sqrt(3)/2 P, D1 = d - 1.0825 P, d2 = d - 0.6495 P
    let t = Thread::find("M10").unwrap();
    let h = 3f64.sqrt() / 2.0 * 1.5;
    assert!(near(t.sharp_height(), h));
    assert!(
        near(t.minor_internal(), 10.0 - 1.0825 * 1.5)
            || (t.minor_internal() - (10.0 - 1.0825 * 1.5)).abs() < 1e-3
    );
    assert!((t.pitch_diameter() - (10.0 - 0.6495 * 1.5)).abs() < 1e-3);
    let p = t.profile();
    // the crest flat is P/8, the root flat P/4, and the ridge stands 5H/8 high
    assert!(near(p.w_out, 1.5 / 8.0));
    assert!(near(p.w_in, 1.5 - 1.5 / 4.0));
    assert!(near(p.r_out - p.r_in, 5.0 * h / 8.0));
}

#[test]
fn the_flanks_of_every_profile_lean_the_angle_of_the_thread() {
    for t in Thread::all() {
        let p = t.profile();
        let rise = p.r_out - p.r_in;
        assert!(rise > 0.0, "{}", t.designation);
        assert!(p.w_in > p.w_out && p.w_out > 0.0, "{}", t.designation);
        assert!(
            p.w_in < t.pitch,
            "{}: the ridge must leave room for the groove",
            t.designation
        );
        let lean = (p.w_in - p.w_out) / 2.0 / rise;
        let want = t.half_angle_deg().to_radians().tan();
        // trapezoidal and pipe threads are modelled with flats, so their flanks come from the
        // widths; the metric and unified ones from the standard's own flats
        assert!(
            (lean - want).abs() < 0.02,
            "{}: flank leans {lean}, the angle gives {want}",
            t.designation
        );
        assert!(
            t.minor_internal() < t.major && t.tap_drill < t.major,
            "{}",
            t.designation
        );
        assert!(
            t.pitch_diameter() < t.major && t.pitch_diameter() > t.minor_internal(),
            "{}",
            t.designation
        );
    }
}

#[test]
fn tables_rise_in_size_a_finer_pitch_is_finer_and_a_tap_drill_leaves_the_wall_a_thread_needs() {
    let coarse = Thread::of(Family::MetricCoarse);
    for w in coarse.windows(2) {
        assert!(
            w[1].major > w[0].major && w[1].pitch >= w[0].pitch,
            "{:?}",
            w
        );
    }
    for f in Thread::of(Family::MetricFine) {
        let c = Thread::find(&format!("M{}", f.major)).unwrap();
        assert!(
            f.pitch < c.pitch,
            "{} is not finer than {}",
            f.designation,
            c.designation
        );
    }
    for t in Thread::all() {
        // the drill is between the minor diameter of the nut and the pitch diameter, and near
        // the rule of thumb d - P (the pipe and trapezoidal threads are their own)
        // (a tapered thread has no one diameter to drill for: it is drilled for the middle)
        if t.family == Family::Npt {
            assert!(
                t.tap_drill < t.major && t.tap_drill > 0.6 * t.major,
                "{}",
                t.designation
            );
        } else {
            assert!(
                t.tap_drill > t.minor_internal() - 0.5 * t.pitch,
                "{}",
                t.designation
            );
            assert!(t.tap_drill < t.pitch_diameter() + 0.2, "{}", t.designation);
        }
        if matches!(t.family, Family::MetricCoarse | Family::MetricFine) {
            assert!(
                (t.tap_drill - (t.major - t.pitch)).abs() <= 0.1 * t.pitch + 0.11,
                "{}: {}",
                t.designation,
                t.tap_drill
            );
        }
    }
}

#[test]
fn a_looser_fit_is_looser_and_every_hole_is_wider_than_its_bolt() {
    for t in Thread::of(Family::MetricCoarse) {
        let (c, m, l) = (
            clearance_hole(t.major, Fit::Close),
            clearance_hole(t.major, Fit::Medium),
            clearance_hole(t.major, Fit::Coarse),
        );
        assert!(
            c > t.major && m >= c && l >= m,
            "{}: {c} {m} {l}",
            t.designation
        );
        assert!(l - t.major < 0.2 * t.major + 1.0, "{}", t.designation);
    }
    // the values most often drilled
    assert_eq!(clearance_hole(6.0, Fit::Medium), 6.6);
    assert_eq!(clearance_hole(8.0, Fit::Close), 8.4);
    assert_eq!(clearance_hole(10.0, Fit::Coarse), 12.0);
    // a size between rows takes the next row up; a size past the table the last
    assert_eq!(clearance_hole(6.35, Fit::Medium), 9.0);
    assert_eq!(clearance_hole(100.0, Fit::Medium), 70.0);
}

#[test]
fn a_recess_for_a_screw_head_is_wider_than_the_head_and_the_hole_and_deep_enough() {
    for t in Thread::of(Family::MetricCoarse) {
        if let Some((dia, depth, angle)) = head_recess(Head::SocketCap, t.major) {
            assert_eq!(angle, 0.0);
            assert!(
                dia > clearance_hole(t.major, Fit::Medium),
                "{}",
                t.designation
            );
            // the head is as high as the screw is thick (ISO 4762: k = d), the recess a little deeper
            assert!(
                depth >= t.major && depth <= t.major * 1.3,
                "{}: {depth}",
                t.designation
            );
            assert!(
                dia > 1.5 * t.major && dia < 2.2 * t.major,
                "{}: {dia}",
                t.designation
            );
        }
        if let Some((dia, depth, angle)) = head_recess(Head::Countersunk, t.major) {
            assert_eq!((depth, angle), (0.0, 90.0));
            assert!(
                dia > clearance_hole(t.major, Fit::Medium),
                "{}",
                t.designation
            );
            assert!(
                dia > 1.9 * t.major && dia < 2.4 * t.major,
                "{}: {dia}",
                t.designation
            );
        }
    }
    assert_eq!(head_recess(Head::SocketCap, 6.0), Some((11.0, 6.5, 0.0)));
    assert!(head_recess(Head::SocketCap, 7.0).is_none());
    assert!(head_recess(Head::Countersunk, 1.0).is_none());
}
