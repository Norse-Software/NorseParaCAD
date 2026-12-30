#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The example documents of the learning pack (`examples/angle_bracket`, `flange`, `sheet_box`,
//! `hinge`, `sculpt_pad`, and the older `bracket`): each one opens through the real command
//! (`document.open`), rebuilds without errors, carries a one-line English description, and comes
//! to the volume and mass worked out here by hand from its sizes. They open in the window too.
//!
//! `SF_WRITE_EXAMPLES=1 cargo test -p sf-gui --test examples_pack` makes the files again from the
//! commands below (the commands are the recipe of each example).

use std::f64::consts::PI;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_core::host::SessionHost;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_mcp::start_session;

/// Steel, g/cm3: the density every example stores.
const STEEL: f64 = 7.85;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn call(h: &SessionHost, name: &str, args: Value) -> Value {
    let r = h.call_as("examples", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

// ------------------------------------------------------------------ the recipes

fn describe(h: &SessionHost, text: &str) {
    call(
        h,
        "part.property_set",
        json!({"key": "Description", "value": text, "type": "text"}),
    );
}

fn steel(h: &SessionHost) {
    call(
        h,
        "part.set_material",
        json!({"material": "Test steel", "density": STEEL}),
    );
}

fn save(h: &SessionHost, path: &str) {
    call(h, "document.save", json!({"path": path, "overwrite": true}));
}

fn sketch(h: &SessionHost, plane: &str) -> i64 {
    call(h, "sketch.new", json!({"plane": plane}))["sketch"]
        .as_i64()
        .unwrap()
}

fn make_angle_bracket(h: &SessionHost) {
    call(h, "part.new", json!({"title": "Angle Bracket"}));
    // an L seen from the side: a foot 60 long and a wall 50 high, both 6 thick, 40 wide
    let s = sketch(h, "XZ");
    call(
        h,
        "sketch.add_polyline",
        json!({"sketch": s, "points": [[0, 0], [60, 0], [60, 6], [6, 6], [6, 50], [0, 50]], "closed": true}),
    );
    call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 40, "name": "L profile"}),
    );
    // two 6 mm holes through the foot
    let s = sketch(h, "XY");
    for x in [30, 48] {
        call(
            h,
            "sketch.add_circle",
            json!({"sketch": s, "center": [x, -20], "radius": 3}),
        );
    }
    call(
        h,
        "feature.add_hole",
        json!({"sketch_id": s, "diameter": 6, "name": "Foot holes"}),
    );
    steel(h);
    describe(
        h,
        "L-bracket, 60 x 50 x 40 mm, 6 mm steel, two 6 mm holes in the foot: a first sketch, extrude and hole.",
    );
    save(h, "examples/angle_bracket/Angle Bracket");
}

fn make_flange(h: &SessionHost) {
    call(h, "part.new", json!({"title": "Flange"}));
    let s = sketch(h, "XY");
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [0, 0], "radius": 40}),
    );
    call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 8, "name": "Disc"}),
    );
    let s = sketch(h, "XY");
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [0, 0], "radius": 10}),
    );
    call(
        h,
        "feature.add_hole",
        json!({"sketch_id": s, "diameter": 20, "name": "Bore"}),
    );
    let s = sketch(h, "XY");
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [28, 0], "radius": 3}),
    );
    let hole = call(
        h,
        "feature.add_hole",
        json!({"sketch_id": s, "diameter": 6, "name": "Bolt hole"}),
    );
    call(
        h,
        "feature.add_pattern",
        json!({"mode": "circular", "parents": [hole["feature"]], "count1": 6, "axis": "Z", "name": "Bolt circle"}),
    );
    steel(h);
    describe(
        h,
        "Round flange, 80 mm across, 8 thick, 20 mm bore and six 6 mm bolt holes on a 56 mm circle: a circular pattern.",
    );
    save(h, "examples/flange/Flange");
}

fn make_sheet_box(h: &SessionHost) {
    call(h, "part.new", json!({"title": "Sheet Box"}));
    call(
        h,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    call(
        h,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [0.0, 60.0]], "name": "Floor"}),
    );
    for i in 0..4 {
        call(
            h,
            "feature.add_flange",
            json!({"edge": {"index": i}, "length": 20, "angle": 90, "direction": "up"}),
        );
    }
    steel(h);
    describe(
        h,
        "Open sheet-metal tray, 100 x 60 floor of 2 mm steel with four 20 mm walls bent up 90 degrees (inner radius 2).",
    );
    save(h, "examples/sheet_box/Sheet Box");
}

fn make_hinge(h: &SessionHost) {
    let part = |file: &str, title: &str, first: Value, more: &[Value], text: &str| {
        call(h, "part.new", json!({"title": title}));
        call(h, "feature.add_primitive", first);
        for m in more {
            call(h, "feature.add_primitive", m.clone());
        }
        steel(h);
        describe(h, text);
        save(h, &format!("examples/hinge/{file}"));
    };
    // the base: a plate with its top at z = 0 and a pin of radius 4 standing 25 above it
    part(
        "Base",
        "Hinge Base",
        json!({"kind": "box", "a": 80, "b": 40, "c": 5, "origin": [-20, -20, -5]}),
        &[json!({"kind": "cylinder", "a": 4, "b": 30, "origin": [0, 0, -5]})],
        "Base plate 80 x 40 x 5 mm with a pin of 8 mm diameter: the fixed part of the hinge example.",
    );
    // the arm: 72 x 12 x 4 with holes of radius 4 at both ends, 60 apart
    part(
        "Arm",
        "Hinge Arm",
        json!({"kind": "box", "a": 72, "b": 12, "c": 4, "origin": [-6, -6, 0]}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [0, 0, -1]}),
            json!({"kind": "cylinder", "a": 4, "b": 6, "operation": "cut", "origin": [60, 0, -1]}),
        ],
        "Arm 72 x 12 x 4 mm with two 8 mm holes 60 mm apart: the part that turns in the hinge example.",
    );
    let a = call(h, "assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for f in ["Base", "Arm"] {
        call(
            h,
            "assembly.place",
            json!({"doc": a, "path": format!("examples/hinge/{f}.sforge"), "position": [0, 0, 0]}),
        );
    }
    call(
        h,
        "assembly.joint",
        json!({"doc": a, "kind": "revolute", "name": "Hinge",
               "a": {"occurrence": "Base:1", "face": {"near": [4, 0, 10]}},
               "b": {"occurrence": "Arm:1", "face": {"near": [4, 0, 2]}}}),
    );
    call(
        h,
        "part.property_set",
        json!({"doc": a, "key": "Description", "value": "Two parts and one revolute joint: drive the joint to swing the arm round the pin.", "type": "text"}),
    );
    call(
        h,
        "document.save",
        json!({"doc": a, "path": "examples/hinge/Hinge", "overwrite": true}),
    );
}

fn make_sculpt_pad(h: &SessionHost) {
    call(h, "part.new", json!({"title": "Sculpt Pad"}));
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 10}),
    );
    steel(h);
    call(
        h,
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 20}),
    );
    call(h, "sculpt.layer_add", json!({"name": "bump"}));
    call(
        h,
        "sculpt.stroke",
        json!({"layer": "bump", "at_point": [20, 20, 10], "radius": 8, "depth": 3}),
    );
    describe(
        h,
        "A 40 x 40 x 10 block with a sculpt skin and one bump of 8 mm radius and 3 mm height on its top face.",
    );
    save(h, "examples/sculpt_pad/Sculpt Pad");
}

#[test]
fn make_the_examples_again_when_asked_to() {
    if std::env::var_os("SF_WRITE_EXAMPLES").is_none() {
        return;
    }
    let h = start_session(Some(root()));
    for dir in [
        "angle_bracket",
        "flange",
        "sheet_box",
        "hinge",
        "sculpt_pad",
    ] {
        std::fs::create_dir_all(root().join("examples").join(dir)).unwrap();
    }
    make_angle_bracket(&h);
    make_flange(&h);
    make_sheet_box(&h);
    make_hinge(&h);
    make_sculpt_pad(&h);
}

// ------------------------------------------------------------------ the checks

/// A part example: where it is, what it is called, its volume (mm3) worked out by hand, and its
/// size along x, y and z.
struct Part {
    path: &'static str,
    volume: f64,
    size: [f64; 3],
}

fn parts() -> Vec<Part> {
    vec![
        // L profile 60 x 6 + 6 x 44 = 624 mm2 times 40, less two holes of radius 3 through 6
        Part {
            path: "examples/angle_bracket/Angle Bracket.sforge",
            volume: 624.0 * 40.0 - 2.0 * PI * 9.0 * 6.0,
            size: [60.0, 40.0, 50.0],
        },
        // a disc of radius 40, less the bore of radius 10 and six bolt holes of radius 3, 8 thick
        Part {
            path: "examples/flange/Flange.sforge",
            volume: PI * (40.0 * 40.0 - 10.0 * 10.0 - 6.0 * 9.0) * 8.0,
            size: [80.0, 80.0, 8.0],
        },
        // floor 100 x 60 x 2, and four walls, each a quarter ring (inner radius 2, outer 4, area
        // pi/4 (16 - 4) = 3 pi per mm of edge) plus a straight leg of 20 x 2 = 40 per mm of edge
        // along the 2 x 100 and 2 x 60 mm edges; the bends reach 2 mm past the floor on each side
        // and 2 more for the thickness (x from -4 to 104, y from -4 to 64), 24 high
        Part {
            path: "examples/sheet_box/Sheet Box.sforge",
            volume: 100.0 * 60.0 * 2.0 + 2.0 * (100.0 + 60.0) * (40.0 + 3.0 * PI),
            size: [108.0, 68.0, 24.0],
        },
        // a base plate of 80 x 40 x 5 and a pin of radius 4 standing 25 above the plate
        Part {
            path: "examples/hinge/Base.sforge",
            volume: 80.0 * 40.0 * 5.0 + PI * 16.0 * 25.0,
            size: [80.0, 40.0, 30.0],
        },
        // 72 x 12 x 4 less two holes of radius 4
        Part {
            path: "examples/hinge/Arm.sforge",
            volume: 72.0 * 12.0 * 4.0 - 2.0 * PI * 16.0 * 4.0,
            size: [72.0, 12.0, 4.0],
        },
        Part {
            path: "examples/sculpt_pad/Sculpt Pad.sforge",
            volume: 40.0 * 40.0 * 10.0,
            size: [40.0, 40.0, 10.0],
        },
        // the older example: plate 120 x 40 x 6 with a gusset 6 x 40 x 72 standing on it
        Part {
            path: "examples/bracket/Bracket.sforge",
            volume: 120.0 * 40.0 * 6.0 + 6.0 * 40.0 * (72.0 - 6.0),
            size: [120.0, 40.0, 72.0],
        },
    ]
}

fn open(h: &SessionHost, path: &str) -> String {
    call(h, "document.open", json!({"path": path}))["doc"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn every_part_example_opens_rebuilds_and_comes_to_its_hand_worked_volume_and_mass() {
    let h = Arc::new(start_session(Some(root())));
    for p in parts() {
        let doc = open(&h, p.path);
        let r = call(&h, "part.rebuild", json!({"doc": doc}));
        assert_eq!(r["errors"], json!([]), "{}: {r}", p.path);
        let m = call(&h, "part.measure", json!({"doc": doc}));
        let bodies = m["bodies"].as_array().unwrap();
        let v: f64 = bodies.iter().map(|b| b["volume"].as_f64().unwrap()).sum();
        assert!(
            near(v, p.volume, 1e-6),
            "{}: volume {v}, by hand {}",
            p.path,
            p.volume
        );
        // the size along each axis, from the bounding boxes of the bodies
        for k in 0..3 {
            let lo = bodies
                .iter()
                .map(|b| b["bbox"]["min"][k].as_f64().unwrap())
                .fold(f64::MAX, f64::min);
            let hi = bodies
                .iter()
                .map(|b| b["bbox"]["max"][k].as_f64().unwrap())
                .fold(f64::MIN, f64::max);
            assert!(
                (hi - lo - p.size[k]).abs() < 1e-4,
                "{}: size along {k} is {}, by hand {}",
                p.path,
                hi - lo,
                p.size[k]
            );
        }
        // the mass: the volume in cm3 times the density the example stores (the old bracket
        // has no material: it keeps the default of 1 g/cm3)
        let want_kg = p.volume / 1000.0
            * if p.path.contains("bracket/Bracket") {
                1.0
            } else {
                STEEL
            }
            / 1000.0;
        let mass = call(&h, "part.property_get", json!({"doc": doc, "key": "Mass"}));
        let kg = mass["property"]["number"].as_f64().unwrap();
        assert!(
            near(kg, want_kg, 1e-5),
            "{}: mass {kg} kg, by hand {want_kg}",
            p.path
        );
    }
}

#[test]
fn every_new_example_has_a_one_line_english_description() {
    let h = Arc::new(start_session(Some(root())));
    for path in [
        "examples/angle_bracket/Angle Bracket.sforge",
        "examples/flange/Flange.sforge",
        "examples/sheet_box/Sheet Box.sforge",
        "examples/hinge/Base.sforge",
        "examples/hinge/Arm.sforge",
        "examples/hinge/Hinge.sforge",
        "examples/sculpt_pad/Sculpt Pad.sforge",
    ] {
        let doc = open(&h, path);
        let d = call(
            &h,
            "part.property_get",
            json!({"doc": doc, "key": "Description"}),
        );
        let text = d["property"]["value"].as_str().unwrap();
        assert!(
            (40..=200).contains(&text.len()) && !text.contains('\n'),
            "{path}: description is {text:?}"
        );
        assert!(
            text.is_ascii() && text.contains(' '),
            "{path}: plain English: {text:?}"
        );
    }
}

#[test]
fn the_hinge_opens_with_its_joint_and_the_masses_of_its_parts() {
    let h = Arc::new(start_session(Some(root())));
    let a = open(&h, "examples/hinge/Hinge.sforge");
    let info = call(&h, "assembly.info", json!({"doc": a}));
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
    assert_eq!(info["occurrences"].as_array().unwrap().len(), 2);
    // a revolute joint leaves one degree of freedom
    assert_eq!(info["report"]["dof"], json!(1), "{info}");
    let joints = call(&h, "assembly.joints", json!({"doc": a}));
    let j = &joints["joints"][0];
    assert_eq!(j["name"], json!("Hinge"));
    assert_eq!(j["kind"], json!("revolute"));
    assert_eq!(
        call(&h, "assembly.interference", json!({"doc": a}))["overlaps"],
        json!([])
    );
    // the parts list: steel, by hand (base plate and pin, arm with its two holes)
    let bom = call(&h, "assembly.bom", json!({"doc": a}));
    let total: f64 = bom["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["mass_g"].as_f64().unwrap() * r["quantity"].as_f64().unwrap())
        .sum();
    let v = 80.0 * 40.0 * 5.0 + PI * 16.0 * 25.0 + 72.0 * 12.0 * 4.0 - 2.0 * PI * 16.0 * 4.0;
    let want = v / 1000.0 * STEEL;
    assert!(near(total, want, 1e-5), "{total} g, by hand {want} g");
}

#[test]
fn the_sculpt_pad_keeps_its_bump_which_is_a_cone_of_the_stroke() {
    let h = Arc::new(start_session(Some(root())));
    let doc = open(&h, "examples/sculpt_pad/Sculpt Pad.sforge");
    let list = call(&h, "sculpt.list", json!({"doc": doc}));
    assert_eq!(list["count"], json!(1), "{list}");
    let s = &list["sculpts"][0];
    assert_eq!(s["layers"][0]["name"], json!("bump"));
    // the skin is the block (40 x 40 x 10) plus a bump that falls off linearly: a cone of radius
    // 8 and height 3, pi r^2 h / 3 (the mesh is a little coarse: within one per cent)
    let block = 40.0 * 40.0 * 10.0;
    let cone = PI * 64.0 * 3.0 / 3.0;
    let v = s["volume"].as_f64().unwrap();
    assert!((v - block - cone).abs() < 0.01 * cone, "{v}");
    assert_eq!(
        call(&h, "sculpt.health", json!({"doc": doc}))["printable"],
        json!(true)
    );
}

// ------------------------------------------------------------------ in the window

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-examples-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    let t = Instant::now();
    while h.state().shell.docs[0].id.is_none() {
        assert!(t.elapsed() < Duration::from_secs(15), "the part");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h
}

#[test]
fn the_part_examples_open_in_the_window_with_their_sizes() {
    let mut h = window();
    for p in parts().iter().filter(|p| !p.path.contains("sculpt")) {
        let path = root().join(p.path);
        let r = h.state().shell.live.as_ref().unwrap().host.call_as(
            "test",
            "document.open",
            json!({"path": path.to_str().unwrap()}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
        let id = r["result"]["doc"].as_str().unwrap().to_owned();
        let t = Instant::now();
        let at = loop {
            h.step();
            let found = h.state().shell.docs.iter().position(|d| {
                d.id.as_deref() == Some(id.as_str()) && !d.bodies.is_empty() && d.bounds.is_some()
            });
            if let Some(i) = found {
                break i;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "{}", p.path);
            std::thread::sleep(Duration::from_millis(15));
        };
        let (lo, hi) = h.state().shell.docs[at].bounds.unwrap();
        for k in 0..3 {
            let want = p.size[k];
            let got = hi[k] - lo[k];
            assert!(
                (got - want).abs() < 1e-3,
                "{}: size {k} is {got}, by hand {want}",
                p.path
            );
        }
    }
}
