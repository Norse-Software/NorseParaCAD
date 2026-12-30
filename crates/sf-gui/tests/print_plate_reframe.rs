#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The view frames the placed bodies again when their extents change (a move, a turn, a raft
//! while "Show on plate" is on), drawn on the software Vulkan device like `print_plate_view.rs`;
//! the camera is never framed by the test. An orbit and a zoom by the user are left alone when
//! a command changes nothing about the extents (a slot, here). The box is 10 x 20 x 30, first
//! at (128, 128); then (30, 30); turned a quarter about X; then on a velcro raft (4 mm thick,
//! reaching 3 mm past it).
//!
//! One test in this file: two software devices in one process can crash.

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
use print_side::reach;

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

/// What the card shows: the number of pixels that are not the background and the box round them (min x, min y, max x, max y), with the size.
struct Seen {
    drawn: usize,
    bbox: Option<[u32; 4]>,
    size: (u32, u32),
}

fn seen(h: &mut Harness<'static, App>) -> Seen {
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
            let p = [px[k], px[k + 1], px[k + 2]];
            let d = (0..3)
                .map(|c| (i32::from(p[c]) - i32::from(bg[c])).abs())
                .max()
                .unwrap();
            if d <= 6 {
                continue;
            }
            drawn += 1;
            bbox = Some(match bbox {
                None => [x, y, x, y],
                Some([a, b2, c, d2]) => [a.min(x), b2.min(y), c.max(x), d2.max(y)],
            });
        }
    }
    Seen {
        drawn,
        bbox,
        size: (w, hh),
    }
}

/// The bodies are drawn, in the slot colour, and all of them inside the view (not cut off at
/// its border) and not a speck either.
fn framed(s: &Seen, what: &str) {
    let (w, h) = s.size;
    assert!(
        s.drawn > (w * h / 50) as usize,
        "{what}: only {} pixels drawn of {w} x {h}",
        s.drawn
    );
    let [x0, y0, x1, y1] = s.bbox.unwrap();
    assert!(
        x0 > 2 && y0 > 2 && x1 < w - 3 && y1 < h - 3,
        "{what}: the bodies run off the view: {:?} in {w} x {h}",
        s.bbox
    );
}

#[test]
fn the_view_is_framed_again_when_the_placed_extents_change_but_not_by_an_orbit() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project =
        std::env::temp_dir().join(format!("sf-print-plate-reframe-{}", std::process::id()));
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
    h.get_by_label("Print").click();
    h.run_steps(3);
    // since F20 the Print tab switches Show on plate on by itself and draws the bed (its bodies
    // count in the view's bounds and list); this test is about the part as before
    h.state_mut().shell.print.bed.hidden = true;
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(2);
    reach(&mut h, Role::Button, "Print Setup").click();
    h.run_steps(3);
    settle(&mut h, "the recipe", |a| a.shell.print.state.is_some());
    h.run_steps(3);
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    h.run_steps(5);
    framed(&seen(&mut h), "ticked");
    let extents = |h: &Harness<'static, App>| h.state().shell.docs[0].bounds.unwrap();
    assert!((extents(&h).0[0] - 123.0).abs() < 1e-2);

    // the person orbits and zooms: the camera is theirs
    {
        let d = &mut h.state_mut().shell.docs[0];
        d.camera.orbit(40.0, 15.0, 0.01);
        d.camera.zoom_at(0.8, [0.2, -0.1], 1.5);
        d.dirty = true;
    }
    h.run_steps(3);
    let theirs = h.state().shell.docs[0].camera;
    // a command that changes nothing about the extents (the slot): the camera stays
    call(&h, "print.set_colour", json!({"body": "Solid1", "slot": 2}));
    settle(&mut h, "the slot", |a| {
        a.shell.print.state.as_ref().unwrap()["bodies"][0]["slot"] == json!(2)
    });
    h.run_steps(8);
    assert_eq!(h.state().shell.docs[0].camera, theirs, "the orbit is kept");
    // and printing the same recipe again (a refresh) does too
    call(&h, "print.check", json!({}));
    h.run_steps(8);
    assert_eq!(h.state().shell.docs[0].camera, theirs, "the check keeps it");

    // moved away from the old box: framed again, whole in the picture
    let mut last = theirs;
    type Reached = fn([f64; 3], [f64; 3]) -> bool;
    let steps: [(&str, &str, Value, Reached); 3] = [
        (
            "moved to (30, 30)",
            "print.place",
            json!({"body": "Solid1", "at": [30, 30]}),
            |lo: [f64; 3], _hi: [f64; 3]| (lo[0] - 25.0).abs() < 1e-2,
        ),
        (
            "turned a quarter about X",
            "print.orient",
            json!({"body": "Solid1", "rotate": [90, 0, 0]}),
            |lo: [f64; 3], hi: [f64; 3]| (hi[1] - lo[1] - 30.0).abs() < 1e-2,
        ),
        (
            "on a velcro raft",
            "print.raft",
            json!({"body": "Solid1", "type": "velcro"}),
            |lo: [f64; 3], hi: [f64; 3]| hi[2] - lo[2] > 23.9,
        ),
    ];
    for (what, cmd, args, ok) in steps {
        call(&h, cmd, args);
        settle(&mut h, what, |a| {
            a.shell.docs[0].bounds.is_some_and(|(lo, hi)| ok(lo, hi))
        });
        h.run_steps(8);
        let cam = h.state().shell.docs[0].camera;
        assert_ne!(cam, last, "{what}: the view was framed again");
        last = cam;
        framed(&seen(&mut h), what);
    }
}
