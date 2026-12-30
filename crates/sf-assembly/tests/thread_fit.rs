#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `assembly.interference`: a screw in its thread is told from a screw in the way. The volumes are
//! those of rings and rods, worked out here from the sizes: M6 is 6 across and drilled 5, M8 is 8
//! across, 1.25 pitch, drilled 6.8.

use std::f64::consts::PI;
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
        sf_catalog::register(&mut r);
        let dir = std::env::temp_dir().join(format!("sf-threadfit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Rc::new(r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        s.attach_registry(Rc::clone(&r));
        T { r, s, dir }
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.r.call(&mut self.s, name, args.clone()).0;
        assert_eq!(v["ok"], json!(true), "{name} {args}: {v}");
        v["result"].clone()
    }

    fn save(&mut self, file: &str) {
        let d = self.ok("document.save", json!({"path": file, "overwrite": true}))["doc"].clone();
        self.ok("document.close", json!({"doc": d}));
    }

    /// A block of 40 x 40, `thick` high, with a plain hole at (20, 20) from its top.
    fn plain(&mut self, file: &str, thick: f64, across: f64, deep: f64) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 40, "c": thick}),
        );
        self.ok(
            "feature.add_primitive",
            json!({"kind": "cylinder", "a": across / 2.0, "b": deep + 1.0, "operation": "cut",
                   "origin": [20, 20, thick - deep]}),
        );
        self.save(file);
    }

    /// The same with a tapped hole through it.
    fn tapped(&mut self, file: &str, thick: f64, size: &str) {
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
        self.ok(
            "feature.add_hole",
            json!({"sketch_id": sk, "standard": size, "purpose": "tapped"}),
        );
        self.save(file);
    }

    fn standard(&mut self, file: &str, kind: &str, size: &str, length: Option<f64>, thread: &str) {
        let mut a = json!({"kind": kind, "size": size, "path": file, "overwrite": true});
        if let Some(l) = length {
            a["length"] = json!(l);
        }
        if thread != "cosmetic" {
            a["thread"] = json!(thread);
        }
        self.ok("catalog.make", a);
    }

    /// An assembly of files, each held at a place.
    fn put(&mut self, parts: &[(&str, &str, [f64; 3])]) {
        self.ok("assembly.new", json!({}));
        for (file, name, at) in parts {
            self.ok(
                "assembly.place",
                json!({"path": file, "name": name, "position": at, "grounded": true}),
            );
        }
    }

    fn check(&mut self) -> (Vec<Value>, Vec<Value>) {
        let v = self.ok("assembly.interference", json!({}));
        assert!(v.get("not_checked").is_none(), "{v}");
        (
            v["overlaps"].as_array().unwrap().clone(),
            v["threads"].as_array().unwrap().clone(),
        )
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ring(outer: f64, inner: f64, length: f64) -> f64 {
    PI / 4.0 * (outer * outer - inner * inner) * length
}

fn vol(v: &Value) -> f64 {
    v["volume"].as_f64().unwrap()
}

#[test]
fn a_screw_in_its_tapped_hole_is_a_thread_and_no_collision() {
    let mut t = T::new("tapped");
    t.tapped("block.sforge", 14.0, "M6");
    t.standard("screw.sforge", "iso4762", "M6", Some(20.0), "cosmetic");
    t.put(&[
        ("block.sforge", "Block", [0.0, 0.0, 0.0]),
        ("screw.sforge", "Screw", [20.0, 20.0, 14.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!(hits, Vec::<Value>::new());
    assert_eq!(threads.len(), 1, "{threads:?}");
    let x = &threads[0];
    assert!((vol(x) - ring(6.0, 5.0, 14.0)).abs() < 1e-3, "{x}");
    assert_eq!(
        (&x["thread"], &x["screw"], &x["hole"], &x["known_from"]),
        (
            &json!("M6"),
            &json!("Screw"),
            &json!("Block"),
            &json!("both parts")
        )
    );
    assert!(
        (x["engaged_mm"].as_f64().unwrap() - 14.0).abs() < 1e-6,
        "{x}"
    );
}

#[test]
fn a_nut_on_its_bolt_is_a_thread() {
    let mut t = T::new("nut");
    t.standard("bolt.sforge", "iso4017", "M8", Some(30.0), "cosmetic");
    t.standard("nut.sforge", "iso4032", "M8", None, "cosmetic");
    t.put(&[
        ("nut.sforge", "Nut", [0.0, 0.0, -20.0]),
        ("bolt.sforge", "Bolt", [0.0, 0.0, 0.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!(hits, Vec::<Value>::new());
    assert_eq!(threads.len(), 1, "{threads:?}");
    // the nut is 6.8 high; at most the ring from D1 = 6.647 to 8 over all of it
    let v = vol(&threads[0]);
    assert!(v > 80.0 && v <= ring(8.0, 6.647, 6.8) + 1e-3, "{v}");
    assert_eq!(threads[0]["screw"], "Bolt");
    // moved sideways by half a millimetre it is a collision, all of it
    t.ok(
        "assembly.move",
        json!({"occurrence": "Nut", "position": [0.5, 0, -20]}),
    );
    let (hits, threads) = t.check();
    assert_eq!((hits.len(), threads.len()), (1, 0), "{hits:?} {threads:?}");
}

#[test]
fn a_plain_hole_of_the_tapping_drill_will_do_when_the_screw_says_its_thread() {
    let mut t = T::new("drill");
    t.plain("block.sforge", 14.0, 6.8, 14.0);
    t.standard("bolt.sforge", "iso4017", "M8", Some(30.0), "cosmetic");
    t.put(&[
        ("block.sforge", "Block", [0.0, 0.0, 0.0]),
        ("bolt.sforge", "Bolt", [20.0, 20.0, 14.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!(hits, Vec::<Value>::new());
    assert!(
        (vol(&threads[0]) - ring(8.0, 6.8, 14.0)).abs() < 1e-3,
        "{threads:?}"
    );
    assert!(
        threads[0]["known_from"]
            .as_str()
            .unwrap()
            .starts_with("the screw"),
        "{threads:?}"
    );
}

#[test]
fn a_bolt_too_big_for_its_hole_is_a_collision() {
    // 7.5 is neither a tapping drill (6.8) nor a clearance hole; 5 is the drill of another thread
    for (across, name) in [(7.5, "wide"), (5.0, "narrow")] {
        let mut t = T::new(name);
        t.plain("block.sforge", 14.0, across, 14.0);
        t.standard("bolt.sforge", "iso4017", "M8", Some(30.0), "cosmetic");
        t.put(&[
            ("block.sforge", "Block", [0.0, 0.0, 0.0]),
            ("bolt.sforge", "Bolt", [20.0, 20.0, 14.0]),
        ]);
        let (hits, threads) = t.check();
        assert_eq!(threads, Vec::<Value>::new(), "{across}");
        assert_eq!(hits.len(), 1, "{across}");
        assert!(
            (vol(&hits[0]) - ring(8.0, across, 14.0)).abs() < 1e-3,
            "{hits:?}"
        );
        assert!(hits[0]["note"].as_str().unwrap().contains("M8"), "{hits:?}");
    }
}

#[test]
fn threads_that_do_not_match_are_a_collision_that_says_so() {
    let mut t = T::new("pitch");
    // M8x1 is drilled 7: the bolt is an ordinary M8
    t.tapped("block.sforge", 14.0, "M8x1");
    t.standard("bolt.sforge", "iso4017", "M8", Some(30.0), "cosmetic");
    t.put(&[
        ("block.sforge", "Block", [0.0, 0.0, 0.0]),
        ("bolt.sforge", "Bolt", [20.0, 20.0, 14.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!(threads, Vec::<Value>::new());
    assert!(
        (vol(&hits[0]) - ring(8.0, 7.0, 14.0)).abs() < 1e-3,
        "{hits:?}"
    );
    let note = hits[0]["note"].as_str().unwrap();
    assert!(note.contains("M8 on the screw, M8x1 in the hole"), "{note}");
}

#[test]
fn a_screw_that_bottoms_is_a_collision_beside_its_thread() {
    // a hole 10 deep, the screw 16 long (without the chamfer of 1 at its tip it goes 6 too far)
    let mut t = T::new("bottom");
    t.plain("block.sforge", 30.0, 5.0, 10.0);
    t.standard("screw.sforge", "iso4762", "M6", Some(16.0), "cosmetic");
    t.put(&[
        ("block.sforge", "Block", [0.0, 0.0, 0.0]),
        ("screw.sforge", "Screw", [20.0, 20.0, 30.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!((hits.len(), threads.len()), (1, 1), "{hits:?} {threads:?}");
    // the shank below the hole: 5 mm of 6 across, then a cone from 6 to 4 over 1 mm
    let below = PI * 9.0 * 5.0 + PI / 3.0 * (9.0 + 6.0 + 4.0);
    let all = ring(6.0, 5.0, 10.0) + below;
    assert!(
        (vol(&hits[0]) + vol(&threads[0]) - all).abs() < 1e-2,
        "{hits:?} {threads:?}"
    );
    // (the thread may run out a pitch and a half past the hole: no more than that is taken off)
    assert!(
        vol(&hits[0]) > below - ring(6.0, 4.817, 1.5) - 1e-2,
        "{hits:?}"
    );
}

#[test]
fn a_plain_pin_in_a_hole_of_the_tapping_drill_is_a_collision_with_a_hint() {
    let mut t = T::new("pin");
    t.plain("block.sforge", 14.0, 5.0, 14.0);
    t.ok("part.new", json!({}));
    t.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 20}),
    );
    t.save("pin.sforge");
    t.put(&[
        ("block.sforge", "Block", [0.0, 0.0, 0.0]),
        ("pin.sforge", "Pin", [20.0, 20.0, -3.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!(threads, Vec::<Value>::new());
    assert!(
        (vol(&hits[0]) - ring(6.0, 5.0, 14.0)).abs() < 1e-3,
        "{hits:?}"
    );
    assert!(hits[0]["note"].as_str().unwrap().contains("M6"), "{hits:?}");
    // the same pin in a block that says its hole is tapped
    t.tapped("block.sforge", 14.0, "M6");
    let (hits, threads) = t.check();
    assert_eq!((hits.len(), threads.len()), (0, 1), "{hits:?}");
    assert!(
        threads[0]["known_from"]
            .as_str()
            .unwrap()
            .starts_with("the hole"),
        "{threads:?}"
    );
}

#[test]
fn a_bolt_in_a_nut_inside_a_sub_assembly_is_a_thread_too() {
    let mut t = T::new("sub");
    t.standard("bolt.sforge", "iso4017", "M8", Some(30.0), "cosmetic");
    t.standard("nut.sforge", "iso4032", "M8", None, "cosmetic");
    t.put(&[("nut.sforge", "Nut", [5.0, 0.0, 0.0])]);
    t.save("sub.sforge");
    t.put(&[
        ("sub.sforge", "Sub", [-5.0, 0.0, -20.0]),
        ("bolt.sforge", "Bolt", [0.0, 0.0, 0.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!((hits.len(), threads.len()), (0, 1), "{hits:?} {threads:?}");
    assert_eq!(threads[0]["hole"], "Sub");
}

#[test]
fn a_thread_cut_as_geometry_is_a_thread_too() {
    // one cut and one noted, and both cut: what they share lies between the two diameters
    for (bolt, nut) in [
        ("modelled", "cosmetic"),
        ("cosmetic", "modelled"),
        ("modelled", "modelled"),
    ] {
        let mut t = T::new(&format!("cut-{bolt}-{nut}"));
        t.standard("bolt.sforge", "iso4017", "M8", Some(16.0), bolt);
        t.standard("nut.sforge", "iso4032", "M8", None, nut);
        t.put(&[
            ("nut.sforge", "Nut", [0.0, 0.0, -12.0]),
            ("bolt.sforge", "Bolt", [0.0, 0.0, 0.0]),
        ]);
        let (hits, threads) = t.check();
        assert_eq!(hits, Vec::<Value>::new(), "{bolt} in {nut}");
        assert!(threads.len() <= 1, "{bolt} in {nut}: {threads:?}");
        if bolt != nut {
            assert_eq!(threads.len(), 1, "{bolt} in {nut}");
            assert_eq!(threads[0]["thread"], "M8");
            // (the kernel may not find how much is shared; then it says so)
            let v = threads[0]["volume"].as_f64().unwrap_or(1.0);
            assert!(v > 0.0 && v < ring(8.0, 6.647, 6.8), "{threads:?}");
        }
    }
}

#[test]
fn a_cut_thread_in_a_hole_that_is_too_small_is_never_passed_over() {
    // M8 cut as geometry through a plain hole of 5: its core is 6.6
    let mut t = T::new("cut-narrow");
    t.plain("block.sforge", 10.0, 5.0, 10.0);
    t.standard("bolt.sforge", "iso4017", "M8", Some(16.0), "modelled");
    t.put(&[
        ("block.sforge", "Block", [0.0, 0.0, 0.0]),
        ("bolt.sforge", "Bolt", [20.0, 20.0, 10.0]),
    ]);
    let v = t.ok("assembly.interference", json!({}));
    let hits = v["overlaps"].as_array().unwrap().len();
    let unknown = v["not_checked"].as_array().map_or(0, Vec::len);
    assert_eq!(hits + unknown, 1, "{v}");
    assert_eq!(v["threads"], json!([]), "{v}");
}

#[test]
fn parts_that_only_touch_are_not_reported_as_unchecked() {
    let mut t = T::new("touch");
    t.plain("block.sforge", 14.0, 8.0, 14.0);
    t.put(&[
        ("block.sforge", "One", [0.0, 0.0, 0.0]),
        ("block.sforge", "Two", [0.0, 0.0, 14.0]),
    ]);
    let (hits, threads) = t.check();
    assert_eq!((hits.len(), threads.len()), (0, 0));
}

#[test]
fn a_cut_thread_beside_its_axis_is_told_of_and_not_passed_over() {
    // 0.05 mm off the axis is no longer a thread in its hole, and the two are in each other
    let mut t = T::new("cut-off-axis");
    t.standard("bolt.sforge", "iso4017", "M8", Some(16.0), "modelled");
    t.standard("nut.sforge", "iso4032", "M8", None, "cosmetic");
    t.put(&[
        ("nut.sforge", "Nut", [0.05, 0.0, -12.0]),
        ("bolt.sforge", "Bolt", [0.0, 0.0, 0.0]),
    ]);
    let v = t.ok("assembly.interference", json!({}));
    assert_eq!(v["threads"], json!([]), "{v}");
    // the kernel finds nothing in common here; should it learn to, this is a collision
    if v["overlaps"].as_array().unwrap().is_empty() {
        let said = v["not_checked"][0].as_str().unwrap_or_default();
        assert!(said.contains("Nut and Bolt"), "{v}");
    }
}
