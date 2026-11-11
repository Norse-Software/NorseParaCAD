#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Exploded views driven as an agent drives them: parts made and saved, placed, steps added,
//! positions read at several moments, and the assembled state checked to be untouched.

use std::f64::consts::FRAC_PI_2;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn near3(a: &Value, b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i].as_f64().unwrap(), b[i]))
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
    let dir = std::env::temp_dir().join(format!("sf-explode-{}-{name}", std::process::id()));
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

fn make_part(r: &CommandRegistry, s: &mut Session, file: &str, primitive: Value) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", primitive));
    ok(&run(r, s, "document.save", json!({"path": file})));
}

/// A plate (grounded, at the origin), a block at (40, 30, 90) and a pin at (-30, 0, 0).
fn fixture(r: &CommandRegistry, s: &mut Session) {
    make_part(r, s, "plate", json!({"a": 20, "b": 20, "c": 10}));
    make_part(r, s, "block", json!({"a": 10, "b": 10, "c": 10}));
    make_part(r, s, "pin", json!({"kind": "cylinder", "a": 4, "b": 40}));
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
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [-30, 0, 0]}),
    ));
}

fn new_view(r: &CommandRegistry, s: &mut Session, name: &str) -> i64 {
    let v = run(r, s, "explode.new", json!({"name": name}));
    ok(&v)["explosion"].as_i64().unwrap()
}

fn at(r: &CommandRegistry, s: &mut Session, view: i64, t: f64) -> Value {
    let v = run(
        r,
        s,
        "explode.positions",
        json!({"explosion": view, "t": t}),
    );
    ok(&v).clone()
}

fn comp<'a>(p: &'a Value, name: &str) -> &'a Value {
    p["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap()
}

fn info(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "assembly.info", json!({}))).clone()
}

#[test]
fn at_zero_everything_is_assembled_and_at_one_each_step_has_been_applied() {
    let (r, mut s, _) = project("basic");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "Service");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": [0, 0, 1], "distance": 25}),
    ));
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["pin:1", "block:1"], "direction": "-x", "distance": 12}),
    ));
    let asm = info(&r, &mut s);
    let t0 = at(&r, &mut s, v, 0.0);
    for o in asm["occurrences"].as_array().unwrap() {
        let c = comp(&t0, o["name"].as_str().unwrap());
        assert_eq!(c["position"], o["placement"]["position"]);
        assert_eq!(c["moved"], false);
        assert_eq!(c["matrix"][0], json!([1.0, 0.0, 0.0, c["position"][0]]));
    }
    let t1 = at(&r, &mut s, v, 1.0);
    // block: 25 up then 12 to -x; pin: only 12 to -x; plate stays
    assert!(near3(
        &comp(&t1, "block:1")["position"],
        [40.0 - 12.0, 30.0, 90.0 + 25.0]
    ));
    assert!(near3(
        &comp(&t1, "pin:1")["position"],
        [-30.0 - 12.0, 0.0, 0.0]
    ));
    assert_eq!(comp(&t1, "plate:1")["moved"], false);
    assert_eq!(comp(&t1, "block:1")["moved"], true);
    // the matrix carries the same translation in its last column
    assert!(near(
        comp(&t1, "pin:1")["matrix"][0][3].as_f64().unwrap(),
        -42.0
    ));
    assert_eq!(comp(&t1, "pin:1")["matrix"][3], json!([0.0, 0.0, 0.0, 1.0]));
}

#[test]
fn one_step_is_half_way_at_one_half() {
    let (r, mut s, _) = project("half");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "v");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": "v", "components": ["block:1"], "direction": "z", "distance": 30}),
    ));
    let p = at(&r, &mut s, v, 0.5);
    assert!(near3(&comp(&p, "block:1")["position"], [40.0, 30.0, 105.0]));
    assert!(near(p["steps"][0]["progress"].as_f64().unwrap(), 0.5));
    assert_eq!(p["steps"][0]["active"], true);
}

#[test]
fn steps_play_in_order_and_the_second_begins_after_the_first() {
    let (r, mut s, _) = project("two");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "v");
    for (c, d, dist) in [("block:1", "x", 10.0), ("pin:1", "y", 20.0)] {
        ok(&run(
            &r,
            &mut s,
            "explode.add_step",
            json!({"explosion": v, "components": [c], "direction": d, "distance": dist}),
        ));
    }
    // a quarter: the first is half done, the second not begun
    let q = at(&r, &mut s, v, 0.25);
    assert!(near3(&comp(&q, "block:1")["position"], [45.0, 30.0, 90.0]));
    assert!(near3(&comp(&q, "pin:1")["position"], [-30.0, 0.0, 0.0]));
    // three quarters: the first done, the second half done
    let h = at(&r, &mut s, v, 0.75);
    assert!(near3(&comp(&h, "block:1")["position"], [50.0, 30.0, 90.0]));
    assert!(near3(&comp(&h, "pin:1")["position"], [-30.0, 10.0, 0.0]));
    let progress: Vec<f64> = h["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["progress"].as_f64().unwrap())
        .collect();
    assert_eq!(progress, [1.0, 0.5]);
    assert_eq!(h["steps"][1]["active"], true);
    assert_eq!(h["steps"][0]["active"], false);
}

#[test]
fn a_rotation_step_interpolates_its_degrees() {
    let (r, mut s, _) = project("spin");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "v");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": "z", "distance": 20,
               "rotation": {"axis": [0, 0, 1], "about_point": [0, 0, 0], "degrees": 180}}),
    ));
    // half way: 10 up and 90 degrees about the z axis through the origin:
    // (x, y) -> (-y, x)
    let p = at(&r, &mut s, v, 0.5);
    let b = comp(&p, "block:1");
    assert!(near3(&b["position"], [-30.0, 40.0, 100.0]), "{b}");
    assert!(near(b["rotation"]["angle_deg"].as_f64().unwrap(), 90.0));
    assert!(near3(&b["rotation"]["axis"], [0.0, 0.0, 1.0]));
    // the matrix has that quarter turn in it: first column is (cos, sin, 0)
    assert!(near(b["matrix"][0][0].as_f64().unwrap(), (FRAC_PI_2).cos()));
    assert!(near(b["matrix"][1][0].as_f64().unwrap(), 1.0));
    // and at the end a half turn: (x, y) -> (-x, -y)
    let e = at(&r, &mut s, v, 1.0);
    let b = comp(&e, "block:1");
    assert!(near3(&b["position"], [-40.0, -30.0, 110.0]));
    assert!(near(b["rotation"]["angle_deg"].as_f64().unwrap(), 180.0));
    // a step with no rotation leaves the component's own turn alone
    assert_eq!(comp(&e, "pin:1")["moved"], false);
}

#[test]
fn trails_run_from_the_components_centre_to_where_the_step_has_taken_it() {
    let (r, mut s, _) = project("trail");
    fixture(&r, &mut s);
    let asm = info(&r, &mut s);
    let bb = &asm["occurrences"][1]["bbox"];
    let centre =
        [0, 1, 2].map(|k| (bb["min"][k].as_f64().unwrap() + bb["max"][k].as_f64().unwrap()) / 2.0);
    let v = new_view(&r, &mut s, "v");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": [0, 3, 4], "distance": 50, "trail": true}),
    ));
    // a step without a trail draws none
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["pin:1"], "direction": "x", "distance": 5}),
    ));
    let p = at(&r, &mut s, v, 0.25);
    assert_eq!(p["trails"].as_array().unwrap().len(), 1);
    let t = &p["trails"][0];
    assert_eq!(t["component"], "block:1");
    // direction (0, 3, 4) is (0, 0.6, 0.8); half of 50 mm of the step is done
    assert!(near3(&t["start"], centre));
    assert!(near3(
        &t["end"],
        [centre[0], centre[1] + 15.0, centre[2] + 20.0]
    ));
    assert!(near3(
        &t["full_end"],
        [centre[0], centre[1] + 30.0, centre[2] + 40.0]
    ));
    // the component's own "centre" is where it is assembled, whatever the moment
    assert!(near3(&comp(&p, "block:1")["centre"], centre));
}

#[test]
fn auto_pushes_parts_away_nearest_first_with_growing_distance() {
    let (r, mut s, _) = project("auto");
    fixture(&r, &mut s);
    let asm = info(&r, &mut s);
    let mid = |o: &Value| -> [f64; 3] {
        let bb = &o["bbox"];
        [0, 1, 2].map(|k| (bb["min"][k].as_f64().unwrap() + bb["max"][k].as_f64().unwrap()) / 2.0)
    };
    let base = mid(&asm["occurrences"][0]);
    let block = mid(&asm["occurrences"][1]);
    let pin = mid(&asm["occurrences"][2]);
    let dist = |c: [f64; 3]| (0..3).map(|k| (c[k] - base[k]).powi(2)).sum::<f64>().sqrt();
    let (near_name, far_name, near_c, far_c) = if dist(block) < dist(pin) {
        ("block:1", "pin:1", block, pin)
    } else {
        ("pin:1", "block:1", pin, block)
    };
    let v = new_view(&r, &mut s, "v");
    let a = run(
        &r,
        &mut s,
        "explode.auto",
        json!({"explosion": v, "distance": 15, "mode": "radial"}),
    );
    let steps = ok(&a)["explosion"]["steps"].as_array().unwrap().clone();
    assert_eq!(steps.len(), 2, "the grounded plate is not moved");
    assert_eq!(steps[0]["components"], json!([near_name]));
    assert_eq!(steps[1]["components"], json!([far_name]));
    assert_eq!(steps[0]["distance"], 15.0);
    assert_eq!(steps[1]["distance"], 30.0);
    // each goes along the unit vector from the plate's centre to its own
    let unit = |c: [f64; 3]| {
        let d = dist(c);
        [0, 1, 2].map(|k| (c[k] - base[k]) / d)
    };
    assert!(near3(&steps[0]["direction"], unit(near_c)));
    assert!(near3(&steps[1]["direction"], unit(far_c)));
    // fully exploded: the near one is 15 further out, the far one 30 further out, along those lines
    let e = at(&r, &mut s, v, 1.0);
    let u = unit(far_c);
    let assembled =
        &asm["occurrences"][if far_name == "pin:1" { 2 } else { 1 }]["placement"]["position"];
    let want = [0, 1, 2].map(|k| assembled[k].as_f64().unwrap() + 30.0 * u[k]);
    assert!(near3(&comp(&e, far_name)["position"], want));
    let moved = comp(&e, near_name)["position"].clone();
    let un = unit(near_c);
    let assembled =
        &asm["occurrences"][if near_name == "pin:1" { 2 } else { 1 }]["placement"]["position"];
    assert!(near3(
        &moved,
        [0, 1, 2].map(|k| assembled[k].as_f64().unwrap() + 15.0 * un[k])
    ));
    // deterministic: doing it again gives the same steps (new ids aside), and replaces them
    let b = run(
        &r,
        &mut s,
        "explode.auto",
        json!({"explosion": v, "distance": 15}),
    );
    let again = ok(&b)["explosion"]["steps"].as_array().unwrap().clone();
    assert_eq!(again.len(), 2);
    for (x, y) in steps.iter().zip(&again) {
        assert_eq!(x["components"], y["components"]);
        assert_eq!(x["direction"], y["direction"]);
        assert_eq!(x["distance"], y["distance"]);
    }
    // axis mode snaps to a world axis
    let c = run(
        &r,
        &mut s,
        "explode.auto",
        json!({"explosion": v, "distance": 10, "mode": "axis", "trail": true}),
    );
    for st in ok(&c)["explosion"]["steps"].as_array().unwrap() {
        let d: Vec<f64> = (0..3)
            .map(|k| st["direction"][k].as_f64().unwrap())
            .collect();
        assert_eq!(d.iter().filter(|x| **x != 0.0).count(), 1, "{st}");
        assert_eq!(st["trail"], true);
    }
    // the default gap is positive
    let d = run(&r, &mut s, "explode.auto", json!({"explosion": v}));
    assert!(ok(&d)["distance"].as_f64().unwrap() > 0.0);
}

#[test]
fn several_views_in_one_assembly_stay_separate() {
    let (r, mut s, _) = project("several");
    fixture(&r, &mut s);
    let a = new_view(&r, &mut s, "A");
    let b = new_view(&r, &mut s, "B");
    assert_ne!(a, b);
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": "A", "components": ["block:1"], "direction": "z", "distance": 10}),
    ));
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": "B", "components": ["pin:1"], "direction": "z", "distance": 20}),
    ));
    let pa = at(&r, &mut s, a, 1.0);
    let pb = at(&r, &mut s, b, 1.0);
    assert!(near3(
        &comp(&pa, "block:1")["position"],
        [40.0, 30.0, 100.0]
    ));
    assert_eq!(comp(&pa, "pin:1")["moved"], false);
    assert!(near3(&comp(&pb, "pin:1")["position"], [-30.0, 0.0, 20.0]));
    assert_eq!(comp(&pb, "block:1")["moved"], false);
    let l = run(&r, &mut s, "explode.list", json!({}));
    let views = ok(&l)["explosions"].as_array().unwrap().clone();
    assert_eq!(views.len(), 2);
    assert_eq!(views[0]["name"], "A");
    assert_eq!(views[1]["steps"][0]["components"], json!(["pin:1"]));
    // names must differ, and a view can be renamed and removed
    assert_eq!(
        code(&run(&r, &mut s, "explode.new", json!({"name": "A"}))),
        "name_taken"
    );
    ok(&run(
        &r,
        &mut s,
        "explode.rename",
        json!({"explosion": "A", "name": "Service"}),
    ));
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "explode.rename",
            json!({"explosion": "Service", "name": "B"})
        )),
        "name_taken"
    );
    let rm = run(&r, &mut s, "explode.remove", json!({"explosion": "B"}));
    assert_eq!(ok(&rm)["removed"], "B");
    let l = run(&r, &mut s, "explode.list", json!({}));
    assert_eq!(ok(&l)["explosions"].as_array().unwrap().len(), 1);
    // a new view does not reuse the removed one's id
    let c = new_view(&r, &mut s, "C");
    assert!(c > b);
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "explode.positions",
            json!({"explosion": "B"})
        )),
        "unknown_explosion"
    );
}

#[test]
fn steps_can_be_changed_reordered_and_removed() {
    let (r, mut s, _) = project("edit");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "v");
    let mut ids = vec![];
    for (c, dist) in [("block:1", 10.0), ("pin:1", 20.0)] {
        let a = run(
            &r,
            &mut s,
            "explode.add_step",
            json!({"explosion": v, "components": [c], "direction": "x", "distance": dist}),
        );
        ids.push(ok(&a)["step"].as_i64().unwrap());
    }
    // move the second step to play first
    let re = run(
        &r,
        &mut s,
        "explode.reorder_step",
        json!({"explosion": v, "step": ids[1], "position": 1}),
    );
    assert_eq!(ok(&re)["explosion"]["steps"][0]["id"], ids[1]);
    // so a quarter of the way the pin has moved half of 20 and the block not at all
    let p = at(&r, &mut s, v, 0.25);
    assert!(near3(&comp(&p, "pin:1")["position"], [-20.0, 0.0, 0.0]));
    assert_eq!(comp(&p, "block:1")["moved"], false);
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "explode.reorder_step",
            json!({"explosion": v, "step": ids[1], "position": 3})
        )),
        "invalid_input"
    );
    // update: a longer distance, another direction, a trail, a rotation, then no rotation
    let u = run(
        &r,
        &mut s,
        "explode.update_step",
        json!({"explosion": v, "step": ids[0], "distance": 40, "direction": "-y", "trail": true,
               "rotation": {"axis": [1, 0, 0], "degrees": 90}}),
    );
    let st = ok(&u)["explosion"]["steps"][1].clone();
    assert_eq!(st["distance"], 40.0);
    assert_eq!(st["trail"], true);
    assert_eq!(st["direction"], json!([0.0, -1.0, 0.0]));
    assert_eq!(st["rotation"]["degrees"], 90.0);
    let u = run(
        &r,
        &mut s,
        "explode.update_step",
        json!({"explosion": v, "step": ids[0], "clear_rotation": true}),
    );
    assert!(ok(&u)["explosion"]["steps"][1]["rotation"].is_null());
    let p = at(&r, &mut s, v, 1.0);
    assert!(near3(
        &comp(&p, "block:1")["position"],
        [40.0, 30.0 - 40.0, 90.0]
    ));
    // remove
    let rm = run(
        &r,
        &mut s,
        "explode.remove_step",
        json!({"explosion": v, "step": ids[0]}),
    );
    assert_eq!(ok(&rm)["explosion"]["step_count"], 1);
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "explode.remove_step",
            json!({"explosion": v, "step": ids[0]})
        )),
        "unknown_step"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "explode.update_step",
            json!({"explosion": v, "step": 99})
        )),
        "unknown_step"
    );
}

#[test]
fn local_axes_follow_the_named_component() {
    let (r, mut s, _) = project("local");
    make_part(&r, &mut s, "plate", json!({"a": 20, "b": 20, "c": 10}));
    make_part(&r, &mut s, "block", json!({"a": 10, "b": 10, "c": 10}));
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    // the plate is turned a quarter turn about z: its local x is the world y
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "plate.sforge", "rotate": {"axis": [0, 0, 1], "angle_deg": 90}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge", "position": [50, 0, 0]}),
    ));
    let v = new_view(&r, &mut s, "v");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": "local:plate:1:x", "distance": 9}),
    ));
    let p = at(&r, &mut s, v, 1.0);
    assert!(near3(&comp(&p, "block:1")["position"], [50.0, 9.0, 0.0]));
    // the plate is not moved by it and keeps its own turn
    assert_eq!(comp(&p, "plate:1")["moved"], false);
    assert!(near(
        comp(&p, "plate:1")["rotation"]["angle_deg"]
            .as_f64()
            .unwrap(),
        90.0
    ));
    // a local axis of a component that is not there is refused, with the valid names
    let bad = run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": "local:nope:z", "distance": 9}),
    );
    assert_eq!(code(&bad), "invalid_input");
    assert!(
        bad["error"]["message"]
            .as_str()
            .unwrap()
            .contains("plate:1, block:1")
    );
}

#[test]
fn views_survive_saving_and_opening() {
    let (r, mut s, dir) = project("roundtrip");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "Service");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": [0, 0, 2], "distance": 25,
               "trail": true, "rotation": {"axis": [0, 0, 1], "about_point": [40, 30, 0], "degrees": 360}}),
    ));
    let before = at(&r, &mut s, v, 0.6);
    let listed = run(&r, &mut s, "explode.list", json!({}));
    ok(&run(&r, &mut s, "document.save", json!({"path": "asm"})));
    assert!(dir.join("asm.sforge").exists());
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "asm.sforge"}),
    ));
    let back = run(&r, &mut t, "explode.list", json!({}));
    assert_eq!(ok(&back)["explosions"], ok(&listed)["explosions"]);
    let after = at(&r, &mut t, v, 0.6);
    assert_eq!(after["components"], before["components"]);
    assert_eq!(after["trails"], before["trails"]);
    // ids keep counting from where they were
    let n = run(&r, &mut t, "explode.new", json!({}));
    assert!(ok(&n)["explosion"].as_i64().unwrap() > v);
    assert_eq!(ok(&n)["name"], "Exploded view 2");
}

#[test]
fn adding_a_step_can_be_undone_and_redone() {
    let (r, mut s, _) = project("undo");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "v");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": "z", "distance": 10}),
    ));
    let steps = |r: &CommandRegistry, s: &mut Session| {
        ok(&run(r, s, "explode.list", json!({})))["explosions"][0]["steps"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(steps(&r, &mut s), 1);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(steps(&r, &mut s), 0);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(steps(&r, &mut s), 1);
    // undoing the view's creation takes the view away
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let l = run(&r, &mut s, "explode.list", json!({}));
    assert!(ok(&l)["explosions"].as_array().unwrap().is_empty());
}

#[test]
fn bad_input_gets_a_clear_message() {
    let (r, mut s, _) = project("errors");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "v");
    let add =
        |r: &CommandRegistry, s: &mut Session, args: Value| run(r, s, "explode.add_step", args);
    // an unknown component: lists the valid ones
    let e = add(
        &r,
        &mut s,
        json!({"explosion": v, "components": ["nut:1"], "direction": "z", "distance": 1}),
    );
    assert_eq!(code(&e), "unknown_occurrence");
    let m = e["error"]["message"].as_str().unwrap();
    assert!(
        m.contains("`nut:1`") && m.contains("plate:1, block:1, pin:1"),
        "{m}"
    );
    // a zero direction
    let e = add(
        &r,
        &mut s,
        json!({"explosion": v, "components": ["pin:1"], "direction": [0, 0, 0], "distance": 1}),
    );
    assert_eq!(code(&e), "invalid_input");
    assert!(e["error"]["message"].as_str().unwrap().contains("zero"));
    // a direction that is not one
    assert_eq!(
        code(&add(
            &r,
            &mut s,
            json!({"explosion": v, "components": ["pin:1"], "direction": "sideways", "distance": 1})
        )),
        "invalid_input"
    );
    // a negative distance
    let e = add(
        &r,
        &mut s,
        json!({"explosion": v, "components": ["pin:1"], "direction": "z", "distance": -3}),
    );
    assert_eq!(code(&e), "invalid_input");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not negative")
    );
    // no components, a component twice, a zero rotation axis
    assert_eq!(
        code(&add(
            &r,
            &mut s,
            json!({"explosion": v, "components": [], "direction": "z", "distance": 1})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&add(
            &r,
            &mut s,
            json!({"explosion": v, "components": ["pin:1", "pin:1"], "direction": "z", "distance": 1})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&add(
            &r,
            &mut s,
            json!({"explosion": v, "components": ["pin:1"], "direction": "z", "distance": 1, "rotation": {"axis": [0, 0, 0], "degrees": 5}})
        )),
        "invalid_input"
    );
    // an unknown view
    assert_eq!(
        code(&add(
            &r,
            &mut s,
            json!({"explosion": 99, "components": ["pin:1"], "direction": "z", "distance": 1})
        )),
        "unknown_explosion"
    );
    // t outside 0..1 is refused, not quietly clamped
    ok(&add(
        &r,
        &mut s,
        json!({"explosion": v, "components": ["pin:1"], "direction": "z", "distance": 1}),
    ));
    for t in [1.5, -0.1] {
        let e = run(
            &r,
            &mut s,
            "explode.positions",
            json!({"explosion": v, "t": t}),
        );
        assert_eq!(code(&e), "invalid_input");
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap()
                .contains("between 0 and 1")
        );
    }
    // a bad mode and a negative gap for auto
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "explode.auto",
            json!({"explosion": v, "mode": "spiral"})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "explode.auto",
            json!({"explosion": v, "distance": -1})
        )),
        "invalid_input"
    );
    // nothing was added by the failures
    let l = run(&r, &mut s, "explode.list", json!({}));
    assert_eq!(
        ok(&l)["explosions"][0]["steps"].as_array().unwrap().len(),
        1
    );
    // not an assembly
    ok(&run(&r, &mut s, "part.new", json!({})));
    assert_eq!(
        code(&run(&r, &mut s, "explode.list", json!({}))),
        "not_an_assembly"
    );
}

#[test]
fn a_step_naming_a_component_that_was_renamed_away_warns_and_is_skipped() {
    let (r, mut s, _) = project("stale");
    fixture(&r, &mut s);
    let v = new_view(&r, &mut s, "v");
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["pin:1"], "direction": "z", "distance": 5}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.set_component",
        json!({"occurrence": "pin:1", "name": "Dowel"}),
    ));
    let p = run(&r, &mut s, "explode.positions", json!({"explosion": v}));
    assert_eq!(comp(ok(&p), "Dowel")["moved"], false);
    let w = p["warnings"].to_string();
    assert!(w.contains("pin:1"), "{p}");
}

#[test]
fn an_exploded_view_does_not_change_the_assembled_state() {
    let (r, mut s, _) = project("assembled");
    fixture(&r, &mut s);
    // make the block overlap the plate so interference has something to find
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [5, 5, 5]}),
    ));
    let info0 = info(&r, &mut s);
    let measure0 = run(&r, &mut s, "assembly.measure", json!({}));
    let inter0 = run(&r, &mut s, "assembly.interference", json!({}));
    let bom0 = run(&r, &mut s, "assembly.bom", json!({}));
    assert_eq!(ok(&inter0)["overlaps"].as_array().unwrap().len(), 1);
    let v = new_view(&r, &mut s, "v");
    ok(&run(
        &r,
        &mut s,
        "explode.auto",
        json!({"explosion": v, "distance": 100}),
    ));
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": v, "components": ["block:1"], "direction": "z", "distance": 500}),
    ));
    let _ = at(&r, &mut s, v, 1.0);
    assert_eq!(info(&r, &mut s)["occurrences"], info0["occurrences"]);
    assert_eq!(
        ok(&run(&r, &mut s, "assembly.measure", json!({}))),
        ok(&measure0)
    );
    assert_eq!(
        ok(&run(&r, &mut s, "assembly.interference", json!({}))),
        ok(&inter0)
    );
    assert_eq!(ok(&run(&r, &mut s, "assembly.bom", json!({}))), ok(&bom0));
}

#[test]
fn trails_of_chained_steps_join_end_to_start_and_follow_the_stored_steps_exactly() {
    let (r, mut s, _) = project("trail-chain");
    fixture(&r, &mut s);
    let asm = info(&r, &mut s);
    let bb = &asm["occurrences"][1]["bbox"];
    let centre =
        [0, 1, 2].map(|k| (bb["min"][k].as_f64().unwrap() + bb["max"][k].as_f64().unwrap()) / 2.0);
    let v = new_view(&r, &mut s, "v");
    // the block is pulled 40 along +x, then 25 along (0, 3, 4)/5: two steps, two trails
    for (dir, dist) in [(json!("x"), 40), (json!([0, 3, 4]), 25)] {
        ok(&run(
            &r,
            &mut s,
            "explode.add_step",
            json!({"explosion": v, "components": ["block:1"], "direction": dir, "distance": dist, "trail": true}),
        ));
    }
    let list = run(&r, &mut s, "explode.list", json!({}));
    let steps = ok(&list)["explosions"][0]["steps"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(steps.len(), 2);
    let p = at(&r, &mut s, v, 1.0);
    let trails = p["trails"].as_array().unwrap();
    assert_eq!(trails.len(), 2);
    // each trail belongs to a stored step, in play order, and spans exactly distance * direction
    let want = [[40.0, 0.0, 0.0], [0.0, 15.0, 20.0]];
    let mut from = centre;
    for (k, tr) in trails.iter().enumerate() {
        assert_eq!(tr["step"], steps[k]["id"], "trail {k} is of step {k}");
        assert!(
            near3(&tr["start"], from),
            "trail {k} starts where the last ended"
        );
        let end = [0, 1, 2].map(|i| from[i] + want[k][i]);
        assert!(near3(&tr["full_end"], end), "{tr}");
        assert!(
            near3(&tr["end"], end),
            "all the way, the end is the full end"
        );
        from = end;
    }
    // the steps list gives the order the window numbers them by
    assert_eq!(p["steps"][0]["id"], steps[0]["id"]);
    assert_eq!(p["steps"][0]["index"], 0);
    assert_eq!(p["steps"][1]["index"], 1);
    // half way through the second step the end is half of it, the full end does not move
    let q = at(&r, &mut s, v, 0.75);
    let t2 = &q["trails"][1];
    assert!(near3(
        &t2["end"],
        [centre[0] + 40.0, centre[1] + 7.5, centre[2] + 10.0]
    ));
    assert!(near3(
        &t2["full_end"],
        [centre[0] + 40.0, centre[1] + 15.0, centre[2] + 20.0]
    ));
}
