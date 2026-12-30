#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Which way round `assembly.constrain` with kind `insert` puts a part. The catalogue's screws have
//! the underside of the head at z = 0 and the shank below it, a countersunk screw its top at z = 0,
//! so a part that is the right way up on a plate whose top is at z = 14 stands at z = 14, not
//! turned; every number expected here follows from that and the sizes of the standards, written as
//! numbers.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

/// The top of the plate.
const TOP: f64 = 14.0;

struct T {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: PathBuf,
}

impl T {
    fn new(name: &str) -> T {
        sf_kernel::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        sf_catalog::register(&mut r);
        let dir = std::env::temp_dir().join(format!("sf-insert-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Rc::new(r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        s.attach_registry(Rc::clone(&r));
        T { r, s, dir }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args.clone());
        assert_eq!(v["ok"], json!(true), "{name} {args}: {v}");
        v["result"].clone()
    }

    fn save(&mut self, file: &str) {
        let d = self.ok("document.save", json!({"path": file, "overwrite": true}))["doc"].clone();
        self.ok("document.close", json!({"doc": d}));
    }

    fn solid(&mut self, kind: &str, fields: Value) {
        let mut a = json!({"kind": kind});
        for (k, v) in fields.as_object().unwrap() {
            a[k] = v.clone();
        }
        self.ok("feature.add_primitive", a);
    }

    /// A plate of 60 x 60 x 14 with a hole through it at (20, 30), drilled up from below.
    fn plate(&mut self, across: f64) {
        self.ok("part.new", json!({}));
        self.solid("box", json!({"a": 60, "b": 60, "c": TOP}));
        self.solid(
            "cylinder",
            json!({"a": across / 2.0, "b": TOP + 2.0, "operation": "cut", "origin": [20, 30, -1]}),
        );
        self.save("plate.sforge");
    }

    fn standard(&mut self, kind: &str, size: &str, length: Option<f64>) {
        let mut a = json!({"kind": kind, "size": size, "path": "part.sforge", "overwrite": true});
        if let Some(l) = length {
            a["length"] = json!(l);
        }
        let d = self.ok("catalog.make", a)["doc"].clone();
        if d.is_string() {
            self.call("document.close", json!({"doc": d}));
        }
    }

    /// The plate, held, and the part beside it, turned some way of its own.
    fn put(&mut self) {
        self.ok("assembly.new", json!({}));
        self.ok(
            "assembly.place",
            json!({"path": "plate.sforge", "name": "Plate"}),
        );
        self.ok(
            "assembly.place",
            json!({"path": "part.sforge", "name": "Part", "position": [90, -20, 40],
                   "rotate": {"axis": [1, 0.3, 0], "angle_deg": 70}}),
        );
    }

    fn insert(&mut self, on: Value, by: Value, more: Value) -> Value {
        let mut a = json!({"kind": "insert", "name": "Seat",
                           "a": {"occurrence": "Plate", "edge": {"near": on}},
                           "b": {"occurrence": "Part", "edge": {"near": by}}});
        for (k, v) in more.as_object().unwrap() {
            a[k] = v.clone();
        }
        let v = self.call("assembly.constrain", a.clone());
        assert_eq!(v["ok"], json!(true), "{a}: {v}");
        assert_eq!(v["result"]["report"]["ok"], json!(true), "{a}: {v}");
        v
    }

    /// The part's height span, and whether its own Z still points up.
    fn stands(&mut self) -> (f64, f64, bool) {
        let v = self.ok("assembly.info", json!({}));
        let o = v["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["name"] == "Part")
            .unwrap()
            .clone();
        let r = &o["placement"]["rotation"];
        let axis: Vec<f64> = r["axis"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect();
        let angle = r["angle_deg"].as_f64().unwrap().to_radians();
        // the Z of a turn: cos + (1 - cos) z^2
        let z = angle.cos() + (1.0 - angle.cos()) * axis[2] * axis[2];
        assert!((z.abs() - 1.0).abs() < 1e-6, "it stands askew: {o}");
        let p = &o["placement"]["position"];
        assert!(
            (p[0].as_f64().unwrap() - 20.0).abs() < 1e-4
                && (p[1].as_f64().unwrap() - 30.0).abs() < 1e-4,
            "it is not on the hole: {o}"
        );
        (
            o["bbox"]["min"][2].as_f64().unwrap(),
            o["bbox"]["max"][2].as_f64().unwrap(),
            z > 0.0,
        )
    }

    fn assert_stands(&mut self, lo: f64, hi: f64, up: bool, what: &str) {
        let (a, b, u) = self.stands();
        assert!(
            (a - lo).abs() < 1e-3 && (b - hi).abs() < 1e-3 && u == up,
            "{what}: {a} to {b}, up {u}; expected {lo} to {hi}, up {up}"
        );
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A place on a circle of the plate's hole (not where the seam of the wall ends on it).
fn mouth(r: f64, z: f64) -> Value {
    json!([20.0 + 0.6 * r, 30.0 + 0.8 * r, z])
}

/// The same on a circle of the part.
fn on(r: f64, z: f64) -> Value {
    json!([0.6 * r, 0.8 * r, z])
}

#[test]
fn a_screw_goes_in_shank_first_from_either_side_of_the_plate() {
    let mut t = T::new("screw");
    t.plate(5.0);
    // ISO 4762 M6 x 20: the head is 6 high
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    t.insert(mouth(2.5, TOP), on(3.0, 0.0), json!({}));
    t.assert_stands(TOP - 20.0, TOP + 6.0, true, "from above");
    // the circles at both ends of the hole have one and the same axis: what tells them apart is
    // the material
    t.ok("assembly.remove_constraint", json!({"constraint": "Seat"}));
    t.insert(mouth(2.5, 0.0), on(3.0, 0.0), json!({}));
    t.assert_stands(-6.0, 20.0, false, "from below");
}

#[test]
fn flip_turns_it_over_and_the_offset_lifts_it_out_of_the_hole() {
    let mut t = T::new("flip");
    t.plate(5.0);
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    t.insert(mouth(2.5, TOP), on(3.0, 0.0), json!({"offset": "2"}));
    t.assert_stands(TOP + 2.0 - 20.0, TOP + 2.0 + 6.0, true, "lifted by 2");
    t.ok(
        "assembly.set_constraint",
        json!({"constraint": "Seat", "flip": true, "offset": 0}),
    );
    t.assert_stands(TOP - 6.0, TOP + 20.0, false, "turned over");
    // at the lower face, out of the hole is down
    t.ok("assembly.remove_constraint", json!({"constraint": "Seat"}));
    t.insert(mouth(2.5, 0.0), on(3.0, 0.0), json!({"offset": "2"}));
    t.assert_stands(-8.0, 18.0, false, "lowered by 2");
}

#[test]
fn the_plate_may_be_the_one_that_moves() {
    let mut t = T::new("swapped");
    t.plate(5.0);
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    t.ok(
        "assembly.constrain",
        json!({"kind": "insert", "name": "Seat",
               "a": {"occurrence": "Part", "edge": {"near": on(3.0, 0.0)}},
               "b": {"occurrence": "Plate", "edge": {"near": mouth(2.5, TOP)}}}),
    );
    t.assert_stands(TOP - 20.0, TOP + 6.0, true, "the screw picked first");
}

#[test]
fn a_mirrored_screw_goes_in_shank_first_too() {
    let mut t = T::new("mirror");
    t.plate(5.0);
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    // mirrored in XY: this copy's file has the shank down, the copy itself up
    let v = t.ok(
        "assembly.mirror_components",
        json!({"components": ["Part"], "plane": "XY"}),
    );
    let copy = v["mirrored"][0]["mirror"].as_str().unwrap().to_owned();
    t.ok("assembly.remove", json!({"occurrence": "Part"}));
    t.ok(
        "assembly.set_component",
        json!({"occurrence": copy, "name": "Part"}),
    );
    t.insert(mouth(2.5, TOP), on(3.0, 0.0), json!({}));
    let (lo, hi, _) = t.stands();
    assert!(
        (lo - (TOP - 20.0)).abs() < 1e-3 && (hi - (TOP + 6.0)).abs() < 1e-3,
        "{lo} to {hi}"
    );
}

#[test]
fn what_lies_on_the_face_lies_on_it_and_what_fits_in_the_hole_goes_in() {
    // (kind, size, length, hole, picked on it, from, to, the right way up)
    let h2 = TOP;
    for (kind, size, length, hole, by, lo, hi, up) in [
        // washer 1.6 thick: on the face, by its underside or by its top
        ("iso7089", "M6", None, 6.6, (3.2, 0.0), h2, h2 + 1.6, true),
        ("iso7089", "M6", None, 6.6, (3.2, 1.6), h2, h2 + 1.6, false),
        // countersunk screw: its top (13.44 across) is flush, all of it below
        (
            "iso10642",
            "M6",
            Some(20.0),
            14.0,
            (6.0, 0.0),
            h2 - 20.0,
            h2,
            true,
        ),
        // a set screw in its tapped hole, and a dowel pin in a hole of its own size: flush
        (
            "iso4026",
            "M6",
            Some(10.0),
            5.0,
            (3.0, 0.0),
            h2 - 10.0,
            h2,
            true,
        ),
    ] {
        let mut t = T::new(&format!("lies-{kind}-{}", by.1));
        t.plate(hole);
        t.standard(kind, size, length);
        t.put();
        t.insert(mouth(hole / 2.0, TOP), on(by.0, by.1), json!({}));
        t.assert_stands(lo, hi, up, &format!("{kind} by {by:?}"));
    }
}

/// A part turned about Z: a head of radius 5 on top of a shank of radius 3, with whatever is
/// between them given as extra solids.
fn turned(t: &mut T, extra: &[(&str, Value)]) {
    t.ok("part.new", json!({}));
    t.solid("cylinder", json!({"a": 5, "b": 4, "origin": [0, 0, 0]}));
    t.solid(
        "cylinder",
        json!({"a": 3, "b": 12, "operation": "join", "origin": [0, 0, -12]}),
    );
    for (kind, fields) in extra {
        t.solid(kind, fields.clone());
    }
}

#[test]
fn a_fillet_under_the_head_does_not_change_the_way() {
    let mut t = T::new("fillet");
    t.plate(6.0);
    turned(&mut t, &[]);
    t.ok(
        "feature.add_fillet",
        json!({"edges": [{"near": on(3.0, 0.0)}], "radius": 0.5}),
    );
    t.save("part.sforge");
    // by the circle where the fillet meets the underside, and where it meets the shank
    for (by, z) in [((3.5, 0.0), TOP), ((3.0, -0.5), TOP + 0.5)] {
        t.put();
        t.insert(mouth(3.0, TOP), on(by.0, by.1), json!({}));
        t.assert_stands(z - 12.0, z + 4.0, true, &format!("{by:?}"));
    }
}

#[test]
fn cones_say_which_way_is_out_by_widening() {
    let mut t = T::new("cones");
    t.plate(6.0);
    let d = t.ok("document.open", json!({"path": "plate.sforge"}))["doc"].clone();
    t.ok(
        "feature.add_chamfer",
        json!({"edges": [{"near": mouth(3.0, TOP)}], "distance": 2}),
    );
    t.ok("document.save", json!({}));
    t.ok("document.close", json!({"doc": d}));
    // ISO 10642 M6: 13.44 across at the top (the sharp edge), 90 degrees, so the cone is
    // (13.44 - 6) / 2 = 3.72 high and ends on the shank of 3 in radius
    t.standard("iso10642", "M6", Some(20.0));
    let edge = json!({"near": on(3.0, -3.72)});
    // by the circle where the countersink meets the hole, 2 below the face, and by its mouth
    for (at, z) in [(mouth(3.0, TOP - 2.0), TOP - 2.0), (mouth(5.0, TOP), TOP)] {
        t.put();
        t.ok(
            "assembly.constrain",
            json!({"kind": "insert", "a": {"occurrence": "Plate", "edge": {"near": at}},
                   "b": {"occurrence": "Part", "edge": edge}}),
        );
        t.assert_stands(z + 3.72 - 20.0, z + 3.72, true, "by the end of the cone");
    }
}

#[test]
fn the_outer_edge_under_the_head_seats_it_as_the_inner_one_does() {
    // a counterbore wider than the head: the head's own rim would fit in it, but a shank stands
    // on that side, so it is not an end that goes in
    let mut t = T::new("rim");
    t.ok("part.new", json!({}));
    t.solid("box", json!({"a": 60, "b": 60, "c": TOP}));
    t.solid(
        "cylinder",
        json!({"a": 3.3, "b": 16, "operation": "cut", "origin": [20, 30, -1]}),
    );
    t.solid(
        "cylinder",
        json!({"a": 5.5, "b": 5, "operation": "cut", "origin": [20, 30, 9]}),
    );
    t.save("plate.sforge");
    turned(&mut t, &[]);
    t.save("part.sforge");
    t.put();
    t.insert(mouth(5.5, TOP), on(5.0, 0.0), json!({}));
    t.assert_stands(TOP - 12.0, TOP + 4.0, true, "at the mouth");
    t.ok("assembly.remove_constraint", json!({"constraint": "Seat"}));
    // on the floor of the counterbore, by the edge at its wall and by the small hole's
    for r in [5.5, 3.3] {
        t.insert(mouth(r, 9.0), on(3.0, 0.0), json!({}));
        t.assert_stands(9.0 - 12.0, 9.0 + 4.0, true, "on the floor");
        t.ok("assembly.remove_constraint", json!({"constraint": "Seat"}));
    }
}

#[test]
fn a_constraint_from_an_older_file_stands_as_it_did() {
    let mut t = T::new("older");
    t.plate(5.0);
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    t.insert(mouth(2.5, TOP), on(3.0, 0.0), json!({}));
    let saved = t.dir.join("asm.sforge");
    t.save("asm.sforge");
    // opened again, it is where it was
    t.ok("document.open", json!({"path": "asm.sforge"}));
    t.assert_stands(TOP - 20.0, TOP + 6.0, true, "opened again");

    // the same file as the program wrote it before: nothing in it about the way round
    let doc = sf_io::sforge::read(&saved, None).unwrap();
    let mut model = doc.model.clone();
    let c = model["constraints"][0].as_object_mut().unwrap();
    assert!(c.remove("seats").is_some(), "{c:?}");
    let (da, db) = (
        c["a"]["frame"]["direction"][2].as_f64().unwrap(),
        c["b"]["frame"]["direction"][2].as_f64().unwrap(),
    );
    let d = t.ok("assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    t.s.document_mut(Some(&d)).unwrap().model = model;
    // the old rule: the two axes, as the features left them, point against each other
    let up = da * db < 0.0;
    let old = if up {
        (TOP - 20.0, TOP + 6.0)
    } else {
        (TOP - 6.0, TOP + 20.0)
    };
    t.assert_stands(old.0, old.1, up, "the old rule");
    // and a change of something else, or of a piece, does not bring in the new one
    t.ok(
        "assembly.set_constraint",
        json!({"constraint": "Seat", "offset": 0, "name": "Old"}),
    );
    t.ok(
        "assembly.set_constraint",
        json!({"constraint": "Old", "a": {"occurrence": "Plate", "edge": {"near": mouth(2.5, TOP)}}}),
    );
    t.assert_stands(old.0, old.1, up, "after a change");
}

#[test]
fn it_is_decided_again_when_another_piece_is_picked_or_the_kind_changes() {
    let mut t = T::new("again");
    t.plate(5.0);
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    t.insert(mouth(2.5, TOP), on(3.0, 0.0), json!({}));
    t.ok(
        "assembly.set_constraint",
        json!({"constraint": "Seat", "a": {"occurrence": "Plate", "edge": {"near": mouth(2.5, 0.0)}}}),
    );
    t.assert_stands(-6.0, 20.0, false, "moved to the lower face");
    t.ok("session.undo", json!({}));
    t.assert_stands(TOP - 20.0, TOP + 6.0, true, "undone");
    // a mate of the two axes made into an insert
    t.ok(
        "assembly.set_constraint",
        json!({"constraint": "Seat", "kind": "mate"}),
    );
    t.ok(
        "assembly.set_constraint",
        json!({"constraint": "Seat", "kind": "insert"}),
    );
    t.assert_stands(TOP - 20.0, TOP + 6.0, true, "an insert again");
}

#[test]
fn another_length_or_kind_of_screw_stays_the_same_way_round() {
    let mut t = T::new("resize");
    t.plate(5.0);
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    t.insert(mouth(2.5, TOP), on(3.0, 0.0), json!({}));
    // also held by a plane that is not on its body, which every screw has
    t.ok(
        "assembly.constrain",
        json!({"kind": "parallel", "a": {"datum": "XZ"}, "b": {"occurrence": "Part", "datum": "XZ"}}),
    );
    t.ok(
        "assembly.resize_standard",
        json!({"component": "Part", "length": 30}),
    );
    let name = |t: &mut T| t.ok("assembly.info", json!({}))["occurrences"][1]["name"].clone();
    if name(&mut t) != "Part" {
        let n = name(&mut t);
        t.ok(
            "assembly.set_component",
            json!({"occurrence": n, "name": "Part"}),
        );
    }
    t.assert_stands(TOP - 30.0, TOP + 6.0, true, "30 long");
    // ISO 4017 M6: the hexagon head is 4 high
    t.ok(
        "assembly.resize_standard",
        json!({"component": "Part", "kind": "iso4017"}),
    );
    if name(&mut t) != "Part" {
        let n = name(&mut t);
        t.ok(
            "assembly.set_component",
            json!({"occurrence": n, "name": "Part"}),
        );
    }
    t.assert_stands(TOP - 30.0, TOP + 4.0, true, "a hexagon head");
    let v = t.ok("assembly.info", json!({}));
    assert_eq!(v["report"]["ok"], true, "{v}");
    assert_eq!(v["report"]["dof"], 0, "{v}");
}

#[test]
fn a_round_face_has_no_side_and_that_is_said() {
    let mut t = T::new("faces");
    t.plate(6.0);
    t.standard("iso4762", "M6", Some(20.0));
    t.put();
    let v = t.call(
        "assembly.constrain",
        json!({"kind": "insert",
               "a": {"occurrence": "Plate", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "Part", "edge": {"near": on(3.0, 0.0)}}}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(
        v["warnings"].to_string().contains("Which way round"),
        "nothing said: {v}"
    );
    // with two circles there is nothing to say
    t.ok(
        "assembly.remove_constraint",
        json!({"constraint": "Insert:1"}),
    );
    let v = t.insert(mouth(3.0, TOP), on(3.0, 0.0), json!({"name": "Second"}));
    assert!(!v["warnings"].to_string().contains("Which way"), "{v}");
}
