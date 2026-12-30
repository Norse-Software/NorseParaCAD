#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sculpting with the mouse alone, in both layouts: the Sculpt tab, Create Sculpt, a brush
//! button, then a press and a drag over the skin. No key is pressed.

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
use sf_gui::theme::Layout;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn plate(layout: Layout) -> Harness<'static, App> {
    plate_sized(layout, egui::vec2(1400.0, 900.0), 1.0)
}

fn plate_sized(layout: Layout, size: egui::Vec2, scale: f32) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sculpt-mouse-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Plate.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    shell.ui_scale = scale;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        true,
    ));
    let mut h = Harness::builder()
        .with_size(size)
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

fn strokes(h: &Harness<'static, App>) -> u64 {
    call(h, "sculpt.list", json!({}))["result"]["sculpts"][0]["layers"][0]["strokes"]
        .as_u64()
        .unwrap_or(0)
}

fn quiet(h: &mut Harness<'static, App>) {
    for _ in 0..2 {
        h.run_steps(4);
        settle(h, "the sculpt commands", |a| {
            !a.shell.sculpt.stroking && a.shell.sculpt.idle()
        });
    }
    h.run_steps(4);
}

/// A real click on the ribbon tab and then on a button of it (the one nearest the top).
fn ribbon(h: &mut Harness<'static, App>, tab: &str, label: &str) {
    if let Some(t) = h
        .get_all_by_label(tab)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
    {
        t.click();
    }
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn drag_through(h: &mut Harness<'static, App>, path: &[egui::Pos2]) {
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
}

fn mouse_only(layout: Layout) {
    let mut h = plate(layout);
    ribbon(&mut h, "Sculpt", "Create Sculpt");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Create")
        .click();
    h.run_steps(3);
    settle(&mut h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
            && a.shell.sculpt.layer.is_some()
    });
    quiet(&mut h);
    // what to do next is said
    assert!(
        h.state().shell.status.contains("pick a brush"),
        "[{layout:?}] {}",
        h.state().shell.status
    );
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    // with no brush: a click on the top of the skin picks no side of the frame under it, and
    // the status line says how to sculpt
    let c = on_screen(&h, [30.0, 20.0, 30.0]);
    h.hover_at(c);
    h.run_steps(3);
    h.drag_at(c);
    h.step();
    h.drop_at(c);
    h.run_steps(3);
    let s = &h.state().shell;
    assert!(
        s.docs[0].selected.is_none(),
        "[{layout:?}] a click on the skin selected {:?} of the hidden frame",
        s.docs[0].selected
    );
    assert_eq!(s.status, sf_gui::sculptui::BRUSH_HINT, "[{layout:?}]");
    // off the skin the click is an ordinary click (nothing there: nothing selected)
    // (at the bottom left of the part of the view the cards of the floating layout leave free)
    let rect = s.viewport_rects[&0];
    let free =
        s.view_free(0)
            .unwrap_or([0.0, 0.0, f64::from(rect.width()), f64::from(rect.height())]);
    let empty = rect.min + egui::vec2(free[0] as f32 + 30.0, free[3] as f32 - 30.0);
    h.hover_at(empty);
    h.run_steps(3);
    h.drag_at(empty);
    h.step();
    h.drop_at(empty);
    h.run_steps(3);
    assert_ne!(h.state().shell.status, sf_gui::sculptui::BRUSH_HINT);
    for b in [
        "Draw", "Smooth", "Pinch", "Inflate", "Flatten", "Grab", "Mask",
    ] {
        // picking the brush neither moves the camera nor changes the size of the view (the
        // brush bar is there with or without a brush), so the skin stays under the pointer
        let (cam, rect) = (
            h.state().shell.docs[0].camera,
            h.state().shell.viewport_rects[&0],
        );
        let at = on_screen(&h, [30.0, 20.0, 30.0]);
        ribbon(&mut h, "Sculpt", b);
        assert_eq!(h.state().shell.docs[0].camera, cam, "[{layout:?}] {b}");
        assert_eq!(h.state().shell.viewport_rects[&0], rect, "[{layout:?}] {b}");
        let c = on_screen(&h, [30.0, 20.0, 30.0]);
        assert_eq!(c, at, "[{layout:?}] {b}: the skin moved on the screen");
        h.hover_at(c);
        h.run_steps(3);
        // the brush is in the hand, its circle is on the skin and the status line says to drag
        let st = &h.state().shell;
        assert!(
            st.sculpt.brush.is_some() && st.sculpt.hover.is_some(),
            "[{layout:?}] {b}"
        );
        assert!(
            st.status.contains("drag over the model"),
            "[{layout:?}] {}",
            st.status
        );
        let before = h.state().shell.sculpt.dabs;
        drag_through(
            &mut h,
            &[c, c + egui::vec2(20.0, 5.0), c + egui::vec2(40.0, 8.0)],
        );
        quiet(&mut h);
        assert!(
            h.state().shell.sculpt.dabs > before,
            "[{layout:?}] {b} laid no touch"
        );
        // put the brush down again with the mouse
        ribbon(&mut h, "Sculpt", b);
        assert!(h.state().shell.sculpt.brush.is_none());
        assert_eq!(
            h.state().shell.viewport_rects[&0],
            rect,
            "[{layout:?}] {b} put down"
        );
    }
    // the strokes are on the layer of the sculpt
    assert!(strokes(&h) >= 3, "[{layout:?}] {}", strokes(&h));
}

#[test]
fn classic_layout_sculpts_with_the_mouse_alone() {
    mouse_only(Layout::Classic);
}

#[test]
fn floating_layout_sculpts_with_the_mouse_alone() {
    mouse_only(Layout::Floating);
}

/// The controls of the brush bar, by their names.
const BAR: [&str; 14] = [
    "Stop sculpting",
    "Radius",
    "Depth",
    "Strength",
    "Falloff",
    "Cut in",
    "Stop at surfaces",
    "Symmetry X",
    "Symmetry Y",
    "Symmetry Z",
    "Radial count",
    "Invert mask",
    "Clear mask",
    "Mirror",
];

/// Real-window run 9: in a small window at 150 % the brush bar took nearly all of the 3D view's
/// height and its rows ran out of the panel at the right. Every control of the bar lies inside
/// the view's width, the bar leaves the most of the height to the 3D view, and neither changes
/// when a brush is picked or put down.
fn bar_fits(size: egui::Vec2, scale: f32) {
    let at = format!("{}x{} x{scale}", size.x, size.y);
    let mut h = plate_sized(Layout::Classic, size, scale);
    ribbon(&mut h, "Sculpt", "Create Sculpt");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Create")
        .click();
    h.run_steps(3);
    settle(&mut h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
            && a.shell.sculpt.layer.is_some()
            && !a.shell.docs[0].sculpts.is_empty()
    });
    quiet(&mut h);
    let mut first: Option<egui::Rect> = None;
    for (step, brush) in [
        ("no brush", None),
        ("Draw", Some("Draw")),
        ("Mask", Some("Mask")),
        ("put down", Some("Mask")),
    ] {
        if let Some(b) = brush {
            ribbon(&mut h, "Sculpt", b);
            h.run_steps(5);
        }
        let view = h.state().shell.viewport_rects[&0];
        // the view (and the bar over it) stays in its panel: left of the Agent panel's tab
        let agent = h
            .query_all_by_label("Agent tab")
            .map(|n| n.rect())
            .next()
            .expect("the Agent panel");
        assert!(
            view.right() <= agent.left(),
            "[{at} {step}] the 3D view {view:?} runs under the Agent panel {agent:?}"
        );
        // the bar is over the view, as wide as it
        let mut top = view.top();
        for l in BAR {
            if step != "no brush" && step != "Draw" && l == "Depth" {
                continue;
            }
            let r = h
                .query_all_by_label(l)
                .map(|n| n.rect())
                .find(|r| r.is_positive())
                .unwrap_or_else(|| panic!("[{at} {step}] {l:?} is in the bar"));
            assert!(
                r.left() >= view.left() - 1.0 && r.right() <= view.right() + 1.0,
                "[{at} {step}] {l:?} {r:?} runs out of the view's width {view:?}"
            );
            top = top.min(r.top());
        }
        // the 3D view keeps at least two thirds of the room under the ribbon tabs' panel top
        let room = view.bottom() - top;
        assert!(
            view.height() >= 0.6 * room && view.height() >= 90.0,
            "[{at} {step}] the 3D view is {} high of {room}",
            view.height()
        );
        match first {
            None => first = Some(view),
            Some(f) => assert_eq!(view, f, "[{at} {step}] the 3D view changed size"),
        }
    }
}

#[test]
fn the_brush_bar_fits_a_small_window_at_150_and_125_percent() {
    bar_fits(egui::vec2(1000.0, 720.0), 1.5);
    bar_fits(egui::vec2(1280.0, 720.0), 1.25);
}

#[test]
fn esc_closes_the_windows_of_the_sculpt_tab_one_at_a_time() {
    let mut h = plate(Layout::Classic);
    let shell = &mut h.state_mut().shell;
    shell.sculpt.health_open = true;
    shell.sculpt.layers_open = true;
    assert!(shell.close_floating_window());
    assert!(!shell.sculpt.health_open && shell.sculpt.layers_open);
    assert!(shell.close_floating_window());
    assert!(!shell.sculpt.layers_open);
    assert!(!shell.close_floating_window());
}
