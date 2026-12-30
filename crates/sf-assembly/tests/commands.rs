#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The assembly commands, driven as an agent drives them: parts made and saved, placed,
//! held to each other by picking faces, looked at.

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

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
    let dir = std::env::temp_dir().join(format!("sf-asmcmd-{}-{name}", std::process::id()));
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

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

/// A part that is one primitive, saved in the project folder.
fn make_part(r: &CommandRegistry, s: &mut Session, file: &str, primitive: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", primitive));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    ok(&run(r, s, "document.save", json!({"path": file})));
}

fn parts(r: &CommandRegistry, s: &mut Session) {
    make_part(r, s, "plate", json!({"a": 20, "b": 20, "c": 10}), &[]);
    make_part(r, s, "block", json!({"a": 10, "b": 10, "c": 10}), &[]);
    // a plate with a hole of radius 4 through the middle, and a pin that fits it
    make_part(
        r,
        s,
        "holed",
        json!({"a": 20, "b": 20, "c": 10}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 30, "operation": "cut", "origin": [10, 10, -10]}),
        ],
    );
    make_part(
        r,
        s,
        "pin",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
    make_part(r, s, "ball", json!({"kind": "sphere", "a": 5}), &[]);
}

fn top() -> Value {
    json!({"where": {"facing": "top"}})
}

fn bottom() -> Value {
    json!({"where": {"facing": "bottom"}})
}

fn placed_z(v: &Value, name: &str) -> (f64, f64) {
    let o = v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap();
    (
        o["bbox"]["min"][2].as_f64().unwrap(),
        o["bbox"]["max"][2].as_f64().unwrap(),
    )
}

fn two(r: &CommandRegistry, s: &mut Session) {
    parts(r, s);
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
        json!({"path": "block.sforge", "position": [40, 30, 90]}),
    ));
}

#[test]
fn the_first_part_is_held_and_the_next_is_free_until_it_is_constrained() {
    let (r, mut s, _) = project("place");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    let a = run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "plate.sforge"}),
    );
    assert_eq!(ok(&a)["name"], "plate:1");
    assert_eq!(ok(&a)["occurrences"][0]["grounded"], true);
    let b = run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [40, 30, 90]}),
    );
    assert_eq!(ok(&b)["occurrences"][1]["grounded"], false);
    assert_eq!(ok(&b)["occurrences"][1]["file"], "block.sforge");
    assert!(near(placed_z(ok(&b), "block:1").0, 90.0));
    assert_eq!(ok(&b)["report"]["ok"], true);
    assert_eq!(ok(&b)["report"]["placed"], 2);
    // a second block is block:2
    let c = run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge"}),
    );
    assert_eq!(ok(&c)["name"], "block:2");
    // turned about its own origin
    let t = run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "name": "Turned", "rotate": {"axis": [0, 0, 1], "angle_deg": 90}, "position": [100, 0, 0]}),
    );
    let o = &ok(&t)["occurrences"][3];
    assert_eq!(o["name"], "Turned");
    assert!(near(
        o["placement"]["rotation"]["angle_deg"].as_f64().unwrap(),
        90.0
    ));
    // a quarter turn about z takes the block from x 0..10 to x -10..0, then it is shifted
    assert!(near(o["bbox"]["min"][0].as_f64().unwrap(), 90.0), "{o}");
}

#[test]
fn a_block_mated_to_a_plate_by_picking_their_faces_sits_on_it() {
    let (r, mut s, _) = project("mate");
    two(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "offset": 2,
               "a": {"occurrence": "plate:1", "face": top()},
               "b": {"occurrence": "block:1", "face": bottom()}}),
    );
    assert_eq!(ok(&v)["name"], "Mate:1");
    assert_eq!(ok(&v)["does"], "Faces turned towards each other.");
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    let (lo, hi) = placed_z(ok(&v), "block:1");
    assert!(near(lo, 12.0) && near(hi, 22.0), "{lo} {hi}");
    // the plate is grounded and has not moved
    assert!(near(placed_z(ok(&v), "plate:1").0, 0.0));
    // a change of offset moves it again
    let w = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Mate:1", "offset": 5}),
    );
    assert!(near(placed_z(ok(&w), "block:1").0, 15.0));
    // flush instead of mate turns it the other way round: its bottom now looks up, and what
    // was its top lies in the plate's top plane, 3 above
    let f = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Mate:1", "kind": "flush", "offset": 3}),
    );
    assert_eq!(ok(&f)["report"]["ok"], true, "{f}");
    let (lo, hi) = placed_z(ok(&f), "block:1");
    assert!(
        near(hi, 13.0) && near(lo, 3.0),
        "turned over, with its old bottom 3 above the plate's top: {lo} {hi}"
    );
    // suppressed: the block stays where it was left
    let before = placed_z(ok(&f), "block:1");
    let g = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Mate:1", "suppressed": true}),
    );
    assert_eq!(placed_z(ok(&g), "block:1"), before);
    // the saved document says where it is
    let saved = run(&r, &mut s, "assembly.info", json!({}));
    assert_eq!(ok(&saved)["constraints"][0]["suppressed"], true);
}

#[test]
fn a_pin_inserted_in_a_hole_ends_on_its_axis() {
    let (r, mut s, _) = project("insert");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "holed.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [50, 3, 60]}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "insert",
               "a": {"occurrence": "holed:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}}}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    let o = ok(&v)["occurrences"][1].clone();
    // the pin's box is centred on the hole's axis (x, y = 10, 10): its radius is 4
    assert!(
        near(o["bbox"]["min"][0].as_f64().unwrap(), 6.0)
            && near(o["bbox"]["max"][0].as_f64().unwrap(), 14.0),
        "{o}"
    );
    assert!(near(o["bbox"]["min"][1].as_f64().unwrap(), 6.0), "{o}");
    // the pin is the same radius as the hole: they do not overlap
    let i = run(&r, &mut s, "assembly.interference", json!({}));
    assert_eq!(ok(&i)["overlaps"], json!([]), "{i}");
    assert_eq!(ok(&i)["checked"], 2);
}

#[test]
fn what_cannot_be_held_or_found_is_refused_with_why() {
    let (r, mut s, _) = project("refuse");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "ball.sforge"}),
    ));
    let side = |occurrence: &str, face: Value| json!({"occurrence": occurrence, "face": face});
    // two flat faces cannot be tangent
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "tangent", "a": side("plate:1", top()), "b": side("block:1", bottom())}),
    );
    assert_eq!(code(&v), "cannot_pair", "{v}");
    // a ball has no face anything can be held to
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": side("plate:1", top()), "b": side("ball:1", json!({"index": 0}))}),
    );
    assert_eq!(code(&v), "no_frame", "{v}");
    // a description that fits more than one face is not a face
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": side("plate:1", json!({"where": {"type": "plane"}})), "b": side("block:1", bottom())}),
    );
    assert_eq!(code(&v), "ambiguous_pick", "{v}");
    // a component that is not there
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": side("nobody", top()), "b": side("block:1", bottom())}),
    );
    assert_eq!(code(&v), "unknown_occurrence", "{v}");
    assert!(v["error"]["hint"].as_str().unwrap().contains("plate:1"));
    // both a face and an edge, or neither
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": {"occurrence": "plate:1"}, "b": side("block:1", bottom())}),
    );
    assert_eq!(code(&v), "invalid_input", "{v}");
    // a piece held to itself
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": side("plate:1", top()), "b": side("plate:1", top())}),
    );
    assert_eq!(code(&v), "invalid_input", "{v}");
    // files
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.place",
            json!({"path": "nowhere.sforge"})
        )),
        "file_not_found"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.place",
            json!({"path": "block.sforge", "name": "plate:1"})
        )),
        "name_taken"
    );
    // nothing was added by any of it
    let info = run(&r, &mut s, "assembly.info", json!({}));
    assert_eq!(ok(&info)["constraints"], json!([]));
    // a part is not an assembly
    ok(&run(&r, &mut s, "part.new", json!({})));
    assert_eq!(
        code(&run(&r, &mut s, "assembly.info", json!({}))),
        "not_an_assembly"
    );
}

#[test]
fn constraints_that_cannot_both_hold_say_so_and_do_not_stop_the_rest() {
    let (r, mut s, _) = project("conflict");
    two(&r, &mut s);
    let pair = json!({"a": {"occurrence": "plate:1", "face": top()}, "b": {"occurrence": "block:1", "face": bottom()}});
    let mut first = pair.clone();
    first["kind"] = json!("mate");
    first["offset"] = json!(2);
    ok(&run(&r, &mut s, "assembly.constrain", first));
    let mut second = pair;
    second["kind"] = json!("mate");
    second["offset"] = json!(9);
    let v = run(&r, &mut s, "assembly.constrain", second);
    // the command worked: the constraint is there, and it says it cannot be kept
    assert_eq!(v["ok"], true);
    assert_eq!(ok(&v)["report"]["ok"], false);
    assert_eq!(ok(&v)["constraint_problems"].as_array().unwrap().len(), 2);
    assert!(
        v["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("cannot be satisfied")),
        "{v}"
    );
}

#[test]
fn it_can_be_grounded_moved_hidden_suppressed_removed_and_undone() {
    let (r, mut s, _) = project("edit");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": {"occurrence": 1, "face": top()}, "b": {"occurrence": 2, "face": bottom()}}),
    ));
    // a free block is put somewhere and pulled back by its constraint
    let m = run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [0, 0, 200]}),
    );
    assert!(near(placed_z(ok(&m), "block:1").0, 10.0), "{m}");
    // grounded, it stays where it is put
    ok(&run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"occurrence": "block:1"}),
    ));
    let m = run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [0, 0, 200]}),
    );
    assert!(near(placed_z(ok(&m), "block:1").0, 200.0));
    assert_eq!(
        code(&run(&r, &mut s, "assembly.move", json!({"occurrence": 2}))),
        "invalid_input"
    );
    // hidden: still there but not in the shape
    let h = run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": 2, "visible": false}),
    );
    assert_eq!(ok(&h)["occurrences"][1]["visible"], false);
    let vol = run(&r, &mut s, "assembly.measure", json!({}));
    assert!(near(ok(&vol)["volume"].as_f64().unwrap(), 4000.0), "{vol}");
    assert_eq!(ok(&vol)["parts"].as_array().unwrap().len(), 2);
    // renamed
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": 2, "name": "Cap"}),
    ));
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.set_component",
            json!({"occurrence": "Cap", "name": "plate:1"})
        )),
        "name_taken"
    );
    // removed, with the constraint that used it
    let rm = run(&r, &mut s, "assembly.remove", json!({"occurrence": "Cap"}));
    assert_eq!(ok(&rm)["constraints_removed"], 1);
    assert_eq!(ok(&rm)["occurrences"].as_array().unwrap().len(), 1);
    // and all of it can be undone, one step at a time
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let back = run(&r, &mut s, "assembly.info", json!({}));
    assert_eq!(ok(&back)["occurrences"].as_array().unwrap().len(), 2);
    assert_eq!(ok(&back)["constraints"].as_array().unwrap().len(), 1);
}

#[test]
fn an_overlap_is_found_and_measured_and_a_parts_list_counts_the_files() {
    let (r, mut s, _) = project("overlap");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [5, 5, 5]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [100, 0, 0]}),
    ));
    // block:1 is far away at 40,30,90; block:2 sits half inside the plate: a 10 x 10 x 5 corner
    let i = run(&r, &mut s, "assembly.interference", json!({}));
    let overlaps = ok(&i)["overlaps"].as_array().unwrap().clone();
    assert_eq!(overlaps.len(), 1, "{i}");
    assert_eq!(
        (
            overlaps[0]["a"].as_str().unwrap(),
            overlaps[0]["b"].as_str().unwrap()
        ),
        ("plate:1", "block:2")
    );
    assert!(near(
        overlaps[0]["volume"].as_f64().unwrap(),
        10.0 * 10.0 * 5.0
    ));
    let big = run(
        &r,
        &mut s,
        "assembly.interference",
        json!({"tolerance_mm3": 1000}),
    );
    assert_eq!(ok(&big)["overlaps"], json!([]));
    // the parts list: the plate once, the block three times
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    let rows = ok(&b)["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (
            rows[0]["quantity"].as_i64().unwrap(),
            rows[1]["quantity"].as_i64().unwrap()
        ),
        (1, 3)
    );
    assert_eq!(rows[1]["part_number"], "block");
    // the whole: the plate and three blocks, the density of the stand-in material
    let m = run(&r, &mut s, "assembly.measure", json!({}));
    assert!(near(ok(&m)["volume"].as_f64().unwrap(), 4000.0 + 3000.0));
    assert!(near(ok(&m)["mass_g"].as_f64().unwrap(), 7.0));
    let _ = PI;
}

#[test]
fn it_is_drawn_with_each_component_in_its_own_colour_and_saved_and_opened_again() {
    let (r, mut s, dir) = project("draw");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "offset": 2, "a": {"occurrence": 1, "face": top()}, "b": {"occurrence": 2, "face": bottom()}}),
    ));
    let pic = run(
        &r,
        &mut s,
        "assembly.render",
        json!({"view": "iso", "axes": false}),
    );
    assert_eq!(ok(&pic)["image"]["mime"], "image/png");
    assert_eq!(ok(&pic)["components_drawn"], json!(["plate:1", "block:1"]));
    let one = run(
        &r,
        &mut s,
        "assembly.render",
        json!({"bodies": ["block:1"]}),
    );
    assert_eq!(ok(&one)["components_drawn"], json!(["block:1"]));
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.render",
            json!({"bodies": ["nope"]})
        )),
        "unknown_body"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.render",
            json!({"label_faces": {}})
        )),
        "invalid_input"
    );
    // save, and open in a new session
    ok(&run(&r, &mut s, "document.save", json!({"path": "pair"})));
    assert!(dir.join("pair.sforge").exists());
    let mut t = Session::new();
    t.project_dir = Some(dir.clone());
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "pair.sforge"}),
    ));
    let info = run(&r, &mut t, "assembly.info", json!({}));
    assert_eq!(ok(&info)["report"]["ok"], true, "{info}");
    assert!(near(placed_z(ok(&info), "block:1").0, 12.0), "{info}");
    assert_eq!(
        ok(&info)["constraints"][0]["does"],
        "Faces turned towards each other."
    );
}

#[test]
fn a_grounded_component_remembers_where_it_was_put() {
    let (r, mut s, _) = project("pose");
    two(&r, &mut s);
    // the first component was grounded where it stood: the origin
    let i = run(&r, &mut s, "assembly.info", json!({}));
    assert_eq!(
        ok(&i)["occurrences"][0]["grounded_at"]["position"],
        json!([0.0, 0.0, 0.0])
    );
    // the second is free and has no pose to return to until it is grounded
    assert!(ok(&i)["occurrences"][1].get("grounded_at").is_none());
    let g = run(&r, &mut s, "assembly.ground", json!({"occurrence": 2}));
    assert_eq!(
        ok(&g)["occurrences"][1]["grounded_at"]["position"],
        json!([40.0, 30.0, 90.0])
    );
    // put somewhere else by hand, that is where it belongs now
    let m = run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": 2, "position": [1, 2, 3]}),
    );
    assert_eq!(
        ok(&m)["occurrences"][1]["grounded_at"]["position"],
        json!([1.0, 2.0, 3.0])
    );
    // freed and grounded again it keeps the first place it was grounded at, not the new one
    ok(&run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"occurrence": 2, "grounded": false}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": 2, "position": [7, 8, 9]}),
    ));
    let again = run(&r, &mut s, "assembly.ground", json!({"occurrence": 2}));
    assert_eq!(
        ok(&again)["occurrences"][1]["grounded_at"]["position"],
        json!([1.0, 2.0, 3.0])
    );
}

#[test]
fn constraints_are_numbered_by_their_kind_and_named_once() {
    let (r, mut s, _) = project("names");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [60, 60, 60]}),
    ));
    let pair = |b: &str, kind: &str, face_b: Value, name: Option<&str>| {
        let mut v = json!({"kind": kind, "a": {"occurrence": "plate:1", "face": top()}, "b": {"occurrence": b, "face": face_b}});
        if let Some(n) = name {
            v["name"] = json!(n);
        }
        v
    };
    assert_eq!(
        ok(&run(
            &r,
            &mut s,
            "assembly.constrain",
            pair("block:1", "mate", bottom(), None)
        ))["name"],
        "Mate:1"
    );
    assert_eq!(
        ok(&run(
            &r,
            &mut s,
            "assembly.constrain",
            pair("block:2", "mate", bottom(), None)
        ))["name"],
        "Mate:2"
    );
    assert_eq!(
        ok(&run(
            &r,
            &mut s,
            "assembly.constrain",
            pair("block:2", "flush", top(), None)
        ))["name"],
        "Flush:1"
    );
    let named = run(
        &r,
        &mut s,
        "assembly.constrain",
        pair("block:1", "mate", bottom(), Some("Seat")),
    );
    assert_eq!(ok(&named)["name"], "Seat");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "assembly.constrain",
            pair("block:1", "mate", bottom(), Some("Seat"))
        )),
        "name_taken"
    );
}

#[test]
fn a_hidden_component_is_not_checked_for_overlap_and_an_empty_assembly_cannot_be_drawn() {
    let (r, mut s, _) = project("hidden");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [5, 5, 5]}),
    ));
    assert_eq!(
        ok(&run(&r, &mut s, "assembly.interference", json!({})))["overlaps"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "block:2", "visible": false}),
    ));
    assert_eq!(
        ok(&run(&r, &mut s, "assembly.interference", json!({})))["overlaps"],
        json!([])
    );
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    assert_eq!(
        code(&run(&r, &mut s, "assembly.render", json!({}))),
        "nothing_to_draw"
    );
    assert_eq!(
        code(&run(&r, &mut s, "assembly.measure", json!({}))),
        "nothing_to_measure"
    );
}

#[test]
fn flip_turns_an_insert_the_other_way_round() {
    let (r, mut s, _) = project("flip");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "holed.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [50, 3, 60]}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "insert",
               "a": {"occurrence": 1, "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": 2, "face": {"where": {"type": "cylinder"}}}}),
    );
    // the two axes point the same way in their own parts, so the pin has to be turned over
    let angle = |v: &Value| {
        ok(v)["occurrences"][1]["placement"]["rotation"]["angle_deg"]
            .as_f64()
            .unwrap()
    };
    assert!(near(angle(&v), 180.0), "{}", angle(&v));
    let w = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Insert:1", "flip": true}),
    );
    assert!(angle(&w).abs() < 1e-3, "{}", angle(&w));
}

#[test]
fn an_offset_can_be_a_parameter_of_the_assembly() {
    let (r, mut s, _) = project("param");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "gap", "expression": "2"}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "offset": "gap * 2", "a": {"occurrence": 1, "face": top()}, "b": {"occurrence": 2, "face": bottom()}}),
    );
    assert!(near(placed_z(ok(&v), "block:1").0, 14.0), "{v}");
    // changing the parameter moves the block on the next rebuild
    let p = run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "gap", "expression": "5"}),
    );
    assert_eq!(ok(&p)["parameters"][0]["value"], 5.0);
    let i = run(&r, &mut s, "assembly.info", json!({}));
    assert!(near(placed_z(ok(&i), "block:1").0, 20.0), "{i}");
    // and a name nothing knows counts as nothing, as the old program had it
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Mate:1", "offset": "nowhere"}),
    ));
    let i = run(&r, &mut s, "assembly.info", json!({}));
    assert!(near(placed_z(ok(&i), "block:1").0, 10.0), "{i}");
    // a drawing has none
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": "1"}),
    ));
}

#[test]
fn saved_in_another_folder_it_still_finds_its_parts() {
    let (r, mut s, dir) = project("rebase");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "offset": 2, "a": {"occurrence": 1, "face": top()}, "b": {"occurrence": 2, "face": bottom()}}),
    ));
    std::fs::create_dir_all(dir.join("deep/er")).unwrap();
    let saved = run(&r, &mut s, "document.save", json!({"path": "deep/er/pair"}));
    assert_eq!(
        ok(&saved)["path"],
        dir.join("deep/er/pair.sforge").display().to_string()
    );
    // the parts are two folders up
    let i = run(&r, &mut s, "assembly.info", json!({}));
    assert_eq!(
        ok(&i)["occurrences"][0]["file"],
        "../../plate.sforge",
        "{i}"
    );
    assert_eq!(ok(&i)["report"]["ok"], true, "{i}");
    // and the same again from a fresh session, and saved back up where it came from
    let mut t = Session::new();
    t.project_dir = Some(dir.clone());
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "deep/er/pair.sforge"}),
    ));
    assert!(near(
        placed_z(ok(&run(&r, &mut t, "assembly.info", json!({}))), "block:1").0,
        12.0
    ));
    ok(&run(&r, &mut t, "document.save", json!({"path": "back"})));
    let i = run(&r, &mut t, "assembly.info", json!({}));
    assert_eq!(ok(&i)["occurrences"][0]["file"], "plate.sforge");
    assert_eq!(ok(&i)["report"]["ok"], true);
    // the file's own list of what it needs follows
    let doc = sf_io::sforge::read(&dir.join("back.sforge"), None).unwrap();
    assert_eq!(doc.references[0]["path"], "plate.sforge");
    assert_eq!(doc.references[1]["name"], "block.sforge");
}

#[test]
fn a_part_edited_on_disk_shows_in_the_next_reading_without_any_change_to_the_assembly() {
    let (r, mut s, dir) = project("stale");
    two(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": {"occurrence": 1, "face": top()}, "b": {"occurrence": 2, "face": bottom()}}),
    ));
    let i = run(&r, &mut s, "assembly.info", json!({}));
    assert!(near(placed_z(ok(&i), "block:1").1, 20.0));
    // the block is made taller and saved by another session
    let mut other = Session::new();
    other.project_dir = Some(dir.clone());
    ok(&run(
        &r,
        &mut other,
        "document.open",
        json!({"path": "block.sforge"}),
    ));
    ok(&run(
        &r,
        &mut other,
        "feature.update",
        json!({"feature": 1, "set": {"c": 30}}),
    ));
    ok(&run(
        &r,
        &mut other,
        "document.save",
        json!({"overwrite": true}),
    ));
    let file = std::fs::File::options()
        .write(true)
        .open(dir.join("block.sforge"))
        .unwrap();
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
        .unwrap();
    // the same document, the same generation: the picture of it is built afresh
    let i = run(&r, &mut s, "assembly.info", json!({}));
    assert!(near(placed_z(ok(&i), "block:1").1, 40.0), "{i}");
}

#[test]
fn a_component_placed_without_a_position_goes_beside_the_others_not_on_them() {
    let (r, mut s, _) = project("beside");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "plate.sforge"}),
    ));
    // the plate is 20 wide: x 0..20
    let b = run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge"}),
    );
    let min_x = |v: &Value, i: usize| ok(v)["occurrences"][i]["bbox"]["min"][0].as_f64().unwrap();
    let max_x = |v: &Value, i: usize| ok(v)["occurrences"][i]["bbox"]["max"][0].as_f64().unwrap();
    // the gap is a tenth of the width, at least 10 mm: 10 mm for a block 10 wide
    assert!(near(min_x(&b, 1), max_x(&b, 0) + 10.0), "{b}");
    // a third one goes beside the second
    let c = run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge"}),
    );
    assert!(near(min_x(&c, 2), max_x(&c, 1) + 10.0), "{c}");
    // nothing overlaps
    let i = run(&r, &mut s, "assembly.interference", json!({}));
    assert_eq!(ok(&i)["overlaps"], json!([]));
    // a position the person gives is kept exactly
    let d = run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [1, 2, 3]}),
    );
    assert!(near(min_x(&d, 3), 1.0), "{d}");
}

#[test]
fn flip_on_a_mate_turns_the_block_over_so_its_faces_look_the_same_way() {
    let (r, mut s, _) = project("mate-flip");
    two(&r, &mut s);
    // the plate is 20 x 20 x 10 (top at z = 10), the block 10 cubed
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "offset": 2,
               "a": {"occurrence": "plate:1", "face": top()},
               "b": {"occurrence": "block:1", "face": bottom()}}),
    );
    let angle = |v: &Value| {
        ok(v)["occurrences"][1]["placement"]["rotation"]["angle_deg"]
            .as_f64()
            .unwrap()
    };
    let (lo, hi) = placed_z(ok(&v), "block:1");
    assert!(near(lo, 12.0) && near(hi, 22.0) && angle(&v).abs() < 1e-3);
    // flipped: the block's bottom face looks up like the plate's top, 2 above it, and the block
    // hangs below that plane, turned half a turn
    let w = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Mate:1", "flip": true}),
    );
    assert_eq!(ok(&w)["report"]["ok"], true, "{w}");
    let (lo, hi) = placed_z(ok(&w), "block:1");
    assert!(near(lo, 2.0) && near(hi, 12.0), "{lo} {hi}");
    assert!(near(angle(&w), 180.0), "{}", angle(&w));
    // and back
    let x = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Mate:1", "flip": false}),
    );
    let (lo, hi) = placed_z(ok(&x), "block:1");
    assert!(near(lo, 12.0) && near(hi, 22.0) && angle(&x).abs() < 1e-3);
    // a flush is the same pair of poses the other way round: flipped, it turns to face
    let y = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Mate:1", "kind": "flush", "flip": true}),
    );
    let (lo, hi) = placed_z(ok(&y), "block:1");
    assert!(
        near(lo, 12.0) && near(hi, 22.0) && angle(&y).abs() < 1e-3,
        "{lo} {hi}"
    );
}

#[test]
fn the_picture_takes_the_colours_of_the_window_view_when_a_window_shows_one() {
    let (r, mut s, _) = project("look");
    two(&r, &mut s);
    let alone = run(&r, &mut s, "assembly.render", json!({"axes": false}));
    assert_eq!(ok(&alone)["colours"], "the default");
    // a window writes the colours of its view into the session's look link
    s.ext::<sf_core::look::LookLink>().update(|l| {
        l.view = Some(sf_core::look::ViewPalette {
            top: [10, 20, 30],
            bottom: [40, 50, 60],
            edge: [200, 200, 200],
        });
    });
    let shown = run(&r, &mut s, "assembly.render", json!({"axes": false}));
    assert_eq!(ok(&shown)["colours"], "the window's look");
    assert_ne!(
        ok(&alone)["image"]["data_base64"],
        ok(&shown)["image"]["data_base64"]
    );
}
