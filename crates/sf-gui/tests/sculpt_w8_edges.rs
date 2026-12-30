#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Smooth across a hard edge and a brush that takes hold of a pulled-out spike, done with the
//! mouse on a sculpt of a plate body (tester feedback, wave 8). The plate is 60 wide (x), 40 deep
//! (y) and 30 high (z), from the origin: its top front edge runs along y = 0, z = 30.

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

/// The index of the Sculpt tab among the tabs of a part.
const SCULPT_TAB: usize = 5;

fn plate() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sculpt-w8-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Plate.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        true,
    ));
    shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| {
        a.shell.docs[0].id.is_some() && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    h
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
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn button(h: &mut Harness<'static, App>, label: &str) {
    h.state_mut().shell.ribbon_tab = SCULPT_TAB;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn quiet(h: &mut Harness<'static, App>) {
    h.run_steps(4);
    settle(h, "the sculpt commands", |a| a.shell.sculpt.idle());
    h.run_steps(4);
    settle(h, "the sculpt commands", |a| a.shell.sculpt.idle());
    h.run_steps(2);
}

fn list(h: &Harness<'static, App>) -> Value {
    call(h, "sculpt.list", json!({}))["result"]["sculpts"][0].clone()
}

fn made(h: &mut Harness<'static, App>) {
    button(h, "Create Sculpt");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Create")
        .click();
    h.run_steps(3);
    settle(h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
    });
    quiet(h);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn drag_done(h: &mut Harness<'static, App>) {
    settle(h, "the drag", |a| {
        !a.shell.sculpt.stroking && a.shell.sculpt.idle()
    });
    h.run_steps(5);
    settle(h, "the skin", |a| a.shell.sculpt.idle());
    h.run_steps(5);
}

fn drag_over(h: &mut Harness<'static, App>, from: [f64; 3], to: [f64; 3], n: usize) {
    let path: Vec<egui::Pos2> = (0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            on_screen(h, [0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * f))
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
    let last = *path.last().unwrap();
    h.hover_at(last);
    h.step();
    h.drop_at(last);
    h.run_steps(3);
    drag_done(h);
}

/// The vertices of the evaluated shape, by skin point number.
fn points(h: &Harness<'static, App>) -> Vec<[f64; 3]> {
    let m = call(h, "sculpt.mesh", json!({"include_mesh": true}))["result"].clone();
    m["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [0, 1, 2].map(|k| p[k].as_f64().unwrap()))
        .collect()
}

fn brush(h: &mut Harness<'static, App>, label: &str, radius: f32, depth: f32) {
    button(h, label);
    h.state_mut().shell.sculpt.radius = radius;
    h.state_mut().shell.sculpt.depth = depth;
    h.run_steps(2);
}

#[test]
fn a_smooth_drag_along_the_top_front_edge_rounds_it() {
    let mut h = plate();
    made(&mut h);
    let before = points(&h);
    let v0 = list(&h)["volume"].as_f64().unwrap();
    // the skin points on the middle of the top front edge (where the top and front faces meet)
    let edge: Vec<usize> = (0..before.len())
        .filter(|&i| {
            let p = before[i];
            p[1].abs() < 1e-6 && (p[2] - 30.0).abs() < 1e-6 && p[0] > 25.0 && p[0] < 35.0
        })
        .collect();
    assert!(edge.len() >= 2, "{} points on the edge", edge.len());
    brush(&mut h, "Smooth", 6.0, 1.0);
    for _ in 0..3 {
        drag_over(&mut h, [18.0, 0.0, 30.0], [42.0, 0.0, 30.0], 10);
    }
    let after = points(&h);
    // every one of them went into the plate: back from the front and down from the top
    for &i in &edge {
        assert!(
            after[i][1] > 0.02 && after[i][2] < 29.98,
            "{:?} became {:?}",
            before[i],
            after[i]
        );
    }
    let v1 = list(&h)["volume"].as_f64().unwrap();
    assert!(v1 < v0 - 0.1, "the volume went from {v0} to {v1}");
}

#[test]
fn a_draw_dab_on_the_tip_of_a_pulled_out_spike_moves_the_tip() {
    let mut h = plate();
    made(&mut h);
    let layer = list(&h)["layers"][0]["name"].as_str().unwrap().to_owned();
    // a spike pulled out of the top front edge, out to the front and to the side
    let r = call(
        &h,
        "sculpt.stroke",
        json!({"layer": layer, "point": [30, 0, 30], "radius": 6, "drag": [15, -20, 0],
               "brush": {"kind": "grab", "collide": false}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the spike in the view", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.positions.iter().any(|p| p[1] < -15.0))
    });
    h.run_steps(5);
    let before = points(&h);
    let tip = (0..before.len())
        .min_by(|&a, &b| before[a][1].total_cmp(&before[b][1]))
        .unwrap();
    assert!(before[tip][1] < -15.0, "{:?}", before[tip]);
    // the bare plate's nearest place to the tip is about 15 to the side of where the tip came
    // from, so a brush of radius 4 centred there would not reach it
    brush(&mut h, "Draw", 4.0, 1.0);
    // the spike is two thin sheets: with "Stop at surfaces" a push that drives one through the
    // other is held back (as it should be); here the dab is to show the brush takes hold
    h.state_mut().shell.sculpt.collide = false;
    let dist = |a: [f64; 3], b: [f64; 3]| {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    // a point inside one of the triangles at the tip that the pointer finds there (the tip itself
    // is a corner on the outline)
    let tris: Vec<[usize; 3]> = serde_json::from_value(
        call(&h, "sculpt.mesh", json!({"include_mesh": true}))["result"]["triangle_indices"]
            .clone(),
    )
    .unwrap();
    let mut target = None;
    for t in tris.iter().filter(|t| t.contains(&tip)) {
        let c = [0, 1, 2].map(|k| (before[t[0]][k] + before[t[1]][k] + before[t[2]][k]) / 3.0);
        let q = [0, 1, 2].map(|k| before[tip][k] + 0.5 * (c[k] - before[tip][k]));
        h.hover_at(on_screen(&h, q));
        h.run_steps(3);
        if let Some(hit) = h.state().shell.sculpt.hover.clone()
            && dist(hit.point, q) < 0.05
        {
            target = Some(q);
            break;
        }
    }
    let q = target.expect("a triangle at the tip under the pointer");
    let p = on_screen(&h, q);
    h.hover_at(p);
    h.step();
    h.drag_at(p);
    h.step();
    h.drop_at(p);
    h.run_steps(3);
    drag_done(&mut h);
    let after = points(&h);
    assert!(
        dist(after[tip], before[tip]) > 0.3,
        "the tip stayed at {:?}",
        after[tip]
    );
}
