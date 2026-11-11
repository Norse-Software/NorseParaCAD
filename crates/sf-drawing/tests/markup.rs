#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Centre marks, stacked dimensions, hole notes, tolerances and tables: called the way an agent
//! calls them, on a 60 x 40 x 10 plate with holes, and checked against numbers worked out here
//! from the plate's measurements and from the rules the commands state.
//!
//! The plate lies with its lower left corner at the origin; seen from the top at scale 1 and put
//! at (200, 150) on the sheet it fills x 170..230, y 130..170, so a point `[u, v]` of the view is
//! the sheet's (200 + u, 150 + v), and a hole at (x, y) on the plate is at (x - 30, y - 20) in the
//! view.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::{Item, Scene};

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-markup-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        Bench { r, s, dir }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// What a command that fails says: the message and the hint.
    fn err(&mut self, name: &str, args: Value) -> String {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        format!(
            "{} {}",
            v["error"]["message"].as_str().unwrap_or(""),
            v["error"]["hint"].as_str().unwrap_or("")
        )
    }

    /// The plate with its holes `(x, y, diameter)`, one hole feature each, saved as plate.sforge.
    fn plate(&mut self, holes: &[(f64, f64, f64)]) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
        );
        for (x, y, d) in holes {
            self.hole(*x, *y, json!({"diameter": d}));
        }
        self.save_plate();
    }

    fn hole(&mut self, x: f64, y: f64, fields: Value) {
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [x, y], "radius": 1.0}),
        );
        let mut args = fields;
        args["sketch_id"] = sk;
        self.ok("feature.add_hole", args);
    }

    fn save_plate(&mut self) {
        self.ok(
            "document.save",
            json!({"path": "plate.sforge", "overwrite": true}),
        );
    }

    /// A drawing with the plate seen from the top, at a scale, at (200, 150). Gives the view's id.
    fn top_view(&mut self, scale: f64) -> i64 {
        self.view_from("top", scale)
    }

    fn view_from(&mut self, orientation: &str, scale: f64) -> i64 {
        self.ok("drawing.new", json!({"title": "Plate"}));
        self.ok(
            "drawing.add_view",
            json!({"kind": "base", "file": "plate.sforge", "orientation": orientation,
                   "scale": scale, "at": [200, 150]}),
        )["view"]
            .as_i64()
            .unwrap()
    }

    /// The plate with four holes of 6.6 at (10, 10), (50, 10), (10, 30) and (50, 30), as a drawing.
    fn four_holes(&mut self, tag: &str) -> i64 {
        let _ = tag;
        self.plate(&[
            (10.0, 10.0, 6.6),
            (50.0, 10.0, 6.6),
            (10.0, 30.0, 6.6),
            (50.0, 30.0, 6.6),
        ]);
        self.top_view(1.0)
    }

    fn scene(&mut self) -> Scene {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }

    /// Everything the sheet says about the drawing: the annotations and tables as `drawing.info`
    /// lists them.
    fn info(&mut self) -> Value {
        self.ok("drawing.info", json!({}))["sheets"][0].clone()
    }

    fn notes(&mut self) -> Vec<Value> {
        self.info()["annotations"].as_array().unwrap().clone()
    }

    fn svg(&mut self, name: &str) -> String {
        self.ok(
            "drawing.export_svg",
            json!({"path": name, "overwrite": true}),
        );
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

type Seg = ((f64, f64), (f64, f64));

/// Every straight line of the scene drawn with a pen of this colour and width, each with its
/// lesser end first.
fn lines(scene: &Scene, colour: &str, width: f64) -> Vec<Seg> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line { a, b, pen } if pen.colour == colour && near(pen.width, width) => {
                Some(if a <= b { (*a, *b) } else { (*b, *a) })
            }
            _ => None,
        })
        .collect()
}

fn has_line(found: &[Seg], a: (f64, f64), b: (f64, f64)) -> bool {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    found
        .iter()
        .any(|s| near(s.0.0, a.0) && near(s.0.1, a.1) && near(s.1.0, b.0) && near(s.1.1, b.1))
}

struct Said {
    text: String,
    at: (f64, f64),
    height: f64,
    align: String,
}

fn texts(scene: &Scene) -> Vec<Said> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text {
                text,
                at,
                height,
                align,
                ..
            } => Some(Said {
                text: text.clone(),
                at: *at,
                height: *height,
                align: align.clone(),
            }),
            _ => None,
        })
        .collect()
}

fn said<'a>(all: &'a [Said], text: &str) -> Vec<&'a Said> {
    all.iter().filter(|t| t.text == text).collect()
}

/// The dimension pen: thin and dark.
const INK: &str = "#101010";
const DIM: f64 = 0.25;
/// The centre pen: dashed and thinner than the others, in the ink of the annotations.
const CENTRE: &str = INK;

// ------------------------------------------------------------------ centre marks

#[test]
fn a_centre_mark_is_a_cross_across_the_circle_and_three_millimetres_past_its_rim() {
    let mut b = Bench::new("mark");
    let view = b.four_holes("mark");
    // pick the hole at (10, 10) by a point on its rim: (10 + 3.3, 10) is (-16.7, -10) on the view
    let r = b.ok(
        "drawing.add_centremark",
        json!({"view": view, "at": [-16.7, -10.0]}),
    );
    let c = r["centre"].as_array().unwrap();
    assert!(
        near(c[0].as_f64().unwrap(), -20.0) && near(c[1].as_f64().unwrap(), -10.0),
        "{r}"
    );
    // each arm runs 2 r + 6 = 12.6 long: half of it, 6.3, either side of the centre
    assert!(near(r["reach"].as_f64().unwrap(), 6.3), "{r}");
    let scene = b.scene();
    let found = lines(&scene, CENTRE, 0.18);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        has_line(&found, (173.7, 140.0), (186.3, 140.0)),
        "{found:?}"
    );
    assert!(
        has_line(&found, (180.0, 133.7), (180.0, 146.3)),
        "{found:?}"
    );
    // it is a note on the view, listed with its kind and what it is fixed to
    let notes = b.notes();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["kind"], "centre_mark");
    assert_eq!(notes[0]["view"], json!(view));
    assert!(near(notes[0]["points"][0][0].as_f64().unwrap(), -20.0));
}

#[test]
fn a_circle_can_be_picked_by_its_centre_and_a_mark_can_go_where_there_is_no_circle() {
    let mut b = Bench::new("mark2");
    let view = b.four_holes("mark2");
    // the centre of the hole at (50, 30) is (20, 10) on the view; 1 mm off still means it
    let r = b.ok(
        "drawing.add_centremark",
        json!({"view": view, "at": [20.5, 10.0]}),
    );
    assert!(near(r["centre"][0].as_f64().unwrap(), 20.0), "{r}");
    assert!(near(r["centre"][1].as_f64().unwrap(), 10.0), "{r}");
    // a centre given outright with a radius reaches that radius and 3 mm
    let r = b.ok(
        "drawing.add_centremark",
        json!({"view": view, "centre": [5.0, 5.0], "radius": 2.0}),
    );
    assert!(near(r["reach"].as_f64().unwrap(), 5.0), "{r}");
    // and with none, the arms reach 3 mm either side
    let r = b.ok(
        "drawing.add_centremark",
        json!({"view": view, "centre": [0.0, 0.0]}),
    );
    assert!(near(r["reach"].as_f64().unwrap(), 3.0), "{r}");
    let found = lines(&b.scene(), CENTRE, 0.18);
    assert!(
        has_line(&found, (197.0, 150.0), (203.0, 150.0)),
        "{found:?}"
    );
}

#[test]
fn a_centre_mark_follows_the_scale_of_its_view() {
    let mut b = Bench::new("mark3");
    b.plate(&[(10.0, 10.0, 6.6)]);
    let view = b.top_view(2.0);
    // twice life size: the hole is at (-40, -20) on the view and is 6.6 in radius there
    let r = b.ok(
        "drawing.add_centremark",
        json!({"view": view, "at": [-40.0, -20.0]}),
    );
    assert!(near(r["reach"].as_f64().unwrap(), 6.6 + 3.0), "{r}");
    let found = lines(&b.scene(), CENTRE, 0.18);
    assert!(
        has_line(&found, (160.0 - 9.6, 130.0), (160.0 + 9.6, 130.0)),
        "{found:?}"
    );
}

#[test]
fn what_cannot_be_marked_is_said_in_words() {
    let mut b = Bench::new("mark-err");
    let view = b.four_holes("mark-err");
    let e = b.err(
        "drawing.add_centremark",
        json!({"view": view, "at": [0.0, 0.0]}),
    );
    assert!(
        e.contains("There is no circle or arc at (0, 0) on View1"),
        "{e}"
    );
    assert!(e.contains("4 circles"), "{e}");
    let e = b.err(
        "drawing.add_centremark",
        json!({"view": 99, "at": [0.0, 0.0]}),
    );
    assert!(e.contains("There is no view `99`"), "{e}");
    let e = b.err("drawing.add_centremark", json!({"view": view}));
    assert!(e.contains("Give either `at`"), "{e}");
    let e = b.err(
        "drawing.add_centremark",
        json!({"view": view, "at": [1.0, 1.0], "centre": [1.0, 1.0]}),
    );
    assert!(e.contains("Give either `at`"), "{e}");
    let e = b.err(
        "drawing.add_centremark",
        json!({"view": view, "centre": [1.0, 1.0], "radius": -1.0}),
    );
    assert!(e.contains("`radius`"), "{e}");
    // a reach of nothing finds only what is exactly there
    let e = b.err(
        "drawing.add_centremark",
        json!({"view": view, "at": [-16.0, -10.0], "reach": 0.1}),
    );
    assert!(e.contains("no circle"), "{e}");
    // nothing was added by any of them
    assert!(b.notes().is_empty());
}

#[test]
fn every_complete_circle_gets_its_mark_once() {
    let mut b = Bench::new("auto");
    let view = b.four_holes("auto");
    let r = b.ok("drawing.auto_centremarks", json!({"view": view}));
    assert_eq!(r["added"], 4, "{r}");
    assert_eq!(r["already_marked"], 0);
    assert_eq!(r["annotations"].as_array().unwrap().len(), 4);
    let marks: Vec<(i64, i64)> = {
        let mut m: Vec<(i64, i64)> = b
            .notes()
            .iter()
            .map(|n| {
                assert_eq!(n["kind"], "centre_mark");
                (
                    n["points"][0][0].as_f64().unwrap().round() as i64,
                    n["points"][0][1].as_f64().unwrap().round() as i64,
                )
            })
            .collect();
        m.sort_unstable();
        m
    };
    assert_eq!(marks, [(-20, -10), (-20, 10), (20, -10), (20, 10)]);
    // asked again, nothing is added; a hole picked by hand counts as marked
    let r = b.ok("drawing.auto_centremarks", json!({"view": view}));
    assert_eq!(
        (r["added"].as_i64(), r["already_marked"].as_i64()),
        (Some(0), Some(4))
    );
    assert_eq!(b.notes().len(), 4);
    // 8 lines in the scene: two arms for each of the four
    assert_eq!(lines(&b.scene(), CENTRE, 0.18).len(), 8);
}

#[test]
fn a_view_without_circles_has_nothing_to_mark() {
    let mut b = Bench::new("auto-none");
    b.plate(&[(10.0, 10.0, 6.6)]);
    b.ok("drawing.new", json!({}));
    let side = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "plate.sforge", "orientation": "front", "at": [200, 150]}),
    )["view"]
        .as_i64()
        .unwrap();
    let e = b.err("drawing.auto_centremarks", json!({"view": side}));
    assert!(e.contains("has no complete circle to mark"), "{e}");
}

// ------------------------------------------------------------------ centre lines

#[test]
fn a_centre_line_runs_midway_between_two_parallel_edges_and_past_their_ends() {
    let mut b = Bench::new("cl");
    let view = b.four_holes("cl");
    // the left and right edges of the plate: x = -30 and x = 30, both from y = -20 to 20
    let r = b.ok(
        "drawing.add_centreline",
        json!({"view": view, "between": [[-30.0, 5.0], [30.0, -5.0]]}),
    );
    assert_eq!(r["from"], json!([0.0, -23.0]), "{r}");
    assert_eq!(r["to"], json!([0.0, 23.0]), "{r}");
    let found = lines(&b.scene(), CENTRE, 0.18);
    assert!(
        has_line(&found, (200.0, 127.0), (200.0, 173.0)),
        "{found:?}"
    );
    assert_eq!(b.notes()[0]["kind"], "centreline");
}

#[test]
fn a_centre_line_can_be_given_by_its_two_ends() {
    let mut b = Bench::new("cl2");
    let view = b.four_holes("cl2");
    let r = b.ok(
        "drawing.add_centreline",
        json!({"view": view, "through": [[-30.0, 0.0], [30.0, 0.0]]}),
    );
    assert_eq!(r["from"], json!([-33.0, 0.0]), "{r}");
    assert_eq!(r["to"], json!([33.0, 0.0]), "{r}");
    assert!(has_line(
        &lines(&b.scene(), CENTRE, 0.18),
        (167.0, 150.0),
        (233.0, 150.0)
    ));
    // slanted: the 3 mm go along the line, 3/5 across and 4/5 up for a 3-4-5 slope
    let r = b.ok(
        "drawing.add_centreline",
        json!({"view": view, "through": [[0.0, 0.0], [3.0, 4.0]]}),
    );
    assert!(
        near(r["from"][0].as_f64().unwrap(), -1.8) && near(r["from"][1].as_f64().unwrap(), -2.4),
        "{r}"
    );
    assert!(
        near(r["to"][0].as_f64().unwrap(), 4.8) && near(r["to"][1].as_f64().unwrap(), 6.4),
        "{r}"
    );
}

#[test]
fn a_centre_line_needs_two_lines_that_run_the_same_way_and_overlap() {
    let mut b = Bench::new("cl-err");
    let view = b.four_holes("cl-err");
    // the left edge and the bottom edge are at right angles
    let e = b.err(
        "drawing.add_centreline",
        json!({"view": view, "between": [[-30.0, 0.0], [0.0, -20.0]]}),
    );
    assert!(e.contains("not parallel"), "{e}");
    // two points on the one edge
    let e = b.err(
        "drawing.add_centreline",
        json!({"view": view, "between": [[-30.0, 5.0], [-30.0, -5.0]]}),
    );
    assert!(e.contains("same line"), "{e}");
    // a point in the middle of the plate is on no line
    let e = b.err(
        "drawing.add_centreline",
        json!({"view": view, "between": [[-30.0, 5.0], [12.0, 3.0]]}),
    );
    assert!(e.contains("There is no line at (12, 3)"), "{e}");
    let e = b.err("drawing.add_centreline", json!({"view": view}));
    assert!(e.contains("Give either `between`"), "{e}");
    let e = b.err(
        "drawing.add_centreline",
        json!({"view": view, "through": [[1.0, 1.0], [1.0, 1.0]]}),
    );
    assert!(e.contains("same point"), "{e}");
    assert!(b.notes().is_empty());
}

// ------------------------------------------------------------------ baseline, chain, ordinate

/// The dimension lines of a stack as written: the captions with the length and sheet height of
/// the horizontal line each is on, from the scene.
fn horizontals(scene: &Scene) -> Vec<(f64, f64, f64)> {
    let mut v: Vec<(f64, f64, f64)> = lines(scene, INK, DIM)
        .iter()
        .filter(|s| near(s.0.1, s.1.1))
        .map(|s| (s.0.1, s.0.0, s.1.0))
        .collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v
}

#[test]
fn baseline_dimensions_are_the_distance_of_each_point_from_the_datum_stacked_eight_apart() {
    let mut b = Bench::new("base");
    let view = b.four_holes("base");
    // the lower left corner (-30, -20) is the datum; points 20, 40 and 60 along from it, given in
    // any order
    let r = b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [30.0, -20.0]}, {"at": [-10.0, -20.0]}, {"at": [10.0, -20.0]}],
               "direction": "horizontal"}),
    );
    let dims = r["dimensions"].as_array().unwrap();
    let captions: Vec<&str> = dims
        .iter()
        .map(|d| d["caption"].as_str().unwrap())
        .collect();
    assert_eq!(captions, ["20", "40", "60"], "{r}");
    // the lines are 8 apart, the first 8 above the datum: sheet y = 150 - 20 + 8, 16, 24
    for (d, k) in dims.iter().zip([1.0, 2.0, 3.0]) {
        assert_eq!(d["kind"], "linear");
        assert_eq!(d["axis"], "horizontal");
        assert!(near(d["offset"][1].as_f64().unwrap(), 8.0 * k), "{d}");
        assert_eq!(
            d["anchored"], true,
            "the datum is a corner of the plate: {d}"
        );
    }
    let scene = b.scene();
    let h = horizontals(&scene);
    for (y, len) in [(138.0, 20.0), (146.0, 40.0), (154.0, 60.0)] {
        assert!(
            h.iter()
                .any(|(hy, x0, x1)| near(*hy, y) && near(*x0, 170.0) && near(*x1 - *x0, len)),
            "no line {len} long at {y}: {h:?}"
        );
    }
    // the values sit on their lines, in the middle
    let words = texts(&scene);
    for (t, x, y) in [
        ("20", 180.0, 139.2),
        ("40", 190.0, 147.2),
        ("60", 200.0, 155.2),
    ] {
        let found = said(&words, t);
        assert_eq!(found.len(), 1, "{t}");
        assert!(
            near(found[0].at.0, x) && near(found[0].at.1, y),
            "{t} at {:?}",
            found[0].at
        );
        assert_eq!(found[0].align, "centre");
    }
}

#[test]
fn a_baseline_from_a_datum_in_the_middle_stacks_the_nearest_point_inside_on_either_side() {
    let mut b = Bench::new("base-mid");
    let view = b.four_holes("base-mid");
    // the datum is the middle of the view; points 25 to the left, 10 and 5 to the left of it
    // are given with the farthest first, and one on the other side between them
    let r = b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [0.0, 0.0]},
               "points": [{"at": [-25.0, 0.0]}, {"at": [10.0, 0.0]}, {"at": [-5.0, 0.0]}],
               "direction": "horizontal"}),
    );
    let dims = r["dimensions"].as_array().unwrap();
    let captions: Vec<&str> = dims
        .iter()
        .map(|d| d["caption"].as_str().unwrap())
        .collect();
    assert_eq!(captions, ["5", "10", "25"], "{r}");
    // the nearest is the first line, 8 above the datum, the farthest the third, 24 above
    let towards: Vec<f64> = dims
        .iter()
        .map(|d| d["points"][1][0].as_f64().unwrap())
        .collect();
    assert_eq!(towards, [-5.0, 10.0, -25.0]);
    for (d, k) in dims.iter().zip([1.0, 2.0, 3.0]) {
        assert!(near(d["offset"][1].as_f64().unwrap(), 8.0 * k), "{d}");
    }
}

#[test]
fn baseline_values_are_read_back_to_model_size_at_any_scale() {
    let mut b = Bench::new("base-scale");
    b.plate(&[(10.0, 10.0, 6.6)]);
    let view = b.top_view(0.5);
    // half size: the plate is 30 x 20 on the sheet, its corner at (-15, -10)
    let r = b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [-15.0, -10.0]},
               "points": [{"at": [-5.0, -10.0]}, {"at": [15.0, -10.0]}], "direction": "horizontal"}),
    );
    let dims = r["dimensions"].as_array().unwrap();
    assert_eq!(dims[0]["caption"], "20", "{r}");
    assert_eq!(dims[1]["caption"], "60", "{r}");
    assert!(near(dims[0]["points"][1][0].as_f64().unwrap(), -5.0));
}

#[test]
fn baseline_dimensions_can_go_below_or_stand_upright() {
    let mut b = Bench::new("base-dir");
    let view = b.four_holes("base-dir");
    // a negative spacing puts the lines below the datum
    b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-10.0, -20.0]}, {"at": [10.0, -20.0]}],
               "direction": "horizontal", "spacing": -6.0}),
    );
    let h = horizontals(&b.scene());
    assert!(
        h.iter()
            .any(|(y, x0, x1)| near(*y, 124.0) && near(*x1 - *x0, 20.0)),
        "{h:?}"
    );
    assert!(
        h.iter()
            .any(|(y, x0, x1)| near(*y, 118.0) && near(*x1 - *x0, 40.0)),
        "{h:?}"
    );
    // upright: measured up the sheet from the datum, the lines to the right of it, 8 apart
    let r = b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-30.0, 0.0]}, {"at": [-30.0, 20.0]}], "direction": "vertical"}),
    );
    let dims = r["dimensions"].as_array().unwrap();
    assert_eq!(dims[0]["caption"], "20");
    assert_eq!(dims[1]["caption"], "40");
    assert!(
        near(dims[0]["offset"][0].as_f64().unwrap(), 8.0)
            && near(dims[1]["offset"][0].as_f64().unwrap(), 16.0)
    );
    let verticals: Vec<Seg> = lines(&b.scene(), INK, DIM)
        .into_iter()
        .filter(|s| near(s.0.0, s.1.0))
        .collect();
    // the dimension lines at sheet x = 170 + 8 and 170 + 16, 20 and 40 long, from the datum's height
    assert!(
        has_line(&verticals, (178.0, 130.0), (178.0, 150.0)),
        "{verticals:?}"
    );
    assert!(
        has_line(&verticals, (186.0, 130.0), (186.0, 170.0)),
        "{verticals:?}"
    );
}

#[test]
fn a_stack_asks_for_something_to_measure() {
    let mut b = Bench::new("base-err");
    let view = b.four_holes("base-err");
    let go = |b: &mut Bench, points: Value, extra: Value| {
        let mut args = json!({"view": view, "origin": {"at": [-30.0, -20.0]}, "points": points,
                              "direction": "horizontal"});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        b.err("drawing.add_baseline_dimensions", args)
    };
    let e = go(&mut b, json!([]), json!({}));
    assert!(e.contains("at least one point"), "{e}");
    // level with the datum in the direction measured: nothing to measure
    let e = go(
        &mut b,
        json!([{"at": [-10.0, -20.0]}, {"at": [-30.0, 5.0]}]),
        json!({}),
    );
    assert!(
        e.contains("Point 2 is level with the origin in the horizontal direction"),
        "{e}"
    );
    let e = go(
        &mut b,
        json!([{"at": [-10.0, -20.0]}]),
        json!({"spacing": 0}),
    );
    assert!(e.contains("`spacing`"), "{e}");
    let e = go(
        &mut b,
        json!([{"at": [-10.0, -20.0], "model": [1, 2, 3]}]),
        json!({}),
    );
    assert!(e.contains("either `model` or `at`"), "{e}");
    assert!(
        b.notes().is_empty(),
        "a refused stack leaves nothing behind"
    );
}

#[test]
fn chain_dimensions_are_the_distance_from_each_point_to_the_next_all_on_one_row() {
    let mut b = Bench::new("chain");
    let view = b.four_holes("chain");
    // x = -10, 5 and 30 on the view are 20, 35 and 60 from the datum: links of 20, 15 and 25.
    // The points are at different heights, the last one 35 down and beyond the plate, so a link
    // would read 35 if it were measured along its longer side.
    let r = b.ok(
        "drawing.add_chain_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [30.0, -35.0]}, {"at": [-10.0, -20.0]}, {"at": [5.0, 0.0]}],
               "direction": "horizontal"}),
    );
    let captions: Vec<String> = r["dimensions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["caption"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(captions, ["20", "15", "25"], "{r}");
    // every link's line is on the row 8 above the datum's line: sheet y = 138
    let h = horizontals(&b.scene());
    let row: Vec<&(f64, f64, f64)> = h.iter().filter(|(y, _, _)| near(*y, 138.0)).collect();
    assert_eq!(row.len(), 3, "{h:?}");
    let spans: Vec<(f64, f64)> = {
        let mut s: Vec<(f64, f64)> = row.iter().map(|(_, a, b)| (*a, *b)).collect();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        s
    };
    assert!(
        near(spans[0].0, 170.0) && near(spans[0].1, 190.0),
        "{spans:?}"
    );
    assert!(
        near(spans[1].0, 190.0) && near(spans[1].1, 205.0),
        "{spans:?}"
    );
    assert!(
        near(spans[2].0, 205.0) && near(spans[2].1, 230.0),
        "{spans:?}"
    );
}

#[test]
fn a_chain_cannot_have_two_points_in_one_place() {
    let mut b = Bench::new("chain-err");
    let view = b.four_holes("chain-err");
    let e = b.err(
        "drawing.add_chain_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-10.0, -20.0]}, {"at": [-10.0, 0.0]}], "direction": "horizontal"}),
    );
    assert!(
        e.contains("Points 1 and 2 are at the same place in the horizontal direction"),
        "{e}"
    );
}

#[test]
fn ordinate_dimensions_are_coordinates_from_the_datum_on_leaders_to_a_row() {
    let mut b = Bench::new("ord");
    let view = b.four_holes("ord");
    // the holes at x = 10 and 50 are at -20 and 20 on the view; the datum is the corner
    let r = b.ok(
        "drawing.add_ordinate_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [20.0, -10.0]}, {"at": [-20.0, -10.0]}, {"at": [-35.0, 0.0]}],
               "direction": "horizontal"}),
    );
    let dims = r["dimensions"].as_array().unwrap();
    // nearest the datum first; a point on the far side of the datum has a minus sign
    let captions: Vec<&str> = dims
        .iter()
        .map(|d| d["caption"].as_str().unwrap())
        .collect();
    assert_eq!(captions, ["-5", "10", "50"], "{r}");
    assert!(
        dims.iter()
            .all(|d| d["kind"] == "ordinate" && d["axis"] == "horizontal")
    );
    let scene = b.scene();
    // the row is 8 below the datum's line: the view's y -28, the sheet's 122. A leader goes
    // from each point straight down to it.
    let leaders = lines(&scene, INK, DIM);
    assert!(
        has_line(&leaders, (180.0, 122.0), (180.0, 140.0)),
        "{leaders:?}"
    );
    assert!(
        has_line(&leaders, (220.0, 122.0), (220.0, 140.0)),
        "{leaders:?}"
    );
    assert!(
        has_line(&leaders, (165.0, 122.0), (165.0, 150.0)),
        "{leaders:?}"
    );
    // and the value is written under its end: a capital 3.5 tall and a millimetre clear of it
    let words = texts(&scene);
    let ten = said(&words, "10");
    assert_eq!(ten.len(), 1);
    assert!(
        near(ten[0].at.0, 180.0) && near(ten[0].at.1, 122.0 - 3.5 - 1.0),
        "{:?}",
        ten[0].at
    );
    assert_eq!(ten[0].align, "centre");
    assert!(said(&words, "50").iter().any(|t| near(t.at.0, 220.0)));
}

#[test]
fn ordinate_values_can_stand_in_a_column_and_keep_their_side() {
    let mut b = Bench::new("ord-v");
    let view = b.four_holes("ord-v");
    // the y of the holes: 10 and 30 up from the datum; a column 12 to the left of it
    let r = b.ok(
        "drawing.add_ordinate_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-20.0, -10.0]}, {"at": [-20.0, 10.0]}],
               "direction": "vertical", "offset": -12.0}),
    );
    let captions: Vec<&str> = r["dimensions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["caption"].as_str().unwrap())
        .collect();
    assert_eq!(captions, ["10", "30"]);
    let scene = b.scene();
    // the column is at the view's x = -42, the sheet's 158: leaders run left from the holes
    let leaders = lines(&scene, INK, DIM);
    assert!(
        has_line(&leaders, (158.0, 140.0), (180.0, 140.0)),
        "{leaders:?}"
    );
    assert!(
        has_line(&leaders, (158.0, 160.0), (180.0, 160.0)),
        "{leaders:?}"
    );
    // the values end a millimetre short of the column, on its far side from the part
    let words = texts(&scene);
    let ten = said(&words, "10");
    assert!(
        ten[0].at.0 < 157.0 && ten[0].at.0 > 150.0,
        "{:?}",
        ten[0].at
    );
    assert_eq!(ten[0].align, "left");
    // the same points as `offset` 0 are refused
    let e = b.err(
        "drawing.add_ordinate_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-20.0, -10.0]}], "direction": "vertical", "offset": 0}),
    );
    assert!(e.contains("`offset`"), "{e}");
}

// ------------------------------------------------------------------ hole notes

#[test]
fn a_hole_note_gives_the_diameter_of_the_circle_and_says_through_or_how_deep() {
    let mut b = Bench::new("note");
    let view = b.four_holes("note");
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [-16.7, -10.0]}),
    );
    assert_eq!(r["text"], "Ø6.6 THRU", "{r}");
    assert!(near(r["diameter"].as_f64().unwrap(), 6.6));
    assert_eq!(r["thread"], Value::Null);
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, 10.0], "depth": 4.5}),
    );
    assert_eq!(r["text"], "Ø6.6 x 4.5 DEEP", "{r}");
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, -10.0], "text": "4 HOLES"}),
    );
    assert_eq!(r["text"], "4 HOLES");
    // the arrow touches the rim up and to the right and the words sit 8 and 8 from there
    let scene = b.scene();
    let words = texts(&scene);
    let first = said(&words, "Ø6.6 THRU");
    assert_eq!(first.len(), 1);
    let rim = (
        180.0 + 3.3 * std::f64::consts::FRAC_1_SQRT_2,
        140.0 + 3.3 * std::f64::consts::FRAC_1_SQRT_2,
    );
    assert!(
        near(first[0].at.0, rim.0 + 8.0) && near(first[0].at.1, rim.1 + 8.0 + 1.2),
        "{:?}",
        first[0].at
    );
    assert!(
        lines(&scene, INK, DIM)
            .iter()
            .any(|s| (near(s.0.0, rim.0) && near(s.0.1, rim.1))
                || (near(s.1.0, rim.0) && near(s.1.1, rim.1)))
    );
    // a blind hole needs its depth
    let e = b.err(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, 10.0], "through": false}),
    );
    assert!(e.contains("needs its `depth`"), "{e}");
    let e = b.err(
        "drawing.add_hole_note",
        json!({"view": view, "at": [0.0, 0.0]}),
    );
    assert!(e.contains("There is no circle or arc at (0, 0)"), "{e}");
    let e = b.err(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, 10.0], "thread_style": "x"}),
    );
    assert!(e.contains("`thread_style`"), "{e}");
    let e = b.err(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, 10.0], "depth": -1}),
    );
    assert!(e.contains("`depth`"), "{e}");
}

/// A plate with a tapped M8 hole, a plain hole of the same size as its drill, a blind tapped M6,
/// a through M10 x 1 and a clearance hole for M5, as a drawing from below (the holes are drilled
/// from the bottom face, so the blind one shows there). Seen from below the sheet's X runs
/// against the part's: a hole at (x, y) is at (30 - x, y - 20) on the view.
fn threaded() -> (Bench, i64) {
    let mut b = Bench::new("threads");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    b.hole(10.0, 20.0, json!({"standard": "M8", "purpose": "tapped"}));
    b.hole(25.0, 20.0, json!({"diameter": 6.8}));
    b.hole(
        40.0,
        32.0,
        json!({"standard": "M6", "purpose": "tapped", "through": false, "depth": 8}),
    );
    b.hole(40.0, 8.0, json!({"standard": "M10x1", "purpose": "tapped"}));
    b.hole(52.0, 20.0, json!({"standard": "M5"}));
    b.save_plate();
    let view = b.view_from("bottom", 1.0);
    (b, view)
}

#[test]
fn a_hole_tapped_for_a_thread_is_named_by_the_thread_where_the_part_has_one() {
    let (mut b, view) = threaded();
    // the M8 at (10, 20) is at (20, 0) on the view
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, 0.0]}),
    );
    assert_eq!(r["text"], "M8 x 1.25", "{r}");
    assert_eq!(r["thread"]["designation"], "M8");
    assert_eq!(r["thread"]["pitch"], 1.25);
    // the other style
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, 0.0], "thread_style": "tapped"}),
    );
    assert_eq!(r["text"], "M8 TAPPED", "{r}");
    // a plain hole drilled to the same 6.8 is just a hole: the part has no thread there
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [5.0, 0.0]}),
    );
    assert_eq!(r["text"], "Ø6.8 THRU", "{r}");
    assert_eq!(r["thread"], Value::Null);
    // a blind one says how deep; a fine pitch is written with its spaces
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [-10.0, 12.0]}),
    );
    assert_eq!(r["text"], "M6 x 1 x 8 DEEP", "{r}");
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [-10.0, -12.0]}),
    );
    assert_eq!(r["text"], "M10 x 1", "{r}");
    // a clearance hole for a screw is a hole of the size it is: 5.5 for M5
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [-22.0, 0.0]}),
    );
    assert_eq!(r["text"], "Ø5.5 THRU", "{r}");
    // what is typed in wins
    let r = b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [20.0, 0.0], "text": "M8 x 1.25 - 6H"}),
    );
    assert_eq!(r["text"], "M8 x 1.25 - 6H");
}

// ------------------------------------------------------------------ chamfers

#[test]
fn a_chamfer_is_written_as_its_legs_or_as_a_forty_five() {
    let mut b = Bench::new("chamfer");
    let view = b.four_holes("chamfer");
    // the corner (-30, -20) cut 1.5 each way (reach 0.1 keeps the points where they are)
    let r = b.ok(
        "drawing.add_chamfer_dimension",
        json!({"view": view, "reach": 0.1,
               "points": [{"at": [-30.0, -18.5]}, {"at": [-28.5, -20.0]}]}),
    );
    assert_eq!(r["text"], "1.5 x 45°", "{r}");
    // 2 along the bottom and 1 up the side
    let r = b.ok(
        "drawing.add_chamfer_dimension",
        json!({"view": view, "reach": 0.1,
               "points": [{"at": [30.0, -19.0]}, {"at": [28.0, -20.0]}]}),
    );
    assert_eq!(r["text"], "2 x 1", "{r}");
    // the leader's arrow is at the middle of the chamfer's edge
    let notes = b.notes();
    assert!(near(notes[0]["points"][0][0].as_f64().unwrap(), -29.25));
    assert!(near(notes[0]["points"][0][1].as_f64().unwrap(), -19.25));
    assert_eq!(notes[0]["kind"], "leader");
    assert!(!said(&texts(&b.scene()), "1.5 x 45°").is_empty());
    // at half size the legs are still read at model size
    let e = b.err(
        "drawing.add_chamfer_dimension",
        json!({"view": view, "reach": 0.1,
               "points": [{"at": [30.0, -19.0]}, {"at": [20.0, -19.0]}]}),
    );
    assert!(e.contains("runs at an angle"), "{e}");
    let e = b.err(
        "drawing.add_chamfer_dimension",
        json!({"view": view, "points": [{"at": [1.0, 1.0]}]}),
    );
    assert!(e.contains("two ends"), "{e}");
}

// ------------------------------------------------------------------ tolerances

fn linear(b: &mut Bench, view: i64, extra: Value) -> Value {
    let mut args = json!({"view": view, "kind": "linear",
        "points": [{"at": [-30.0, -20.0]}, {"at": [-10.0, -20.0]}]});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    b.ok("drawing.add_dimension", args)
}

#[test]
fn a_symmetric_tolerance_is_written_after_the_value() {
    let mut b = Bench::new("tol-sym");
    let view = b.four_holes("tol-sym");
    let r = linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "symmetric", "plus": 0.1}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 ±0.1", "{r}");
    assert_eq!(r["dimension"]["tolerance"]["kind"], "symmetric");
    assert!(!said(&texts(&b.scene()), "20 ±0.1").is_empty());
}

#[test]
fn a_deviation_is_two_small_numbers_one_over_the_other_after_the_value() {
    let mut b = Bench::new("tol-dev");
    let view = b.four_holes("tol-dev");
    let r = linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "deviation", "plus": 0.2, "minus": 0.1}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 +0.2/-0.1", "{r}");
    let words = texts(&b.scene());
    let main = said(&words, "20");
    let up = said(&words, "+0.2");
    let down = said(&words, "-0.1");
    assert_eq!((main.len(), up.len(), down.len()), (1, 1, 1));
    // 0.6 of the text's height, side by side to the right of the value, the upper limit over the
    // lower, both inside the height of the value's capitals
    assert!(near(main[0].height, 3.5) && near(up[0].height, 2.1) && near(down[0].height, 2.1));
    assert!(near(up[0].at.0, down[0].at.0));
    assert!(up[0].at.0 > main[0].at.0 + 2.0, "to the right of the value");
    assert!(up[0].at.1 > down[0].at.1 + 1.0, "the upper over the lower");
    assert!(
        near(up[0].at.1, main[0].at.1 + 0.5 * 3.5) && near(down[0].at.1, main[0].at.1 - 0.1 * 3.5)
    );
    // the whole is centred on the dimension line: the value starts left of the middle (190 - 10
    // = 180 would be the middle of a bare "20")
    assert!(main[0].at.0 < 180.0);
}

#[test]
fn limits_replace_the_value_with_the_two_sizes_it_may_have() {
    let mut b = Bench::new("tol-lim");
    let view = b.four_holes("tol-lim");
    let r = linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "limits", "plus": 0.2, "minus": 0.1}}),
    );
    // 20 + 0.2 and 20 - 0.1
    assert_eq!(r["dimension"]["caption"], "20.2/19.9", "{r}");
    let words = texts(&b.scene());
    assert!(said(&words, "20").is_empty(), "the nominal is not written");
    let (up, down) = (said(&words, "20.2"), said(&words, "19.9"));
    assert_eq!((up.len(), down.len()), (1, 1));
    // 0.8 of the size, the upper over the lower
    assert!(near(up[0].height, 2.8) && near(down[0].height, 2.8));
    assert!(near(up[0].at.0, down[0].at.0) && up[0].at.1 > down[0].at.1 + 2.0);
    // the sizes are not rounded to two places like the value is
    let r = linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "limits", "plus": 0.021, "minus": 0}}),
    );
    assert_eq!(r["dimension"]["caption"], "20.021/20", "{r}");
}

#[test]
fn a_deviation_keeps_its_signs_and_writes_nothing_as_zero() {
    let mut b = Bench::new("tol-signs");
    let view = b.four_holes("tol-signs");
    let r = linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "deviation", "plus": 0.021, "minus": 0}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 +0.021/0", "{r}");
    // a lower limit above the value is a plus sign; a negative upper deviation a minus
    let r = linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "deviation", "plus": 0.1, "minus": -0.05}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 +0.1/+0.05", "{r}");
    let r = linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "deviation", "plus": -0.05, "minus": 0.1}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 -0.05/-0.1", "{r}");
}

#[test]
fn a_fit_follows_the_value_and_the_tolerance() {
    let mut b = Bench::new("fit");
    let view = b.four_holes("fit");
    let r = linear(&mut b, view, json!({"fit": "H7"}));
    assert_eq!(r["dimension"]["caption"], "20 H7");
    let r = linear(
        &mut b,
        view,
        json!({"fit": "g6", "tolerance": {"kind": "symmetric", "plus": 0.05}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 g6 ±0.05");
    // with limits the fit stands in front of the pair
    let r = linear(
        &mut b,
        view,
        json!({"fit": "H7", "tolerance": {"kind": "limits", "plus": 0.021, "minus": 0}}),
    );
    assert_eq!(r["dimension"]["caption"], "H7 20.021/20", "{r}");
    // words typed in are said as they are
    let r = linear(
        &mut b,
        view,
        json!({"text": "about 20", "fit": "H7", "tolerance": {"kind": "symmetric", "plus": 0.1}}),
    );
    assert_eq!(r["dimension"]["caption"], "about 20");
}

// ISO 286 for a 20 mm size (range 18 to 30): IT7 = 21, IT6 = 13, IT8 = 33 micrometres.
#[test]
fn a_fit_class_gives_the_deviations_of_iso_286_for_the_size() {
    let mut b = Bench::new("tol-iso");
    let view = b.four_holes("tol-iso");
    // a hole H7: +21 over 0
    let r = linear(
        &mut b,
        view,
        json!({"fit": "H7", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 H7 +0.021/0", "{r}");
    let words = texts(&b.scene());
    assert_eq!(said(&words, "+0.021").len(), 1);
    assert_eq!(said(&words, "0").len(), 1);
    // a shaft g6: -7 over -20
    let r = linear(
        &mut b,
        view,
        json!({"fit": "g6", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 g6 -0.007/-0.02", "{r}");
    // f7: -20 over -41
    let r = linear(
        &mut b,
        view,
        json!({"fit": "f7", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 f7 -0.02/-0.041", "{r}");
    // a press fit p6: both deviations are plus (35 over 22)
    let r = linear(
        &mut b,
        view,
        json!({"fit": "p6", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 p6 +0.035/+0.022", "{r}");
    // a hole K7 uses the delta rule: ES = -2 + 8 = +6, EI = 6 - 21 = -15
    let r = linear(
        &mut b,
        view,
        json!({"fit": "K7", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 K7 +0.006/-0.015", "{r}");
    // js6 is plus and minus half of 13: a half micrometre is kept
    let r = linear(
        &mut b,
        view,
        json!({"fit": "js6", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 js6 +0.0065/-0.0065", "{r}");
}

#[test]
fn the_limit_form_of_a_fit_writes_the_two_sizes() {
    let mut b = Bench::new("tol-iso-lim");
    let view = b.four_holes("tol-iso-lim");
    let r = linear(
        &mut b,
        view,
        json!({"fit": "H7", "tolerance": {"kind": "fit_limits"}}),
    );
    // 20 + 0.021 over 20 + 0
    assert_eq!(r["dimension"]["caption"], "H7 20.021/20", "{r}");
    let words = texts(&b.scene());
    assert_eq!(said(&words, "20.021").len(), 1);
    assert!(said(&words, "+0.021").is_empty());
    // g6: 19.993 over 19.98
    let r = linear(
        &mut b,
        view,
        json!({"fit": "g6", "tolerance": {"kind": "fit_limits"}}),
    );
    assert_eq!(r["dimension"]["caption"], "g6 19.993/19.98", "{r}");
}

#[test]
fn the_fit_deviations_follow_the_size_when_the_value_changes() {
    let mut b = Bench::new("tol-iso-size");
    b.plate(&[]);
    let view = b.top_view(2.0);
    // 20 on the plate is 40 on the sheet at 2:1; the size looked up is 20, not 40
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear", "points": [{"at": [-60.0, -40.0]}, {"at": [-20.0, -40.0]}],
               "fit": "H7", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 H7 +0.021/0", "{r}");
    // 60 across the plate is in the 50 to 80 range: IT7 is 30
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear", "points": [{"at": [-60.0, -50.0]}, {"at": [60.0, -50.0]}],
               "fit": "H7", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "60 H7 +0.03/0", "{r}");
    // at 10:1 the same 60 is 600 on the sheet, above the table's 500: it is the model size that
    // is looked up
    let mut c = Bench::new("tol-iso-size10");
    c.plate(&[]);
    let view = c.top_view(10.0);
    let r = c.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear", "points": [{"at": [-300.0, -50.0]}, {"at": [300.0, -50.0]}],
               "fit": "H7", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(r["dimension"]["caption"], "60 H7 +0.03/0", "{r}");
}

#[test]
fn a_fit_tolerance_that_the_table_cannot_give_is_refused() {
    let mut b = Bench::new("tol-iso-err");
    let view = b.four_holes("tol-iso-err");
    let id = linear(&mut b, view, json!({}))["annotation"]
        .as_i64()
        .unwrap();
    let set = |b: &mut Bench, args: Value| {
        let mut a = json!({"annotation": id});
        for (k, v) in args.as_object().unwrap() {
            a[k] = v.clone();
        }
        b.err("drawing.set_annotation", a)
    };
    let e = set(&mut b, json!({"tolerance": {"kind": "fit"}}));
    assert!(e.contains("needs the fit class"), "{e}");
    let e = set(&mut b, json!({"fit": "X7", "tolerance": {"kind": "fit"}}));
    assert!(e.contains("not a letter this table has"), "{e}");
    let e = set(&mut b, json!({"fit": "K9", "tolerance": {"kind": "fit"}}));
    assert!(e.contains("above IT8"), "{e}");
    let e = set(&mut b, json!({"fit": "H14", "tolerance": {"kind": "fit"}}));
    assert!(e.contains("IT4 to IT12"), "{e}");
    // nothing was put on it
    assert!(b.notes()[0].get("tolerance").is_none());
    // a fit that is on it already is enough
    b.ok(
        "drawing.set_annotation",
        json!({"annotation": id, "fit": "H8"}),
    );
    b.ok(
        "drawing.set_annotation",
        json!({"annotation": id, "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(b.notes()[0]["caption"], "20 H8 +0.033/0");
}

#[test]
fn a_tolerance_is_in_model_millimetres_whatever_the_scale() {
    let mut b = Bench::new("tol-scale");
    b.plate(&[]);
    let view = b.top_view(2.0);
    // 20 apart on the plate is 40 on the sheet at 2:1, and still reads 20 ±0.1
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear", "points": [{"at": [-60.0, -40.0]}, {"at": [-20.0, -40.0]}],
               "tolerance": {"kind": "symmetric", "plus": 0.1}}),
    );
    assert_eq!(r["dimension"]["caption"], "20 ±0.1", "{r}");
}

#[test]
fn a_dimension_takes_a_tolerance_afterwards_and_gives_it_back() {
    let mut b = Bench::new("tol-set");
    let view = b.four_holes("tol-set");
    let id = linear(&mut b, view, json!({}))["annotation"]
        .as_i64()
        .unwrap();
    b.ok(
        "drawing.set_annotation",
        json!({"annotation": id, "tolerance": {"kind": "deviation", "plus": 0.2, "minus": 0.1}, "fit": "h6"}),
    );
    assert_eq!(b.notes()[0]["caption"], "20 h6 +0.2/-0.1");
    // another change leaves it alone
    b.ok(
        "drawing.set_annotation",
        json!({"annotation": id, "suffix": " mm"}),
    );
    assert_eq!(b.notes()[0]["caption"], "20 mm h6 +0.2/-0.1");
    b.ok(
        "drawing.set_annotation",
        json!({"annotation": id, "tolerance": {"kind": "none"}, "fit": ""}),
    );
    assert_eq!(b.notes()[0]["caption"], "20 mm");
    assert!(b.notes()[0].get("tolerance").is_none());
}

#[test]
fn a_tolerance_that_means_nothing_is_refused() {
    let mut b = Bench::new("tol-err");
    let view = b.four_holes("tol-err");
    let id = linear(&mut b, view, json!({}))["annotation"]
        .as_i64()
        .unwrap();
    let set = |b: &mut Bench, tol: Value| {
        b.err(
            "drawing.set_annotation",
            json!({"annotation": id, "tolerance": tol}),
        )
    };
    let e = set(&mut b, json!({"kind": "symmetric"}));
    assert!(e.contains("needs `plus`"), "{e}");
    let e = set(
        &mut b,
        json!({"kind": "symmetric", "plus": 0.1, "minus": 0.2}),
    );
    assert!(e.contains("one number"), "{e}");
    let e = set(&mut b, json!({"kind": "symmetric", "plus": 0}));
    assert!(e.contains("more than zero"), "{e}");
    let e = set(&mut b, json!({"kind": "limits", "plus": 0, "minus": 0}));
    assert!(e.contains("upper limit must lie above"), "{e}");
    let e = set(
        &mut b,
        json!({"kind": "limits", "plus": -0.2, "minus": 0.1}),
    );
    assert!(e.contains("upper limit must lie above"), "{e}");
    let e = set(
        &mut b,
        json!({"kind": "deviation", "plus": -0.2, "minus": 0.1}),
    );
    assert!(e.contains("upper limit must lie above"), "{e}");
    let e = set(&mut b, json!({"kind": "wobbly", "plus": 0.1}));
    assert!(e.contains("wobbly") || e.contains("variant"), "{e}");
    // a fit is short; angles and notes take neither
    let e = b.err(
        "drawing.set_annotation",
        json!({"annotation": id, "fit": "a fit much too long"}),
    );
    assert!(e.contains("short text"), "{e}");
    let note = b.ok(
        "drawing.add_note",
        json!({"view": view, "kind": "note", "at": [0.0, 0.0], "text": "hi"}),
    )["annotation"]
        .as_i64()
        .unwrap();
    let e = b.err(
        "drawing.set_annotation",
        json!({"annotation": note, "tolerance": {"kind": "symmetric", "plus": 0.1}}),
    );
    assert!(
        e.contains("goes on a linear, aligned, radius, diameter or ordinate dimension"),
        "{e}"
    );
    assert!(e.contains("is a note"), "{e}");
    // nothing was changed by any of them
    assert_eq!(b.notes()[0]["caption"], "20");
}

#[test]
fn the_tolerance_arithmetic_is_in_the_model_and_not_the_painter() {
    // limits: nominal plus the upper deviation, nominal minus the lower
    let t = sf_drawing::Tolerance {
        kind: "limits".into(),
        plus: 0.25,
        minus: 0.5,
    };
    assert!((t.upper_limit(10.0) - 10.25).abs() < 1e-12);
    assert!((t.lower_limit(10.0) - 9.5).abs() < 1e-12);
    // symmetric: the one number both ways
    let s = sf_drawing::Tolerance {
        kind: "symmetric".into(),
        plus: 0.1,
        minus: 0.0,
    };
    assert!((s.upper_limit(10.0) - 10.1).abs() < 1e-12);
    assert!((s.lower_limit(10.0) - 9.9).abs() < 1e-12);
    // a dimension reads its tolerance at model size whatever the scale
    let mut n = sf_drawing::Annotation::new("linear");
    n.points = vec![vec![0.0, 0.0], vec![50.0, 0.0]];
    n.tolerance = Some(t);
    // 50 on the sheet at 2:1 is 25: limits 25.25 and 24.5
    assert_eq!(n.caption(2.0).as_str(), "25.25/24.5");
    let parts = n.caption_parts(2.0);
    assert_eq!(parts.main, "");
    assert_eq!(parts.stacked, ["25.25", "24.5"]);
    assert!(parts.full_size);
    // the same numbers as a deviation: +0.25 over -0.5 after the 25
    n.tolerance = Some(sf_drawing::Tolerance {
        kind: "deviation".into(),
        ..n.tolerance.clone().unwrap()
    });
    assert_eq!(n.caption(2.0).as_str(), "25 +0.25/-0.5");
    let parts = n.caption_parts(2.0);
    assert_eq!(parts.main, "25");
    assert_eq!(parts.stacked, ["+0.25", "-0.5"]);
    assert!(!parts.full_size);
}

// ------------------------------------------------------------------ tables

/// The sheet text of a table's rows as the scene writes them, top row first.
fn rows_of(scene: &Scene, rows: &[Vec<&str>], baselines: &[f64]) -> bool {
    let words = texts(scene);
    rows.iter().zip(baselines).all(|(row, y)| {
        row.iter()
            .all(|cell| words.iter().any(|w| w.text == *cell && near(w.at.1, *y)))
    })
}

#[test]
fn the_hole_table_lists_every_hole_with_its_place_from_the_corner() {
    let mut b = Bench::new("holes");
    let view = b.four_holes("holes");
    let r = b.ok(
        "drawing.add_hole_table",
        json!({"view": view, "at": [300.0, 200.0], "title": "HOLES"}),
    );
    // reading order from the top row, left to right; the datum is the corner of the plate
    let want = json!([
        ["A1", "10", "30", "Ø6.6", "4"],
        ["A2", "50", "30", "Ø6.6", "4"],
        ["A3", "10", "10", "Ø6.6", "4"],
        ["A4", "50", "10", "Ø6.6", "4"]
    ]);
    assert_eq!(r["rows"], want, "{r}");
    assert_eq!(r["origin"], json!([-30.0, -20.0]));
    // the tags are written beside the holes in the view, each at its own hole
    let tags = r["tags"].as_array().unwrap();
    assert_eq!(tags.len(), 4);
    let notes = b.notes();
    assert_eq!(notes.len(), 4);
    let mut found: Vec<(String, i64, i64)> = notes
        .iter()
        .map(|n| {
            assert_eq!(n["kind"], "note");
            assert_eq!(n["table"], r["table"]);
            (
                n["caption"].as_str().unwrap().to_owned(),
                n["points"][0][0].as_f64().unwrap().round() as i64,
                n["points"][0][1].as_f64().unwrap().round() as i64,
            )
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("A1".to_owned(), -20, 10),
            ("A2".to_owned(), 20, 10),
            ("A3".to_owned(), -20, -10),
            ("A4".to_owned(), 20, -10)
        ]
    );
    // the table on the sheet: a title row, the headings and the four rows, 7 millimetres each.
    // Bottom left at (300, 200), so the rows' baselines are 2.45 over the bottom of each: 3 tall
    // text in 7 tall rows is 2 clear below it, and a sixth of the text's height more
    let scene = b.scene();
    let words = texts(&scene);
    assert!(!said(&words, "HOLES").is_empty());
    let baselines = [221.0 + 2.45, 214.0 + 2.45, 207.0 + 2.45, 200.0 + 2.45];
    let rows: Vec<Vec<&str>> = vec![
        vec!["A1", "10", "30", "Ø6.6", "4"],
        vec!["A2", "50", "30", "Ø6.6", "4"],
        vec!["A3", "10", "10", "Ø6.6", "4"],
        vec!["A4", "50", "10", "Ø6.6", "4"],
    ];
    assert!(rows_of(&scene, &rows, &baselines));
    // the headings are one row up, the title one more
    assert!(rows_of(
        &scene,
        &[vec!["TAG", "X", "Y", "DIA", "QTY"]],
        &[228.0 + 2.45]
    ));
    assert!(near(said(&words, "HOLES")[0].at.1, 235.0 + 2.45));
    // the frame is 6 rows tall and as wide as the widths given
    let widths: f64 = r["holes"]["widths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_f64().unwrap())
        .sum();
    let frame = scene
        .items
        .iter()
        .find_map(|i| match i {
            Item::Rect { a, b, pen, .. }
                if near(pen.width, 0.7)
                    && near(a.0.min(b.0), 300.0)
                    && near(a.1.min(b.1), 200.0) =>
            {
                Some((*a, *b))
            }
            _ => None,
        })
        .expect("the table's frame");
    assert!(
        near((frame.1.0 - frame.0.0).abs(), widths),
        "{frame:?} {widths}"
    );
    assert!(near((frame.1.1 - frame.0.1).abs(), 42.0), "{frame:?}");
}

#[test]
fn holes_of_one_size_share_a_letter_and_the_largest_size_is_a() {
    let mut b = Bench::new("holes2");
    b.plate(&[
        (10.0, 10.0, 4.0),
        (50.0, 10.0, 6.6),
        (30.0, 30.0, 4.0),
        (30.0, 10.0, 8.0),
        (10.0, 30.0, 6.6),
    ]);
    let view = b.top_view(1.0);
    let r = b.ok("drawing.add_hole_table", json!({"view": view}));
    // 8 is A, 6.6 is B (two of them), 4 is C (two); within a size the top row first, then left to right
    assert_eq!(
        r["rows"],
        json!([
            ["A1", "30", "10", "Ø8", "1"],
            ["B1", "10", "30", "Ø6.6", "2"],
            ["B2", "50", "10", "Ø6.6", "2"],
            ["C1", "30", "30", "Ø4", "2"],
            ["C2", "10", "10", "Ø4", "2"]
        ]),
        "{r}"
    );
    let tags: Vec<String> = b
        .notes()
        .iter()
        .map(|n| n["caption"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(tags.len(), 5);
    for t in ["A1", "B1", "B2", "C1", "C2"] {
        assert!(tags.contains(&t.to_owned()), "{tags:?}");
    }
}

#[test]
fn the_hole_table_datum_can_be_moved_and_the_scale_does_not_change_the_numbers() {
    let mut b = Bench::new("holes3");
    b.plate(&[(10.0, 10.0, 6.6), (50.0, 30.0, 6.6)]);
    let view = b.top_view(0.5);
    // half size: the holes are at (-10, -5) and (10, 5) on the view. From the middle of the view
    // they are 20 left and 10 down, and 20 right and 10 up, at model size
    let r = b.ok(
        "drawing.add_hole_table",
        json!({"view": view, "origin": [0.0, 0.0], "tags": false}),
    );
    assert_eq!(
        r["rows"],
        json!([
            ["A1", "20", "10", "Ø6.6", "2"],
            ["A2", "-20", "-10", "Ø6.6", "2"]
        ]),
        "{r}"
    );
    assert_eq!(r["tags"], json!([]));
    assert!(b.notes().is_empty(), "no tags were asked for");
}

#[test]
fn a_view_with_no_circles_has_no_hole_table() {
    let mut b = Bench::new("holes-err");
    b.plate(&[(10.0, 10.0, 6.6)]);
    b.ok("drawing.new", json!({}));
    let side = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "plate.sforge", "orientation": "front", "at": [200, 150]}),
    )["view"]
        .as_i64()
        .unwrap();
    let e = b.err("drawing.add_hole_table", json!({"view": side}));
    assert!(e.contains("has no complete circle to list"), "{e}");
    let e = b.err("drawing.add_hole_table", json!({"view": 77}));
    assert!(e.contains("There is no view `77`"), "{e}");
    assert!(b.info()["tables"].as_array().unwrap().is_empty());
}

#[test]
fn taking_a_hole_table_off_takes_its_tags_and_undo_brings_them_back() {
    let mut b = Bench::new("holes-rm");
    let view = b.four_holes("holes-rm");
    let id = b.ok("drawing.add_hole_table", json!({"view": view}))["table"]
        .as_i64()
        .unwrap();
    // a note of the user's own stays
    b.ok(
        "drawing.add_note",
        json!({"view": view, "kind": "note", "at": [0.0, 0.0], "text": "mine"}),
    );
    assert_eq!(b.notes().len(), 5);
    b.ok("drawing.remove_annotation", json!({"id": id}));
    assert_eq!(b.notes().len(), 1);
    assert_eq!(b.notes()[0]["caption"], "mine");
    assert!(b.info()["tables"].as_array().unwrap().is_empty());
    assert!(!texts(&b.scene()).iter().any(|t| t.text == "HOLE TABLE"));
    let e = b.err("drawing.remove_annotation", json!({"id": id}));
    assert!(e.contains("nothing numbered"), "{e}");
    b.ok("session.undo", json!({}));
    assert_eq!(b.notes().len(), 5);
    assert_eq!(b.info()["tables"].as_array().unwrap().len(), 1);
    assert!(texts(&b.scene()).iter().any(|t| t.text == "HOLE TABLE"));
}

#[test]
fn a_revision_table_has_a_row_for_each_revision_in_the_top_corner() {
    let mut b = Bench::new("rev");
    b.four_holes("rev");
    let r = b.ok(
        "drawing.add_revision_table",
        json!({"rows": [
            {"rev": "A", "description": "First issue", "date": "2026-01-05", "by": "AB"},
            {"rev": "B", "description": "Holes moved 2 mm", "date": "2026-02-11", "by": "CD"}]}),
    );
    assert_eq!(
        r["revisions"]["rows"],
        json!([
            ["A", "First issue", "2026-01-05", "AB"],
            ["B", "Holes moved 2 mm", "2026-02-11", "CD"]
        ])
    );
    assert_eq!(
        r["revisions"]["columns"],
        json!(["REV", "DESCRIPTION", "DATE", "BY"])
    );
    assert_eq!(r["revisions"]["title"], "REVISIONS");
    // by the top right corner of the frame (410, 287): 4 rows of 7 hang from it
    assert_eq!(r["revisions"]["corner"], "top-right");
    assert_eq!(r["revisions"]["at"], json!([410.0, 287.0]));
    let scene = b.scene();
    let words = texts(&scene);
    for (cell, y) in [
        ("REVISIONS", 280.0 + 2.45),
        ("DESCRIPTION", 273.0 + 2.45),
        ("First issue", 266.0 + 2.45),
        ("Holes moved 2 mm", 259.0 + 2.45),
    ] {
        assert!(said(&words, cell).iter().any(|w| near(w.at.1, y)), "{cell}");
    }
    // a second table goes under it, 4 clear
    let r2 = b.ok(
        "drawing.add_custom_table",
        json!({"columns": ["A"], "rows": [["x"]]}),
    );
    assert_eq!(r2["custom"]["at"], json!([410.0, 287.0 - 28.0 - 4.0]));
}

#[test]
fn a_custom_table_is_where_it_is_told_with_the_widths_it_is_given() {
    let mut b = Bench::new("custom");
    b.four_holes("custom");
    let r = b.ok(
        "drawing.add_custom_table",
        json!({"columns": ["PART", "QTY"], "rows": [["Bolt", 4], ["Nut", "8"], ["Washer"]],
               "position": [100.0, 50.0], "widths": [40.0, 20.0], "title": "FASTENERS"}),
    );
    assert_eq!(
        r["custom"]["rows"],
        json!([["Bolt", "4"], ["Nut", "8"], ["Washer", ""]])
    );
    assert_eq!(r["custom"]["size"], json!([60.0, 35.0]));
    let scene = b.scene();
    let words = texts(&scene);
    // 5 rows of 7 from (100, 50): the title on the top row, then the headings, then the rows
    for (cell, x, y, align) in [
        ("FASTENERS", 130.0, 78.0 + 2.45, "centre"),
        ("PART", 101.6, 71.0 + 2.45, "left"),
        ("QTY", 141.6, 71.0 + 2.45, "left"),
        ("Bolt", 101.6, 64.0 + 2.45, "left"),
        ("4", 141.6, 64.0 + 2.45, "left"),
        ("Washer", 101.6, 50.0 + 2.45, "left"),
    ] {
        let found = said(&words, cell);
        assert_eq!(found.len(), 1, "{cell}");
        assert!(
            near(found[0].at.0, x) && near(found[0].at.1, y),
            "{cell} at {:?}",
            found[0].at
        );
        assert_eq!(found[0].align, align, "{cell}");
    }
    assert!(said(&words, "").is_empty());
    // a line under each row, the column line between PART and QTY stopping under the title
    let thin = lines(&scene, INK, DIM);
    for y in [57.0, 64.0, 71.0, 78.0] {
        assert!(
            has_line(&thin, (100.0, y), (160.0, y)),
            "row line at {y}: {thin:?}"
        );
    }
    assert!(has_line(&thin, (140.0, 50.0), (140.0, 78.0)), "{thin:?}");
    // corners: placed by its top left the table hangs below the point
    let r = b.ok(
        "drawing.add_custom_table",
        json!({"columns": ["X"], "rows": [["1"]], "at": [10.0, 100.0], "corner": "top-left", "widths": [10.0]}),
    );
    assert_eq!(r["custom"]["corner"], "top-left");
    assert!(
        said(&texts(&b.scene()), "1")
            .iter()
            .any(|w| near(w.at.1, 86.0 + 2.45))
    );
}

#[test]
fn a_table_wide_enough_for_its_longest_cell_when_no_widths_are_given() {
    let mut b = Bench::new("custom-w");
    b.four_holes("custom-w");
    let r = b.ok(
        "drawing.add_custom_table",
        json!({"columns": ["N", "NOTE"], "rows": [["1", "a rather long remark about the plate"]], "at": [20.0, 20.0]}),
    );
    let w = r["custom"]["widths"].as_array().unwrap();
    assert!(w[0].as_f64().unwrap() >= 10.0);
    // 36 characters of 3 mm lettering are well over 40 mm
    assert!(w[1].as_f64().unwrap() > 40.0, "{w:?}");
    let all = b.scene();
    assert!(
        texts(&all)
            .iter()
            .any(|t| t.text.starts_with("a rather long remark"))
    );
}

#[test]
fn what_cannot_be_a_table_is_said_in_words() {
    let mut b = Bench::new("custom-err");
    b.four_holes("custom-err");
    let e = b.err("drawing.add_custom_table", json!({"columns": []}));
    assert!(e.contains("at least one column"), "{e}");
    let e = b.err(
        "drawing.add_custom_table",
        json!({"columns": ["A"], "rows": [["1", "2"]]}),
    );
    assert!(
        e.contains("Row 1 has 2 cells and the table has 1 columns"),
        "{e}"
    );
    let e = b.err(
        "drawing.add_custom_table",
        json!({"columns": ["A", "B"], "widths": [10.0]}),
    );
    assert!(
        e.contains("`widths` has 1 numbers and the table has 2 columns"),
        "{e}"
    );
    let e = b.err(
        "drawing.add_custom_table",
        json!({"columns": ["A"], "widths": [0.0]}),
    );
    assert!(e.contains("above zero"), "{e}");
    let e = b.err(
        "drawing.add_custom_table",
        json!({"columns": ["A"], "corner": "middle"}),
    );
    assert!(e.contains("`bottom-right`"), "{e}");
    let e = b.err(
        "drawing.add_custom_table",
        json!({"columns": ["A"], "row_height": 0}),
    );
    assert!(e.contains("`row_height`"), "{e}");
    assert!(b.info()["tables"].as_array().unwrap().is_empty());
}

#[test]
fn a_table_is_changed_with_the_command_that_changes_the_other_notes() {
    let mut b = Bench::new("custom-set");
    b.four_holes("custom-set");
    let id = b.ok(
        "drawing.add_custom_table",
        json!({"columns": ["A", "B"], "rows": [["1", "2"]], "at": [100.0, 50.0], "widths": [10.0, 10.0]}),
    )["table"]
        .as_i64()
        .unwrap();
    b.ok(
        "drawing.set_annotation",
        json!({"annotation": id, "at": [200.0, 60.0], "title": "T", "rows": [["x", "y"], ["z"]],
               "corner": "bottom-right"}),
    );
    let t = b.info()["tables"][0].clone();
    assert_eq!(t["at"], json!([200.0, 60.0]));
    assert_eq!(t["corner"], "bottom-right");
    assert_eq!(t["title"], "T");
    assert_eq!(t["rows"], json!([["x", "y"], ["z", ""]]));
    // new rows were measured: the widths are as wide as they need to be, 10 at least
    assert_eq!(t["widths"].as_array().unwrap().len(), 2);
    // growing the columns pads the rows
    b.ok(
        "drawing.set_annotation",
        json!({"annotation": id, "columns": ["A", "B", "C"], "widths": [10.0, 10.0, 12.0]}),
    );
    assert_eq!(
        b.info()["tables"][0]["rows"],
        json!([["x", "y", ""], ["z", "", ""]])
    );
    let e = b.err(
        "drawing.set_annotation",
        json!({"annotation": id, "widths": [10.0]}),
    );
    assert!(e.contains("`widths` has 1 numbers"), "{e}");
    let e = b.err(
        "drawing.set_annotation",
        json!({"annotation": id, "columns": []}),
    );
    assert!(e.contains("at least one column"), "{e}");
    let e = b.err(
        "drawing.set_annotation",
        json!({"annotation": 999, "title": "x"}),
    );
    assert!(e.contains("There is no annotation 999"), "{e}");
}

// ------------------------------------------------------------------ the files

/// Everything of the sheet that carries the new things, so they can be compared before and after
/// a save.
fn markup_of(b: &mut Bench) -> (Value, Value) {
    let s = b.info();
    (s["annotations"].clone(), s["tables"].clone())
}

fn everything(b: &mut Bench, view: i64) {
    b.ok("drawing.auto_centremarks", json!({"view": view}));
    b.ok(
        "drawing.add_centreline",
        json!({"view": view, "through": [[-30.0, 0.0], [30.0, 0.0]]}),
    );
    b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-10.0, -20.0]}, {"at": [10.0, -20.0]}], "direction": "horizontal"}),
    );
    b.ok(
        "drawing.add_chain_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-10.0, -20.0]}, {"at": [30.0, -20.0]}], "direction": "horizontal",
               "spacing": -10.0}),
    );
    b.ok(
        "drawing.add_ordinate_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-20.0, -10.0]}, {"at": [20.0, -10.0]}], "direction": "horizontal"}),
    );
    b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [-16.7, -10.0]}),
    );
    linear(
        b,
        view,
        json!({"tolerance": {"kind": "deviation", "plus": 0.2, "minus": 0.1}, "fit": "H7"}),
    );
    b.ok(
        "drawing.add_hole_table",
        json!({"view": view, "at": [300.0, 200.0]}),
    );
    b.ok(
        "drawing.add_revision_table",
        json!({"rows": [{"rev": "A", "description": "First issue", "date": "2026-01-05", "by": "AB"}]}),
    );
    b.ok(
        "drawing.add_custom_table",
        json!({"columns": ["P", "Q"], "rows": [["a", 1]], "at": [20.0, 20.0]}),
    );
}

#[test]
fn all_of_it_is_saved_and_comes_back_as_it_was() {
    let mut b = Bench::new("save");
    let view = b.four_holes("save");
    everything(&mut b, view);
    let before = markup_of(&mut b);
    assert!(before.0.as_array().unwrap().len() > 15);
    assert_eq!(before.1.as_array().unwrap().len(), 3);
    let scene_before = b.scene();
    let doc = b.s.active().unwrap().to_owned();
    let saved = b.ok(
        "document.save",
        json!({"doc": doc, "path": "plate-drawing", "overwrite": true}),
    );
    let path = saved["path"].as_str().unwrap().to_owned();
    b.ok("document.close", json!({"doc": doc}));
    let opened = b.ok("document.open", json!({"path": path}));
    assert_eq!(opened["kind"], "drawing", "{opened}");
    assert_eq!(markup_of(&mut b), before);
    // and it is drawn the same
    let scene_after = b.scene();
    assert_eq!(scene_after.items.len(), scene_before.items.len());
    assert_eq!(scene_after, scene_before);
}

#[test]
fn a_file_written_before_these_things_existed_has_none_of_their_members() {
    let mut b = Bench::new("compat");
    let view = b.four_holes("compat");
    // a dimension with nothing new on it is written as it always was
    linear(&mut b, view, json!({}));
    let doc = b.s.active().unwrap().to_owned();
    b.ok(
        "document.save",
        json!({"doc": doc, "path": "old.sdraw", "overwrite": true}),
    );
    let (_, entry) = b.s.entry(Some(&doc)).unwrap();
    let sheet = &entry.doc.model["sheets"][0];
    assert!(sheet.get("tables").is_none(), "{sheet}");
    let note = sheet["annotations"][0].as_object().unwrap();
    for key in ["axis", "tolerance", "fit", "owner"] {
        assert!(!note.contains_key(key), "{key} written for nothing");
    }
}

#[test]
fn undo_takes_back_each_thing_in_one_step() {
    let mut b = Bench::new("undo");
    let view = b.four_holes("undo");
    b.ok("drawing.auto_centremarks", json!({"view": view}));
    assert_eq!(b.notes().len(), 4);
    b.ok("session.undo", json!({}));
    assert!(b.notes().is_empty(), "the four marks go in one step");
    b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
        "points": [{"at": [-10.0, -20.0]}, {"at": [10.0, -20.0]}], "direction": "horizontal"}),
    );
    assert_eq!(b.notes().len(), 2);
    b.ok("session.undo", json!({}));
    assert!(b.notes().is_empty());
    b.ok("session.redo", json!({}));
    assert_eq!(b.notes().len(), 2);
    b.ok("drawing.add_custom_table", json!({"columns": ["A"]}));
    b.ok("session.undo", json!({}));
    assert!(b.info()["tables"].as_array().unwrap().is_empty());
}

#[test]
fn the_new_things_are_removed_with_the_command_that_removes_the_others() {
    let mut b = Bench::new("remove");
    let view = b.four_holes("remove");
    everything(&mut b, view);
    let ids: Vec<i64> = b
        .notes()
        .iter()
        .map(|n| n["id"].as_i64().unwrap())
        .collect();
    let tables: Vec<i64> = b.info()["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    for id in ids.iter().chain(&tables) {
        // a tag that went with its table is not there to be removed
        let v = b.run("drawing.remove_annotation", json!({"id": id}));
        if v["ok"] != json!(true) {
            assert_eq!(v["error"]["code"], "unknown_annotation", "{v}");
        }
    }
    assert!(b.notes().is_empty());
    assert!(b.info()["tables"].as_array().unwrap().is_empty());
}

#[test]
fn the_svg_has_the_marks_the_dimensions_and_the_table_text_where_they_are() {
    let mut b = Bench::new("svg");
    let view = b.four_holes("svg");
    b.ok("drawing.auto_centremarks", json!({"view": view}));
    b.ok(
        "drawing.add_baseline_dimensions",
        json!({"view": view, "origin": {"at": [-30.0, -20.0]},
               "points": [{"at": [-10.0, -20.0]}, {"at": [10.0, -20.0]}], "direction": "horizontal"}),
    );
    b.ok(
        "drawing.add_hole_table",
        json!({"view": view, "at": [300.0, 200.0]}),
    );
    let svg = b.svg("t.svg");
    let svg_texts = parse_texts(&svg);
    // the baseline values: baselines at the sheet's y 139.2 and 147.2, which is 297 - y in SVG
    for (t, y) in [("20", 297.0 - 139.2), ("40", 297.0 - 147.2)] {
        assert!(
            svg_texts.iter().any(|s| s.text == t && near(s.y, y)),
            "{t} at {y} in {svg_texts:?}"
        );
    }
    // the table's cells, each on the baseline of its row (297 - 200 - 2.45 - 7 k)
    let first = 297.0 - (221.0 + 2.45);
    for (cell, row) in [("A1", 0.0), ("A2", 1.0), ("A3", 2.0), ("A4", 3.0)] {
        let found: Vec<&SvgText> = svg_texts
            .iter()
            .filter(|s| s.text == cell && near(s.y, first + 7.0 * row))
            .collect();
        // the tag in the table and the tag by the hole share a text; the one in the table is left
        // aligned 1.6 in from the table's edge
        assert!(found.iter().any(|s| near(s.x, 301.6)), "{cell}: {found:?}");
    }
    // the tag beside a hole: A3 is the hole at (-20, -10) on the view, the sheet's (180, 140);
    // its tag starts at 3.3 * 0.7071 + 0.8 = 3.13 right of the centre and 1.2 over the baseline
    let tag = 3.3 * std::f64::consts::FRAC_1_SQRT_2 + 0.8;
    assert!(
        svg_texts.iter().any(|s| s.text == "A3"
            && near(s.x, 180.0 + tag)
            && near(s.y, 297.0 - (140.0 + tag + 1.2))),
        "{svg_texts:?}"
    );
    // a numeric cell is centred in its column: X of the first row ("10") has the middle of its
    // text at the middle of the second column
    let widths = parse_widths(&mut b);
    let centre = 300.0 + widths[0] + widths[1] / 2.0;
    let x10 = svg_texts
        .iter()
        .find(|s| s.text == "10" && near(s.y, first))
        .expect("the X of A1");
    let half = x10.text.chars().count() as f64 * 0.556 * x10.size / 2.0;
    assert!(
        (x10.x + half - centre).abs() < 0.3,
        "{} + {half} against {centre}",
        x10.x
    );
    // the centre marks: eight dashed lines of the centre pen's 0.18
    let dashed = svg
        .lines()
        .filter(|l| {
            l.starts_with("<line ")
                && l.contains("stroke-width=\"0.18\"")
                && l.contains("stroke-dasharray")
        })
        .count();
    assert_eq!(dashed, 8);
}

fn parse_widths(b: &mut Bench) -> Vec<f64> {
    b.info()["tables"][0]["widths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_f64().unwrap())
        .collect()
}

#[derive(Debug)]
struct SvgText {
    text: String,
    x: f64,
    y: f64,
    size: f64,
}

fn parse_texts(svg: &str) -> Vec<SvgText> {
    let attr = |line: &str, name: &str| -> Option<f64> {
        let key = format!(" {name}=\"");
        let from = line.find(&key)? + key.len();
        line[from..].split('"').next()?.parse().ok()
    };
    svg.lines()
        .filter(|l| l.starts_with("<text "))
        .filter_map(|l| {
            let body = l.split_once('>')?.1.strip_suffix("</text>")?;
            Some(SvgText {
                text: body
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&quot;", "\"")
                    .replace("&amp;", "&"),
                x: attr(l, "x")?,
                y: attr(l, "y")?,
                size: attr(l, "font-size")?,
            })
        })
        .collect()
}

#[test]
fn the_pdf_carries_the_text_of_the_new_things() {
    let mut b = Bench::new("pdf");
    let view = b.four_holes("pdf");
    b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [-16.7, -10.0]}),
    );
    linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "symmetric", "plus": 0.1}}),
    );
    b.ok(
        "drawing.add_hole_table",
        json!({"view": view, "at": [300.0, 200.0]}),
    );
    b.ok(
        "drawing.export_pdf",
        json!({"path": "t.pdf", "overwrite": true}),
    );
    let bytes = std::fs::read(b.dir.join("t.pdf")).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    // the diameter sign and the plus-minus sign are the single bytes the standard fonts use for them
    assert!(has(b"(\xD86.6 THRU) Tj"), "the hole note");
    assert!(has(b"(20 \xB10.1) Tj"), "the tolerance");
    assert!(has(b"(A1) Tj") && has(b"(HOLE TABLE) Tj"), "the table");
}

/// An R12 file read as its entities: the kind, the layer and the codes with their values.
type Entity = (String, String, Vec<(i32, String)>);

fn entities(text: &str) -> Vec<Entity> {
    let lines: Vec<&str> = text.lines().collect();
    let mut pairs = Vec::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        pairs.push((
            lines[i].trim().parse::<i32>().unwrap_or(-1),
            lines[i + 1].to_owned(),
        ));
        i += 2;
    }
    let mut out = Vec::new();
    let start = pairs
        .iter()
        .position(|p| p.0 == 2 && p.1 == "ENTITIES")
        .unwrap_or(0);
    let mut current: Option<Entity> = None;
    for p in &pairs[start..] {
        if p.0 == 0 {
            if let Some(c) = current.take() {
                out.push(c);
            }
            if p.1 == "ENDSEC" {
                break;
            }
            current = Some((p.1.clone(), String::new(), Vec::new()));
        } else if let Some(c) = current.as_mut() {
            if p.0 == 8 {
                c.1 = p.1.clone();
            }
            c.2.push(p.clone());
        }
    }
    out
}

fn code(e: &Entity, c: i32) -> f64 {
    e.2.iter().find(|p| p.0 == c).unwrap().1.parse().unwrap()
}

#[test]
fn the_dxf_has_the_new_things_as_lines_and_text_on_layers_of_their_own() {
    let mut b = Bench::new("dxf");
    let view = b.four_holes("dxf");
    b.ok(
        "drawing.add_centremark",
        json!({"view": view, "at": [-16.7, -10.0]}),
    );
    b.ok(
        "drawing.add_hole_note",
        json!({"view": view, "at": [-16.7, -10.0]}),
    );
    linear(
        &mut b,
        view,
        json!({"tolerance": {"kind": "symmetric", "plus": 0.1}}),
    );
    b.ok(
        "drawing.add_hole_table",
        json!({"view": view, "at": [300.0, 200.0]}),
    );
    b.ok(
        "drawing.export_dxf",
        json!({"path": "t.dxf", "overwrite": true}),
    );
    let text = std::fs::read_to_string(b.dir.join("t.dxf")).unwrap();
    let all = entities(&text);
    // the centre mark: two lines on the CENTRE layer, 12.6 long, crossing at the hole's centre
    let marks: Vec<_> = all
        .iter()
        .filter(|e| e.0 == "LINE" && e.1 == "CENTRE")
        .collect();
    assert_eq!(marks.len(), 2);
    for m in &marks {
        let len = (code(m, 11) - code(m, 10)).hypot(code(m, 21) - code(m, 20));
        assert!(near(len, 12.6), "{len}");
    }
    assert!(
        marks.iter().any(|m| near(code(m, 10), 173.7)
            && near(code(m, 20), 140.0)
            && near(code(m, 11), 186.3))
    );
    // the diameter and plus-minus signs are written the way R12 spells them
    let words: Vec<(String, String)> = all
        .iter()
        .filter(|e| e.0 == "TEXT")
        .map(|e| {
            (
                e.1.clone(),
                e.2.iter().find(|p| p.0 == 1).unwrap().1.clone(),
            )
        })
        .collect();
    assert!(
        words.contains(&("ANNOTATION".into(), "%%c6.6 THRU".into())),
        "{words:?}"
    );
    assert!(
        words.contains(&("ANNOTATION".into(), "20 %%p0.1".into())),
        "{words:?}"
    );
    // the table: its text and its lines on the TABLE layer, tags by the holes on ANNOTATION
    for cell in ["HOLE TABLE", "TAG", "A1", "A4", "%%c6.6"] {
        assert!(
            words.contains(&("TABLE".into(), cell.into())),
            "{cell} in {words:?}"
        );
    }
    assert!(words.contains(&("ANNOTATION".into(), "A1".into())));
    // the tag of the hole at (-20, 10) on the view, the sheet's (180, 160), is written as it is
    // drawn: 3.13 up and to the right, and 1.2 over the baseline
    let tag = 3.3 * std::f64::consts::FRAC_1_SQRT_2 + 0.8;
    assert!(
        all.iter().any(|e| e.0 == "TEXT"
            && e.1 == "ANNOTATION"
            && e.2.iter().any(|p| p.0 == 1 && p.1 == "A1")
            && near(code(e, 10), 180.0 + tag)
            && near(code(e, 20), 160.0 + tag + 1.2)),
        "{words:?}"
    );
    // the hole note's leader and the three sides of its arrow head are lines; no polylines, which
    // an R12 file does not have
    assert!(
        all.iter()
            .filter(|e| e.0 == "LINE" && e.1 == "ANNOTATION")
            .count()
            >= 4
    );
    assert!(!all.iter().any(|e| e.0.contains("POLYLINE")));
    // a frame of four lines, one line under each of the six rows but the last, a line between
    // each pair of columns beside them: 4 + 5 + 4
    let table_lines = all
        .iter()
        .filter(|e| e.0 == "LINE" && e.1 == "TABLE")
        .count();
    assert_eq!(table_lines, 4 + 5 + 4, "frame, rows, columns");
}

#[test]
fn a_note_of_the_older_kinds_goes_into_the_dxf_as_its_words_alone() {
    let mut b = Bench::new("dxf-old");
    let view = b.four_holes("dxf-old");
    // a plain dimension and a plain centre mark, as they were before the newer ones
    linear(&mut b, view, json!({}));
    b.ok(
        "drawing.add_note",
        json!({"view": view, "kind": "centre_mark", "at": [0.0, 0.0]}),
    );
    b.ok(
        "drawing.export_dxf",
        json!({"path": "old.dxf", "overwrite": true}),
    );
    let all = entities(&std::fs::read_to_string(b.dir.join("old.dxf")).unwrap());
    assert!(
        !all.iter()
            .any(|e| e.0 == "LINE" && (e.1 == "ANNOTATION" || e.1 == "CENTRE")),
        "no lines of notes"
    );
    assert!(all.iter().any(|e| e.0 == "TEXT"
        && e.1 == "ANNOTATION"
        && e.2.iter().any(|p| p.0 == 1 && p.1 == "20")));
}

// ------------------------------------------------------------ diameter and radius dimensions

/// A diameter or radius dimension from two points given on the view, and the number it reads.
fn round_dim(b: &mut Bench, view: i64, kind: &str, centre: [f64; 2], edge: [f64; 2]) -> String {
    let r = b.ok(
        "drawing.add_dimension",
        json!({"view": view, "kind": kind,
               "points": [{"at": centre}, {"at": edge}]}),
    );
    r["dimension"]["caption"].as_str().unwrap().to_owned()
}

#[test]
fn a_diameter_dimension_reads_the_true_diameter_of_the_circle_at_every_scale() {
    for scale in [1.0, 0.5, 2.0] {
        let mut b = Bench::new(&format!("diam-{scale}"));
        b.plate(&[(30.0, 20.0, 38.0)]);
        let view = b.top_view(scale);
        // the circle: centre at the view's middle (30, 20 of the plate), radius 19 mm in the
        // model, so 19 * scale on the sheet
        let r = 19.0 * scale;
        // clicks exactly on the centre and on the rim
        assert_eq!(
            round_dim(&mut b, view, "diameter", [0.0, 0.0], [r, 0.0]),
            "\u{2300}38",
            "exact, scale {scale}"
        );
        // clicks a person makes by eye: the middle 3 mm off, the rim 1 mm off the circle
        assert_eq!(
            round_dim(
                &mut b,
                view,
                "diameter",
                [3.0, -2.0],
                [0.0, r + 1.0 * scale]
            ),
            "\u{2300}38",
            "by eye, scale {scale}"
        );
        // the radius is half of it
        assert_eq!(
            round_dim(&mut b, view, "radius", [3.0, -2.0], [-r - 1.0 * scale, 0.5]),
            "R19",
            "radius, scale {scale}"
        );
    }
}

#[test]
fn a_diameter_on_the_second_view_of_the_standard_views_reads_the_true_diameter() {
    let mut b = Bench::new("diam-standard");
    b.plate(&[(30.0, 20.0, 38.0)]);
    b.ok("drawing.new", json!({"title": "Plate"}));
    let r = b.ok(
        "drawing.add_standard_views",
        json!({"file": "plate.sforge", "orientation": "front"}),
    );
    // View2 is the projected view below the front one: the plate from above
    let views = r["sheets"][0]["views"].as_array().unwrap().clone();
    let v2 = views.iter().find(|v| v["name"] == "View2").unwrap();
    let scale = v2["scale"].as_f64().unwrap();
    assert_eq!(scale, 2.0, "the sheet fits the plate at 2:1");
    let view = v2["id"].as_i64().unwrap();
    let r = 19.0 * scale;
    assert_eq!(
        round_dim(&mut b, view, "diameter", [0.0, 0.0], [0.0, -r]),
        "\u{2300}38"
    );
    // the middle clicked 5 mm off and the rim 2 mm outside the circle
    assert_eq!(
        round_dim(&mut b, view, "diameter", [-5.0, 4.0], [r + 2.0, 1.0]),
        "\u{2300}38"
    );
}

// ------------------------------------------------------------------ wave 3C: a fit of two classes

// ISO 286 for 20 mm (range 18 to 30): H7 is +21 over 0, g6 is -7 over -20, p6 is +35 over +22.
#[test]
fn a_fit_of_hole_and_shaft_writes_both_classes_with_their_limits() {
    let mut b = Bench::new("tol-pair");
    let view = b.four_holes("tol-pair");
    let r = linear(
        &mut b,
        view,
        json!({"fit": "H7/g6", "tolerance": {"kind": "fit"}}),
    );
    assert_eq!(
        r["dimension"]["caption"], "20 H7/g6 H7 +0.021/0; g6 -0.007/-0.02",
        "{r}"
    );
    let words = texts(&b.scene());
    assert_eq!(said(&words, "H7 +0.021/0").len(), 1);
    assert_eq!(said(&words, "g6 -0.007/-0.02").len(), 1);
    // the limits themselves: 20.021 over 20 for the hole, 19.993 over 19.98 for the shaft
    let r = linear(
        &mut b,
        view,
        json!({"fit": "H7/p6", "tolerance": {"kind": "fit_limits"}}),
    );
    assert_eq!(
        r["dimension"]["caption"], "H7/p6 H7 20.021/20; p6 20.035/20.022",
        "{r}"
    );
    // the shaft first, two holes and a class the table lacks are refused
    let id = linear(&mut b, view, json!({}))["annotation"]
        .as_i64()
        .unwrap();
    for (fit, why) in [
        ("g6/H7", "hole class"),
        ("H7/G6", "hole class"),
        ("H7/x6", "not a letter"),
    ] {
        let e = b.err(
            "drawing.set_annotation",
            json!({"annotation": id, "fit": fit, "tolerance": {"kind": "fit"}}),
        );
        assert!(e.contains(why), "{fit}: {e}");
    }
}
