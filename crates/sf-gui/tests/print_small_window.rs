#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Print tab in a small window at a large interface size (1280 x 720 pixels at 200 %, so 640
//! x 360 points): what floats over the 3D view (the plate strip with its Plate and Body boxes,
//! the tool bar, the card of the tool in hand) stays inside the view, never lies on the sidebar
//! beside it, and leaves a usable part of the view free for the model. The Print tab is opened
//! and a tool is taken with real pointer events.

use std::time::{Duration, Instant};

use eframe::egui::{self, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let v = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

/// A part with two boxes (so the plate strip has its Body row), in the Print tab, in a window of
/// `w` x `h` pixels at `scale`.
fn print_window(w: f32, hh: f32, scale: f32) -> Harness<'static, App> {
    let project =
        std::env::temp_dir().join(format!("sf-print-small-{}-{w}-{scale}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = true;
    shell.ui_scale = scale;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, hh))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    for (name, at) in [("Lid", 40.0), ("Housing", 120.0)] {
        call(
            &h,
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 30, "c": 20, "operation": "new",
                   "body_name": name, "origin": [at, 0, 0]}),
        );
    }
    settle(&mut h, "the bodies", |a| a.shell.docs[0].bodies.len() == 2);
    h.run_steps(3);
    // the Print tab in front (the last tab of a part; how the tab strip is pressed is the
    // ribbon's tests' business)
    h.state_mut().shell.ribbon_tab = sf_gui::ribbon::tabs_now(false, false).len();
    h.run_steps(3);
    assert!(h.state().shell.on_print_tab(), "the Print tab is in front");
    // this test is about the view's own size: the right-hand panel the tab opens (printright.rs)
    // is put away, as a person with a small window would
    h.run_steps(3);
    h.state_mut().shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    h.run_steps(5);
    settle(&mut h, "the plate", |a| {
        a.shell.print.state.is_some() && a.shell.docs[0].bed_shown()
    });
    h.run_steps(8);
    h
}

/// What floats over the view now: the plate strip, the tool bar and the tool's card.
fn floating(h: &Harness<'static, App>) -> Vec<(&'static str, Rect)> {
    let s = &h.state().shell;
    let mut out = Vec::new();
    if let Some(r) = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::printplates::STRIP)))
    {
        out.push(("plate strip", r));
    }
    if let Some(r) = s.print.tools.bar {
        out.push(("tool bar", r));
    }
    if let Some(r) = s.print.tools.card {
        out.push(("tool card", r));
    }
    out
}

/// The share of the view's area that nothing floats over: the free rows under the lowest box
/// (the boxes are at the top) times the width, plus what is free beside the boxes is not
/// counted, so this is the room the model really has.
fn free_below(view: Rect, boxes: &[(&str, Rect)]) -> f32 {
    let lowest = boxes
        .iter()
        .map(|(_, r)| r.bottom())
        .fold(view.top(), f32::max);
    ((view.bottom() - lowest).max(0.0) * view.width()) / view.area()
}

fn check(h: &Harness<'static, App>, scope: &str) {
    let s = &h.state().shell;
    let view = s.viewport_rects[&s.active];
    let side = s.print.side.rect.expect("the sidebar is shown");
    let boxes = floating(h);
    assert!(
        boxes.iter().any(|(n, _)| *n == "plate strip"),
        "{scope}: the plate strip is shown: {boxes:?}"
    );
    for (name, r) in &boxes {
        assert!(
            !r.intersects(side),
            "{scope}: the {name} {r:?} lies on the sidebar {side:?}"
        );
        assert!(
            view.expand(0.5).contains_rect(*r),
            "{scope}: the {name} {r:?} is not inside the 3D view {view:?}"
        );
    }
    // the model has at least half of the view free under what floats at its top
    let free = free_below(view, &boxes);
    assert!(
        free >= 0.5,
        "{scope}: only {:.0} % of the 3D view {view:?} is free under {boxes:?}",
        free * 100.0
    );
}

#[test]
fn at_200_percent_in_1280_by_720_the_print_tab_boxes_stay_in_the_view_and_leave_it_room() {
    let mut h = print_window(1280.0, 720.0, 2.0);
    check(&h, "1280x720 at 200 %");
    // the view is small: the strip and the bar are buttons with menus
    assert!(
        h.query_by_label("Show plate 1").is_none(),
        "the strip is in its menu"
    );
    assert!(
        h.query_by_label("Tool Move").is_none(),
        "the bar is in its menu"
    );

    // the Plates menu holds the strip: + adds plate 2, and the Body plate list puts a body on it
    h.get_by_label("Plates menu").click();
    h.run_steps(3);
    h.get_by_label("Show plate 1");
    h.get_by_label("Add plate").click();
    settle(&mut h, "plate 2", |a| a.shell.print_plates().len() == 2);
    h.run_steps(5);
    if h.query_by_label("Body on plate 2").is_none() {
        // (the menu closed when the plate was added: open it again)
        h.get_by_label("Plates menu").click();
        h.run_steps(3);
    }
    // the body is chosen and put on plate 2 with rows of the menu (no drop-down in a menu)
    h.get_by_label("Plate body Housing").click();
    h.run_steps(3);
    h.get_by_label("Body on plate 2").click();
    h.run_steps(3);
    settle(&mut h, "a body on plate 2", |a| {
        a.shell.print.state.as_ref().is_some_and(|s| {
            s["bodies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["body"] == json!("Housing") && b["plate"] == json!(2))
        })
    });
    // a press outside closes the menu; the strip's button is still in the view's corner
    let s = &h.state().shell;
    let view = s.viewport_rects[&s.active];
    h.hover_at(view.center_bottom() - egui::vec2(0.0, 10.0));
    h.run_steps(2);
    h.event(egui::Event::PointerButton {
        pos: view.center_bottom() - egui::vec2(0.0, 10.0),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.event(egui::Event::PointerButton {
        pos: view.center_bottom() - egui::vec2(0.0, 10.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(5);
    check(&h, "1280x720 at 200 %, two plates");

    // the Print tools menu holds the bar: Move takes the tool, its card opens under the button,
    // inside the view and not on the sidebar, and the button names the tool in hand
    h.get_by_label("Print tools menu").click();
    h.run_steps(3);
    h.get_by_label("Tool Move").click();
    h.run_steps(5);
    assert!(
        h.state().shell.print.tools.tool.is_some(),
        "Move is in hand"
    );
    assert!(h.query_by_label("Tool Move").is_none(), "the menu closed");
    assert!(
        h.state().shell.print.tools.card.is_some(),
        "the card of Move is shown"
    );
    let s = &h.state().shell;
    let view = s.viewport_rects[&s.active];
    let side = s.print.side.rect.unwrap();
    for (name, r) in floating(&h) {
        assert!(!r.intersects(side), "the {name} {r:?} lies on the sidebar");
        assert!(
            view.expand(0.5).contains_rect(r),
            "the {name} {r:?} is not inside the 3D view {view:?}"
        );
    }
}

#[test]
fn at_100_percent_in_a_large_window_the_boxes_are_as_before() {
    // a roomy window keeps the full strip and the one-row bar at the top of the view
    let h = print_window(1600.0, 900.0, 1.0);
    check(&h, "1600x900 at 100 %");
    let s = &h.state().shell;
    let bar = s.print.tools.bar.expect("the tool bar");
    assert!(bar.height() < 50.0, "the bar is one row: {bar:?}");
    assert!(
        h.query_by_label("Plate body").is_some(),
        "the Body box is in the strip"
    );
}
