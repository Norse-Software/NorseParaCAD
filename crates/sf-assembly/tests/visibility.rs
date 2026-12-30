#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Hide, isolate, see-through and the section view of an assembly, kept in its file (wave 3,
//! agent 3.3). The volumes are worked out here from the sizes of the blocks and where they are
//! placed: a plate 100 x 50 x 5 at the origin, a block 10 x 10 x 10 at x 20..30 and another at
//! x 80..90.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-asmvis-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (registry(), s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap().to_owned()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

const PLATE: f64 = 100.0 * 50.0 * 5.0;
const BLOCK: f64 = 10.0 * 10.0 * 10.0;

/// The plate, a block at x 20..30 and a block at x 80..90; their names.
fn build(r: &CommandRegistry, s: &mut Session) -> [String; 3] {
    for (file, a, b, c) in [("plate", 100, 50, 5), ("block", 10, 10, 10)] {
        ok(&run(r, s, "part.new", json!({})));
        ok(&run(
            r,
            s,
            "feature.add_primitive",
            json!({"a": a, "b": b, "c": c}),
        ));
        ok(&run(
            r,
            s,
            "document.save",
            json!({"path": format!("{file}.sforge")}),
        ));
    }
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "plate.sforge"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [20, 20, 5]}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [80, 20, 5]}),
    ));
    let names: Vec<String> = ok(&run(r, s, "assembly.info", json!({})))["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_owned())
        .collect();
    [names[0].clone(), names[1].clone(), names[2].clone()]
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "assembly.measure", json!({})))["volume"]
        .as_f64()
        .unwrap()
}

fn shown(r: &CommandRegistry, s: &mut Session) -> Vec<bool> {
    ok(&run(r, s, "assembly.visibility", json!({})))["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["visible"].as_bool().unwrap())
        .collect()
}

#[test]
fn hide_and_isolate_are_kept_and_ending_the_isolation_gives_back_what_was_seen() {
    let (r, mut s, _) = project("isolate");
    let [plate, a, b] = build(&r, &mut s);
    assert!(near(volume(&r, &mut s), PLATE + 2.0 * BLOCK));
    // hide the first block: the whole shape is the plate and the other block
    ok(&run(
        &r,
        &mut s,
        "assembly.hide",
        json!({"components": [a]}),
    ));
    assert_eq!(shown(&r, &mut s), [true, false, true]);
    assert!(near(volume(&r, &mut s), PLATE + BLOCK));
    // isolate the hidden block: only it is seen (and it is shown for that)
    ok(&run(
        &r,
        &mut s,
        "assembly.isolate",
        json!({"components": [a]}),
    ));
    assert_eq!(shown(&r, &mut s), [false, true, false]);
    assert!(near(volume(&r, &mut s), BLOCK));
    let v = ok(&run(&r, &mut s, "assembly.visibility", json!({}))).clone();
    assert_eq!(v["isolate"]["kept"], json!([a]));
    assert_eq!(v["isolate"]["hidden"], json!([plate, b]));
    // isolating another first gives back the last one: only the plate
    ok(&run(
        &r,
        &mut s,
        "assembly.isolate",
        json!({"components": [plate]}),
    ));
    assert_eq!(shown(&r, &mut s), [true, false, false]);
    // ending it gives back what was seen before any isolation: the first block hidden
    ok(&run(&r, &mut s, "assembly.isolate", json!({"off": true})));
    assert_eq!(shown(&r, &mut s), [true, false, true]);
    assert!(ok(&run(&r, &mut s, "assembly.visibility", json!({})))["isolate"].is_null());
    assert_eq!(
        code(&run(&r, &mut s, "assembly.isolate", json!({"off": true}))),
        "not_isolated"
    );
    // undo brings the isolation back, as one step
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(shown(&r, &mut s), [true, false, false]);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    // show all, and the hidden state is in the saved file
    ok(&run(
        &r,
        &mut s,
        "assembly.hide",
        json!({"components": [b]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "vis.sforge"}),
    ));
    let doc = ok(&run(&r, &mut s, "document.info", json!({})))["doc"].clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "vis.sforge"}),
    ));
    assert_eq!(shown(&r, &mut s), [true, false, false]);
    ok(&run(&r, &mut s, "assembly.show_all", json!({})));
    assert_eq!(shown(&r, &mut s), [true, true, true]);
    assert!(near(volume(&r, &mut s), PLATE + 2.0 * BLOCK));
    // the bill of materials counts hidden components all the same
    ok(&run(
        &r,
        &mut s,
        "assembly.hide",
        json!({"components": [a, b]}),
    ));
    let t = ok(&run(
        &r,
        &mut s,
        "assembly.bom_table",
        json!({"view": "parts"}),
    ))
    .clone();
    let blocks = t["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["part_number"] == "block")
        .unwrap()
        .clone();
    assert_eq!(blocks["total"], 2);
}

#[test]
fn see_through_is_kept_per_component_and_given_to_the_view() {
    let (r, mut s, _) = project("opacity");
    let [plate, a, _] = build(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.transparency",
        json!({"components": [plate], "opacity": 0.3}),
    ));
    let faint = sf_assembly::visibility::placed_opacity(&mut s, None).unwrap();
    assert_eq!(faint.len(), 1);
    assert_eq!(faint[0].0, plate);
    assert!((faint[0].1 - 0.3).abs() < 1e-6);
    // kept in the file
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "faint.sforge"}),
    ));
    let doc = ok(&run(&r, &mut s, "document.info", json!({})))["doc"].clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "faint.sforge"}),
    ));
    let v = ok(&run(&r, &mut s, "assembly.visibility", json!({}))).clone();
    let ops: Vec<f64> = v["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["opacity"].as_f64().unwrap())
        .collect();
    assert_eq!(ops, [0.3, 1.0, 1.0]);
    // a hidden component is not drawn, so it gives the view nothing
    ok(&run(
        &r,
        &mut s,
        "assembly.hide",
        json!({"components": [plate]}),
    ));
    assert!(
        sf_assembly::visibility::placed_opacity(&mut s, None)
            .unwrap()
            .is_empty()
    );
    ok(&run(&r, &mut s, "assembly.show_all", json!({})));
    // solid again: the mark is taken away
    ok(&run(
        &r,
        &mut s,
        "assembly.transparency",
        json!({"components": [plate], "opacity": 1}),
    ));
    assert!(
        sf_assembly::visibility::placed_opacity(&mut s, None)
            .unwrap()
            .is_empty()
    );
    for bad in [0.0, 0.01, 1.5] {
        assert_eq!(
            code(&run(
                &r,
                &mut s,
                "assembly.transparency",
                json!({"components": [a], "opacity": bad}),
            )),
            "invalid_input",
            "{bad}"
        );
    }
}

#[test]
fn the_section_cuts_every_component_and_is_kept_with_the_assembly() {
    let (r, mut s, _) = project("section");
    let [plate, a, b] = build(&r, &mut s);
    // x = 40, keep below: 40 of the plate's 100 (40 x 50 x 5), the first block (20..30) whole,
    // the second (80..90) gone
    let cut = ok(&run(
        &r,
        &mut s,
        "assembly.section",
        json!({"axis": "x", "position": 40, "keep": "below"}),
    ))
    .clone();
    let by = |n: &str| {
        cut["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()
            .clone()
    };
    assert!(near(
        by(&plate)["kept_volume"].as_f64().unwrap(),
        40.0 * 50.0 * 5.0
    ));
    assert_eq!(by(&plate)["state"], "cut");
    assert!(near(by(&a)["kept_volume"].as_f64().unwrap(), BLOCK));
    assert_eq!(by(&a)["state"], "whole");
    assert_eq!(by(&b)["state"], "removed");
    // through the middle of the second block, keeping above: half of it, 60 of the plate
    let cut = ok(&run(
        &r,
        &mut s,
        "assembly.section",
        json!({"axis": "x", "position": 85, "keep": "above"}),
    ))
    .clone();
    let kept: Vec<f64> = cut["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["kept_volume"].as_f64().unwrap())
        .collect();
    assert!(near(kept[0], 15.0 * 50.0 * 5.0), "{kept:?}");
    assert!(near(kept[1], 0.0), "{kept:?}");
    assert!(near(kept[2], BLOCK / 2.0), "{kept:?}");
    // kept in the file, and the picture an agent asks for is cut with it: the first block is
    // not drawn
    let v = ok(&run(&r, &mut s, "assembly.visibility", json!({}))).clone();
    assert_eq!(
        v["section"],
        json!({"axis": "x", "position": 85.0, "keep": "above"})
    );
    let pic = ok(&run(&r, &mut s, "assembly.render", json!({}))).clone();
    let drawn: Vec<&str> = pic["components_drawn"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap())
        .collect();
    assert_eq!(drawn, [plate.as_str(), b.as_str()]);
    // taken away: everything is drawn again
    ok(&run(&r, &mut s, "assembly.section", json!({"off": true})));
    let pic = ok(&run(&r, &mut s, "assembly.render", json!({}))).clone();
    assert_eq!(pic["components_drawn"].as_array().unwrap().len(), 3);
    assert_eq!(
        code(&run(&r, &mut s, "assembly.section", json!({"off": true}))),
        "no_section"
    );
    assert_eq!(
        code(&run(&r, &mut s, "assembly.section", json!({"axis": "x"}))),
        "invalid_input"
    );
}
