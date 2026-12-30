#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The view is framed by itself after Finish Sketch and after a feature (real-window run 4):
//! the model all in the view, clear of the navigation cube and with room round it, and a camera
//! the person moved is left where it is unless the model runs out of the view.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn window() -> Harness<'static, App> {
    window_in(sf_gui::theme::Layout::Classic, egui::vec2(1600.0, 900.0))
}

fn window_in(layout: sf_gui::theme::Layout, size: egui::Vec2) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-frame-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    shell.render = sf_gui::shell::software_render_state();
    assert!(
        shell.render.is_some(),
        "a software Vulkan device (lavapipe)"
    );
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(size)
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
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

/// Where the box is in the view (points, from the view's top left) with the camera of now.
fn seen(h: &Harness<'static, App>, b: ([f64; 3], [f64; 3])) -> ([f64; 4], f64, f64) {
    let s = &h.state().shell;
    let v = s.viewport_rects[&0];
    let (w, hh) = (f64::from(v.width()), f64::from(v.height()));
    (
        s.docs[0].camera.screen_box(b, w, hh).expect("in front"),
        w,
        hh,
    )
}

/// All of it in the view and none of it under the cube's corner.
fn clear(h: &Harness<'static, App>, what: &str, b: ([f64; 3], [f64; 3])) -> [f64; 4] {
    let (p, w, hh) = seen(h, b);
    assert!(
        p[0] >= 0.0 && p[1] >= 0.0 && p[2] <= w && p[3] <= hh,
        "{what}: {p:?} runs out of a view of {w}x{hh}"
    );
    let side = 2.0 * sf_nav::cube::CORNER_OFFSET;
    let cam = h.state().shell.docs[0].camera;
    assert!(
        !cam.box_reaches(b, w, hh, [w - side, 0.0, w, side]),
        "{what}: {p:?} runs under the cube"
    );
    p
}

fn sketched(h: &mut Harness<'static, App>, corner2: [f64; 2]) -> i64 {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    let id = h.state().shell.sketch.as_ref().unwrap().feature;
    let c = call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": id, "corner1": [0, 0], "corner2": corner2}),
    );
    assert_eq!(c["ok"], json!(true));
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    h.run_steps(3);
    h.get_by_label("Finish Sketch").click();
    h.run_steps(3);
    settle(h, "the outline", |a| {
        a.shell.docs[0].features.iter().any(|f| f.outline.is_some())
    });
    h.run_steps(5);
    id
}

fn extruded(h: &mut Harness<'static, App>, sketch: i64, distance: f64, bodies: usize) {
    let e = call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": sketch, "distance": distance}),
    );
    assert_eq!(e["ok"], json!(true), "{e}");
    settle(h, "the body", |a| a.shell.docs[0].bodies.len() >= bodies);
    h.run_steps(5);
}

#[test]
fn after_finish_sketch_and_extrude_the_model_is_framed_clear_of_the_cube_with_room() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let id = sketched(&mut h, [45.0, 45.0]);
    // the sketch and the origin's planes (50 each way) are all in the view
    clear(&h, "the sketch", ([0.0; 3], [45.0, 45.0, 0.0]));
    clear(&h, "the planes", ([-50.0; 3], [50.0; 3]));
    extruded(&mut h, id, 45.0, 1);
    let p = clear(&h, "the box", ([0.0; 3], [45.0; 3]));
    // not filled to the edges: room (the automatic margin) round it
    let (_, w, hh) = seen(&h, ([0.0; 3], [45.0; 3]));
    let (bw, bh) = (p[2] - p[0], p[3] - p[1]);
    assert!(
        bw <= w / 1.12 && bh <= hh / 1.12,
        "{bw}x{bh} in {w}x{hh}: too close"
    );
    assert!(bw >= w / 3.0 || bh >= hh / 3.0, "{bw}x{bh}: too far");
}

#[test]
fn a_camera_the_person_moved_stays_unless_the_model_runs_out_of_the_view() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let id = sketched(&mut h, [45.0, 45.0]);
    extruded(&mut h, id, 45.0, 1);
    // the person turns the view and steps back
    let cam = {
        let c = &mut h.state_mut().shell.docs[0].camera;
        c.orbit(40.0, 10.0, 0.01);
        c.distance *= 3.0;
        *c
    };
    h.run_steps(3);
    // a body twice as high: much bigger (a new frame is asked for), still all in the view
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [0, 0], "corner2": [45, 45]}),
    );
    let e = call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 90}),
    );
    assert_eq!(e["ok"], json!(true), "{e}");
    settle(&mut h, "the taller part", |a| {
        a.shell.docs[0].bounds.is_some_and(|b| b.1[2] > 80.0)
    });
    h.run_steps(5);
    assert_eq!(
        h.state().shell.docs[0].camera,
        cam,
        "the person's view is kept"
    );
    // a body far longer than the view: framed so that all of it is seen
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [0, 0], "corner2": [900, 20]}),
    );
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 10}),
    );
    settle(&mut h, "the long part", |a| {
        a.shell.docs[0].bounds.is_some_and(|b| b.1[0] > 800.0)
    });
    h.run_steps(5);
    assert_ne!(h.state().shell.docs[0].camera, cam);
    let b = h.state().shell.docs[0].bounds.unwrap();
    clear(&h, "the long part", b);
}

#[test]
fn fit_frames_a_wide_part_clear_of_the_cube() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let id = sketched(&mut h, [400.0, 400.0]);
    extruded(&mut h, id, 5.0, 1);
    // the person moves away, then presses Fit (F)
    h.state_mut().shell.docs[0].camera.pan(300.0, 200.0, 600.0);
    h.state_mut().shell.run_command("Fit");
    h.run_steps(3);
    clear(&h, "the plate", ([0.0; 3], [400.0, 400.0, 5.0]));
}

/// Real-window run 5: in the floating layout the box after Extrude was framed in the whole view,
/// behind the Model and Agent cards and down to the document tabs with almost no room. It is
/// framed in the part the cards and the tabs leave free, with room round it there.
#[test]
fn in_the_floating_layout_the_box_is_framed_beside_the_cards_and_above_the_tabs() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for size in [egui::vec2(1600.0, 900.0), egui::vec2(1280.0, 720.0)] {
        let mut h = window_in(sf_gui::theme::Layout::Floating, size);
        let id = sketched(&mut h, [45.0, 45.0]);
        extruded(&mut h, id, 45.0, 1);
        let bx = ([0.0; 3], [45.0; 3]);
        let p = clear(&h, "the box", bx);
        let s = &h.state().shell;
        let v = s.viewport_rects[&0];
        // the box on the screen, in points
        let on = egui::Rect::from_min_max(
            egui::pos2(v.left() + p[0] as f32, v.top() + p[1] as f32),
            egui::pos2(v.left() + p[2] as f32, v.top() + p[3] as f32),
        );
        let cards = sf_gui::floating::shown_rects(&s.cards);
        assert!(!cards.is_empty(), "{size:?}: the cards are open");
        // room between the box and every card beside it, and between it and the tabs
        let room = 24.0;
        for c in &cards {
            assert!(
                !on.intersects(c.expand(room)),
                "{size:?}: the box {on:?} lies behind (or touches) the card {c:?}"
            );
        }
        let tabs = v.bottom() - sf_gui::floating::INSET - sf_gui::floating::TABS_ROOM;
        assert!(
            on.bottom() <= tabs - room,
            "{size:?}: the box {on:?} reaches down to the tabs (their room starts at {tabs})"
        );
        // and not small in that room
        assert!(
            on.height() >= 0.4 * (tabs - v.top()),
            "{size:?}: the box {on:?} is small"
        );
    }
}
