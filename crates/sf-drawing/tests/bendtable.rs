#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The flat pattern of a sheet-metal part on a drawing and its bend table, called the way an
//! agent calls them. The numbers are worked out here: the bend allowance from the standard rule
//! BA = angle (in radians) x (R + K x t), the blank as the plate plus each flange's allowance and
//! leg, and the place of a tag from the blank's middle (a view from the top at scale s puts a point
//! (x, y) of the blank at ((x - cx) s, (y - cy) s) from the view's middle).

use std::f64::consts::PI;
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
        let dir = std::env::temp_dir().join(format!("sf-bendtable-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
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

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn err(&mut self, name: &str, args: Value) -> String {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        format!(
            "{} {} {}",
            v["error"]["code"].as_str().unwrap_or(""),
            v["error"]["message"].as_str().unwrap_or(""),
            v["error"]["hint"].as_str().unwrap_or("")
        )
    }

    fn info(&mut self) -> Value {
        self.ok("drawing.info", json!({}))["sheets"][0].clone()
    }

    fn scene(&mut self) -> Scene {
        let doc = self.s.active().unwrap().to_owned();
        sf_drawing::commands::active_sheet(&mut self.s, &doc)
            .unwrap()
            .0
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

const T: f64 = 2.0;
const K: f64 = 0.4;

/// The bend allowance by the standard rule.
fn allowance(angle_deg: f64, r: f64) -> f64 {
    angle_deg * PI / 180.0 * (r + K * T)
}

/// A 100 x 50 plate of 2 mm steel (r 2, K 0.4) with a flange 20 long bent up 90 degrees on its
/// right edge (x = 100) and one 15 long bent down 45 degrees with r 3 on its left edge (x = 0),
/// saved as bracket.sforge. Gives the flat pattern the part itself answers.
fn bracket(b: &mut Bench) -> Value {
    b.ok("part.new", json!({}));
    b.ok(
        "sheetmetal.define",
        json!({"thickness": T, "radius": 2, "k_factor": K, "material": "steel"}),
    );
    b.ok(
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
    );
    b.ok(
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 20, "angle": 90, "direction": "up"}),
    );
    b.ok(
        "feature.add_flange",
        json!({"edge": {"index": 3}, "length": 15, "angle": 45, "radius": 3, "direction": "down"}),
    );
    let flat = b.ok("sheetmetal.flat_pattern", json!({}));
    b.ok(
        "document.save",
        json!({"path": "bracket.sforge", "overwrite": true}),
    );
    flat
}

fn flat_view(b: &mut Bench, scale: f64) -> i64 {
    b.ok("drawing.new", json!({"title": "Bracket"}));
    b.ok(
        "drawing.add_flat_pattern_view",
        json!({"file": "bracket.sforge", "scale": scale, "at": [180, 150]}),
    )["view"]
        .as_i64()
        .unwrap()
}

#[test]
fn the_flat_view_is_the_blank_of_the_part_with_both_allowances_in_its_length() {
    let mut b = Bench::new("flat");
    bracket(&mut b);
    let view = flat_view(&mut b, 1.0);
    let v = b.info()["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == json!(view))
        .unwrap()
        .clone();
    // by hand: the plate, then each flange's bend zone (its allowance) and its leg
    let width = 100.0 + allowance(90.0, 2.0) + 20.0 + allowance(45.0, 3.0) + 15.0;
    let (w, h) = (
        v["size"]["width"].as_f64().unwrap(),
        v["size"]["height"].as_f64().unwrap(),
    );
    assert!(near(w, width), "{w} want {width}");
    assert!(near(h, 50.0), "{h}");
    // at half size it is half as big
    let view2 = b.ok(
        "drawing.add_flat_pattern_view",
        json!({"file": "bracket.sforge", "scale": 0.5, "at": [180, 60], "name": "Half"}),
    )["view"]
        .as_i64()
        .unwrap();
    let v2 = b.info()["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == json!(view2))
        .unwrap()
        .clone();
    assert!(near(v2["size"]["width"].as_f64().unwrap(), width / 2.0));
}

#[test]
fn the_bend_table_has_a_row_per_bend_with_the_allowance_of_the_standard_rule() {
    let mut b = Bench::new("table");
    let flat = bracket(&mut b);
    let view = flat_view(&mut b, 1.0);
    let r = b.ok("drawing.add_bend_table", json!({"view": view}));
    // as many rows as the flat pattern has bends
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), flat["bend_count"].as_u64().unwrap() as usize);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        r["bend_table"]["columns"],
        json!([
            "TAG",
            "DIRECTION",
            "ANGLE",
            "RADIUS",
            "K-FACTOR",
            "ALLOWANCE",
            "LENGTH"
        ])
    );
    // B1: up 90 on r 2; B2: down 45 on r 3; both bend lines as long as the edges (50)
    let ba1 = allowance(90.0, 2.0);
    let ba2 = allowance(45.0, 3.0);
    let bends = r["bends"].as_array().unwrap();
    for (bend, (tag, dir, angle, radius, ba)) in bends
        .iter()
        .zip([("B1", "up", 90.0, 2.0, ba1), ("B2", "down", 45.0, 3.0, ba2)])
    {
        assert_eq!(bend["tag"], json!(tag), "{bend}");
        assert_eq!(bend["direction"], json!(dir), "{bend}");
        assert!(near(bend["angle"].as_f64().unwrap(), angle), "{bend}");
        assert!(near(bend["radius"].as_f64().unwrap(), radius), "{bend}");
        assert!(near(bend["k_factor"].as_f64().unwrap(), K), "{bend}");
        let got = bend["allowance"].as_f64().unwrap();
        assert!((got - ba).abs() < 1e-9, "{tag}: {got} want {ba}");
        assert!(near(bend["length"].as_f64().unwrap(), 50.0), "{bend}");
    }
    // the cells as written: two decimals at most
    assert_eq!(
        rows[0],
        json!([
            "B1",
            "UP",
            "90\u{b0}",
            "2",
            "0.4",
            format!("{:.2}", ba1).trim_end_matches('0'),
            "50"
        ])
    );
    assert_eq!(rows[1][1], json!("DOWN"));
    assert_eq!(rows[1][5], json!(format!("{ba2:.2}")));
    // a tag beside the middle of each bend line, a chain line along it, all owned by the table
    let notes = b.info()["annotations"].as_array().unwrap().clone();
    let table = r["table"].as_i64().unwrap();
    let owned: Vec<&Value> = notes
        .iter()
        .filter(|n| n["table"] == json!(table))
        .collect();
    assert_eq!(owned.len(), 4, "{notes:?}");
    // where: the blank's middle is the view's middle (top view, scale 1)
    let (min, max) = (&flat["blank"]["min"], &flat["blank"]["max"]);
    let cx = (min[0].as_f64().unwrap() + max[0].as_f64().unwrap()) / 2.0;
    let cy = (min[1].as_f64().unwrap() + max[1].as_f64().unwrap()) / 2.0;
    for (k, line) in flat["bend_lines"].as_array().unwrap().iter().enumerate() {
        let mx = (line["from"][0].as_f64().unwrap() + line["to"][0].as_f64().unwrap()) / 2.0;
        let my = (line["from"][1].as_f64().unwrap() + line["to"][1].as_f64().unwrap()) / 2.0;
        let want = (mx - cx, my - cy);
        let tag = owned
            .iter()
            .find(|n| n["kind"] == "note" && n["caption"] == json!(format!("B{}", k + 1)))
            .unwrap_or_else(|| panic!("tag B{} in {owned:?}", k + 1));
        let at = (
            tag["points"][0][0].as_f64().unwrap(),
            tag["points"][0][1].as_f64().unwrap(),
        );
        assert!(
            near(at.0, want.0) && near(at.1, want.1),
            "{at:?} want {want:?}"
        );
        // the chain line runs from end to end of the bend line
        let from = (
            line["from"][0].as_f64().unwrap() - cx,
            line["from"][1].as_f64().unwrap() - cy,
        );
        assert!(
            owned.iter().any(|n| n["kind"] == "centreline"
                && n["points"].as_array().unwrap().iter().any(|p| near(
                    p[0].as_f64().unwrap(),
                    from.0
                ) && near(
                    p[1].as_f64().unwrap(),
                    from.1
                ))),
            "a chain line from {from:?}"
        );
    }
    // the table is drawn on the sheet with its words
    let scene = b.scene();
    let words: Vec<String> = scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(words.iter().any(|w| w == "BEND TABLE"), "{words:?}");
    assert!(words.iter().any(|w| w == "DOWN"), "{words:?}");
    // taking the table off takes the tags and lines; undo brings them back
    b.ok("drawing.remove_annotation", json!({"id": table}));
    let left = b.info()["annotations"].as_array().unwrap().len();
    assert_eq!(left, 0);
    b.ok("session.undo", json!({}));
    assert_eq!(b.info()["annotations"].as_array().unwrap().len(), 4);
}

#[test]
fn the_tags_follow_the_scale_of_the_view() {
    let mut b = Bench::new("scale");
    let flat = bracket(&mut b);
    let view = flat_view(&mut b, 0.5);
    let r = b.ok(
        "drawing.add_bend_table",
        json!({"view": view, "bend_lines": false, "at": [20, 40]}),
    );
    assert_eq!(r["bend_lines"], json!([]));
    assert_eq!(r["bend_table"]["corner"], json!("bottom-left"));
    let (min, max) = (&flat["blank"]["min"], &flat["blank"]["max"]);
    let cx = (min[0].as_f64().unwrap() + max[0].as_f64().unwrap()) / 2.0;
    let line = &flat["bend_lines"][0];
    let mx = (line["from"][0].as_f64().unwrap() + line["to"][0].as_f64().unwrap()) / 2.0;
    let got = r["bends"][0]["from"][0].as_f64().unwrap();
    let want = (line["from"][0].as_f64().unwrap() - cx) * 0.5;
    assert!(near(got, want), "{got} want {want}");
    let notes = b.info()["annotations"].as_array().unwrap().clone();
    let tag = notes.iter().find(|n| n["caption"] == "B1").unwrap();
    assert!(near(tag["points"][0][0].as_f64().unwrap(), (mx - cx) * 0.5));
}

#[test]
fn a_part_without_sheet_metal_or_a_folded_view_is_refused_and_nothing_changes() {
    let mut b = Bench::new("refused");
    b.ok("part.new", json!({}));
    b.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    b.ok(
        "document.save",
        json!({"path": "cube.sforge", "overwrite": true}),
    );
    b.ok("drawing.new", json!({"title": "Cube"}));
    let e = b.err(
        "drawing.add_flat_pattern_view",
        json!({"file": "cube.sforge"}),
    );
    assert!(
        e.contains("no_flat_pattern") && e.contains("sheet-metal"),
        "{e}"
    );
    assert!(b.info()["views"].as_array().unwrap().is_empty());
    // a plain view of the folded part has no bend table
    bracket(&mut b);
    let d =
        b.s.ids()
            .into_iter()
            .find(|i| {
                b.s.entry(Some(i.as_str())).unwrap().1.doc.kind == sf_core::model::DocKind::Drawing
            })
            .unwrap();
    b.s.set_active(&d).unwrap();
    let plain = b.ok(
        "drawing.add_view",
        json!({"kind": "base", "file": "bracket.sforge", "orientation": "top", "scale": 1.0, "at": [100, 150]}),
    )["view"]
        .as_i64()
        .unwrap();
    let e = b.err("drawing.add_bend_table", json!({"view": plain}));
    assert!(e.contains("not_a_flat_pattern"), "{e}");
    assert!(b.info()["tables"].as_array().unwrap().is_empty());
    let _ = &b.dir;
}
