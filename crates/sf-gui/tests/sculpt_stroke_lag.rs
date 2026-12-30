#![allow(clippy::unwrap_used, clippy::expect_used)]
//! How a brush stroke feels on a simple block (BUG-58: Grab, Inflate and Draw lag): the whole
//! way from the pointer to the picture, measured without a window. A block of 50 x 60 x 80 mm
//! with a sculpt over its body at the resolution the Create Sculpt window offers, seen from the
//! front, and a drag of one second (a pointer move every 16 ms, as a 60 Hz screen gives them)
//! with each brush. For each drag it prints: the window thread's frame time, how often the
//! picture of the skin changed while the drag went on, how long after the button went up the
//! last touch was on the screen, the commands sent, and what the session took to build each
//! scene. Prints only (a shared machine is too noisy for a budget on the whole way); the
//! numbers before and after the work on BUG-58 are in ROADMAP-RUST.md, wave 8, agent 8.1.
//! One test in this file: two software devices in one process can crash.
//!
//! Run: `cargo test --release -p sf-gui --test sculpt_stroke_lag -- --ignored --nocapture`.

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

const SCULPT_TAB: usize = 5;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(300), "waited for {what}");
        std::thread::sleep(Duration::from_millis(2));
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

fn button(h: &mut Harness<'static, App>, label: &str) {
    h.state_mut().shell.ribbon_tab = SCULPT_TAB;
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

fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn idle(a: &App) -> bool {
    !a.shell.sculpt.stroking && a.shell.sculpt.idle()
}

/// One drag of a second from `from` to `to` (world points on the front face), a move every
/// 16 ms; then frames until the session is done and the picture shows the last touch.
fn drag(h: &mut Harness<'static, App>, what: &str, from: [f64; 3], to: [f64; 3]) {
    const MOVES: usize = 60;
    const PACE: Duration = Duration::from_millis(16);
    let (a, b) = (on_screen(h, from), on_screen(h, to));
    let rev = |h: &Harness<'static, App>| h.state().shell.docs[0].sculpts[0].revision;
    let (dabs0, cmds0, scenes0) = {
        let s = &h.state().shell;
        (
            s.sculpt.dabs,
            s.sculpt.stroke_commands,
            s.live.as_ref().unwrap().scenes,
        )
    };
    let mut frames = Vec::new();
    let mut built = Vec::new();
    let mut changes: Vec<Instant> = Vec::new();
    let mut last = rev(h);
    let mut step = |h: &mut Harness<'static, App>,
                    frames: &mut Vec<f64>,
                    built: &mut Vec<f64>,
                    changes: &mut Vec<Instant>| {
        let t = Instant::now();
        h.step();
        frames.push(t.elapsed().as_secs_f64() * 1000.0);
        let now = rev(h);
        if now != last {
            last = now;
            changes.push(Instant::now());
            built.push(h.state().shell.live.as_ref().unwrap().last_took_ms);
        }
        if let Some(rest) = PACE.checked_sub(t.elapsed()) {
            std::thread::sleep(rest);
        }
    };
    h.hover_at(a);
    step(h, &mut frames, &mut built, &mut changes);
    h.drag_at(a);
    let start = Instant::now();
    step(h, &mut frames, &mut built, &mut changes);
    for k in 1..=MOVES {
        let f = k as f32 / MOVES as f32;
        h.hover_at(a + (b - a) * f);
        step(h, &mut frames, &mut built, &mut changes);
    }
    h.drop_at(b);
    let up = Instant::now();
    step(h, &mut frames, &mut built, &mut changes);
    let during = changes.len();
    // frames until all is done and shown
    let t = Instant::now();
    loop {
        assert!(t.elapsed() < Duration::from_secs(300), "the end of {what}");
        let quiet = idle(h.state());
        step(h, &mut frames, &mut built, &mut changes);
        if quiet && idle(h.state()) {
            // one more round: a scene may still be on its way after the last answer
            let r = rev(h);
            for _ in 0..10 {
                step(h, &mut frames, &mut built, &mut changes);
            }
            if rev(h) == r {
                break;
            }
        }
    }
    let shown = changes.last().copied().unwrap_or(up);
    let catch_up = shown.saturating_duration_since(up).as_secs_f64() * 1000.0;
    let gaps: Vec<f64> = changes
        .windows(2)
        .map(|w| (w[1] - w[0]).as_secs_f64() * 1000.0)
        .collect();
    let first = changes
        .first()
        .map_or(f64::NAN, |c| (*c - start).as_secs_f64() * 1000.0);
    let s = &h.state().shell;
    println!(
        "{what}: frame median {:.2} ms max {:.2} ms | {} pictures of the skin in the 1 s drag ({} in all), \
         first after {first:.0} ms, gap median {:.1} ms max {:.1} ms | last touch shown {catch_up:.0} ms after the button went up | \
         {} touches in {} stroke commands, {} scenes, scene build median {:.2} ms",
        median(&frames),
        frames.iter().copied().fold(0.0, f64::max),
        during,
        changes.len(),
        median(&gaps),
        gaps.iter().copied().fold(0.0, f64::max),
        s.sculpt.dabs - dabs0,
        s.sculpt.stroke_commands - cmds0,
        s.live.as_ref().unwrap().scenes - scenes0,
        median(&built),
    );
}

#[test]
#[ignore = "a measurement: run with --release -- --ignored --nocapture"]
fn a_stroke_on_a_simple_block_from_pointer_to_picture() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-stroke-lag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Block.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.016)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 50, "b": 60, "c": 80}),
    );
    settle(&mut h, "the block", |a| !a.shell.docs[0].bodies.is_empty());
    // the sculpt as the Create Sculpt window makes it: at the resolution it offers, then finer
    let offered = h.state().shell.sculpt.new_resolution;
    for res in [offered, 74] {
        if let Some(old) = h.state().shell.docs[0]
            .sculpts
            .first()
            .map(|s| s.name.clone())
        {
            h.state_mut().shell.sculpt.brush = None;
            call(&h, "sculpt.delete", json!({"sculpt": old}));
            settle(&mut h, "no sculpt", |a| a.shell.docs[0].sculpts.is_empty());
            settle(&mut h, "quiet", idle);
        }
        h.state_mut().shell.sculpt.new_resolution = res;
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
        let tris = h.state().shell.docs[0].sculpts[0].triangles.len();
        // seen from the front, the block filling the view
        {
            let cam = &mut h.state_mut().shell.docs[0].camera;
            cam.towards = [0.0, -1.0, 0.0];
            cam.up = [0.0, 0.0, 1.0];
        }
        h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
            .next()
            .unwrap()
            .click();
        h.run_steps(30);
        println!("block 50 x 60 x 80, sculpt resolution {res}: {tris} triangles");
        // the front face is y = 0, from x 0..50 and z 0..80
        for radius in [10.0f32, 44.0] {
            for (label, from, to) in [
                ("Grab", [25.0, 0.0, 40.0], [45.0, 0.0, 50.0]),
                ("Draw", [10.0, 0.0, 30.0], [40.0, 0.0, 50.0]),
                ("Inflate", [10.0, 0.0, 50.0], [40.0, 0.0, 30.0]),
            ] {
                button(&mut h, label);
                h.state_mut().shell.sculpt.radius = radius;
                h.state_mut().shell.sculpt.depth = 0.5;
                h.run_steps(2);
                drag(&mut h, &format!("{label} radius {radius}"), from, to);
                // back to the plain block for the next one
                call(&h, "session.undo", json!({}));
                settle(&mut h, "quiet", idle);
                h.run_steps(5);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&project);
}
