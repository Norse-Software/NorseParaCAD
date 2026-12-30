#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Ordinary holes and cuts (`feature.add_hole`, a cut by extrude, patterns and mirrors of them) on
//! a sheet-metal part must be in its flat pattern and in the DXF, in the right place and size, or be
//! named in a warning. Every number is worked out here: the flat area is the blank less the holes
//! by formula; the place of a hole on a leg comes from the bend allowance `BA = angle (r + K t)`;
//! and with K = 0.5 the neutral line is the middle of the sheet, so the folded part's volume is
//! exactly the flat area times the thickness (Pappus), whatever is cut out beside the bends.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const T: f64 = 2.0;
const R: f64 = 3.0;

struct Bench {
    r: CommandRegistry,
    s: Session,
}

impl Bench {
    /// A 120 x 80 plate of 2 mm steel, inner radius 3.
    fn plate(k: f64) -> Bench {
        sf_kernel::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        let mut b = Bench {
            r,
            s: Session::new(),
        };
        b.ok("part.new", json!({}));
        b.ok(
            "sheetmetal.define",
            json!({"thickness": T, "radius": R, "k_factor": k, "material": "steel"}),
        );
        b.ok(
            "feature.add_sheet_base",
            json!({"points": [[0.0, 0.0], [120.0, 0.0], [120.0, 80.0], [0.0, 80.0]]}),
        );
        b
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// A flange on an edge of the plate; gives its id.
    fn flange(&mut self, edge: usize, length: f64) -> i64 {
        let v = self.ok(
            "feature.add_flange",
            json!({"edge": {"index": edge}, "length": length}),
        );
        assert_eq!(v["built"], json!(true), "{v}");
        v["feature"].as_i64().unwrap()
    }

    fn sketch(&mut self, plane: &str) -> i64 {
        self.ok("sketch.new", json!({"plane": plane}))["sketch"]
            .as_i64()
            .unwrap()
    }

    fn circles(&mut self, plane: &str, centres: &[[f64; 2]]) -> i64 {
        let sk = self.sketch(plane);
        for c in centres {
            self.ok(
                "sketch.add_circle",
                json!({"sketch": sk, "center": c, "radius": 1}),
            );
        }
        sk
    }

    /// An ordinary hole through the part; gives its id.
    fn hole(&mut self, plane: &str, centre: [f64; 2], d: f64) -> i64 {
        self.hole_with(plane, centre, json!({"diameter": d, "through": true}))
    }

    fn hole_with(&mut self, plane: &str, centre: [f64; 2], mut args: Value) -> i64 {
        let sk = self.circles(plane, &[centre]);
        args["sketch_id"] = json!(sk);
        let before = self.volume();
        let mut v = self.ok("feature.add_hole", args.clone());
        // a sketch in the plate's own bottom plane may drill away from it: turn it
        if (self.volume() - before).abs() < 1e-6 {
            let id = v["feature"].clone();
            self.ok("feature.remove", json!({"feature": id}));
            args["flip"] = json!(true);
            v = self.ok("feature.add_hole", args);
        }
        assert_eq!(v["built"], json!(true), "{v}");
        assert!(self.volume() < before - 1e-6, "the hole takes volume away");
        v["feature"].as_i64().unwrap()
    }

    /// A rectangle cut right through, both ways from its plane.
    fn slot(&mut self, plane: &str, min: [f64; 2], max: [f64; 2], reach: f64) -> i64 {
        let sk = self.sketch(plane);
        self.ok(
            "sketch.add_rectangle",
            json!({"sketch": sk, "corner1": min, "corner2": max}),
        );
        let v = self.ok(
            "feature.add_extrude",
            json!({"sketch_id": sk, "distance": reach, "extent": "symmetric", "operation": "cut"}),
        );
        assert_eq!(v["built"], json!(true), "{v}");
        v["feature"].as_i64().unwrap()
    }

    /// A circle cut both ways from its plane, `reach` in all.
    fn round_cut(&mut self, plane: &str, centre: [f64; 2], r: f64, reach: f64) -> i64 {
        let sk = self.sketch(plane);
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": centre, "radius": r}),
        );
        let v = self.ok(
            "feature.add_extrude",
            json!({"sketch_id": sk, "distance": reach, "extent": "symmetric", "operation": "cut"}),
        );
        assert_eq!(v["built"], json!(true), "{v}");
        v["feature"].as_i64().unwrap()
    }

    fn volume(&mut self) -> f64 {
        self.ok("part.measure", json!({}))["total_volume"]
            .as_f64()
            .unwrap()
    }

    fn flat(&mut self) -> Value {
        self.ok("sheetmetal.flat_pattern", json!({}))
    }

    /// The warnings of the whole answer, joined.
    fn flat_warnings(&mut self) -> Vec<String> {
        let v = self.call("sheetmetal.flat_pattern", json!({}));
        assert_eq!(v["ok"], json!(true), "{v}");
        texts(&v)
    }
}

fn texts(v: &Value) -> Vec<String> {
    v["warnings"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|w| w.as_str().map_or_else(|| w.to_string(), str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-5, "{what}: {a} is not {b}");
}

fn area(flat: &Value) -> f64 {
    flat["area"].as_f64().unwrap()
}

fn disc(d: f64) -> f64 {
    PI * d * d / 4.0
}

/// The bend allowance of 90 degrees by hand.
fn ba(k: f64) -> f64 {
    PI / 2.0 * (R + k * T)
}

/// The circles of the flat pattern as (x, y, diameter), sorted.
fn circles(flat: &Value) -> Vec<[f64; 3]> {
    let mut v: Vec<[f64; 3]> = flat["holes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| h["circle"].is_object())
        .map(|h| {
            let c = &h["circle"];
            [
                c["centre"][0].as_f64().unwrap(),
                c["centre"][1].as_f64().unwrap(),
                c["diameter"].as_f64().unwrap(),
            ]
        })
        .collect();
    v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    v
}

fn same_circles(flat: &Value, want: &[[f64; 3]]) {
    let got = circles(flat);
    assert_eq!(got.len(), want.len(), "{got:?} against {want:?}");
    for (g, w) in got.iter().zip(want) {
        for k in 0..3 {
            close(g[k], w[k], &format!("{g:?} against {w:?}"));
        }
    }
}

#[test]
fn a_plain_hole_in_the_plate_is_in_the_flat_pattern_where_it_was_drilled() {
    let mut b = Bench::plate(0.4);
    let id = b.hole("XY", [40.0, 25.0], 10.0);
    let f = b.flat();
    same_circles(&f, &[[40.0, 25.0, 10.0]]);
    close(area(&f), 120.0 * 80.0 - disc(10.0), "area");
    assert_eq!(f["holes"][0]["feature"], json!(id));
    assert_eq!(f["notes"], json!([]), "nothing to warn about");
    assert!(b.flat_warnings().is_empty());
    // the polygon is there for whoever draws it, round the same centre
    let poly = f["holes"][0]["polygon"].as_array().unwrap().clone();
    assert!(poly.len() >= 48);
    for q in &poly {
        let r = (q[0].as_f64().unwrap() - 40.0).hypot(q[1].as_f64().unwrap() - 25.0);
        close(r, 5.0, "a point of the polygon");
    }
}

#[test]
fn a_hole_in_a_leg_is_as_far_past_the_bend_allowance_as_it_is_up_the_leg() {
    for (flange_first, k) in [(true, 0.4), (false, 0.5)] {
        let mut b = Bench::plate(k);
        // in the order: the flange, then the holes; or a hole in the plate before the flange
        if !flange_first {
            b.hole("XY", [40.0, 25.0], 10.0);
        }
        let f = b.flange(1, 40.0);
        if flange_first {
            b.hole("XY", [40.0, 25.0], 10.0);
        }
        // 25 mm above the underside; the leg begins at t + r = 5, so 20 mm up the leg
        b.hole("YZ", [30.0, 25.0], 8.0);
        let flat = b.flat();
        same_circles(
            &flat,
            &[[40.0, 25.0, 10.0], [120.0 + ba(k) + 20.0, 30.0, 8.0]],
        );
        let blank = 120.0 * 80.0 + (ba(k) + 40.0) * 80.0;
        close(area(&flat), blank - disc(10.0) - disc(8.0), "area");
        let leg = flat["holes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["flange"] == json!(f));
        assert!(
            leg.is_some(),
            "the hole in the leg names its flange: {flat}"
        );
        if k == 0.5 {
            close(b.volume(), area(&flat) * T, "folded against flat");
        }
        assert!(b.flat_warnings().is_empty());
    }
}

#[test]
fn one_cut_through_both_walls_of_a_channel_is_a_hole_in_each() {
    let mut b = Bench::plate(0.5);
    b.flange(1, 40.0);
    b.flange(3, 40.0);
    b.round_cut("YZ", [30.0, 25.0], 6.0, 600.0);
    let flat = b.flat();
    let reach = ba(0.5) + 20.0;
    same_circles(&flat, &[[-reach, 30.0, 12.0], [120.0 + reach, 30.0, 12.0]]);
    close(
        area(&flat),
        80.0 * (120.0 + 2.0 * (ba(0.5) + 40.0)) - 2.0 * disc(12.0),
        "area",
    );
    close(b.volume(), area(&flat) * T, "folded against flat");
}

#[test]
fn holes_in_a_flange_bent_down_and_in_a_flange_on_a_flange_are_laid_flat() {
    // down 90 degrees on edge 0 (y = 0): the leg hangs from z = -r to z = -r - length
    let mut b = Bench::plate(0.5);
    let v = b.ok(
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 40, "direction": "down"}),
    );
    let first = v["feature"].as_i64().unwrap();
    b.hole("XZ", [50.0, -R - 15.0], 9.0);
    // on its free end another one, bent up: it stands level again, facing away from the plate
    b.ok(
        "feature.add_flange",
        json!({"parent": first, "length": 30, "direction": "up"}),
    );
    // the second leg is level: it begins at y = -(r + t + r) and its hole is 12 mm out on it
    let start = -(R + T + R);
    b.round_cut("XY", [70.0, start - 12.0], 5.0, 400.0);
    let flat = b.flat();
    let ba = ba(0.5);
    same_circles(
        &flat,
        &[
            [50.0, -(ba + 15.0), 9.0],
            [70.0, -(ba + 40.0 + ba + 12.0), 10.0],
        ],
    );
    close(b.volume(), area(&flat) * T, "folded against flat");
    assert!(b.flat_warnings().is_empty());
}

#[test]
fn patterns_and_mirrors_of_a_hole_and_a_square_cut_are_all_there() {
    let mut b = Bench::plate(0.5);
    let id = b.hole("XY", [20.0, 20.0], 6.0);
    b.ok(
        "feature.add_pattern",
        json!({"parents": [id], "count1": 3, "spacing1": 15}),
    );
    // mirrored in the plane x = 60: the first hole again at x = 100
    b.ok(
        "feature.add_workplane",
        json!({"base": "YZ", "offset": 60, "name": "Middle"}),
    );
    b.ok(
        "feature.add_mirror",
        json!({"plane": "Middle", "scope": "features", "parents": [id]}),
    );
    b.slot("XY", [30.0, 50.0], [45.0, 58.0], 100.0);
    let flat = b.flat();
    same_circles(
        &flat,
        &[
            [20.0, 20.0, 6.0],
            [35.0, 20.0, 6.0],
            [50.0, 20.0, 6.0],
            [100.0, 20.0, 6.0],
        ],
    );
    close(area(&flat), 9600.0 - 4.0 * disc(6.0) - 15.0 * 8.0, "area");
    let square = flat["holes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["circle"].is_null())
        .unwrap()
        .clone();
    let mut corners: Vec<[i64; 2]> = square["polygon"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [0, 1].map(|k| p[k].as_f64().unwrap().round() as i64))
        .collect();
    corners.sort_unstable();
    assert_eq!(corners, [[30, 50], [30, 58], [45, 50], [45, 58]]);
    assert!(b.flat_warnings().is_empty());
}

/// The first body's volume and middle of mass.
fn mass(b: &mut Bench) -> [f64; 4] {
    let m = b.ok("part.measure", json!({}))["bodies"][0].clone();
    let c = |k: usize| m["centre_of_mass"][k].as_f64().unwrap();
    [m["volume"].as_f64().unwrap(), c(0), c(1), c(2)]
}

#[test]
fn a_hole_drilled_before_a_bend_about_a_line_goes_with_the_leg_and_stays_in_the_flat_pattern() {
    let line = json!({"line": [[70.0, 0.0], [70.0, 80.0]], "angle": 90});
    let mut b = Bench::plate(0.5);
    b.hole("XY", [100.0, 30.0], 10.0);
    b.hole("XY", [20.0, 60.0], 6.0);
    let v = b.ok("feature.add_bend", line.clone());
    assert_eq!(v["built"], json!(true), "{v}");
    let flat = b.flat();
    same_circles(&flat, &[[20.0, 60.0, 6.0], [100.0, 30.0, 10.0]]);
    close(area(&flat), 9600.0 - disc(10.0) - disc(6.0), "area");
    close(
        b.volume(),
        area(&flat) * T,
        "the hole is in the folded part too",
    );
    assert!(b.flat_warnings().is_empty());

    // the same part with the bend first and the hole drilled in the leg, at the height by hand:
    // the bend zone ends half an allowance past the line, the leg begins at t + r
    let height = T + R + (100.0 - 70.0 - ba(0.5) / 2.0);
    let mut c = Bench::plate(0.5);
    c.ok("feature.add_bend", line);
    c.hole("YZ", [30.0, height], 10.0);
    c.hole("XY", [20.0, 60.0], 6.0);
    let (x, y) = (mass(&mut b), mass(&mut c));
    for k in 0..4 {
        close(x[k], y[k], "the same part built the other way round");
    }
    same_circles(&c.flat(), &[[20.0, 60.0, 6.0], [100.0, 30.0, 10.0]]);
}

#[test]
fn a_hole_drilled_where_the_bend_comes_follows_the_bend() {
    let mut b = Bench::plate(0.5);
    // across the whole bend zone (70 +- 3.14), from the plate into the leg
    b.hole("XY", [70.0, 40.0], 20.0);
    let v = b.ok(
        "feature.add_bend",
        json!({"line": [[70.0, 0.0], [70.0, 80.0]], "angle": 90}),
    );
    assert_eq!(v["built"], json!(true), "{v}");
    let flat = b.flat();
    same_circles(&flat, &[[70.0, 40.0, 20.0]]);
    close(area(&flat), 9600.0 - disc(20.0), "area");
    // the folded hole is drawn with 96 straight pieces: at most 0.08 % of the hole is missing
    let off = (b.volume() - area(&flat) * T).abs();
    assert!(off < 1e-3 * disc(20.0) * T, "off by {off}");
    assert!(b.flat_warnings().is_empty());
}

#[test]
fn a_pocket_goes_with_the_leg_and_is_named_and_one_in_the_bend_is_said_to_be_lost() {
    let line = json!({"line": [[70.0, 0.0], [70.0, 80.0]], "angle": 90});
    let mut b = Bench::plate(0.5);
    // 1 mm deep from the underside, 10 x 10
    b.slot("XY", [95.0, 30.0], [105.0, 40.0], 2.0);
    let v = b.ok("feature.add_bend", line.clone());
    assert_eq!(v["built"], json!(true), "{v}");
    close(b.volume(), 9600.0 * T - 100.0, "the pocket is on the leg");
    let flat = b.flat();
    close(area(&flat), 9600.0, "a pocket is not cut in the blank");
    let w = b.flat_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].contains("does not go right through the sheet"),
        "{w:?}"
    );

    let mut b = Bench::plate(0.5);
    b.slot("XY", [65.0, 30.0], [75.0, 40.0], 2.0);
    b.ok("feature.add_bend", line);
    let w = b.flat_warnings();
    assert!(
        w.iter().any(|t| t.contains("cannot follow the bend")),
        "{w:?}"
    );
}

#[test]
fn a_cut_across_a_bend_is_left_out_and_named_in_the_answer_and_in_the_dxf() {
    let mut b = Bench::plate(0.5);
    b.flange(1, 40.0);
    let whole = area(&b.flat());
    // straight down through the plate, the bend and the leg at the corner
    let id = b.slot("XY", [110.0, 30.0], [140.0, 40.0], 400.0);
    let answer = b.call("sheetmetal.flat_pattern", json!({}));
    let flat = &answer["result"];
    close(area(flat), whole, "nothing is guessed");
    assert_eq!(flat["holes"], json!([]));
    assert_eq!(flat["notes"][0]["feature"], json!(id));
    assert_eq!(flat["notes"][0]["kind"], json!("left_out"));
    let text = flat["notes"][0]["text"].as_str().unwrap();
    assert!(text.contains("crosses the bend of Flange"), "{text}");
    assert!(text.contains("not in the flat pattern"), "{text}");
    assert_eq!(texts(&answer), [text]);
    let dir = std::env::temp_dir().join(format!("sf-flat-ord-x-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    b.s.project_dir = Some(dir.clone());
    let dxf = b.call(
        "sheetmetal.export_dxf",
        json!({"path": "x", "overwrite": true}),
    );
    assert_eq!(dxf["ok"], json!(true), "{dxf}");
    assert_eq!(texts(&dxf), [text]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_slanted_cut_a_pocket_and_added_material_are_each_named() {
    let mut b = Bench::plate(0.5);
    // a slot 10 wide that leans 45 degrees, drawn from the front and cut 80 through in y
    let sk = b.sketch("XZ");
    b.ok(
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[40.0, -1.0], [50.0, -1.0], [54.0, 3.0], [44.0, 3.0]], "closed": true}),
    );
    b.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 60, "extent": "symmetric", "operation": "cut", "name": "Lean"}),
    );
    let flat = b.flat();
    close(area(&flat), 9600.0, "the slanted slot is left out");
    let w = b.flat_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("Lean is not square to the sheet"), "{w:?}");

    // a boss 5 high
    let mut b = Bench::plate(0.5);
    let sk = b.circles("XY", &[[60.0, 40.0]]);
    b.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 7, "operation": "join", "name": "Boss"}),
    );
    let w = b.flat_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("Boss adds material"), "{w:?}");
    close(area(&b.flat()), 9600.0, "area");
}

#[test]
fn a_countersunk_and_a_counterbored_hole_are_cut_with_the_opening_that_goes_through() {
    for kind in ["countersink", "counterbore"] {
        let mut b = Bench::plate(0.5);
        b.hole_with(
            "XY",
            [40.0, 25.0],
            json!({"diameter": 5, "through": true, "hole_type": kind, "cb_diameter": 8, "cb_depth": 1, "cs_angle": 90}),
        );
        let flat = b.flat();
        same_circles(&flat, &[[40.0, 25.0, 5.0]]);
        close(area(&flat), 9600.0 - disc(5.0), kind);
        let w = b.flat_warnings();
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].contains("only the opening that goes right through"),
            "{w:?}"
        );
        assert_eq!(flat["notes"][0]["kind"], json!("partly"));
    }
}

fn outline(flat: &Value) -> Vec<[f64; 2]> {
    flat["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
        .collect()
}

fn polygon_area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            (a[0] * b[1] - b[0] * a[1]) / 2.0
        })
        .sum::<f64>()
        .abs()
}

#[test]
fn a_cut_that_reaches_the_edge_is_a_notch_in_the_outline() {
    let mut b = Bench::plate(0.5);
    b.flange(1, 40.0);
    b.hole("XY", [20.0, 60.0], 6.0);
    b.slot("XY", [50.0, -10.0], [60.0, 15.0], 100.0);
    let flat = b.flat();
    let blank = 80.0 * (120.0 + ba(0.5) + 40.0);
    close(area(&flat), blank - 150.0 - disc(6.0), "area");
    let o = outline(&flat);
    assert_eq!(o.len(), 8, "{o:?}");
    for want in [[50.0, 0.0], [50.0, 15.0], [60.0, 15.0], [60.0, 0.0]] {
        assert!(
            o.iter()
                .any(|p| (p[0] - want[0]).hypot(p[1] - want[1]) < 1e-6),
            "{want:?} in {o:?}"
        );
    }
    close(polygon_area(&o), blank - 150.0, "the outline's own area");
    same_circles(&flat, &[[20.0, 60.0, 6.0]]);
    close(b.volume(), area(&flat) * T, "folded against flat");
    assert!(b.flat_warnings().is_empty());
}

#[test]
fn rounded_corners_of_the_plate_are_rounded_in_the_outline() {
    let mut b = Bench::plate(0.5);
    let v = b.ok(
        "feature.add_fillet",
        json!({"edges": [{"near": [0, 0, 1]}, {"near": [120, 80, 1]}], "radius": 12}),
    );
    assert_eq!(v["built"], json!(true), "{v}");
    let flat = b.flat();
    // a rounded right-angled corner loses r2 (1 - pi/4)
    close(area(&flat), 9600.0 - 2.0 * 144.0 * (1.0 - PI / 4.0), "area");
    let o = outline(&flat);
    // drawn with 24 straight pieces a quarter: r2 / 2 sin(90 / 24 degrees) each
    let quarter = 24.0 * 72.0 * (PI / 48.0).sin();
    close(
        polygon_area(&o),
        9600.0 - 2.0 * (144.0 - quarter),
        "the outline as drawn",
    );
    assert!(b.flat_warnings().is_empty(), "{:?}", b.flat_warnings());
}

#[test]
fn a_cut_right_across_leaves_two_outlines_and_says_so() {
    let mut b = Bench::plate(0.5);
    b.slot("XY", [50.0, -10.0], [60.0, 90.0], 100.0);
    let flat = b.flat();
    assert_eq!(flat["outlines"].as_array().unwrap().len(), 2, "{flat}");
    close(area(&flat), 9600.0 - 800.0, "area");
    close(flat["blank"]["width"].as_f64().unwrap(), 120.0, "width");
    let w = b.flat_warnings();
    assert!(w.iter().any(|t| t.contains("into 2 pieces")), "{w:?}");
}

#[test]
fn a_hole_that_meets_a_sheet_cut_or_another_hole_is_not_counted_twice() {
    let mut b = Bench::plate(0.5);
    b.hole("XY", [40.0, 40.0], 10.0);
    // the sheet cut's left side runs through the middle of the hole
    b.ok(
        "feature.add_sheet_cut",
        json!({"points": [[40.0, 30.0], [60.0, 30.0], [60.0, 50.0], [40.0, 50.0]]}),
    );
    // and two ordinary holes that overlap: a hole with its middle on the side of a square
    b.slot("XY", [80.0, 30.0], [100.0, 50.0], 100.0);
    b.hole("XY", [80.0, 40.0], 10.0);
    let flat = b.flat();
    close(
        area(&flat),
        9600.0 - 2.0 * (400.0 + disc(10.0) / 2.0),
        "area",
    );
    assert_eq!(flat["holes"].as_array().unwrap().len(), 2, "{flat}");
    close(b.volume(), area(&flat) * T, "folded against flat");
}

#[test]
fn the_dxf_has_a_true_circle_where_the_hole_is() {
    let mut b = Bench::plate(0.4);
    b.flange(1, 40.0);
    b.hole("YZ", [30.0, 25.0], 8.0);
    let dir = std::env::temp_dir().join(format!("sf-flat-ord-dxf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    b.s.project_dir = Some(dir.clone());
    let v = b.call(
        "sheetmetal.export_dxf",
        json!({"path": "leg", "overwrite": true}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(texts(&v).is_empty(), "{v}");
    assert_eq!(v["result"]["holes"], json!(1));
    let text = std::fs::read_to_string(dir.join("leg.dxf")).unwrap();
    let info = sf_io::readback::read_dxf(&text).unwrap();
    assert_eq!(info.count_on("CIRCLE", "CUT"), 1);
    assert_eq!(info.count_on("LWPOLYLINE", "CUT"), 1);
    // the circle's own numbers, read straight from the group codes
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let at = lines.iter().position(|l| *l == "CIRCLE").unwrap();
    let code = |c: &str| -> f64 {
        let k = (at + 1..lines.len())
            .step_by(2)
            .find(|k| lines[*k] == c)
            .unwrap();
        lines[k + 1].parse().unwrap()
    };
    close(code("10"), 120.0 + ba(0.4) + 20.0, "x");
    close(code("20"), 30.0, "y");
    close(code("40"), 4.0, "radius");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn undo_save_and_reopen_keep_the_flat_pattern_right() {
    let mut b = Bench::plate(0.5);
    b.flange(1, 40.0);
    let plain = b.flat();
    assert_eq!(plain["notes"], json!([]));
    b.hole("YZ", [30.0, 25.0], 8.0);
    let holed = b.flat();
    close(area(&holed), area(&plain) - disc(8.0), "area");
    let dir = std::env::temp_dir().join(format!("sf-flat-ord-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    b.s.project_dir = Some(dir.clone());
    b.ok("document.save", json!({"path": "tray"}));
    let mut c = Bench::plate(0.5);
    c.s.project_dir = Some(dir.clone());
    c.ok("document.open", json!({"path": "tray.sforge"}));
    let again = c.flat();
    for key in ["area", "holes", "outline", "notes"] {
        assert_eq!(again[key], holed[key], "{key}");
    }
    b.ok("session.undo", json!({}));
    let back = b.flat();
    for key in ["area", "holes", "outline", "notes"] {
        assert_eq!(back[key], plain[key], "{key}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_closed_hem_drilled_with_the_plate_has_the_hole_in_both_layers() {
    let mut b = Bench::plate(0.5);
    // 20 mm folded flat back over the plate from the edge y = 0, with no inner radius
    b.ok(
        "feature.add_hem",
        json!({"edge": {"index": 0}, "length": 20, "kind": "closed"}),
    );
    b.round_cut("XY", [60.0, 12.0], 3.0, 100.0);
    let flat = b.flat();
    // 180 degrees about r = 0 with the neutral line at t / 2; the return leg runs back over the
    // plate from y = 0, so 12 mm in on the plate is 12 mm out on the leg
    let hem_ba = PI * 0.5 * T;
    same_circles(&flat, &[[60.0, -(hem_ba + 12.0), 6.0], [60.0, 12.0, 6.0]]);
    assert!(b.flat_warnings().is_empty(), "{:?}", b.flat_warnings());
}

#[test]
fn a_feature_that_does_not_build_is_named() {
    let mut b = Bench::plate(0.5);
    let sk = b.circles("XY", &[[60.0, 40.0]]);
    let v = b.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 0, "operation": "cut", "name": "Nothing"}),
    );
    assert_eq!(v["built"], json!(false), "{v}");
    let w = b.flat_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("Nothing does not build"), "{w:?}");
}

#[test]
fn a_modelled_thread_is_cut_with_its_core_hole() {
    let mut b = Bench::plate(0.5);
    b.hole_with(
        "XY",
        [40.0, 25.0],
        json!({"standard": "M6", "purpose": "tapped", "modelled": true, "through": true}),
    );
    let flat = b.flat();
    let c = circles(&flat);
    assert_eq!(c.len(), 1, "{flat}");
    // the core of M6 is between its smallest minor diameter 4.917 and the drill 5.0 to 5.15
    assert!((4.9..5.2).contains(&c[0][2]), "{c:?}");
    close(c[0][0], 40.0, "x");
    close(c[0][1], 25.0, "y");
    assert_eq!(flat["notes"][0]["kind"], json!("partly"));
}

#[test]
fn a_hole_in_a_flange_that_rides_on_a_later_bend_goes_with_it() {
    let line = json!({"line": [[70.0, 0.0], [70.0, 80.0]], "angle": 90});
    let mut b = Bench::plate(0.5);
    b.flange(1, 40.0);
    b.hole("YZ", [30.0, 25.0], 8.0);
    let before = b.flat();
    let v = b.ok("feature.add_bend", line);
    assert_eq!(v["built"], json!(true), "{v}");
    let after = b.flat();
    same_circles(&after, &[[120.0 + ba(0.5) + 20.0, 30.0, 8.0]]);
    close(area(&after), area(&before), "the blank keeps its size");
    close(b.volume(), area(&after) * T, "folded against flat");
    assert!(b.flat_warnings().is_empty());
}

#[test]
fn suppressed_and_rolled_back_features_are_not_in_the_flat_pattern() {
    let mut b = Bench::plate(0.5);
    let hole = b.hole("XY", [40.0, 25.0], 10.0);
    b.flange(1, 40.0);
    let blank = 80.0 * (120.0 + ba(0.5) + 40.0);
    close(area(&b.flat()), blank - disc(10.0), "both");
    b.ok(
        "feature.suppress",
        json!({"feature": hole, "suppressed": true}),
    );
    close(area(&b.flat()), blank, "without the hole");
    b.ok(
        "feature.suppress",
        json!({"feature": hole, "suppressed": false}),
    );
    b.ok("part.rollback", json!({"index": 3}));
    close(
        area(&b.flat()),
        9600.0 - disc(10.0),
        "back to before the flange",
    );
}

#[test]
fn a_perforated_plate_of_a_hundred_holes_is_laid_flat_in_good_time() {
    let mut b = Bench::plate(0.5);
    let id = b.hole("XY", [10.0, 10.0], 4.0);
    b.ok(
        "feature.add_pattern",
        json!({"parents": [id], "count1": 10, "spacing1": 10, "count2": 10, "spacing2": 6}),
    );
    b.ok("part.measure", json!({}));
    let t = std::time::Instant::now();
    let flat = b.flat();
    let took = t.elapsed();
    println!("100 holes laid flat in {took:?}");
    assert_eq!(circles(&flat).len(), 100);
    close(area(&flat), 9600.0 - 100.0 * disc(4.0), "area");
    assert!(took.as_secs() < 20, "{took:?}");
}

#[test]
fn the_blank_as_a_solid_has_round_holes_and_every_piece_of_a_divided_sheet() {
    let mut b = Bench::plate(0.4);
    b.flange(1, 40.0);
    b.hole("XY", [20.0, 60.0], 6.0);
    b.hole("YZ", [30.0, 25.0], 8.0);
    let whole = b.flat();
    let solid = sf_part::flat_blank::blank_of(&whole).unwrap();
    let p = solid.properties().unwrap();
    close(p.volume, area(&whole) * T, "area by thickness");
    assert_eq!((p.solids, p.faces), (1, 8), "6 sides and 2 round walls");
    // cut in two: both pieces, each with its own hole
    b.slot("XY", [50.0, -10.0], [60.0, 90.0], 4.0);
    let cut = b.flat();
    close(area(&cut), area(&whole) - 800.0, "less the strip");
    let p = sf_part::flat_blank::blank_of(&cut)
        .unwrap()
        .properties()
        .unwrap();
    close(p.volume, area(&cut) * T, "area by thickness, divided");
    assert_eq!((p.solids, p.faces), (2, 14));
}

#[test]
fn another_body_in_the_part_is_not_taken_for_added_material() {
    let mut b = Bench::plate(0.5);
    let id = b.hole("XY", [20.0, 20.0], 6.0);
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10, "origin": [300, 0, 0], "operation": "new"}),
    );
    // a pattern leaves the part in one body
    b.ok(
        "feature.add_pattern",
        json!({"parents": [id], "count1": 2, "spacing1": 30}),
    );
    let flat = b.flat();
    same_circles(&flat, &[[20.0, 20.0, 6.0], [50.0, 20.0, 6.0]]);
    assert!(b.flat_warnings().is_empty(), "{:?}", b.flat_warnings());
}

#[test]
fn a_dimple_stamped_over_a_hole_is_pointed_out() {
    let mut b = Bench::plate(0.5);
    b.hole("XY", [40.0, 40.0], 6.0);
    let v = b.ok(
        "feature.add_sheet_form",
        json!({"kind": "dimple", "x": 44, "y": 40, "size": 16, "height": 2}),
    );
    assert_eq!(v["built"], json!(true), "{v}");
    let w = b.flat_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("before the stamping"), "{w:?}");
}

#[test]
fn a_square_opening_wider_at_one_face_is_cut_as_wide_as_it_goes_through() {
    // both sides lean 2 mm per mm: 18 wide at one face of the sheet, 10 at the other
    for (low, high) in [([42.0, 48.0], [34.0, 56.0]), ([34.0, 56.0], [42.0, 48.0])] {
        let mut b = Bench::plate(0.5);
        let sk = b.sketch("XZ");
        b.ok(
            "sketch.add_polyline",
            json!({"sketch": sk, "closed": true, "points":
                [[low[0], -1.0], [low[1], -1.0], [high[1], 3.0], [high[0], 3.0]]}),
        );
        b.ok(
            "feature.add_extrude",
            json!({"sketch_id": sk, "distance": 60, "extent": "symmetric", "operation": "cut"}),
        );
        let flat = b.flat();
        // it reaches 30 mm in from the edge y = 0
        close(area(&flat), 9600.0 - 10.0 * 30.0, "the narrow side");
        assert_eq!(flat["notes"][0]["kind"], json!("partly"), "{flat}");
    }
}
