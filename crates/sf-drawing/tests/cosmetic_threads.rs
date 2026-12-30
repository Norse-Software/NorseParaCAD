#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cosmetic threads on a drawing, called the way an agent calls the commands: a tapped hole whose
//! thread is not cut is drawn with the usual thin lines. From the side its two lines at the major
//! diameter are hidden (dashed, only where hidden lines are drawn) until a section cuts the hole
//! open; end on it is three quarters of a thin circle where the hole is seen. The lines are
//! counted from what `drawing.info` says of each view and found on the painted sheet by their
//! size: the major diameter of M8 is 8, so its thread line is 4 from the axis.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::{Item, Scene};

struct Bench {
    r: CommandRegistry,
    s: Session,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir: PathBuf =
            std::env::temp_dir().join(format!("sf-cosmetic-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir);
        Bench { r, s }
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.r.call(&mut self.s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    /// A block 40 x 40 x 20 with an M8 hole tapped up from its bottom at the middle, saved.
    fn tapped_block(&mut self, file: &str, hole: Value) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
        );
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [20.0, 20.0], "radius": 1.0}),
        );
        let mut args = json!({"standard": "M8", "purpose": "tapped"});
        for (k, v) in hole.as_object().unwrap() {
            args[k] = v.clone();
        }
        args["sketch_id"] = sk;
        self.ok("feature.add_hole", args);
        self.ok("document.save", json!({"path": file, "overwrite": true}));
    }

    fn view(&mut self, file: &str, orientation: &str, at: [f64; 2], display: &str) -> i64 {
        self.ok(
            "drawing.add_view",
            json!({"kind": "base", "file": file, "orientation": orientation,
                   "scale": 1.0, "at": at, "display": display}),
        )["view"]
            .as_i64()
            .unwrap()
    }

    fn view_info(&mut self, id: i64) -> Value {
        self.ok("drawing.info", json!({}))["sheets"][0]["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == json!(id))
            .unwrap()
            .clone()
    }

    /// (seen, hidden) thread lines of a view.
    fn thread_lines(&mut self, id: i64) -> (i64, i64) {
        let v = self.view_info(id);
        assert!(v.get("error").is_none(), "{v}");
        let t = &v["thread_lines"];
        (
            t["seen"].as_i64().unwrap_or(0),
            t["hidden"].as_i64().unwrap_or(0),
        )
    }

    fn scene(&mut self) -> Scene {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }
}

/// The paths of the painted sheet whose points all lie `r` from the point `c`.
fn arcs_round(scene: &Scene, c: (f64, f64), r: f64) -> Vec<(usize, bool)> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path { points, pen, .. }
                if points.len() > 8
                    && points
                        .iter()
                        .all(|p| ((p.0 - c.0).hypot(p.1 - c.1) - r).abs() < 0.02) =>
            {
                Some((points.len(), !pen.dash.is_empty()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_tapped_hole_is_drawn_with_thin_thread_lines_hidden_from_the_side_and_seen_end_on() {
    let mut b = Bench::new("through");
    b.tapped_block("tapped.sforge", json!({}));
    b.ok("drawing.new", json!({"title": "Threads"}));
    let front = b.view("tapped.sforge", "front", [100.0, 100.0], "visible");
    let front_hidden = b.view("tapped.sforge", "front", [100.0, 200.0], "hidden");
    let top = b.view("tapped.sforge", "top", [250.0, 150.0], "visible");
    // from the side, the hole's thread is behind the front face
    assert_eq!(b.thread_lines(front), (0, 0));
    assert_eq!(b.thread_lines(front_hidden), (0, 2));
    // the hole goes through: from the top it is seen, three quarters of a circle round it
    assert_eq!(b.thread_lines(top), (1, 0));
    let scene = b.scene();
    // on the painted sheet: a thin, unbroken arc 4 from the hole's middle (the hole's own circle
    // is 3.4); the sheet's Y runs down, the hole is at the view's middle
    let found: Vec<(usize, bool)> = [150.0, scene.height - 150.0]
        .iter()
        .flat_map(|y| arcs_round(&scene, (250.0, *y), 4.0))
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(!found[0].1, "drawn unbroken");

    // a section across the front view through the axis opens the hole: both lines seen
    let section = b.ok(
        "drawing.add_view",
        json!({"kind": "section", "parent": front, "cut": [0.0, -50.0, 0.0, 50.0],
               "at": [100.0, 250.0]}),
    )["view"]
        .as_i64()
        .unwrap();
    assert_eq!(b.thread_lines(section), (2, 0));
}

#[test]
fn a_blind_hole_from_below_is_hidden_from_the_top_and_a_cut_thread_is_not_cosmetic() {
    let mut b = Bench::new("blind");
    b.tapped_block(
        "blind.sforge",
        json!({"through": false, "depth": 12, "drill_point": true}),
    );
    b.ok("drawing.new", json!({"title": "Blind"}));
    let top = b.view("blind.sforge", "top", [100.0, 100.0], "visible");
    let top_hidden = b.view("blind.sforge", "top", [250.0, 100.0], "hidden");
    let bottom = b.view("blind.sforge", "bottom", [100.0, 220.0], "visible");
    assert_eq!(b.thread_lines(top), (0, 0));
    assert_eq!(b.thread_lines(top_hidden), (0, 1));
    assert_eq!(b.thread_lines(bottom), (1, 0));

    // cut as geometry, the drawing has the real edges and no cosmetic lines
    let mut b = Bench::new("modelled");
    b.tapped_block("cut.sforge", json!({"modelled": true}));
    b.ok("drawing.new", json!({"title": "Cut"}));
    let top = b.view("cut.sforge", "top", [100.0, 100.0], "hidden");
    assert_eq!(b.thread_lines(top), (0, 0));
}
