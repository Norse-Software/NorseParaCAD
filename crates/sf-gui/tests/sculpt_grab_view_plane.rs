#![allow(clippy::unwrap_used, clippy::expect_used)]
//! BUG-54 (tester feedback): the Grab brush must move what it holds 1:1 in the plane of the
//! view, the way the pointer goes on the screen: right is right, left is left, up is up, and
//! never into the body. A plate (60 x 40 x 30) with a sculpt over its body is grabbed on its
//! front face with the mouse and dragged a known number of pixels. The vertex at the middle of
//! the brush must move by the screen vector worked out here from the camera alone:
//!
//! * orthographic: `dx * h_view / height` along the camera's right and `-dy * h_view / height`
//!   along its up (pixels grow downwards), where `h_view` is the height of the world the view
//!   shows;
//! * perspective: the same with `h_view` the height the view shows at the depth of the grabbed
//!   point, `depth * 2 * tan(fov / 2)`.
//!
//! The vertex at the middle of the brush has the full weight (falloff 1 at the centre, strength
//! 1), so it moves by the whole vector. "Stop at surfaces" is off: the guard may hold a stroke
//! back, and this test is about the direction.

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
use sf_viewport::OrbitCamera;

const SCULPT_TAB: usize = 5;

type V3 = [f64; 3];

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(10));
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

fn idle(a: &App) -> bool {
    !a.shell.sculpt.stroking && a.shell.sculpt.idle()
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

/// The plate with a sculpt over its body and the Grab brush in the hand.
fn plate_with_grab() -> Harness<'static, App> {
    let project = std::env::temp_dir().join(format!("sf-grab-plane-{}", std::process::id()));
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
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the plate", |a| {
        a.shell.docs[0].id.is_some() && !a.shell.docs[0].bodies.is_empty()
    });
    h.state_mut().shell.sculpt.new_resolution = 24;
    button(&mut h, "Create Sculpt");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Create")
        .click();
    settle(&mut h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
            && a.shell.docs[0].sculpts.len() == 1
    });
    settle(&mut h, "quiet", idle);
    button(&mut h, "Grab");
    let s = &mut h.state_mut().shell.sculpt;
    s.radius = 6.0;
    s.strength = 1.0;
    s.collide = false;
    h.run_steps(3);
    h
}

fn points(h: &Harness<'static, App>) -> Vec<V3> {
    call(h, "sculpt.mesh", json!({"include_mesh": true}))["result"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [0, 1, 2].map(|k| p[k].as_f64().unwrap()))
        .collect()
}

fn set_camera(h: &mut Harness<'static, App>, cam: OrbitCamera) {
    h.state_mut().shell.docs[0].camera = cam;
    h.run_steps(3);
    assert_eq!(h.state().shell.docs[0].camera, cam, "the camera stays put");
}

/// Grab at the world point `at` (on the front face) and drag the pointer by `(dx, dy)` pixels in
/// eight moves; then the move of the vertex that moved most, and the camera and the size of the
/// view the drag was made in.
fn grab(h: &mut Harness<'static, App>, at: V3, dx: f32, dy: f32) -> (V3, OrbitCamera, egui::Rect) {
    let before = points(h);
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(at, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    let start = egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32);
    h.hover_at(start);
    h.step();
    h.drag_at(start);
    h.run_steps(3);
    for k in 1..=8 {
        let f = k as f32 / 8.0;
        h.hover_at(start + egui::vec2(dx * f, dy * f));
        h.run_steps(2);
    }
    let end = start + egui::vec2(dx, dy);
    h.drop_at(end);
    h.run_steps(3);
    settle(h, "the drag", idle);
    h.run_steps(5);
    settle(h, "the drag", idle);
    let after = points(h);
    assert_eq!(before.len(), after.len());
    let moved = before
        .iter()
        .zip(&after)
        .map(|(a, b)| [b[0] - a[0], b[1] - a[1], b[2] - a[2]])
        .max_by(|a, b| len(*a).total_cmp(&len(*b)))
        .unwrap();
    (moved, cam, rect)
}

fn len(v: V3) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn undo(h: &mut Harness<'static, App>) {
    call(h, "session.undo", json!({}));
    h.run_steps(5);
    settle(h, "the undo", idle);
}

fn close(got: V3, want: V3, what: &str) {
    let d = [0, 1, 2].map(|k| got[k] - want[k]);
    assert!(
        len(d) < 1e-6 * (1.0 + len(want)),
        "{what}: the vertex moved {got:?}, the screen vector is {want:?}"
    );
}

#[test]
fn grab_moves_the_vertex_by_the_screen_vector_right_left_up_and_on_a_turned_camera() {
    let mut h = plate_with_grab();
    // Front, orthographic: the eye at -Y looking along +Y, Z up, so the screen's right is +X
    // and its up is +Z, and a pixel is `view height / pixels` millimetres
    let front = OrbitCamera {
        target: [30.0, 20.0, 15.0],
        distance: 300.0,
        towards: [0.0, -1.0, 0.0],
        up: [0.0, 0.0, 1.0],
        perspective: false,
        fov_deg: 45.0,
    };
    set_camera(&mut h, front);
    let at = [30.0, 0.0, 15.0];
    for (what, dx, dy) in [
        ("right", 40.0f32, 0.0f32),
        ("left", -40.0, 0.0),
        ("up", 0.0, -30.0),
    ] {
        let (moved, cam, rect) = grab(&mut h, at, dx, dy);
        let mm = cam.view_height() / f64::from(rect.height());
        // right: +X, up on the screen (dy < 0): +Z; nothing along Y, into the plate
        let want = [f64::from(dx) * mm, 0.0, -f64::from(dy) * mm];
        close(moved, want, what);
        assert!(moved[1].abs() < 1e-9, "{what}: along Y {}", moved[1]);
        undo(&mut h);
    }

    // turned: 35 degrees from Front towards Right and 20 degrees up, in perspective; a drag up
    // and to the right at once
    let (a, b) = (35.0_f64.to_radians(), 20.0_f64.to_radians());
    let towards = [a.sin() * b.cos(), -a.cos() * b.cos(), b.sin()];
    // up: Z made square to the line of sight
    let z = [0.0, 0.0, 1.0];
    let along = towards[2];
    let up = [0, 1, 2].map(|k| z[k] - along * towards[k]);
    let up = up.map(|c| c / len(up));
    let turned = OrbitCamera {
        target: [30.0, 20.0, 15.0],
        distance: 250.0,
        towards,
        up,
        perspective: true,
        fov_deg: 45.0,
    };
    set_camera(&mut h, turned);
    let (dx, dy) = (36.0f32, -24.0f32);
    let (moved, cam, rect) = grab(&mut h, at, dx, dy);
    // the screen's axes: right = forward x up, with forward from the eye to the target
    let forward = towards.map(|c| -c);
    let right = [
        forward[1] * up[2] - forward[2] * up[1],
        forward[2] * up[0] - forward[0] * up[2],
        forward[0] * up[1] - forward[1] * up[0],
    ];
    let eye = [0, 1, 2].map(|k| cam.target[k] + cam.distance * towards[k]);
    let depth = (0..3).map(|k| (at[k] - eye[k]) * forward[k]).sum::<f64>();
    let mm = depth * 2.0 * (cam.fov_deg.to_radians() / 2.0).tan() / f64::from(rect.height());
    let want = [0, 1, 2].map(|k| (f64::from(dx) * right[k] - f64::from(dy) * up[k]) * mm);
    close(moved, want, "turned camera");
}
