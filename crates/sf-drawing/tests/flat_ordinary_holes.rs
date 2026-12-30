#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The flat view of a sheet-metal part with ordinary holes in it: they are drawn, round and in the
//! right place, and a cut that cannot be laid flat is named in the answer, in the view's own
//! warnings, on the paper under the view, and after the drawing is saved and opened again. The
//! places are worked out here: the blank's middle is the view's middle, and a hole on a leg lies
//! one bend allowance `pi / 2 (r + K t)` past the plate's edge plus its height on the leg.

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::Item;

struct Bench {
    r: CommandRegistry,
    s: Session,
    dir: PathBuf,
}

impl Bench {
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-flathole-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Bench::at(dir)
    }

    fn at(dir: PathBuf) -> Bench {
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_assembly::commands::register(&mut r);
        sf_drawing::commands::register(&mut r);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        Bench { r, s, dir }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        let v = self.r.call(&mut self.s, name, args).0;
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args)["result"].clone()
    }

    /// A 100 x 50 plate of 2 mm (r 2, K 0.4) with a 30 mm flange up on its right edge.
    fn tray(&mut self) {
        self.ok("part.new", json!({}));
        self.ok(
            "sheetmetal.define",
            json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
        );
        self.ok(
            "feature.add_sheet_base",
            json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
        );
        self.ok(
            "feature.add_flange",
            json!({"edge": {"index": 1}, "length": 30}),
        );
    }

    fn cut(&mut self, plane: &str, centre: [f64; 2], radius: f64, name: &str) {
        let sk = self.ok("sketch.new", json!({"plane": plane}))["sketch"].clone();
        self.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": centre, "radius": radius}),
        );
        let v = self.ok(
            "feature.add_extrude",
            json!({"sketch_id": sk, "distance": 400, "extent": "symmetric", "operation": "cut", "name": name}),
        );
        assert_eq!(v["built"], json!(true), "{v}");
    }

    fn save(&mut self, name: &str) {
        self.ok("document.save", json!({"path": name, "overwrite": true}));
    }

    fn items(&mut self) -> Vec<Item> {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
            .items
    }

    fn words(&mut self) -> Vec<String> {
        self.items()
            .into_iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect()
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

/// The sheet's points in millimetres, a list for each line drawn.
fn paths(items: &[Item]) -> Vec<Vec<(f64, f64)>> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Path { points, .. } => Some(points.clone()),
            _ => None,
        })
        .collect()
}

const AT: [f64; 2] = [180.0, 150.0];

#[test]
fn ordinary_holes_in_the_plate_and_in_a_leg_are_drawn_round_in_the_flat_view() {
    let mut b = Bench::new("round");
    b.tray();
    b.cut("XY", [30.0, 20.0], 5.0, "In plate");
    // 19 mm above the underside: 15 mm up the leg, which begins at t + r = 4
    b.cut("YZ", [35.0, 19.0], 4.0, "In leg");
    b.save("tray.sforge");
    b.ok("drawing.new", json!({"title": "Tray"}));
    let v = b.call(
        "drawing.add_flat_pattern_view",
        json!({"file": "tray.sforge", "scale": 1.0, "at": AT}),
    );
    assert!(texts(&v).is_empty(), "{v}");
    let ba = PI / 2.0 * (2.0 + 0.4 * 2.0);
    let middle = ((100.0 + ba + 30.0) / 2.0, 25.0);
    let lines = paths(&b.items());
    for (x, y, r) in [(30.0, 20.0, 5.0), (100.0 + ba + 15.0, 35.0, 4.0)] {
        let c = (AT[0] + x - middle.0, AT[1] + y - middle.1);
        // every point of the line that is the hole's border is a radius from the middle, all round
        let border = lines.iter().any(|l| {
            l.len() > 8
                && l.iter()
                    .all(|p| ((p.0 - c.0).hypot(p.1 - c.1) - r).abs() < 5e-3)
        });
        assert!(border, "a circle of radius {r} at {c:?}");
    }
    assert!(
        !b.words().iter().any(|w| w.starts_with("NOTE:")),
        "nothing is left out, so nothing is written"
    );
    let _ = std::fs::remove_dir_all(&b.dir);
}

#[test]
fn a_cut_across_the_bend_is_named_in_the_answer_on_the_paper_and_after_reopening() {
    let mut b = Bench::new("named");
    b.tray();
    b.cut("XY", [102.0, 25.0], 6.0, "Notch");
    b.save("tray.sforge");
    b.ok("drawing.new", json!({"title": "Tray"}));
    let v = b.call(
        "drawing.add_flat_pattern_view",
        json!({"file": "tray.sforge", "scale": 1.0, "at": AT}),
    );
    let w = texts(&v);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].contains("Flat Pattern: Notch crosses the bend of Flange"),
        "{w:?}"
    );
    assert!(w[0].contains("not in the flat pattern"), "{w:?}");
    let on_paper = |b: &mut Bench| b.words().join(" ");
    let text = on_paper(&mut b);
    assert!(
        text.contains("NOTE: Notch crosses the bend of Flange"),
        "{text}"
    );
    assert!(
        text.contains("(use Sheet Cut to cut across a bend)"),
        "{text}"
    );
    // it is there when the drawing is opened again and nothing is drawn anew
    b.save("tray-drawing.sforge");
    let mut c = Bench::at(b.dir.clone());
    c.ok("document.open", json!({"path": "tray-drawing.sforge"}));
    let info = c.ok("drawing.info", json!({}));
    let kept = &info["sheets"][0]["views"][0]["warnings"][0];
    assert!(
        kept.as_str()
            .is_some_and(|t| t.starts_with("Notch crosses")),
        "{info}"
    );
    assert!(on_paper(&mut c).contains("NOTE: Notch crosses"));
    let _ = std::fs::remove_dir_all(&b.dir);
}
