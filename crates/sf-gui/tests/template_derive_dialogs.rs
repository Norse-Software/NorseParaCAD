#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Feature templates and derived parts, made from their windows with real pointer events.
//! Save Template keeps a sketch and an extrude with the parameters they use; Insert Template puts
//! them into the part twice with different values and places (a plane, and the face selected in
//! the 3D view); Derive Part brings in a saved part scaled and mirrored. Every number is worked
//! out here: a 30 x 10 x 5 block is 1500, a 12 x 10 x 7 block 840, a 40 x 30 x 20 box scaled by
//! one half is 3000. Each is undone, redone, saved and opened again.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
static LIBRARY: Once = Once::new();
/// The windows share one session thread each, but one process: one library folder for all.
static LOCK: Mutex<()> = Mutex::new(());

fn library() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-templates-lib-{}", std::process::id()));
    LIBRARY.call_once(|| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        sf_part::commands::template::set_user_folder(Some(dir.clone()));
    });
    dir
}

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    r
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let v = r.call(s, name, args).0;
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

/// A part file with a box of this size, written without the window.
fn source_box(path: &Path, size: [f64; 3]) {
    let r = registry();
    let mut s = Session::new();
    run(&r, &mut s, "part.new", json!({}));
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": size[0], "b": size[1], "c": size[2]}),
    );
    run(
        &r,
        &mut s,
        "document.save",
        json!({"path": path.to_string_lossy(), "overwrite": true}),
    );
}

/// A part with parameters w, d, h and a w x d rectangle extruded h as a body of its own, saved as
/// the template `name` in the library, without the window.
fn library_template(name: &str) {
    let dir = library();
    let r = registry();
    let mut s = Session::new();
    run(&r, &mut s, "part.new", json!({}));
    for (n, v) in [("w", 40), ("d", 20), ("h", 10)] {
        run(&r, &mut s, "param.set", json!({"name": n, "expression": v}));
    }
    make_block(&r, &mut s);
    run(
        &r,
        &mut s,
        "feature.template_save",
        json!({"features": ["Sketch", "Extrude"], "name": name,
               "description": "A block", "folder": dir.to_string_lossy()}),
    );
}

fn make_block(r: &CommandRegistry, s: &mut Session) {
    let sk = run(r, s, "sketch.new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    let rect = run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    );
    let pts: Vec<u64> = rect["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap())
        .collect();
    let origin = run(r, s, "sketch.info", json!({"sketch": sk}))["points"][0]["id"]
        .as_u64()
        .unwrap();
    for c in [
        json!({"kind": "coincident", "points": [pts[0], origin]}),
        json!({"kind": "distance_x", "points": [pts[0], pts[1]], "expression": "w"}),
        json!({"kind": "distance_y", "points": [pts[1], pts[2]], "expression": "d"}),
    ] {
        let mut a = c;
        a["sketch"] = json!(sk);
        run(r, s, "sketch.constrain", a);
    }
    run(
        r,
        s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": "h", "operation": "new"}),
    );
}

fn window() -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-tpl-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn ok(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

/// OK of a window that is not tried first (Save Template writes a file).
fn ok_untried(h: &mut Harness<'static, App>) {
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
    } else {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
            .type_text(text);
    }
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn manage_button(h: &mut Harness<'static, App>, label: &str) {
    let tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

#[derive(Debug, Clone, Copy)]
struct Measured {
    volume: f64,
    min: [f64; 3],
    max: [f64; 3],
}

fn measure(h: &Harness<'static, App>, doc: Option<&str>) -> Vec<Measured> {
    let args = doc.map_or_else(|| json!({}), |d| json!({"doc": d}));
    call(h, "part.measure", args)["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let v3 = |k: &str| [0, 1, 2].map(|i| b["bbox"][k][i].as_f64().unwrap());
            Measured {
                volume: b["volume"].as_f64().unwrap(),
                min: v3("min"),
                max: v3("max"),
            }
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * b.abs().max(1.0)
}

fn volumes(h: &Harness<'static, App>) -> Vec<f64> {
    let mut v: Vec<f64> = measure(h, None).iter().map(|m| m.volume).collect();
    v.sort_by(f64::total_cmp);
    v
}

/// Wait until the volumes of the bodies, sorted, are these.
fn wait_volumes(h: &mut Harness<'static, App>, what: &str, want: &[f64]) {
    let t = Instant::now();
    loop {
        let now = volumes(h);
        if now.len() == want.len() && now.iter().zip(want).all(|(a, b)| near(*a, *b)) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: volumes {now:?}, wanted {want:?}"
        );
        h.run_steps(2);
    }
}

fn undo(h: &mut Harness<'static, App>) {
    h.state_mut().shell.run_command("Undo");
    h.run_steps(3);
}

fn redo(h: &mut Harness<'static, App>) {
    h.state_mut().shell.run_command("Redo");
    h.run_steps(3);
}

fn saved_and_reopened(h: &mut Harness<'static, App>, project: &Path) -> Vec<f64> {
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": "tpl.sforge", "overwrite": true}),
    );
    let path = project.join("tpl.sforge");
    let opened = call(h, "document.open", json!({"path": path.to_string_lossy()}));
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let mut v: Vec<f64> = measure(h, Some(&other)).iter().map(|m| m.volume).collect();
    v.sort_by(f64::total_cmp);
    call(h, "document.close", json!({"doc": other, "discard": true}));
    v
}

fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| near(*x, *y))
}

// ------------------------------------------------------------------------- derive

#[test]
fn derive_part_scales_a_file_by_one_half_and_mirrors_it_across_yz() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut h, project) = window();
    let src = project.join("source_box.sforge");
    source_box(&src, [40.0, 30.0, 20.0]);
    manage_button(&mut h, "Derive Part");
    type_in(&mut h, "Source part", &src.to_string_lossy());
    type_in(&mut h, "Scale (all directions)", "0.5");
    choose(&mut h, "Mirror", "Across the YZ plane (X changes sign)");
    ok(&mut h);
    // formula: (1/2)^3 of 40 x 30 x 20, on the minus side of x
    let want = 0.5_f64.powi(3) * 40.0 * 30.0 * 20.0;
    wait_volumes(&mut h, "the derived part", &[want]);
    let b = measure(&h, None);
    assert!(
        (b[0].min[0] + 20.0).abs() < 1e-3 && b[0].max[0].abs() < 1e-3,
        "{b:?}"
    );
    assert!(
        (b[0].max[1] - 15.0).abs() < 1e-3 && (b[0].max[2] - 10.0).abs() < 1e-3,
        "{b:?}"
    );
    // one entry in the tree, named for the source file
    settle(&mut h, "the tree", |a| a.shell.docs[0].features.len() == 1);
    let f = &h.state().shell.docs[0].features;
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].kind, "derived");
    assert_eq!(f[0].name, "Derived (source_box)");
    // undo, redo
    undo(&mut h);
    wait_volumes(&mut h, "undo", &[]);
    redo(&mut h);
    wait_volumes(&mut h, "redo", &[want]);
    // the source file changes: the window of the feature reads it again
    source_box(&src, [50.0, 30.0, 20.0]);
    h.run_steps(20);
    let id = h.state().shell.docs[0].features[0].id;
    h.state_mut().shell.feature_edit_request(id);
    settle(&mut h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["scale"],
        json!("0.5")
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Refresh from the file")
        .click();
    h.run_steps(3);
    let bigger = 0.5_f64.powi(3) * 50.0 * 30.0 * 20.0;
    wait_volumes(&mut h, "the source read again", &[bigger]);
    // change the scale in the window: 2 x 1 x 1 is not asked for, the factor is
    type_in(&mut h, "Scale (all directions)", "1");
    ok(&mut h);
    wait_volumes(&mut h, "scale 1", &[50.0 * 30.0 * 20.0]);
    let after = saved_and_reopened(&mut h, &project);
    assert!(same(&after, &[50.0 * 30.0 * 20.0]), "{after:?}");
}

#[test]
fn derive_part_with_a_scale_on_each_axis_multiplies_the_three_sides() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut h, project) = window();
    let src = project.join("source_axes.sforge");
    source_box(&src, [40.0, 30.0, 20.0]);
    manage_button(&mut h, "Derive Part");
    type_in(&mut h, "Source part", &src.to_string_lossy());
    type_in(&mut h, "Scale X (empty: as above)", "2");
    type_in(&mut h, "Scale Z (empty: as above)", "0.25");
    ok(&mut h);
    wait_volumes(
        &mut h,
        "the stretched part",
        &[2.0 * 0.25 * 40.0 * 30.0 * 20.0],
    );
    let b = measure(&h, None);
    assert!(
        (b[0].max[0] - 80.0).abs() < 1e-3 && (b[0].max[2] - 5.0).abs() < 1e-3,
        "{b:?}"
    );
}

#[test]
fn derive_part_keeps_the_last_result_when_the_file_is_gone() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut h, _project) = window();
    let dir = std::env::temp_dir().join(format!("sf-tpl-gone-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("gone.sforge");
    source_box(&src, [40.0, 30.0, 20.0]);
    manage_button(&mut h, "Derive Part");
    type_in(&mut h, "Source part", &src.to_string_lossy());
    ok(&mut h);
    wait_volumes(&mut h, "the derived part", &[24000.0]);
    std::fs::remove_file(&src).unwrap();
    let r = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "part.derive_refresh",
        json!({}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    assert!(r["warnings"].to_string().contains("missing"), "{r}");
    wait_volumes(&mut h, "the last result", &[24000.0]);
}

// ----------------------------------------------------------------------- templates

#[test]
fn save_template_from_its_window_keeps_the_features_and_the_parameters_they_use() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let lib = library();
    let (mut h, _project) = window();
    for (n, v) in [("w", 40), ("d", 20), ("h", 10)] {
        call(&h, "param.set", json!({"name": n, "expression": v}));
    }
    // the sketch and the extrude, made on the session of the window
    let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    let rect = call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    );
    let pts: Vec<u64> = rect["result"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap())
        .collect();
    let origin = call(&h, "sketch.info", json!({"sketch": sk}))["result"]["points"][0]["id"]
        .as_u64()
        .unwrap();
    for c in [
        json!({"kind": "coincident", "points": [pts[0], origin]}),
        json!({"kind": "distance_x", "points": [pts[0], pts[1]], "expression": "w"}),
        json!({"kind": "distance_y", "points": [pts[1], pts[2]], "expression": "d"}),
    ] {
        let mut a = c;
        a["sketch"] = json!(sk);
        call(&h, "sketch.constrain", a);
    }
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": "h", "operation": "new"}),
    );
    settle(&mut h, "the block", |a| a.shell.docs[0].features.len() == 2);
    wait_volumes(&mut h, "the block", &[8000.0]);
    manage_button(&mut h, "Save Template");
    tick(&mut h, "Features to save: Sketch");
    tick(&mut h, "Features to save: Extrude");
    type_in(&mut h, "Template name", "Block from window");
    type_in(&mut h, "Description", "A block with three sizes");
    ok_untried(&mut h);
    let file = lib.join("Block_from_window.sftemplate");
    let t = Instant::now();
    while !file.is_file() {
        assert!(t.elapsed() < Duration::from_secs(20), "the template file");
        h.run_steps(2);
    }
    let text: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let names: Vec<&str> = text["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["w", "d", "h"], "{text}");
    assert_eq!(text["features"].as_array().unwrap().len(), 2);
    assert_eq!(text["description"], json!("A block with three sizes"));
    // saving changed nothing in the part, and the window now lists the template
    wait_volumes(&mut h, "the part as it was", &[8000.0]);
    settle(&mut h, "the library list", |a| {
        a.shell
            .templates
            .iter()
            .any(|t| t["name"] == "Block from window")
    });
}

#[test]
fn insert_template_twice_with_other_values_and_places_gives_the_volumes_of_the_formula() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    library_template("Boss");
    let (mut h, project) = window();
    // first: 30 x 10 x 5 on the XZ plane
    manage_button(&mut h, "Insert Template");
    choose(&mut h, "Template", "Boss");
    type_in(&mut h, "Template parameter w", "30");
    type_in(&mut h, "Template parameter d", "10");
    type_in(&mut h, "Template parameter h", "5");
    choose(&mut h, "Template input Sketch", "XZ plane");
    type_in(&mut h, "Name of this insertion", "First");
    ok(&mut h);
    wait_volumes(&mut h, "the first block", &[30.0 * 10.0 * 5.0]);
    // second: 12 x 10 x 7 on the XY plane (the default), the width given as an expression
    manage_button(&mut h, "Insert Template");
    choose(&mut h, "Template", "Boss");
    type_in(&mut h, "Template parameter w", "2 * 6");
    type_in(&mut h, "Template parameter d", "10");
    type_in(&mut h, "Template parameter h", "7");
    ok(&mut h);
    let mut want = vec![30.0 * 10.0 * 5.0, 12.0 * 10.0 * 7.0];
    want.sort_by(f64::total_cmp);
    wait_volumes(&mut h, "both blocks", &want);
    // the blocks are in groups in the tree
    settle(&mut h, "the tree", |a| a.shell.docs[0].features.len() == 4);
    h.run_steps(5);
    let labels: Vec<(String, u32, bool)> = h.state().shell.docs[0]
        .nodes
        .iter()
        .map(|n| (n.label.clone(), n.depth, n.has_children))
        .collect();
    assert!(
        labels.contains(&("First".to_owned(), 1, true)),
        "{labels:?}"
    );
    assert!(labels.contains(&("Boss".to_owned(), 1, true)), "{labels:?}");
    assert!(
        labels.contains(&("First Extrude".to_owned(), 2, false)),
        "{labels:?}"
    );
    assert!(
        labels.contains(&("Boss Sketch".to_owned(), 2, false)),
        "{labels:?}"
    );
    // a parameter changed afterwards rebuilds the inserted features
    call(&h, "param.set", json!({"name": "First_h", "expression": 8}));
    let mut changed = vec![30.0 * 10.0 * 8.0, 12.0 * 10.0 * 7.0];
    changed.sort_by(f64::total_cmp);
    wait_volumes(&mut h, "Boss_h changed", &changed);
    call(&h, "param.set", json!({"name": "First_h", "expression": 5}));
    wait_volumes(&mut h, "Boss_h back", &want);
    // undo and redo: the two changes of the parameter, then the second insertion as one step
    undo(&mut h);
    wait_volumes(&mut h, "h undone once", &changed);
    undo(&mut h);
    wait_volumes(&mut h, "h undone twice", &want);
    undo(&mut h);
    wait_volumes(&mut h, "second undone", &[30.0 * 10.0 * 5.0]);
    redo(&mut h);
    wait_volumes(&mut h, "second again", &want);
    let after = saved_and_reopened(&mut h, &project);
    assert!(same(&after, &want), "{after:?}");
}

#[test]
fn insert_template_on_the_face_selected_in_the_view() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    library_template("Pad");
    let (mut h, project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 100, "b": 100, "c": 10}),
    );
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    // select the top face with a click, then place the template on it
    let top = on_screen(&h, [50.0, 50.0, 10.0]);
    press(&mut h, top);
    manage_button(&mut h, "Insert Template");
    choose(&mut h, "Template", "Pad");
    type_in(&mut h, "Template parameter w", "20");
    type_in(&mut h, "Template parameter d", "10");
    type_in(&mut h, "Template parameter h", "6");
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        "Use selected face for Sketch",
    )
    .click();
    h.run_steps(3);
    ok(&mut h);
    let mut want = vec![100.0 * 100.0 * 10.0, 20.0 * 10.0 * 6.0];
    want.sort_by(f64::total_cmp);
    wait_volumes(&mut h, "the plate and the pad", &want);
    let b = measure(&h, None);
    let pad = b.iter().find(|m| near(m.volume, 1200.0)).unwrap();
    let on_top = (pad.min[2] - 10.0).abs() < 1e-3 || (pad.max[2] - 10.0).abs() < 1e-3;
    assert!(
        on_top && (pad.max[2] - pad.min[2] - 6.0).abs() < 1e-3,
        "{pad:?}"
    );
    undo(&mut h);
    wait_volumes(&mut h, "undo", &[100.0 * 100.0 * 10.0]);
    redo(&mut h);
    wait_volumes(&mut h, "redo", &want);
    let after = saved_and_reopened(&mut h, &project);
    assert!(same(&after, &want), "{after:?}");
}
