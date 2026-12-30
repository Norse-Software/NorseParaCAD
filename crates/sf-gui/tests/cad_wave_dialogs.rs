#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rib, Emboss and Engrave, Scale and the face functions, made from their windows with real
//! pointer events. Faces are picked by clicking in the 3D view; every result is compared with a
//! number worked out here: a rib 2 thick across a gap 20 wide that is 7 tall adds 2 x 20 x 7; an
//! engraved 10 x 5 loop to depth 1.5 takes 75 out of the top; scale 2, 1, 3 of a 10 cube is 6000;
//! deleting the round of a filleted corner gives the sharp box back; a face moved 5 grows the
//! height by 5. Each is opened again from the tree, undone and redone, saved and opened again.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const PI: f64 = std::f64::consts::PI;

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-parity-{}-{n}", std::process::id()));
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

fn press(h: &mut Harness<'static, App>, at: egui::Pos2, modifiers: egui::Modifiers) {
    h.hover_at(at);
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    press(h, at, egui::Modifiers::NONE);
}

/// Where a point of the model is on the screen, in the 3D view as it is now.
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
    // OK is for what the session has tried: wait for the last preview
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

/// Close the window without making anything, once the session has answered the last try (a try
/// that is still running when the test ends keeps the process from ending).
fn cancel(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| !d.inflight)
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    // (a tall dialog held under the view cube scrolls its fields: the field is scrolled into
    // sight first, as a person would)
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .scroll_to_me();
    // (egui scrolls there over a few frames)
    h.run_steps(10);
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
        .scroll_to_me();
    // (egui scrolls there over a few frames)
    h.run_steps(10);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    // the ribbon's button, the highest on the screen: once the part made by a first window is in
    // the tree, its row has the same name ("Rib"), and whether that row is there yet depends on
    // when the session's new picture came, which a busy machine makes later
    let at = h
        .get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .map(|n| n.rect())
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap_or_else(|| panic!("no {label} button"))
        .center();
    click(h, at);
}

/// One body as the part measures it.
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
            let v3 = |k: &str| {
                let a = &b["bbox"][k];
                [0, 1, 2].map(|i| a[i].as_f64().unwrap())
            };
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

fn is_box(m: &Measured, min: [f64; 3], max: [f64; 3]) -> bool {
    (0..3).all(|i| (m.min[i] - min[i]).abs() < 1e-3 && (m.max[i] - max[i]).abs() < 1e-3)
}

/// Wait until the part's bodies satisfy a condition (a change is made on the session and read back).
fn wait_bodies(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&[Measured]) -> bool) {
    let t = Instant::now();
    loop {
        let now = measure(h, None);
        if ok(&now) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: {now:?}"
        );
        h.run_steps(2);
    }
}

fn feature_id(h: &mut Harness<'static, App>, kind: &str) -> i64 {
    let want = kind.to_owned();
    settle(h, "the feature", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == want)
    });
    h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .id
}

fn stored(h: &mut Harness<'static, App>, kind: &str) -> Value {
    let id = feature_id(h, kind);
    call(h, "feature.get", json!({"feature": id}))["result"]["feature"].clone()
}

fn values(h: &Harness<'static, App>) -> serde_json::Map<String, Value> {
    h.state()
        .shell
        .dialog
        .as_ref()
        .expect("a dialog")
        .values
        .clone()
}

/// A double click on a feature in the tree, and the window that opens with it.
fn reopen(h: &mut Harness<'static, App>, kind: &str) {
    h.run_steps(20);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .name
        .clone();
    let row = h
        .get_all_by_label_contains(&name)
        .find(|n| {
            n.rect().left() < 300.0
                && n.rect().top() > 200.0
                && n.accesskit_node().role() == egui::accesskit::Role::Button
        })
        .unwrap_or_else(|| panic!("the row of {name}"));
    let at = row.rect().center();
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
    }
    h.run_steps(2);
    settle(h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
}

/// The n-th "Add selected face" button (a dialog with several face fields has several).
fn add_face(h: &mut Harness<'static, App>, n: usize) {
    let nodes: Vec<_> = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .collect();
    nodes
        .get(n)
        .unwrap_or_else(|| panic!("face button {n} of {}", nodes.len()))
        .scroll_to_me();
    drop(nodes);
    h.run_steps(10);
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .nth(n)
        .unwrap()
        .click();
    h.run_steps(3);
}

fn undo(h: &mut Harness<'static, App>) {
    h.state_mut().shell.run_command("Undo");
    h.run_steps(3);
}

fn redo(h: &mut Harness<'static, App>) {
    h.state_mut().shell.run_command("Redo");
    h.run_steps(3);
}

/// Save the part, open the file as a second document and measure it there.
fn saved_and_reopened(h: &mut Harness<'static, App>, project: &std::path::Path) -> Vec<Measured> {
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": "parity.sforge", "overwrite": true}),
    );
    let path = project.join("parity.sforge");
    let opened = call(h, "document.open", json!({"path": path.to_string_lossy()}));
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let m = measure(h, Some(&other));
    call(h, "document.close", json!({"doc": other, "discard": true}));
    m
}

// ------------------------------------------------------------------ helpers of this file

fn surface_tab() -> usize {
    sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "Surface")
        .unwrap()
}

fn volume(h: &Harness<'static, App>) -> f64 {
    measure(h, None).iter().map(|m| m.volume).sum()
}

fn faces_of_first_body(h: &Harness<'static, App>) -> u64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["faces"]
        .as_u64()
        .unwrap()
}

/// Wait until the whole part has this volume.
fn wait_volume(h: &mut Harness<'static, App>, what: &str, want: f64) {
    let t = Instant::now();
    loop {
        let now = volume(h);
        if near(now, want) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: volume {now}, wanted {want}"
        );
        h.run_steps(2);
    }
}

fn box_part(h: &mut Harness<'static, App>, a: f64, b: f64, c: f64) {
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": a, "b": b, "c": c}),
    );
    settle(h, "the box", |app| !app.shell.docs[0].bodies.is_empty());
    fit(h);
}

fn undo_redo_round_trip(
    h: &mut Harness<'static, App>,
    project: &std::path::Path,
    before: f64,
    after: f64,
) {
    undo(h);
    wait_volume(h, "undo", before);
    redo(h);
    wait_volume(h, "redo", after);
    let m = saved_and_reopened(h, project);
    assert!(
        near(m.iter().map(|b| b.volume).sum::<f64>(), after),
        "{m:?}"
    );
}

// ------------------------------------------------------------------ rib

const GAP_BASE: f64 = 60.0 * 20.0 * 5.0 + 2.0 * 20.0 * 20.0 * 15.0;

/// A floor with two walls 20 apart (the gap is 20 wide and 15 deep) and a line across the gap at
/// z = 12, on the XZ plane (u = x, v = z).
fn gap_with_a_line() -> (Harness<'static, App>, std::path::PathBuf) {
    let (mut h, project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 60, "b": 20, "c": 5}),
    );
    for x in [0, 40] {
        call(
            &h,
            "feature.add_primitive",
            json!({"a": 20, "b": 20, "c": 20, "origin": [x, 0, 0]}),
        );
    }
    let s = call(&h, "sketch.new", json!({"plane": "XZ"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": s, "from": [20, 12], "to": [40, 12]}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    wait_bodies(&mut h, "the gap", |b| {
        b.len() == 1 && near(b[0].volume, GAP_BASE)
    });
    fit(&mut h);
    (h, project)
}

#[test]
fn a_rib_2_thick_across_a_gap_20_wide_and_7_tall_adds_280_and_survives_every_round_trip() {
    let (mut h, project) = gap_with_a_line();
    button(&mut h, 1, "Rib");
    choose(&mut h, "Thickness", "On the other side (flush)");
    type_in(&mut h, "Thickness (mm)", "2");
    ok(&mut h);
    wait_volume(&mut h, "the rib", GAP_BASE + 2.0 * 20.0 * 7.0);
    let b = measure(&h, None);
    assert_eq!(b.len(), 1, "the rib is joined to the body: {b:?}");
    assert!(is_box(&b[0], [0.0; 3], [60.0, 20.0, 20.0]), "{b:?}");
    let f = stored(&mut h, "rib");
    assert_eq!(f["placement"], json!("reverse"));
    assert_eq!(f["extent"], json!("to_body"));

    // the window opens again with what it was made from; the thickness is changed to 3
    reopen(&mut h, "rib");
    assert_eq!(values(&h)["thickness"], json!("2"));
    assert_eq!(values(&h)["placement"], json!("reverse"));
    type_in(&mut h, "Thickness (mm)", "3");
    ok(&mut h);
    wait_volume(&mut h, "thicker", GAP_BASE + 3.0 * 20.0 * 7.0);
    undo_redo_round_trip(
        &mut h,
        &project,
        GAP_BASE + 2.0 * 20.0 * 7.0,
        GAP_BASE + 3.0 * 20.0 * 7.0,
    );
}

#[test]
fn a_rib_by_a_distance_adds_thickness_times_gap_times_that_distance_and_cancel_changes_nothing() {
    let (mut h, _) = gap_with_a_line();
    button(&mut h, 1, "Rib");
    choose(&mut h, "Thickness", "On the other side (flush)");
    choose(&mut h, "Direction", "One way along the sketch plane");
    choose(&mut h, "Extent", "A distance");
    type_in(&mut h, "Distance (mm)", "3");
    ok(&mut h);
    // one way is up from z = 12: 2 x 20 x 3
    wait_volume(&mut h, "the web by distance", GAP_BASE + 2.0 * 20.0 * 3.0);
    // a second window, cancelled
    button(&mut h, 1, "Rib");
    type_in(&mut h, "Thickness (mm)", "9");
    cancel(&mut h);
    assert!(near(volume(&h), GAP_BASE + 2.0 * 20.0 * 3.0));
}

// ------------------------------------------------------------------ emboss and engrave

const BOX_40_30_20: f64 = 40.0 * 30.0 * 20.0;

fn box_and_loop() -> (Harness<'static, App>, std::path::PathBuf) {
    let (mut h, p) = window();
    box_part(&mut h, 40.0, 30.0, 20.0);
    // a loop of 10 x 5 at (5, 5) on the XY plane
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [5, 5], "corner2": [15, 10]}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    (h, p)
}

#[test]
fn engraving_a_10_by_5_loop_to_depth_1_5_takes_75_out_of_the_top_and_follows_every_round_trip() {
    let (mut h, project) = box_and_loop();
    let top = on_screen(&h, [10.0, 7.5, 20.0]);
    click(&mut h, top);
    button(&mut h, 1, "Emboss");
    add_face(&mut h, 0);
    type_in(&mut h, "Depth (mm)", "1.5");
    choose(&mut h, "Relief", "Sunk into the face (engrave)");
    ok(&mut h);
    wait_volume(&mut h, "the engraving", BOX_40_30_20 - 50.0 * 1.5);
    let b = measure(&h, None);
    assert!(is_box(&b[0], [0.0; 3], [40.0, 30.0, 20.0]), "{b:?}");
    assert_eq!(stored(&mut h, "emboss")["mode"], json!("engrave"));

    // changed to raised, 2 deep: 50 x 2 on top, and the box is 2 taller there
    reopen(&mut h, "emboss");
    assert_eq!(values(&h)["mode"], json!("engrave"));
    choose(&mut h, "Relief", "Raised from the face (emboss)");
    type_in(&mut h, "Depth (mm)", "2");
    ok(&mut h);
    wait_volume(&mut h, "the raised shape", BOX_40_30_20 + 50.0 * 2.0);
    let b = measure(&h, None);
    assert!(is_box(&b[0], [0.0; 3], [40.0, 30.0, 22.0]), "{b:?}");
    undo_redo_round_trip(
        &mut h,
        &project,
        BOX_40_30_20 - 50.0 * 1.5,
        BOX_40_30_20 + 50.0 * 2.0,
    );
}

// ------------------------------------------------------------------ scale and stretch

#[test]
fn scale_2_1_3_of_a_10_cube_has_a_volume_of_6000_and_a_box_20_by_10_by_30() {
    let (mut h, project) = window();
    box_part(&mut h, 10.0, 10.0, 10.0);
    button(&mut h, surface_tab(), "Scale");
    choose(&mut h, "Scale", "A different factor on each axis");
    type_in(&mut h, "Factor along X", "2");
    type_in(&mut h, "Factor along Z", "3");
    ok(&mut h);
    wait_volume(&mut h, "the scaled box", 6000.0);
    let b = measure(&h, None);
    assert!(is_box(&b[0], [0.0; 3], [20.0, 10.0, 30.0]), "{b:?}");
    assert_eq!(stored(&mut h, "scale")["mode"], json!("axes"));

    // stretched instead: 2.5 along Z about the middle
    reopen(&mut h, "scale");
    choose(&mut h, "Scale", "Along one axis only (stretch)");
    type_in(&mut h, "Factor", "2.5");
    choose(&mut h, "About", "The middle of the bodies");
    ok(&mut h);
    wait_volume(&mut h, "the stretched box", 2500.0);
    let b = measure(&h, None);
    assert!(is_box(&b[0], [0.0, 0.0, -7.5], [10.0, 10.0, 17.5]), "{b:?}");
    undo_redo_round_trip(&mut h, &project, 6000.0, 2500.0);
}

// ------------------------------------------------------------------ face functions

#[test]
fn deleting_the_round_of_a_filleted_corner_gives_the_sharp_box_back() {
    let (mut h, project) = window();
    box_part(&mut h, 10.0, 10.0, 10.0);
    call(
        &h,
        "feature.add_fillet",
        json!({"edges": [{"near": [10, 0, 5]}], "radius": 2}),
    );
    let cut = (1.0 - PI / 4.0) * 4.0 * 10.0;
    wait_volume(&mut h, "the fillet", 1000.0 - cut);
    h.run_steps(10);
    fit(&mut h);
    // the round at the front right: the point of the arc on the diagonal
    let k = 2.0 - 2.0 * std::f64::consts::FRAC_1_SQRT_2;
    let round = on_screen(&h, [10.0 - k, k, 5.0]);
    click(&mut h, round);
    button(&mut h, surface_tab(), "Delete Face");
    add_face(&mut h, 0);
    ok(&mut h);
    wait_volume(&mut h, "the healed corner", 1000.0);
    assert_eq!(faces_of_first_body(&h), 6);
    undo_redo_round_trip(&mut h, &project, 1000.0 - cut, 1000.0);
}

#[test]
fn moving_the_top_of_a_box_5_up_grows_the_height_and_a_negative_distance_goes_in() {
    let (mut h, project) = window();
    box_part(&mut h, 40.0, 30.0, 20.0);
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, top);
    button(&mut h, surface_tab(), "Move Face");
    add_face(&mut h, 0);
    type_in(&mut h, "Distance (mm)", "5");
    ok(&mut h);
    wait_volume(&mut h, "the moved face", 40.0 * 30.0 * 25.0);
    let b = measure(&h, None);
    assert!(is_box(&b[0], [0.0; 3], [40.0, 30.0, 25.0]), "{b:?}");
    reopen(&mut h, "face_edit");
    assert_eq!(values(&h)["distance"], json!("5"));
    type_in(&mut h, "Distance (mm)", "-4");
    ok(&mut h);
    wait_volume(&mut h, "the face moved in", 40.0 * 30.0 * 16.0);
    undo_redo_round_trip(&mut h, &project, 40.0 * 30.0 * 25.0, 40.0 * 30.0 * 16.0);
}

#[test]
fn replacing_the_lower_step_by_the_level_of_the_upper_one_fills_the_step() {
    let (mut h, project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 10}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 20, "b": 30, "c": 10, "origin": [0, 0, 10]}),
    );
    wait_volume(&mut h, "the steps", 12000.0 + 6000.0);
    // the picture follows the session a little later: fit until the highest corner is in view
    let t = Instant::now();
    loop {
        h.run_steps(5);
        fit(&mut h);
        let rect = h.state().shell.viewport_rects[&0];
        let cam = h.state().shell.docs[0].camera;
        let seen = [[10.0, 15.0, 20.0], [30.0, 15.0, 10.0]].iter().all(|p| {
            cam.project(*p, f64::from(rect.width()), f64::from(rect.height()))
                .is_some()
        });
        if seen
            && h.state().shell.docs[0]
                .bodies
                .iter()
                .any(|b| b.name == "Solid1")
        {
            break;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the picture of the steps: {cam:?} {rect:?}"
        );
    }
    let lower = on_screen(&h, [30.0, 15.0, 10.0]);
    click(&mut h, lower);
    button(&mut h, surface_tab(), "Replace Face");
    add_face(&mut h, 0);
    let upper = on_screen(&h, [10.0, 15.0, 20.0]);
    click(&mut h, upper);
    add_face(&mut h, 1);
    ok(&mut h);
    wait_volume(&mut h, "the filled step", 40.0 * 30.0 * 20.0);
    assert_eq!(faces_of_first_body(&h), 6);
    undo_redo_round_trip(&mut h, &project, 18000.0, 24000.0);
}

#[test]
fn splitting_the_top_by_a_plane_makes_seven_faces_and_keeps_the_volume() {
    let (mut h, project) = window();
    box_part(&mut h, 40.0, 30.0, 20.0);
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, top);
    button(&mut h, surface_tab(), "Split Face");
    add_face(&mut h, 0);
    choose(&mut h, "Split by", "A plane");
    choose(&mut h, "Plane", "YZ plane");
    type_in(&mut h, "Plane offset (mm)", "15");
    ok(&mut h);
    settle(&mut h, "the split", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "face_edit")
    });
    let t = Instant::now();
    while faces_of_first_body(&h) != 7 {
        assert!(t.elapsed() < Duration::from_secs(20), "seven faces");
        h.run_steps(2);
    }
    assert!(near(volume(&h), BOX_40_30_20));
    undo(&mut h);
    let t = Instant::now();
    while faces_of_first_body(&h) != 6 {
        assert!(t.elapsed() < Duration::from_secs(20), "undone");
        h.run_steps(2);
    }
    redo(&mut h);
    let t = Instant::now();
    while faces_of_first_body(&h) != 7 {
        assert!(t.elapsed() < Duration::from_secs(20), "redone");
        h.run_steps(2);
    }
    let m = saved_and_reopened(&mut h, &project);
    assert!(near(m[0].volume, BOX_40_30_20));
}

// ------------------------------------------------------------------ tooltips

#[test]
fn every_new_button_has_a_short_and_a_long_tip_and_every_field_tip_names_a_field_of_its_window() {
    for b in [
        "Rib",
        "Emboss",
        "Scale",
        "Delete Face",
        "Move Face",
        "Replace Face",
        "Split Face",
        "Rotate Face",
        "Bend Part",
    ] {
        let (short, long) = sf_gui::tips::tip(b).unwrap_or_else(|| panic!("{b} has no tip"));
        assert!(long.len() > short.len(), "{b}");
        assert!(
            sf_gui::featuredlg::spec_for(b).is_some(),
            "{b} has no window"
        );
    }
    let mut seen = 0;
    for (key, _, _) in sf_gui::tips::TIPS {
        let Some(rest) = key.strip_prefix("field:") else {
            continue;
        };
        let Some((kind, field)) = rest.rsplit_once('.') else {
            continue;
        };
        if ![
            "rib",
            "emboss",
            "scale",
            "face_edit:move",
            "face_edit:split",
            "face_edit:rotate",
            "bend_body",
            "pattern",
        ]
        .contains(&kind)
        {
            continue;
        }
        let spec = sf_gui::featuredlg::SPECS
            .iter()
            .chain(sf_gui::wavespecs::WAVE_SPECS)
            .find(|s| s.feature_type == kind)
            .unwrap_or_else(|| panic!("{key}: no window of kind {kind}"));
        assert!(spec.fields.iter().any(|f| f.key == field), "{key}");
        seen += 1;
    }
    assert!(seen >= 11 + 6 + 2, "{seen} field tips");
}

// ------------------------------------------------------------------ wave 4: lifted limits

fn add_edge(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn three_d_tab() -> usize {
    sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "3D Model")
        .unwrap()
}

/// A plate 60 x 20 x 10 with a round boss (radius `rb` = 3, 5 tall) on it at x = 10, y = 10.
fn plate_with_boss(h: &mut Harness<'static, App>) {
    call(h, "param.set", json!({"name": "rb", "expression": "3"}));
    call(
        h,
        "feature.add_primitive",
        json!({"a": 60, "b": 20, "c": 10}),
    );
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": "rb", "b": 5, "origin": [10, 10, 10]}),
    );
    wait_volume(h, "the boss", 12000.0 + PI * 9.0 * 5.0);
    fit_on(h, &[[0.0, 0.0, 0.0], [60.0, 20.0, 15.0]]);
}

/// Fit the view until these points of the model are inside it (the picture follows the session a
/// little later than the measurements do).
fn fit_on(h: &mut Harness<'static, App>, points: &[[f64; 3]]) {
    let t = Instant::now();
    loop {
        h.run_steps(5);
        fit(h);
        let rect = h.state().shell.viewport_rects[&0];
        let cam = h.state().shell.docs[0].camera;
        let inside = points.iter().all(|p| {
            cam.project(*p, f64::from(rect.width()), f64::from(rect.height()))
                .is_some_and(|(x, y, _)| {
                    x > 0.0
                        && y > 0.0
                        && x < f64::from(rect.width())
                        && y < f64::from(rect.height())
                })
        });
        if inside && !h.state().shell.docs[0].bodies.is_empty() {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the picture of the part"
        );
    }
}

#[test]
fn a_pattern_of_a_picked_face_copies_the_boss_that_made_it_and_follows_its_radius() {
    let (mut h, project) = window();
    plate_with_boss(&mut h);
    let boss = |r: f64| PI * r * r * 5.0;
    button(&mut h, three_d_tab(), "Rectangular Pattern");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Pick faces instead")
        .click();
    h.run_steps(3);
    // the top of the boss, picked in the view while the window is open
    let top = on_screen(&h, [10.0, 10.0, 15.0]);
    click(&mut h, top);
    add_face(&mut h, 0);
    type_in(&mut h, "Copies in the first direction", "3");
    type_in(&mut h, "Distance, first direction (mm)", "20");
    ok(&mut h);
    wait_volume(&mut h, "three bosses", 12000.0 + 3.0 * boss(3.0));
    let f = stored(&mut h, "pattern");
    assert_eq!(f["refs"].as_array().map(Vec::len), Some(1), "{f}");
    assert!(f["parents"].as_array().is_none_or(Vec::is_empty), "{f}");
    // the boss grows: the face is found again, the copies follow
    call(&h, "param.set", json!({"name": "rb", "expression": "4"}));
    wait_volume(&mut h, "three larger bosses", 12000.0 + 3.0 * boss(4.0));
    // the window opens again on the faces
    reopen(&mut h, "pattern");
    assert_eq!(values(&h)["source"], json!("faces"));
    type_in(&mut h, "Copies in the first direction", "2");
    ok(&mut h);
    wait_volume(&mut h, "two bosses", 12000.0 + 2.0 * boss(4.0));
    undo_redo_round_trip(
        &mut h,
        &project,
        12000.0 + 3.0 * boss(4.0),
        12000.0 + 2.0 * boss(4.0),
    );
}

#[test]
fn moving_a_top_beside_a_chamfer_lets_the_chamfer_run_on() {
    let (mut h, project) = window();
    box_part(&mut h, 40.0, 30.0, 20.0);
    call(
        &h,
        "feature.add_chamfer",
        json!({"edges": [{"near": [40, 15, 20]}], "distance": 3}),
    );
    let want = |d: f64| 30.0 * (40.0 * (20.0 + d) - (3.0 + d).powi(2) / 2.0);
    wait_volume(&mut h, "the chamfer", want(0.0));
    fit_on(&mut h, &[[0.0, 0.0, 0.0], [40.0, 30.0, 20.0]]);
    let top = on_screen(&h, [15.0, 15.0, 20.0]);
    click(&mut h, top);
    button(&mut h, surface_tab(), "Move Face");
    add_face(&mut h, 0);
    type_in(&mut h, "Distance (mm)", "2");
    ok(&mut h);
    wait_volume(&mut h, "the moved top", want(2.0));
    undo_redo_round_trip(&mut h, &project, want(0.0), want(2.0));
}

#[test]
fn turning_the_top_about_its_front_edge_adds_the_wedge() {
    let (mut h, project) = window();
    box_part(&mut h, 40.0, 30.0, 20.0);
    let wedge = |deg: f64| 40.0 * 30.0 * 30.0 / 2.0 * f64::tan(deg.to_radians());
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, top);
    button(&mut h, surface_tab(), "Rotate Face");
    add_face(&mut h, 0);
    // OK waits for the edge
    h.get_by_label("Choose: Turn about the edge.");
    let edge = on_screen(&h, [20.0, 0.0, 20.0]);
    click(&mut h, edge);
    add_edge(&mut h);
    type_in(&mut h, "Angle (degrees)", "10");
    ok(&mut h);
    wait_volume(&mut h, "the turned top", BOX_40_30_20 + wedge(10.0));
    let b = measure(&h, None);
    let high = 20.0 + 30.0 * f64::tan(10f64.to_radians());
    assert!((b[0].max[2] - high).abs() < 1e-3, "{b:?}");
    reopen(&mut h, "face_edit");
    assert_eq!(values(&h)["angle"], json!("10"));
    assert_eq!(values(&h)["axis_edge"], json!("kept"));
    type_in(&mut h, "Angle (degrees)", "-5");
    ok(&mut h);
    wait_volume(&mut h, "sunk", BOX_40_30_20 - wedge(5.0));
    undo_redo_round_trip(
        &mut h,
        &project,
        BOX_40_30_20 + wedge(10.0),
        BOX_40_30_20 - wedge(5.0),
    );
}

#[test]
fn the_end_of_a_box_replaced_by_a_round_face_bulges_to_it() {
    let (mut h, project) = window();
    box_part(&mut h, 40.0, 30.0, 20.0);
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 50, "b": 10, "origin": [-5, 15, -30], "operation": "new"}),
    );
    wait_bodies(&mut h, "the drum", |b| b.len() == 2);
    let t = Instant::now();
    while h.state().shell.docs[0].bodies.len() < 2 {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the drum in the view"
        );
        h.run_steps(2);
    }
    fit_on(
        &mut h,
        &[
            [40.0, 15.0, 10.0],
            [-55.0, -35.0, -30.0],
            [45.0, 65.0, 20.0],
        ],
    );
    let end = on_screen(&h, [40.0, 15.0, 10.0]);
    click(&mut h, end);
    button(&mut h, surface_tab(), "Replace Face");
    add_face(&mut h, 0);
    let a = -std::f64::consts::FRAC_PI_4;
    let drum = on_screen(&h, [-5.0 + 50.0 * a.cos(), 15.0 + 50.0 * a.sin(), -25.0]);
    click(&mut h, drum);
    add_face(&mut h, 1);
    ok(&mut h);
    let (r, half): (f64, f64) = (50.0, 15.0);
    let arc = half * (r * r - half * half).sqrt() + r * r * (half / r).asin();
    let want = BOX_40_30_20 + 20.0 * (arc - 45.0 * 30.0);
    let t = Instant::now();
    loop {
        let b = measure(&h, None);
        if (b[0].volume - want).abs() < 1e-3 * want {
            assert!((b[0].max[0] - 45.0).abs() < 1e-3, "{b:?}");
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "the bulge: {b:?}");
        h.run_steps(2);
    }
    undo(&mut h);
    wait_bodies(&mut h, "undone", |b| near(b[0].volume, BOX_40_30_20));
    redo(&mut h);
    wait_bodies(&mut h, "redone", |b| {
        (b[0].volume - want).abs() < 1e-3 * want
    });
    let m = saved_and_reopened(&mut h, &project);
    assert!((m[0].volume - want).abs() < 1e-3 * want, "{m:?}");
}

#[test]
fn the_round_side_of_a_cylinder_is_split_by_a_plane() {
    let (mut h, project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 20}),
    );
    let vol = PI * 100.0 * 20.0;
    wait_volume(&mut h, "the cylinder", vol);
    fit_on(&mut h, &[[-10.0, -10.0, 0.0], [10.0, 10.0, 20.0]]);
    let before = faces_of_first_body(&h);
    let a = -std::f64::consts::FRAC_PI_4;
    let side = on_screen(&h, [10.0 * a.cos(), 10.0 * a.sin(), 14.0]);
    click(&mut h, side);
    button(&mut h, surface_tab(), "Split Face");
    add_face(&mut h, 0);
    choose(&mut h, "Split by", "A plane");
    choose(&mut h, "Plane", "XY plane");
    type_in(&mut h, "Plane offset (mm)", "8");
    ok(&mut h);
    let t = Instant::now();
    while faces_of_first_body(&h) <= before {
        assert!(t.elapsed() < Duration::from_secs(20), "the split");
        h.run_steps(2);
    }
    let split = faces_of_first_body(&h);
    assert!(near(volume(&h), vol));
    // the lower band is 8 tall: 2 pi r 8
    let bands = call(&h, "model.faces", json!({"where": {"type": "cylinder"}}))["result"]["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["area"].as_f64().unwrap())
        .collect::<Vec<_>>();
    assert!(
        bands.iter().any(|x| near(*x, 2.0 * PI * 10.0 * 8.0)),
        "{bands:?}"
    );
    undo(&mut h);
    let t = Instant::now();
    while faces_of_first_body(&h) != before {
        assert!(t.elapsed() < Duration::from_secs(20), "undone");
        h.run_steps(2);
    }
    redo(&mut h);
    let t = Instant::now();
    while faces_of_first_body(&h) != split {
        assert!(t.elapsed() < Duration::from_secs(20), "redone");
        h.run_steps(2);
    }
    let m = saved_and_reopened(&mut h, &project);
    assert!(near(m[0].volume, vol));
}

#[test]
fn a_plate_bent_90_degrees_about_a_sketch_line_follows_pappus_and_every_round_trip() {
    let (mut h, project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 100, "b": 20, "c": 10}),
    );
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": s, "from": [50, -5], "to": [50, 25]}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    wait_volume(&mut h, "the plate", 20000.0);
    // the bottom keeps its length; the 20 x 10 section has its middle 5 towards the axis
    let pappus = |r: f64, deg: f64| {
        let a = deg.to_radians();
        20000.0 - 200.0 * r * a + 200.0 * a * (r - 5.0)
    };
    button(&mut h, surface_tab(), "Bend Part");
    type_in(&mut h, "Radius at the sketch plane (mm)", "20");
    ok(&mut h);
    wait_volume(&mut h, "the bend", pappus(20.0, 90.0));
    let b = measure(&h, None);
    let leg = 50.0 - 20.0 * PI / 2.0;
    assert!((b[0].max[0] - 70.0).abs() < 1e-3, "{b:?}");
    assert!((b[0].max[2] - (20.0 + leg)).abs() < 1e-3, "{b:?}");
    reopen(&mut h, "bend_body");
    assert_eq!(values(&h)["radius"], json!("20"));
    type_in(&mut h, "Angle (degrees)", "45");
    ok(&mut h);
    wait_volume(&mut h, "45 degrees", pappus(20.0, 45.0));
    // the other way: down from the bottom, the section's middle 5 further from the axis
    reopen(&mut h, "bend_body");
    tick(&mut h, "Bend the other way (behind the sketch plane)");
    ok(&mut h);
    let down = 20000.0 - 200.0 * 20.0 * PI / 4.0 + 200.0 * (PI / 4.0) * 25.0;
    wait_volume(&mut h, "bent down", down);
    undo_redo_round_trip(&mut h, &project, pappus(20.0, 45.0), down);
}

#[test]
fn a_fillet_between_a_top_and_a_side_with_a_chamfer_between_them_rounds_across_it() {
    let (mut h, project) = window();
    box_part(&mut h, 40.0, 30.0, 20.0);
    call(
        &h,
        "feature.add_chamfer",
        json!({"edges": [{"near": [40, 15, 20]}], "distance": 4}),
    );
    let chamfered = BOX_40_30_20 - 8.0 * 30.0;
    wait_volume(&mut h, "the chamfer", chamfered);
    fit_on(&mut h, &[[0.0, 0.0, 0.0], [40.0, 30.0, 20.0]]);
    button(&mut h, three_d_tab(), "Fillet");
    choose(&mut h, "Fillet type", "Between two faces");
    let top = on_screen(&h, [15.0, 15.0, 20.0]);
    click(&mut h, top);
    add_face(&mut h, 0);
    let side = on_screen(&h, [40.0, 15.0, 6.0]);
    click(&mut h, side);
    add_face(&mut h, 1);
    type_in(&mut h, "Radius (mm)", "6");
    ok(&mut h);
    let want = BOX_40_30_20 - (1.0 - PI / 4.0) * 36.0 * 30.0;
    wait_volume(&mut h, "the round across the chamfer", want);
    assert_eq!(faces_of_first_body(&h), 7);
    undo_redo_round_trip(&mut h, &project, chamfered, want);
}
