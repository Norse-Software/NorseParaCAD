#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The variants of the part features, made from their windows with the mouse: a chamfer with two
//! distances or a distance and an angle, a fillet that grows along the edge, a draft of the sides
//! of a box, a split, a thickened face, and a revolve about a slanted guide line or a straight
//! edge. Edges and faces are picked by clicking in the 3D view; the volumes are the formulas'.
//! Each feature is opened again with a double click in the tree and has the values it was made
//! from. Every control is inside its window at both interface sizes. (F13.)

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
use sf_gui::sketchedit::V2;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const PI: f64 = std::f64::consts::PI;

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-variants-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2100.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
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

/// The volumes of the bodies, in order.
fn volumes(h: &Harness<'static, App>) -> Vec<f64> {
    call(h, "part.measure", json!({}))["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect()
}

fn volume(h: &Harness<'static, App>) -> f64 {
    volumes(h)[0]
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

fn ctrl_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    press(h, at, egui::Modifiers::CTRL);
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
    reach(h, Some(egui::accesskit::Role::TextInput), label);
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
    reach(h, Some(egui::accesskit::Role::ComboBox), list);
    // (a dialog whose fields scroll opens at its first field: the list is brought into sight
    // first, as a person would scroll to it)
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .scroll_to_me();
    h.run_steps(3);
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

fn add_edge(h: &mut Harness<'static, App>) {
    reach(h, Some(egui::accesskit::Role::Button), "Add selected edge");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
}

/// A part with a box 40 x 30 x 20 standing on the origin, fitted in the view (which looks from
/// +x, -y and above).
fn boxed() -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    h
}

fn has_feature(a: &App, kind: &str) -> bool {
    a.shell.docs[0].features.iter().any(|f| f.kind == kind)
}

fn feature_id(h: &Harness<'static, App>, kind: &str) -> i64 {
    h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .id
}

/// The first feature of a kind as the part file keeps it.
fn stored(h: &Harness<'static, App>, kind: &str) -> Value {
    call(h, "feature.get", json!({"feature": feature_id(h, kind)}))["result"]["feature"].clone()
}

/// The icon the tree draws a feature with.
fn tree_icon(h: &Harness<'static, App>, kind: &str) -> &'static str {
    let d = &h.state().shell.docs[0];
    let at = d.features.iter().position(|f| f.kind == kind).unwrap();
    d.nodes.iter().find(|n| n.feature == Some(at)).unwrap().icon
}

/// What the dialog that is open holds, by field.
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
    // the tree is ready to be clicked once the part has been read back after the last change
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

fn text_of(h: &Harness<'static, App>, label: &str) -> Option<String> {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .value()
}

/// Wait until the part has this volume (a change is made on the session and read back).
fn wait_volume(h: &mut Harness<'static, App>, want: f64, tol: f64) {
    let t = Instant::now();
    while !close(volume(h), want, tol) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for the volume {want}, it is {}",
            volume(h)
        );
        h.run_steps(2);
    }
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// The two legs a chamfer on the front top edge (along x) leaves on the end face x = 0: how far
/// along the top it starts from the front, and how far down the front it reaches.
fn legs(h: &Harness<'static, App>) -> (f64, f64) {
    let mut along_top = f64::MAX;
    let mut down_front = f64::MAX;
    for b in &h.state().shell.docs[0].bodies {
        for f in b.faces.iter().flatten() {
            for p in f.positions.chunks(3) {
                let (y, z) = (p[1], p[2]);
                if (z - 20.0).abs() < 1e-6 && y > 1e-6 {
                    along_top = along_top.min(y);
                }
                if y.abs() < 1e-6 && z < 20.0 - 1e-6 {
                    down_front = down_front.min(20.0 - z);
                }
            }
        }
    }
    (along_top, down_front)
}

/// Pick the edge along x at the front top, and open the Chamfer window with it taken.
fn chamfer_window(h: &mut Harness<'static, App>) {
    let at = on_screen(h, [20.0, 0.0, 20.0]);
    click(h, at);
    button(h, 1, "Chamfer");
    add_edge(h);
}

#[test]
fn a_chamfer_with_two_distances_cuts_a_prism_with_those_legs_and_flip_swaps_them() {
    let mut legs_of = Vec::new();
    for flip in [false, true] {
        let mut h = boxed();
        chamfer_window(&mut h);
        // the angle is not asked for in this mode, the second distance is
        assert!(
            h.query_by_role_and_label(
                egui::accesskit::Role::TextInput,
                "Distance on the other face (mm)"
            )
            .is_none()
        );
        choose(&mut h, "Measured as", "Two distances");
        assert!(
            h.query_by_role_and_label(
                egui::accesskit::Role::TextInput,
                "Angle to the first face (degrees)"
            )
            .is_none()
        );
        type_in(&mut h, "Distance (mm)", "3");
        type_in(&mut h, "Distance on the other face (mm)", "5");
        if flip {
            tick(&mut h, "Measure on the other face");
        }
        ok(&mut h);
        settle(&mut h, "the chamfer", |a| has_feature(a, "chamfer"));
        // the box less a triangular prism with legs 3 and 5 along the 40 mm edge
        let want = 24000.0 - 0.5 * 3.0 * 5.0 * 40.0;
        assert!(close(volume(&h), want, 1e-6), "{} want {want}", volume(&h));
        settle(&mut h, "the rebuilt view", |a| {
            a.shell.docs[0].bodies.iter().any(|b| b.faces.len() == 7)
        });
        let (a, b) = legs(&h);
        let mut both = [a, b];
        both.sort_by(f64::total_cmp);
        assert!(
            close(both[0], 3.0, 1e-4) && close(both[1], 5.0, 1e-4),
            "{a} {b}"
        );
        legs_of.push((a, b));

        // opened again from the tree it has what it was made from, and OK changes nothing
        reopen(&mut h, "chamfer");
        let v = values(&h);
        assert_eq!(v["mode"], json!("two_distances"));
        assert_eq!(v["distance"], json!("3"));
        assert_eq!(v["distance2"], json!("5"));
        assert_eq!(v["flip"], json!(flip));
        assert_eq!(
            text_of(&h, "Distance on the other face (mm)").as_deref(),
            Some("5")
        );
        h.get_by_label("As it is now. Add one to choose again.");
        ok(&mut h);
        h.run_steps(5);
        assert!(close(volume(&h), want, 1e-6));

        // switching to the same distance both ways drops the second one from the part
        reopen(&mut h, "chamfer");
        choose(&mut h, "Measured as", "The same distance on both faces");
        ok(&mut h);
        let want_equal = 24000.0 - 0.5 * 3.0 * 3.0 * 40.0;
        wait_volume(&mut h, want_equal, 1e-6);
        let s = stored(&h, "chamfer");
        assert!(s.get("distance2").is_none_or(Value::is_null), "{s}");
        assert!(s.get("flip").is_none_or(|f| f == &json!(false)), "{s}");
    }
    // flip puts the long leg on the other face
    assert!(
        close(legs_of[0].0, legs_of[1].1, 1e-4) && close(legs_of[0].1, legs_of[1].0, 1e-4),
        "{legs_of:?}"
    );
}

#[test]
fn a_chamfer_with_a_distance_and_an_angle_reaches_distance_times_tangent_along_the_other_face() {
    let mut h = boxed();
    chamfer_window(&mut h);
    choose(&mut h, "Measured as", "A distance and an angle");
    assert!(
        h.query_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Distance on the other face (mm)"
        )
        .is_none()
    );
    type_in(&mut h, "Distance (mm)", "6");
    type_in(&mut h, "Angle to the first face (degrees)", "30");
    ok(&mut h);
    settle(&mut h, "the chamfer", |a| has_feature(a, "chamfer"));
    // legs 6 and 6 * tan 30
    let second = 6.0 * 30.0_f64.to_radians().tan();
    let want = 24000.0 - 0.5 * 6.0 * second * 40.0;
    assert!(close(volume(&h), want, 1e-4), "{} want {want}", volume(&h));
    settle(&mut h, "the rebuilt view", |a| {
        a.shell.docs[0].bodies.iter().any(|b| b.faces.len() == 7)
    });
    let (a, b) = legs(&h);
    let mut both = [a, b];
    both.sort_by(f64::total_cmp);
    assert!(
        close(both[0], second, 1e-3) && close(both[1], 6.0, 1e-3),
        "{a} {b} want {second} and 6"
    );
    reopen(&mut h, "chamfer");
    let v = values(&h);
    assert_eq!(v["mode"], json!("distance_angle"));
    assert_eq!(v["distance"], json!("6"));
    assert_eq!(v["angle"], json!("30"));
    assert_eq!(
        text_of(&h, "Angle to the first face (degrees)").as_deref(),
        Some("30")
    );
    // a new angle changes the cut
    type_in(&mut h, "Angle to the first face (degrees)", "45");
    ok(&mut h);
    settle(&mut h, "45 degrees", |a| {
        a.shell.docs[0].bodies.iter().any(|b| b.faces.len() == 7)
    });
    h.run_steps(5);
    let want45 = 24000.0 - 0.5 * 36.0 * 40.0;
    assert!(close(volume(&h), want45, 1e-4), "{}", volume(&h));
}

#[test]
fn a_fillet_with_a_second_radius_grows_along_the_edge_and_is_not_asked_for_with_every_edge() {
    let mut h = boxed();
    let at = on_screen(&h, [20.0, 0.0, 20.0]);
    click(&mut h, at);
    button(&mut h, 1, "Fillet");
    add_edge(&mut h);
    type_in(&mut h, "Radius (mm)", "2");
    type_in(&mut h, "Radius at the other end (blank: the same)", "4");
    // with every edge ticked it is not asked for, and not sent
    tick(&mut h, "Every edge");
    assert!(
        h.query_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Radius at the other end (blank: the same)"
        )
        .is_none()
    );
    tick(&mut h, "Every edge");
    assert_eq!(
        text_of(&h, "Radius at the other end (blank: the same)").as_deref(),
        Some("4")
    );
    ok(&mut h);
    settle(&mut h, "the fillet", |a| has_feature(a, "fillet"));
    // the cut-away corner is (1 - pi/4) r(s)^2 along the edge, r(s) = 2 + 2 s / 40
    // = (1 - pi/4) * 20/3 * (4^3 - 2^3)
    let removed = (1.0 - PI / 4.0) * 20.0 / 3.0 * (64.0 - 8.0);
    let got = 24000.0 - volume(&h);
    assert!(
        (got - removed).abs() < 0.02 * removed,
        "removed {got}, the integral is {removed}"
    );
    // and not what two equal radii give
    assert!((got - (1.0 - PI / 4.0) * 4.0 * 40.0).abs() > 0.1 * removed);

    reopen(&mut h, "fillet");
    let v = values(&h);
    assert_eq!(v["radius"], json!("2"));
    assert_eq!(v["radius_end"], json!("4"));
    assert_eq!(
        text_of(&h, "Radius at the other end (blank: the same)").as_deref(),
        Some("4")
    );
    // blank again: the fillet is the same radius all along
    type_in(&mut h, "Radius at the other end (blank: the same)", "");
    ok(&mut h);
    wait_volume(&mut h, 24000.0 - (1.0 - PI / 4.0) * 4.0 * 40.0, 1e-2);
    assert!(
        stored(&h, "fillet")
            .get("radius_end")
            .is_none_or(Value::is_null)
    );
}

/// The view from the other side: the back and the left of the box face the eye. (The eye is
/// placed, as a person would turn the view round with the mouse.)
fn look_from_behind(h: &mut Harness<'static, App>) {
    let c = &mut h.state_mut().shell.docs[0].camera;
    let v: [f64; 3] = [-1.0, 0.9, 0.6];
    let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    c.towards = v.map(|x| x / n);
    h.run_steps(5);
    fit(h);
}

#[test]
fn a_draft_of_the_four_sides_of_a_box_narrows_it_by_the_angle_from_the_bottom_up() {
    let mut h = boxed();
    // the front and the right side face the eye now, the back and the left after turning round
    for p in [[20.0, 0.0, 10.0], [40.0, 15.0, 10.0]] {
        let at = on_screen(&h, p);
        ctrl_click(&mut h, at);
    }
    look_from_behind(&mut h);
    for p in [[20.0, 30.0, 10.0], [0.0, 15.0, 10.0]] {
        let at = on_screen(&h, p);
        ctrl_click(&mut h, at);
    }
    assert_eq!(h.state().shell.docs[0].selected_set().len(), 4);
    button(&mut h, 1, "Draft");
    reach(
        &mut h,
        Some(egui::accesskit::Role::Button),
        "Add selected faces",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected faces")
        .click();
    h.run_steps(3);
    for n in 1..=4 {
        h.get_by_label(&format!("Remove face {n}"));
    }
    // the plane that stays put is asked for only when it is a named one
    assert!(
        h.query_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Plane moved along its normal (mm)"
        )
        .is_none()
    );
    type_in(&mut h, "Draft angle (degrees)", "5");
    ok(&mut h);
    settle(&mut h, "the draft", |a| has_feature(a, "draft"));
    // the section at height z is (40 - 2 z t) by (30 - 2 z t), with t = tan 5 degrees
    let t = 5.0_f64.to_radians().tan();
    let want = 24000.0 - 28000.0 * t + 4.0 * t * t * 8000.0 / 3.0;
    assert!(close(volume(&h), want, 0.5), "{} want {want}", volume(&h));

    assert_eq!(tree_icon(&h, "draft"), "draft");
    reopen(&mut h, "draft");
    let v = values(&h);
    assert_eq!(v["pull_direction"], json!("z"));
    assert_eq!(v["angle_deg"], json!("5"));
    assert_eq!(v["neutral"], json!("bottom"));
    h.get_by_label("As it is now. Add one to choose again.");
    // a named plane asks how far it is moved
    choose(&mut h, "The faces stay put at", "The XY plane");
    type_in(&mut h, "Plane moved along its normal (mm)", "0");
    type_in(&mut h, "Draft angle (degrees)", "3");
    ok(&mut h);
    let t3 = 3.0_f64.to_radians().tan();
    wait_volume(
        &mut h,
        24000.0 - 28000.0 * t3 + 4.0 * t3 * t3 * 8000.0 / 3.0,
        0.5,
    );
    let s = stored(&h, "draft");
    assert_eq!(s["neutral"], json!("XY"));
}

#[test]
fn split_above_keeps_the_upper_part_and_below_the_lower() {
    for (keep, entry, z0, z1) in [
        ("above", "Only the side above the plane", 8.0, 20.0),
        ("below", "Only the side below the plane", 0.0, 8.0),
        ("both", "Both sides, as two bodies", 0.0, 20.0),
    ] {
        let mut h = boxed();
        button(&mut h, 1, "Split");
        type_in(&mut h, "Plane moved along its normal (mm)", "8");
        choose(&mut h, "Keep", entry);
        ok(&mut h);
        settle(&mut h, "the split", |a| has_feature(a, "split"));
        let v = volumes(&h);
        match keep {
            "both" => {
                let mut v = v;
                v.sort_by(f64::total_cmp);
                assert_eq!(v.len(), 2, "{v:?}");
                assert!(close(v[0], 1200.0 * 8.0, 1e-6) && close(v[1], 1200.0 * 12.0, 1e-6));
            }
            _ => {
                assert_eq!(v.len(), 1, "{v:?}");
                assert!(close(v[0], 1200.0 * (z1 - z0), 1e-6), "{keep}: {v:?}");
            }
        }
        let b = call(&h, "part.measure", json!({}))["result"]["bodies"][0]["bbox"].clone();
        if keep != "both" {
            assert!(close(b["min"][2].as_f64().unwrap(), z0, 1e-4), "{b}");
            assert!(close(b["max"][2].as_f64().unwrap(), z1, 1e-4), "{b}");
        }
        assert_eq!(tree_icon(&h, "split"), "split");
        reopen(&mut h, "split");
        let vals = values(&h);
        assert_eq!(vals["plane"], json!("XY"));
        assert_eq!(vals["offset"], json!("8"));
        assert_eq!(vals["keep"], json!(keep));
        assert_eq!(
            text_of(&h, "Plane moved along its normal (mm)").as_deref(),
            Some("8")
        );
        // the other plane splits the other way: a box cut at x = 8
        if keep == "above" {
            choose(&mut h, "Cut at the plane", "YZ plane");
            ok(&mut h);
            // above the YZ plane is +x: 32 of the 40 are left, 30 wide and 20 tall
            wait_volume(&mut h, 600.0 * 32.0, 1e-6);
        } else {
            cancel(&mut h);
        }
    }
}

#[test]
fn a_thickened_top_face_grows_a_slab_of_its_area_times_the_thickness() {
    let mut h = boxed();
    let at = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, at);
    button(&mut h, 1, "Thicken");
    reach(
        &mut h,
        Some(egui::accesskit::Role::Button),
        "Add selected face",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .click();
    h.run_steps(3);
    h.get_by_label("Remove face 1");
    type_in(&mut h, "Thickness (mm)", "3");
    ok(&mut h);
    settle(&mut h, "the slab", |a| has_feature(a, "thicken"));
    let mut v = volumes(&h);
    v.sort_by(f64::total_cmp);
    assert_eq!(v.len(), 2, "{v:?}");
    // the top is 40 x 30 and the slab stands 3 above it, as a body of its own
    assert!(
        close(v[0], 1200.0 * 3.0, 1e-6) && close(v[1], 24000.0, 1e-6),
        "{v:?}"
    );
    let m = call(&h, "part.measure", json!({}))["result"]["bodies"].clone();
    let top = m
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["bbox"]["max"][2].as_f64().unwrap())
        .fold(0.0, f64::max);
    assert!(close(top, 23.0, 1e-4), "{top}");

    assert_eq!(tree_icon(&h, "thicken"), "thicken");
    reopen(&mut h, "thicken");
    let vals = values(&h);
    assert_eq!(vals["thickness"], json!("3"));
    assert_eq!(vals["direction"], json!("outward"));
    assert_eq!(vals["operation"], json!("new"));
    // into the part and cut: a pocket 3 deep
    choose(&mut h, "Grow", "Into the part");
    choose(&mut h, "Result", "Cut from the part");
    ok(&mut h);
    wait_volume(&mut h, 24000.0 - 3600.0, 1e-6);
    assert_eq!(volumes(&h).len(), 1);
}

/// A sketch on the front plane, drawn with the mouse: guide lines first, then a rectangle.
fn front_sketch(h: &mut Harness<'static, App>, guides: &[(V2, V2)], rect: (V2, V2)) -> i64 {
    button(h, 1, "Start 2D Sketch");
    h.get_by_label("XZ plane (front)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    let feature = h.state().shell.sketch.as_ref().unwrap().feature;
    h.get_by_label("Construction").click();
    h.run_steps(2);
    h.get_by_label("Line").click();
    h.run_steps(2);
    for (a, b) in guides {
        // the line tool goes on from the end of a line: ask for it again for the next
        h.get_by_label("Line").click();
        h.run_steps(2);
        sketch_click(h, *a);
        sketch_click(h, *b);
    }
    idle(h);
    h.get_by_label("Construction").click();
    h.run_steps(2);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    sketch_click(h, rect.0);
    sketch_click(h, rect.1);
    idle(h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    feature
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
    });
    h.run_steps(3);
}

fn sketch_click(h: &mut Harness<'static, App>, p: V2) {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    let at = egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

/// The entity number of the guide line that starts at this point.
fn guide_from(h: &Harness<'static, App>, sketch: i64, from: [f64; 2]) -> i64 {
    let i = call(h, "sketch.info", json!({"sketch": sketch}));
    i["result"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| {
            e["kind"] == "line"
                && e["construction"] == json!(true)
                && (e["from"][0].as_f64().unwrap() - from[0]).abs() < 1e-6
                && (e["from"][1].as_f64().unwrap() - from[1]).abs() < 1e-6
        })
        .unwrap_or_else(|| panic!("a guide from {from:?} in {i}"))["id"]
        .as_i64()
        .unwrap()
}

/// 2 pi * (distance of the centre of the rectangle 10..15 x 0..5 from the line y = x) * its area.
/// (The sketch snaps to a grid of 5.)
fn slanted_ring() -> f64 {
    2.0 * PI * ((12.5 - 2.5) / 2.0_f64.sqrt()) * 25.0
}

#[test]
fn a_rectangle_is_turned_about_the_guide_line_of_its_sketch_slanted_across_the_plane() {
    let mut h = window();
    front_sketch(
        &mut h,
        &[([0.0, 0.0], [20.0, 20.0])],
        ([10.0, 0.0], [15.0, 5.0]),
    );
    button(&mut h, 1, "Revolve");
    choose(&mut h, "Turn about", "The construction line of the sketch");
    // no axis is sent: the command takes the one guide line
    let d = h.state().shell.dialog.as_ref().unwrap();
    let a = sf_gui::featuredlg::args(d.spec, &d.values).unwrap();
    assert!(a.get("axis").is_none(), "{a}");
    ok(&mut h);
    settle(&mut h, "the ring", |a| !a.shell.docs[0].bodies.is_empty());
    assert!(
        close(volume(&h), slanted_ring(), 1e-3),
        "{} want {}",
        volume(&h),
        slanted_ring()
    );
    let s = stored(&h, "revolve");
    assert!(s.get("axis").is_none_or(Value::is_null), "{s}");

    // opened again it still says the guide line, and the part is the same after OK
    reopen(&mut h, "revolve");
    assert_eq!(values(&h)["axis"], json!("construction"));
    ok(&mut h);
    h.run_steps(10);
    assert!(close(volume(&h), slanted_ring(), 1e-3));
    // turned about the sketch's own Y axis instead (a tube standing on the plane's z axis)
    reopen(&mut h, "revolve");
    choose(&mut h, "Turn about", "The sketch's Y axis");
    ok(&mut h);
    let tube = PI * (15.0_f64.powi(2) - 10.0_f64.powi(2)) * 5.0;
    wait_volume(&mut h, tube, 1e-3);
    // and back to the guide line: the axis the file kept is dropped
    reopen(&mut h, "revolve");
    assert_eq!(values(&h)["axis"], json!("Y"));
    choose(&mut h, "Turn about", "The construction line of the sketch");
    ok(&mut h);
    wait_volume(&mut h, slanted_ring(), 1e-3);
    assert!(stored(&h, "revolve").get("axis").is_none_or(Value::is_null));
}

#[test]
fn with_two_guide_lines_the_number_of_the_one_to_turn_about_is_asked_for() {
    let mut h = window();
    let sketch = front_sketch(
        &mut h,
        &[([0.0, 0.0], [20.0, 20.0]), ([0.0, 30.0], [30.0, 30.0])],
        ([10.0, 0.0], [15.0, 5.0]),
    );
    let slanted = guide_from(&h, sketch, [0.0, 0.0]);
    let level = guide_from(&h, sketch, [0.0, 30.0]);
    assert_ne!(slanted, level);
    button(&mut h, 1, "Revolve");
    // the guide line is not enough: there are two, and the window says so
    choose(&mut h, "Turn about", "The construction line of the sketch");
    settle(&mut h, "the session's answer", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| d.error.is_some())
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK");
    assert!(
        h.state()
            .shell
            .dialog
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .unwrap()
            .contains("axis_line")
    );
    // the number of a line is asked for, and OK waits for it
    choose(&mut h, "Turn about", "A line of the sketch (by its number)");
    h.get_by_label("Line of the sketch to turn about (number) needs a number.");
    type_in(
        &mut h,
        "Line of the sketch to turn about (number)",
        &slanted.to_string(),
    );
    settle(&mut h, "no error", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.missing.is_none())
    });
    ok(&mut h);
    settle(&mut h, "the ring", |a| !a.shell.docs[0].bodies.is_empty());
    assert!(close(volume(&h), slanted_ring(), 1e-3), "{}", volume(&h));
    assert_eq!(stored(&h, "revolve")["axis_line"], json!(slanted));

    reopen(&mut h, "revolve");
    let v = values(&h);
    assert_eq!(v["axis"], json!("line"));
    assert_eq!(v["axis_line"], json!(slanted.to_string()));
    assert_eq!(
        text_of(&h, "Line of the sketch to turn about (number)").as_deref(),
        Some(slanted.to_string().as_str())
    );
    // the level guide line at y = 30 is on the far side of the rectangle: radii 25 to 30
    type_in(
        &mut h,
        "Line of the sketch to turn about (number)",
        &level.to_string(),
    );
    ok(&mut h);
    let far = 2.0 * PI * 27.5 * 25.0;
    wait_volume(&mut h, far, 1e-3);
}

#[test]
fn a_straight_edge_of_the_part_is_the_axis_when_it_is_clicked_and_added() {
    let mut h = boxed();
    // a rectangle beside the box's front right edge (x = 40, y = 0), 5 to 10 away from it
    button(&mut h, 1, "Start 2D Sketch");
    h.get_by_label("XZ plane (front)").click();
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    sketch_click(&mut h, [45.0, 0.0]);
    sketch_click(&mut h, [50.0, 10.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    fit(&mut h);
    let at = on_screen(&h, [40.0, 0.0, 15.0]);
    click(&mut h, at);
    button(&mut h, 1, "Revolve");
    choose(&mut h, "Turn about", "A straight edge of the part");
    // OK waits for the edge
    h.get_by_label("Choose: Edge to turn about.");
    choose(&mut h, "Operation", "Make a separate body");
    add_edge(&mut h);
    ok(&mut h);
    settle(&mut h, "the ring", |a| has_feature(a, "revolve"));
    let mut v = volumes(&h);
    v.sort_by(f64::total_cmp);
    assert_eq!(v.len(), 2, "{v:?}");
    // the rectangle 45..50 wide, 10 tall, about the line x = 40: radii 5 and 10
    let ring = PI * (100.0 - 25.0) * 10.0;
    assert!(
        close(v[0], ring, 1e-3) && close(v[1], 24000.0, 1e-6),
        "{v:?}"
    );
    let s = stored(&h, "revolve");
    assert!(s.get("axis_ref").is_some_and(Value::is_object), "{s}");

    // opened again it says the edge stays as it is, and OK changes nothing
    reopen(&mut h, "revolve");
    assert_eq!(values(&h)["axis"], json!("edge"));
    h.get_by_label("As it is now. Add one to choose again.");
    ok(&mut h);
    h.run_steps(10);
    let mut v2 = volumes(&h);
    v2.sort_by(f64::total_cmp);
    assert!(close(v2[0], ring, 1e-3), "{v2:?}");
}

/// The controls named `label` of the kinds a dialog has, once one is in sight: in a short view
/// the fields of a tall dialog scroll and one under the fold is not drawn, so the wheel turns
/// over the dialog (down, then up) until it is there; it is then scrolled into sight and left to
/// come to rest, as a person would scroll to it.
fn bring(h: &mut Harness<'static, App>, label: &str) -> Vec<egui::Rect> {
    use egui::accesskit::Role;
    let found = |h: &Harness<'static, App>| -> Vec<egui::Rect> {
        h.query_all_by_label(label)
            .filter(|n| {
                matches!(
                    n.accesskit_node().role(),
                    Role::TextInput | Role::ComboBox | Role::CheckBox | Role::Button
                )
            })
            .map(|n| n.rect())
            .collect()
    };
    let window = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    for k in 0..90 {
        if !found(h).is_empty() {
            break;
        }
        if let Some(w) = h.ctx.memory(|m| m.area_rect(window)) {
            h.hover_at(w.center());
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, if k < 30 { -60.0 } else { 60.0 }),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            });
        }
        h.run_steps(2);
    }
    if let Some(n) = h.query_all_by_label(label).next() {
        n.scroll_to_me();
    }
    let mut last = found(h);
    let mut still = 0;
    for _ in 0..80 {
        h.step();
        let now = found(h);
        still = if now == last { still + 1 } else { 0 };
        if still >= 8 {
            break;
        }
        last = now;
    }
    last
}

/// Every control of the open dialog is inside its window once it is scrolled to (the fields of
/// a dialog taller than the view scroll, OK and Cancel never), and the window inside the screen.
fn controls_are_reachable(h: &mut Harness<'static, App>, scale: f32) {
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
    let wanted = sf_gui::featuredlg::visible(d.spec, &d.values)
        .iter()
        .filter(|f| {
            use sf_gui::featuredlg::FieldKind::*;
            matches!(f.kind, Expr(_) | Choice(_) | Check(_) | OptNumber | Text)
        })
        .count()
        + 2;
    let mut seen = 0;
    for l in &labels {
        for r in bring(h, l) {
            let win = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new(sf_gui::featureui::DIALOG_WINDOW)))
                .expect("the window");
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
    assert!(
        seen >= wanted,
        "{scale}: only {seen} of {wanted} controls seen"
    );
    for c in h.query_all_by_role(egui::accesskit::Role::ComboBox) {
        assert!(c.accesskit_node().label().is_some_and(|l| !l.is_empty()));
    }
}

#[test]
fn every_control_of_the_new_windows_is_inside_them_at_both_interface_sizes() {
    let mut h = boxed();
    // (button, what to choose first: list and entry)
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("Chamfer", &[]),
        ("Chamfer", &[("Measured as", "Two distances")]),
        ("Chamfer", &[("Measured as", "A distance and an angle")]),
        ("Fillet", &[]),
        ("Draft", &[]),
        ("Draft", &[("The faces stay put at", "The XY plane")]),
        ("Split", &[]),
        ("Thicken", &[]),
        ("Revolve", &[]),
        (
            "Revolve",
            &[("Turn about", "A line of the sketch (by its number)")],
        ),
        ("Revolve", &[("Turn about", "A straight edge of the part")]),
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
            button(&mut h, 1, button_label);
            for (list, entry) in *picks {
                choose(&mut h, list, entry);
            }
            assert!(
                h.state().shell.dialog.is_some(),
                "{scale}: {button_label} {picks:?} did not open"
            );
            controls_are_reachable(&mut h, scale);
            cancel(&mut h);
            assert!(h.state().shell.dialog.is_none());
        }
    }
}
