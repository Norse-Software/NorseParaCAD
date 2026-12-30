#![allow(clippy::unwrap_used, clippy::expect_used)]
//! BUG-57 and feature 6.14, seen from the window.
//!
//! * A sculpted box that gets a large round extrude (the tester's 110 x 90 x 80 box and a circle
//!   of radius 100) is skinned again on the session's thread: the window keeps drawing while that
//!   happens (no frame anywhere near the seconds a desktop takes to call a window not responding),
//!   and the new skin arrives with no more triangles than an even mesh of its area needs, times
//!   four (it was eight).
//! * *Voxel Remesh* in the Sculpt tab, and Ctrl+R there, give the sculpt a new, even skin over
//!   its whole volume (a closed skin, the plate's volume kept).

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

fn harness() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-regrowfz-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = false;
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
    h
}

/// Step the window until `ok`; gives the longest frame on the way.
fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) -> Duration {
    let t = Instant::now();
    let mut worst = Duration::ZERO;
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(120), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        let s = Instant::now();
        h.step();
        worst = worst.max(s.elapsed());
    }
    worst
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
    r["result"].clone()
}

/// The tester's box: 110 x 90 x 80, standing on the XY plane round the origin.
fn tester_box(h: &Harness<'static, App>) {
    let sk = call(h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [-55, -45], "corner2": [55, 45]}),
    );
    call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 80}),
    );
}

#[test]
fn the_window_keeps_drawing_while_a_sculpt_is_skinned_again_over_a_large_round_extrude() {
    let mut h = harness();
    tester_box(&h);
    call(
        &h,
        "sculpt.create",
        json!({"name": "Sculpt1", "frame": {"kind": "body"}, "resolution": 48}),
    );
    call(&h, "sculpt.layer_add", json!({"name": "Layer 1"}));
    call(
        &h,
        "sculpt.stroke",
        json!({"layer": "Layer 1", "at_point": [55, 0, 40], "radius": 20, "depth": 5}),
    );
    settle(&mut h, "the skin", |a| !a.shell.docs[0].sculpts.is_empty());
    h.run_steps(5);
    let before = h.state().shell.docs[0].sculpts[0].positions.len();
    // the circle of radius 100 round the box, extruded 80 as the Extrude dialog sends it: through
    // the window's own way to the session (`Live::command`), not waiting for the answer
    let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 100}),
    );
    h.state().shell.live.as_ref().unwrap().command(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 80}),
    );
    let t = Instant::now();
    let worst = settle(&mut h, "the new skin", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.positions.len() != before)
    });
    let took = t.elapsed();
    h.run_steps(3);
    // a desktop calls a window not responding after about five seconds without a frame; this
    // build is not optimised, so the bound is a fifth of that
    assert!(
        worst < Duration::from_secs(1),
        "a frame took {worst:?} while the skin was made again"
    );
    assert!(took < Duration::from_secs(60), "the new skin took {took:?}");
    let s = &h.state().shell.docs[0].sculpts[0];
    assert!(s.error.is_none(), "{:?}", s.error);
    // the joined body is the cylinder of radius 100 and height 80 (the box is inside it): its
    // area 2 pi r h + 2 pi r^2, and an even mesh of edges e (the skin's edge: the box's 110 over 48
    // cells) has area / (sqrt 3 / 4 e^2) triangles
    let (r, hgt) = (100.0_f64, 80.0_f64);
    let area = 2.0 * std::f64::consts::PI * r * hgt + 2.0 * std::f64::consts::PI * r * r;
    let e = 110.0 / 48.0;
    let even = area / (3f64.sqrt() / 4.0 * e * e);
    let tris = s.triangles.len() as f64;
    assert!(
        tris < 4.0 * even,
        "{tris} triangles, an even mesh has {even:.0}"
    );
    let top = s.positions.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
    assert!((f64::from(top) - 100.0).abs() < 1.0, "{top}");
}

fn sculpt_tab(h: &Harness<'static, App>) -> usize {
    let _ = h;
    sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Sculpt")
        .expect("the Sculpt tab")
}

/// A plate 60 x 40 x 10 with a sculpt on it, the Sculpt tab in front.
fn plate_with_sculpt() -> Harness<'static, App> {
    let mut h = harness();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    call(
        &h,
        "sculpt.create",
        json!({"name": "Sculpt1", "frame": {"kind": "body"}, "resolution": 12}),
    );
    call(&h, "sculpt.layer_add", json!({"name": "Layer 1"}));
    call(
        &h,
        "sculpt.stroke",
        json!({"layer": "Layer 1", "at_point": [30, 20, 10], "radius": 10, "depth": 3}),
    );
    settle(&mut h, "the skin", |a| !a.shell.docs[0].sculpts.is_empty());
    h.state_mut().shell.ribbon_tab = sculpt_tab(&h);
    h.run_steps(5);
    h
}

fn skin_volume(h: &Harness<'static, App>) -> f64 {
    let r = call(h, "sculpt.mesh", json!({}));
    r["volume"].as_f64().unwrap()
}

fn closed(h: &Harness<'static, App>) -> bool {
    let t = &h.state().shell.docs[0].sculpts[0].triangles;
    let mut uses: std::collections::HashMap<(u32, u32), i32> = std::collections::HashMap::new();
    for x in t.iter() {
        for k in 0..3 {
            *uses.entry((x[k], x[(k + 1) % 3])).or_default() += 1;
        }
    }
    uses.iter()
        .all(|(&(a, b), &n)| n == 1 && uses.get(&(b, a)) == Some(&1))
}

#[test]
fn voxel_remesh_in_the_sculpt_tab_gives_an_even_closed_skin_and_keeps_the_shape() {
    let mut h = plate_with_sculpt();
    let v0 = skin_volume(&h);
    let before = h.state().shell.docs[0].sculpts[0].positions.len();
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Voxel Remesh")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the Voxel Remesh button")
        .click();
    h.run_steps(2);
    assert!(
        h.state().shell.status.contains("Voxel remesh"),
        "{}",
        h.state().shell.status
    );
    settle(&mut h, "the remeshed skin", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.positions.len() != before)
    });
    h.run_steps(3);
    assert!(closed(&h), "the new skin is not closed");
    // the plate with its bump (24000 mm3 and the bump), within 3 %
    let v1 = skin_volume(&h);
    assert!(v0 > 24_100.0, "{v0}");
    assert!((v1 - v0).abs() < 0.03 * v0, "{v1} against {v0}");
    // Undo takes the old skin back
    call(&h, "session.undo", json!({}));
    settle(&mut h, "the old skin", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.positions.len() == before)
    });
}

#[test]
fn ctrl_r_in_the_sculpt_tab_is_voxel_remesh() {
    let mut h = plate_with_sculpt();
    let before = h.state().shell.docs[0].sculpts[0].positions.len();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::R);
    h.run_steps(2);
    settle(&mut h, "the remeshed skin", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.positions.len() != before)
    });
    assert!(closed(&h));
    // on another tab Ctrl+R does not remesh
    let mut h = plate_with_sculpt();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    let before = h.state().shell.docs[0].sculpts[0].positions.len();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::R);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    assert!(
        !h.state().shell.status.contains("Voxel remesh"),
        "{}",
        h.state().shell.status
    );
    assert_eq!(h.state().shell.docs[0].sculpts[0].positions.len(), before);
}
