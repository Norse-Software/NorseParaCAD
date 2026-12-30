#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a frame of the window costs on a dense sculpt (perf track C), measured without a window:
//! the egui harness with the software Vulkan device, a skin of about 131k triangles on a box,
//! and the time of each frame (the window thread's share: the scene a stroke sends is taken in,
//! its skin made ready to draw and sent to the card, and the view drawn) for frames with nothing
//! new, for the frame that takes in the scene after a stroke, and with a mask painted over the
//! skin. Prints the numbers; in a release build checks the budgets (generous: they catch a frame
//! that works over the whole skin again, not the noise of a shared machine). One test in this
//! file: two software devices in one process can crash.
//!
//! Run: `cargo test --release -p sf-gui --test sculpt_frame_budget -- --ignored --nocapture`.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

/// Milliseconds of the window thread for the frame that takes in the scene after a stroke, and
/// for the bytes sent to the card then (the whole skin was 3.4 MB and about 8 ms before).
const SCENE_FRAME_MS: f64 = 4.0;
const SCENE_BYTES: u64 = 200_000;
/// Milliseconds of a frame with a mask painted over the skin, nothing else new (3.4 ms before
/// the painted mask was kept from frame to frame).
const MASK_FRAME_MS: f64 = 1.5;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(120), "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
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

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// The time of one frame of the harness, in milliseconds.
fn frame(h: &mut Harness<'static, App>) -> f64 {
    let t = Instant::now();
    h.step();
    t.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore = "a measurement with time budgets: run with --release -- --ignored --nocapture"]
fn a_frame_on_a_dense_sculpt_costs_what_the_stroke_changed() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-frame-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Block.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        true,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 100, "b": 80, "c": 60}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    let made = call(
        &h,
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 74}),
    );
    let tris = made["result"]["triangles"].as_u64().unwrap();
    call(&h, "sculpt.layer_add", json!({"name": "Layer 1"}));
    settle(&mut h, "the skin", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.layers.len() == 1)
    });
    h.run_steps(10);

    // frames with nothing new
    let mut idle: Vec<f64> = (0..20).map(|_| frame(&mut h)).collect();
    // strokes: the frame that takes in the scene each one sends
    let (mut scene, mut bytes) = (Vec::new(), Vec::new());
    for k in 0..12 {
        let rev = h.state().shell.docs[0].sculpts[0].revision;
        call(
            &h,
            "sculpt.stroke",
            json!({"layer": "Layer 1", "point": [20.0 + 4.0 * k as f64, 40.0, 60.0], "radius": 4.0,
                   "depth": 0.3, "brush": {"kind": "draw", "collide": false}}),
        );
        // wait for the scene on the session's side, then the frame that takes it in
        let t = Instant::now();
        loop {
            assert!(t.elapsed() < Duration::from_secs(60), "the stroke's scene");
            let sent = h.state().shell.views_bytes_uploaded();
            let ms = frame(&mut h);
            if h.state().shell.docs[0].sculpts[0].revision != rev {
                // the frame that took the scene in also drew it, and sent it to the card
                let ms = ms + frame(&mut h);
                scene.push(ms);
                bytes.push(h.state().shell.views_bytes_uploaded() - sent);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    // a mask over a part of the skin, painted over the view in the Sculpt tab
    call(
        &h,
        "sculpt.mask_set",
        json!({"layer": "Layer 1", "action": "set", "point": [50.0, 40.0, 60.0], "radius": 30.0,
               "value": 0.0}),
    );
    settle(&mut h, "the mask", |a| {
        a.shell.docs[0].sculpts[0].masks.len() == 1
    });
    h.state_mut().shell.sculpt.layer = Some("Layer 1".into());
    let sculpt_tab = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Sculpt")
        .unwrap();
    h.state_mut().shell.ribbon_tab = sculpt_tab;
    h.run_steps(5);
    let mut masked: Vec<f64> = (0..20).map(|_| frame(&mut h)).collect();
    let painted = h.state().shell.sculpt.painted_mask;
    let (idle, scene_ms, masked) = (
        median(&mut idle),
        median(&mut scene.clone()),
        median(&mut masked),
    );
    let worst_scene = scene.iter().copied().fold(0.0, f64::max);
    let mut sorted = bytes.clone();
    sorted.sort_unstable();
    let sent = sorted[sorted.len() / 2];
    println!(
        "{tris} triangles: idle frame {idle:.2} ms, frame with a stroke's scene {scene_ms:.2} ms (worst {worst_scene:.2}), {sent} bytes to the card, frame with a mask painted {masked:.2} ms ({painted} triangles)"
    );
    if !cfg!(debug_assertions) {
        assert!(scene_ms <= SCENE_FRAME_MS, "{scene_ms:.2} ms");
        assert!(sent <= SCENE_BYTES, "{sent} bytes");
        assert!(masked <= MASK_FRAME_MS, "{masked:.2} ms with a mask");
    }
}
