#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pack and Go, revisions and macros with real geometry: volumes are checked against formulas
//! computed here, and the packed assembly is opened in a session of its own, from a folder the
//! originals are not in.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5 * a.abs().max(b.abs()).max(1.0)
}

fn registry() -> Rc<CommandRegistry> {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    Rc::new(r)
}

fn session(r: &Rc<CommandRegistry>, dir: &Path) -> Session {
    let mut s = Session::new();
    s.project_dir = Some(dir.to_path_buf());
    s.attach_registry(Rc::clone(r));
    s
}

fn project(name: &str) -> (Rc<CommandRegistry>, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-filemgmt-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = registry();
    let s = session(&r, &dir);
    (r, s, dir)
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

fn make_box(r: &CommandRegistry, s: &mut Session, file: &str, a: f64, b: f64, c: f64) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": a, "b": b, "c": c}),
    ));
    ok(&run(r, s, "document.save", json!({"path": file})));
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

/// What an assembly says about itself: the parts list and the whole volume.
fn summary(r: &CommandRegistry, s: &mut Session) -> (Value, f64, f64) {
    let bom = run(r, s, "assembly.bom", json!({}));
    let rows = ok(&bom)["rows"].clone();
    let m = run(r, s, "assembly.measure", json!({}));
    (
        rows,
        ok(&m)["volume"].as_f64().unwrap(),
        ok(&m)["mass_g"].as_f64().unwrap(),
    )
}

#[test]
fn an_assembly_of_two_parts_packed_to_a_folder_opens_from_there_with_the_same_parts_list_and_volumes()
 {
    let (r, mut s, dir) = project("pack");
    std::fs::create_dir_all(dir.join("parts")).unwrap();
    // 20 x 30 x 10 and 5 x 5 x 40: volumes written out here, not read from the program
    make_box(&r, &mut s, "parts/plate", 20.0, 30.0, 10.0);
    make_box(&r, &mut s, "parts/post", 5.0, 5.0, 40.0);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "parts/plate.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "parts/post.sforge", "position": [50, 0, 0]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "parts/post.sforge", "position": [70, 0, 0]}),
    ));
    std::fs::create_dir_all(dir.join("design")).unwrap();
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "design/frame"}),
    ));
    let (rows, whole, mass) = summary(&r, &mut s);
    let want = 20.0 * 30.0 * 10.0 + 2.0 * 5.0 * 5.0 * 40.0;
    assert!(near(whole, want), "{whole} vs {want}");
    assert_eq!(rows.as_array().unwrap().len(), 2);

    let packed = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "delivery"}),
    );
    assert_eq!(ok(&packed)["count"], 3, "{packed}");

    // a session that has never seen the originals, with its project folder in the packed folder;
    // the originals are gone
    let delivery = dir.join("delivery");
    let moved = std::env::temp_dir().join(format!("sf-filemgmt-{}-pack-moved", std::process::id()));
    let _ = std::fs::remove_dir_all(&moved);
    std::fs::rename(&delivery, &moved).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let mut t = session(&r, &moved);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "design/frame.sforge"}),
    ));
    let refs = run(&r, &mut t, "document.references", json!({}));
    assert_eq!(
        (
            ok(&refs)["missing"].as_i64(),
            ok(&refs)["references"].as_array().unwrap().len()
        ),
        (Some(0), 2)
    );
    let (rows2, whole2, mass2) = summary(&r, &mut t);
    // the same parts list, whatever the folder they are in
    let plain = |rows: &Value| -> Vec<Value> {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let mut r = r.clone();
                r.as_object_mut().unwrap().remove("key");
                r.as_object_mut().unwrap().remove("path");
                r
            })
            .collect()
    };
    assert_eq!(plain(&rows2), plain(&rows), "the parts list is the same");
    assert!(near(whole2, want), "{whole2} vs {want}");
    assert!(near(mass2, mass));
    let info = run(&r, &mut t, "assembly.info", json!({}));
    assert_eq!(ok(&info)["report"]["ok"], true, "{info}");
}

#[test]
fn swapping_a_part_for_another_file_changes_the_volume_and_undo_takes_it_back() {
    let (r, mut s, _) = project("swap");
    make_box(&r, &mut s, "small", 10.0, 10.0, 10.0);
    make_box(&r, &mut s, "big", 10.0, 10.0, 30.0);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "small.sforge"}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({"path": "pair"})));
    assert!(near(summary(&r, &mut s).1, 1000.0));
    ok(&run(
        &r,
        &mut s,
        "document.replace_reference",
        json!({"old": "small.sforge", "new": "big.sforge"}),
    ));
    assert!(near(summary(&r, &mut s).1, 3000.0));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(summary(&r, &mut s).1, 1000.0));
}

#[test]
fn a_part_edited_on_the_disk_is_reported_by_update_references_and_the_assembly_follows() {
    let (r, mut s, dir) = project("update");
    make_box(&r, &mut s, "block", 10.0, 10.0, 10.0);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "block.sforge"}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({"path": "one"})));
    let asm = ok(&run(&r, &mut s, "document.list", json!({})))["active"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut other = session(&r, &dir);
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
        json!({"feature": 1, "set": {"c": 25}}),
    ));
    ok(&run(
        &r,
        &mut other,
        "document.save",
        json!({"overwrite": true}),
    ));
    let refs = run(&r, &mut s, "document.references", json!({"doc": asm}));
    assert_eq!(ok(&refs)["changed"], 1, "{refs}");
    let up = run(
        &r,
        &mut s,
        "document.update_references",
        json!({"doc": asm}),
    );
    assert_eq!(ok(&up)["changed"][0]["path"], "block.sforge");
    assert!(near(summary(&r, &mut s).1, 10.0 * 10.0 * 25.0));
}

#[test]
fn restoring_a_revision_brings_the_geometry_back_in_one_undo_step() {
    let (r, mut s, dir) = project("revision");
    make_box(&r, &mut s, "block", 10.0, 10.0, 10.0);
    assert!(near(volume(&r, &mut s), 1000.0));
    ok(&run(
        &r,
        &mut s,
        "document.revision_save",
        json!({"note": "first cube"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"c": 40}}),
    ));
    assert!(near(volume(&r, &mut s), 10.0 * 10.0 * 40.0));
    ok(&run(
        &r,
        &mut s,
        "document.revision_save",
        json!({"note": "tall"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"c": 70}}),
    ));
    let steps = s.history().0.len();
    ok(&run(
        &r,
        &mut s,
        "document.revision_restore",
        json!({"revision": 1}),
    ));
    assert!(near(volume(&r, &mut s), 1000.0));
    assert_eq!(s.history().0.len(), steps + 1);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), 10.0 * 10.0 * 70.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume(&r, &mut s), 1000.0));
    // the revision opened to look at is a solid of its own and read-only
    let looked = run(&r, &mut s, "document.revision_open", json!({"revision": 2}));
    assert!(near(volume(&r, &mut s), 4000.0), "{looked}");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.update",
            json!({"feature": 1, "set": {"c": 1}})
        )),
        "read_only"
    );
    assert!(dir.join("block.revisions/r0002.sforge").is_file());
}

fn sketch_rectangle_extrude(r: &CommandRegistry, s: &mut Session, w: f64, h: f64, depth: f64) {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"].clone();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [w, h]}),
    ));
    let e = run(
        r,
        s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": depth}),
    );
    assert_eq!(ok(&e)["built"], true, "{e}");
}

#[test]
fn a_macro_recorded_as_sketch_rectangle_extrude_replays_to_the_same_solid_in_a_fresh_part() {
    let (r, mut s, dir) = project("macro");
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(&r, &mut s, "macro.record_start", json!({})));
    sketch_rectangle_extrude(&r, &mut s, 20.0, 10.0, 5.0);
    // looking at it (a view command, a measurement) is not part of the macro
    assert!(near(volume(&r, &mut s), 20.0 * 10.0 * 5.0));
    let stopped = run(
        &r,
        &mut s,
        "macro.record_stop",
        json!({"name": "plate", "note": "20 x 10 x 5 plate"}),
    );
    let recorded: Vec<_> = ok(&stopped)["recorded"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["command"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        recorded,
        ["sketch.new", "sketch.add_rectangle", "feature.add_extrude"],
        "{stopped}"
    );
    assert!(dir.join("macros/plate.sfmacro").is_file());

    // a fresh part, a new session even
    let mut t = session(&r, &dir);
    ok(&run(&r, &mut t, "part.new", json!({})));
    let steps = t.history().0.len();
    let played = run(&r, &mut t, "macro.play", json!({"macro": "plate"}));
    assert_eq!(ok(&played)["played"], 3, "{played}");
    assert!(near(volume(&r, &mut t), 1000.0), "20 x 10 x 5");
    assert_eq!(
        t.history().0.len(),
        steps + 1,
        "the whole macro is one undo step"
    );
    ok(&run(&r, &mut t, "session.undo", json!({})));
    assert!(near(volume(&r, &mut t), 0.0));
    ok(&run(&r, &mut t, "session.redo", json!({})));
    assert!(near(volume(&r, &mut t), 1000.0));

    // the extrusion depth asked for when it is played
    ok(&run(
        &r,
        &mut t,
        "macro.set_variable",
        json!({"name": "plate", "variable": "depth", "step": 3, "pointer": "/distance", "prompt": "Depth (mm)"}),
    ));
    ok(&run(&r, &mut t, "part.new", json!({})));
    ok(&run(
        &r,
        &mut t,
        "macro.play",
        json!({"macro": "plate", "variables": {"depth": 8}}),
    ));
    assert!(near(volume(&r, &mut t), 20.0 * 10.0 * 8.0));
}

#[test]
fn a_macro_that_cannot_go_on_says_which_step_and_why() {
    let (r, mut s, _) = project("macro-fail");
    ok(&run(&r, &mut s, "part.new", json!({})));
    let steps = json!([
        {"command": "sketch.new", "args": {"plane": "XY"}},
        {"command": "sketch.add_rectangle", "args": {"sketch": 1, "corner1": [0, 0], "corner2": [20, 10]}},
        {"command": "feature.update", "args": {"feature": 99, "set": {"distance": 5}}},
    ]);
    let e = run(&r, &mut s, "macro.play", json!({"steps": steps}));
    assert_eq!(code(&e), "macro_failed");
    assert_eq!(e["error"]["details"]["step"], 3, "{e}");
    let message = e["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("Step 3 of 3 (`feature.update`) failed"),
        "{message}"
    );
}
