#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Patterns, copies, mirrored copies and swapped files, driven as an agent drives them. Every
//! position is worked out here from the formula, not read from the code under test.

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
    let dir = std::env::temp_dir().join(format!("sf-asmpat-{}-{name}", std::process::id()));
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

fn make_part(r: &CommandRegistry, s: &mut Session, file: &str, primitive: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", primitive));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    ok(&run(r, s, "document.save", json!({"path": file})));
}

fn parts(r: &CommandRegistry, s: &mut Session) {
    make_part(r, s, "base", json!({"a": 100, "b": 100, "c": 5}), &[]);
    make_part(r, s, "block", json!({"a": 10, "b": 10, "c": 10}), &[]);
    make_part(r, s, "tall", json!({"a": 10, "b": 10, "c": 20}), &[]);
    make_part(
        r,
        s,
        "post",
        json!({"kind": "cylinder", "a": 3, "b": 10}),
        &[],
    );
    make_part(r, s, "ball", json!({"kind": "sphere", "a": 5}), &[]);
    // an L (in the x-z plane): its centre of mass is (11, 5, 11) and its volume 5000
    make_part(
        r,
        s,
        "ell",
        json!({"a": 30, "b": 10, "c": 10}),
        &[json!({"a": 10, "b": 10, "c": 30})],
    );
}

/// The base, grounded at the origin, and the named part free at `at`.
fn with(r: &CommandRegistry, s: &mut Session, file: &str, at: [f64; 3]) {
    parts(r, s);
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(r, s, "assembly.place", json!({"path": "base.sforge"})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": file, "position": at}),
    ));
}

fn occurrence<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap_or_else(|| panic!("no component {name} in {v}"))
}

fn position(o: &Value) -> [f64; 3] {
    [0, 1, 2].map(|k| o["placement"]["position"][k].as_f64().unwrap())
}

/// A point of the part, in the world, by Rodrigues' formula from the reported turn.
fn world_point(o: &Value, p: [f64; 3]) -> [f64; 3] {
    let axis = [0, 1, 2].map(|k| o["placement"]["rotation"]["axis"][k].as_f64().unwrap());
    let th = o["placement"]["rotation"]["angle_deg"]
        .as_f64()
        .unwrap()
        .to_radians();
    let (s, c) = th.sin_cos();
    let d = axis[0] * p[0] + axis[1] * p[1] + axis[2] * p[2];
    let cross = [
        axis[1] * p[2] - axis[2] * p[1],
        axis[2] * p[0] - axis[0] * p[2],
        axis[0] * p[1] - axis[1] * p[0],
    ];
    let pos = position(o);
    [0, 1, 2].map(|k| p[k] * c + cross[k] * s + axis[k] * d * (1.0 - c) + pos[k])
}

fn info(r: &CommandRegistry, s: &mut Session) -> Value {
    let v = run(r, s, "assembly.info", json!({}));
    ok(&v).clone()
}

fn count_components(v: &Value) -> usize {
    v["occurrences"].as_array().unwrap().len()
}

// ------------------------------------------------------------------ circular

#[test]
fn six_posts_stand_on_a_circle_sixty_degrees_apart() {
    let (r, mut s, _) = project("circle");
    with(&r, &mut s, "post.sforge", [40.0, 0.0, 5.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "post:1", "mode": "circular", "count": 6,
               "axis": {"point": [0, 0, 0], "direction": "z"}}),
    );
    assert_eq!(ok(&v)["instances"], 6, "{v}");
    assert_eq!(
        ok(&v)["copies"],
        json!(["post:2", "post:3", "post:4", "post:5", "post:6"])
    );
    let i = info(&r, &mut s);
    assert_eq!(count_components(&i), 7);
    for k in 0..6 {
        let name = format!("post:{}", k + 1);
        let o = occurrence(&i, &name);
        let a = (60.0 * k as f64).to_radians();
        let want = [40.0 * a.cos(), 40.0 * a.sin(), 5.0];
        let at = position(o);
        assert!(
            (0..3).all(|c| near(at[c], want[c])),
            "{name}: {at:?} wants {want:?}"
        );
        // the post turned with the circle: a point 3 mm out along its own x lands at radius
        // 43 on the same ray, which is only so if the copy was turned as well as moved
        let p = world_point(o, [3.0, 0.0, 0.0]);
        let want_p = [43.0 * a.cos(), 43.0 * a.sin(), 5.0];
        assert!((0..3).all(|c| near(p[c], want_p[c])), "{name}: {p:?}");
    }
    assert_eq!(
        ok(&run(&r, &mut s, "assembly.info", json!({})))["patterns"][0]["instances"],
        6
    );
}

#[test]
fn a_partial_circle_ends_on_its_last_angle() {
    let (r, mut s, _) = project("arc");
    with(&r, &mut s, "post.sforge", [30.0, 0.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "post:1", "mode": "circular", "count": 4, "total_angle_deg": 90,
               "axis": {"point": [0, 0, 0], "direction": [0, 0, 1]}}),
    ));
    let i = info(&r, &mut s);
    // four instances over 90 degrees: 0, 30, 60, 90
    for (k, deg) in [0.0_f64, 30.0, 60.0, 90.0].iter().enumerate() {
        let at = position(occurrence(&i, &format!("post:{}", k + 1)));
        let a = deg.to_radians();
        assert!(
            near(at[0], 30.0 * a.cos()) && near(at[1], 30.0 * a.sin()),
            "{k}: {at:?}"
        );
    }
}

#[test]
fn a_circle_about_an_axis_that_is_not_through_the_origin() {
    let (r, mut s, _) = project("offaxis");
    with(&r, &mut s, "post.sforge", [30.0, 20.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "post:1", "mode": "circular", "count": 4,
               "axis": {"point": [20, 20, 0], "direction": "z"}}),
    ));
    let i = info(&r, &mut s);
    // radius 10 about (20, 20): east, north, west, south
    let want = [[30.0, 20.0], [20.0, 30.0], [10.0, 20.0], [20.0, 10.0]];
    for (k, w) in want.iter().enumerate() {
        let at = position(occurrence(&i, &format!("post:{}", k + 1)));
        assert!(near(at[0], w[0]) && near(at[1], w[1]), "{k}: {at:?}");
    }
}

// ------------------------------------------------------------------ rectangular

#[test]
fn a_three_by_two_grid_has_six_in_the_places_the_spacing_gives() {
    let (r, mut s, _) = project("grid");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular",
               "count1": 3, "spacing1": 25, "direction1": "x",
               "count2": 2, "spacing2": 30, "direction2": [0, 1, 0]}),
    );
    assert_eq!(ok(&v)["instances"], 6, "{v}");
    let i = info(&r, &mut s);
    // the second direction is the slow one: block:2 and block:3 are the first row
    let order = [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)];
    for (k, (a, b)) in order.iter().enumerate() {
        let at = position(occurrence(&i, &format!("block:{}", k + 1)));
        let want = [10.0 + 25.0 * *a as f64, 10.0 + 30.0 * *b as f64, 5.0];
        assert!(
            (0..3).all(|c| near(at[c], want[c])),
            "{k}: {at:?} wants {want:?}"
        );
    }
}

#[test]
fn a_negative_direction_runs_the_other_way() {
    let (r, mut s, _) = project("neg");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 12,
               "direction1": "-y"}),
    ));
    let i = info(&r, &mut s);
    assert!(near(position(occurrence(&i, "block:3"))[1], 10.0 - 24.0));
    assert!(near(position(occurrence(&i, "block:3"))[0], 10.0));
}

#[test]
fn the_pattern_follows_its_source_and_its_parameters() {
    let (r, mut s, _) = project("follow");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 25,
               "direction1": "x", "name": "Row"}),
    ));
    // the source moves: so do the copies, by the same amount
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [50, 60, 5]}),
    ));
    let i = info(&r, &mut s);
    let at = position(occurrence(&i, "block:3"));
    assert!(near(at[0], 100.0) && near(at[1], 60.0), "{at:?}");
    // the spacing changes
    ok(&run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Row", "spacing1": 15}),
    ));
    let i = info(&r, &mut s);
    assert!(near(position(occurrence(&i, "block:3"))[0], 80.0));
    // a fourth instance appears, and a direction change turns the row
    ok(&run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Row", "count1": 4, "direction1": "y"}),
    ));
    let i = info(&r, &mut s);
    assert_eq!(count_components(&i), 5);
    let at = position(occurrence(&i, "block:4"));
    assert!(near(at[0], 50.0) && near(at[1], 60.0 + 45.0), "{at:?}");
    // and back down: the surplus copies are dropped from the end
    ok(&run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Row", "count1": 2}),
    ));
    let i = info(&r, &mut s);
    assert_eq!(count_components(&i), 3);
    assert!(
        i["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["name"] != "block:3")
    );
}

#[test]
fn a_suppressed_pattern_leaves_its_copies_out_and_brings_them_back() {
    let (r, mut s, _) = project("suppress");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 25}),
    ));
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    assert_eq!(ok(&b)["rows"][1]["quantity"], 3);
    let v = run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Pattern:1", "suppressed": true}),
    );
    assert_eq!(ok(&v)["suppressed"], true);
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    assert_eq!(ok(&b)["rows"][1]["quantity"], 1, "{b}");
    let v = run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Pattern:1", "suppressed": false}),
    );
    assert_eq!(ok(&v)["suppressed"], false);
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    assert_eq!(ok(&b)["rows"][1]["quantity"], 3, "{b}");
}

#[test]
fn removing_a_pattern_removes_the_copies_and_not_the_source() {
    let (r, mut s, _) = project("remove");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 4, "spacing1": 25}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.remove_pattern",
        json!({"pattern": "Pattern:1"}),
    );
    assert_eq!(
        ok(&v)["copies_removed"],
        json!(["block:2", "block:3", "block:4"])
    );
    let i = info(&r, &mut s);
    assert_eq!(count_components(&i), 2);
    assert_eq!(i["patterns"], json!([]));
    // the copies are gone from the saved model as well
    let m = &s.entry(None).unwrap().1.doc.model;
    assert!(m.get("patterns").is_none());
    assert_eq!(m["occurrences"].as_array().unwrap().len(), 2);
}

#[test]
fn removing_the_source_takes_its_pattern_and_copies_with_it() {
    let (r, mut s, _) = project("remove-source");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 25}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.remove",
        json!({"occurrence": "block:1"}),
    ));
    let i = info(&r, &mut s);
    assert_eq!(count_components(&i), 1);
    assert_eq!(i["patterns"], json!([]));
}

#[test]
fn a_pattern_is_undone_in_one_step_and_survives_saving() {
    let (r, mut s, dir) = project("undo-save");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "circular", "count": 5,
               "axis": {"point": [0, 0, 0], "direction": "z"}}),
    ));
    assert_eq!(count_components(&info(&r, &mut s)), 6);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let i = info(&r, &mut s);
    assert_eq!(count_components(&i), 2);
    assert_eq!(i["patterns"], json!([]));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(count_components(&info(&r, &mut s)), 6);
    // saved, opened in a new session, the pattern is still a pattern
    ok(&run(&r, &mut s, "document.save", json!({"path": "ring"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "ring.sforge"}),
    ));
    let i = info(&r, &mut t);
    assert_eq!(count_components(&i), 6);
    assert_eq!(i["patterns"][0]["mode"], "circular");
    assert_eq!(i["patterns"][0]["instances"], 5);
    // and it can still be edited there: the copies are re-placed
    ok(&run(
        &r,
        &mut t,
        "assembly.update_pattern",
        json!({"pattern": "Pattern:1", "count": 3}),
    ));
    let i = info(&r, &mut t);
    assert_eq!(count_components(&i), 4);
    // 3 instances over a full circle: 120 degrees, from (10, 10): the radius is 10 sqrt 2
    let radius = 200.0_f64.sqrt();
    let start = 45.0_f64;
    let at = position(occurrence(&i, "block:2"));
    let a = (start + 120.0).to_radians();
    assert!(
        near(at[0], radius * a.cos()) && near(at[1], radius * a.sin()),
        "{at:?}"
    );
}

// ------------------------------------------------------------------ what is refused

#[test]
fn bad_patterns_are_refused_with_the_reason() {
    let (r, mut s, _) = project("refuse");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    fn bad_with(r: &CommandRegistry, s: &mut Session, args: Value) -> (String, String) {
        let v = run(r, s, "assembly.pattern", args);
        (
            code(&v).to_owned(),
            v["error"]["message"].as_str().unwrap().to_owned(),
        )
    }
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 0}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("spacing1"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "rectangular", "count1": 1}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("no copies"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "circular", "count": 1,
                            "axis": {"point": [0, 0, 0], "direction": "z"}}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("at least 2"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "circular", "count": 3}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("axis"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "rectangular", "count1": 2,
                            "spacing1": 5, "direction1": "up"}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("not an axis"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "rectangular", "count1": 2,
                            "spacing1": 5, "count": 3}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("circular"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "rectangular", "count1": 20,
                            "spacing1": 5, "count2": 30, "spacing2": 5}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("500"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "rectangular", "count1": 2,
                            "spacing1": 5, "count2": 2, "spacing2": 5, "direction2": "x"}),
    );
    assert_eq!(c, "invalid_input");
    assert!(m.contains("same way"), "{m}");
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "nobody", "mode": "rectangular", "count1": 2, "spacing1": 5}),
    );
    assert_eq!(c, "unknown_occurrence");
    assert!(m.contains("nobody"), "{m}");
    // a second pattern on the same source, and a copy treated as if it were free
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 2, "spacing1": 25}),
    ));
    let (c, m) = bad_with(
        &r,
        &mut s,
        json!({"component": "block:1", "mode": "rectangular", "count1": 2, "spacing1": 5}),
    );
    assert_eq!(c, "already_patterned");
    assert!(m.contains("Pattern:1"), "{m}");
    let v = run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:2", "position": [0, 0, 0]}),
    );
    assert_eq!(code(&v), "pattern_copy");
    assert!(v["error"]["message"].as_str().unwrap().contains("block:2"));
    let v = run(
        &r,
        &mut s,
        "assembly.remove",
        json!({"occurrence": "block:2"}),
    );
    assert_eq!(code(&v), "pattern_copy");
    let v = run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"occurrence": "block:2"}),
    );
    assert_eq!(code(&v), "pattern_copy");
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "a": {"occurrence": "base:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "block:2", "face": {"where": {"facing": "bottom"}}}}),
    );
    assert_eq!(code(&v), "pattern_copy");
    let v = run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Pattern:1"}),
    );
    assert_eq!(code(&v), "invalid_input");
    let v = run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Nope", "count1": 3}),
    );
    assert_eq!(code(&v), "unknown_pattern");
    // switching to circular without an axis
    let v = run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Pattern:1", "mode": "circular", "count": 3}),
    );
    assert_eq!(code(&v), "invalid_input");
}

// ------------------------------------------------------------------ the parts list and interference

#[test]
fn a_part_patterned_to_seven_is_seven_in_the_parts_list() {
    let (r, mut s, _) = project("bom");
    with(&r, &mut s, "post.sforge", [40.0, 0.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "post:1", "mode": "circular", "count": 7,
               "axis": {"point": [0, 0, 0], "direction": "z"}}),
    ));
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    let rows = ok(&b)["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "one line per file: {b}");
    assert_eq!(rows[0]["quantity"], 1);
    assert_eq!(rows[1]["quantity"], 7);
    assert_eq!(rows[1]["occurrences"].as_array().unwrap().len(), 7);
}

#[test]
fn interference_sees_every_copy_of_a_pattern() {
    let (r, mut s, _) = project("overlap");
    // cubes 10 wide, 6 apart: each touches the next two ... only the neighbours overlap
    with(&r, &mut s, "block.sforge", [0.0, 0.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 6}),
    ));
    let v = run(&r, &mut s, "assembly.interference", json!({}));
    let o = ok(&v);
    assert_eq!(o["checked"], 4);
    let overlaps = o["overlaps"].as_array().unwrap();
    // neighbours share 4 x 10 x 10; the first and the third (12 apart) share nothing
    assert_eq!(overlaps.len(), 2, "{v}");
    for ov in overlaps {
        assert!(near(ov["volume"].as_f64().unwrap(), 400.0), "{ov}");
    }
    let names: Vec<(String, String)> = overlaps
        .iter()
        .map(|ov| {
            (
                ov["a"].as_str().unwrap().into(),
                ov["b"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert!(names.contains(&("block:1".into(), "block:2".into())));
    assert!(names.contains(&("block:2".into(), "block:3".into())));
    // spread apart, nothing overlaps
    ok(&run(
        &r,
        &mut s,
        "assembly.update_pattern",
        json!({"pattern": "Pattern:1", "spacing1": 10.5}),
    ));
    let v = run(&r, &mut s, "assembly.interference", json!({}));
    assert_eq!(ok(&v)["overlaps"], json!([]), "{v}");
}

// ------------------------------------------------------------------ plain copies

#[test]
fn copies_are_shifted_by_the_offset_one_step_each() {
    let (r, mut s, _) = project("copy");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.copy_component",
        json!({"component": "block:1", "offset": [0, 20, 0], "count": 3}),
    );
    assert_eq!(
        ok(&v)["copies"],
        json!(["block:2", "block:3", "block:4"]),
        "{v}"
    );
    let i = info(&r, &mut s);
    for k in 1..=3 {
        let at = position(occurrence(&i, &format!("block:{}", k + 1)));
        assert!(near(at[0], 10.0) && near(at[1], 10.0 + 20.0 * k as f64) && near(at[2], 5.0));
    }
    // copies are not remembered: they are ordinary components that can be moved
    assert_eq!(i["patterns"], json!([]));
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:2", "position": [0, 0, 50]}),
    ));
    let i = info(&r, &mut s);
    assert!(near(position(occurrence(&i, "block:2"))[2], 50.0));
}

#[test]
fn a_copy_by_turn_goes_about_the_point_given() {
    let (r, mut s, _) = project("copyturn");
    with(&r, &mut s, "block.sforge", [30.0, 0.0, 5.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.copy_component",
        json!({"component": "block:1",
               "transform": {"rotate": {"axis": [0, 0, 1], "angle_deg": 90}, "about": [0, 0, 0]},
               "count": 2}),
    );
    assert_eq!(ok(&v)["copies"].as_array().unwrap().len(), 2);
    let i = info(&r, &mut s);
    let one = position(occurrence(&i, "block:2"));
    let two = position(occurrence(&i, "block:3"));
    assert!(near(one[0], 0.0) && near(one[1], 30.0), "{one:?}");
    assert!(near(two[0], -30.0) && near(two[1], 0.0), "{two:?}");
    // the part turned with it: its own x axis now points along y
    let p = world_point(occurrence(&i, "block:2"), [1.0, 0.0, 0.0]);
    assert!(near(p[0], 0.0) && near(p[1], 31.0), "{p:?}");
}

#[test]
fn bad_copies_are_refused() {
    let (r, mut s, _) = project("copy-bad");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    for args in [
        json!({"component": "block:1"}),
        json!({"component": "block:1", "offset": [1, 0, 0], "transform": {"translate": [1, 0, 0]}}),
        json!({"component": "block:1", "offset": [0, 0, 0]}),
        json!({"component": "block:1", "offset": [1, 0, 0], "count": 0}),
        json!({"component": "block:1", "transform": {}}),
    ] {
        let v = run(&r, &mut s, "assembly.copy_component", args.clone());
        assert_eq!(code(&v), "invalid_input", "{args}: {v}");
    }
    assert_eq!(count_components(&info(&r, &mut s)), 2);
}

// ------------------------------------------------------------------ mirrors

fn only_component_measure(r: &CommandRegistry, s: &mut Session) -> Value {
    let v = run(r, s, "assembly.measure", json!({}));
    ok(&v).clone()
}

#[test]
fn a_mirrored_copy_is_the_mirror_image_with_the_same_volume() {
    let (r, mut s, _) = project("mirror");
    // the L stands at (20, 0, 0), turned a quarter about z: its local centre (11, 5, 11)
    // goes to (-5 + 20, 11, 11) = (15, 11, 11)
    with(&r, &mut s, "ell.sforge", [20.0, 0.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "ell:1", "rotate": {"axis": [0, 0, 1], "angle_deg": 90}}),
    ));
    // hide the base so the whole shape is the L alone, then the copy alone
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "base:1", "visible": false}),
    ));
    let m = only_component_measure(&r, &mut s);
    assert!(near(m["volume"].as_f64().unwrap(), 5000.0));
    let c = m["centre_of_mass"].as_array().unwrap();
    assert!(near(c[0].as_f64().unwrap(), 15.0) && near(c[1].as_f64().unwrap(), 11.0));
    let v = run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["ell:1"], "plane": "YZ"}),
    );
    assert_eq!(ok(&v)["mirrored"][0]["mirror"], "ell:2", "{v}");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "ell:1", "visible": false}),
    ));
    let m = only_component_measure(&r, &mut s);
    // a mirror image has the same volume, and its centre is the original's reflected in x = 0
    assert!(near(m["volume"].as_f64().unwrap(), 5000.0), "{m}");
    let c: Vec<f64> = m["centre_of_mass"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(
        near(c[0], -15.0) && near(c[1], 11.0) && near(c[2], 11.0),
        "{c:?}"
    );
    // the box: the original spans x 10..20, y 0..30, z 0..30; the mirror, x -20..-10
    let b = &m["bbox"];
    assert!(
        near(b["min"][0].as_f64().unwrap(), -20.0) && near(b["max"][0].as_f64().unwrap(), -10.0),
        "{b}"
    );
    assert!(near(b["min"][1].as_f64().unwrap(), 0.0) && near(b["max"][1].as_f64().unwrap(), 30.0));
    assert!(near(b["min"][2].as_f64().unwrap(), 0.0) && near(b["max"][2].as_f64().unwrap(), 30.0));
    // the info says the copy is mirrored, and the original is not
    let i = info(&r, &mut s);
    assert_eq!(occurrence(&i, "ell:2")["mirrored"], true);
    assert!(occurrence(&i, "ell:1").get("mirrored").is_none());
}

#[test]
fn mirroring_in_the_other_planes_and_with_an_offset() {
    let (r, mut s, _) = project("mirror-planes");
    with(&r, &mut s, "ell.sforge", [20.0, 0.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "ell:1", "rotate": {"axis": [0, 0, 1], "angle_deg": 90}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "base:1", "visible": false}),
    ));
    // XY at z = 5: z -> 10 - z; XZ at y = -4: y -> -8 - y
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": [2], "plane": "XY", "offset": 5}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": [2], "plane": "XZ", "offset": -4}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "ell:1", "visible": false}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "ell:2", "visible": false}),
    ));
    let m = only_component_measure(&r, &mut s);
    assert!(near(m["volume"].as_f64().unwrap(), 5000.0));
    let c: Vec<f64> = m["centre_of_mass"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(
        near(c[0], 15.0) && near(c[1], -8.0 - 11.0) && near(c[2], 11.0),
        "{c:?}"
    );
    // the other one, mirrored in z at 5
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "ell:3", "visible": false}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "ell:2", "visible": true}),
    ));
    let m = only_component_measure(&r, &mut s);
    let c: Vec<f64> = m["centre_of_mass"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(
        near(c[0], 15.0) && near(c[1], 11.0) && near(c[2], 10.0 - 11.0),
        "{c:?}"
    );
}

#[test]
fn a_mirror_of_a_mirror_is_the_original_again() {
    let (r, mut s, _) = project("mirror-twice");
    with(&r, &mut s, "ell.sforge", [20.0, 5.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "ell:1", "rotate": {"axis": [1, 1, 0], "angle_deg": 90}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "base:1", "visible": false}),
    ));
    let before = only_component_measure(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["ell:1"], "plane": "YZ", "offset": 7}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["ell:2"], "plane": "YZ", "offset": 7}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "ell:1", "visible": false}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "ell:2", "visible": false}),
    ));
    let after = only_component_measure(&r, &mut s);
    assert!(near(after["volume"].as_f64().unwrap(), 5000.0));
    for k in 0..3 {
        assert!(
            near(
                after["centre_of_mass"][k].as_f64().unwrap(),
                before["centre_of_mass"][k].as_f64().unwrap()
            ),
            "{before} vs {after}"
        );
        assert!(near(
            after["bbox"]["min"][k].as_f64().unwrap(),
            before["bbox"]["min"][k].as_f64().unwrap()
        ));
        assert!(near(
            after["bbox"]["max"][k].as_f64().unwrap(),
            before["bbox"]["max"][k].as_f64().unwrap()
        ));
    }
    let i = info(&r, &mut s);
    assert!(occurrence(&i, "ell:3").get("mirrored").is_none());
}

#[test]
fn interference_and_the_parts_list_honour_a_mirrored_copy() {
    let (r, mut s, _) = project("mirror-bom");
    with(&r, &mut s, "ell.sforge", [20.0, 0.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "ell:1", "rotate": {"axis": [0, 0, 1], "angle_deg": 90}}),
    ));
    // the L now lies in y 0..30, z 0..30, x 10..20 (a prism along x, with its corner at the
    // origin of y and z); mirrored in z = 15 it overlaps the original only in the
    // column y 0..10, z 0..30: 10 x 30 x 10 = 3000
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "base:1", "suppressed": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["ell:1"], "plane": "XY", "offset": 15}),
    ));
    let v = run(&r, &mut s, "assembly.interference", json!({}));
    let o = ok(&v)["overlaps"].as_array().unwrap();
    assert_eq!(o.len(), 1, "{v}");
    assert!(near(o[0]["volume"].as_f64().unwrap(), 3000.0), "{v}");
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    assert_eq!(ok(&b)["rows"].as_array().unwrap().len(), 1);
    assert_eq!(ok(&b)["rows"][0]["quantity"], 2);
    // the bodies a viewport is fed from are the mirrored ones
    let bodies = sf_assembly::commands::placed_bodies(&mut s, None).unwrap();
    assert_eq!(bodies.len(), 2);
    let bb = bodies[1].1.bounding_box().unwrap().unwrap();
    assert!(near(bb.min[2], 0.0) && near(bb.max[2], 30.0), "{bb:?}");
}

#[test]
fn a_mirrored_copy_can_be_held_by_constraints_on_its_own_faces() {
    let (r, mut s, _) = project("mirror-mate");
    // a block at z 5..15 and its mirror in the plane z = 0 (grounded, at z -15..-5): the
    // face that was its top faces down now, so a tall part mated to it by its own top face
    // hangs below it
    with(&r, &mut s, "block.sforge", [60.0, 0.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["block:1"], "plane": "XY"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"occurrence": "block:2"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "tall.sforge", "position": [60, 0, 80]}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate",
               "a": {"occurrence": "block:2", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "tall:1", "face": {"where": {"facing": "top"}}}}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    let t = occurrence(ok(&v), "tall:1");
    assert!(near(t["bbox"]["max"][2].as_f64().unwrap(), -15.0), "{t}");
    assert!(near(t["bbox"]["min"][2].as_f64().unwrap(), -35.0), "{t}");
    // and not turned over by a wrong idea of which way the mirrored face looks: the tall
    // part's own top is still the end that touches
    assert!(
        near(
            t["placement"]["rotation"]["angle_deg"].as_f64().unwrap(),
            0.0
        ),
        "{t}"
    );
}

#[test]
fn mirror_refusals_name_the_problem() {
    let (r, mut s, _) = project("mirror-bad");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": [], "plane": "XY"}),
    );
    assert_eq!(code(&v), "invalid_input");
    let v = run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["ghost"], "plane": "XY"}),
    );
    assert_eq!(code(&v), "unknown_occurrence");
    assert!(v["error"]["message"].as_str().unwrap().contains("ghost"));
    let v = run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": [2], "plane": "AB"}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert_eq!(count_components(&info(&r, &mut s)), 2);
}

#[test]
fn a_mirrored_copy_survives_saving_and_undo() {
    let (r, mut s, dir) = project("mirror-save");
    with(&r, &mut s, "ell.sforge", [20.0, 0.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["ell:1"], "plane": "YZ"}),
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(count_components(&info(&r, &mut s)), 2);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    ok(&run(&r, &mut s, "document.save", json!({"path": "pair"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "pair.sforge"}),
    ));
    let i = info(&r, &mut t);
    assert_eq!(occurrence(&i, "ell:2")["mirrored"], true);
    assert_eq!(
        occurrence(&i, "ell:2")["reflect"],
        json!([true, false, false])
    );
}

// ------------------------------------------------------------------ replacing

fn on_top(r: &CommandRegistry, s: &mut Session) {
    parts(r, s);
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(r, s, "assembly.place", json!({"path": "base.sforge"})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [10, 10, 50]}),
    ));
    let v = run(
        r,
        s,
        "assembly.constrain",
        json!({"kind": "mate",
               "a": {"occurrence": "base:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "block:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
}

#[test]
fn replacing_a_part_keeps_the_constraints_whose_faces_exist() {
    let (r, mut s, _) = project("replace");
    on_top(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": "block:1", "path": "tall.sforge"}),
    );
    assert_eq!(ok(&v)["broken"], json!([]), "{v}");
    let o = occurrence(ok(&v), "block:1");
    assert_eq!(o["file"], "tall.sforge");
    // the bottom is still mated to the base's top (z = 5), and the part is now 20 tall
    assert!(near(o["bbox"]["min"][2].as_f64().unwrap(), 5.0), "{o}");
    assert!(near(o["bbox"]["max"][2].as_f64().unwrap(), 25.0), "{o}");
    let i = info(&r, &mut s);
    assert_eq!(i["constraints"][0]["suppressed"], false);
    assert!(i["constraints"][0].get("error").is_none());
    // the occurrence keeps its name, and the parts list now counts the new file
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    assert!(
        ok(&b)["rows"][1]["path"]
            .as_str()
            .unwrap()
            .ends_with("tall.sforge")
    );
}

#[test]
fn a_constraint_whose_face_is_not_in_the_new_part_is_reported_broken() {
    let (r, mut s, _) = project("replace-broken");
    on_top(&r, &mut s);
    // a sphere has one face: the block's bottom face (a plane) has nothing to be found as
    let out = run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": "block:1", "path": "ball.sforge"}),
    );
    let o = ok(&out);
    let broken = o["broken"].as_array().unwrap();
    assert_eq!(broken.len(), 1, "{out}");
    let text = broken[0].as_str().unwrap();
    assert!(text.contains("Mate:1"), "{text}");
    assert!(text.contains("block:1"), "{text}");
    assert!(
        out["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("Mate:1")),
        "{out}"
    );
    // it is kept, suppressed, so it can be picked again
    let i = info(&r, &mut s);
    assert_eq!(i["constraints"][0]["suppressed"], true);
}

#[test]
fn replacing_without_keeping_constraints_drops_them() {
    let (r, mut s, _) = project("replace-drop");
    on_top(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": 2, "path": "tall.sforge", "keep_constraints": false}),
    ));
    assert_eq!(info(&r, &mut s)["constraints"], json!([]));
}

#[test]
fn replace_all_swaps_every_component_placed_from_one_file() {
    let (r, mut s, _) = project("replace-all");
    on_top(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 30}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "name": "extra", "position": [0, 80, 0]}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.replace_all",
        json!({"from_path": "block.sforge", "to_path": "tall.sforge"}),
    );
    let replaced = ok(&v)["replaced"].as_array().unwrap();
    assert_eq!(replaced.len(), 4, "{v}");
    let b = run(&r, &mut s, "assembly.bom", json!({}));
    let rows = ok(&b)["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{b}");
    assert_eq!(rows[1]["quantity"], 4);
    let v = run(
        &r,
        &mut s,
        "assembly.replace_all",
        json!({"from_path": "block.sforge", "to_path": "tall.sforge"}),
    );
    assert_eq!(code(&v), "unknown_component_file");
}

#[test]
fn replacing_the_source_of_a_pattern_replaces_the_copies_and_a_copy_cannot_be_replaced() {
    let (r, mut s, _) = project("replace-pattern");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 30}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": "block:2", "path": "tall.sforge"}),
    );
    assert_eq!(code(&v), "pattern_copy");
    ok(&run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": "block:1", "path": "tall.sforge"}),
    ));
    let i = info(&r, &mut s);
    for n in ["block:1", "block:2", "block:3"] {
        assert_eq!(occurrence(&i, n)["file"], "tall.sforge");
        let bb = &occurrence(&i, n)["bbox"];
        assert!(near(
            bb["max"][2].as_f64().unwrap() - bb["min"][2].as_f64().unwrap(),
            20.0
        ));
    }
}

#[test]
fn replace_refusals_name_the_file_and_the_component() {
    let (r, mut s, _) = project("replace-bad");
    on_top(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": "block:1", "path": "missing.sforge"}),
    );
    assert_eq!(code(&v), "file_not_found");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("missing.sforge")
    );
    let v = run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": "zzz", "path": "tall.sforge"}),
    );
    assert_eq!(code(&v), "unknown_occurrence");
}

#[test]
fn a_pattern_of_a_mirrored_component_is_mirrored_too() {
    let (r, mut s, _) = project("mirror-pattern");
    // the L at (20, 0, 0), turned a quarter about z; its mirror in x = 0 is patterned along y
    with(&r, &mut s, "ell.sforge", [20.0, 0.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "ell:1", "rotate": {"axis": [0, 0, 1], "angle_deg": 90}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.mirror_components",
        json!({"components": ["ell:1"], "plane": "YZ"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "ell:2", "mode": "rectangular", "count1": 2, "spacing1": 100,
               "direction1": "y"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "base:1", "visible": false}),
    ));
    for hidden in ["ell:1", "ell:2"] {
        ok(&run(
            &r,
            &mut s,
            "assembly.set_component",
            json!({"occurrence": hidden, "visible": false}),
        ));
    }
    let m = only_component_measure(&r, &mut s);
    // the copy is the mirror image, 100 along y: centre (-15, 111, 11)
    assert!(near(m["volume"].as_f64().unwrap(), 5000.0), "{m}");
    let c: Vec<f64> = m["centre_of_mass"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(
        near(c[0], -15.0) && near(c[1], 111.0) && near(c[2], 11.0),
        "{c:?}"
    );
    let i = info(&r, &mut s);
    assert_eq!(occurrence(&i, "ell:3")["mirrored"], true);
}

#[test]
fn a_constraint_whose_face_is_another_kind_of_piece_in_the_new_part_is_reported_broken() {
    let (r, mut s, _) = project("replace-kind");
    parts(&r, &mut s);
    make_part(
        &r,
        &mut s,
        "holed",
        json!({"a": 20, "b": 20, "c": 10}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 30, "operation": "cut", "origin": [10, 10, -10]}),
        ],
    );
    make_part(
        &r,
        &mut s,
        "pin",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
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
    // the block has faces too, but none of them is round: whatever stands at the pin's
    // face number is a flat face
    let v = run(
        &r,
        &mut s,
        "assembly.replace_component",
        json!({"component": "pin:1", "path": "block.sforge"}),
    );
    let broken = ok(&v)["broken"].as_array().unwrap();
    assert_eq!(broken.len(), 1, "{v}");
    let text = broken[0].as_str().unwrap();
    assert!(
        text.contains("Insert:1") && text.contains("pin:1"),
        "{text}"
    );
    assert!(text.contains("another kind"), "{text}");
    assert_eq!(info(&r, &mut s)["constraints"][0]["suppressed"], true);
}

#[test]
fn copies_follow_the_flips_of_their_source_even_when_the_file_is_edited_by_hand() {
    let (r, mut s, _) = project("reflect-follow");
    with(&r, &mut s, "block.sforge", [10.0, 10.0, 5.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.pattern",
        json!({"component": "block:1", "mode": "rectangular", "count1": 3, "spacing1": 25}),
    ));
    // another program version (or a hand) flips the source in the file
    s.document_mut(None).unwrap().model["occurrences"][1]["reflect"] = json!([true, false, false]);
    let i = info(&r, &mut s);
    assert_eq!(
        occurrence(&i, "block:1")["reflect"],
        json!([true, false, false])
    );
    assert_eq!(
        occurrence(&i, "block:2")["reflect"],
        json!([true, false, false])
    );
    assert_eq!(
        occurrence(&i, "block:3")["reflect"],
        json!([true, false, false])
    );
    // a flip along one axis is a mirror image
    assert_eq!(occurrence(&i, "block:3")["mirrored"], true);
}
