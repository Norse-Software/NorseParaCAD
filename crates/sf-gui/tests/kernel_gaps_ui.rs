#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The kernel gaps of wave 1 used from their windows with real pointer events: a weld round the
//! foot of a tube (faces and the round edge picked by clicking in the 3D view), a mould parted at a
//! stepped line with a runner, a tapered bar bent, and a loft guided by a rail. Every volume is
//! worked out here: Pappus for the ring bead and for the bent taper, the block less the part for
//! the mould halves, the integral of the square of the side for the loft along a rail.

mod dialog_reach;
use dialog_reach::reach;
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
    let project = std::env::temp_dir().join(format!("sf-gaps-{}-{n}", std::process::id()));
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
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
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

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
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
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert!(
        d.error.is_none() && d.missing.is_none(),
        "before OK: error {:?}, missing {:?}, values {:?}",
        d.error,
        d.missing,
        d.values
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reach(h, Some(egui::accesskit::Role::TextInput), label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Some(egui::accesskit::Role::ComboBox), list);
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
    reach(h, Some(egui::accesskit::Role::CheckBox), label);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn tab(name: &str) -> usize {
    sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == name)
        .unwrap()
}

fn button(h: &mut Harness<'static, App>, tab_name: &str, label: &str) {
    h.state_mut().shell.ribbon_tab = tab(tab_name);
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn volumes(h: &Harness<'static, App>, doc: Option<&str>) -> Vec<(String, f64)> {
    let args = doc.map_or_else(|| json!({}), |d| json!({"doc": d}));
    call(h, "part.measure", args)["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_owned(),
                b["volume"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4 * b.abs().max(1.0)
}

fn total(h: &Harness<'static, App>) -> f64 {
    volumes(h, None).iter().map(|(_, v)| v).sum()
}

fn wait_total(h: &mut Harness<'static, App>, what: &str, want: f64) {
    let t = Instant::now();
    loop {
        let now = total(h);
        if near(now, want) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}: volume {now}, wanted {want}; status {}",
            h.state().shell.status
        );
        h.run_steps(2);
    }
}

fn add_face(h: &mut Harness<'static, App>, n: usize) {
    reach(h, Some(egui::accesskit::Role::Button), "Add selected face");
    if let Some(node) = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .nth(n)
    {
        node.scroll_to_me();
    }
    h.run_steps(10);
    let nodes: Vec<_> = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .collect();
    nodes
        .get(n)
        .unwrap_or_else(|| panic!("face button {n} of {}", nodes.len()))
        .click();
    h.run_steps(3);
}

fn add_edge(h: &mut Harness<'static, App>) {
    reach(h, Some(egui::accesskit::Role::Button), "Add selected edge");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
}

/// A double click on a feature in the tree, and the window that opens with it.
fn reopen(h: &mut Harness<'static, App>, kind: &str) {
    // the feature is in the tree once the session's answer has been read, which under load can
    // take longer than a fixed number of frames: wait for it
    settle(h, &format!("a {kind} feature in the tree"), |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == kind)
    });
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
    let t = Instant::now();
    while h.state().shell.dialog.is_none() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for its window"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
}

/// Undo and redo from the menu, then save, open the file again and measure it there.
fn undo_redo_save(
    h: &mut Harness<'static, App>,
    project: &std::path::Path,
    before: f64,
    after: f64,
) {
    h.state_mut().shell.run_command("Undo");
    h.run_steps(3);
    wait_total(h, "undo", before);
    h.state_mut().shell.run_command("Redo");
    h.run_steps(3);
    wait_total(h, "redo", after);
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": "gaps.sforge", "overwrite": true}),
    );
    let path = project.join("gaps.sforge");
    let opened = call(h, "document.open", json!({"path": path.to_string_lossy()}));
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let v: f64 = volumes(h, Some(&other)).iter().map(|(_, v)| v).sum();
    call(h, "document.close", json!({"doc": other, "discard": true}));
    assert!(near(v, after), "{v} vs {after}");
}

fn sketch(h: &Harness<'static, App>, plane: &str) -> i64 {
    call(h, "sketch.new", json!({"plane": plane}))["result"]["sketch"]
        .as_i64()
        .unwrap()
}

fn lines(h: &Harness<'static, App>, sk: i64, pts: &[[f64; 2]]) {
    for w in pts.windows(2) {
        call(
            h,
            "sketch.add_line",
            json!({"sketch": sk, "from": w[0], "to": w[1]}),
        );
    }
}

fn name_of(h: &Harness<'static, App>, id: i64) -> String {
    h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == id)
        .unwrap()
        .name
        .clone()
}

fn wait_feature(h: &mut Harness<'static, App>, id: i64) {
    settle(h, "the feature", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == id)
    });
    h.run_steps(3);
}

// ------------------------------------------------------------------ weld round a tube

#[test]
fn a_ring_weld_round_a_tube_is_picked_with_the_pointer_and_follows_pappus() {
    let (mut h, project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": 10}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 12, "b": 30, "origin": [50, 50, 10]}),
    );
    let solid = 100.0 * 100.0 * 10.0 + PI * 144.0 * 30.0;
    wait_total(&mut h, "the plate and the tube", solid);
    settle(&mut h, "the bodies in the view", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    fit(&mut h);
    button(&mut h, "3D Model", "Weld");
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    // the plate's top, the tube's side and the round edge at its foot, clicked in the view
    let plate = on_screen(&h, [10.0, 10.0, 10.0]);
    click(&mut h, plate);
    add_face(&mut h, 0);
    let side = on_screen(&h, [50.0, 38.0, 25.0]);
    click(&mut h, side);
    add_face(&mut h, 1);
    let foot = on_screen(&h, [50.0, 38.0, 10.0]);
    click(&mut h, foot);
    add_edge(&mut h);
    type_in(&mut h, "Leg size (mm)", "4");
    ok(&mut h);
    // Pappus: a 4 x 4 / 2 triangle whose centroid goes round at 12 + 4 / 3
    let ring = |a: f64| a * a / 2.0 * 2.0 * PI * (12.0 + a / 3.0);
    wait_total(&mut h, "the ring", solid + ring(4.0));
    reopen(&mut h, "weld");
    type_in(&mut h, "Leg size (mm)", "6");
    ok(&mut h);
    wait_total(&mut h, "the bigger ring", solid + ring(6.0));
    undo_redo_save(&mut h, &project, solid + ring(4.0), solid + ring(6.0));
}

// ------------------------------------------------------------------ mould at a step, runner

#[test]
fn a_mould_parted_at_a_stepped_line_with_a_runner_from_its_window() {
    let (mut h, project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    );
    // the runner on the parting face z = 10 (where x < 20), outside the part
    call(
        &h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 10}),
    );
    let runner = sketch(&h, "Work Plane");
    lines(&h, runner, &[[-8.0, 15.0], [-2.0, 15.0]]);
    // the step, drawn last: z = 10 up to x = 20, then z = 5
    let step = sketch(&h, "XZ");
    lines(
        &h,
        step,
        &[[-100.0, 10.0], [20.0, 10.0], [20.0, 5.0], [100.0, 5.0]],
    );
    wait_feature(&mut h, step);
    wait_total(&mut h, "the part", 24000.0);
    fit(&mut h);
    button(&mut h, "Design", "Mould Split");
    choose(&mut h, "Parted at", "A line drawn in a sketch");
    let pick = name_of(&h, step);
    choose(&mut h, "Sketch with the line", &pick);
    type_in(&mut h, "Margin round the part (mm)", "10");
    tick(&mut h, "Cut a runner");
    let pick = name_of(&h, runner);
    choose(&mut h, "Runner path", &pick);
    type_in(&mut h, "Runner size (mm)", "4");
    ok(&mut h);
    // the block x -10..50, y -10..40, z -10..30; above the step less the part above it
    let cavity =
        30.0 * 50.0 * 20.0 + 30.0 * 50.0 * 25.0 - (20.0 * 30.0 * 10.0 + 20.0 * 30.0 * 15.0);
    let core = 60.0 * 50.0 * 40.0 - 24000.0 - cavity;
    let cut = PI * 4.0 * 6.0;
    wait_total(&mut h, "the halves", 24000.0 + cavity + core - cut);
    let v = volumes(&h, None);
    let get = |n: &str| v.iter().find(|(k, _)| k == n).unwrap().1;
    assert!(near(get("Mould Cavity"), cavity - cut / 2.0), "{v:?}");
    assert!(near(get("Mould Core"), core - cut / 2.0), "{v:?}");
    // a trapezoid in the core instead
    reopen(&mut h, "mould_split");
    choose(&mut h, "Runner section", "Trapezoid");
    type_in(&mut h, "Runner size (mm)", "6");
    type_in(&mut h, "Runner depth (mm)", "3");
    ok(&mut h);
    let narrow = 6.0 - 2.0 * 3.0 * 10f64.to_radians().tan();
    let trap = 3.0 * (6.0 + narrow) / 2.0 * 6.0;
    wait_total(&mut h, "the trapezoid", 24000.0 + cavity + core - trap);
    undo_redo_save(
        &mut h,
        &project,
        24000.0 + cavity + core - cut,
        24000.0 + cavity + core - trap,
    );
}

// ------------------------------------------------------------------ a tapered bar bent

#[test]
fn a_tapered_bar_is_bent_from_the_bend_part_window_by_pappus_with_its_changing_section() {
    let (mut h, project) = window();
    // a bar along x from a 20 wide end to a 10 wide one, 10 thick, its bottom on z = 0
    let a = sketch(&h, "YZ");
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": a, "corner1": [0, 0], "corner2": [20, 10]}),
    );
    call(
        &h,
        "feature.add_workplane",
        json!({"base": "YZ", "offset": 100}),
    );
    let b = sketch(&h, "Work Plane");
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": b, "corner1": [5, 0], "corner2": [15, 10]}),
    );
    wait_feature(&mut h, b);
    call(&h, "feature.add_loft", json!({"sections": [a, b]}));
    // the width is 20 - x / 10; the section 10 x that
    let straight = 10.0 * (20.0 * 100.0 - 100.0 * 100.0 / 20.0);
    wait_total(&mut h, "the bar", straight);
    let line = sketch(&h, "XY");
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": line, "from": [30, -5], "to": [30, 25]}),
    );
    wait_feature(&mut h, line);
    fit(&mut h);
    button(&mut h, "Surface", "Bend Part");
    type_in(&mut h, "Radius at the sketch plane (mm)", "20");
    ok(&mut h);
    // the zone x 30..30 + 20 a is turned up about z = 20: its section's middle is at z = 5, so
    // 15 from the axis; the zone's volume becomes the integral of A (15) over the angle
    let bent = |deg: f64| {
        let t = deg.to_radians();
        let area = |x: f64| 10.0 * (20.0 - x / 10.0);
        let n = 2000;
        let zone_bent: f64 = (0..n)
            .map(|i| {
                let p = t * (i as f64 + 0.5) / n as f64;
                area(30.0 + 20.0 * p) * 15.0 * t / n as f64
            })
            .sum();
        let (x0, x1) = (30.0, 30.0 + 20.0 * t);
        let zone_straight = 10.0 * (20.0 * (x1 - x0) - (x1 * x1 - x0 * x0) / 20.0);
        straight - zone_straight + zone_bent
    };
    wait_total(&mut h, "the bent bar", bent(90.0));
    reopen(&mut h, "bend_body");
    type_in(&mut h, "Angle (degrees)", "60");
    ok(&mut h);
    wait_total(&mut h, "60 degrees", bent(60.0));
    undo_redo_save(&mut h, &project, bent(90.0), bent(60.0));
}

// ------------------------------------------------------------------ a loft along a rail

#[test]
fn a_loft_guided_by_a_rail_from_the_loft_window_keeps_the_corner_on_the_rail() {
    let (mut h, project) = window();
    // squares 10 at z = 0 and 20 at z = 40, both with a corner at the origin's line
    let a = sketch(&h, "XY");
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": a, "corner1": [0, 0], "corner2": [10, 10]}),
    );
    call(
        &h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 40}),
    );
    let b = sketch(&h, "Work Plane");
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": b, "corner1": [0, 0], "corner2": [20, 20]}),
    );
    // the rail: the z axis from 0 to 40, drawn on XZ (u = x, v = z), last
    let rail = sketch(&h, "XZ");
    lines(&h, rail, &[[0.0, 0.0], [0.0, 40.0]]);
    wait_feature(&mut h, rail);
    button(&mut h, "3D Model", "Loft");
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    // the rail is not a section: untick it in the list
    let in_sections = |h: &Harness<'static, App>| {
        h.state().shell.dialog.as_ref().unwrap().values["sections"]
            .as_array()
            .is_some_and(|l| l.contains(&json!(rail)))
    };
    if in_sections(&h) {
        let tail = format!(": {}", name_of(&h, rail));
        h.get_all_by_label_contains(&tail)
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox)
            .expect("the rail's tick box")
            .click();
        h.run_steps(3);
    }
    assert!(!in_sections(&h), "the rail is still a section");
    choose(&mut h, "Guided by", "One rail");
    let pick = name_of(&h, rail);
    choose(&mut h, "Rail", &pick);
    ok(&mut h);
    // the side grows from 10 to 20 along the rail: the integral of (10 + z / 4)^2 over 0..40
    let want = (20.0_f64.powi(3) - 10.0_f64.powi(3)) * 4.0 / 3.0;
    wait_total(&mut h, "the loft", want);
    // the same sketches without the rail are a frustum-like blend with the same volume here
    reopen(&mut h, "loft");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["rails"],
        json!("one")
    );
    choose(&mut h, "Guided by", "The sketches only");
    tick(&mut h, "Smooth out the skin");
    choose(&mut h, "Smoothness", "Joined only (C0)");
    ok(&mut h);
    // two squares joined straight: the prismatoid 40 / 6 (100 + 4 x 225 + 400)
    let prismatoid = 40.0 / 6.0 * (100.0 + 4.0 * 225.0 + 400.0);
    wait_total(&mut h, "without the rail", prismatoid);
    let stored = call(&h, "feature.get", json!({"feature": "Loft"}))["result"]["feature"].clone();
    assert_eq!(stored["continuity"], json!("c0"), "{stored}");
    assert_eq!(stored["smoothing"], json!(true), "{stored}");
    assert_ne!(stored["rails"], json!("one"), "{stored}");
    undo_redo_save(&mut h, &project, want, prismatoid);
}
