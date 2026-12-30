#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Show on plate" really drawn: the window gets a drawing device on the processor (the software
//! Vulkan, as the viewport tests use), so the 3D view is sent to the card and drawn exactly as in
//! the program. The camera is never framed by the test: the view must frame the bodies on the
//! plate by itself when the box is ticked, and again with the F key and the ribbon's Fit after
//! the camera was sent away. The box is 10 x 20 x 30, placed at (128, 128), with a band of
//! slot 2 (red) from 12 mm up.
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

/// What the card shows: the number of pixels that are not the background, how many of them are
/// red (slot 2 shaded), and the box round them (min x, min y, max x, max y), with the size.
struct Seen {
    drawn: usize,
    red: usize,
    grey: usize,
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
    let (mut drawn, mut red, mut grey) = (0, 0, 0);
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
            let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
            if r > g + 50 && r > b + 50 {
                red += 1;
            }
            if (r - g).abs() < 12 && (g - b).abs() < 12 && r > 90 {
                grey += 1;
            }
            bbox = Some(match bbox {
                None => [x, y, x, y],
                Some([a, b2, c, d2]) => [a.min(x), b2.min(y), c.max(x), d2.max(y)],
            });
        }
    }
    Seen {
        drawn,
        red,
        grey,
        bbox,
        size: (w, hh),
    }
}

/// The bodies are drawn, in both slot colours, and all of them inside the view (not cut off at
/// its border) and not a speck either.
fn framed(s: &Seen, what: &str) {
    let (w, h) = s.size;
    assert!(
        s.drawn > (w * h / 50) as usize,
        "{what}: only {} pixels drawn of {w} x {h}",
        s.drawn
    );
    assert!(s.red > 200, "{what}: {} red pixels (slot 2)", s.red);
    assert!(s.grey > 200, "{what}: {} grey pixels (slot 1)", s.grey);
    let [x0, y0, x1, y1] = s.bbox.unwrap();
    assert!(
        x0 > 2 && y0 > 2 && x1 < w - 3 && y1 < h - 3,
        "{what}: the bodies run off the view: {:?} in {w} x {h}",
        s.bbox
    );
}

#[test]
fn show_on_plate_is_drawn_framed_by_itself_and_fit_and_f_frame_it_again() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-print-plate-view-{}", std::process::id()));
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
    call(
        &h,
        "print.region_add",
        json!({"mode": "height", "from": 12, "to": 30, "slot": 2}),
    );
    // the part as modelled is drawn (grey) and framed by the view itself
    let s = seen(&mut h);
    assert!(
        s.drawn > 0 && s.red == 0,
        "modelled: {} drawn, {} red",
        s.drawn,
        s.red
    );
    // the Print tab and its window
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
    // ticked: the two solids of the cut body stand at x 123 to 133, far from the model's place
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| {
        a.shell.docs[0].on_plate() && a.shell.docs[0].bodies.len() == 2
    });
    h.run_steps(5);
    let (lo, _) = h.state().shell.docs[0].bounds.unwrap();
    assert!((lo[0] - 123.0).abs() < 1e-2, "{lo:?}");
    framed(&seen(&mut h), "after ticking Show on plate");
    // the camera sent far away: nothing is seen; F frames the plate again
    {
        let d = &mut h.state_mut().shell.docs[0];
        d.camera.target = [5000.0, 5000.0, 5000.0];
        d.dirty = true;
    }
    h.run_steps(3);
    assert_eq!(seen(&mut h).drawn, 0, "the camera looks away");
    // the key goes to the view: the pointer over it, nothing typed into
    let rect = h.state().shell.viewport_rects[&0];
    h.hover_at(rect.center());
    h.run_steps(2);
    h.key_press(egui::Key::F);
    h.run_steps(5);
    framed(&seen(&mut h), "after the F key");
    // and the ribbon's Fit does the same
    {
        let d = &mut h.state_mut().shell.docs[0];
        d.camera.target = [-5000.0, 0.0, 0.0];
        d.dirty = true;
    }
    h.run_steps(3);
    assert_eq!(seen(&mut h).drawn, 0, "the camera looks away again");
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(5);
    framed(&seen(&mut h), "after Fit");
    // unticked: the part as modelled again, grey, framed by Fit
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(5);
    let s = seen(&mut h);
    assert!(
        s.drawn > 0 && s.red == 0,
        "modelled again: {} drawn, {} red",
        s.drawn,
        s.red
    );
}
