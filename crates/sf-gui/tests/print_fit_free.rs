#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Fit in the Print tab frames the model in what the plate strip and the tool bar leave free of
//! the 3D view, not in the whole view (where they covered the top of the model). Drawn on the
//! software Vulkan device like `print_plate_reframe.rs`: after a real Fit, the pixels the model
//! covers in the picture (the bed is off, so nothing else is drawn) lie clear of both rectangles,
//! and inside the view, at 1280 x 720 and 1600 x 900 pixels, at 100 % and 200 % interface size.
//! The model is a tall, wide box, so it fills the free area and would reach the top of the view
//! if Fit used all of it.
//!
//! One test in this file: two software devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, pos2};
use egui_kittest::Harness;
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
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

/// The box round the pixels of the picture that are not the background, in points of the view
/// (from the view's top left corner), with the share of the picture they fill.
fn model_box(h: &mut Harness<'static, App>, view: Rect) -> (Rect, f32) {
    let bg = h.state().shell.view_background();
    let (w, hh, px) = h
        .state_mut()
        .shell
        .view_rgba(0)
        .expect("the view is on the card");
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    let mut drawn = 0u64;
    for y in 0..hh {
        for x in 0..w {
            let k = ((y * w + x) * 4) as usize;
            let d = (0..3)
                .map(|c| (i32::from(px[k + c]) - i32::from(bg[c])).abs())
                .max()
                .unwrap();
            if d > 6 {
                drawn += 1;
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    assert!(drawn > 0, "nothing is drawn in the view");
    // pixels to points of the view, then to the window
    let (kx, ky) = (view.width() / w as f32, view.height() / hh as f32);
    let r = Rect::from_min_max(
        pos2(view.left() + x0 as f32 * kx, view.top() + y0 as f32 * ky),
        pos2(
            view.left() + (x1 + 1) as f32 * kx,
            view.top() + (y1 + 1) as f32 * ky,
        ),
    );
    (r, drawn as f32 / (w * hh) as f32)
}

#[test]
fn fit_in_the_print_tab_leaves_the_plate_strip_and_the_tool_bar_free() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-print-fit-free-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.show_print = true;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1600.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 60, "c": 40}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(5);
    // the Print tab (the last tab of a part), with the bed off so that only the model is drawn
    h.state_mut().shell.ribbon_tab = sf_gui::ribbon::tabs_now(false, false).len();
    h.run_steps(3);
    assert!(h.state().shell.on_print_tab());
    // this test is about the view's own size: the right-hand panel the tab opens (printright.rs)
    // is put away, as a person with a small window would
    h.run_steps(3);
    h.state_mut().shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    h.run_steps(5);
    settle(&mut h, "the print state", |a| a.shell.print.state.is_some());
    h.state_mut().shell.print.bed.hidden = true;
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(5);

    for (w, hh, scale) in [
        (1280.0, 720.0, 1.0),
        (1280.0, 720.0, 2.0),
        (1600.0, 900.0, 1.0),
        (1600.0, 900.0, 2.0),
    ] {
        let scope = format!("{w}x{hh} at {} %", scale * 100.0);
        h.set_size(egui::vec2(w, hh));
        h.state_mut().shell.set_scale(scale);
        h.run_steps(8);
        // Fit, as a person asks for it (the F key and the View tab button run this command)
        h.state_mut().shell.run_command("Fit");
        h.run_steps(8);
        let s = &h.state().shell;
        let view = s.viewport_rects[&s.active];
        let strip = s
            .print
            .plates
            .strip
            .unwrap_or_else(|| panic!("{scope}: no strip"));
        let bar = s
            .print
            .tools
            .bar
            .unwrap_or_else(|| panic!("{scope}: no tool bar"));
        let (model, share) = model_box(&mut h, view);
        assert!(
            share > 0.02,
            "{scope}: the model is only {:.1} % of the view",
            share * 100.0
        );
        assert!(
            view.expand(1.0).contains_rect(model),
            "{scope}: the model {model:?} runs off the view {view:?}"
        );
        for (what, r) in [("plate strip", strip), ("tool bar", bar)] {
            assert!(
                view.expand(1.0).contains_rect(r),
                "{scope}: the {what} {r:?} is not in the view {view:?}"
            );
            assert!(
                !model.intersects(r),
                "{scope}: the model {model:?} lies under the {what} {r:?}"
            );
        }
        // and it is framed, not a speck in the free area
        let free_h = view.bottom() - strip.bottom().max(bar.bottom());
        assert!(
            model.height() > 0.4 * free_h || model.width() > 0.4 * view.width(),
            "{scope}: the model {model:?} is small in the free area ({free_h} points high)"
        );
    }
}
