#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]
//! The new kinds of the Supports window done with the mouse (F16.10c comb, F16.10e tunnel /
//! bridge block, F16.10d sprue ear, F16.8 / F16.10f tree): a comb and a tree are placed where
//! the wing's underside is clicked and stop the gap under it; the tunnel block's removal is
//! chosen in the window; the quick switches that were grey (comb, tunnel block, sprue ear, tree)
//! are on and change what Suggest makes. The part is the T of `print_support_ui.rs` (a column
//! 10 x 10 x 20 and a shelf 40 x 10 x 4 on it from x = -15, level undersides at z = 20), moved
//! by (95, 95, 0) on the plate.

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
use sf_gui::printsupport::{OVERHANG_BODY, SUPPORT_BODY};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::{reach, reach_label};

static N: AtomicUsize = AtomicUsize::new(0);

/// The plate place of the T minus its place as modelled.
const SHIFT: [f64; 3] = [95.0, 95.0, 0.0];

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!(
        "sf-print-support-contour-ui-{}-{n}",
        std::process::id()
    ));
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

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Role::ComboBox, list).click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn wing(p: [f64; 3]) -> bool {
    (p[2] - 20.0).abs() < 1e-6
        && ((-13.0..-2.0).contains(&p[0]) || (12.0..23.0).contains(&p[0]))
        && (2.0..8.0).contains(&p[1])
}

#[test]
fn a_comb_and_a_tree_go_where_the_wing_is_clicked_and_stop_the_gap_under_it() {
    let mut h = window();
    look_from(&mut h, [0.3, -1.0, -0.45]);
    click(&mut h, "Support Comb");
    assert_eq!(h.state().shell.print.support.tool.as_deref(), Some("comb"));
    // the direction of the lamellae, dragged in the window (1 degree a point)
    // (scrolled into view first: the sidebar's rows are a little taller than they were)
    let r = reach(&mut h, Role::SpinButton, "Fin angle").rect();
    drag_px(&mut h, r.center(), r.center() + egui::vec2(30.0, 0.0));
    let angle = h.state().shell.print.support.fin_angle;
    assert!(angle > 20.0, "{angle}");
    let (at, _) = on_model(&h, "a wing's underside", wing);
    let before = answers(&h);
    press(&mut h, at);
    wait_list(&mut h, before, 1);
    let s = &listed(&h)[0];
    assert_eq!(s["type"], json!("comb"), "{s}");
    assert_eq!(s["made"], json!(true), "{s}");
    // its lamellae stop the gap under the level underside, over the click
    assert!((f(&s["top"]) - 19.8).abs() < 1e-9, "{s}");
    let (o, d) = ray(&h, at);
    let want = level(o, d, 20.0);
    for k in 0..3 {
        assert!((f(&s["anchor"][k]) - want[k]).abs() < 1e-3, "{s}");
    }
    // its lamellae run that way on the plate (the T is not turned)
    let a = angle.to_radians();
    for (k, want) in [a.cos(), a.sin(), 0.0].into_iter().enumerate() {
        assert!((f(&s["along"][k]) - want).abs() < 1e-3, "{s}");
    }
    assert!(
        h.state().shell.status.contains("Support Comb 1 placed"),
        "{}",
        h.state().shell.status
    );
    // drawn
    assert!(
        h.state().shell.docs[0]
            .bodies
            .iter()
            .any(|b| b.id == SUPPORT_BODY + 1)
    );
    // taken away (it hides the wing), then a tree clicked there: its branches stop the gap
    let before = answers(&h);
    call(&h, "print.support_remove", json!({"id": 1}));
    h.state_mut().shell.print_support_request();
    wait_list(&mut h, before, 0);
    click(&mut h, "Tree");
    let (at, _) = on_model(&h, "a wing's underside", wing);
    let before = answers(&h);
    press(&mut h, at);
    wait_list(&mut h, before, 1);
    let t = listed(&h)
        .into_iter()
        .find(|s| s["type"] == json!("tree"))
        .unwrap();
    assert_eq!(t["made"], json!(true), "{t}");
    assert!(t["pieces"].as_u64().unwrap() >= 2, "{t}");
    for c in t["contacts"].as_array().unwrap() {
        assert!((f(&c[2]) - 19.8).abs() < 1e-9);
    }
    // drawn
    let ids: Vec<u32> = h.state().shell.docs[0]
        .bodies
        .iter()
        .filter(|b| b.id > SUPPORT_BODY && b.id < OVERHANG_BODY)
        .map(|b| b.id - SUPPORT_BODY)
        .collect();
    assert_eq!(ids, [t["id"].as_u64().unwrap() as u32], "{ids:?}");
}

#[test]
fn the_tunnel_blocks_removal_is_chosen_in_the_window() {
    let mut h = window();
    call(
        &h,
        "print.support_add",
        json!({"type": "tunnel", "at": [87.5, 100], "length": 10, "width": 8}),
    );
    let before = answers(&h);
    h.state_mut().shell.print_support_request();
    wait_list(&mut h, before, 1);
    let line = sf_gui::printsupport::support_line(&listed(&h)[0]);
    assert!(line.contains("Tunnel Block"), "{line}");
    // (the list of supports is in the sidebar, which scrolls)
    reach_label(&mut h, &line).click();
    h.run_steps(3);
    let before = answers(&h);
    choose(&mut h, "Removal of support 1", "Crushable");
    settle(&mut h, "crushable", |a| {
        a.shell.print.support.answers > before
            && a.shell.print.support.supports()[0]["removal"] == json!("crushable")
    });
    let s = &listed(&h)[0];
    assert_eq!(s["removal"], json!("crushable"));
    // walls of 1.2 round a channel: less than the plain block (10 x 8 x 19.8)
    assert!(f(&s["volume_mm3"]) < 10.0 * 8.0 * 19.8 - 1.0, "{s}");
    let before = answers(&h);
    choose(&mut h, "Removal of support 1", "Twistable");
    settle(&mut h, "twistable", |a| {
        a.shell.print.support.answers > before
            && a.shell.print.support.supports()[0]["removal"] == json!("twistable")
    });
    let s = &listed(&h)[0];
    assert!(
        (f(&s["volume_mm3"]) - 3f64.sqrt() / 2.0 * 64.0 * 19.8).abs() < 1e-3,
        "{s}"
    );
}

#[test]
fn the_switches_that_were_grey_are_on_and_change_what_suggest_makes() {
    let mut h = window();
    for (name, on) in [
        ("Support comb", true),
        ("Tunnel / bridge block", true),
        ("Sprue mouse ear", false),
        ("Tree support", false),
    ] {
        let n = h.get_by_role_and_label(Role::CheckBox, name);
        assert!(!n.accesskit_node().is_disabled(), "{name}");
        let lit = n
            .accesskit_node()
            .toggled()
            .is_some_and(|t| t != egui::accesskit::Toggled::False);
        assert_eq!(lit, on, "{name}");
    }
    // Tree support on: Suggest makes trees under the wings (and mouse ears on the corners)
    reach(&mut h, Role::CheckBox, "Tree support").click();
    h.run_steps(3);
    assert!(h.state().shell.print.support.tree);
    let before = answers(&h);
    click(&mut h, "Suggest supports");
    settle(&mut h, "the trees", |a| {
        a.shell.print.support.answers >= before + 2 && !a.shell.print.support.supports().is_empty()
    });
    let list = listed(&h);
    let trees = list.iter().filter(|s| s["type"] == json!("tree")).count();
    assert!(trees >= 2, "{list:?}");
    assert!(
        list.iter()
            .all(|s| s["type"] == json!("tree") || s["type"] == json!("mouse_ear"))
    );
    // Sprue mouse ear on, tree off: sprue ears on the column's corners instead of mouse ears
    // (on two of them: the column is 10 wide, less than an ear's width, as for mouse ears)
    reach(&mut h, Role::CheckBox, "Tree support").click();
    reach(&mut h, Role::CheckBox, "Sprue mouse ear").click();
    h.run_steps(3);
    let before = answers(&h);
    click(&mut h, "Suggest supports");
    settle(&mut h, "the sprue ears", |a| {
        a.shell.print.support.answers >= before + 2
            && a.shell
                .print
                .support
                .supports()
                .iter()
                .any(|s| s["type"] == json!("sprue_ear"))
    });
    let list = listed(&h);
    assert_eq!(
        list.iter()
            .filter(|s| s["type"] == json!("sprue_ear"))
            .count(),
        2,
        "{list:?}"
    );
    assert!(
        !list
            .iter()
            .any(|s| s["type"] == json!("mouse_ear") || s["type"] == json!("tree"))
    );
    // the cavity switches are built now (experimental), and enabled with bodies on the plate
    for (name, ..) in sf_gui::printsupport::CAVITY_SWITCHES {
        let n = h.get_by_role_and_label(Role::CheckBox, name);
        assert!(!n.accesskit_node().is_disabled(), "{name}");
    }
}
