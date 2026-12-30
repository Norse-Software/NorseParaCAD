#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bolted connections (`assembly.bolt_propose`, `bolt_add`, `bolt_check`, `bolt_update`): plates of
//! 40 x 40 with holes, laid on each other. Every length expected is worked out by hand here, from
//! the sizes of the standards written as numbers:
//!
//! * M6: washer ISO 7089 1.6 thick, nut ISO 4032 5.2 high, pitch 1, so a through bolt needs the
//!   stack + 2 x 1.6 + 5.2 + 2 x 1 = the stack + 10.4 (two washers, two pitches out of the nut);
//! * M8: washer 1.6; in a threaded hole the stack + 1.6 + one diameter in steel, two in aluminium.
//!
//! ISO 4017 lengths run ... 16, 20, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 80 ...

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const WASHER: f64 = 1.6;
const NUT_M6: f64 = 5.2;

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
        let dir = std::env::temp_dir().join(format!("sf-bolted-{}-{name}", std::process::id()));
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

    fn refused(&mut self, name: &str, args: Value) -> (String, String) {
        let v = self.call(name, args.clone());
        assert_eq!(v["ok"], json!(false), "{name} {args}: {v}");
        (
            v["error"]["code"].as_str().unwrap().to_owned(),
            v["error"]["message"].as_str().unwrap().to_owned(),
        )
    }

    fn cut(&mut self, x: f64, y: f64, z: f64, across: f64, deep: f64) {
        self.ok(
            "feature.add_primitive",
            json!({"kind": "cylinder", "a": across / 2.0, "b": deep, "operation": "cut",
                   "origin": [x, y, z]}),
        );
    }

    /// A plate of 40 x 40, `thick` high, with through holes at (x, y) of a width.
    fn plate(&mut self, file: &str, thick: f64, holes: &[(f64, f64, f64)]) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 40, "c": thick}),
        );
        for (x, y, across) in holes {
            self.cut(*x, *y, -1.0, *across, thick + 2.0);
        }
        self.save(file);
    }

    fn save(&mut self, file: &str) {
        let d = self.ok("document.save", json!({"path": file, "overwrite": true}))["doc"].clone();
        self.ok("document.close", json!({"doc": d}));
    }

    /// A plate with a threaded hole M8 at (20, 20) from its top, `thread` deep (through when
    /// `None`).
    fn threaded(&mut self, file: &str, thick: f64, material: &str, thread: Option<f64>) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 40, "c": thick}),
        );
        self.ok(
            "feature.add_workplane",
            json!({"name": "Top", "base": "XY", "offset": thick}),
        );
        let sk = self.ok("sketch.new", json!({"plane": "Top"}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [20, 20], "radius": 2}),
        );
        let mut hole = json!({"sketch_id": sk, "standard": "M8", "purpose": "tapped"});
        if let Some(t) = thread {
            hole["through"] = json!(false);
            hole["depth"] = json!(t);
        }
        self.ok("feature.add_hole", hole);
        self.ok("part.set_material", json!({"material": material}));
        self.save(file);
    }

    /// An assembly of files, each at a height.
    fn stack(&mut self, files: &[(&str, f64)]) -> Value {
        let doc = self.ok("assembly.new", json!({}))["doc"].clone();
        for (f, z) in files {
            self.ok(
                "assembly.place",
                json!({"path": f, "position": [0, 0, z], "grounded": true}),
            );
        }
        doc
    }

    fn info(&mut self) -> Value {
        self.ok("assembly.info", json!({}))
    }

    /// The bottom and top of a component.
    fn heights(&mut self, name: &str) -> (f64, f64) {
        let b = self.bbox(name);
        (b.0[2], b.1[2])
    }

    fn bbox(&mut self, name: &str) -> ([f64; 3], [f64; 3]) {
        let info = self.info();
        let o = info["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["name"] == name)
            .unwrap_or_else(|| panic!("no {name}: {info}"))
            .clone();
        let v = |k: &str| [0, 1, 2].map(|i| o["bbox"][k][i].as_f64().unwrap());
        (v("min"), v("max"))
    }

    /// How many of each file the parts list has.
    fn counts(&mut self) -> Vec<(String, i64)> {
        let mut v: Vec<(String, i64)> = self.ok("assembly.bom", json!({}))["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["part_number"].as_str().unwrap().to_owned(),
                    r["quantity"].as_i64().unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// The wall of a hole of radius `r` at (x, 20), picked at height `z` of the plate.
fn wall(plate: &str, x: f64, r: f64, z: f64) -> Value {
    json!({"occurrence": plate, "face": {"near": [x + r, 20, z]}})
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn number<'a>(c: &'a Value, what: &str) -> &'a Value {
    c["numbers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["what"] == what)
        .unwrap_or_else(|| panic!("no {what} in {c}"))
}

#[test]
fn a_known_stack_gives_the_length_worked_out_by_hand() {
    let mut t = T::new("known");
    t.plate("a.sforge", 10.0, &[(20.0, 20.0, 6.6)]);
    t.plate("b.sforge", 12.0, &[(20.0, 20.0, 6.6)]);
    t.stack(&[("a.sforge", 0.0), ("b.sforge", 10.0)]);
    let holes = json!({"holes": [wall("b:1", 20.0, 3.3, 6.0)]});
    let p = t.ok("assembly.bolt_propose", holes.clone());
    let c = &p["connections"][0];
    // 22 + 10.4 = 32.4: the shortest made is 35
    assert!(near(f(&c["clamped"]), 22.0), "{c}");
    assert!(near(f(&c["needed"]), 32.4), "{c}");
    assert_eq!(c["bolt"]["title"], "ISO 4017 M6x35");
    assert_eq!(c["washer"]["title"], "ISO 7089 M6");
    assert_eq!(c["nut_washer"]["title"], "ISO 7089 M6");
    assert_eq!(c["nut"]["title"], "ISO 4032 M6");
    // 35 - 1.6 - 22 - 1.6 - 5.2 = 4.6 of thread out of the nut
    assert!(near(f(&c["stands_out"]), 4.6), "{c}");
    // the two components, the top one first, with their own thickness
    assert_eq!(c["stack"][0]["component"], "b:1");
    assert!(near(f(&c["stack"][0]["thickness"]), 12.0));
    assert!(near(f(&c["stack"][1]["thickness"]), 10.0));
    // every number says where it is from and how far it is checked
    for n in c["numbers"].as_array().unwrap() {
        assert!(!n["source"].as_str().unwrap().is_empty(), "{n}");
        assert!(!n["verified"].as_str().unwrap().is_empty(), "{n}");
    }
    assert_eq!(number(c, "nut height")["source"], "ISO 4032, M6 m");
    assert_eq!(number(c, "nut height")["verified"], "cross-checked");
    assert_eq!(number(c, "clearance hole, close")["value"], json!(6.4));
    assert_eq!(number(c, "clearance hole, close")["verified"], "unverified");
    assert_eq!(number(c, "clamped")["verified"], "measured");
    // proposing changes nothing
    assert_eq!(t.info()["occurrences"].as_array().unwrap().len(), 2);
    assert!(!t.dir.join("ISO 4017 M6x35.sforge").exists());

    // placed: the washer on the top plate (22), the head on it, the tip 35 lower; under the bottom
    // plate (0) the other washer and the nut
    let made = t.ok("assembly.bolt_add", holes);
    assert_eq!(made["report"]["ok"], json!(true), "{made}");
    assert_eq!(made["connections"][0]["name"], "Bolted:1");
    let top = 22.0 + WASHER;
    let (lo, hi) = t.heights("ISO 4017 M6x35:1");
    assert!(near(lo, top - 35.0) && near(hi, top + 4.0), "{lo} {hi}");
    let (lo, hi) = t.heights("ISO 7089 M6:1");
    assert!(near(lo, 22.0) && near(hi, top), "{lo} {hi}");
    let (lo, hi) = t.heights("ISO 7089 M6:2");
    assert!(near(lo, -WASHER) && near(hi, 0.0), "{lo} {hi}");
    let (lo, hi) = t.heights("ISO 4032 M6:1");
    assert!(near(lo, -WASHER - NUT_M6) && near(hi, -WASHER), "{lo} {hi}");
    let b = t.bbox("ISO 7089 M6:1");
    assert!(near(b.0[0], 14.0) && near(b.1[1], 26.0), "{b:?}");
    // the parts list counts them
    assert_eq!(
        t.counts(),
        [
            ("ISO 4017 M6x35".to_owned(), 1),
            ("ISO 4032 M6".to_owned(), 1),
            ("ISO 7089 M6".to_owned(), 2),
            ("a".to_owned(), 1),
            ("b".to_owned(), 1),
        ]
    );
    // held: each of the four can only turn about its axis
    assert_eq!(made["report"]["dof"], json!(4), "{}", made["report"]);
    assert_eq!(t.info()["bolted"][0]["state"], "ok", "{}", t.info());

    // one step to undo, and to make again
    t.ok("session.undo", json!({}));
    let info = t.info();
    assert_eq!(info["occurrences"].as_array().unwrap().len(), 2);
    assert!(info["constraints"].as_array().unwrap().is_empty());
    assert!(info.get("bolted").is_none(), "{info}");
    t.ok("session.redo", json!({}));
    assert_eq!(t.info()["occurrences"].as_array().unwrap().len(), 6);

    // saved and opened again the connection is still known
    let d = t.ok("document.save", json!({"path": "asm.sforge"}))["doc"].clone();
    t.ok("document.close", json!({"doc": d}));
    t.ok("document.open", json!({"path": "asm.sforge"}));
    let c = t.ok("assembly.bolt_check", json!({}));
    assert_eq!(c["connections"][0]["state"], "ok", "{c}");
    assert_eq!(c["connections"][0]["title"], "ISO 4017 M6x35");
}

#[test]
fn the_edge_between_two_lengths() {
    let mut t = T::new("edge");
    // 24.6 + 10.4 = 35 to the hair; a hundredth more needs the next length
    t.plate("a.sforge", 24.6, &[(20.0, 20.0, 6.6)]);
    t.plate("b.sforge", 24.61, &[(20.0, 20.0, 6.6)]);
    t.stack(&[("a.sforge", 0.0), ("b.sforge", 200.0)]);
    for (name, needed, length) in [("a:1", 35.0, 35.0), ("b:1", 35.01, 40.0)] {
        let p = t.ok(
            "assembly.bolt_propose",
            json!({"holes": [wall(name, 20.0, 3.3, 6.0)]}),
        );
        let c = &p["connections"][0];
        assert!(near(f(&c["needed"]), needed), "{c}");
        assert_eq!(c["length"], json!(length), "{c}");
    }
    // what is asked for moves the edge: one pitch out of the nut is one mm less
    let p = t.ok(
        "assembly.bolt_propose",
        json!({"holes": [wall("b:1", 20.0, 3.3, 6.0)], "choice": {"protrusion": 1}}),
    );
    assert_eq!(p["connections"][0]["length"], json!(35.0));
    // a length asked for must do
    let (code, why) = t.refused(
        "assembly.bolt_propose",
        json!({"holes": [wall("b:1", 20.0, 3.3, 6.0)], "choice": {"length": 35}}),
    );
    assert_eq!(code, "too_short");
    assert!(why.contains("35.01"), "{why}");
}

#[test]
fn no_size_for_the_hole_and_no_length_for_the_stack() {
    let mut t = T::new("nosize");
    // 6.0 is wider than the coarse hole of M5 (5.8) and tighter than the close one of M6 (6.4)
    t.plate("a.sforge", 10.0, &[(20.0, 20.0, 6.0)]);
    // 60 + 10.4 is more than the longest M6 (60)
    t.plate("thick.sforge", 60.0, &[(20.0, 20.0, 6.6)]);
    t.stack(&[("a.sforge", 0.0), ("thick.sforge", 100.0)]);
    let holes = json!([wall("a:1", 20.0, 3.0, 5.0)]);
    let (code, why) = t.refused("assembly.bolt_add", json!({"holes": holes}));
    assert_eq!(code, "no_fitting_size");
    assert!(why.contains("6 mm"), "{why}");
    // a smaller bolt may be asked for, and is warned about; a bigger one does not go in
    let v = t.call(
        "assembly.bolt_propose",
        json!({"holes": holes, "choice": {"size": "M5"}}),
    );
    assert_eq!(v["result"]["connections"][0]["size"], "M5", "{v}");
    assert!(v["warnings"].to_string().contains("coarse"), "{v}");
    let (code, _) = t.refused(
        "assembly.bolt_propose",
        json!({"holes": holes, "choice": {"size": "M8"}}),
    );
    assert_eq!(code, "no_fitting_size");
    let (code, why) = t.refused(
        "assembly.bolt_add",
        json!({"holes": [wall("thick:1", 20.0, 3.3, 5.0)]}),
    );
    assert_eq!(code, "no_length");
    assert!(why.contains("70.4") && why.contains("60"), "{why}");
    // nothing was placed by any of it
    assert_eq!(t.info()["occurrences"].as_array().unwrap().len(), 2);
}

#[test]
fn holes_off_one_axis_are_refused_with_how_far() {
    let mut t = T::new("offaxis");
    t.plate("a.sforge", 10.0, &[(20.0, 20.0, 6.6)]);
    t.plate("b.sforge", 10.0, &[(21.5, 20.0, 6.6)]);
    t.plate("c.sforge", 10.0, &[(35.0, 20.0, 6.6)]);
    t.stack(&[("a.sforge", 0.0), ("b.sforge", 10.0)]);
    let (code, why) = t.refused(
        "assembly.bolt_add",
        json!({"holes": [wall("a:1", 20.0, 3.3, 5.0)]}),
    );
    assert_eq!(code, "holes_not_coaxial");
    assert!(why.contains("1.5 mm") && why.contains("b:1"), "{why}");
    // a hole somewhere else is no hole here: the plate is in the way
    t.stack(&[("a.sforge", 0.0), ("c.sforge", 10.0)]);
    let (code, why) = t.refused(
        "assembly.bolt_add",
        json!({"holes": [wall("a:1", 20.0, 3.3, 5.0)]}),
    );
    assert_eq!(code, "in_the_way");
    assert!(why.contains("c:1"), "{why}");
}

#[test]
fn into_a_threaded_hole_by_the_material_and_no_deeper_than_the_thread() {
    let mut t = T::new("thread");
    t.plate("lid.sforge", 10.0, &[(20.0, 20.0, 9.0)]);
    t.threaded("steel.sforge", 30.0, "Steel, Mild", Some(20.0));
    t.threaded("alu.sforge", 30.0, "Aluminium 6061", Some(17.0));
    t.threaded("thin.sforge", 6.0, "Steel, Mild", None);
    let lid = json!([wall("lid:1", 20.0, 4.5, 5.0)]);

    // steel: 1.6 + 10 + 8 = 19.6: 20 long, 8.4 held
    t.stack(&[("steel.sforge", 0.0), ("lid.sforge", 30.0)]);
    let made = t.ok("assembly.bolt_add", json!({"holes": lid}));
    let p = &made["connections"][0];
    assert_eq!(p["title"], "ISO 4017 M8x20", "{made}");
    assert_eq!(p["parts"].as_array().unwrap().len(), 2, "no nut: {p}");
    let (lo, hi) = t.heights("ISO 4017 M8x20:1");
    assert!(
        near(lo, 40.0 + WASHER - 20.0) && near(hi, 40.0 + WASHER + 5.3),
        "{lo} {hi}"
    );
    // picked from the threaded part it is the same connection
    t.ok("session.undo", json!({}));
    let p = t.ok(
        "assembly.bolt_propose",
        json!({"holes": [{"occurrence": "steel:1", "face": {"near": [23.4, 20, 20]}}]}),
    );
    let c = &p["connections"][0];
    assert_eq!(c["bolt"]["title"], "ISO 4017 M8x20", "{c}");
    assert!(near(f(&c["into"]["held"]), 8.4), "{c}");
    assert!(near(f(&c["most"]), 31.6), "1.6 + 10 + 20: {c}");

    // aluminium: 1.6 + 10 + 16 = 27.6 at least, 1.6 + 10 + 17 = 28.6 at most, and no bolt there
    t.stack(&[("alu.sforge", 0.0), ("lid.sforge", 30.0)]);
    let (code, why) = t.refused("assembly.bolt_add", json!({"holes": lid}));
    assert_eq!(code, "no_length");
    assert!(why.contains("27.6") && why.contains("28.6"), "{why}");
    // asked to hold 1.5 d it takes the 25 (24 long or more)
    let p = t.ok(
        "assembly.bolt_propose",
        json!({"holes": lid, "choice": {"engagement": 1.5}}),
    );
    assert_eq!(p["connections"][0]["length"], json!(25.0));
    // 20 d is more thread than there is
    let (code, _) = t.refused(
        "assembly.bolt_add",
        json!({"holes": lid, "choice": {"engagement": 20}}),
    );
    assert_eq!(code, "engagement_short");

    // a thread right through a plate thinner than the bolt is wide
    t.stack(&[("thin.sforge", 0.0), ("lid.sforge", 6.0)]);
    let (code, why) = t.refused("assembly.bolt_add", json!({"holes": lid}));
    assert_eq!(code, "engagement_short");
    assert!(why.contains("6 mm") && why.contains("8 mm"), "{why}");
    let p = t.ok(
        "assembly.bolt_propose",
        json!({"holes": lid, "choice": {"engagement": 0.7}}),
    );
    // 1.6 + 10 + 5.6 = 17.2: 20, which may stand out below
    assert_eq!(p["connections"][0]["length"], json!(20.0));
}

#[test]
fn a_thicker_plate_is_told_and_the_bolt_made_longer() {
    let mut t = T::new("thicker");
    t.plate("a.sforge", 10.0, &[(20.0, 20.0, 6.6)]);
    t.plate("b.sforge", 12.0, &[(20.0, 20.0, 6.6)]);
    t.stack(&[("b.sforge", 10.0), ("a.sforge", 0.0)]);
    let made = t.ok(
        "assembly.bolt_add",
        json!({"holes": [wall("b:1", 20.0, 3.3, 6.0)]}),
    );
    let ids = |v: &Value| -> Vec<i64> {
        v["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].as_i64().unwrap())
            .collect()
    };
    let before = ids(&made);
    let doc = t.ok("document.save", json!({"path": "asm.sforge"}))["doc"].clone();

    // 12 becomes 18: 28 + 10.4 = 38.4, so 35 is too short and 40 it is
    std::thread::sleep(std::time::Duration::from_millis(20));
    t.plate("b.sforge", 18.0, &[(20.0, 20.0, 6.6)]);
    t.ok("document.activate", json!({"doc": doc}));
    let info = t.call("assembly.info", json!({}));
    assert_eq!(info["result"]["bolted"][0]["state"], "too_short", "{info}");
    assert!(info["warnings"].to_string().contains("38.4"), "{info}");
    let c = t.ok("assembly.bolt_check", json!({}));
    let c = &c["connections"][0];
    assert_eq!(c["length"], json!(35.0));
    assert_eq!(c["should_be"]["length"], json!(40.0));
    assert!(near(f(&c["clamped"]), 28.0) && near(f(&c["clamped_when_made"]), 22.0));

    let u = t.ok("assembly.bolt_update", json!({}));
    assert_eq!(u["updated"][0]["was"], "ISO 4017 M6x35");
    assert_eq!(u["updated"][0]["title"], "ISO 4017 M6x40");
    assert_eq!(u["report"]["ok"], json!(true), "{u}");
    assert_eq!(ids(&u), before, "the same components");
    let (lo, hi) = t.heights("ISO 4017 M6x40:1");
    let top = 28.0 + WASHER;
    assert!(near(lo, top - 40.0) && near(hi, top + 4.0), "{lo} {hi}");
    assert_eq!(t.ok("assembly.bolt_check", json!({}))["wrong"], json!(0));
    assert_eq!(t.info()["constraints"].as_array().unwrap().len(), 4);
    let counts = t.counts();
    assert!(
        counts.contains(&("ISO 4017 M6x40".to_owned(), 1)),
        "{counts:?}"
    );
    assert!(!counts.iter().any(|c| c.0.contains("x35")), "{counts:?}");
    // one step
    t.ok("session.undo", json!({}));
    assert_eq!(t.info()["bolted"][0]["state"], "too_short");
    t.ok("session.redo", json!({}));

    // thinner than it was: the bolt still holds, but a shorter one is enough (8 + 10 + 10.4 = 28.4)
    std::thread::sleep(std::time::Duration::from_millis(20));
    t.plate("b.sforge", 8.0, &[(20.0, 20.0, 6.6)]);
    t.ok("document.activate", json!({"doc": doc}));
    let c = t.ok("assembly.bolt_check", json!({}));
    assert_eq!(c["connections"][0]["state"], "longer_than_needed", "{c}");
    assert_eq!(c["connections"][0]["should_be"]["length"], json!(30.0));
    let u = t.ok("assembly.bolt_update", json!({"connection": "Bolted:1"}));
    assert_eq!(u["updated"][0]["length"], json!(30.0));

    // the hole is gone: said, and nothing else changed
    std::thread::sleep(std::time::Duration::from_millis(20));
    t.plate("b.sforge", 8.0, &[]);
    t.ok("document.activate", json!({"doc": doc}));
    let c = t.ok("assembly.bolt_check", json!({}));
    assert_eq!(c["connections"][0]["state"], "broken", "{c}");
    let (code, _) = t.refused("assembly.bolt_update", json!({"connection": "Bolted:1"}));
    assert_eq!(code, "hole_gone");
}

#[test]
fn a_counterbore_takes_a_cap_screw_on_its_floor() {
    let mut t = T::new("cbore");
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 10}),
    );
    t.cut(20.0, 20.0, -1.0, 6.6, 12.0);
    t.cut(20.0, 20.0, 3.5, 11.0, 10.0);
    t.save("top.sforge");
    t.plate("b.sforge", 12.0, &[(20.0, 20.0, 6.6)]);
    t.stack(&[("b.sforge", 0.0), ("top.sforge", 12.0)]);
    let holes = json!([wall("top:1", 20.0, 3.3, 2.0)]);
    // the floor is 3.5 up in the top plate: 15.5 clamped. A hex head (11.5 across the corners) and
    // a washer (12) do not go in 11; the cap head (10) does, without a washer.
    // 15.5 + 1.6 + 5.2 + 2 = 24.3: 25
    let made = t.ok("assembly.bolt_add", json!({"holes": holes}));
    assert_eq!(made["connections"][0]["title"], "ISO 4762 M6x25", "{made}");
    assert_eq!(made["connections"][0]["parts"].as_array().unwrap().len(), 3);
    let (lo, hi) = t.heights("ISO 4762 M6x25:1");
    assert!(near(lo, 15.5 - 25.0) && near(hi, 15.5 + 6.0), "{lo} {hi}");
    t.ok("session.undo", json!({}));
    // asked for, the hex head is refused with the reason
    let (code, why) = t.refused(
        "assembly.bolt_add",
        json!({"holes": holes, "choice": {"kind": "iso4017", "washer": "none"}}),
    );
    assert_eq!(code, "head_does_not_fit");
    assert!(why.contains("11.5") && why.contains("11 mm"), "{why}");
}

#[test]
fn a_chamfered_hole_seats_the_washer_on_the_face() {
    let mut t = T::new("chamfer");
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 10}),
    );
    t.cut(20.0, 20.0, -1.0, 6.6, 12.0);
    t.ok(
        "feature.add_chamfer",
        json!({"distance": 0.5, "edges": [{"where": {"type": "circle", "radius": 3.3}}]}),
    );
    t.save("a.sforge");
    t.stack(&[("a.sforge", 0.0)]);
    let p = t.ok(
        "assembly.bolt_add",
        json!({"holes": [wall("a:1", 20.0, 3.3, 5.0)]}),
    );
    // the whole plate counts, chamfers and all: 10 + 10.4 = 20.4
    assert!(near(f(&p["connections"][0]["clamped"]), 10.0), "{p}");
    assert_eq!(p["connections"][0]["length"], json!(25.0));
    let (lo, _) = t.heights("ISO 7089 M6:1");
    assert!(near(lo, 10.0), "{lo}");
}

#[test]
fn every_hole_like_it_at_once_and_the_head_at_either_end() {
    let mut t = T::new("alike");
    let four = [
        (10.0, 10.0, 6.6),
        (30.0, 10.0, 6.6),
        (10.0, 30.0, 6.6),
        (30.0, 30.0, 6.6),
    ];
    let mut five = four.to_vec();
    five.push((20.0, 20.0, 9.0));
    t.plate("a.sforge", 10.0, &five);
    // one of the four has no hole under it
    t.plate("b.sforge", 10.0, &four[..3]);
    t.stack(&[("b.sforge", 0.0), ("a.sforge", 10.0)]);
    let hole = json!([{"occurrence": "a:1", "face": {"near": [13.3, 10, 5]}}]);
    let made = t.ok("assembly.bolt_add", json!({"holes": hole, "alike": true}));
    assert_eq!(made["connections"].as_array().unwrap().len(), 3, "{made}");
    assert_eq!(made["skipped"].as_array().unwrap().len(), 1);
    assert_eq!(made["skipped"][0]["code"], "in_the_way");
    // 20 + 10.4 = 30.4: 35
    assert_eq!(
        t.counts(),
        [
            ("ISO 4017 M6x35".to_owned(), 3),
            ("ISO 4032 M6".to_owned(), 3),
            ("ISO 7089 M6".to_owned(), 6),
            ("a".to_owned(), 1),
            ("b".to_owned(), 1),
        ]
    );
    // the hole is taken now
    let (code, why) = t.refused("assembly.bolt_add", json!({"holes": hole}));
    assert_eq!(code, "hole_in_use");
    assert!(why.contains("Bolted:1"), "{why}");
    // the plate picked is the top one, so the head is up; one connection turned over
    assert!(near(t.heights("ISO 4017 M6x35:1").1, 20.0 + WASHER + 4.0));
    let id = made["connections"][0]["id"].clone();
    t.ok(
        "assembly.bolt_update",
        json!({"connection": id, "flip": true}),
    );
    let (lo, hi) = t.heights("ISO 4017 M6x35:1");
    assert!(
        near(lo, -WASHER - 4.0) && near(hi, -WASHER + 35.0),
        "{lo} {hi}"
    );
    assert_eq!(t.ok("assembly.bolt_check", json!({}))["wrong"], json!(0));
    // undone in one step, all three go at once
    t.ok("session.undo", json!({}));
    t.ok("session.undo", json!({}));
    assert_eq!(t.info()["occurrences"].as_array().unwrap().len(), 2);
}

#[test]
fn the_edge_picked_says_where_the_head_goes_and_turned_parts_are_read_right() {
    let mut t = T::new("turned");
    t.plate("a.sforge", 10.0, &[(20.0, 20.0, 6.6)]);
    t.ok("assembly.new", json!({}));
    // standing on its side: the hole runs along the assembly's Y, from y = 0 to y = -10
    t.ok(
        "assembly.place",
        json!({"path": "a.sforge", "rotate": {"axis": [1, 0, 0], "angle_deg": 90}}),
    );
    let edge = |z: f64| json!({"holes": [{"occurrence": "a:1", "edge": {"near": [23.3, 20, z]}}]});
    for (z, way, at) in [(0.0, 1.0, 0.0), (10.0, -1.0, -10.0)] {
        let p = t.ok("assembly.bolt_propose", edge(z));
        let c = &p["connections"][0];
        assert!(near(f(&c["towards_head"][1]), way), "{c}");
        assert!(
            near(f(&c["at"][1]), at) && near(f(&c["at"][2]), 20.0),
            "{c}"
        );
    }
    // turned over, the head is at the end that was not picked
    let mut over = edge(0.0);
    over["flip"] = json!(true);
    let p = t.ok("assembly.bolt_propose", over);
    assert!(
        near(f(&p["connections"][0]["towards_head"][1]), -1.0),
        "{p}"
    );
    // 10 + 10.4 = 20.4: 25; the head beyond y = -10
    t.ok("assembly.bolt_add", edge(10.0));
    let b = t.bbox("ISO 4017 M6x25:1");
    assert!(
        near(b.0[1], -10.0 - WASHER - 4.0) && near(b.1[1], -10.0 - WASHER + 25.0),
        "{b:?}"
    );
    assert!(near((b.0[0] + b.1[0]) / 2.0, 20.0) && near((b.0[2] + b.1[2]) / 2.0, 20.0));
}

#[test]
fn a_part_changed_or_taken_out_by_hand_is_told_and_put_back() {
    let mut t = T::new("byhand");
    t.plate("a.sforge", 10.0, &[(20.0, 20.0, 6.6)]);
    t.stack(&[("a.sforge", 0.0)]);
    let holes = json!([wall("a:1", 20.0, 3.3, 5.0)]);
    t.ok("assembly.bolt_add", json!({"holes": holes}));
    let state = |t: &mut T| {
        let c = t.ok("assembly.bolt_check", json!({}));
        c["connections"][0]["state"].as_str().unwrap().to_owned()
    };
    assert_eq!(state(&mut t), "ok");
    t.ok("assembly.remove", json!({"occurrence": "ISO 4032 M6:1"}));
    assert_eq!(state(&mut t), "incomplete");
    t.ok("assembly.bolt_update", json!({}));
    assert_eq!(state(&mut t), "ok");
    assert!(near(t.heights("ISO 4032 M6:1").1, -WASHER));
    // another washer, no washer: the parts follow
    t.ok(
        "assembly.bolt_update",
        json!({"connection": "Bolted:1", "choice": {"washer": "none", "nut_washer": "none"}}),
    );
    // 10 + 5.2 + 2 = 17.2: 20
    assert_eq!(
        t.counts(),
        [
            ("ISO 4017 M6x20".to_owned(), 1),
            ("ISO 4032 M6".to_owned(), 1),
            ("a".to_owned(), 1),
        ]
    );
    assert_eq!(state(&mut t), "ok");
    // without its bolt there is no connection
    t.ok("assembly.remove", json!({"occurrence": "ISO 4017 M6x20:1"}));
    let c = t.ok("assembly.bolt_check", json!({}));
    assert!(c["connections"].as_array().unwrap().is_empty(), "{c}");
}

#[test]
fn what_is_not_a_hole_or_has_no_way_through_is_refused() {
    let mut t = T::new("nohole");
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    );
    t.cut(20.0, 20.0, 10.0, 6.6, 20.0);
    t.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3.3, "b": 10, "operation": "join", "origin": [8, 8, 20]}),
    );
    t.save("a.sforge");
    t.stack(&[("a.sforge", 0.0)]);
    let pick = |near: [f64; 3]| json!({"holes": [{"occurrence": "a:1", "face": {"near": near}}]});
    // a blind hole, a pin, a flat face
    let (code, _) = t.refused("assembly.bolt_add", pick([23.3, 20.0, 15.0]));
    assert_eq!(code, "blind_hole");
    let (code, _) = t.refused("assembly.bolt_add", pick([11.3, 8.0, 25.0]));
    assert_eq!(code, "not_a_hole");
    let (code, _) = t.refused("assembly.bolt_add", pick([35.0, 35.0, 20.0]));
    assert_eq!(code, "not_a_hole");
    let (code, _) = t.refused("assembly.bolt_add", json!({"holes": []}));
    assert_eq!(code, "invalid_input");
    let (code, _) = t.refused(
        "assembly.bolt_add",
        json!({"holes": [{"occurrence": "a:1", "face": {"near": [23.3, 20, 15]}}],
               "choice": {"washer": "iso4032"}}),
    );
    assert_eq!(code, "unknown_kind");
}

#[test]
fn a_bush_in_a_plate_and_a_fork_round_a_link_are_read_as_one_stack() {
    let mut t = T::new("nested");
    // a plate with a hole of 20 and a bush in it, 6.6 inside: 10 clamped, not 20
    t.plate("wide.sforge", 10.0, &[(20.0, 20.0, 20.0)]);
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 10, "origin": [20, 20, 0]}),
    );
    t.cut(20.0, 20.0, -1.0, 6.6, 12.0);
    t.save("bush.sforge");
    t.stack(&[("wide.sforge", 0.0), ("bush.sforge", 0.0)]);
    let p = t.ok(
        "assembly.bolt_add",
        json!({"holes": [wall("bush:1", 20.0, 3.3, 5.0)]}),
    );
    assert!(near(f(&p["connections"][0]["clamped"]), 10.0), "{p}");
    assert_eq!(p["connections"][0]["title"], "ISO 4017 M6x25");

    // a fork with ears 0 to 10 and 30 to 40, and a link of 20 between them: 40 + 10.4 = 50.4: 55
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 40}),
    );
    t.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 50, "b": 42, "c": 20, "operation": "cut", "origin": [-1, -1, 10]}),
    );
    t.cut(20.0, 20.0, -1.0, 6.6, 42.0);
    t.save("fork.sforge");
    t.plate("link.sforge", 20.0, &[(20.0, 20.0, 6.6)]);
    let ear = json!({"holes": [wall("fork:1", 20.0, 3.3, 35.0)]});
    t.stack(&[("fork.sforge", 0.0), ("link.sforge", 10.0)]);
    let p = t.ok("assembly.bolt_propose", ear.clone());
    assert!(near(f(&p["connections"][0]["clamped"]), 40.0), "{p}");
    assert_eq!(p["connections"][0]["length"], json!(55.0));
    // without the link the upper ear is all that is clamped, and the other ear is named: 20.4: 25
    t.stack(&[("fork.sforge", 0.0)]);
    let p = t.ok("assembly.bolt_propose", ear);
    let c = &p["connections"][0];
    assert!(near(f(&c["clamped"]), 10.0), "{c}");
    assert_eq!(c["length"], json!(25.0));
    assert!(near(f(&c["not_touching"]["gap"]), 20.0), "{c}");
}

#[test]
fn a_mirrored_threaded_part_is_read_where_it_stands() {
    let mut t = T::new("mirror");
    t.plate("lid.sforge", 10.0, &[(20.0, 20.0, 9.0)]);
    t.threaded("steel.sforge", 30.0, "Steel, Mild", Some(20.0));
    t.stack(&[("steel.sforge", 0.0)]);
    // its image in the plane z = -100 stands from -230 to -200, and its thread runs in from below,
    // where the lid lies
    t.ok(
        "assembly.mirror_components",
        json!({"components": ["steel:1"], "plane": "XY", "offset": -100}),
    );
    t.ok(
        "assembly.place",
        json!({"path": "lid.sforge", "position": [0, 0, -240], "grounded": true}),
    );
    let made = t.ok(
        "assembly.bolt_add",
        json!({"holes": [wall("lid:1", 20.0, 4.5, 5.0)]}),
    );
    assert_eq!(made["connections"][0]["title"], "ISO 4017 M8x20", "{made}");
    let (lo, hi) = t.heights("ISO 4017 M8x20:1");
    assert!(
        near(lo, -240.0 - WASHER - 5.3) && near(hi, -240.0 - WASHER + 20.0),
        "{lo} {hi}"
    );
}

#[test]
fn a_length_chosen_by_hand_is_kept_while_it_fits() {
    let mut t = T::new("chosen");
    t.plate("a.sforge", 22.0, &[(20.0, 20.0, 6.6)]);
    let doc = t.stack(&[("a.sforge", 0.0)]);
    // 32.4 is needed; the 40 was asked for, and is not called too long
    t.ok(
        "assembly.bolt_add",
        json!({"holes": [wall("a:1", 20.0, 3.3, 5.0)], "choice": {"length": 40}}),
    );
    let c = t.ok("assembly.bolt_check", json!({}));
    assert_eq!(c["connections"][0]["state"], "ok", "{c}");
    // 34 + 10.4 = 44.4: the 40 does not do any more, and the shortest that does takes its place
    std::thread::sleep(std::time::Duration::from_millis(20));
    t.plate("a.sforge", 34.0, &[(20.0, 20.0, 6.6)]);
    t.ok("document.activate", json!({"doc": doc}));
    let c = t.ok("assembly.bolt_check", json!({}));
    assert_eq!(c["connections"][0]["state"], "too_short", "{c}");
    let u = t.ok("assembly.bolt_update", json!({}));
    assert_eq!(u["updated"][0]["title"], "ISO 4017 M6x45", "{u}");
}
