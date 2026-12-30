#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Show cuts" really drawn (F16.10k, experimental): the printed object cut open so that the
//! cavities can be seen. The window gets a drawing device on the processor (the software Vulkan,
//! as `print_plate_view.rs`), the 3D view is drawn exactly as in the program, and the pixels are
//! read back. The camera is never framed by the test: the view frames the plate by itself.
//!
//! * a box 40 x 40 x 10 at (128, 128) with the checkerboard relief (2 x 2 squares: one slit
//!   0.6 mm wide each way through the middle, 0.5 to 1.0 mm over the plate) is cut across Z at the
//!   slits' middle (0.75 mm, the section's default): a pixel in a slit differs from a pixel in
//!   the cut face; the cut face is light and the slit dark. At 3 mm, where there are no slits,
//!   the same two spots look alike (both cut face).
//! * x-ray: the cavity solids are drawn solid cyan inside the see-through body: slits (a checkerboard)
//!   and 0.6 mm grooves (a 60 x 40 x 15 box with corrugated walls) are cyan pixels; with the
//!   section instead of the x-ray, and with the cavity off, there are none.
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
use sf_gui::printview::CutsMode;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::reach;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(90), "waited for {what}");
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

struct Shot {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

impl Shot {
    fn at(&self, x: f64, y: f64) -> [i32; 3] {
        // the mean of a 3 x 3 patch, so one stray pixel does not decide
        let (cx, cy) = (x.round() as i64, y.round() as i64);
        let mut s = [0i32; 3];
        let mut n = 0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (px, py) = (cx + dx, cy + dy);
                if px < 0 || py < 0 || px >= i64::from(self.w) || py >= i64::from(self.h) {
                    continue;
                }
                let k = ((py as u32 * self.w + px as u32) * 4) as usize;
                for (c, v) in s.iter_mut().enumerate() {
                    *v += i32::from(self.px[k + c]);
                }
                n += 1;
            }
        }
        s.map(|v| v / n.max(1))
    }

    /// Pixels that are the x-ray's cyan (0, 200, 220, shaded): green and blue well over red.
    fn cyan(&self) -> usize {
        self.px
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| {
                let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
                g > r + 60 && b > r + 60 && g > 90 && (g - b).abs() < 70
            })
            .count()
    }
}

fn lum(c: [i32; 3]) -> i32 {
    (c[0] * 3 + c[1] * 6 + c[2]) / 10
}

fn shot(h: &mut Harness<'static, App>) -> Shot {
    let (w, hh, px) = h
        .state_mut()
        .shell
        .view_rgba(0)
        .expect("the view is on the card");
    Shot { w, h: hh, px }
}

/// Where a point of the plate is in the picture.
fn screen(h: &Harness<'static, App>, s: &Shot, p: [f64; 3]) -> (f64, f64) {
    let d = &h.state().shell.docs[0];
    let (x, y, _) = d.camera.project(p, f64::from(s.w), f64::from(s.h)).unwrap();
    (x, y)
}

/// What is drawn: pixels that are not the background and the box round them.
fn framed(h: &mut Harness<'static, App>, what: &str) {
    let bg = h.state().shell.view_background();
    let s = shot(h);
    let (mut n, mut x0, mut y0, mut x1, mut y1) = (0usize, u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..s.h {
        for x in 0..s.w {
            let k = ((y * s.w + x) * 4) as usize;
            let d = (0..3)
                .map(|c| (i32::from(s.px[k + c]) - i32::from(bg[c])).abs())
                .max()
                .unwrap();
            if d > 6 {
                n += 1;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    assert!(
        n > (s.w * s.h / 50) as usize,
        "{what}: only {n} pixels drawn of {} x {}",
        s.w,
        s.h
    );
    assert!(
        x0 > 2 && y0 > 2 && x1 < s.w - 3 && y1 < s.h - 3,
        "{what}: the plate runs off the view: {x0} {y0} {x1} {y1} in {} x {}",
        s.w,
        s.h
    );
}

fn switch(h: &mut Harness<'static, App>, name: &str) {
    reach(h, Role::CheckBox, name).click();
    h.run_steps(6);
}

fn wait_cavities(h: &mut Harness<'static, App>, on: usize) {
    settle(h, "the cavities", |a| {
        a.shell.print.state.as_ref().is_some_and(|s| {
            s["cavities"]
                .as_array()
                .is_some_and(|c| c.iter().filter(|x| x["enabled"] == json!(true)).count() == on)
        })
    });
    // the numbers of the panel
    settle(h, "the answer", |a| {
        a.shell.print.support.cavity.answer.is_some() || on == 0
    });
    h.run_steps(8);
}

#[test]
fn show_cuts_draws_the_slits_as_dark_gaps_in_the_cut_face_and_the_cavities_in_the_x_ray() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-print-cuts-view-{}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 10}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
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
    reach(&mut h, Role::Button, "Supports").click();
    h.run_steps(3);
    settle(&mut h, "the supports window", |a| {
        a.shell.print.support.list.is_some() && a.shell.print.state.is_some()
    });
    h.run_steps(3);
    let checker = sf_gui::printsupport::CAVITY_SWITCHES[0].0;
    let corrugated = sf_gui::printsupport::CAVITY_SWITCHES[2].0;

    // Show cuts is there when a cavity is on
    assert!(
        h.query_by_role_and_label(Role::CheckBox, "Show cuts")
            .is_none()
    );
    switch(&mut h, checker);
    wait_cavities(&mut h, 1);
    // the slits are in the printed object only: Show on plate is off and nothing is cut open yet
    assert!(!h.state().shell.docs[0].on_plate());

    // ---- the section -----------------------------------------------------------------------
    reach(&mut h, Role::CheckBox, "Show cuts").click();
    settle(&mut h, "the cut view", |a| {
        a.shell.docs[0].on_plate() && a.shell.docs[0].plate.cuts.is_some()
    });
    h.run_steps(8);
    // the default: the middle of the slits, framed by the view itself
    let z0 = match h.state().shell.docs[0].plate.cuts {
        Some(CutsMode::Section(z)) => z,
        other => panic!("not a section: {other:?}"),
    };
    assert!(
        (z0 - 0.75).abs() < 1e-9,
        "the default height is the slits' middle: {z0}"
    );
    assert!(
        h.state().shell.docs[0]
            .section
            .is_some_and(|s| s.axis == 2 && s.keep_below)
    );
    framed(&mut h, "the section, framed by the view itself");
    let s = shot(&mut h);
    // two spots 10 mm from the middle: one in the slit along x (y = 128), one 5 mm beside it
    let gap = screen(&h, &s, [138.0, 128.0, 0.75]);
    let face = screen(&h, &s, [138.0, 133.0, 0.75]);
    let (g, f) = (s.at(gap.0, gap.1), s.at(face.0, face.1));
    assert!(
        lum(f) > lum(g) + 40,
        "the cut face {f:?} is lighter than the slit {g:?} (slit at {gap:?}, face at {face:?})"
    );
    // the other slit (along y, x = 128) too
    let gap2 = screen(&h, &s, [128.0, 138.0, 0.75]);
    let face2 = screen(&h, &s, [133.0, 138.0, 0.75]);
    assert!(
        lum(s.at(face2.0, face2.1)) > lum(s.at(gap2.0, gap2.1)) + 40,
        "the second slit"
    );
    assert_eq!(s.cyan(), 0, "no x-ray colour in a section");
    // the width of the slit on the screen: 0.6 mm is a few pixels, not the whole square
    let across = {
        let a = screen(&h, &s, [138.0, 127.5, 0.75]);
        let b = screen(&h, &s, [138.0, 128.5, 0.75]);
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
    };
    assert!(
        across > 3.0,
        "a slit is {across} px wide on the screen: seen"
    );

    // the slider: at 3 mm there are no slits, the two spots are both cut face
    h.state_mut().shell.print.support.cavity.z = Some(3.0);
    h.run_steps(8);
    assert!(
        matches!(h.state().shell.docs[0].plate.cuts, Some(CutsMode::Section(z)) if (z - 3.0).abs() < 1e-9)
    );
    let s = shot(&mut h);
    let gap = screen(&h, &s, [138.0, 128.0, 3.0]);
    let face = screen(&h, &s, [138.0, 133.0, 3.0]);
    let (g, f) = (s.at(gap.0, gap.1), s.at(face.0, face.1));
    assert!(
        (lum(f) - lum(g)).abs() < 8,
        "no slit at 3 mm: {g:?} and {f:?} look alike"
    );
    assert!(lum(f) > 120, "and it is the light cut face: {f:?}");
    // back to the slits' height: they are there again
    h.state_mut().shell.print.support.cavity.z = Some(0.75);
    h.run_steps(8);
    let s = shot(&mut h);
    let gap = screen(&h, &s, [138.0, 128.0, 0.75]);
    let face = screen(&h, &s, [138.0, 133.0, 0.75]);
    assert!(lum(s.at(face.0, face.1)) > lum(s.at(gap.0, gap.1)) + 40);

    // ---- the x-ray: the slits ---------------------------------------------------------------
    reach(&mut h, Role::RadioButton, "X-ray").click();
    settle(&mut h, "the x-ray", |a| {
        a.shell.docs[0].plate.cuts == Some(CutsMode::Xray)
            && a.shell.docs[0]
                .plate
                .view
                .as_ref()
                .is_some_and(|v| !v.cavity_solids.is_empty())
    });
    h.run_steps(8);
    assert!(
        h.state().shell.docs[0].section.is_none(),
        "no section in the x-ray"
    );
    framed(&mut h, "the x-ray, framed by the view itself");
    let slits_seen = shot(&mut h).cyan();
    assert!(
        slits_seen > 60,
        "the slits are cyan in the x-ray: {slits_seen} px"
    );

    // ---- the x-ray: the grooves (the box's 40 mm walls are long enough) --------------------------
    switch(&mut h, corrugated);
    wait_cavities(&mut h, 2);
    switch(&mut h, checker); // off: only the grooves are left
    wait_cavities(&mut h, 1);
    settle(&mut h, "the grooves", |a| {
        a.shell.docs[0].plate.cuts == Some(CutsMode::Xray)
            && a.shell.docs[0].plate.view.as_ref().is_some_and(|v| {
                v.cavity_solids.len() == 1 && v.cavity_solids[0].kind == "corrugated"
            })
    });
    h.run_steps(8);
    framed(&mut h, "the grooves in the x-ray");
    let grooves_seen = shot(&mut h).cyan();
    assert!(
        grooves_seen > 30,
        "the 0.6 mm grooves are cyan in the x-ray: {grooves_seen} px"
    );
    // the section shows them as notches in the outline of the cut face
    reach(&mut h, Role::RadioButton, "Section").click();
    h.run_steps(8);
    assert_eq!(shot(&mut h).cyan(), 0);
    // all off: the plain body, nothing cut, no section left behind
    switch(&mut h, corrugated);
    wait_cavities(&mut h, 0);
    settle(&mut h, "the plain body", |a| {
        a.shell.docs[0].plate.cuts.is_none()
    });
    h.run_steps(8);
    assert!(h.state().shell.docs[0].section.is_none());
    framed(&mut h, "the plain body");
}
