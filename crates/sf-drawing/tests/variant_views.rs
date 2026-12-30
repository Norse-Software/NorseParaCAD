#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drawings of variants that differ in features and material (a plate 40 x 30 x 10 without a
//! hole in steel, with a hole of diameter 8 in aluminium): a view of one variant of a part, and
//! an assembly with both, whose parts list, balloons and title block keep them apart. The
//! numbers are worked out here from the sizes and the densities.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_drawing::Item;

const PLATE: f64 = 40.0 * 30.0 * 10.0;
const HOLE: f64 = PI * 16.0 * 10.0;
const STEEL: f64 = 7.85;
const ALU: f64 = 2.70;

struct Bench {
    r: CommandRegistry,
    s: Session,
}

impl Bench {
    /// plate.sforge with the variants `plain` (active in the file) and `drilled`.
    fn new(tag: &str) -> Bench {
        sf_kernel::init();
        let dir = std::env::temp_dir().join(format!("sf-varview-{}-{tag}", std::process::id()));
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
        let mut b = Bench { r, s };
        b.ok("part.new", json!({}));
        b.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 30, "c": 10}),
        );
        let sk = b.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        b.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [20.0, 15.0], "radius": 1.0}),
        );
        b.ok(
            "feature.add_hole",
            json!({"sketch_id": sk, "diameter": 8, "name": "Bolt hole"}),
        );
        b.ok(
            "part.family_set",
            json!({"features": ["Bolt hole"], "rows": [
                {"name": "plain", "features": {"Bolt hole": false}, "material": "Steel, Mild"},
                {"name": "drilled", "features": {"Bolt hole": true}, "material": "Aluminium 6061"}],
                "activate": "plain"}),
        );
        b.ok("document.save", json!({"path": "plate.sforge"}));
        b
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn items(&mut self) -> Vec<Item> {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
            .items
    }

    /// Whether a circle of diameter 8 is drawn round a point of the paper.
    fn hole_at(&mut self, x: f64, y: f64) -> bool {
        self.items().iter().any(|i| match i {
            Item::Path { points, .. } => {
                points.len() > 8
                    && points
                        .iter()
                        .all(|p| ((p.0 - x).hypot(p.1 - y) - 4.0).abs() < 0.05)
            }
            _ => false,
        })
    }

    /// Whether a text on the sheet says exactly this.
    fn says(&mut self, wanted: &str) -> bool {
        self.items()
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text == wanted))
    }

    /// An assembly of a plain and a drilled plate, 100 mm apart, on disk.
    fn assembly(&mut self) {
        self.ok("assembly.new", json!({}));
        for (k, v) in ["plain", "drilled"].iter().enumerate() {
            self.ok(
                "assembly.place",
                json!({"path": "plate.sforge", "position": [100 * k, 0, 0]}),
            );
            self.ok(
                "assembly.set_variant",
                json!({"occurrence": format!("plate:{}", k + 1), "variant": v}),
            );
        }
        self.ok("document.save", json!({"path": "pair.sforge"}));
    }
}

#[test]
fn a_view_shows_the_variant_it_is_asked_for_and_follows_a_change_of_it() {
    let mut b = Bench::new("part");
    b.ok("drawing.new", json!({"title": "Plate"}));
    let base = |x: f64, variant: Option<&str>| {
        let mut a = json!({"kind": "base", "file": "plate.sforge", "orientation": "top",
                           "scale": 1.0, "at": [x, 200]});
        if let Some(v) = variant {
            a["variant"] = json!(v);
        }
        a
    };
    let plain = b.ok("drawing.add_view", base(80.0, None));
    b.ok("drawing.add_view", base(180.0, Some("drilled")));
    assert!(!b.hole_at(80.0, 200.0), "the file's own has no hole");
    assert!(b.hole_at(180.0, 200.0));
    // the view changed to the other variant is drawn again, and what is made from it too
    let id = plain["view"].clone();
    b.ok(
        "drawing.add_view",
        json!({"kind": "projected", "parent": id, "side": "below", "at": [80, 120], "display": "hidden"}),
    );
    let lines = |b: &mut Bench| {
        b.ok("drawing.info", json!({}))["sheets"][0]["views"][2]["lines"]
            .as_i64()
            .unwrap()
    };
    let without = lines(&mut b);
    b.ok(
        "drawing.set_view",
        json!({"view": id, "variant": "drilled"}),
    );
    assert!(b.hole_at(80.0, 200.0));
    assert!(
        lines(&mut b) > without,
        "the hole's hidden edges in the side view"
    );
    b.ok("session.undo", json!({}));
    assert!(!b.hole_at(80.0, 200.0));
    b.ok("session.redo", json!({}));
    b.ok("drawing.set_view", json!({"view": id, "variant": ""}));
    assert!(!b.hole_at(80.0, 200.0));
    // the title block speaks of the variant the first view shows
    assert!(b.says(&format!("{:.1} g", PLATE / 1000.0 * STEEL)));
    b.ok(
        "drawing.set_view",
        json!({"view": id, "variant": "drilled"}),
    );
    assert!(b.says(&format!("{:.1} g", (PLATE - HOLE) / 1000.0 * ALU)));
    b.ok("drawing.set_view", json!({"view": id, "variant": ""}));

    // what cannot be
    let n = b.ok("drawing.info", json!({}))["sheets"][0]["views"]
        .as_array()
        .unwrap()
        .len();
    for bad in [
        base(300.0, Some("huge")),
        json!({"kind": "projected", "parent": id, "variant": "drilled"}),
    ] {
        assert_eq!(b.run("drawing.add_view", bad)["ok"], json!(false));
    }
    let i = b.ok("drawing.info", json!({}));
    assert_eq!(i["sheets"][0]["views"].as_array().unwrap().len(), n);

    // saved and opened again it still shows it
    let doc = b.ok("document.save", json!({"path": "plate-dwg.sforge"}))["doc"].clone();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": "plate-dwg.sforge"}));
    b.ok("drawing.update", json!({}));
    assert!(b.hole_at(180.0, 200.0) && !b.hole_at(80.0, 200.0));
}

#[test]
fn a_drawing_of_an_assembly_lists_points_at_and_weighs_each_variant() {
    let mut b = Bench::new("assembly");
    b.assembly();
    b.ok("drawing.new", json!({"title": "Pair"}));
    let view = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "pair.sforge", "orientation": "top", "scale": 1.0, "at": [200, 200]}),
    )["view"]
        .clone();
    // the middle of the view is x = 70 of the model: the plates' own middles are 50 to each side
    assert!(!b.hole_at(150.0, 200.0), "the plain one");
    assert!(b.hole_at(250.0, 200.0), "the drilled one");

    b.ok(
        "drawing.add_parts_list",
        json!({"view": view, "columns": ["item", "qty", "part_number", "material", "mass"]}),
    );
    let list = b.ok("drawing.info", json!({}))["sheets"][0]["parts_lists"][0]["rows"].clone();
    let said: Vec<(String, String, String)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let t = |k: &str| r[k].as_str().unwrap().to_owned();
            (t("part_number"), t("material"), t("mass"))
        })
        .collect();
    let steel = PLATE / 1000.0 * STEEL;
    let alu = (PLATE - HOLE) / 1000.0 * ALU;
    assert_eq!(
        said,
        [
            (
                "plate [plain]".to_owned(),
                "Steel, Mild".to_owned(),
                format!("{steel:.1} g")
            ),
            (
                "plate [drilled]".to_owned(),
                "Aluminium 6061".to_owned(),
                format!("{alu:.1} g")
            ),
        ]
    );
    // a balloon on each: its number is that of its own row, and its arrow is on its own plate
    for (component, item, left) in [
        ("plate.sforge#plain", 1, true),
        ("plate.sforge#drilled", 2, false),
    ] {
        let n = b.ok(
            "drawing.add_balloon",
            json!({"view": view, "component": component}),
        )["balloon"]
            .clone();
        assert_eq!(n["item"], json!(item), "{n}");
        let x = n["points"][0][0].as_f64().unwrap();
        assert_eq!(x < 0.0, left, "{n}");
    }
    let bad = b.run(
        "drawing.add_balloon",
        json!({"view": view, "component": "plate.sforge#huge"}),
    );
    assert!(
        bad["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("plate.sforge#drilled"),
        "{bad}"
    );
    // the numbers hold when the drawing is saved, opened and drawn again
    let doc = b.ok("document.save", json!({"path": "pair-dwg.sforge"}))["doc"].clone();
    b.ok("document.close", json!({"doc": doc}));
    b.ok("document.open", json!({"path": "pair-dwg.sforge"}));
    b.ok("drawing.update", json!({}));
    let notes = b.ok("drawing.info", json!({}))["sheets"][0]["annotations"].clone();
    let items: Vec<i64> = notes
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["item"].as_i64().unwrap())
        .collect();
    assert_eq!(items, [1, 2]);
    // the title block's mass is that of the two plates, each of its own material
    assert!(b.says(&format!("{:.1} g", steel + alu)));
}
