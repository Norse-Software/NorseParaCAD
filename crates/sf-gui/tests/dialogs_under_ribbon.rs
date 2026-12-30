#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Windows over a small 3D view (run 3: at 150 % in 1280x720 the feature dialogs and the Stress
//! check started at the top of the window, over the quick bar and the ribbon). When the view is
//! too small to hold them they may use more than the view, but in the classic layout only the
//! middle of the window: under the ribbon and above the status bar.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect};
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A part with a box and a sketch, in a window of `size` pixels at `scale`.
fn window(size: egui::Vec2, scale: f32) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-under-ribbon-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 20}),
    );
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [40, 30], "radius": 10}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(4);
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
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn area(h: &Harness<'static, App>, id: &str) -> Rect {
    h.ctx
        .memory(|m| m.area_rect(egui::Id::new(id)))
        .unwrap_or_else(|| panic!("the window {id}"))
}

/// The window lies in the middle of the window: not over the ribbon (nor the quick bar above
/// it) and not over the status bar.
fn under_ribbon(h: &Harness<'static, App>, win: Rect, what: &str) {
    let ribbon = h.state().shell.ribbon_rect;
    let middle = h.state().shell.central;
    assert!(ribbon.is_positive(), "{ribbon:?}");
    let screen = h.ctx.content_rect();
    assert!(
        screen.expand(0.5).contains_rect(win),
        "{what}: {win:?} out of the window {screen:?}"
    );
    if middle.height() < sf_gui::dialogplace::LEAST_KEEP {
        // (at 200 % in 1280x720 the middle is too low to hold a window: it may use the whole)
        return;
    }
    assert!(
        win.top() >= ribbon.bottom() - 0.5,
        "{what}: {win:?} over the ribbon {ribbon:?}"
    );
    assert!(
        win.bottom() <= middle.bottom() + 0.5,
        "{what}: {win:?} over the status bar (the middle ends at {})",
        middle.bottom()
    );
}

const SIZES: [(f32, f32, f32); 4] = [
    (1280.0, 720.0, 1.0),
    (1280.0, 720.0, 1.5),
    (1280.0, 720.0, 2.0),
    (1600.0, 900.0, 1.5),
];

#[test]
fn a_feature_dialog_over_a_small_view_stays_under_the_ribbon() {
    for (w, hh, scale) in SIZES {
        let mut h = window(egui::vec2(w, hh), scale);
        assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
        h.run_steps(3);
        for _ in 0..2 {
            settle(&mut h, "the preview", |a| {
                a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
            });
            h.run_steps(4);
        }
        let win = area(&h, sf_gui::featureui::DIALOG_WINDOW);
        under_ribbon(&h, win, &format!("Extrude at {w}x{hh} {scale}"));
    }
}

#[test]
fn the_stress_check_over_a_small_view_stays_under_the_ribbon() {
    for (w, hh, scale) in SIZES {
        let mut h = window(egui::vec2(w, hh), scale);
        h.state_mut().shell.stress_open();
        h.run_steps(3);
        settle(&mut h, "the materials", |a| {
            !a.shell.stress.materials.is_empty()
        });
        h.run_steps(6);
        let win = area(&h, sf_gui::analysisui::WINDOW);
        under_ribbon(&h, win, &format!("Stress check at {w}x{hh} {scale}"));
    }
}
