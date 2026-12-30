#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The assembly instructions of an exploded view on a sheet: one picture per assembly step, called
//! the way an agent calls it. The sizes of the pictures are worked out here from the parts and the
//! steps: a plate 20 x 20 x 10 at the origin, block A (10 cube) on it at (5, 5, 10) and block B on
//! A at (5, 5, 20). The exploded view lifts B 30 first and then slides A 40 along x, so the
//! assembly goes the other way round: step 1 fits A (the picture with both moved), step 2 fits B
//! (A home, B still lifted). Seen from the front at scale 1:
//! * step 1: x from 0 (plate) to 55 (A at 45..55), z from 0 to 60 (B at 50..60): 55 x 60;
//! * step 2: x from 0 to 20, z from 0 to 60: 20 x 60.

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
        let dir = std::env::temp_dir().join(format!("sf-assysteps-{}-{tag}", std::process::id()));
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

    fn part(&mut self, file: &str, a: f64, b: f64, c: f64) {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": a, "b": b, "c": c}),
        );
        self.ok("document.save", json!({"path": file, "overwrite": true}));
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// The stack and its exploded view "Service", with a note on assembly step 2.
fn stack(b: &mut Bench) {
    b.part("plate.sforge", 20.0, 20.0, 10.0);
    b.part("block.sforge", 10.0, 10.0, 10.0);
    b.ok("assembly.new", json!({}));
    b.ok("assembly.place", json!({"path": "plate.sforge"}));
    b.ok(
        "assembly.place",
        json!({"path": "block.sforge", "position": [5, 5, 10]}),
    );
    b.ok(
        "assembly.place",
        json!({"path": "block.sforge", "position": [5, 5, 20]}),
    );
    let e = b.ok("explode.new", json!({"name": "Service"}))["explosion"].clone();
    b.ok(
        "explode.add_step",
        json!({"explosion": e, "components": ["block:2"], "direction": [0, 0, 1], "distance": 30}),
    );
    b.ok(
        "explode.add_step",
        json!({"explosion": e, "components": ["block:1"], "direction": [1, 0, 0], "distance": 40}),
    );
    b.ok(
        "presentation.set_note",
        json!({"explosion": "Service", "number": 2, "note": "Press it down."}),
    );
    b.ok(
        "document.save",
        json!({"path": "stack.sforge", "overwrite": true}),
    );
}

fn dashed(scene: &Scene) -> usize {
    scene
        .items
        .iter()
        .filter(|i| matches!(i, Item::Line { pen, .. } if !pen.dash.is_empty()))
        .count()
}

#[test]
fn each_step_is_a_picture_of_the_view_played_to_it_with_its_own_trail_and_text() {
    let mut b = Bench::new("steps");
    stack(&mut b);
    b.ok("drawing.new", json!({"title": "Instructions"}));
    let r = b.ok(
        "drawing.add_assembly_steps",
        json!({"file": "stack.sforge", "explosion": "Service", "orientation": "front",
               "scale": 1.0, "columns": 2}),
    );
    let views = r["views"].as_array().unwrap().clone();
    assert_eq!(views.len(), 2);
    // the steps turned round: step 1 is the exploded step played last
    let steps = r["steps"].as_array().unwrap();
    assert_eq!(steps[0]["components"], json!(["block:1"]));
    assert_eq!(steps[1]["components"], json!(["block:2"]));
    assert!(near(steps[0]["t"].as_f64().unwrap(), 1.0));
    assert!(near(steps[1]["t"].as_f64().unwrap(), 0.5));
    let info = b.info();
    let size = |id: &Value| {
        let v = info["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| &v["id"] == id)
            .unwrap();
        assert!(v.get("error").is_none(), "{v}");
        (
            v["name"].as_str().unwrap().to_owned(),
            v["size"]["width"].as_f64().unwrap(),
            v["size"]["height"].as_f64().unwrap(),
            v["at"][0].as_f64().unwrap(),
            v["at"][1].as_f64().unwrap(),
        )
    };
    let (n1, w1, h1, x1, y1) = size(&views[0]);
    let (n2, w2, h2, x2, y2) = size(&views[1]);
    assert_eq!((n1.as_str(), n2.as_str()), ("STEP 1", "STEP 2"));
    assert!(near(w1, 55.0) && near(h1, 60.0), "{w1} x {h1}");
    assert!(near(w2, 20.0) && near(h2, 60.0), "{w2} x {h2}");
    // two columns: side by side in reading order
    assert!(x2 > x1 && near(y1, y2), "({x1}, {y1}) ({x2}, {y2})");
    // the text of each step under its picture, the note on step 2
    let notes = info["annotations"].as_array().unwrap();
    let captions: Vec<&str> = notes.iter().filter_map(|n| n["caption"].as_str()).collect();
    assert!(captions.contains(&"Step 1: fit block:1."), "{captions:?}");
    assert!(
        captions.contains(&"Step 2: fit block:2. Press it down."),
        "{captions:?}"
    );
    // one trail in each picture: its own step's, not the other one's
    assert_eq!(dashed(&b.scene()), 2);
}

#[test]
fn without_a_scale_the_pictures_fit_their_cells_and_mistakes_change_nothing() {
    let mut b = Bench::new("fit");
    stack(&mut b);
    b.ok("drawing.new", json!({"title": "Instructions"}));
    let e = b.err(
        "drawing.add_assembly_steps",
        json!({"file": "stack.sforge", "explosion": "Nope"}),
    );
    assert!(
        e.contains("unknown_explosion") && e.contains("Service"),
        "{e}"
    );
    let e = b.err(
        "drawing.add_assembly_steps",
        json!({"file": "plate.sforge", "explosion": "Service"}),
    );
    assert!(e.contains("not_an_assembly"), "{e}");
    assert!(b.info()["views"].as_array().unwrap().is_empty());
    let r = b.ok(
        "drawing.add_assembly_steps",
        json!({"file": "stack.sforge", "explosion": "Service", "orientation": "front"}),
    );
    let scale = r["scale"].as_f64().unwrap();
    assert!(
        scale >= 1.0,
        "a small stack is drawn at least full size: {scale}"
    );
    // no picture is wider than its cell (two columns over the frame)
    let sheet = b.info();
    let width = sheet["width"].as_f64().unwrap();
    for v in sheet["views"].as_array().unwrap() {
        assert!(v["size"]["width"].as_f64().unwrap() < width / 2.0, "{v}");
    }
    // a second time on the same sheet: the names are taken
    let e = b.err(
        "drawing.add_assembly_steps",
        json!({"file": "stack.sforge", "explosion": "Service"}),
    );
    assert!(e.contains("name_taken"), "{e}");
    let _ = &b.dir;
}
