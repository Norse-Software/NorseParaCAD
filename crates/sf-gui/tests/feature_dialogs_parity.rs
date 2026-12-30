#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The variants of Extrude, Shell, Fillet and the Combine feature, made from their windows with
//! real pointer events. Faces are picked by clicking in the 3D view; every result is compared
//! with a number worked out here: a symmetric 20 x 10 prism of 30 is 6000 and reaches from z = -15
//! to 15; two distances reach d1 up and d2 down; an extrusion up to a face ends in that face's
//! plane; a shell's volume is the outer box less the inner one; a full round takes a strip `w`
//! wide less a half disc of radius `w/2`; a combine adds, takes away or keeps the overlap.
//! Each is opened again from the tree, undone and redone, saved and opened again.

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

/// A tall dialog held under the view cube scrolls its fields: the control (the `n`th with this
/// role and label) is scrolled into sight first, as a person would, before it is clicked.
fn into_sight(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str, n: usize) {
    if let Some(node) = h.query_all_by_role_and_label(role, label).nth(n) {
        node.scroll_to_me();
    }
    // (egui scrolls there over a few frames)
    h.run_steps(10);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    into_sight(h, egui::accesskit::Role::TextInput, label, 0);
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
    // (Operation is a row of picture buttons, named "Operation: <what it does>")
    let picture = format!("{list}: {entry}");
    if h.query_by_role_and_label(egui::accesskit::Role::Button, &picture)
        .is_some()
    {
        h.get_by_role_and_label(egui::accesskit::Role::Button, &picture)
            .scroll_to_me();
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::Button, &picture)
            .click();
        h.run_steps(3);
        return;
    }
    into_sight(h, egui::accesskit::Role::ComboBox, list, 0);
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
    into_sight(h, egui::accesskit::Role::CheckBox, label, 0);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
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

/// A rectangle sketch on the XY plane, 20 x 10 from the origin; its feature number.
fn rect_sketch(h: &mut Harness<'static, App>, w: f64, d: f64) -> i64 {
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [0, 0], "corner2": [w, d]}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    s
}

/// The n-th "Add selected face" button (a dialog with several face fields has several).
fn add_face(h: &mut Harness<'static, App>, n: usize) {
    into_sight(h, egui::accesskit::Role::Button, "Add selected face", n);
    let nodes: Vec<_> = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .collect();
    nodes
        .get(n)
        .unwrap_or_else(|| panic!("face button {n} of {}", nodes.len()))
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

// ------------------------------------------------------------------ extrude

#[test]
fn a_symmetric_extrude_of_20_by_10_by_30_reaches_from_minus_15_to_15_and_survives_every_round_trip()
{
    let (mut h, project) = window();
    rect_sketch(&mut h, 20.0, 10.0);
    button(&mut h, 1, "Extrude");
    choose(&mut h, "Extent", "A distance, half each way");
    type_in(&mut h, "Distance (mm)", "30");
    ok(&mut h);
    wait_bodies(&mut h, "the prism", |b| {
        b.len() == 1 && near(b[0].volume, 6000.0)
    });
    let b = measure(&h, None);
    assert!(
        is_box(&b[0], [0.0, 0.0, -15.0], [20.0, 10.0, 15.0]),
        "{b:?}"
    );
    assert_eq!(stored(&mut h, "extrude")["extent"], json!("symmetric"));

    // the window opens again with what it was made from; Cancel changes nothing
    reopen(&mut h, "extrude");
    assert_eq!(values(&h)["extent"], json!("symmetric"));
    assert_eq!(values(&h)["distance"], json!("30"));
    // and is changed to two distances: 30 up and 5 down
    choose(&mut h, "Extent", "Two distances");
    type_in(&mut h, "Second distance (mm)", "5");
    ok(&mut h);
    wait_bodies(&mut h, "two distances", |b| {
        b.len() == 1 && near(b[0].volume, 200.0 * 35.0)
    });
    let b = measure(&h, None);
    assert!(is_box(&b[0], [0.0, 0.0, -5.0], [20.0, 10.0, 30.0]), "{b:?}");

    undo(&mut h);
    wait_bodies(&mut h, "undo", |b| {
        b.len() == 1 && near(b[0].volume, 6000.0)
    });
    redo(&mut h);
    wait_bodies(&mut h, "redo", |b| {
        b.len() == 1 && near(b[0].volume, 7000.0)
    });

    let m = saved_and_reopened(&mut h, &project);
    assert!(
        near(m[0].volume, 7000.0) && is_box(&m[0], [0.0, 0.0, -5.0], [20.0, 10.0, 30.0]),
        "{m:?}"
    );
}

#[test]
fn two_distances_with_a_taper_on_each_side_have_the_volume_of_two_leaning_prisms() {
    let (mut h, _) = window();
    rect_sketch(&mut h, 20.0, 10.0);
    button(&mut h, 1, "Extrude");
    choose(&mut h, "Extent", "Two distances");
    type_in(&mut h, "Distance (mm)", "10");
    type_in(&mut h, "Second distance (mm)", "4");
    type_in(&mut h, "Taper angle (degrees)", "5");
    type_in(&mut h, "Taper of the second side", "-3");
    ok(&mut h);
    // the section of a 20 x 10 rectangle offset outward by s is A + P*s + 4*s^2 and s grows
    // as z*tan(angle): the volume is the integral of that over the depth
    let prism = |d: f64, deg: f64| {
        let t = deg.to_radians().tan();
        200.0 * d + 60.0 * t * d * d / 2.0 + 4.0 * t * t * d * d * d / 3.0
    };
    let want = prism(10.0, 5.0) + prism(4.0, -3.0);
    wait_bodies(&mut h, "the leaning prisms", |b| {
        b.len() == 1 && near(b[0].volume, want)
    });
    let s = stored(&mut h, "extrude");
    assert_eq!(
        (s["taper"].clone(), s["taper2"].clone()),
        (json!("5"), json!("-3"))
    );
}

#[test]
fn an_extrusion_up_to_a_face_ends_in_the_plane_of_that_face() {
    let (mut h, _) = window();
    // a block floating at z = 30 ... 40 and a round profile on the XY plane
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 10, "origin": [0, 0, 30]}),
    );
    settle(&mut h, "the block", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [20, 15], "radius": 4}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    // pick the top of the block, then ask for an extrusion up to it
    let top = on_screen(&h, [20.0, 15.0, 40.0]);
    click(&mut h, top);
    button(&mut h, 1, "Extrude");
    choose(&mut h, "Extent", "Up to a face");
    add_face(&mut h, 0);
    choose(&mut h, "Operation", "Make a separate body");
    ok(&mut h);
    wait_bodies(&mut h, "the column", |b| b.len() == 2);
    let b = measure(&h, None);
    assert!(near(b[1].volume, PI * 16.0 * 40.0), "{b:?}");
    assert!(
        is_box(&b[1], [16.0, 11.0, 0.0], [24.0, 19.0, 40.0]),
        "{b:?}"
    );
    assert_eq!(stored(&mut h, "extrude")["extent"], json!("to_face"));
    // the end face is kept by what it is, so the block can grow and the column follows
    call(
        &h,
        "feature.update",
        json!({"feature": 1, "set": {"c": 25}}),
    );
    wait_bodies(&mut h, "the taller block", |b| {
        b.len() == 2 && is_box(&b[1], [16.0, 11.0, 0.0], [24.0, 19.0, 55.0])
    });
}

// ------------------------------------------------------------------ shell

fn box_40_30_20() -> (Harness<'static, App>, std::path::PathBuf) {
    let (mut h, p) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    (h, p)
}

#[test]
fn a_shell_on_the_outside_keeps_the_box_as_the_hollow_and_grows_the_wall_around_it() {
    let (mut h, project) = box_40_30_20();
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, top);
    button(&mut h, 1, "Shell");
    choose(&mut h, "Wall on", "Outside (the inside stays)");
    add_face(&mut h, 0);
    ok(&mut h);
    // the grown box (44 x 34, from z = -2 up to the open top at z = 20) less the old one
    let want = 44.0 * 34.0 * 22.0 - 24000.0;
    wait_bodies(&mut h, "the outer wall", |b| {
        b.len() == 1 && near(b[0].volume, want)
    });
    let b = measure(&h, None);
    assert!(
        is_box(&b[0], [-2.0, -2.0, -2.0], [42.0, 32.0, 20.0]),
        "{b:?}"
    );
    assert_eq!(stored(&mut h, "shell")["direction"], json!("outward"));

    reopen(&mut h, "shell");
    assert_eq!(values(&h)["direction"], json!("outward"));
    choose(&mut h, "Wall on", "Both sides, half each way");
    type_in(&mut h, "Wall thickness (mm)", "4");
    ok(&mut h);
    // 2 out and 2 in: the outer box above, the inner one is 36 x 26, from z = 2 up
    let both = 44.0 * 34.0 * 22.0 - 36.0 * 26.0 * 18.0;
    wait_bodies(&mut h, "the centred wall", |b| {
        b.len() == 1 && near(b[0].volume, both)
    });

    undo(&mut h);
    wait_bodies(&mut h, "undo", |b| b.len() == 1 && near(b[0].volume, want));
    redo(&mut h);
    wait_bodies(&mut h, "redo", |b| b.len() == 1 && near(b[0].volume, both));
    let m = saved_and_reopened(&mut h, &project);
    assert!(near(m[0].volume, both), "{m:?}");
}

#[test]
fn one_face_with_a_wall_of_its_own_makes_that_wall_thicker_and_the_rest_the_normal_thickness() {
    let (mut h, _) = box_40_30_20();
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, top);
    button(&mut h, 1, "Shell");
    add_face(&mut h, 0);
    choose(
        &mut h,
        "Wall thickness",
        "Some faces have a wall of their own",
    );
    // the front face gets a wall of 5, the others 2
    let front = on_screen(&h, [20.0, 0.0, 10.0]);
    click(&mut h, front);
    add_face(&mut h, 1);
    type_in(&mut h, "Wall of those faces (mm)", "5");
    ok(&mut h);
    // inside: x 2 ... 38, y 5 ... 28, z 2 ... 20 (open at the top)
    let want = 24000.0 - 36.0 * 23.0 * 18.0;
    wait_bodies(&mut h, "the shell", |b| {
        b.len() == 1 && near(b[0].volume, want)
    });
    let s = stored(&mut h, "shell");
    assert_eq!(s["thick_thickness"], json!("5"));
    assert_eq!(s["thick_refs"].as_array().unwrap().len(), 1);
}

// ------------------------------------------------------------------ fillet

/// What a full round takes from a strip `w` wide and `len` long: the strip `w` x `w/2`, less
/// the half disc of radius `w/2`.
fn corners(w: f64, len: f64) -> f64 {
    len * (w * w / 2.0 - PI * w * w / 8.0)
}

fn look_from_behind(h: &mut Harness<'static, App>) {
    let c = &mut h.state_mut().shell.docs[0].camera;
    let v: [f64; 3] = [-1.0, 0.9, 0.6];
    let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    c.towards = v.map(|x| x / n);
    h.run_steps(5);
    fit(h);
}

#[test]
fn a_full_round_across_a_wall_10_wide_is_a_half_round_of_radius_5_and_follows_the_wall() {
    let (mut h, project) = window();
    // a wall 30 long, 10 thick, 20 high
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 10, "c": 20}),
    );
    settle(&mut h, "the wall", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    let front = on_screen(&h, [15.0, 0.0, 10.0]);
    click(&mut h, front);
    button(&mut h, 1, "Fillet");
    choose(&mut h, "Fillet type", "Full round");
    add_face(&mut h, 0); // the first side face: the front
    look_from_behind(&mut h);
    let back = on_screen(&h, [15.0, 10.0, 10.0]);
    click(&mut h, back);
    add_face(&mut h, 2); // the second side face
    let top = on_screen(&h, [15.0, 5.0, 20.0]);
    click(&mut h, top);
    add_face(&mut h, 1); // the face that is rounded away
    ok(&mut h);
    let want = 30.0 * 10.0 * 20.0 - corners(10.0, 30.0);
    wait_bodies(&mut h, "the full round", |b| {
        b.len() == 1 && near(b[0].volume, want)
    });
    let b = measure(&h, None);
    // the round still reaches the old height along the middle
    assert!(is_box(&b[0], [0.0, 0.0, 0.0], [30.0, 10.0, 20.0]), "{b:?}");
    let s = stored(&mut h, "fillet");
    assert_eq!(s["kind"], json!("full_round"));
    assert!(
        s["side1_ref"].is_object() && s["middle_ref"].is_object() && s["side2_ref"].is_object()
    );

    // the wall gets higher: the round is still on its top, the three faces were found again
    call(
        &h,
        "feature.update",
        json!({"feature": 1, "set": {"c": 35}}),
    );
    let taller = 30.0 * 10.0 * 35.0 - corners(10.0, 30.0);
    wait_bodies(&mut h, "the taller wall", |b| {
        b.len() == 1 && near(b[0].volume, taller)
    });

    undo(&mut h);
    undo(&mut h);
    wait_bodies(&mut h, "undone", |b| {
        b.len() == 1 && near(b[0].volume, 6000.0)
    });
    redo(&mut h);
    redo(&mut h);
    wait_bodies(&mut h, "redone", |b| {
        b.len() == 1 && near(b[0].volume, taller)
    });
    let m = saved_and_reopened(&mut h, &project);
    assert!(near(m[0].volume, taller), "{m:?}");
}

#[test]
fn a_fillet_between_two_faces_rounds_the_edge_they_share_with_the_radius_given() {
    let (mut h, _) = box_40_30_20();
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, top);
    button(&mut h, 1, "Fillet");
    choose(&mut h, "Fillet type", "Between two faces");
    add_face(&mut h, 0);
    let front = on_screen(&h, [20.0, 0.0, 10.0]);
    click(&mut h, front);
    add_face(&mut h, 1);
    type_in(&mut h, "Radius (mm)", "3");
    ok(&mut h);
    let want = 24000.0 - (1.0 - PI / 4.0) * 9.0 * 40.0;
    wait_bodies(&mut h, "the rounded edge", |b| {
        b.len() == 1 && near(b[0].volume, want)
    });
    assert_eq!(stored(&mut h, "fillet")["kind"], json!("face"));
}

// ------------------------------------------------------------------ combine

/// Two blocks, 40 x 30 x 20 and 20 x 20 x 20 from x = 30: they share 10 x 20 x 20 = 4000.
fn two_blocks() -> (Harness<'static, App>, std::path::PathBuf) {
    let (mut h, p) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 20, "origin": [30, 0, 0], "operation": "new"}),
    );
    settle(&mut h, "the blocks", |a| a.shell.docs[0].bodies.len() == 2);
    fit(&mut h);
    (h, p)
}

#[test]
fn combine_joins_cuts_and_intersects_bodies_by_the_set_formulas_and_can_keep_the_tool() {
    // (the entry of the Operation list, volume of the target afterwards)
    for (entry, want) in [
        ("Join (add the tools)", 24000.0 + 8000.0 - 4000.0),
        ("Cut (take the tools away)", 24000.0 - 4000.0),
        ("Intersect (keep what they share)", 4000.0),
    ] {
        let (mut h, _) = two_blocks();
        button(&mut h, 1, "Combine");
        // the first body is the one that changes; the second is ticked as the tool
        assert_eq!(values(&h)["target"], json!("Solid1"));
        tick(&mut h, "Tool bodies: Solid2");
        choose(&mut h, "Operation", entry);
        ok(&mut h);
        wait_bodies(&mut h, entry, |b| b.len() == 1 && near(b[0].volume, want));
        let s = stored(&mut h, "combine");
        assert_eq!(s["tools"], json!(["Solid2"]), "{entry}");
    }
    // keeping the tool leaves it a body of its own
    let (mut h, project) = two_blocks();
    button(&mut h, 1, "Combine");
    tick(&mut h, "Tool bodies: Solid2");
    choose(&mut h, "Operation", "Cut (take the tools away)");
    tick(&mut h, "Keep the tool bodies");
    ok(&mut h);
    wait_bodies(&mut h, "the cut", |b| {
        b.len() == 2 && near(b[0].volume, 20000.0) && near(b[1].volume, 8000.0)
    });

    // opened again from the tree, with what it was made from; changed to Join and not keeping
    reopen(&mut h, "combine");
    assert_eq!(values(&h)["operation"], json!("cut"));
    assert_eq!(values(&h)["keep_tools"], json!(true));
    choose(&mut h, "Operation", "Join (add the tools)");
    tick(&mut h, "Keep the tool bodies");
    ok(&mut h);
    wait_bodies(&mut h, "the join", |b| {
        b.len() == 1 && near(b[0].volume, 28000.0)
    });

    undo(&mut h);
    wait_bodies(&mut h, "undo", |b| {
        b.len() == 2 && near(b[0].volume, 20000.0)
    });
    redo(&mut h);
    wait_bodies(&mut h, "redo", |b| {
        b.len() == 1 && near(b[0].volume, 28000.0)
    });
    let m = saved_and_reopened(&mut h, &project);
    assert!(m.len() == 1 && near(m[0].volume, 28000.0), "{m:?}");
}

#[test]
fn a_combine_with_no_tool_ticked_waits_and_says_what_to_choose() {
    let (mut h, _) = two_blocks();
    button(&mut h, 1, "Combine");
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert!(
        sf_gui::featuredlg::args(d.spec, &d.values).is_err_and(|e| e == "Choose: Tool bodies."),
        "{:?}",
        sf_gui::featuredlg::args(d.spec, &d.values)
    );
    cancel(&mut h);
    assert!(h.state().shell.dialog.is_none());
}

// ------------------------------------------------------------------ tips

#[test]
fn the_new_fields_have_their_tooltips_in_the_window() {
    for key in [
        "field:extrude.distance2",
        "field:extrude.taper2",
        "field:shell.direction",
        "field:shell.thick_faces",
        "field:fillet.kind",
        "field:combine.tools",
    ] {
        let (short, long) = sf_gui::tips::tip(key).unwrap_or_else(|| panic!("{key}"));
        assert!(
            short.len() <= 60 && long.len() <= 330 && long.len() > short.len(),
            "{key}"
        );
    }
}

// ------------------------------------------------------------------ fit

fn controls_are_reachable(h: &Harness<'static, App>, scale: f32) {
    let d = h.state().shell.dialog.as_ref().expect("a dialog");
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::featureui::DIALOG_WINDOW)))
        .expect("the window");
    let screen = h.ctx.content_rect();
    assert!(
        win.left() >= screen.left() - 1.0
            && win.right() <= screen.right() + 1.0
            && win.top() >= screen.top() - 1.0
            && win.bottom() <= screen.bottom() + 1.0,
        "{scale}: {} is {win:?} on a screen of {screen:?}",
        d.spec.button
    );
    let mut labels: Vec<String> = sf_gui::featuredlg::visible(d.spec, &d.values)
        .iter()
        .map(|f| f.label.to_owned())
        .collect();
    labels.extend(["OK".to_owned(), "Cancel".to_owned()]);
    // (an operation is a row of picture buttons, each named for what it does)
    for f in sf_gui::featuredlg::visible(d.spec, &d.values) {
        use sf_gui::featuredlg::{FieldKind, OPERATION, OPERATION_NEW};
        if let FieldKind::Choice(o) = f.kind
            && (o == OPERATION || o == OPERATION_NEW)
        {
            labels.extend(o.iter().map(|(_, w)| format!("{}: {w}", f.label)));
        }
    }
    let mut seen = 0;
    for l in &labels {
        for n in h.query_all_by_label(l) {
            use egui::accesskit::Role;
            if !matches!(
                n.accesskit_node().role(),
                Role::TextInput | Role::ComboBox | Role::CheckBox | Role::Button
            ) {
                continue;
            }
            let r = n.rect();
            seen += 1;
            assert!(
                r.left() >= win.left() - 1.0
                    && r.right() <= win.right() + 1.0
                    && r.top() >= win.top() - 1.0
                    && r.bottom() <= win.bottom() + 1.0,
                "{scale}: {l} reaches out of the window: {r:?} in {win:?}"
            );
        }
    }
    // every number, word and tick box of the dialog was found, and OK and Cancel
    let wanted = sf_gui::featuredlg::visible(d.spec, &d.values)
        .iter()
        .filter(|f| {
            use sf_gui::featuredlg::FieldKind::*;
            matches!(f.kind, Expr(_) | Choice(_) | Check(_) | OptNumber | Text)
        })
        .count()
        + 2;
    assert!(
        seen >= wanted,
        "{scale}: only {seen} of {wanted} controls seen"
    );
    for c in h.query_all_by_role(egui::accesskit::Role::ComboBox) {
        assert!(c.accesskit_node().label().is_some_and(|l| !l.is_empty()));
    }
}

#[test]
fn every_control_of_the_variant_windows_is_inside_them_at_both_interface_sizes() {
    let (mut h, _) = two_blocks();
    // (button, what to choose first: list and entry)
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("Extrude", &[("Extent", "Two distances")]),
        ("Extrude", &[("Extent", "Up to a face")]),
        ("Shell", &[]),
        ("Shell", &[("Wall on", "Both sides, half each way")]),
        ("Fillet", &[("Fillet type", "Full round")]),
        ("Fillet", &[("Fillet type", "Between two faces")]),
        ("Combine", &[]),
    ];
    for scale in [1.0_f32, 2.0] {
        h.state_mut().shell.set_scale(scale);
        h.run_steps(10);
        for (button_label, picks) in cases {
            // the ribbon is wider than the window at 200 per cent: the wheel brings the button in
            h.state_mut().shell.ribbon_tab = 1;
            h.run_steps(3);
            for _ in 0..30 {
                let r = h
                    .get_by_role_and_label(egui::accesskit::Role::Button, button_label)
                    .rect();
                if r.right() <= h.ctx.content_rect().right() - 4.0
                    && r.left() >= h.ctx.content_rect().left()
                {
                    break;
                }
                let sign = if r.left() < 0.0 { 1.0 } else { -1.0 };
                h.hover_at(egui::pos2(100.0, 100.0));
                h.event(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(sign * 60.0, 0.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                });
                h.run_steps(2);
            }
            // a window stays where it was put: start every one at its own place
            h.ctx.memory_mut(|m| m.reset_areas());
            h.run_steps(2);
            button(&mut h, 1, button_label);
            for (list, entry) in *picks {
                choose(&mut h, list, entry);
            }
            assert!(
                h.state().shell.dialog.is_some(),
                "{scale}: {button_label} {picks:?} did not open"
            );
            controls_are_reachable(&h, scale);
            cancel(&mut h);
            assert!(h.state().shell.dialog.is_none());
        }
    }
}

// ------------------------------------------------------------------ extrude extents, with the pointer

/// A round profile of radius 4 on the XY plane, centred at `(x, y)`.
fn circle_sketch(h: &mut Harness<'static, App>, x: f64, y: f64) -> i64 {
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [x, y], "radius": 4}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    s
}

#[test]
fn through_everything_cuts_a_round_hole_the_whole_depth_and_survives_undo_redo_save_and_reopen() {
    let (mut h, project) = box_40_30_20();
    circle_sketch(&mut h, 20.0, 15.0);
    button(&mut h, 1, "Extrude");
    choose(&mut h, "Extent", "Through everything");
    choose(&mut h, "Operation", "Cut from the part");
    ok(&mut h);
    // a column of radius 4 and the full height 20 is gone
    let want = 40.0 * 30.0 * 20.0 - std::f64::consts::PI * 16.0 * 20.0;
    wait_bodies(&mut h, "the bored box", |b| {
        b.len() == 1 && near(b[0].volume, want)
    });
    assert!(is_box(
        &measure(&h, None)[0],
        [0.0, 0.0, 0.0],
        [40.0, 30.0, 20.0]
    ));
    assert_eq!(stored(&mut h, "extrude")["extent"], json!("through_all"));
    undo(&mut h);
    wait_bodies(&mut h, "undo", |b| {
        b.len() == 1 && near(b[0].volume, 24000.0)
    });
    redo(&mut h);
    wait_bodies(&mut h, "redo", |b| b.len() == 1 && near(b[0].volume, want));
    let m = saved_and_reopened(&mut h, &project);
    assert!(m.len() == 1 && near(m[0].volume, want), "{m:?}");
    reopen(&mut h, "extrude");
    assert_eq!(values(&h)["extent"], json!("through_all"));
    cancel(&mut h);
}

#[test]
fn up_to_the_next_face_stops_at_the_first_face_ahead() {
    let (mut h, _) = window();
    // a block floating at z = 30 ... 40; the round profile is on the XY plane at z = 0
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 10, "origin": [0, 0, 30]}),
    );
    settle(&mut h, "the block", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    circle_sketch(&mut h, 20.0, 15.0);
    button(&mut h, 1, "Extrude");
    choose(&mut h, "Extent", "Up to the next face");
    choose(&mut h, "Operation", "Make a separate body");
    ok(&mut h);
    wait_bodies(&mut h, "the column", |b| b.len() == 2);
    // it ends on the underside of the block (z = 30), not on its top (z = 40)
    let b = measure(&h, None);
    assert!(
        near(b[1].volume, std::f64::consts::PI * 16.0 * 30.0),
        "{b:?}"
    );
    assert!(
        is_box(&b[1], [16.0, 11.0, 0.0], [24.0, 19.0, 30.0]),
        "{b:?}"
    );
    assert_eq!(stored(&mut h, "extrude")["extent"], json!("to_next"));
    // when the block is raised the column follows it
    call(
        &h,
        "feature.update",
        json!({"feature": 1, "set": {"origin": [0, 0, 45]}}),
    );
    wait_bodies(&mut h, "the longer column", |b| {
        b.len() == 2 && is_box(&b[1], [16.0, 11.0, 0.0], [24.0, 19.0, 45.0])
    });
}

#[test]
fn between_two_faces_runs_from_one_picked_face_to_the_other() {
    let (mut h, _) = window();
    // a long low block (its top at z = 10) and a short one above its end (its top at z = 40);
    // the round profile at x = 50 lies under both tops
    for (a, origin) in [(60, [0, 0, 0]), (20, [40, 0, 30])] {
        call(
            &h,
            "feature.add_primitive",
            json!({"kind": "box", "a": a, "b": 30, "c": 10, "origin": origin, "operation": "new"}),
        );
    }
    settle(&mut h, "the blocks", |a| a.shell.docs[0].bodies.len() == 2);
    fit(&mut h);
    circle_sketch(&mut h, 50.0, 15.0);
    button(&mut h, 1, "Extrude");
    choose(&mut h, "Extent", "Between two faces");
    choose(&mut h, "Operation", "Make a separate body");
    // the end face first (the first button), then the start face
    let end = on_screen(&h, [50.0, 15.0, 40.0]);
    click(&mut h, end);
    add_face(&mut h, 0);
    let start = on_screen(&h, [15.0, 15.0, 10.0]);
    click(&mut h, start);
    add_face(&mut h, 1);
    ok(&mut h);
    wait_bodies(&mut h, "the column", |b| b.len() == 3);
    // from z = 10 to z = 40, whichever of the two faces is the nearer to the sketch
    let b = measure(&h, None);
    let col = b
        .iter()
        .find(|m| (m.max[0] - m.min[0] - 8.0).abs() < 1e-3)
        .expect("the column");
    assert!(
        near(col.volume, std::f64::consts::PI * 16.0 * 30.0),
        "{b:?}"
    );
    assert!(is_box(col, [46.0, 11.0, 10.0], [54.0, 19.0, 40.0]), "{b:?}");
    assert_eq!(stored(&mut h, "extrude")["extent"], json!("between"));
}
