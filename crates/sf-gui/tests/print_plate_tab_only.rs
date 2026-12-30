#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Show on plate" belongs to the Print tab (Tux, 10 Nov 2026): the bodies are drawn where they
//! stand on the print plate only while the tab is in front; in every other tab they are drawn
//! where they are modelled, and the view is framed on them again. Found in a real-window run:
//! a part looked at in the Print tab stayed on the plate in Design, so a dialog's preview and the
//! halves of a mould were drawn apart from it.
//!
//! Drawn on the software Vulkan device, the camera is never set by the test. The bed is switched
//! off first ("Show bed"), so leaving the tab does not frame the view again for the bed's sake:
//! the view has to follow the change of frame by itself. Then an answer of the Print tab that
//! comes after the tab was left (the session held busy while the tab is entered and left again)
//! draws no plate and leaves a camera the person zoomed alone.
//!
//! One test in this file: two software devices in one process can crash.

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::{quiet, reach};

type Bounds = ([f64; 3], [f64; 3]);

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

fn part_box(h: &Harness<'static, App>) -> Bounds {
    let b = h.state().shell.docs[0]
        .bodies
        .iter()
        .find(|b| b.name == "Solid1")
        .expect("the box is drawn");
    sf_viewport::bounds_of(std::slice::from_ref(b)).expect("it has triangles")
}

fn same(a: Bounds, b: Bounds) -> bool {
    (0..3).all(|k| (a.0[k] - b.0[k]).abs() < 1e-6 && (a.1[k] - b.1[k]).abs() < 1e-6)
}

/// The pixels that are not the background, and the box round them, with the view's size.
fn seen(h: &mut Harness<'static, App>) -> (usize, Option<[u32; 4]>, (u32, u32)) {
    let bg = h.state().shell.view_background();
    let (w, hh, px) = h
        .state_mut()
        .shell
        .view_rgba(0)
        .expect("the view is on the card");
    let mut drawn = 0;
    let mut bbox: Option<[u32; 4]> = None;
    for y in 0..hh {
        for x in 0..w {
            let k = ((y * w + x) * 4) as usize;
            let d = (0..3)
                .map(|c| (i32::from(px[k + c]) - i32::from(bg[c])).abs())
                .max()
                .unwrap();
            if d > 6 {
                drawn += 1;
                bbox = Some(match bbox {
                    None => [x, y, x, y],
                    Some([a, b, c, e]) => [a.min(x), b.min(y), c.max(x), e.max(y)],
                });
            }
        }
    }
    (drawn, bbox, (w, hh))
}

#[test]
fn the_plate_is_drawn_only_while_the_print_tab_is_in_front() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-plate-tab-only-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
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
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(5);
    let modelled = part_box(&h);
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [128, 128]}),
    );
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(&mut h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);

    // the Print tab: the box stands on the plate, far from where it is modelled
    h.get_by_label("Print").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    quiet(&mut h);
    reach(&mut h, Role::CheckBox, "Show bed").click();
    h.run_steps(3);
    quiet(&mut h);
    assert!(!h.state().shell.docs[0].bed_shown(), "the bed is off");
    let placed = part_box(&h);
    assert!(
        placed.0[0] > modelled.1[0] + 50.0,
        "the box is on the plate: {placed:?}, modelled {modelled:?}"
    );

    // Design: drawn where it is modelled, and in the picture
    h.get_by_label("Design").click();
    h.run_steps(10);
    assert!(
        !h.state().shell.docs[0].on_plate(),
        "the plate is the Print tab's"
    );
    assert!(
        same(part_box(&h), modelled),
        "the box is drawn where it is modelled: {:?}, {modelled:?}",
        part_box(&h)
    );
    let (drawn, bbox, (w, hh)) = seen(&mut h);
    assert!(
        drawn > (w * hh / 50) as usize,
        "the box is not in the picture: {drawn} pixels of {w} x {hh}"
    );
    let [x0, y0, x1, y1] = bbox.unwrap();
    assert!(
        x0 > 2 && y0 > 2 && x1 < w - 3 && y1 < hh - 3,
        "the box runs off the view: {bbox:?} in {w} x {hh}"
    );

    // the person zooms; then the Print tab is entered and left while the session is busy, so
    // its answers come after it was left: no plate, and the zoom is kept
    let view = h.state().shell.viewport_rects[&0];
    h.hover_at(view.left_bottom() + egui::vec2(40.0, -40.0));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        phase: egui::TouchPhase::Move,
        delta: egui::vec2(0.0, 1.0),
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    h.run_steps(30);
    let zoomed = h.state().shell.docs[0].camera;
    let (release, held) = channel::<()>();
    let host = h.state().shell.live.as_ref().unwrap().host.clone();
    let busy = std::thread::spawn(move || {
        host.run(move |_, _| {
            let _ = held.recv();
        })
    });
    h.get_by_label("Print").click();
    h.run_steps(3);
    h.get_by_label("Design").click();
    h.run_steps(3);
    release.send(()).unwrap();
    busy.join().unwrap();
    quiet(&mut h);
    h.run_steps(5);
    assert!(
        !h.state().shell.docs[0].on_plate(),
        "an answer after the tab was left drew the plate"
    );
    assert_eq!(
        h.state().shell.docs[0].camera,
        zoomed,
        "the person's camera was framed again by a late answer"
    );
}
