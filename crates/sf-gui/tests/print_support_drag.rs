#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Supports placed, moved and changed by dragging (F16, UI point 2.1): a kind pressed on
//! the toolbar and dragged onto the model shows a live ghost of the support snapped to the point
//! under the pointer and is placed where it is let go (Esc stops, letting go over the window
//! does nothing); a support dragged in the 3D view shows its ghost where it would stand; the
//! handles of the selected support turn a fin (Shift: 15 degree steps) and resize it. Every
//! expected number is worked out here from the ray through the pixel, on the same part as
//! `print_support_ui.rs` (a T standing with the middle of its footprint at (100, 100): the
//! model is moved by (95, 95, 0), the wings' undersides are level at z = 20).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printsupport::{GHOST_BODY, HandleKind, OVERHANG_BODY, SUPPORT_BODY, handle_value};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::reach;

static N: AtomicUsize = AtomicUsize::new(0);

/// The plate place of the T minus its place as modelled.
const SHIFT: [f64; 3] = [95.0, 95.0, 0.0];

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-support-drag-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
    );
    settle(&mut h, "the T", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(lo, hi)| (lo[0] + 15.0).abs() < 1e-6 && (hi[2] - 24.0).abs() < 1e-6)
    });
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [100, 100]}),
    );
    show_print(&mut h);
    click(&mut h, "Supports");
    settle(&mut h, "the supports window", |a| {
        a.shell.print.support.list.is_some() && a.shell.print.state.is_some()
    });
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

fn click(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Role::Button, label).click();
    h.run_steps(3);
}

fn show_print(h: &mut Harness<'static, App>) {
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    // since F20 the Print tab switches Show on plate on by itself and draws the bed (its bodies
    // count in the view's bounds and list); this test is about the part as before
    h.state_mut().shell.print.bed.hidden = true;
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(2);
}

/// The supports as the command gives them.
fn listed(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "print.support_list", json!({}))["result"]["supports"]
        .as_array()
        .cloned()
        .unwrap()
}

/// The answers counted so far, to wait for the next list after a change.
fn answers(h: &Harness<'static, App>) -> u64 {
    h.state().shell.print.support.answers
}

/// Wait until the window has a list again after `before` answers, with `n` supports.
fn wait_list(h: &mut Harness<'static, App>, before: u64, n: usize) {
    settle(h, "the list", |a| {
        a.shell.print.support.answers >= before + 2 && a.shell.print.support.supports().len() == n
    });
    h.run_steps(3);
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn norm(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / l)
}

/// Look at the T from `towards` (the side the eye is on) and fit it in the view.
fn look_from(h: &mut Harness<'static, App>, towards: [f64; 3]) {
    h.run_steps(10);
    let rect = h.state().shell.viewport_rects[&0];
    let d = &mut h.state_mut().shell.docs[0];
    let t = norm(towards);
    let z = [0.0, 0.0, 1.0];
    let k = t[2];
    d.camera.towards = t;
    d.camera.up = norm([z[0] - k * t[0], z[1] - k * t[1], z[2] - k * t[2]]);
    d.camera.fit(
        d.bounds.unwrap(),
        f64::from(rect.width()) / f64::from(rect.height()),
        2.2,
    );
    // (the Supports window used to cover the left of the view, and the part was panned to the
    // right of it; the sidebar is a panel beside the view now, nothing covers it)
    d.dirty = true;
    h.run_steps(3);
}

/// The ray through a point of the screen, as the view makes it.
fn ray(h: &Harness<'static, App>, at: egui::Pos2) -> ([f64; 3], [f64; 3]) {
    let rect = h.state().shell.viewport_rects[&0];
    h.state().shell.docs[0].camera.ray(
        f64::from(at.x - rect.min.x),
        f64::from(at.y - rect.min.y),
        f64::from(rect.width()),
        f64::from(rect.height()),
    )
}

/// Where a ray meets the level plane at height `z` (worked out here).
fn level(o: [f64; 3], d: [f64; 3], z: f64) -> [f64; 3] {
    let t = (z - o[2]) / d[2];
    [o[0] + t * d[0], o[1] + t * d[1], z]
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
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
    h.step();
    h.run_steps(3);
}

/// Whether a point of the screen is the 3D view's (no window over it).
fn free(h: &Harness<'static, App>, p: egui::Pos2) -> bool {
    let rect = h.state().shell.viewport_rects[&0];
    rect.shrink(2.0).contains(p)
        && h.ctx
            .layer_id_at(p)
            .is_none_or(|l| l == egui::LayerId::background())
}

/// A place on the screen with no window over it where the first thing under the pointer (a
/// body of the view, or a support) is what `want` takes, and the point hit (found by casting
/// rays over the view); the middle one of all such places.
fn find_pixel(
    h: &Harness<'static, App>,
    what: &str,
    want: impl Fn(u32, [f64; 3]) -> bool,
) -> (egui::Pos2, [f64; 3]) {
    let rect = h.state().shell.viewport_rects[&0];
    let d = &h.state().shell.docs[0];
    let mut found: Vec<(egui::Pos2, [f64; 3])> = Vec::new();
    let mut y = rect.min.y + 2.0;
    while y < rect.max.y {
        let mut x = rect.min.x + 2.0;
        while x < rect.max.x {
            let p = egui::pos2(x, y);
            if free(h, p) {
                let (o, dir) = ray(h, p);
                let hit =
                    sf_viewport::ray_hit(d.bodies.iter().filter(|b| b.id < OVERHANG_BODY), o, dir);
                if let Some(hit) = hit
                    && want(hit.body, hit.point)
                {
                    found.push((p, hit.point));
                }
            }
            x += 3.0;
        }
        y += 3.0;
    }
    assert!(
        !found.is_empty(),
        "{what} is not seen: view {rect:?}, cam {:?}, bounds {:?}",
        d.camera,
        d.bounds
    );
    found[found.len() / 2]
}

/// A place on the screen where support `id` is seen, and the point hit.
fn on_support(h: &Harness<'static, App>, id: u32) -> (egui::Pos2, [f64; 3]) {
    find_pixel(h, &format!("support {id}"), |b, _| b == SUPPORT_BODY + id)
}

/// A place on the model (not a support) where `want` holds for the point hit.
fn on_model(
    h: &Harness<'static, App>,
    what: &str,
    want: impl Fn([f64; 3]) -> bool,
) -> (egui::Pos2, [f64; 3]) {
    find_pixel(h, what, |b, p| b < SUPPORT_BODY && want(p))
}

// ---- helpers of the drag tests ----

fn centre_of(h: &mut Harness<'static, App>, label: &str) -> egui::Pos2 {
    // (in the scrolled sidebar: brought into view first, as a person would scroll)
    reach(h, Role::Button, label).rect().center()
}

/// Press at `from` and keep the button down.
fn grab(h: &mut Harness<'static, App>, from: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
}

/// Move the pointer (button down) from `from` to `to` in a few steps.
fn toward(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    for k in 1..=6 {
        let t = k as f32 / 6.0;
        h.hover_at(from + (to - from) * t);
        h.run_steps(2);
    }
}

fn ghost_bounds(h: &Harness<'static, App>) -> Option<([f64; 3], [f64; 3])> {
    h.state().shell.docs[0]
        .bodies
        .iter()
        .find(|b| b.id == GHOST_BODY)
        .and_then(|b| b.bounds())
}

fn preview_at(a: &App) -> Option<[f64; 2]> {
    let i = a.shell.print.support.preview.info.as_ref()?;
    Some([i["at"][0].as_f64()?, i["at"][1].as_f64()?])
}

fn near2(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

/// A pixel on the left and one on the right wing's underside.
fn wings(h: &Harness<'static, App>) -> (egui::Pos2, egui::Pos2) {
    let (a, _) = on_model(h, "the left wing's underside", |p| {
        (p[2] - 20.0).abs() < 1e-6 && (-13.0..-2.0).contains(&p[0]) && (2.0..8.0).contains(&p[1])
    });
    let (b, _) = on_model(h, "the right wing's underside", |p| {
        (p[2] - 20.0).abs() < 1e-6 && (12.0..23.0).contains(&p[0]) && (2.0..8.0).contains(&p[1])
    });
    (a, b)
}

fn plate_of(want: [f64; 3]) -> [f64; 2] {
    [want[0] + SHIFT[0], want[1] + SHIFT[1]]
}

// ---- pure formulas ----

#[test]
fn the_handle_formulas_are_worked_out() {
    use HandleKind::{Rotate, Scale};
    // a quarter turn about the support: from +X to +Y adds 90 degrees
    let v = handle_value(Rotate, 10.0, [1.0, 0.0], [0.0, 2.0], [1.0, 0.0], false, 2.0);
    assert!((v - 100.0).abs() < 1e-9, "{v}");
    // the short way round the +-180 line: from 170 to -170 degrees is +20, not -340
    let (a, b) = (170f64.to_radians(), (-170f64).to_radians());
    let v = handle_value(
        Rotate,
        0.0,
        [a.cos(), a.sin()],
        [b.cos(), b.sin()],
        [1.0, 0.0],
        false,
        2.0,
    );
    assert!((v - 20.0).abs() < 1e-9, "{v}");
    // Shift: steps of 15 degrees (37 degrees from a start of 0 is 30; 38 is 45)
    for (deg, want) in [(37.0f64, 30.0), (38.0, 45.0), (-7.0, 0.0), (-8.0, -15.0)] {
        let r = deg.to_radians();
        let v = handle_value(
            Rotate,
            0.0,
            [1.0, 0.0],
            [r.cos(), r.sin()],
            [1.0, 0.0],
            true,
            2.0,
        );
        assert!((v - want).abs() < 1e-9, "{deg}: {v}");
    }
    // a size grows by twice the distance dragged along the axis (the handle is at the half)
    let v = handle_value(Scale, 20.0, [5.0, 0.0], [8.0, 1.0], [1.0, 0.0], false, 2.0);
    assert!((v - 26.0).abs() < 1e-9, "{v}");
    // across the axis nothing changes, against it the size shrinks, never below the least
    let v = handle_value(Scale, 20.0, [5.0, 0.0], [5.0, 9.0], [1.0, 0.0], false, 2.0);
    assert!((v - 20.0).abs() < 1e-9, "{v}");
    let v = handle_value(
        Scale,
        20.0,
        [5.0, 0.0],
        [-30.0, 0.0],
        [1.0, 0.0],
        false,
        2.0,
    );
    assert!((v - 2.0).abs() < 1e-9, "{v}");
}

// ---- placing by dragging a kind from the toolbar ----

#[test]
fn a_kind_dragged_from_the_toolbar_shows_a_ghost_that_follows_the_pointer_and_is_placed_on_release()
{
    let mut h = window();
    look_from(&mut h, [0.3, -1.0, -0.45]);
    let (left, right) = wings(&h);
    let button = centre_of(&mut h, "Thumbtack");
    // the button is in the window: a place on the model is not
    assert!(!free(&h, button));
    assert!(free(&h, left) && free(&h, right));
    let undo_before = h.state().shell.live.as_ref().unwrap().undo.len();
    grab(&mut h, button);
    toward(&mut h, button, left);
    // the point under the pointer is the ray's hit on the level underside
    let (o, d) = ray(&h, left);
    let want = level(o, d, 20.0);
    let w1 = plate_of(want);
    settle(&mut h, "the first ghost", |a| {
        preview_at(a).is_some_and(|p| near2(p, w1))
    });
    let drag = h.state().shell.print.support.place.clone().unwrap();
    assert_eq!(drag.kind, "thumbtack");
    let snap = drag.snap.unwrap();
    for k in 0..3 {
        assert!(
            (snap.point[k] - want[k]).abs() < 1e-3,
            "{:?} vs {want:?}",
            snap.point
        );
        assert!(
            (snap.near[k] - want[k]).abs() < 1e-3,
            "{:?} vs {want:?}",
            snap.near
        );
    }
    // the ghost is a body of the view, over the spot (its foot is 10 wide), its tip the gap
    // under the face
    let (lo, hi) = ghost_bounds(&h).expect("the ghost is drawn");
    assert!(
        lo[0] < want[0] && want[0] < hi[0] && lo[1] < want[1] && want[1] < hi[1],
        "{lo:?} {hi:?}"
    );
    assert!((hi[2] - 19.8).abs() < 1e-3, "{hi:?}");
    // nothing is kept while it is dragged: no support, no undo step
    assert!(listed(&h).is_empty());
    assert_eq!(
        h.state().shell.live.as_ref().unwrap().undo.len(),
        undo_before
    );
    // the ghost follows the pointer to the other wing
    toward(&mut h, left, right);
    let (o, d) = ray(&h, right);
    let want2 = level(o, d, 20.0);
    let w2 = plate_of(want2);
    assert!((w2[0] - w1[0]).abs() > 5.0);
    settle(&mut h, "the second ghost", |a| {
        preview_at(a).is_some_and(|p| near2(p, w2))
    });
    let (lo2, hi2) = ghost_bounds(&h).unwrap();
    assert!(
        lo2[0] > hi[0] - 1.0 || lo2[0] > lo[0] + 5.0,
        "{lo2:?} {hi2:?}"
    );
    assert!(listed(&h).is_empty());
    // let go: placed where the pointer is, the ghost is gone
    let before = answers(&h);
    h.drop_at(right);
    wait_list(&mut h, before, 1);
    let s = &listed(&h)[0];
    assert_eq!(s["type"], json!("thumbtack"));
    for k in 0..3 {
        assert!(
            (f(&s["anchor"][k]) - want2[k]).abs() < 1e-3,
            "{} vs {want2:?}",
            s["anchor"]
        );
    }
    assert!(near2([f(&s["at"][0]), f(&s["at"][1])], w2));
    assert!(h.state().shell.print.support.place.is_none());
    assert!(h.state().shell.print.support.preview.shape.is_none());
    h.run_steps(3);
    assert!(ghost_bounds(&h).is_none());
    assert!(h.state().shell.status.contains("Thumbtack 1 placed"));
    // one step of undo takes it away again
    let r = call(&h, "session.undo", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert!(listed(&h).is_empty());
}

#[test]
fn esc_stops_a_kind_being_dragged_and_places_nothing() {
    let mut h = window();
    look_from(&mut h, [0.3, -1.0, -0.45]);
    // a place on the left wing's underside where a shark fin is built (near the column its fin
    // meets the column and no ghost is made; the middle pixel of the underside moved when the
    // view got another size)
    let (left, _) = on_model(&h, "the left wing's underside, away from the column", |p| {
        (p[2] - 20.0).abs() < 1e-6 && (-12.0..-8.0).contains(&p[0]) && (3.0..7.0).contains(&p[1])
    });
    let button = centre_of(&mut h, "Shark Fin");
    grab(&mut h, button);
    toward(&mut h, button, left);
    settle(&mut h, "the ghost", |a| {
        a.shell.print.support.preview.shape.is_some()
    });
    assert!(ghost_bounds(&h).is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.print.support.place.is_none());
    assert!(h.state().shell.print.support.preview.shape.is_none());
    assert!(ghost_bounds(&h).is_none());
    assert!(
        h.state().shell.status.contains("stopped"),
        "{}",
        h.state().shell.status
    );
    // let go over the model anyway, and wait for anything that could still come back
    h.drop_at(left);
    h.run_steps(3);
    std::thread::sleep(Duration::from_millis(400));
    h.run_steps(5);
    assert!(listed(&h).is_empty());
    assert!(ghost_bounds(&h).is_none());
    assert!(h.state().shell.print.support.tool.is_none());
}

#[test]
fn a_kind_let_go_over_the_window_places_nothing() {
    let mut h = window();
    look_from(&mut h, [0.3, -1.0, -0.45]);
    // a mouse ear needs a corner where the body stands on the plate within 6 mm of the place
    // (print.support_add says no_corner otherwise): a place on the left wing's underside near
    // the column. The middle of the whole underside, which the other tests take, was 12 mm from
    // the column's corners once the view got another size when the window became a sidebar.
    let (left, _) = on_model(&h, "the left wing's underside near the column", |p| {
        (p[2] - 20.0).abs() < 1e-6 && (-4.0..-1.0).contains(&p[0]) && (1.0..4.0).contains(&p[1])
    });
    let button = centre_of(&mut h, "Mouse Ear");
    grab(&mut h, button);
    toward(&mut h, button, left);
    settle(&mut h, "the ghost", |a| {
        a.shell.print.support.preview.shape.is_some()
    });
    // back to the window: the ghost goes, and letting go there is not a placing
    toward(&mut h, left, button);
    assert!(
        h.state()
            .shell
            .print
            .support
            .place
            .as_ref()
            .unwrap()
            .snap
            .is_none()
    );
    assert!(h.state().shell.print.support.preview.shape.is_none());
    h.drop_at(button);
    h.run_steps(5);
    std::thread::sleep(Duration::from_millis(300));
    h.run_steps(3);
    assert!(listed(&h).is_empty());
    assert!(h.state().shell.status.contains("nothing was placed"));
    assert!(ghost_bounds(&h).is_none());
}

#[test]
fn a_click_on_a_kind_and_then_on_the_model_still_places_it() {
    let mut h = window();
    look_from(&mut h, [0.3, -1.0, -0.45]);
    click(&mut h, "Pillar");
    assert_eq!(
        h.state().shell.print.support.tool.as_deref(),
        Some("pillar")
    );
    let (left, _) = wings(&h);
    let before = answers(&h);
    press(&mut h, left);
    wait_list(&mut h, before, 1);
    let (o, d) = ray(&h, left);
    let want = level(o, d, 20.0);
    let s = &listed(&h)[0];
    assert_eq!(s["type"], json!("pillar"));
    for k in 0..3 {
        assert!(
            (f(&s["anchor"][k]) - want[k]).abs() < 1e-3,
            "{} vs {want:?}",
            s["anchor"]
        );
    }
    // the click did not leave a ghost or a drag behind
    assert!(h.state().shell.print.support.place.is_none());
    assert!(h.state().shell.print.support.preview.shape.is_none());
}

// ---- moving a support shows its ghost ----

#[test]
fn a_support_dragged_in_the_view_shows_its_ghost_where_it_would_stand_and_is_moved_on_release() {
    let mut h = window();
    call(
        &h,
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let before = answers(&h);
    h.state_mut().shell.print_support_request();
    wait_list(&mut h, before, 1);
    look_from(&mut h, [0.4, -1.0, -0.3]);
    let (from, grab_at) = on_support(&h, 1);
    let was = listed(&h)[0]["at"].clone();
    // a drag that keeps it under the wing, found as in the move test
    let mut chosen = None;
    for (dx, dy) in [
        (40.0, 0.0),
        (-40.0, 0.0),
        (25.0, 10.0),
        (-25.0, 10.0),
        (15.0, 0.0),
    ] {
        let to = from + egui::vec2(dx, dy);
        if !free(&h, to) {
            continue;
        }
        let (o, d) = ray(&h, to);
        let p = level(o, d, grab_at[2]);
        let (x, y) = (87.5 + p[0] - grab_at[0], 100.0 + p[1] - grab_at[1]);
        if (82.5..92.5).contains(&x) && (96.5..103.5).contains(&y) && (x - 87.5).abs() > 0.5 {
            chosen = Some((to, [p[0] - grab_at[0], p[1] - grab_at[1]]));
            break;
        }
    }
    let (to, by) = chosen.expect("a drag that stays under the wing");
    grab(&mut h, from);
    toward(&mut h, from, to);
    let want = [87.5 + by[0], 100.0 + by[1]];
    settle(&mut h, "the ghost of the move", |a| {
        preview_at(a).is_some_and(|p| near2(p, want))
    });
    // the recipe still has it where it was, and the ghost is drawn
    assert_eq!(listed(&h)[0]["at"], was);
    assert!(ghost_bounds(&h).is_some());
    let on_plate = h.state().shell.print.support.drag.unwrap().on_plate();
    assert!((on_plate[0] - by[0]).abs() < 1e-6 && (on_plate[1] - by[1]).abs() < 1e-6);
    let before = answers(&h);
    h.drop_at(to);
    wait_list(&mut h, before, 1);
    let s = &listed(&h)[0];
    assert!(
        near2([f(&s["at"][0]), f(&s["at"][1])], want),
        "{} vs {want:?}",
        s["at"]
    );
    h.run_steps(3);
    assert!(ghost_bounds(&h).is_none());
}

// ---- the handles ----

/// The T with fins suggested under it, the first fin selected, the view from below.
fn with_a_fin() -> (Harness<'static, App>, u32) {
    let mut h = window();
    let r = call(&h, "print.support_suggest", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let before = answers(&h);
    h.state_mut().shell.print_support_request();
    let n = listed(&h).len();
    wait_list(&mut h, before, n);
    let fin = listed(&h)
        .into_iter()
        .find(|s| s["type"] == json!("shark_fin"))
        .expect("a fin");
    let id = fin["id"].as_u64().unwrap() as u32;
    h.state_mut().shell.print.support.selected = Some(id);
    h.state_mut().shell.print_support_draw();
    look_from(&mut h, [0.05, -0.05, -1.0]);
    (h, id)
}

fn handle(
    h: &Harness<'static, App>,
    kind: HandleKind,
) -> (sf_gui::printsupport::Handle, egui::Pos2) {
    let rect = h.state().shell.viewport_rects[&0];
    h.state()
        .shell
        .print_support_handle_points(0, rect)
        .into_iter()
        .find(|(hd, _)| hd.kind == kind)
        .expect("the handle")
}

fn fin(h: &Harness<'static, App>, id: u32) -> Value {
    listed(h)
        .into_iter()
        .find(|s| s["id"].as_u64() == Some(u64::from(id)))
        .unwrap()
}

/// The pointer on the plate plane (plate z = 0, which is z = 0 as modelled too) from the
/// support's place `at` on the plate.
fn from_support(h: &Harness<'static, App>, at: egui::Pos2, support: [f64; 2]) -> [f64; 2] {
    let (o, d) = ray(h, at);
    let q = level(o, d, 0.0);
    [
        q[0] - (support[0] - SHIFT[0]),
        q[1] - (support[1] - SHIFT[1]),
    ]
}

#[test]
fn the_rotation_handle_turns_the_fin_by_the_angle_dragged_and_shift_snaps_to_15_degrees() {
    let (mut h, id) = with_a_fin();
    let s = fin(&h, id);
    let at = [f(&s["at"][0]), f(&s["at"][1])];
    let start = f(&s["angle"]);
    let (hd, p) = handle(&h, HandleKind::Rotate);
    assert!((hd.value - start).abs() < 1e-9);
    assert!(free(&h, p), "the handle is seen at {p:?}");
    // a target a good way round the support
    let g = from_support(&h, p, at);
    let mut chosen = None;
    for (dx, dy) in [
        (0.0, -45.0),
        (0.0, 45.0),
        (45.0, 0.0),
        (-45.0, 0.0),
        (35.0, 35.0),
    ] {
        let to = p + egui::vec2(dx, dy);
        if free(&h, to) {
            let n = from_support(&h, to, at);
            let turn = (n[1].atan2(n[0]) - g[1].atan2(g[0])).to_degrees();
            if turn.abs() > 12.0 && turn.abs() < 150.0 {
                chosen = Some((to, n, turn));
                break;
            }
        }
    }
    let (to, n, turn) = chosen.expect("a place to drag to");
    let want = start + turn;
    grab(&mut h, p);
    toward(&mut h, p, to);
    assert!(h.state().shell.print.support.handle.is_some());
    // the live value and the ghost show it; the recipe keeps the old direction
    let hv = h.state().shell.print.support.handle.clone().unwrap();
    assert!((hv.value - want).abs() < 1e-6, "{} vs {want}", hv.value);
    assert!((hv.now[0] - n[0]).abs() < 1e-6 && (hv.now[1] - n[1]).abs() < 1e-6);
    settle(&mut h, "the ghost of the turn", |a| {
        a.shell
            .print
            .support
            .preview
            .info
            .as_ref()
            .is_some_and(|i| i["angle"].as_f64().is_some_and(|x| (x - want).abs() < 1e-3))
    });
    assert!(ghost_bounds(&h).is_some());
    assert!((f(&fin(&h, id)["angle"]) - start).abs() < 1e-9);
    let (live, _) = handle(&h, HandleKind::Rotate);
    assert!((live.value - want).abs() < 1e-6);
    let before = answers(&h);
    h.drop_at(to);
    let n = listed(&h).len();
    wait_list(&mut h, before, n);
    let s2 = fin(&h, id);
    assert!(
        (f(&s2["angle"]) - want).abs() < 1e-3,
        "{} vs {want}",
        s2["angle"]
    );
    let r = want.to_radians();
    assert!(
        (f(&s2["along"][0]) - r.cos()).abs() < 1e-3 && (f(&s2["along"][1]) - r.sin()).abs() < 1e-3
    );
    // undo gives the old direction back
    let r = call(&h, "session.undo", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert!((f(&fin(&h, id)["angle"]) - start).abs() < 1e-3);

    // with Shift: the angle goes in steps of 15 degrees
    h.state_mut().shell.print_support_request();
    settle(&mut h, "the old direction in the window", |a| {
        a.shell.print.support.supports().iter().any(|s| {
            s["id"].as_u64() == Some(u64::from(id)) && (f(&s["angle"]) - start).abs() < 1e-3
        })
    });
    h.run_steps(3);
    let (_, p) = handle(&h, HandleKind::Rotate);
    let g = from_support(&h, p, at);
    let target = h.state().shell.docs[0].camera.target;
    grab(&mut h, p);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    toward(&mut h, p, to);
    let n = from_support(&h, to, at);
    let turn = (n[1].atan2(n[0]) - g[1].atan2(g[0])).to_degrees();
    let snapped = ((start + turn) / 15.0).round() * 15.0;
    assert!(
        (snapped - (start + turn)).abs() > 0.2,
        "the test needs a turn that is not a step already: {turn}"
    );
    let hv = h.state().shell.print.support.handle.clone().unwrap();
    assert!(
        (hv.value - snapped).abs() < 1e-6,
        "{} vs {snapped}",
        hv.value
    );
    let before = answers(&h);
    h.drop_at(to);
    h.run_steps(2);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    let n = listed(&h).len();
    wait_list(&mut h, before, n);
    assert!((f(&fin(&h, id)["angle"]) - snapped).abs() < 1e-3);
    // Shift with a handle does not pan the camera
    assert_eq!(h.state().shell.docs[0].camera.target, target);
    assert!((snapped / 15.0 - (snapped / 15.0).round()).abs() < 1e-9);
}

#[test]
fn the_size_handle_changes_the_length_by_twice_the_distance_dragged_and_esc_changes_nothing() {
    let (mut h, id) = with_a_fin();
    let s = fin(&h, id);
    let at = [f(&s["at"][0]), f(&s["at"][1])];
    let (hd, p) = handle(&h, HandleKind::Scale);
    assert_eq!(hd.key, "length");
    assert!((hd.value - f(&s["sizes"]["length"])).abs() < 1e-9);
    assert!(free(&h, p), "the handle is seen at {p:?}");
    let g = from_support(&h, p, at);
    // pull it out along the fin: the fin runs along +X on the plate (angle 0)
    assert!(hd.axis[0] > 0.99);
    let mut chosen = None;
    for (dx, dy) in [(30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -30.0)] {
        let to = p + egui::vec2(dx, dy);
        if free(&h, to) {
            let n = from_support(&h, to, at);
            let along = (n[0] - g[0]) * hd.axis[0] + (n[1] - g[1]) * hd.axis[1];
            if along.abs() > 1.5 {
                chosen = Some((to, along));
                break;
            }
        }
    }
    let (to, along) = chosen.expect("a place to drag to");
    let want = ((hd.value + 2.0 * along) * 1000.0).round() / 1000.0;
    // Esc first: nothing changes
    grab(&mut h, p);
    toward(&mut h, p, to);
    let hv = h.state().shell.print.support.handle.clone().unwrap();
    assert!((hv.value - want).abs() < 1e-6, "{} vs {want}", hv.value);
    // the value is shown with the handle
    let (live, _) = handle(&h, HandleKind::Scale);
    assert!(
        live.label.starts_with("length ") && live.label.ends_with(" mm"),
        "{}",
        live.label
    );
    settle(&mut h, "the ghost of the size", |a| {
        a.shell
            .print
            .support
            .preview
            .info
            .as_ref()
            .is_some_and(|i| {
                i["sizes"]["length"]
                    .as_f64()
                    .is_some_and(|x| (x - want).abs() < 1e-6)
            })
    });
    assert!((f(&fin(&h, id)["sizes"]["length"]) - hd.value).abs() < 1e-9);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.print.support.handle.is_none());
    h.drop_at(to);
    h.run_steps(3);
    std::thread::sleep(Duration::from_millis(300));
    h.run_steps(3);
    assert!((f(&fin(&h, id)["sizes"]["length"]) - hd.value).abs() < 1e-9);
    assert!(ghost_bounds(&h).is_none());
    // and now for real
    let (_, p) = handle(&h, HandleKind::Scale);
    grab(&mut h, p);
    toward(&mut h, p, to);
    let before = answers(&h);
    h.drop_at(to);
    let n = listed(&h).len();
    wait_list(&mut h, before, n);
    let now = f(&fin(&h, id)["sizes"]["length"]);
    assert!((now - want).abs() < 2e-3, "{now} vs {want}");
    // undo
    let r = call(&h, "session.undo", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert!((f(&fin(&h, id)["sizes"]["length"]) - hd.value).abs() < 1e-9);
}
