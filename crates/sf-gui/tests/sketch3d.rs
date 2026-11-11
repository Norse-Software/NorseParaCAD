#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A finished sketch is drawn dashed in the 3D view until a later feature uses it (or the eye in
//! the Model tree is on), can be hidden with the eye, and a click on it picks it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketch3d::{DASH_OFF, DASH_ON, dashes};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
/// One window at a time: several graphics devices at once in one process can crash it.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sk3d-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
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

/// A circle of radius `r` about the origin of `plane`, as a finished sketch. Returns its number.
fn circle(h: &mut Harness<'static, App>, plane: &str, r: f64) -> i64 {
    let s = call(h, "sketch.new", json!({"plane": plane}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    let c = call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [0, 0], "radius": r}),
    );
    assert_eq!(c["ok"], json!(true), "{c}");
    settle(h, "the sketch to be listed", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.id == s && f.outline.is_some())
    });
    // the view looks at all of it, as the window fits the camera when the first body is made
    let rect = view_rect(h);
    h.state_mut().shell.docs[0].camera.fit(
        ([-150.0; 3], [150.0; 3]),
        f64::from(rect.width()) / f64::from(rect.height()),
        1.1,
    );
    h.run_steps(4);
    s
}

fn painted(h: &Harness<'static, App>) -> Vec<sf_gui::sketch3d::Dash> {
    h.state().shell.docs[0].sketch3d.painted.clone()
}

fn view_rect(h: &Harness<'static, App>) -> egui::Rect {
    h.get_by_label("3D view").rect()
}

/// The ring of a circle of radius `r` in the plane through the origin spanned by `u` and `v`,
/// on the screen, worked out here from the camera alone.
fn ring(h: &Harness<'static, App>, u: [f64; 3], v: [f64; 3], r: f64) -> Vec<Pos2> {
    let rect = view_rect(h);
    let cam = h.state().shell.docs[0].camera;
    (0..=720)
        .map(|k| {
            let t = (k as f64 / 720.0) * std::f64::consts::TAU;
            let p = [0, 1, 2].map(|i| r * (t.cos() * u[i] + t.sin() * v[i]));
            let (x, y, _) = cam
                .project(p, f64::from(rect.width()), f64::from(rect.height()))
                .unwrap();
            pos2(rect.min.x + x as f32, rect.min.y + y as f32)
        })
        .collect()
}

fn near_line(p: Pos2, line: &[Pos2]) -> f32 {
    line.windows(2)
        .map(|w| {
            let ab = w[1] - w[0];
            let t = ((p - w[0]).dot(ab) / ab.length_sq().max(1e-9)).clamp(0.0, 1.0);
            (p - (w[0] + ab * t)).length()
        })
        .fold(f32::MAX, f32::min)
}

#[test]
fn a_finished_sketch_is_drawn_dashed_in_its_own_plane_until_it_is_used() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let s = circle(&mut h, "XZ", 125.0);
    let dashes_now = painted(&h);
    let rect = view_rect(&h);
    assert!(dashes_now.len() > 20, "a dashed ring: {}", dashes_now.len());
    // inside the view
    for d in &dashes_now {
        assert!(
            rect.contains(d.a) && rect.contains(d.b),
            "{d:?} outside {rect:?}"
        );
        assert_eq!(d.sketch, s);
    }
    // dashed: short pieces with gaps between them
    let total: f32 = dashes_now.iter().map(|d| (d.b - d.a).length()).sum();
    let longest = dashes_now
        .iter()
        .map(|d| (d.b - d.a).length())
        .fold(0.0, f32::max);
    assert!(longest <= DASH_ON + 0.5, "{longest}");
    let gaps = dashes_now
        .windows(2)
        .filter(|w| (w[1].a - w[0].b).length() > DASH_OFF * 0.6)
        .count();
    assert!(
        gaps * 2 > dashes_now.len(),
        "gaps: {gaps} of {}",
        dashes_now.len()
    );
    // the ring lies in the XZ plane: x = r cos t, z = r sin t, y = 0 (formula, from the camera)
    let truth = ring(&h, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 125.0);
    for d in &dashes_now {
        assert!(near_line(d.a, &truth) < 1.0, "{:?} is off the ring", d.a);
        assert!(near_line(d.b, &truth) < 1.0, "{:?} is off the ring", d.b);
    }
    // and goes all the way round: the dashes cover the share of the ring that the pattern says
    let ring_len: f32 = truth.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let share = DASH_ON / (DASH_ON + DASH_OFF);
    assert!(
        (total / ring_len - share).abs() < 0.08,
        "{} of the ring is dashed, expected {share}",
        total / ring_len
    );
    // used by an extrude: not drawn any more
    let e = call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 50, "extent": "symmetric"}),
    );
    assert_eq!(e["result"]["built"], json!(true), "{e}");
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    assert!(painted(&h).is_empty(), "the sketch is used");
}

#[test]
fn the_eye_in_the_tree_hides_a_sketch_and_shows_a_used_one() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let s = circle(&mut h, "XY", 40.0);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == s)
        .unwrap()
        .name
        .clone();
    assert!(!painted(&h).is_empty());
    h.get_by_label(&format!("Hide sketch {name}")).click();
    h.run_steps(3);
    assert!(painted(&h).is_empty(), "hidden with the eye");
    h.get_by_label(&format!("Show sketch {name}")).click();
    h.run_steps(3);
    assert!(!painted(&h).is_empty(), "shown again");
    // a sketch that is used is hidden until the eye is turned on
    let e = call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 10}),
    );
    assert_eq!(e["result"]["built"], json!(true), "{e}");
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    h.get_by_label(&format!("Hide sketch {name}")).click();
    h.run_steps(3);
    assert!(painted(&h).is_empty());
}

#[test]
fn a_used_sketch_is_shown_with_the_eye() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let s = circle(&mut h, "XY", 40.0);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == s)
        .unwrap()
        .name
        .clone();
    let e = call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 10}),
    );
    assert_eq!(e["result"]["built"], json!(true), "{e}");
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    assert!(painted(&h).is_empty());
    h.get_by_label(&format!("Show sketch {name}")).click();
    h.run_steps(3);
    assert!(!painted(&h).is_empty(), "the eye shows a used sketch");
}

#[test]
fn a_click_on_the_dashed_sketch_picks_it_and_extrude_starts_with_it() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let a = circle(&mut h, "XY", 40.0);
    let b = circle(&mut h, "XY", 80.0);
    // the newest is the default; the click picks the older one
    let truth = ring(&h, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 40.0);
    let at = truth[100];
    // keep clear of the other ring
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == a)
        .unwrap()
        .name
        .clone();
    assert_eq!(h.state().shell.status, format!("Selected sketch {name}"));
    assert_eq!(h.state().shell.docs[0].selected_feature, Some(a));
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Extrude")
        .click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["sketch_id"],
        json!(a),
        "not the newest sketch {b}"
    );
}

#[test]
fn dashes_follow_the_formula() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // a straight line of 100 px: dashes of 7 with gaps of 4, the last one cut short
    let line = [pos2(0.0, 0.0), pos2(100.0, 0.0)];
    let d = dashes(&line, 7.0, 4.0);
    assert_eq!(d.len(), 10);
    for (k, p) in d.iter().enumerate() {
        let start = 11.0 * k as f32;
        assert!((p[0].x - start).abs() < 1e-3, "{k}: {p:?}");
        let end = (start + 7.0).min(100.0);
        assert!((p[1].x - end).abs() < 1e-3, "{k}: {p:?}");
    }
    // a corner: no dash is a chord across it
    let corner = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0)];
    for p in dashes(&corner, 7.0, 4.0) {
        assert!(p[0].x == p[1].x || p[0].y == p[1].y, "{p:?}");
    }
}

#[test]
fn the_box_a_part_with_only_a_sketch_is_fitted_to_is_the_sketch() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    circle(&mut h, "XZ", 125.0);
    let d = &mut h.state_mut().shell.docs[0];
    let (lo, hi) = d.sketch3d.extent(&d.features, d.scene_gen).expect("a box");
    // x and z run from -r to r, and the sketch lies in y = 0
    for (got, want) in lo.iter().zip([-125.0, 0.0, -125.0]) {
        assert!((got - want).abs() < 1e-6, "{lo:?}");
    }
    for (got, want) in hi.iter().zip([125.0, 0.0, 125.0]) {
        assert!((got - want).abs() < 1e-6, "{hi:?}");
    }
}

#[test]
fn finish_sketch_leaves_the_sketch_drawn_in_the_view() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    h.get_by_label("XY plane (top)").click();
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    let c = call(
        &h,
        "sketch.add_circle",
        json!({"sketch": h.state().shell.sketch.as_ref().unwrap().feature, "center": [0, 0], "radius": 30}),
    );
    assert_eq!(c["ok"], json!(true));
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    h.run_steps(3);
    h.get_by_label("Finish Sketch").click();
    h.run_steps(3);
    assert!(h.state().shell.sketch.is_none());
    settle(&mut h, "the outline", |a| {
        a.shell.docs[0].features.iter().any(|f| {
            f.outline
                .as_ref()
                .is_some_and(|o| o["entities"].as_array().is_some_and(|e| !e.is_empty()))
        })
    });
    let rect = view_rect(&h);
    h.state_mut().shell.docs[0].camera.fit(
        ([-40.0; 3], [40.0; 3]),
        f64::from(rect.width()) / f64::from(rect.height()),
        1.1,
    );
    h.run_steps(4);
    let now = painted(&h);
    assert!(!now.is_empty(), "the finished sketch is in the view");
    assert!(now.iter().all(|d| rect.contains(d.a) && rect.contains(d.b)));
}

#[test]
fn a_rectangle_is_drawn_where_its_corners_are_in_the_plane() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let s = call(&h, "sketch.new", json!({"plane": "XZ"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    let r = call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [20, 10], "corner2": [60, 40]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the rectangle", |a| {
        a.shell.docs[0].features.iter().any(|f| {
            f.outline
                .as_ref()
                .is_some_and(|o| o["entities"].as_array().is_some_and(|e| e.len() == 4))
        })
    });
    let rect = view_rect(&h);
    h.state_mut().shell.docs[0].camera.fit(
        ([-10.0; 3], [80.0; 3]),
        f64::from(rect.width()) / f64::from(rect.height()),
        1.1,
    );
    h.run_steps(4);
    // the sketch's u runs along world x and its v along world z in the XZ plane
    let cam = h.state().shell.docs[0].camera;
    let at = |u: f64, v: f64| {
        let (x, y, _) = cam
            .project(
                [u, 0.0, v],
                f64::from(rect.width()),
                f64::from(rect.height()),
            )
            .unwrap();
        pos2(rect.min.x + x as f32, rect.min.y + y as f32)
    };
    let outline = [
        at(20.0, 10.0),
        at(60.0, 10.0),
        at(60.0, 40.0),
        at(20.0, 40.0),
        at(20.0, 10.0),
    ];
    let now = painted(&h);
    assert!(now.len() >= 8);
    for d in &now {
        assert!(
            near_line(d.a, &outline) < 1.0 && near_line(d.b, &outline) < 1.0,
            "{d:?}"
        );
    }
}
