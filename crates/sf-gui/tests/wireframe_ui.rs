#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The wireframe while sculpting, really drawn: the window gets a drawing device on the
//! processor (the software Vulkan), a sculpt is made of the plate, and the Wireframe button of
//! the Sculpt tab and of the View tab and the Z key take the view through shaded, shaded with
//! wire, and wire only. The pixels along the edges of the skin's triangles are read from the
//! card (the corners are the skin's own, projected with the document's camera). A brush stroke
//! made with the wire on changes the skin, and the wire is at the new places. The mode is kept
//! in the settings file and the key can be changed.
//!
//! One test in this file: two software devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::WireMode;

const SCULPT_TAB: usize = 5;
const VIEW_TAB: usize = 4;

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

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(4);
}

/// Whether the Wireframe button in the ribbon is drawn pressed in.
fn pressed_in(h: &Harness<'static, App>) -> Option<bool> {
    let n = h.get_by_role_and_label(Role::Button, "Wireframe");
    n.accesskit_node()
        .toggled()
        .map(|t| t == egui::accesskit::Toggled::True)
}

fn luma(p: &[u8]) -> f64 {
    0.3 * f64::from(p[0]) + 0.59 * f64::from(p[1]) + 0.11 * f64::from(p[2])
}

struct Pic {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Pic {
    fn at(&self, x: i64, y: i64) -> f64 {
        let (x, y) = (
            x.clamp(0, i64::from(self.w) - 1),
            y.clamp(0, i64::from(self.h) - 1),
        );
        let i = (y as usize * self.w as usize + x as usize) * 4;
        luma(&self.rgba[i..i + 3])
    }
}

fn picture(h: &mut Harness<'static, App>) -> Pic {
    let (w, hh, rgba) = h
        .state_mut()
        .shell
        .view_rgba(0)
        .expect("the view is on the card");
    Pic { w, h: hh, rgba }
}

/// Set the mode from the test (not with the mouse) and let the view draw it.
fn mode(h: &mut Harness<'static, App>, m: WireMode) {
    h.state_mut().shell.wire = m;
    h.state_mut().shell.docs[0].dirty = true;
    h.run_steps(3);
}

type V3 = [f64; 3];

/// The pixel of a place of the model in the picture.
fn px(h: &Harness<'static, App>, pic: &Pic, p: V3) -> (f64, f64) {
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(pic.w), f64::from(pic.h))
        .expect("in front of the camera");
    (x, y)
}

/// The skin's triangles that face the camera and lie where `keep` says: their three corners.
fn skin_triangles(h: &Harness<'static, App>, keep: impl Fn(V3) -> bool) -> Vec<[V3; 3]> {
    let skin = h.state().shell.sculpt_view().expect("the skin");
    let eye = h.state().shell.docs[0].camera.camera(1.0, 2.0).eye;
    let wide = |i: u32| skin.positions[i as usize].map(f64::from);
    skin.triangles
        .iter()
        .map(|t| t.map(wide))
        .filter(|c| {
            let u = [0, 1, 2].map(|k| c[1][k] - c[0][k]);
            let v = [0, 1, 2].map(|k| c[2][k] - c[0][k]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let to = [0, 1, 2].map(|k| eye[k] - c[0][k]);
            n[0] * to[0] + n[1] * to[1] + n[2] * to[2] > 0.0
        })
        .filter(|c| c.iter().all(|p| keep(*p)))
        .collect()
}

/// How many of the edges (their middles) are dark in `wired` where `plain` is not: the wire
/// drawn on them. Looks one pixel round the middle, since the line is a pixel wide.
fn wire_on_edges(
    h: &Harness<'static, App>,
    plain: &Pic,
    wired: &Pic,
    tris: &[[V3; 3]],
) -> (usize, usize) {
    let (mut hit, mut total) = (0, 0);
    for c in tris {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let m = [0, 1, 2].map(|k| (c[a][k] + c[b][k]) / 2.0);
            let (x, y) = px(h, plain, m);
            let (x, y) = (x.round() as i64, y.round() as i64);
            total += 1;
            let mut best = 0.0_f64;
            for (dx, dy) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                best = best.max(plain.at(x + dx, y + dy) - wired.at(x + dx, y + dy));
            }
            if best > 25.0 {
                hit += 1;
            }
        }
    }
    (hit, total)
}

#[test]
fn the_wireframe_works_while_sculpting_from_the_ribbon_and_the_key_and_follows_a_brush_stroke() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-wireframe-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Plate.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        true,
    ));
    shell.sculpt.new_resolution = 24;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| {
        a.shell.docs[0].id.is_some() && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);

    // a sculpt of the plate, framed
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    h.get_by_role_and_label(Role::Button, "Create").click();
    h.run_steps(3);
    settle(&mut h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
            && a.shell.sculpt.idle()
    });
    h.run_steps(5);
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    assert_eq!(h.state().shell.wire, WireMode::Shaded, "the default");

    // ---- shaded: the picture has no wire
    let shaded = picture(&mut h);
    let top = |p: V3| p[2] > 29.9;
    let tris = skin_triangles(&h, top);
    assert!(
        tris.len() > 20,
        "{} triangles of the top face the eye",
        tris.len()
    );
    let sample: Vec<[V3; 3]> = tris
        .iter()
        .step_by((tris.len() / 30).max(1))
        .copied()
        .collect();
    let (hit, total) = wire_on_edges(&h, &shaded, &shaded, &sample);
    assert_eq!(hit, 0, "{total}");

    // ---- the Sculpt tab's button: shaded with wire
    button(&mut h, SCULPT_TAB, "Wireframe");
    assert_eq!(h.state().shell.wire, WireMode::ShadedWire);
    assert!(
        h.state().shell.status.contains("Shaded with wire"),
        "{}",
        h.state().shell.status
    );
    let wired = picture(&mut h);
    let (hit, total) = wire_on_edges(&h, &shaded, &wired, &sample);
    assert!(
        hit * 10 >= total * 9,
        "wire on only {hit} of {total} sampled edges of the skin"
    );
    // the button is drawn pressed in while the wire is on
    assert_eq!(
        pressed_in(&h),
        Some(true),
        "the button is pressed in while the wire is on"
    );

    // ---- the Z key: wire only, dark faces
    h.key_press(egui::Key::Z);
    h.run_steps(4);
    assert_eq!(h.state().shell.wire, WireMode::WireOnly);
    let only = picture(&mut h);
    let dark = tris
        .iter()
        .filter(|c| {
            let m = [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
            let (x, y) = px(&h, &only, m);
            let (x, y) = (x.round() as i64, y.round() as i64);
            // (the darkest of the middle and its four neighbours: a face a few pixels across,
            // in a view made lower by the Sculpt tab's brush bar, has a wire next to its middle;
            // a shaded face is light all over)
            [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .map(|(dx, dy)| only.at(x + dx, y + dy))
                .fold(f64::MAX, f64::min)
                < 45.0
        })
        .count();
    assert!(
        dark * 10 >= tris.len() * 8,
        "{dark} of {} faces are dark",
        tris.len()
    );
    // the wire is lighter than the face on the edges
    let mut light = 0;
    for c in &sample {
        let m = [0, 1, 2].map(|k| (c[0][k] + c[1][k]) / 2.0);
        let (x, y) = px(&h, &only, m);
        let near = |dx, dy| only.at(x.round() as i64 + dx, y.round() as i64 + dy);
        if [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .any(|(dx, dy)| near(*dx, *dy) > 80.0)
        {
            light += 1;
        }
    }
    assert!(
        light * 10 >= sample.len() * 8,
        "{light} of {}",
        sample.len()
    );

    // ---- Z again: shaded, and the picture is the plain one
    h.key_press(egui::Key::Z);
    h.run_steps(4);
    assert_eq!(h.state().shell.wire, WireMode::Shaded);
    let back = picture(&mut h);
    assert_eq!(
        back.rgba, shaded.rgba,
        "shaded is as it was, with no wire left"
    );

    // ---- the View tab's button is the same setting
    button(&mut h, VIEW_TAB, "Wireframe");
    assert_eq!(h.state().shell.wire, WireMode::ShadedWire);
    button(&mut h, SCULPT_TAB, "Wireframe");
    assert_eq!(h.state().shell.wire, WireMode::WireOnly);
    button(&mut h, VIEW_TAB, "Wireframe");
    assert_eq!(h.state().shell.wire, WireMode::Shaded);
    // kept between runs, and the key is one of those that can be changed
    let mut s = h.state().shell.settings();
    s.wire = WireMode::WireOnly;
    let mut loaded = Settings::default();
    loaded.load_from(&s.to_json());
    assert_eq!(loaded.wire, WireMode::WireOnly);
    assert_eq!(s.to_json()["wire_mode"], json!("wire_only"));

    // ---- a stroke with the brush while the wire is on
    button(&mut h, VIEW_TAB, "Wireframe");
    assert_eq!(h.state().shell.wire, WireMode::ShadedWire);
    let before = h.state().shell.sculpt_view().unwrap().clone();
    let v0 = call(&h, "sculpt.list", json!({}))["result"]["sculpts"][0]["volume"]
        .as_f64()
        .unwrap();
    button(&mut h, SCULPT_TAB, "Draw");
    assert_eq!(
        h.state().shell.wire,
        WireMode::ShadedWire,
        "the brush leaves the view as it is"
    );
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let on_screen = |p: V3| {
        let (x, y, _) = cam
            .project(p, f64::from(rect.width()), f64::from(rect.height()))
            .unwrap();
        egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
    };
    let path: Vec<egui::Pos2> = (0..=12)
        .map(|i| {
            let f = f64::from(i) / 12.0;
            on_screen([15.0 + 30.0 * f, 20.0, 30.0])
        })
        .collect();
    h.hover_at(path[0]);
    h.step();
    h.drag_at(path[0]);
    h.step();
    h.run_steps(2);
    for p in &path[1..path.len() - 1] {
        h.hover_at(*p);
        h.run_steps(2);
    }
    h.hover_at(*path.last().unwrap());
    h.step();
    h.drop_at(*path.last().unwrap());
    h.run_steps(3);
    settle(&mut h, "the stroke", |a| {
        !a.shell.sculpt.stroking && a.shell.sculpt.idle()
    });
    h.run_steps(8);
    settle(&mut h, "the skin", |a| a.shell.sculpt.idle());
    h.run_steps(5);
    let after = h.state().shell.sculpt_view().unwrap().clone();
    assert_ne!(
        after.revision, before.revision,
        "the stroke changed the skin"
    );
    let v1 = call(&h, "sculpt.list", json!({}))["result"]["sculpts"][0]["volume"]
        .as_f64()
        .unwrap();
    assert!(v1 > v0 + 1.0, "the brush added material: {v0} -> {v1}");
    assert_eq!(
        h.state().shell.wire,
        WireMode::ShadedWire,
        "still on after the stroke"
    );
    // the vertices that rose, and the wire of the skin as it is now (on triangles that moved)
    let moved: Vec<usize> = (0..after.positions.len().min(before.positions.len()))
        .filter(|&i| (after.positions[i][2] - before.positions[i][2]).abs() > 0.3)
        .collect();
    assert!(moved.len() > 10, "{} vertices rose", moved.len());
    let raised = |p: V3| {
        moved
            .iter()
            .any(|&i| after.positions[i].map(f64::from) == p)
    };
    let new_tris = skin_triangles(&h, raised);
    assert!(
        new_tris.len() > 8,
        "{} triangles of the new bump",
        new_tris.len()
    );
    let wired_after = picture(&mut h);
    mode(&mut h, WireMode::Shaded);
    let plain_after = picture(&mut h);
    mode(&mut h, WireMode::ShadedWire);
    let (hit, total) = wire_on_edges(&h, &plain_after, &wired_after, &new_tris);
    assert!(
        hit * 10 >= total * 8,
        "the wire is on {hit} of {total} edges of the new bump"
    );
    // and the old skin's wire is not left: the picture is not the one from before the stroke
    assert_ne!(wired_after.rgba, wired.rgba);

    // ---- more triangles than the cap: the status line says what is drawn
    h.state_mut().shell.wire_cap = 50;
    h.state_mut().shell.docs[0].dirty = true;
    h.run_steps(4);
    assert!(
        h.state().shell.status.contains("only the sharp edges"),
        "{}",
        h.state().shell.status
    );
}
