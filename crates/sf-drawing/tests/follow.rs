#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What is written on a view follows the model after a design change: radius and diameter
//! dimensions, centre marks and lines, hole and chamfer notes, a detail's circle, a section's cut
//! line and the hole table. What cannot be found again is marked, never left as if it were right.
//!
//! The part is a plate `L` x `W` x `T` with its lower left corner at the origin. Seen from the top
//! at scale `s` the middle of the view is the middle of the plate, so the place (x, y) of the plate
//! is at `s (x - L/2), s (y - W/2)` on the view: every number below is worked out from that, not
//! read from the program.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::{Item, SICK, Scene};

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
    part: String,
    drawing: String,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-follow-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        Bench {
            r,
            s,
            dir,
            part: String::new(),
            drawing: String::new(),
        }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// A command on the part.
    fn part(&mut self, name: &str, mut args: Value) -> Value {
        args["doc"] = json!(self.part);
        self.ok(name, args)
    }

    /// A command on the drawing.
    fn draw(&mut self, name: &str, mut args: Value) -> Value {
        args["doc"] = json!(self.drawing);
        self.ok(name, args)
    }

    fn plate(&mut self, params: &[(&str, f64)]) {
        self.part = self.ok("part.new", json!({}))["doc"]
            .as_str()
            .unwrap()
            .to_owned();
        for (n, v) in params {
            self.set(n, *v);
        }
        self.part(
            "feature.add_primitive",
            json!({"kind": "box", "a": "L", "b": "W", "c": "T"}),
        );
    }

    fn set(&mut self, name: &str, value: f64) {
        self.part(
            "param.set",
            json!({"name": name, "expression": value.to_string()}),
        );
    }

    /// A hole whose middle is held at expressions of the parameters.
    fn hole(&mut self, x: &str, y: &str, near: [f64; 2], fields: Value) -> i64 {
        let made = self.part("sketch.new", json!({"plane": "XY"}));
        let sk = made["sketch"].clone();
        let origin = made["origin_point"].clone();
        let c = self.part(
            "sketch.add_circle",
            json!({"sketch": sk, "center": near, "radius": 1.0}),
        );
        let info = self.part("sketch.info", json!({"sketch": sk}));
        let middle = info["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["id"].clone())
            .find(|p| *p != origin)
            .unwrap_or_else(|| panic!("{c} {info}"));
        for (kind, e) in [("distance_x", x), ("distance_y", y)] {
            self.part(
                "sketch.constrain",
                json!({"sketch": sk, "kind": kind, "points": [origin, middle], "expression": e}),
            );
        }
        let mut args = fields;
        args["sketch_id"] = sk;
        self.part("feature.add_hole", args)["feature"]
            .as_i64()
            .unwrap()
    }

    fn save(&mut self) {
        self.part(
            "document.save",
            json!({"path": "plate.sforge", "overwrite": true}),
        );
    }

    /// A drawing with the plate seen from the top.
    fn sheet(&mut self, orientation: &str, scale: f64) -> i64 {
        self.drawing = self.ok("drawing.new", json!({"title": "Plate"}))["doc"]
            .as_str()
            .unwrap()
            .to_owned();
        self.view(orientation, scale)
    }

    fn view(&mut self, orientation: &str, scale: f64) -> i64 {
        self.draw(
            "drawing.add_view",
            json!({"kind": "base", "file": "plate.sforge", "orientation": orientation,
                   "scale": scale, "at": [200, 150]}),
        )["view"]
            .as_i64()
            .unwrap()
    }

    fn change(&mut self, values: &[(&str, f64)]) -> Value {
        for (n, v) in values {
            self.set(n, *v);
        }
        self.save();
        self.update()
    }

    fn update(&mut self) -> Value {
        self.draw("drawing.update", json!({}))
    }

    fn info(&mut self) -> Value {
        self.draw("drawing.info", json!({}))
    }

    fn note(&mut self, id: &Value) -> Value {
        self.info()["sheets"][0]["annotations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == *id)
            .unwrap_or_else(|| panic!("there is no annotation {id}"))
            .clone()
    }

    fn view_info(&mut self, id: &Value) -> Value {
        self.info()["sheets"][0]["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == *id)
            .unwrap()
            .clone()
    }

    fn scene(&mut self) -> Scene {
        let doc = self.drawing.clone();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }
}

fn at(v: &Value, n: usize) -> (f64, f64) {
    (
        v["points"][n][0].as_f64().unwrap(),
        v["points"][n][1].as_f64().unwrap(),
    )
}

#[track_caller]
fn same(got: (f64, f64), want: (f64, f64)) {
    assert!(
        (got.0 - want.0).abs() < 2e-3 && (got.1 - want.1).abs() < 2e-3,
        "{got:?}, want {want:?}"
    );
}

/// The words drawn in the warning colour.
fn warned(scene: &Scene) -> Vec<String> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, colour, .. } if colour == SICK => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// L 80, W 40, T 10; a hole of `D` at (15, 20) and one of `E` at (L - 15, 20).
fn two_holes(tag: &str) -> Bench {
    let mut b = Bench::new(tag);
    b.plate(&[
        ("L", 80.0),
        ("W", 40.0),
        ("T", 10.0),
        ("D", 9.0),
        ("E", 6.0),
    ]);
    b.hole("15", "20", [15.0, 20.0], json!({"diameter": "D"}));
    b.hole("L - 15", "20", [65.0, 20.0], json!({"diameter": "E"}));
    b.save();
    b
}

#[test]
fn a_radius_and_a_diameter_go_with_their_circle_and_read_its_new_size() {
    let mut b = two_holes("radius");
    let v = b.sheet("top", 1.0);
    // the hole at 65 is at (25, 0) on the view, the one at 15 at (-25, 0)
    let r = b.draw(
        "drawing.add_dimension",
        json!({"view": v, "kind": "radius", "points": [{"at": [25, 0]}, {"at": [28, 0]}]}),
    );
    let d = b.draw(
        "drawing.add_dimension",
        json!({"view": v, "kind": "diameter", "points": [{"at": [-25, 0]}, {"at": [-25, 4.5]}], "suffix": " H7"}),
    );
    assert_eq!(r["dimension"]["caption"], "R3");
    assert_eq!(d["dimension"]["caption"], "\u{2300}9 H7");
    let done = b.change(&[("L", 100.0), ("D", 11.0), ("E", 8.0)]);
    assert_eq!(done["report"]["ok"], true, "{done}");
    // the plate is 100 long: its middle is at 50, so the holes are at 85 - 50 and 15 - 50
    let r = b.note(&r["annotation"]);
    assert_eq!(r["caption"], "R4", "{r}");
    same(at(&r, 0), (35.0, 0.0));
    same(at(&r, 1), (39.0, 0.0));
    let d = b.note(&d["annotation"]);
    assert_eq!(d["caption"], "\u{2300}11 H7", "{d}");
    same(at(&d, 0), (-35.0, 0.0));
    same(at(&d, 1), (-35.0, 5.5));
    assert!(warned(&b.scene()).is_empty());
}

/// The ids of what the report says is marked.
fn sick_ids(done: &Value) -> Vec<Value> {
    done["report"]["sick"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].clone())
        .collect()
}

#[test]
fn centre_marks_go_with_their_holes_and_grow_with_them() {
    let mut b = two_holes("marks");
    let v = b.sheet("top", 2.0);
    b.draw("drawing.auto_centremarks", json!({"view": v}));
    // and one with arms of its own length
    let own = b.draw(
        "drawing.add_note",
        json!({"view": v, "kind": "centre_mark", "at": [50, 0], "text": "", "size": 20}),
    );
    b.change(&[("L", 100.0), ("D", 11.0)]);
    let notes = b.info()["sheets"][0]["annotations"].clone();
    let marks: Vec<((f64, f64), f64)> = notes
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["id"] != own["annotation"])
        .map(|n| (at(n, 0), n["reach"].as_f64().unwrap()))
        .collect();
    assert_eq!(marks.len(), 2);
    // twice life size: 5.5 x 2 + 3 at the hole that grew, 3 x 2 + 3 at the other
    for (middle, reach) in marks {
        if middle.0 < 0.0 {
            same(middle, (-70.0, 0.0));
            assert!((reach - 14.0).abs() < 1e-3, "{reach}");
        } else {
            same(middle, (70.0, 0.0));
            assert!((reach - 9.0).abs() < 1e-3, "{reach}");
        }
    }
    let own = b.note(&own["annotation"]);
    same(at(&own, 0), (70.0, 0.0));
    assert_eq!(own["reach"], 20.0);
}

#[test]
fn a_centre_line_runs_through_the_hole_where_it_now_is() {
    let mut b = two_holes("line");
    let v = b.sheet("front", 1.0);
    // from the front the hole at 65 is an upright band about x = 25; the plate is 10 high
    let l = b.draw(
        "drawing.add_centreline",
        json!({"view": v, "through": [[25, -5], [25, 5]]}),
    );
    b.change(&[("L", 100.0), ("T", 20.0)]);
    let l = b.note(&l["annotation"]);
    assert_eq!(l["tied"], true, "{l}");
    let (p, q) = (at(&l, 0), at(&l, 1));
    // through the hole, and 3 past each face of a plate that is now 20 high
    same((p.0, p.1.min(q.1)), (35.0, -13.0));
    same((q.0, p.1.max(q.1)), (35.0, 13.0));
}

#[test]
fn a_hole_note_reads_the_hole_and_typed_words_stay() {
    let mut b = two_holes("holenote");
    let v = b.sheet("top", 1.0);
    let own = b.draw("drawing.add_hole_note", json!({"view": v, "at": [-25, 0]}));
    let typed = b.draw(
        "drawing.add_hole_note",
        json!({"view": v, "at": [25, 0], "text": "REAM 6"}),
    );
    b.change(&[("L", 100.0), ("D", 11.0), ("E", 8.0)]);
    let c = std::f64::consts::FRAC_1_SQRT_2;
    let n = b.note(&own["annotation"]);
    assert_eq!(n["caption"], "\u{d8}11 THRU");
    same(at(&n, 0), (-35.0 + 5.5 * c, 5.5 * c));
    let n = b.note(&typed["annotation"]);
    assert_eq!(n["caption"], "REAM 6");
    same(at(&n, 0), (35.0 + 4.0 * c, 4.0 * c));
    // words typed later are kept too, and taking them off brings back the model's own
    let id = own["annotation"].clone();
    b.draw(
        "drawing.set_annotation",
        json!({"annotation": id, "text": "SEE NOTE 2"}),
    );
    b.change(&[("D", 12.0)]);
    assert_eq!(b.note(&id)["caption"], "SEE NOTE 2");
    b.draw(
        "drawing.set_annotation",
        json!({"annotation": id, "text": ""}),
    );
    b.update();
    b.change(&[("D", 13.0)]);
    assert_eq!(b.note(&id)["caption"], "\u{d8}13 THRU");
}

#[test]
fn a_blind_holes_depth_goes_with_the_hole_and_a_typed_one_is_doubted() {
    let mut b = Bench::new("depth");
    b.plate(&[("L", 80.0), ("W", 40.0), ("T", 20.0), ("H", 8.0)]);
    b.hole(
        "15",
        "20",
        [15.0, 20.0],
        json!({"diameter": 9, "through": false, "depth": "H"}),
    );
    b.save();
    // drilled from below, so it shows from below, where X runs the other way
    let v = b.sheet("bottom", 1.0);
    let right = b.draw(
        "drawing.add_hole_note",
        json!({"view": v, "at": [25, 0], "depth": 8, "through": false}),
    );
    let other = b.draw(
        "drawing.add_hole_note",
        json!({"view": v, "at": [25, 0], "depth": 7, "through": false}),
    );
    let done = b.change(&[("H", 12.0)]);
    let n = b.note(&right["annotation"]);
    assert_eq!(n["caption"], "\u{d8}9 x 12 DEEP", "{n}");
    assert_eq!(n["sick"], false);
    // 7 was never the hole's depth: it is kept, and nobody can say whether it is right now
    let n = b.note(&other["annotation"]);
    assert_eq!(n["caption"], "\u{d8}9 x 7 DEEP");
    assert_eq!(n["sick"], true);
    assert_eq!(sick_ids(&done), [other["annotation"].clone()]);
    assert_eq!(warned(&b.scene()), ["\u{d8}9 x 7 DEEP"]);
}

#[test]
fn a_chamfer_note_reads_the_legs_the_chamfer_now_has() {
    let mut b = Bench::new("chamfer");
    b.plate(&[("L", 80.0), ("W", 40.0), ("T", 20.0), ("C", 5.0)]);
    b.part(
        "feature.add_chamfer",
        json!({"edges": [{"near": [80, 20, 20]}], "distance": "C"}),
    );
    b.save();
    let v = b.sheet("front", 1.0);
    // the plate is x -40..40, y -10..10 on the view: the slope from (35, 10) to (40, 5)
    let n = b.draw(
        "drawing.add_chamfer_dimension",
        json!({"view": v, "points": [{"at": [35, 10]}, {"at": [40, 5]}]}),
    );
    let typed = b.draw(
        "drawing.add_chamfer_dimension",
        json!({"view": v, "points": [{"at": [35, 10]}, {"at": [40, 5]}], "text": "BREAK EDGE"}),
    );
    b.change(&[("L", 100.0), ("C", 3.0)]);
    // now from (47, 10) to (50, 7)
    let n = b.note(&n["annotation"]);
    assert_eq!(n["caption"], "3 x 45\u{b0}", "{n}");
    same(at(&n, 0), (48.5, 8.5));
    let typed = b.note(&typed["annotation"]);
    assert_eq!(typed["caption"], "BREAK EDGE");
    same(at(&typed, 0), (48.5, 8.5));
}

#[test]
fn a_distance_between_two_holes_follows_their_middles() {
    let mut b = two_holes("between");
    let v = b.sheet("top", 1.0);
    let n = b.draw(
        "drawing.add_dimension",
        json!({"view": v, "kind": "linear", "points": [{"at": [-25, 0]}, {"at": [25, 0]}]}),
    );
    assert_eq!(n["dimension"]["caption"], "50");
    b.change(&[("L", 100.0)]);
    let n = b.note(&n["annotation"]);
    assert_eq!(n["caption"], "70", "{n}");
    assert_eq!(n["tied"], true);
}

#[test]
fn a_hole_table_and_its_tags_go_with_the_holes() {
    let mut b = two_holes("table");
    let v = b.sheet("top", 1.0);
    b.draw("drawing.add_hole_table", json!({"view": v}));
    let rows = |b: &mut Bench| b.info()["sheets"][0]["tables"][0]["rows"].clone();
    let before = rows(&mut b);
    assert_eq!(
        before,
        json!([
            ["A1", "15", "20", "\u{d8}9", "1"],
            ["B1", "65", "20", "\u{d8}6", "1"]
        ])
    );
    // the small hole becomes the larger one: the letters change places, the tags with them
    b.change(&[("L", 100.0), ("E", 12.0)]);
    assert_eq!(
        rows(&mut b),
        json!([
            ["A1", "85", "20", "\u{d8}12", "1"],
            ["B1", "15", "20", "\u{d8}9", "1"]
        ])
    );
    let tags: Vec<(String, (f64, f64))> = b.info()["sheets"][0]["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["caption"].as_str().unwrap().to_owned(), at(n, 0)))
        .collect();
    assert_eq!(tags.len(), 2);
    for (text, p) in tags {
        same(
            p,
            if text == "A1" {
                (35.0, 0.0)
            } else {
                (-35.0, 0.0)
            },
        );
    }
    // another hole gets a row and a tag, and the answer says so
    b.hole("50", "30", [50.0, 30.0], json!({"diameter": 5}));
    let done = b.change(&[]);
    assert_eq!(rows(&mut b)[2], json!(["C1", "50", "30", "\u{d8}5", "1"]));
    assert_eq!(
        b.info()["sheets"][0]["annotations"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(
        done["report"]["changed"][0]
            .as_str()
            .unwrap()
            .contains("1 new"),
        "{done}"
    );
}

#[test]
fn a_cut_line_stays_on_the_hole_it_went_through() {
    let mut b = Bench::new("cut");
    b.plate(&[("L", 80.0), ("W", 40.0), ("T", 10.0), ("Y", 10.0)]);
    b.hole("15", "Y", [15.0, 10.0], json!({"diameter": 9}));
    b.save();
    let v = b.sheet("top", 1.0);
    // the hole is at (-25, -10); the line reaches 5 past the plate at each end
    let s = b.draw(
        "drawing.add_view",
        json!({"kind": "section", "parent": v, "cut": [-45, -10, 45, -10], "at": [200, 60]}),
    );
    assert_eq!(b.view_info(&s["view"])["tied"], true);
    b.change(&[("L", 100.0), ("Y", 26.0)]);
    let i = b.view_info(&s["view"]);
    assert_eq!(i["sick"], false, "{i}");
    let cut: Vec<f64> = i["cut"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_f64().unwrap())
        .collect();
    same((cut[0], cut[1]), (-55.0, 6.0));
    same((cut[2], cut[3]), (55.0, 6.0));
}

#[test]
fn a_details_circle_stays_round_its_hole() {
    let mut b = two_holes("detail");
    let v = b.sheet("top", 1.0);
    let d = b.draw(
        "drawing.add_view",
        json!({"kind": "detail", "parent": v, "centre": [26, 1], "radius": 8, "scale": 4, "at": [330, 150]}),
    );
    b.change(&[("L", 100.0)]);
    let i = b.view_info(&d["view"]);
    assert_eq!(i["tied"], true);
    same(
        (
            i["centre"][0].as_f64().unwrap(),
            i["centre"][1].as_f64().unwrap(),
        ),
        (36.0, 1.0),
    );
}

#[test]
fn a_note_on_a_hole_that_is_gone_is_marked_and_counted() {
    let mut b = Bench::new("gone");
    b.plate(&[("L", 80.0), ("W", 40.0), ("T", 10.0)]);
    b.hole("15", "20", [15.0, 20.0], json!({"diameter": 9}));
    let gone = b.hole("L - 15", "20", [65.0, 20.0], json!({"diameter": 6}));
    b.save();
    let v = b.sheet("top", 1.0);
    let lost =
        b.draw("drawing.add_hole_note", json!({"view": v, "at": [25, 0]}))["annotation"].clone();
    let held =
        b.draw("drawing.add_hole_note", json!({"view": v, "at": [-25, 0]}))["annotation"].clone();
    b.part("feature.remove", json!({"feature": gone}));
    let done = b.change(&[]);
    assert_eq!(sick_ids(&done), std::slice::from_ref(&lost), "{done}");
    assert_eq!(b.note(&held)["sick"], false);
    let n = b.note(&lost);
    assert_eq!(n["sick"], true);
    assert!(
        n["why"]
            .as_str()
            .unwrap()
            .contains("no longer on the model")
    );
    assert_eq!(n["caption"], "\u{d8}6 THRU", "it is left as it was");
    assert_eq!(warned(&b.scene()), ["\u{d8}6 THRU"]);
    // it does not come right by itself, but it can be tied to the other hole
    assert_eq!(sick_ids(&b.update()), std::slice::from_ref(&lost));
    let doc = b.drawing.clone();
    let v = b.run(
        "drawing.tie_annotation",
        json!({"doc": doc, "annotation": lost}),
    );
    assert_eq!(v["error"]["code"], "nothing_there", "{v}");
    b.draw(
        "drawing.tie_annotation",
        json!({"annotation": lost, "at": [-25, 0]}),
    );
    let n = b.note(&lost);
    assert_eq!(
        (n["caption"].as_str(), &n["sick"]),
        (Some("\u{d8}9 THRU"), &json!(false))
    );
    assert!(warned(&b.scene()).is_empty());
}

/// Take out of a saved drawing what this program keeps for following, as a file written before it
/// did so would be. Radius and hole notes then have no reference to an edge.
fn as_before(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for k in ["known", "tie", "auto", "follow"] {
                m.remove(k);
            }
            if let Some(Value::Array(a)) = m.get_mut("anchors") {
                for r in a.iter_mut().filter(|r| !r.to_string().contains("ertex")) {
                    *r = Value::Null;
                }
            }
            m.values_mut().for_each(as_before);
        }
        Value::Array(a) => a.iter_mut().for_each(as_before),
        _ => {}
    }
}

impl Bench {
    /// Save the drawing (changed to be like a file from before), close it and open the file.
    fn reopen(&mut self, change: impl FnOnce(&mut Value)) {
        let id = self.drawing.clone();
        let model = &mut self.s.document_mut(Some(&id)).unwrap().model;
        let mut v = Value::Object(std::mem::take(model));
        change(&mut v);
        let Value::Object(m) = v else { unreachable!() };
        *model = m;
        self.draw(
            "document.save",
            json!({"path": "sheet.sforge", "overwrite": true}),
        );
        self.draw("document.close", json!({"discard": true}));
        self.drawing = self.ok("document.open", json!({"path": "sheet.sforge"}))["doc"]
            .as_str()
            .unwrap()
            .to_owned();
    }

    /// The drawing as it goes into a file.
    fn written(&mut self) -> String {
        let id = self.drawing.clone();
        Value::Object(self.s.document_mut(Some(&id)).unwrap().model.clone()).to_string()
    }
}

#[test]
fn an_older_drawing_is_tied_where_one_thing_fits_and_marked_where_none_does() {
    let mut b = two_holes("older");
    let v = b.sheet("top", 1.0);
    let r = b.draw(
        "drawing.add_dimension",
        json!({"view": v, "kind": "radius", "points": [{"at": [25, 0]}, {"at": [28, 0]}]}),
    )["annotation"]
        .clone();
    let h =
        b.draw("drawing.add_hole_note", json!({"view": v, "at": [-25, 0]}))["annotation"].clone();
    // a cross somebody put where there is nothing
    let stray = b.draw(
        "drawing.add_note",
        json!({"view": v, "kind": "centre_mark", "at": [5, 7], "text": ""}),
    )["annotation"]
        .clone();
    b.reopen(as_before);
    assert_eq!(b.note(&r)["tied"], false);
    // the model has not changed: nothing is wrong yet
    let done = b.update();
    assert_eq!(sick_ids(&done), Vec::<Value>::new(), "{done}");
    assert_eq!(done["report"]["not_tied"], 1);
    assert_eq!(b.note(&r)["tied"], true);
    let done = b.change(&[("L", 100.0), ("E", 8.0), ("D", 11.0)]);
    assert_eq!(sick_ids(&done), std::slice::from_ref(&stray), "{done}");
    assert_eq!(b.note(&r)["caption"], "R4");
    assert_eq!(b.note(&h)["caption"], "\u{d8}11 THRU");
    assert!(b.note(&stray)["why"].as_str().unwrap().contains("not tied"));
    // it was checked: the mark goes
    b.draw(
        "drawing.tie_annotation",
        json!({"annotation": stray, "keep": true}),
    );
    assert_eq!(b.note(&stray)["sick"], false);
    assert_eq!(sick_ids(&b.update()), Vec::<Value>::new());
}

#[test]
fn an_older_drawing_whose_holes_moved_before_it_was_tied_is_not_guessed_at() {
    let mut b = two_holes("late");
    let v = b.sheet("top", 1.0);
    let r = b.draw(
        "drawing.add_dimension",
        json!({"view": v, "kind": "radius", "points": [{"at": [25, 0]}, {"at": [28, 0]}]}),
    )["annotation"]
        .clone();
    b.reopen(as_before);
    // the plate keeps its size and the hole goes from 65 to 50
    let done = {
        b.hole("50", "30", [50.0, 30.0], json!({"diameter": 6}));
        b.change(&[("L", 95.0)])
    };
    assert_eq!(sick_ids(&done), std::slice::from_ref(&r), "{done}");
    assert_eq!(b.note(&r)["caption"], "R3");
    // and a hole that comes to stand just where it is afterwards is not taken for the one it was
    // made on: (25, 0) on a view of a plate 95 long is x = 72.5
    b.hole("72.5", "20", [72.5, 20.0], json!({"diameter": 6}));
    b.change(&[]);
    let done = b.update();
    assert_eq!(sick_ids(&done), [r], "{done}");
}

#[test]
fn a_drawing_with_nothing_to_follow_is_written_as_it_was() {
    let mut b = two_holes("plain");
    b.sheet("top", 1.0);
    b.reopen(|_| {});
    b.change(&[("L", 100.0)]);
    let text = b.written();
    for k in ["\"known\"", "\"tie\"", "\"auto\"", "\"follow\""] {
        assert!(!text.contains(k), "{k} written for nothing");
    }
}

#[test]
fn the_ties_are_saved_and_undone_with_the_drawing() {
    let mut b = two_holes("saved");
    let v = b.sheet("top", 1.0);
    let h =
        b.draw("drawing.add_hole_note", json!({"view": v, "at": [25, 0]}))["annotation"].clone();
    b.reopen(|_| {});
    b.change(&[("L", 100.0), ("E", 8.0)]);
    assert_eq!(b.note(&h)["caption"], "\u{d8}8 THRU");
    // the size goes back: so does the note, from the file as it was left
    b.reopen(|_| {});
    b.change(&[("L", 80.0), ("E", 6.0)]);
    let n = b.note(&h);
    assert_eq!(n["caption"], "\u{d8}6 THRU");
    let c = std::f64::consts::FRAC_1_SQRT_2;
    same(at(&n, 0), (25.0 + 3.0 * c, 3.0 * c));
    // taking back a tie takes back the words
    b.draw(
        "drawing.tie_annotation",
        json!({"annotation": h, "at": [-25, 0]}),
    );
    assert_eq!(b.note(&h)["caption"], "\u{d8}9 THRU");
    b.ok("session.undo", json!({}));
    assert_eq!(b.note(&h)["caption"], "\u{d8}6 THRU");
}

#[test]
fn another_scale_leaves_every_value_as_it_was() {
    let mut b = two_holes("scale");
    let v = b.sheet("top", 1.0);
    let r = b.draw(
        "drawing.add_dimension",
        json!({"view": v, "kind": "radius", "points": [{"at": [25, 0]}, {"at": [28, 0]}]}),
    )["annotation"]
        .clone();
    // a point on nothing, and a cut that is tied to nothing
    let free = b.draw(
        "drawing.add_dimension",
        json!({"view": v, "kind": "linear", "points": [{"at": [0, 5]}, {"at": [10, 5]}]}),
    )["annotation"]
        .clone();
    let s = b.draw(
        "drawing.add_view",
        json!({"kind": "section", "parent": v, "cut": [-45, 12, 45, 12], "at": [200, 60]}),
    )["view"]
        .clone();
    b.draw("drawing.set_view", json!({"view": v, "scale": 2}));
    let n = b.note(&r);
    assert_eq!(n["caption"], "R3");
    same(at(&n, 0), (50.0, 0.0));
    assert_eq!(b.note(&free)["caption"], "10");
    let i = b.view_info(&s);
    assert_eq!(i["cut"], json!([-90.0, 24.0, 90.0, 24.0]), "{i}");
}

#[test]
fn a_thread_note_names_the_thread_the_hole_now_has() {
    let mut b = Bench::new("thread");
    b.plate(&[("L", 80.0), ("W", 40.0), ("T", 10.0)]);
    let f = b.hole(
        "L - 15",
        "20",
        [65.0, 20.0],
        json!({"standard": "M8", "purpose": "tapped"}),
    );
    b.save();
    let v = b.sheet("bottom", 1.0);
    let n = b.draw("drawing.add_hole_note", json!({"view": v, "at": [-25, 0]}));
    assert_eq!(n["text"], "M8 x 1.25");
    b.part(
        "feature.update",
        json!({"feature": f, "set": {"standard": "M10"}}),
    );
    let done = b.change(&[("L", 100.0)]);
    assert_eq!(sick_ids(&done), Vec::<Value>::new(), "{done}");
    assert_eq!(b.note(&n["annotation"])["caption"], "M10 x 1.5");
}

#[test]
fn equal_holes_in_a_row_each_keep_their_own_note() {
    let mut b = Bench::new("row");
    b.plate(&[("L", 100.0), ("W", 40.0), ("T", 10.0), ("P", 20.0)]);
    for k in 1..=4 {
        let e = format!("{k} * P");
        b.hole(
            &e,
            "20",
            [f64::from(k) * 20.0, 20.0],
            json!({"diameter": 6}),
        );
    }
    b.save();
    let v = b.sheet("top", 1.0);
    // the second and the fourth, at 40 and 80
    let notes = [-10.0, 30.0].map(|x| {
        b.draw("drawing.add_hole_note", json!({"view": v, "at": [x, 0]}))["annotation"].clone()
    });
    // closer together, so that the fourth is where the third was
    let done = b.change(&[("P", 15.0)]);
    assert_eq!(sick_ids(&done), Vec::<Value>::new(), "{done}");
    let c = 3.0 * std::f64::consts::FRAC_1_SQRT_2;
    same(at(&b.note(&notes[0]), 0), (30.0 - 50.0 + c, c));
    same(at(&b.note(&notes[1]), 0), (60.0 - 50.0 + c, c));
}

#[test]
fn a_cell_somebody_typed_goes_with_its_hole() {
    let mut b = two_holes("cells");
    let v = b.sheet("top", 1.0);
    let t = b.draw("drawing.add_hole_table", json!({"view": v}));
    let id = t["table"]["id"].clone();
    let id = if id.is_null() {
        b.info()["sheets"][0]["tables"][0]["id"].clone()
    } else {
        id
    };
    let mut rows = b.info()["sheets"][0]["tables"][0]["rows"].clone();
    rows[1][3] = json!("REAM 6 H7");
    b.draw(
        "drawing.set_annotation",
        json!({"annotation": id, "rows": rows}),
    );
    // the letters change places; the typed cell is still the hole's at L - 15
    let done = b.change(&[("L", 100.0), ("E", 12.0)]);
    assert_eq!(sick_ids(&done), Vec::<Value>::new(), "{done}");
    assert_eq!(
        b.info()["sheets"][0]["tables"][0]["rows"],
        json!([
            ["A1", "85", "20", "REAM 6 H7", "1"],
            ["B1", "15", "20", "\u{d8}9", "1"]
        ])
    );
}

#[test]
fn a_cut_line_and_a_circle_whose_hole_is_gone_are_marked() {
    let mut b = Bench::new("lostcut");
    b.plate(&[("L", 80.0), ("W", 40.0), ("T", 10.0)]);
    let f = b.hole("15", "10", [15.0, 10.0], json!({"diameter": 9}));
    b.save();
    let v = b.sheet("top", 1.0);
    let s = b.draw(
        "drawing.add_view",
        json!({"kind": "section", "parent": v, "cut": [-45, -10, 45, -10], "at": [200, 60]}),
    )["view"]
        .clone();
    let d = b.draw(
        "drawing.add_view",
        json!({"kind": "detail", "parent": v, "centre": [-25, -10], "radius": 7, "scale": 4, "at": [330, 150]}),
    )["view"]
        .clone();
    assert!(warned(&b.scene()).is_empty());
    b.part("feature.remove", json!({"feature": f}));
    let done = b.change(&[]);
    assert_eq!(sick_ids(&done), [s.clone(), d.clone()], "{done}");
    let i = b.view_info(&s);
    assert_eq!(i["cut"], json!([-45.0, -10.0, 45.0, -10.0]));
    // the two letters of the cut and the one of the circle at least
    assert!(warned(&b.scene()).len() >= 3, "{:?}", warned(&b.scene()));
    // a new line through the middle is right again
    b.draw(
        "drawing.set_view",
        json!({"view": s, "cut": [-45, 0, 45, 0]}),
    );
    assert_eq!(b.view_info(&s)["sick"], false);
}

#[test]
fn a_dimension_on_a_detail_follows_at_the_details_scale() {
    let mut b = two_holes("ondetail");
    let v = b.sheet("top", 1.0);
    let d = b.draw(
        "drawing.add_view",
        json!({"kind": "detail", "parent": v, "centre": [25, 0], "radius": 8, "scale": 4, "at": [330, 150]}),
    )["view"]
        .clone();
    let n = b.draw(
        "drawing.add_dimension",
        json!({"view": d, "kind": "diameter", "points": [{"at": [0, 0]}, {"at": [12, 0]}]}),
    );
    assert_eq!(n["dimension"]["caption"], "\u{2300}6");
    assert_eq!(b.note(&n["annotation"])["tied"], true);
    b.change(&[("L", 100.0), ("E", 8.0)]);
    let n = b.note(&n["annotation"]);
    assert_eq!(n["caption"], "\u{2300}8", "{n}");
    same(at(&n, 0), (0.0, 0.0));
    same(at(&n, 1), (16.0, 0.0));
}

#[test]
fn an_update_is_taken_back_in_one_step() {
    let mut b = two_holes("undo");
    let v = b.sheet("top", 1.0);
    let h =
        b.draw("drawing.add_hole_note", json!({"view": v, "at": [25, 0]}))["annotation"].clone();
    b.change(&[("E", 8.0)]);
    assert_eq!(b.note(&h)["caption"], "\u{d8}8 THRU");
    b.ok("session.undo", json!({}));
    assert_eq!(b.note(&h)["caption"], "\u{d8}6 THRU");
    b.ok("session.redo", json!({}));
    assert_eq!(b.note(&h)["caption"], "\u{d8}8 THRU");
}

#[test]
fn a_cut_through_nothing_is_marked_until_somebody_says_it_is_right() {
    let mut b = two_holes("freecut");
    let v = b.sheet("top", 1.0);
    // through nothing: 12 above the middle
    let s = b.draw(
        "drawing.add_view",
        json!({"kind": "section", "parent": v, "cut": [-45, 12, 45, 12], "at": [200, 60]}),
    )["view"]
        .clone();
    assert_eq!(b.view_info(&s)["tied"], false);
    let done = b.change(&[("L", 100.0)]);
    assert_eq!(sick_ids(&done), std::slice::from_ref(&s), "{done}");
    b.draw(
        "drawing.tie_annotation",
        json!({"annotation": s, "keep": true}),
    );
    assert_eq!(b.view_info(&s)["sick"], false);
}
