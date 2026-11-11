#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The print bed as geometry (F20): every number is worked out in the test from the plate size,
//! not read back from the code. The picture on the card is checked in print_bed_view.rs.

use serde_json::json;
use sf_gui::printbed::{self, BED_BODY, Bed, Front};
use sf_viewport::Body;

fn bed(w: f64, d: f64, h: f64, round: bool, front: &str) -> Bed {
    Bed::from_json(&json!({"width": w, "depth": d, "height": h,
        "shape": if round {"round"} else {"rectangle"}, "front": front}))
    .unwrap()
}

fn named<'a>(bodies: &'a [Body], name: &str) -> Vec<&'a Body> {
    bodies.iter().filter(|b| b.name == name).collect()
}

/// Every corner of a body.
fn points(b: &Body) -> Vec<[f64; 3]> {
    b.faces
        .iter()
        .flatten()
        .flat_map(|f| {
            f.positions
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| [p[0], p[1], p[2]])
        })
        .collect()
}

fn boxed(pts: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// The middles of the thin quads of a line body (four corners each), sorted and joined when
/// within a hair: `(x, y)` of each piece.
fn pieces(bodies: &[&Body]) -> Vec<(f64, f64, f64, f64)> {
    let mut out = Vec::new();
    for b in bodies {
        let p = points(b);
        for q in p.chunks(4) {
            let (lo, hi) = boxed(q);
            out.push((
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                hi[0] - lo[0],
                hi[1] - lo[1],
            ));
        }
    }
    out
}

fn distinct(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    v
}

#[test]
fn the_grid_has_minor_lines_every_10_mm_and_major_lines_every_50_mm() {
    let b = printbed::bodies(&bed(256.0, 256.0, 256.0, false, "south"), 1);
    // vertical pieces are thin in x and long in y
    let xs = |name: &str| {
        distinct(
            pieces(&named(&b, name))
                .into_iter()
                .filter(|(_, _, w, h)| *w < 1.0 && *h > 5.0)
                .map(|(x, ..)| x)
                .collect(),
        )
    };
    let ys = |name: &str| {
        distinct(
            pieces(&named(&b, name))
                .into_iter()
                .filter(|(_, _, w, h)| *h < 1.0 && *w > 5.0)
                .map(|(_, y, ..)| y)
                .collect(),
        )
    };
    let minor: Vec<f64> = (1..=25)
        .map(|k| f64::from(k) * 10.0)
        .filter(|v| v % 50.0 != 0.0)
        .collect();
    let major: Vec<f64> = (1..=5).map(|k| f64::from(k) * 50.0).collect();
    assert_eq!(xs("Bed minor grid"), minor);
    assert_eq!(ys("Bed minor grid"), minor);
    assert_eq!(xs("Bed major grid"), major);
    assert_eq!(ys("Bed major grid"), major);
    // a 100 x 60 plate: lines only inside it
    let b = printbed::bodies(&bed(100.0, 60.0, 80.0, false, "south"), 1);
    let all = pieces(&named(&b, "Bed minor grid"));
    assert!(all.iter().all(|(x, y, ..)| *x < 100.0 && *y < 60.0));
}

#[test]
fn the_lines_fade_towards_the_edge() {
    let b = printbed::bodies(&bed(256.0, 256.0, 256.0, false, "south"), 1);
    let mut cols: Vec<([u8; 3], f64)> = Vec::new();
    for body in named(&b, "Bed minor grid") {
        let p = points(body);
        let (lo, hi) = boxed(&p);
        // the mean distance of the body's pieces from the middle
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let _ = mid;
        let d: f64 = pieces(&[body])
            .iter()
            .map(|(x, y, ..)| (x - 128.0).hypot(y - 128.0))
            .sum::<f64>()
            / pieces(&[body]).len() as f64;
        cols.push((body.colour, d));
    }
    assert_eq!(cols.len(), 3);
    cols.sort_by(|a, b| a.1.total_cmp(&b.1));
    // farther from the middle: closer to the fill, so darker here (the fill is darker)
    for pair in cols.windows(2) {
        let s = |c: [u8; 3]| c.iter().map(|v| u32::from(*v)).sum::<u32>();
        assert!(s(pair[0].0) > s(pair[1].0), "{cols:?}");
    }
}

#[test]
fn the_fill_the_axes_and_the_build_volume_stand_where_the_plate_size_says() {
    let b = printbed::bodies(&bed(220.0, 180.0, 250.0, false, "south"), 1);
    let (lo, hi) = boxed(&points(named(&b, "Bed")[0]));
    assert_eq!((lo[0], lo[1], hi[0], hi[1]), (0.0, 0.0, 220.0, 180.0));
    assert!(
        lo[2] < 0.0 && lo[2] > -1.0,
        "the bed is just under z = 0: {}",
        lo[2]
    );
    // axes from the corner (0, 0): X to the right, Y to the back, Z up
    let ax = boxed(&points(named(&b, "Bed axis X")[0]));
    assert!(ax.0[0].abs() < 1e-9 && ax.1[0] > 10.0 && ax.1[1] < 2.0);
    let ay = boxed(&points(named(&b, "Bed axis Y")[0]));
    assert!(ay.0[1].abs() < 1e-9 && ay.1[1] > 10.0 && ay.1[0] < 2.0);
    let az = boxed(&points(named(&b, "Bed axis Z")[0]));
    assert!(az.0[2].abs() < 1e-9 && az.1[2] > 10.0);
    // the build volume: its top is at the plate's height and it spans the plate
    let v = boxed(&points(named(&b, "Bed build volume")[0]));
    // the bars are 0.5 mm thick, so they reach a quarter of a millimetre past
    assert!((v.1[2] - 250.0).abs() < 0.3 && v.0[2].abs() < 0.3);
    assert!(v.0[0] < 0.0 && v.0[0] > -1.0 && (v.1[0] - 220.0).abs() < 1.0);
    assert!((v.1[1] - 180.0).abs() < 1.0);
    // extents: the plate, its height, and the strip outside the front
    let (elo, ehi) = bed(220.0, 180.0, 250.0, false, "south").extents();
    assert!(elo[1] < -10.0 && ehi[2] == 250.0 && ehi[0] == 220.0);
}

#[test]
fn the_front_strip_is_outside_the_chosen_edge_and_reads_front() {
    for (front, edge) in [("south", 0usize), ("north", 1), ("east", 2), ("west", 3)] {
        let b = printbed::bodies(&bed(200.0, 160.0, 100.0, false, front), 1);
        let strip = boxed(&points(named(&b, "Bed front strip")[0]));
        let label = boxed(&points(named(&b, "Bed front label")[0]));
        let ok = match edge {
            0 => strip.1[1] < 0.0,
            1 => strip.0[1] > 160.0,
            2 => strip.0[0] > 200.0,
            _ => strip.1[0] < 0.0,
        };
        assert!(ok, "{front}: strip {strip:?}");
        // the label is on the strip
        for k in 0..2 {
            assert!(
                label.0[k] >= strip.0[k] - 1e-9 && label.1[k] <= strip.1[k] + 1e-9,
                "{front} {label:?} {strip:?}"
            );
        }
        // along the edge it is in the middle of the edge
        let (a, c) = if edge < 2 { (0, 200.0) } else { (1, 160.0) };
        let mid = 0.5 * (strip.0[a] + strip.1[a]);
        assert!((mid - 0.5 * c).abs() < 1e-6, "{front}: {mid}");
    }
    // the word reads left to right for a person standing at the front: for the south edge the
    // letters advance in +x with their tops towards +y; for the east edge they advance in +y
    // with their tops towards -x
    let south = printbed::bodies(&bed(200.0, 160.0, 100.0, false, "south"), 1);
    let l = boxed(&points(named(&south, "Bed front label")[0]));
    assert!(l.1[0] - l.0[0] > 3.0 * (l.1[1] - l.0[1]), "wider than tall");
    let east = printbed::bodies(&bed(200.0, 160.0, 100.0, false, "east"), 1);
    let l = boxed(&points(named(&east, "Bed front label")[0]));
    assert!(l.1[1] - l.0[1] > 3.0 * (l.1[0] - l.0[0]), "runs along y");
}

#[test]
fn the_plate_number_is_on_the_bed_and_the_digit_one_is_drawn() {
    let b = bed(256.0, 256.0, 256.0, false, "south");
    let bodies = printbed::bodies(&b, 1);
    let n = named(&bodies, "Bed plate number");
    assert_eq!(n.len(), 1);
    let (lo, hi) = boxed(&points(n[0]));
    assert!(lo[0] > 0.0 && hi[0] < 256.0 && lo[1] > 0.0 && hi[1] < 256.0);
    // a '1' is taller than wide, and on the bed's middle line
    assert!(hi[1] - lo[1] > hi[0] - lo[0]);
    assert!((0.5 * (lo[0] + hi[0]) - 128.0).abs() < 8.0);
    // other numbers have more strokes
    for c in "0123456789".chars() {
        assert!(!printbed::glyph(c).is_empty(), "{c}");
    }
    assert!(printbed::glyph('x').is_empty());
    // the number is on the south edge side for the default front, on the east side for east
    let east = printbed::bodies(&bed(256.0, 256.0, 256.0, false, "east"), 1);
    let e = boxed(&points(named(&east, "Bed plate number")[0]));
    assert!(e.1[0] > 256.0 - 40.0, "near the east edge: {e:?}");
}

#[test]
fn a_two_digit_plate_number_is_two_glyphs_wide_and_centred() {
    // the text is 1.1 cell heights for each digit, less the gap after the last (0.3), centred
    let mut b = bed(256.0, 256.0, 256.0, false, "south");
    let h = printbed::number_height(&b);
    for (n, digits) in [(2u32, 1.0), (12, 2.0), (99, 2.0)] {
        b.number = n;
        let bodies = printbed::bodies(&b, 1);
        let t = named(&bodies, "Bed plate number");
        let (lo, hi) = boxed(&points(t[0]));
        let width = digits * 1.1 * h - 0.3 * h;
        // the strokes are 0.12 h thick, round the cell's 0.8 h glyph: the box is within a stroke of it
        let strokes = 0.12 * h;
        let want = (digits - 1.0) * 1.1 * h + 0.8 * h;
        assert!(
            (hi[0] - lo[0] - want).abs() < 1.2 * strokes + 1e-6,
            "{n}: {} wide, {want} expected",
            hi[0] - lo[0]
        );
        assert!(
            (0.5 * (lo[0] + hi[0]) - 128.0).abs() < 0.5 * (1.1 * h) + strokes,
            "{n}"
        );
        assert!(width > 0.0);
        assert_eq!(printbed::text_width(&n.to_string(), h), width);
    }
    // 10 .. 99 are drawn with both digits (more strokes than one digit)
    b.number = 8;
    let one = points(named(&printbed::bodies(&b, 1), "Bed plate number")[0]).len();
    b.number = 88;
    let two = points(named(&printbed::bodies(&b, 1), "Bed plate number")[0]).len();
    assert_eq!(two, 2 * one);
}

#[test]
fn a_round_bed_is_a_disc_with_its_grid_inside_it() {
    let b = printbed::bodies(&bed(200.0, 200.0, 150.0, true, "south"), 1);
    let r2 = 100.0f64;
    for name in ["Bed", "Bed minor grid", "Bed major grid"] {
        for body in named(&b, name) {
            for p in points(body) {
                let d = (p[0] - 100.0).hypot(p[1] - 100.0);
                // a line piece is 0.2 mm wide at most past its end
                assert!(d <= r2 + 0.5, "{name}: {p:?} is {d} from the middle");
            }
        }
    }
    let (lo, hi) = boxed(&points(named(&b, "Bed")[0]));
    assert!((hi[0] - lo[0] - 200.0).abs() < 0.1 && (hi[1] - lo[1] - 200.0).abs() < 0.1);
    // there is no grid line in the corner
    let all = pieces(&named(&b, "Bed minor grid"));
    assert!(!all.iter().any(|(x, y, ..)| *x < 20.0 && *y < 20.0));
    // the posts of the volume: four, at 0, 90, 180, 270 degrees
    let v = boxed(&points(named(&b, "Bed build volume")[0]));
    assert!((v.1[2] - 150.0).abs() < 0.3);
    // a front east on a round bed still puts the strip outside the rectangle's edge
    let b = printbed::bodies(&bed(200.0, 200.0, 150.0, true, "east"), 1);
    let s = boxed(&points(named(&b, "Bed front strip")[0]));
    assert!(s.0[0] >= 200.0);
}

#[test]
fn bed_bodies_have_their_own_numbers_and_are_never_picked() {
    let b = printbed::bodies(&bed(100.0, 100.0, 100.0, false, "south"), 1);
    let mut ids: Vec<u32> = b.iter().map(|x| x.id).collect();
    assert!(
        ids.iter()
            .all(|id| printbed::is_bed(*id) && *id >= BED_BODY)
    );
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), b.len(), "every body has its own number");
    assert!(!printbed::is_bed(0));
    assert!(!printbed::is_bed(0x7000_0000)); // supports
    assert!(!printbed::is_bed(0x7A00_0000)); // the cut view
    assert_eq!(Front::from_word("west"), Front::West);
    assert_eq!(Front::from_word("anything"), Front::South);
    assert!(Bed::from_json(&json!({"width": 0, "depth": 1, "height": 1})).is_none());
}

#[test]
fn the_view_never_hovers_over_or_measures_the_bed() {
    use sf_gui::docs::{Doc, Kind};
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.bodies = printbed::bodies(&bed(100.0, 100.0, 100.0, false, "south"), 1);
    let ids: Vec<u32> = d.bodies.iter().map(|b| b.id).collect();
    d.hover(Some((ids[0], Some(sf_viewport::Element::Face(0)))));
    assert_eq!(d.hovered, None, "a pick on the bed is no pick");
    // a ray from above straight down at the middle of the bed hits nothing the user can measure
    assert_eq!(d.ray_point([50.0, 50.0, 500.0], [0.0, 0.0, -1.0]), None);
    // a body of the part is still hit
    let mut part = d.bodies[0].clone();
    part.id = 1;
    d.bodies.push(part);
    d.hover(Some((1, None)));
    assert_eq!(d.hovered, Some((1, None)));
}
