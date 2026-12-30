#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Supports window of the Print tab done with the mouse (F16.4-F16.6, F16.10a, b, d
//! and UI points 2.1 and 2.2): Suggest gives the same supports as the command; a thumbtack
//! is placed where the model is clicked and a mouse ear snaps to the corner; a support dragged in
//! the 3D view moves by the distance dragged on the plate; Delete, Remove and Esc; a size changed
//! in the window is made again; the quick switches. Every expected number is worked out here:
//! the part is a T (a column 10 x 10 x 20 and a shelf 40 x 10 x 4 on it from x = -15), so the
//! wings' undersides are level at z = 20, and it stands with the middle of its footprint at
//! (100, 100) on the plate: the model is moved by (95, 95, 0).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printsupport::{OVERHANG_BODY, SEPARATE_BODIES, SUPPORT_BODY, support_line};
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
        std::env::temp_dir().join(format!("sf-print-support-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 1200.0))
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
        1.2,
    );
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

fn drag_px(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=6 {
        let t = k as f32 / 6.0;
        h.hover_at(from + (to - from) * t);
        h.run_steps(2);
    }
    h.drop_at(to);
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
    assert!(!found.is_empty(), "{what} is not seen");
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

fn drawn(h: &Harness<'static, App>, id: u32) -> Option<([f64; 3], [f64; 3])> {
    h.state().shell.docs[0]
        .bodies
        .iter()
        .find(|b| b.id == SUPPORT_BODY + id)
        .and_then(|b| b.bounds())
}

#[test]
fn suggest_in_the_window_gives_the_supports_the_command_gives_and_draws_them() {
    let mut h = window();
    h.get_by_role_and_label(Role::Button, "Suggest supports");
    let before = answers(&h);
    click(&mut h, "Suggest supports");
    settle(&mut h, "the suggestion", |a| {
        a.shell.print.support.answers >= before + 2 && !a.shell.print.support.supports().is_empty()
    });
    h.run_steps(5);
    let window: Vec<Value> = h.state().shell.print.support.supports();
    let command = listed(&h);
    assert_eq!(window.len(), command.len());
    for (a, b) in window.iter().zip(&command) {
        for k in ["id", "type", "at", "top", "status", "anchor", "gap"] {
            assert_eq!(a[k], b[k], "{k}: {a} vs {b}");
        }
        // every support has its line in the window
        h.get_by_label(&support_line(b));
    }
    // one fin under each wing, its tines the gap (0.2) under the level underside
    let fins: Vec<&Value> = command
        .iter()
        .filter(|s| s["type"] == json!("shark_fin"))
        .collect();
    assert_eq!(fins.len(), 2, "{command:?}");
    for fin in &fins {
        assert!((f(&fin["top"]) - 19.8).abs() < 1e-9, "{fin}");
        // drawn as modelled (a ghost): its highest point is its top
        let id = fin["id"].as_u64().unwrap() as u32;
        let (_, hi) = drawn(&h, id).unwrap();
        assert!((hi[2] - 19.8).abs() < 1e-3, "{hi:?}");
    }
    // the slicer's floating-cantilever warning is explained
    h.get_by_label(SEPARATE_BODIES);
    // on the plate: the same supports, moved with the body
    let model: Vec<([f64; 3], [f64; 3])> = fins
        .iter()
        .map(|s| drawn(&h, s["id"].as_u64().unwrap() as u32).unwrap())
        .collect();
    // the Printer section brought into view (it holds Show on plate): the plate shows them
    click(&mut h, "Print Setup");
    // the window finds its size and place over a few frames
    h.run_steps(20);
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    settle(&mut h, "the supports on the plate", |a| {
        a.shell.docs[0]
            .bodies
            .iter()
            .any(|b| b.id > SUPPORT_BODY && b.bounds().is_some_and(|(lo, _)| lo[0] > 50.0))
    });
    for (s, (lo, hi)) in fins.iter().zip(&model) {
        let (plo, phi) = drawn(&h, s["id"].as_u64().unwrap() as u32).unwrap();
        for k in 0..3 {
            assert!((plo[k] - lo[k] - SHIFT[k]).abs() < 1e-3, "{plo:?} {lo:?}");
            assert!((phi[k] - hi[k] - SHIFT[k]).abs() < 1e-3, "{phi:?} {hi:?}");
        }
    }
    // in the slot colour (the body's slot 1, grey) on the plate
    let fin = h.state().shell.docs[0]
        .bodies
        .iter()
        .find(|b| b.id == SUPPORT_BODY + fins[0]["id"].as_u64().unwrap() as u32)
        .unwrap()
        .colour;
    assert_eq!(fin, [0xD9, 0xD9, 0xD9]);
}

#[test]
fn a_thumbtack_goes_where_the_model_is_clicked_and_a_mouse_ear_snaps_to_the_corner() {
    let mut h = window();
    // from the front and below: the wings' undersides and the column's front are seen
    look_from(&mut h, [0.3, -1.0, -0.45]);
    click(&mut h, "Thumbtack");
    assert_eq!(
        h.state().shell.print.support.tool.as_deref(),
        Some("thumbtack")
    );
    // a click on a wing's underside
    let (at, _) = on_model(&h, "a wing's underside", |p| {
        (p[2] - 20.0).abs() < 1e-6
            && ((-13.0..-2.0).contains(&p[0]) || (12.0..23.0).contains(&p[0]))
            && (2.0..8.0).contains(&p[1])
    });
    let before = answers(&h);
    press(&mut h, at);
    wait_list(&mut h, before, 1);
    let s = &listed(&h)[0];
    assert_eq!(s["type"], json!("thumbtack"));
    // made (a foot near the column is made smaller: "trimmed")
    assert_eq!(s["made"], json!(true), "{s}");
    // the anchor is the point clicked: the ray through the pixel meets the level underside
    let (o, d) = ray(&h, at);
    let want = level(o, d, 20.0);
    for k in 0..3 {
        assert!(
            (f(&s["anchor"][k]) - want[k]).abs() < 1e-3,
            "{} vs {want:?}",
            s["anchor"]
        );
    }
    // and its tip stops the gap under it; on the plate it stands under the click
    assert!((f(&s["top"]) - 19.8).abs() < 1e-9);
    assert!((f(&s["at"][0]) - (want[0] + 95.0)).abs() < 1e-3);
    assert!((f(&s["at"][1]) - (want[1] + 95.0)).abs() < 1e-3);
    assert!(h.state().shell.status.contains("Thumbtack 1 placed: made"));
    // a mouse ear clicked on the column's front face near its lower left corner snaps to it
    click(&mut h, "Mouse Ear");
    let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let nearest = move |p: [f64; 3]| {
        corners
            .into_iter()
            .min_by(|a, b| {
                let d = |c: [f64; 2]| (p[0] - c[0]).hypot(p[1] - c[1]);
                d(*a).total_cmp(&d(*b))
            })
            .unwrap()
    };
    let (at, hit) = on_model(&h, "the column's side near a corner", |p| {
        let c = nearest(p);
        p[2] > 0.1 && p[2] < 2.0 && (p[0] - c[0]).hypot(p[1] - c[1]) < 3.0
    });
    let corner = nearest(hit);
    let before = answers(&h);
    press(&mut h, at);
    wait_list(&mut h, before, 2);
    let e = listed(&h)
        .into_iter()
        .find(|s| s["type"] == json!("mouse_ear"))
        .unwrap();
    assert_eq!(e["anchor"], json!([corner[0], corner[1], 0.0]), "{e}");
    assert_eq!(e["at"], json!([95.0 + corner[0], 95.0 + corner[1]]));
    // Esc stops placing; a click then places nothing
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.print.support.tool.is_none());
    let (at, _) = on_model(&h, "a wing's underside", |p| (p[2] - 20.0).abs() < 1e-6);
    press(&mut h, at);
    h.run_steps(10);
    assert_eq!(listed(&h).len(), 2);
}

#[test]
fn a_support_dragged_in_the_3d_view_moves_by_the_distance_dragged() {
    let mut h = window();
    call(
        &h,
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    // the window asks again when the part changes; here it is asked by hand
    let before = answers(&h);
    h.state_mut().shell.print_support_request();
    wait_list(&mut h, before, 1);
    look_from(&mut h, [0.4, -1.0, -0.3]);
    let (from, grab) = on_support(&h, 1);
    // a drag that keeps it under the wing (x 80 to 95, y 95 to 105 on the plate)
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
        let p = level(o, d, grab[2]);
        let (x, y) = (87.5 + p[0] - grab[0], 100.0 + p[1] - grab[1]);
        if (82.5..92.5).contains(&x) && (96.5..103.5).contains(&y) && (x - 87.5).abs() > 0.5 {
            chosen = Some((to, [p[0] - grab[0], p[1] - grab[1]]));
            break;
        }
    }
    let (to, by) = chosen.expect("a drag that stays under the wing");
    let before = answers(&h);
    drag_px(&mut h, from, to);
    wait_list(&mut h, before, 1);
    let s = &listed(&h)[0];
    // made (a foot near the column is made smaller: "trimmed")
    assert_eq!(s["made"], json!(true), "{s}");
    assert!(
        (f(&s["at"][0]) - (87.5 + by[0])).abs() < 1e-3
            && (f(&s["at"][1]) - (100.0 + by[1])).abs() < 1e-3,
        "{} vs {by:?}",
        s["at"]
    );
    // the camera did not turn while the support was dragged
    assert!(h.state().shell.status.contains("Support 1 moved"));
}

#[test]
fn delete_remove_and_esc_with_the_mouse_and_keys() {
    let mut h = window();
    for at in [[87.5, 100.0], [112.5, 100.0], [83.0, 100.0]] {
        call(
            &h,
            "print.support_add",
            json!({"type": "thumbtack", "at": at}),
        );
    }
    let before = answers(&h);
    h.state_mut().shell.print_support_request();
    wait_list(&mut h, before, 3);
    // 1 and 3 stand 4.5 apart with feet of 10: they touch, and the window says so
    let w = h.state().shell.print.support.warnings.clone();
    assert!(
        w.iter().any(|w| w.contains("Supports 1 and 3 touch")),
        "{w:?}"
    );
    assert!(h.state().shell.status.contains("touch"));
    // a click on support 2 in the 3D view selects it; Delete removes it
    look_from(&mut h, [0.4, -1.0, -0.3]);
    let (at, _) = on_support(&h, 2);
    press(&mut h, at);
    assert_eq!(h.state().shell.print.support.selected, Some(2));
    assert!(h.state().shell.status.contains("Drag it to move it"));
    let before = answers(&h);
    h.key_press(egui::Key::Delete);
    wait_list(&mut h, before, 2);
    let ids: Vec<Value> = listed(&h).iter().map(|s| s["id"].clone()).collect();
    assert_eq!(ids, vec![json!(1), json!(3)]);
    // Remove in the list
    let before = answers(&h);
    click(&mut h, "Remove support 3");
    wait_list(&mut h, before, 1);
    assert!(h.state().shell.print.support.warnings.is_empty());
    // a tool chosen and stopped with Esc; then Esc clears the selection
    click(&mut h, "Pillar");
    assert_eq!(
        h.state().shell.print.support.tool.as_deref(),
        Some("pillar")
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.print.support.tool.is_none());
    let line = support_line(&listed(&h)[0]);
    reach(&mut h, Role::Button, &line).click();
    h.run_steps(3);
    assert_eq!(h.state().shell.print.support.selected, Some(1));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().shell.print.support.selected, None);
    assert_eq!(listed(&h).len(), 1);
}

#[test]
fn a_gap_dragged_in_the_window_is_made_again_against_the_model() {
    let mut h = window();
    call(
        &h,
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let before = answers(&h);
    h.state_mut().shell.print_support_request();
    wait_list(&mut h, before, 1);
    let line = support_line(&listed(&h)[0]);
    reach(&mut h, Role::Button, &line).click();
    h.run_steps(3);
    // the gap's field dragged to the right: 0.01 mm a point
    // (scrolled into view first: it is under the Objects tree in the sidebar's Support tab)
    let r = reach(&mut h, Role::SpinButton, "Support 1 gap").rect();
    let before = answers(&h);
    drag_px(&mut h, r.center(), r.center() + egui::vec2(20.0, 0.0));
    settle(&mut h, "the change", |a| {
        a.shell.print.support.answers >= before + 2
            && a.shell.print.support.supports()[0]["gap"] != json!(0.2)
    });
    h.run_steps(3);
    let s = &listed(&h)[0];
    let gap = f(&s["gap"]);
    assert!(gap > 0.25, "{s}");
    // the tip stops the new gap under the level underside, and is drawn there
    assert!((f(&s["top"]) - (20.0 - gap)).abs() < 1e-9, "{s}");
    let (_, hi) = drawn(&h, 1).unwrap();
    assert!((hi[2] - (20.0 - gap)).abs() < 1e-3, "{hi:?}");
}

#[test]
fn the_quick_switches_show_hide_include_and_add_a_brim() {
    let mut h = window();
    call(
        &h,
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let before = answers(&h);
    h.state_mut().shell.print_support_request();
    wait_list(&mut h, before, 1);
    assert!(drawn(&h, 1).is_some());
    // Show supports off: not drawn; on again: drawn
    reach(&mut h, Role::CheckBox, "Show supports").click();
    h.run_steps(3);
    settle(&mut h, "hidden", |a| {
        !a.shell.docs[0].bodies.iter().any(|b| b.id >= SUPPORT_BODY)
    });
    reach(&mut h, Role::CheckBox, "Show supports").click();
    settle(&mut h, "shown", |a| {
        a.shell.docs[0]
            .bodies
            .iter()
            .any(|b| b.id == SUPPORT_BODY + 1)
    });
    // Show overhang: the wings' undersides, 2 x 15 x 10
    reach(&mut h, Role::CheckBox, "Show overhang").click();
    settle(&mut h, "the overhang", |a| {
        a.shell.docs[0].bodies.iter().any(|b| b.id >= OVERHANG_BODY)
    });
    let area: f64 = h.state().shell.docs[0]
        .bodies
        .iter()
        .filter(|b| b.id >= OVERHANG_BODY)
        .flat_map(|b| b.faces.iter().flatten())
        .map(|m| {
            m.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| {
                    let p = |i: u32| {
                        let o = i as usize * 3;
                        [m.positions[o], m.positions[o + 1], m.positions[o + 2]]
                    };
                    let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
                    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                    let n = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
                })
                .sum::<f64>()
        })
        .sum();
    assert!((area - 300.0).abs() < 1e-3, "{area}");
    // Print supports off: kept, left out
    let before = answers(&h);
    reach(&mut h, Role::CheckBox, "Print supports").click();
    settle(&mut h, "left out", |a| {
        a.shell.print.support.answers > before
            && a.shell.print.support.supports()[0]["include"] == json!(false)
    });
    assert_eq!(listed(&h)[0]["include"], json!(false));
    // Brim on: a brim round the T; off: gone
    let before = answers(&h);
    reach(&mut h, Role::CheckBox, "Brim round the bodies").click();
    wait_list(&mut h, before, 2);
    assert!(listed(&h).iter().any(|s| s["type"] == json!("brim")));
    let before = answers(&h);
    reach(&mut h, Role::CheckBox, "Brim round the bodies").click();
    wait_list(&mut h, before, 1);
    assert!(!listed(&h).iter().any(|s| s["type"] == json!("brim")));
    // the cavity switches are built now (experimental), and enabled with bodies on the plate
    for (name, ..) in sf_gui::printsupport::CAVITY_SWITCHES {
        let n = h.get_by_role_and_label(Role::CheckBox, name);
        assert!(!n.accesskit_node().is_disabled(), "{name}");
    }
}
