#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Whole-window pictures of a look, drawn on the processor (`crisp_common::CpuRenderer`), to be
//! looked at by eye when a pack is added or changed: Home, a part with the 3D Model ribbon, a
//! sketch with lines, a circle and dimensions, the Settings window, the Print tab and a dialog,
//! in the Classic and the Floating layout, dark and light, at 100 % (1600x900) and 125 %
//! (1280x720). Only written when `SF_LOOK_SHOTS` names a folder; `SF_LOOK_ONLY=<key>` (for
//! example `rose`) limits it to one look. The test does nothing otherwise. (The 3D bodies are
//! drawn by the graphics card and are not in these pictures; the view's ground and everything
//! egui paints over it are.)
mod crisp_common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crisp_common::CpuRenderer;
use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::{Layout, Look};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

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

/// A session part with a box and a sketch (a rectangle, a circle and a line), in a look.
fn part(
    look: Look,
    dark: bool,
    layout: Layout,
    size: egui::Vec2,
    scale: f32,
) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-look-pics-{}-{n}", std::process::id()));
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
    shell.look = look;
    shell.dark = dark;
    shell.layout = layout;
    shell.ui_scale = scale;
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .renderer(CpuRenderer::default())
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    h
}

/// Open a sketch on XY with a rectangle, a circle and a line in the sketch editor.
fn sketch(h: &mut Harness<'static, App>) {
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [-30, -20], "corner2": [30, 20]}),
    );
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [0, 0], "radius": 12}),
    );
    call(
        h,
        "sketch.add_line",
        json!({"sketch": s, "from": [-30, -20], "to": [30, 20]}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    h.state_mut().shell.sketch_enter(s);
    h.run_steps(10);
}

#[test]
fn pictures_of_a_look_when_asked_for() {
    let Some(dir) = std::env::var_os("SF_LOOK_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let only = std::env::var("SF_LOOK_ONLY").unwrap_or_default();
    let shot = |h: &mut Harness<'static, App>, name: &str| {
        h.run_steps(8);
        h.render()
            .unwrap()
            .save(dir.join(format!("{name}.png")))
            .unwrap();
    };
    for look in Look::ALL {
        if !only.is_empty() && look.key() != only {
            continue;
        }
        for dark in [true, false] {
            for layout in [Layout::Classic, Layout::Floating] {
                for (size, scale, sn) in [
                    (egui::vec2(1600.0, 900.0), 1.0, "1600-100"),
                    (egui::vec2(1280.0, 720.0), 1.25, "1280-125"),
                ] {
                    let name = format!(
                        "{}-{}-{}-{sn}",
                        look.key(),
                        if dark { "dark" } else { "light" },
                        layout.key()
                    );
                    let mut h = part(look, dark, layout, size, scale);
                    h.state_mut().shell.home = true;
                    shot(&mut h, &format!("{name}-home"));
                    h.state_mut().shell.home = false;
                    h.state_mut().shell.ribbon_tab = 1;
                    shot(&mut h, &format!("{name}-part"));
                    h.state_mut().shell.material_open = true;
                    shot(&mut h, &format!("{name}-dialog"));
                    h.state_mut().shell.material_open = false;
                    h.state_mut().shell.settings_open = true;
                    shot(&mut h, &format!("{name}-settings"));
                    h.state_mut().shell.settings_open = false;
                    h.run_steps(3);
                    sketch(&mut h);
                    shot(&mut h, &format!("{name}-sketch"));
                    h.state_mut().shell.sketch_finish();
                    h.run_steps(5);
                    h.state_mut().shell.ribbon_tab = 99;
                    h.run_steps(5);
                    shot(&mut h, &format!("{name}-print"));
                }
            }
        }
    }
}
