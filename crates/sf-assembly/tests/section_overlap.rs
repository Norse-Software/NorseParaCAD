#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The section view of an assembly whose sub-assembly holds two parts that run into each other
//! (a rod 6 across in a hole 5 across, as a screw stands in its tapped hole). One boolean over the
//! two together lost one of them or both. The volumes are worked out here: a block 40 x 40 x 14
//! with the hole through its middle, the rod 20 long, everything cut in half through the middle.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

struct Bench {
    r: CommandRegistry,
    s: Session,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-asmcut-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir);
        Bench { r, s }
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.r.call(&mut self.s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }
}

#[test]
fn parts_that_overlap_inside_a_sub_assembly_are_both_cut_and_both_kept() {
    let mut b = Bench::new("sub");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 14}),
    );
    let sk = b.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    b.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [20.0, 20.0], "radius": 2.5}),
    );
    b.ok(
        "feature.add_hole",
        json!({"sketch_id": sk, "diameter": 5.0}),
    );
    b.ok("document.save", json!({"path": "block.sforge"}));
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 20}),
    );
    b.ok("document.save", json!({"path": "rod.sforge"}));
    b.ok("assembly.new", json!({}));
    b.ok("assembly.place", json!({"path": "block.sforge"}));
    b.ok(
        "assembly.place",
        json!({"path": "rod.sforge", "position": [20, 20, -2]}),
    );
    b.ok("document.save", json!({"path": "sub.sforge"}));
    b.ok("assembly.new", json!({}));
    b.ok("assembly.place", json!({"path": "sub.sforge"}));

    let whole = (1600.0 - PI * 6.25) * 14.0 + PI * 9.0 * 20.0;
    for keep in ["below", "above"] {
        let out = b.ok(
            "assembly.section",
            json!({"axis": "y", "position": 20, "keep": keep}),
        );
        let c = &out["components"][0];
        assert_eq!(c["state"], "cut");
        for (key, want) in [("volume", whole), ("kept_volume", whole / 2.0)] {
            let got = c[key].as_f64().unwrap();
            assert!((got - want).abs() < 1e-3, "{keep} {key}: {got}, not {want}");
        }
    }
    // beside the rod the kept slice of the block is 12 deep, with nothing of the hole in it
    let out = b.ok(
        "assembly.section",
        json!({"axis": "y", "position": 28, "keep": "above"}),
    );
    let got = out["components"][0]["kept_volume"].as_f64().unwrap();
    assert!((got - 40.0 * 12.0 * 14.0).abs() < 1e-3, "{got}");
}
