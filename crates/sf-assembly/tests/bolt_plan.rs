#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The numbers of a bolted connection (`sf_assembly::bolt_plan`), without geometry: a hole given as
//! stretches along its axis, the answer worked out by hand from the sizes of the standards.

use sf_assembly::bolt_plan::{
    Bore, HoleThread, Span, Stretch, Wish, engagement_for, fitting_sizes, misfit, plan,
};

fn span(lo: f64, hi: f64) -> Span {
    Span {
        occurrence: 1,
        name: "plate:1".into(),
        lo,
        hi,
        blind_lo: false,
        blind_hi: false,
        thread: None,
        material: String::new(),
    }
}

fn wall(lo: f64, hi: f64, across: f64, span: usize) -> Stretch {
    Stretch {
        lo,
        hi,
        r_lo: across / 2.0,
        r_hi: across / 2.0,
        span,
    }
}

/// One plate from 0 to `thick` with a plain hole.
fn plate(thick: f64, across: f64) -> Bore {
    Bore {
        spans: vec![span(0.0, thick)],
        stretches: vec![wall(0.0, thick, across, 0)],
    }
}

fn kind(k: &str) -> Wish {
    Wish {
        kind: Some(k.into()),
        ..Wish::default()
    }
}

#[test]
fn the_size_is_the_one_the_hole_is_made_for() {
    // ISO 273, medium holes, and the ends of the ranges
    for (hole, size) in [
        (3.4, "M3"),
        (4.3, "M4"),
        (5.5, "M5"),
        (6.6, "M6"),
        (7.0, "M6"),
        (9.0, "M8"),
        (10.0, "M8"),
        (10.5, "M10"),
        (11.0, "M10"),
        (13.5, "M12"),
        // the medium hole of M22 and the coarse one of M20
        (24.0, "M22"),
        // as far from the medium hole of M18 as of M20: the larger
        (21.0, "M20"),
    ] {
        assert_eq!(fitting_sizes("iso4017", hole)[0], size, "{hole}");
        assert_eq!(
            plan(&plate(20.0, hole), &Wish::default())
                .unwrap()
                .bolt
                .size,
            size
        );
    }
    for none in [6.0, 7.5, 12.5] {
        assert!(fitting_sizes("iso4017", none).is_empty(), "{none}");
        let e = plan(&plate(20.0, none), &Wish::default()).unwrap_err();
        assert_eq!(e.code, "no_fitting_size");
    }
}

#[test]
fn the_length_is_the_shortest_that_leaves_two_pitches() {
    // M8: washers 1.6, nut 6.8, pitch 1.25: stack + 3.2 + 6.8 + 2.5 = stack + 12.5
    // M10: washers 2, nut 8.4, pitch 1.5: stack + 4 + 8.4 + 3 = stack + 15.4
    for (stack, hole, needed, length) in [
        (17.5, 9.0, 30.0, 30.0),
        (17.6, 9.0, 30.1, 35.0),
        (60.0, 9.0, 72.5, 80.0),
        (24.6, 11.0, 40.0, 40.0),
        (24.7, 11.0, 40.1, 45.0),
    ] {
        let p = plan(&plate(stack, hole), &Wish::default()).unwrap();
        assert!((p.needed - needed).abs() < 1e-9, "{stack}: {}", p.needed);
        assert_eq!(p.bolt.length, Some(length), "{stack}");
        assert!((p.stands_out.unwrap() - (length - needed) - p.numbers_out()).abs() < 1e-9);
    }
}

/// The least thread out of the nut, as the plan names it.
trait Out {
    fn numbers_out(&self) -> f64;
}

impl Out for sf_assembly::bolt_plan::Plan {
    fn numbers_out(&self) -> f64 {
        self.numbers
            .iter()
            .find(|n| n.what == "thread out of the nut")
            .unwrap()
            .value
    }
}

#[test]
fn a_plain_shank_may_not_reach_the_nut() {
    // ISO 4014 M6: made from 30 long with 18 of thread (2 d + 6), so 12 plain. Under the head
    // stand 1.6 + the stack + 1.6: 8.8 is just enough, 8.7 is not
    assert_eq!(
        plan(&plate(8.8, 6.6), &kind("iso4014"))
            .unwrap()
            .bolt
            .length,
        Some(30.0)
    );
    let e = plan(&plate(8.7, 6.6), &kind("iso4014")).unwrap_err();
    assert_eq!(e.code, "thread_too_short");
    // the bolt with thread to the head has no such limit
    assert_eq!(
        plan(&plate(8.7, 6.6), &Wish::default())
            .unwrap()
            .bolt
            .length,
        Some(20.0)
    );
}

#[test]
fn a_length_that_was_right_is_judged_again() {
    let p = |stack: f64| plan(&plate(stack, 6.6), &Wish::default()).unwrap();
    // 22 + 10.4 = 32.4
    assert_eq!(misfit(&p(22.0), 35.0), None);
    assert_eq!(misfit(&p(24.6), 35.0), None);
    assert_eq!(misfit(&p(24.7), 35.0).unwrap().0, "too_short");
    assert_eq!(misfit(&p(19.6), 35.0).unwrap().0, "longer_than_needed");
    assert_eq!(misfit(&p(19.7), 35.0), None);
}

#[test]
fn a_thread_bounds_the_bolt_from_below_and_above() {
    // a plate of 10 with a hole of 9 on a block with an M8 thread 12 deep, closed below
    let mut b = plate(0.0, 9.0);
    b.spans = vec![span(20.0, 30.0), span(5.0, 20.0)];
    b.spans[1].blind_lo = true;
    b.spans[1].material = "Steel".into();
    b.spans[1].thread = Some(HoleThread {
        designation: "M8".into(),
        lo: 8.0,
        hi: 20.0,
    });
    b.stretches = vec![wall(20.0, 30.0, 9.0, 0), wall(5.0, 20.0, 6.8, 1)];
    let p = plan(&b, &Wish::default()).unwrap();
    // 1.6 + 10 + 8 = 19.6 to 1.6 + 10 + 12 = 23.6
    assert!((p.needed - 19.6).abs() < 1e-9 && (p.most.unwrap() - 23.6).abs() < 1e-9);
    assert_eq!(p.bolt.length, Some(20.0));
    assert!(p.nut.is_none() && p.nut_washer.is_none());
    assert_eq!(misfit(&p, 25.0).unwrap().0, "too_long");
    // the thread decides the size
    let e = plan(
        &b,
        &Wish {
            size: Some("M6".into()),
            ..Wish::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code, "no_fitting_size");
    // a fine thread has no bolt in the catalogue
    b.spans[1].thread.as_mut().unwrap().designation = "M8x1".into();
    assert_eq!(
        plan(&b, &Wish::default()).unwrap_err().code,
        "no_fitting_size"
    );
    // a hole seen from the other end is the same hole
    b.spans[1].thread.as_mut().unwrap().designation = "M8".into();
    assert_eq!(b.turned().turned(), b);
}

#[test]
fn how_deep_a_thread_holds_goes_by_the_material() {
    for (m, k) in [
        ("Steel, Mild", 1.0),
        ("Stainless Steel 304", 1.0),
        ("Cast Iron", 1.5),
        ("Brass", 1.5),
        ("Aluminium 6061", 2.0),
        ("ABS", 2.0),
        ("Generic", 1.5),
        ("", 1.5),
    ] {
        assert_eq!(engagement_for(m).0, k, "{m}");
    }
}

#[test]
fn a_countersink_is_refused_and_a_wide_hole_gets_no_seat() {
    let mut b = plate(10.0, 6.6);
    // 14 wide at the top, 90 degrees
    b.stretches = vec![
        wall(0.0, 6.3, 6.6, 0),
        Stretch {
            lo: 6.3,
            hi: 10.0,
            r_lo: 3.3,
            r_hi: 7.0,
            span: 0,
        },
    ];
    assert_eq!(plan(&b, &Wish::default()).unwrap_err().code, "countersunk");
    // a small bolt asked for in a hole its head falls through
    let e = plan(
        &plate(10.0, 30.0),
        &Wish {
            size: Some("M6".into()),
            ..Wish::default()
        },
    )
    .unwrap_err();
    assert_eq!(e.code, "no_seat");
}
