#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Measuring between two points of the model and cutting it open: the ray that finds the point,
//! the distance, the state of the cut and the window that sets it.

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
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-tools3d-{}-{n}", std::process::id()));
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
    shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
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

fn boxed() -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| a.shell.docs[0].bounds.is_some());
    h.run_steps(3);
    h
}

#[test]
fn a_ray_from_above_finds_the_top_of_the_box_and_two_points_give_the_distance_between_them() {
    let mut h = boxed();
    let d = &h.state().shell.docs[0];
    let (lo, hi) = d.bounds.unwrap();
    assert!(((hi[0] - lo[0]) - 40.0).abs() < 1e-6 && ((hi[2] - lo[2]) - 20.0).abs() < 1e-6);
    let (x, y) = (lo[0] + 10.0, lo[1] + 5.0);
    let top = d
        .ray_point([x, y, hi[2] + 100.0], [0.0, 0.0, -1.0])
        .unwrap();
    assert!((top[2] - hi[2]).abs() < 1e-6 && (top[0] - x).abs() < 1e-9);
    let side = d
        .ray_point([lo[0] - 50.0, y, lo[2] + 7.0], [1.0, 0.0, 0.0])
        .unwrap();
    assert!((side[0] - lo[0]).abs() < 1e-6 && (side[2] - (lo[2] + 7.0)).abs() < 1e-9);
    // a ray beside the box finds nothing
    assert!(
        d.ray_point([hi[0] + 50.0, y, hi[2] + 100.0], [0.0, 0.0, -1.0])
            .is_none()
    );
    let (top, side) = (top, side);
    let d = &mut h.state_mut().shell.docs[0];
    assert!(d.measurement().is_none());
    d.measure = vec![top];
    assert!(d.measurement().is_none(), "one point is no distance");
    d.measure.push(side);
    let (len, v) = d.measurement().unwrap();
    let want =
        ((top[0] - side[0]).powi(2) + (top[1] - side[1]).powi(2) + (top[2] - side[2]).powi(2))
            .sqrt();
    assert!((len - want).abs() < 1e-9 && (v[2] - (side[2] - top[2])).abs() < 1e-9);
}

#[test]
fn a_hidden_body_is_not_measured() {
    let mut h = boxed();
    let id = h.state().shell.docs[0].bodies[0].id;
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    h.state_mut().shell.docs[0].hidden.insert(id);
    let hit = h.state().shell.docs[0]
        .ray_point([lo[0] + 5.0, lo[1] + 5.0, hi[2] + 50.0], [0.0, 0.0, -1.0]);
    assert!(hit.is_none());
}

#[test]
fn measure_toggles_with_the_command_clears_its_points_and_escape_stops_it() {
    let mut h = boxed();
    h.state_mut().shell.run_command("Measure");
    assert!(h.state().shell.measuring);
    h.state_mut().shell.docs[0].measure = vec![[0.0; 3], [3.0, 4.0, 0.0]];
    h.state_mut().shell.run_command("Measure");
    assert!(!h.state().shell.measuring);
    h.state_mut().shell.run_command("Measure");
    assert!(h.state().shell.measuring);
    assert!(
        h.state().shell.docs[0].measure.is_empty(),
        "starting again forgets the old points"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!h.state().shell.measuring);
}

#[test]
fn the_section_window_cuts_across_an_axis_through_the_middle_and_follows_the_choices() {
    let mut h = boxed();
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    assert!(h.state().shell.docs[0].section.is_none());
    h.state_mut().shell.run_command("Section");
    h.run_steps(3);
    h.get_by_label("Cut the model open").click();
    h.run_steps(3);
    let s = h.state().shell.docs[0].section.unwrap();
    assert_eq!(s.axis, 0);
    assert!((s.position - (lo[0] + hi[0]) / 2.0).abs() < 1e-9 && s.keep_below);
    h.get_by_label("Cut across Z").click();
    h.run_steps(3);
    let s = h.state().shell.docs[0].section.unwrap();
    assert_eq!(s.axis, 2);
    assert!(
        (s.position - (lo[2] + hi[2]) / 2.0).abs() < 1e-9,
        "a new axis cuts through its middle"
    );
    h.get_by_label("Keep the smaller side").click();
    h.run_steps(3);
    assert!(!h.state().shell.docs[0].section.unwrap().keep_below);
    h.get_by_label("Cut the model open").click();
    h.run_steps(3);
    assert!(
        h.state().shell.docs[0].section.is_none(),
        "unchecking takes the cut away"
    );
}

#[test]
fn the_section_window_on_an_empty_document_says_there_is_nothing_to_cut() {
    let mut h = window();
    h.state_mut().shell.run_command("Section");
    h.run_steps(3);
    h.get_by_label("There is nothing to cut yet.");
    assert!(h.state().shell.docs[0].section.is_none());
}

/// How long this thread has stood ready to run but without a processor, from the kernel's
/// scheduler statistics (the second field). Zero where the file cannot be read.
fn run_queue_wait() -> Duration {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(Duration::ZERO, Duration::from_nanos)
}

#[test]
fn the_window_keeps_drawing_while_the_session_builds_a_heavy_part() {
    let mut h = window();
    let host = h.state().shell.live.as_ref().unwrap().host.clone();
    let worker = std::thread::spawn(move || {
        for k in 0..60 {
            host.call_as(
                "test",
                "feature.add_primitive",
                json!({"kind": "box", "a": 10 + k, "b": 12, "c": 8}),
            );
        }
    });
    let mut times = Vec::new();
    let mut frames = 0;
    let t = Instant::now();
    while !worker.is_finished() {
        let waited_before = run_queue_wait();
        let f = Instant::now();
        h.step();
        let wall = f.elapsed();
        // (time this thread stood ready in the machine's run queue is not the window's: a busy
        // machine takes the thread off the processor, a window stuck behind the session does not)
        times.push(wall.saturating_sub(run_queue_wait().saturating_sub(waited_before)));
        frames += 1;
        assert!(t.elapsed() < Duration::from_secs(120));
        std::thread::sleep(Duration::from_millis(4));
    }
    worker.join().unwrap();
    times.sort();
    let worst = *times.last().unwrap();
    let p99 = times[times.len() * 99 / 100];
    println!(
        "frames {frames}, p99 {p99:?}, worst {worst:?}, built in {:?}",
        t.elapsed()
    );
    assert!(
        frames > 20,
        "the window drew only {frames} frames while the part was built"
    );
    // 99 of 100 frames under one frame at 60 Hz (not counting the time the machine took the thread
    // off the processor, which has nothing to do with whether the window waits for the session)
    assert!(p99 < Duration::from_millis(16), "p99 frame {p99:?}");
    assert!(worst < Duration::from_millis(100), "a frame took {worst:?}");
}
