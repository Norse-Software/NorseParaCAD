#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The toolpath, on parts whose every size is known by hand.

use std::f64::consts::PI;

use sf_cam::{
    Job, Sheet, Tool, detect_cut_face, flatten, generate, lead_edges, offset_wire, wire_area,
    wire_bbox,
};
use sf_kernel::{BoolOp, Shape, boolean, box_shape, cylinder};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

fn plate(w: f64, d: f64, holes: &[(f64, f64, f64)]) -> sf_cam::Profile {
    sf_kernel::init();
    let mut body = box_shape(w, d, 6.0, [0.0; 3], false).unwrap();
    for &(x, y, r) in holes {
        let h = cylinder(r, 50.0, [x, y, -20.0], [0.0, 0.0, 1.0]).unwrap();
        body = boolean(&body, &h, BoolOp::Cut).unwrap();
    }
    let det = detect_cut_face(&body);
    flatten(det.face.as_ref().unwrap(), det.thickness).unwrap()
}

fn job(id: i64, profile: &sf_cam::Profile, at: [f64; 2]) -> Job {
    Job {
        part_id: id,
        name: format!("part{id}"),
        profile: Some(profile.clone()),
        position: at,
        rotation: 0.0,
        mirror: false,
        sides: vec![],
    }
}

fn tool(d: f64) -> Tool {
    Tool {
        diameter: d,
        plunge: true,
        name: String::new(),
    }
}

fn sheet() -> Sheet {
    Sheet {
        width: 1500.0,
        height: 3000.0,
        thickness: 6.0,
        margin: 15.0,
    }
}

#[test]
fn the_outline_grows_by_the_tool_radius_and_a_hole_shrinks_by_it() {
    let p = plate(100.0, 60.0, &[(30.0, 30.0, 8.0)]);
    let r = generate(&[job(1, &p, [300.0, 300.0])], &tool(6.0), &sheet(), 0.0);
    assert!(r.ok(), "{:?}", r.errors);
    assert_eq!(r.passes.len(), 2);
    // the hole is cut first, then the outline that frees the part
    assert!(!r.passes[0].outer && r.passes[1].outer);
    assert_eq!((r.passes[0].order, r.passes[1].order), (1, 2));
    // the outline: 100 x 60 grown by 3 all round, corners rounded
    let outline = r.passes[1].wire.as_ref().unwrap();
    let (x0, y0, x1, y1) = wire_bbox(outline);
    assert!(
        near(x1 - x0, 106.0) && near(y1 - y0, 66.0),
        "{} {}",
        x1 - x0,
        y1 - y0
    );
    assert!(
        near(wire_area(outline), 6000.0 + 320.0 * 3.0 + PI * 9.0),
        "{}",
        wire_area(outline)
    );
    assert_eq!(r.passes[1].side, "outside");
    // the hole: radius 8 less 3 is a circle of radius 5, one edge, a circle
    let hole = r.passes[0].wire.as_ref().unwrap();
    assert!(near(wire_area(hole), PI * 25.0));
    assert_eq!(sf_cam::ordered_edges(hole).len(), 1);
    assert_eq!(r.passes[0].side, "inside");
    assert_eq!(r.cuts().len(), 2);
    assert_eq!(r.message(), "2 cut(s) ready");
    assert_eq!(r.passes[0].summary(), "Hole 16.0 mm, cut inside");
}

#[test]
fn a_tool_that_does_not_fit_in_a_hole_says_which_and_how_wide_the_hole_is() {
    let p = plate(100.0, 60.0, &[(30.0, 30.0, 4.0)]);
    for (d, fits) in [(6.0, true), (7.9, true), (8.0, false), (10.0, false)] {
        let r = generate(&[job(1, &p, [300.0, 300.0])], &tool(d), &sheet(), 0.0);
        assert_eq!(
            r.passes[0].error.is_empty(),
            fits,
            "{d}: {:?}",
            r.passes[0].error
        );
    }
    let r = generate(&[job(1, &p, [300.0, 300.0])], &tool(10.0), &sheet(), 0.0);
    assert_eq!(
        r.passes[0].error,
        "8.00 mm across is narrower than the 10 mm tool"
    );
    assert_eq!(
        r.errors[0],
        "part1: 8.00 mm across is narrower than the 10 mm tool"
    );
    assert!(!r.ok());
    assert_eq!(r.cuts().len(), 1, "the outline is still cut");
    assert!(r.message().starts_with("1 problem(s) - part1:"));
}

#[test]
fn the_side_of_a_loop_can_be_chosen_and_an_outline_cut_inside_shrinks() {
    let p = plate(100.0, 60.0, &[(30.0, 30.0, 8.0)]);
    let mut j = job(1, &p, [300.0, 300.0]);
    j.sides = vec![("outer".to_owned(), "inside".to_owned())];
    let r = generate(&[j], &tool(6.0), &sheet(), 0.0);
    let (x0, _, x1, _) = wire_bbox(r.passes[1].wire.as_ref().unwrap());
    assert!(near(x1 - x0, 94.0), "{}", x1 - x0);
    assert_eq!(r.passes[1].side, "inside");
}

#[test]
fn a_lead_is_a_straight_run_in_and_out_of_the_start_along_the_way_the_tool_sets_off() {
    let p = plate(100.0, 60.0, &[]);
    let r = generate(&[job(1, &p, [300.0, 300.0])], &tool(6.0), &sheet(), 4.0);
    let c = &r.passes[0];
    let (lin, lout) = (c.lead_in.as_ref().unwrap(), c.lead_out.as_ref().unwrap());
    assert!(near(lin.length().unwrap(), 4.0) && near(lout.length().unwrap(), 4.0));
    let (a, b) = (lin.edge_geometry().unwrap(), lout.edge_geometry().unwrap());
    // the lead in ends where the lead out begins, and that is where the outline starts
    assert!((0..3).all(|k| near(a.last[k], b.first[k])));
    let edges = c.edges();
    assert_eq!(
        edges.len(),
        2 + sf_cam::ordered_edges(c.wire.as_ref().unwrap()).len()
    );
    // no lead asked for: none
    assert!(lead_edges(c.wire.as_ref().unwrap(), 0.0).0.is_none());
    let none = generate(&[job(1, &p, [300.0, 300.0])], &tool(6.0), &sheet(), 0.0);
    assert!(none.passes[0].lead_in.is_none());
}

#[test]
fn a_part_off_the_sheet_or_in_the_clamp_margin_is_refused_with_why() {
    let p = plate(100.0, 60.0, &[]);
    let at = |x: f64, y: f64| generate(&[job(1, &p, [x, y])], &tool(6.0), &sheet(), 0.0);
    assert!(at(300.0, 300.0).ok());
    // the tool path reaches 53 from the middle: 15 + 53 = 68 is the nearest it may be
    assert!(at(68.1, 300.0).ok());
    let r = at(60.0, 300.0);
    assert_eq!(
        r.passes[0].error,
        "this part hangs over the sheet edge, or into the 15 mm clamp margin"
    );
    let r = at(300.0, 2990.0);
    assert!(r.passes[0].error.starts_with("this part hangs over"));
    let small = Sheet {
        width: 80.0,
        height: 50.0,
        thickness: 6.0,
        margin: 5.0,
    };
    let r = generate(&[job(1, &p, [40.0, 25.0])], &tool(6.0), &small, 0.0);
    assert_eq!(
        r.passes[0].error,
        "106 x 66 mm does not fit the 80 x 50 mm sheet"
    );
}

#[test]
fn two_parts_whose_paths_touch_cut_into_each_other_and_each_is_marked() {
    let p = plate(100.0, 60.0, &[]);
    let two = |gap_to_centre: f64| {
        generate(
            &[
                job(1, &p, [200.0, 200.0]),
                job(2, &p, [200.0 + gap_to_centre, 200.0]),
            ],
            &tool(6.0),
            &sheet(),
            0.0,
        )
    };
    assert!(two(112.0).ok(), "paths 106 wide, 6 clear");
    assert!(two(106.5).ok(), "a hair clear");
    let r = two(105.0);
    assert!(!r.ok());
    assert_eq!(
        r.passes[0].error,
        "part1 and part2 overlap once the tool offset is applied"
    );
    assert_eq!(r.passes[1].error, r.passes[0].error);
    assert_eq!(r.errors.len(), 2);
    // far apart in y: the boxes miss and nothing is compared
    let apart = generate(
        &[job(1, &p, [200.0, 200.0]), job(2, &p, [200.0, 400.0])],
        &tool(6.0),
        &sheet(),
        0.0,
    );
    assert!(apart.ok());
}

#[test]
fn a_part_of_the_wrong_thickness_is_a_warning_and_not_a_failure() {
    let p = plate(100.0, 60.0, &[]);
    let thick = Sheet {
        thickness: 3.0,
        ..sheet()
    };
    let r = generate(&[job(1, &p, [300.0, 300.0])], &tool(6.0), &thick, 0.0);
    assert!(r.ok());
    assert_eq!(
        r.warnings,
        vec!["part1 is 6.00 mm thick but the sheet is 3.00 mm - check the stock".to_owned()]
    );
    assert_eq!(r.message(), r.warnings[0]);
    // within a fiftieth, or a twentieth of a millimetre, it is the same stock
    assert!(
        generate(
            &[job(1, &p, [300.0, 300.0])],
            &tool(6.0),
            &Sheet {
                thickness: 6.1,
                ..sheet()
            },
            0.0
        )
        .warnings
        .is_empty()
    );
    assert!(
        generate(
            &[job(1, &p, [300.0, 300.0])],
            &tool(6.0),
            &Sheet {
                thickness: 0.0,
                ..sheet()
            },
            0.0
        )
        .warnings
        .is_empty()
    );
}

#[test]
fn nothing_to_cut_is_said_plainly() {
    let r = generate(&[], &tool(6.0), &sheet(), 0.0);
    assert!(r.ok() && r.passes.is_empty());
    assert_eq!(r.message(), "Nothing to cut yet - add a part to the sheet");
    let mut j = job(1, &plate(100.0, 60.0, &[]), [0.0; 2]);
    j.profile = None;
    assert!(generate(&[j], &tool(6.0), &sheet(), 0.0).passes.is_empty());
}

#[test]
fn an_offset_that_closes_up_or_does_not_fit_is_refused_in_words() {
    sf_kernel::init();
    let p = plate(100.0, 60.0, &[(30.0, 30.0, 4.0)]);
    let hole = &p.loops[1].wire;
    // zero is no offset at all
    assert!(offset_wire(hole, 0.0, false).is_ok());
    // inward by more than the radius there is nothing left
    let e = offset_wire(hole, 5.0, false).unwrap_err();
    assert_eq!(
        e,
        "the tool does not fit - offsetting inward by 5 mm leaves nothing to cut"
    );
    // outward is always possible
    let out = offset_wire(hole, 5.0, true).unwrap();
    assert!(near(wire_area(&out), PI * 81.0));
    let _: Option<Shape> = None;
}

#[test]
fn offsetting_by_nothing_gives_the_wire_back_either_way_and_a_thickness_is_a_stock_to_a_tolerance()
{
    sf_kernel::init();
    let p = plate(100.0, 60.0, &[]);
    let outline = &p.loops[0].wire;
    assert!(offset_wire(outline, 0.0, true).is_ok());
    assert!(offset_wire(outline, 0.0, false).is_ok());
    // 6 mm stock: a fiftieth of it (0.12) is allowed, more is a warning
    let warns = |t: f64| {
        !generate(
            &[job(1, &p, [300.0, 300.0])],
            &tool(6.0),
            &Sheet {
                thickness: t,
                ..sheet()
            },
            0.0,
        )
        .warnings
        .is_empty()
    };
    assert!(!warns(6.11));
    assert!(warns(6.14));
    assert!(warns(5.8));
    // a thin sheet has the floor of 0.05
    let thin = {
        let body = box_shape(100.0, 60.0, 1.0, [0.0; 3], false).unwrap();
        let d = detect_cut_face(&body);
        flatten(d.face.as_ref().unwrap(), d.thickness).unwrap()
    };
    let thin_warns = |t: f64| {
        !generate(
            &[job(1, &thin, [300.0, 300.0])],
            &tool(6.0),
            &Sheet {
                thickness: t,
                ..sheet()
            },
            0.0,
        )
        .warnings
        .is_empty()
    };
    assert!(!thin_warns(1.04) && thin_warns(1.06));
}

#[test]
fn parts_with_no_name_are_called_a_part_when_they_overlap() {
    let p = plate(100.0, 60.0, &[]);
    let mut a = job(1, &p, [200.0, 200.0]);
    let mut b = job(2, &p, [250.0, 220.0]);
    a.name = String::new();
    b.name = String::new();
    let r = generate(&[a, b], &tool(6.0), &sheet(), 0.0);
    assert_eq!(
        r.passes[0].error,
        "a part and another part overlap once the tool offset is applied"
    );
    // and in the list of errors a nameless part is told by what the loop is
    assert!(r.errors[0].starts_with("Outline: "), "{:?}", r.errors);
}
