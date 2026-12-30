#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Constraints to what is not on a body: the origin planes, axes and point of a component and of
//! the assembly, and the work planes, axes and points of a part. The block is 30 x 20 x 10 with its
//! corner at its origin, so where its box stands says where its origin is.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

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
        let dir = std::env::temp_dir().join(format!("sf-datum-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Rc::new(r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        s.attach_registry(Rc::clone(&r));
        let mut t = T { r, s, dir };
        t.block(&[]);
        t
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
            v["error"].to_string(),
        )
    }

    fn save(&mut self, file: &str) {
        let d = self.ok("document.save", json!({"path": file, "overwrite": true}))["doc"].clone();
        self.ok("document.close", json!({"doc": d}));
    }

    /// The block, with more features.
    fn block(&mut self, more: &[(&str, Value)]) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 30, "b": 20, "c": 10}),
        );
        for (c, a) in more {
            self.ok(c, a.clone());
        }
        self.save("block.sforge");
    }

    /// The block alone in an assembly, free, a little turned.
    fn alone(&mut self) {
        self.ok("assembly.new", json!({}));
        self.ok(
            "assembly.place",
            json!({"path": "block.sforge", "name": "Block", "position": [40, 7, -12],
                   "rotate": {"axis": [1, 2, 3], "angle_deg": 25}, "grounded": false}),
        );
    }

    fn hold(&mut self, kind: &str, a: Value, b: Value, more: Value) -> Value {
        let mut args = json!({"kind": kind, "a": a, "b": b});
        for (k, v) in more.as_object().unwrap() {
            args[k] = v.clone();
        }
        let v = self.ok("assembly.constrain", args.clone());
        assert_eq!(v["report"]["ok"], json!(true), "{args}: {v}");
        v
    }

    fn info(&mut self) -> Value {
        self.ok("assembly.info", json!({}))
    }

    fn assert_box(&mut self, name: &str, lo: [f64; 3], hi: [f64; 3]) {
        let v = self.info();
        let o = v["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["name"] == name)
            .unwrap()
            .clone();
        for k in 0..3 {
            let (a, b) = (
                o["bbox"]["min"][k].as_f64().unwrap(),
                o["bbox"]["max"][k].as_f64().unwrap(),
            );
            assert!(
                (a - lo[k]).abs() < 1e-3 && (b - hi[k]).abs() < 1e-3,
                "{name}: {o}; expected {lo:?} to {hi:?}"
            );
        }
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn own(datum: &str) -> Value {
    json!({"occurrence": "Block", "datum": datum})
}

fn asm(datum: &str) -> Value {
    json!({"datum": datum})
}

#[test]
fn three_planes_to_the_assemblys_planes_lock_a_part_to_the_origin() {
    let mut t = T::new("planes");
    t.alone();
    for (k, (plane, offset)) in [("XY", "5"), ("XZ", "0"), ("YZ", "2")].iter().enumerate() {
        let v = t.hold("flush", asm(plane), own(plane), json!({"offset": offset}));
        // a plane takes three of the six ways to move, the next two, the last one
        assert_eq!(v["report"]["dof"], json!([3, 1, 0][k]), "{v}");
    }
    t.assert_box("Block", [2.0, 0.0, 5.0], [32.0, 20.0, 15.0]);
    // the list says what is held, in words, and hands the picks back as they were given
    let v = t.info();
    let c = &v["constraints"][0];
    assert_eq!(c["a"]["name"], "Assembly", "{c}");
    assert_eq!(c["a"]["frame"], "XY plane", "{c}");
    assert_eq!(
        c["picks"]["a"],
        json!({"occurrence": 0, "datum": "XY"}),
        "{c}"
    );
    assert_eq!(c["picks"]["b"], own("XY"), "{c}");
    // by its number the assembly is the same thing, and the picks can be sent back
    let picks = c["picks"]["a"].clone();
    t.ok(
        "assembly.set_constraint",
        json!({"constraint": c["name"], "a": picks, "offset": 6}),
    );
    t.assert_box("Block", [2.0, 0.0, 6.0], [32.0, 20.0, 16.0]);
    // undone, saved, opened: as it was
    t.ok("session.undo", json!({}));
    t.assert_box("Block", [2.0, 0.0, 5.0], [32.0, 20.0, 15.0]);
    t.save("asm.sforge");
    t.ok("document.open", json!({"path": "asm.sforge"}));
    t.assert_box("Block", [2.0, 0.0, 5.0], [32.0, 20.0, 15.0]);
    assert_eq!(
        t.info()["report"]["message"],
        "1 component(s), Fully constrained"
    );
}

#[test]
fn the_planes_look_the_way_a_parts_planes_look() {
    // the XZ plane of a part looks along -Y, so 4 along it is y = -4
    let mut t = T::new("ways");
    t.alone();
    for plane in ["XY", "YZ"] {
        t.hold("flush", asm(plane), own(plane), json!({}));
    }
    t.hold("flush", asm("XZ"), own("XZ"), json!({"offset": 4}));
    t.assert_box("Block", [0.0, -4.0, 0.0], [30.0, 16.0, 10.0]);
}

#[test]
fn an_axis_and_the_point_at_the_origin() {
    let mut t = T::new("axis");
    t.alone();
    // point on point: three ways to move are gone
    let v = t.hold("mate", asm("origin"), own("origin"), json!({}));
    assert_eq!(v["report"]["dof"], 3, "{v}");
    let v = t.hold("mate", asm("Z"), own("X"), json!({"flip": true}));
    assert_eq!(v["report"]["dof"], 1, "{v}");
    // the block's X (30 long) now runs along the assembly's Z
    let i = t.info();
    let bb = &i["occurrences"][0]["bbox"];
    let (lo, hi) = (
        bb["min"][2].as_f64().unwrap(),
        bb["max"][2].as_f64().unwrap(),
    );
    assert!((hi - lo - 30.0).abs() < 1e-3, "{bb}");
    assert!(lo.abs() < 1e-3 || hi.abs() < 1e-3, "{bb}");
}

#[test]
fn a_work_plane_holds_and_is_followed_when_the_part_changes() {
    let at = |z: f64| {
        vec![
            (
                "feature.add_workplane",
                json!({"name": "Middle", "base": "XY", "offset": z}),
            ),
            (
                "feature.add_work_axis",
                json!({"name": "Hinge", "from": [30, 20, 0], "to": [30, 20, 10]}),
            ),
            (
                "feature.add_work_point",
                json!({"name": "Corner", "mode": "xyz", "xyz": [30, 20, 10]}),
            ),
        ]
    };
    let mut t = T::new("work");
    t.block(&at(4.0));
    t.alone();
    t.hold("flush", asm("XY"), own("Middle"), json!({}));
    t.hold("mate", asm("Z"), own("Hinge"), json!({}));
    t.hold("parallel", asm("XZ"), own("XZ"), json!({}));
    let i = t.info();
    let bb = i["occurrences"][0]["bbox"].clone();
    // the plane 4 up in the block lies on the assembly's XY, the far corner line on its Z
    assert!((bb["min"][2].as_f64().unwrap() + 4.0).abs() < 1e-3, "{bb}");
    for k in [0, 1] {
        let (a, b) = (
            bb["min"][k].as_f64().unwrap(),
            bb["max"][k].as_f64().unwrap(),
        );
        assert!(a.abs() < 1e-3 || b.abs() < 1e-3, "{bb}");
    }
    assert_eq!(
        i["occurrences"][0]["work_geometry"],
        json!({"planes": ["Middle"], "axes": ["Hinge"], "points": ["Corner"]})
    );
    // the plane is moved in the part, 4 to 7: the block follows
    std::thread::sleep(std::time::Duration::from_millis(20));
    t.block(&at(7.0));
    let i = t.info();
    let z = i["occurrences"][0]["bbox"]["min"][2].as_f64().unwrap();
    assert!((z + 7.0).abs() < 1e-3, "{i}");
    // taken out of the part, it is missed by name and nothing else is held in its place
    std::thread::sleep(std::time::Duration::from_millis(20));
    t.block(&[]);
    let i = t.info();
    assert_eq!(i["report"]["ok"], false, "{i}");
    let e = i["constraints"][0]["error"].as_str().unwrap();
    assert!(e.contains("no work plane called Middle"), "{e}");
}

#[test]
fn a_component_is_held_to_the_origin_of_another_and_to_faces() {
    let mut t = T::new("pair");
    t.alone();
    t.ok(
        "assembly.place",
        json!({"path": "block.sforge", "name": "Base", "position": [100, 0, 0], "grounded": true}),
    );
    // origin planes of two components, and a face to an origin plane of the other
    t.hold(
        "flush",
        json!({"occurrence": "Base", "datum": "YZ"}),
        own("YZ"),
        json!({"offset": 3}),
    );
    t.hold(
        "flush",
        json!({"occurrence": "Base", "datum": "XZ"}),
        own("XZ"),
        json!({}),
    );
    t.hold(
        "mate",
        json!({"occurrence": "Base", "face": {"where": {"facing": "top"}}}),
        own("XY"),
        json!({"flip": true}),
    );
    t.assert_box("Block", [103.0, 0.0, 10.0], [133.0, 20.0, 20.0]);
}

#[test]
fn a_mirrored_component_has_its_planes_mirrored() {
    let mut t = T::new("mirrored");
    t.block(&[(
        "feature.add_workplane",
        json!({"name": "Middle", "base": "YZ", "offset": 12}),
    )]);
    t.alone();
    let v = t.ok(
        "assembly.mirror_components",
        json!({"components": ["Block"], "plane": "YZ"}),
    );
    let copy = v["mirrored"][0]["mirror"].as_str().unwrap().to_owned();
    t.ok("assembly.remove", json!({"occurrence": "Block"}));
    t.ok(
        "assembly.set_component",
        json!({"occurrence": copy, "name": "Block"}),
    );
    // in the copy the block runs from its origin the other way along X, and Middle is 12 that way
    t.hold("mate", asm("YZ"), own("Middle"), json!({}));
    t.hold("flush", asm("XY"), own("XY"), json!({}));
    let i = t.info();
    let bb = &i["occurrences"][0]["bbox"];
    let (a, b) = (
        bb["min"][0].as_f64().unwrap(),
        bb["max"][0].as_f64().unwrap(),
    );
    // 12 of the 30 on one side of the assembly's YZ plane, 18 on the other
    let mut parts = [-a, b];
    parts.sort_by(f64::total_cmp);
    assert!(
        (parts[0] - 12.0).abs() < 1e-3 && (parts[1] - 18.0).abs() < 1e-3,
        "{bb}"
    );
}

#[test]
fn two_components_are_mirror_images_in_the_assemblys_plane() {
    let mut t = T::new("symmetric");
    t.alone();
    t.ok(
        "assembly.place",
        json!({"path": "block.sforge", "name": "Fixed", "position": [25, 0, 0], "grounded": true}),
    );
    t.hold(
        "symmetric",
        json!({"occurrence": "Fixed", "datum": "origin"}),
        own("origin"),
        json!({"mid": {"datum": "YZ"}}),
    );
    let i = t.info();
    let p = &i["occurrences"][0]["placement"]["position"];
    for (k, x) in [-25.0, 0.0, 0.0].iter().enumerate() {
        assert!((p[k].as_f64().unwrap() - x).abs() < 1e-3, "{p}");
    }
}

#[test]
fn a_sub_assembly_is_held_by_its_own_origin() {
    let mut t = T::new("sub");
    t.alone();
    for plane in ["XY", "XZ", "YZ"] {
        t.hold("flush", asm(plane), own(plane), json!({}));
    }
    t.save("sub.sforge");
    t.ok("assembly.new", json!({}));
    t.ok(
        "assembly.place",
        json!({"path": "sub.sforge", "name": "Block", "position": [9, 9, 9], "grounded": false}),
    );
    for (plane, offset) in [("XY", 1), ("XZ", 0), ("YZ", 0)] {
        t.hold("flush", asm(plane), own(plane), json!({"offset": offset}));
    }
    t.assert_box("Block", [0.0, 0.0, 1.0], [30.0, 20.0, 11.0]);
}

#[test]
fn what_cannot_be_held_is_refused_with_what_there_is() {
    let mut t = T::new("refused");
    t.alone();
    let mut no = |a: Value, b: Value, kind: &str| {
        t.refused("assembly.constrain", json!({"kind": kind, "a": a, "b": b}))
    };
    let (code, e) = no(asm("XY"), own("Middle"), "flush");
    assert_eq!(code, "unknown_datum");
    assert!(e.contains("Middle") && e.contains("XY, XZ, YZ"), "{e}");
    let (code, e) = no(asm("Middle"), own("XY"), "flush");
    assert_eq!(code, "unknown_datum");
    assert!(e.contains("belong to parts"), "{e}");
    let (_, e) = no(asm("XY"), asm("XZ"), "angle");
    assert!(e.contains("one of them must be a component"), "{e}");
    let (_, e) = no(own("XY"), own("XY"), "flush");
    assert!(e.contains("itself"), "{e}");
    let (_, e) = no(json!({"face": {"index": 0}}), own("XY"), "flush");
    assert!(e.contains("no faces of its own"), "{e}");
    let (_, e) = no(
        json!({"occurrence": "Block", "datum": "XY", "face": {"index": 0}}),
        asm("XY"),
        "flush",
    );
    assert!(e.contains("exactly one of"), "{e}");
    // a point has nothing to be flush with, and a gear needs something that turns
    let (code, _) = no(asm("origin"), own("XY"), "flush");
    assert_eq!(code, "cannot_pair");
    let (code, _) = no(asm("Z"), own("Z"), "gear");
    assert_eq!(code, "cannot_pair");
}
