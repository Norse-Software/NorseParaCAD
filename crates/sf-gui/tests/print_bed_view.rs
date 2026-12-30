#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The print bed really drawn (F20): the window gets a drawing device on the processor (the
//! software Vulkan, as the other viewport tests use), so the 3D view is sent to the card and drawn
//! exactly as in the program. The bed appears when the Print tab comes to the front (with "Show on
//! plate" on by default), is framed with the bodies by the view itself, has its corners at the
//! plate size, its grid lines in the pixels an orthographic top view puts them in, the front strip
//! on the chosen edge, and is gone when the Print tab is left. The only camera change the test
//! makes is the Top view (key 2), which the person has too.
//!
//! One test in this file: two software devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printbed;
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

struct Card {
    w: u32,
    h: u32,
    px: Vec<u8>,
    bg: [u8; 3],
}

impl Card {
    fn read(h: &mut Harness<'static, App>) -> Card {
        let bg = h.state().shell.view_background();
        let (w, hh, px) = h
            .state_mut()
            .shell
            .view_rgba(0)
            .expect("the view is on the card");
        Card { w, h: hh, px, bg }
    }

    fn at(&self, x: f64, y: f64) -> [u8; 3] {
        let (x, y) = (x.round() as i64, y.round() as i64);
        assert!(
            x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h,
            "pixel ({x}, {y}) is outside the {} x {} view",
            self.w,
            self.h
        );
        let k = (y as u32 * self.w + x as u32) as usize * 4;
        [self.px[k], self.px[k + 1], self.px[k + 2]]
    }

    fn is_bg(&self, p: [u8; 3]) -> bool {
        (0..3).all(|c| (i32::from(p[c]) - i32::from(self.bg[c])).abs() <= 6)
    }

    /// Write the picture as a PPM for a look (when `SF_DUMP_CARD` names the file).
    fn dump(&self, name: &str) {
        if let Some(dir) = std::env::var_os("SF_DUMP_CARD") {
            let mut out = format!("P6\n{} {}\n255\n", self.w, self.h).into_bytes();
            for p in self.px.chunks(4) {
                out.extend([p[0], p[1], p[2]]);
            }
            std::fs::write(std::path::Path::new(&dir).join(name), out).unwrap();
        }
    }

    /// Pixels of the front strip's blue (nothing else in the view is that bright a blue-green).
    fn strip_pixels(&self) -> usize {
        self.px
            .chunks(4)
            .filter(|p| i32::from(p[2]) > i32::from(p[0]) + 80 && p[1] > 110)
            .count()
    }

    fn drawn(&self) -> usize {
        self.px
            .chunks(4)
            .filter(|p| !self.is_bg([p[0], p[1], p[2]]))
            .count()
    }
}

fn lum(p: [u8; 3]) -> f64 {
    0.3 * f64::from(p[0]) + 0.59 * f64::from(p[1]) + 0.11 * f64::from(p[2])
}

/// Where a point of the plate is on the card.
fn screen(h: &Harness<'static, App>, card: &Card, p: [f64; 3]) -> (f64, f64) {
    let (x, y, _) = h.state().shell.docs[0]
        .camera
        .project(p, f64::from(card.w), f64::from(card.h))
        .expect("in front of the eye");
    (x, y)
}

fn bed_bodies(h: &Harness<'static, App>) -> usize {
    h.state().shell.docs[0]
        .bodies
        .iter()
        .filter(|b| printbed::is_bed(b.id))
        .count()
}

#[test]
fn the_bed_is_drawn_in_the_print_tab_to_scale_and_gone_when_the_tab_is_left() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-print-bed-view-{}", std::process::id()));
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
        "print.set_plate",
        json!({"width": 256, "depth": 200, "height": 180}),
    );
    // before the Print tab: nothing of the bed
    h.run_steps(3);
    assert_eq!(bed_bodies(&h), 0);
    let before = Card::read(&mut h).drawn();
    // the Print tab (the setting that shows it is on)
    h.state_mut().shell.show_print = true;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    settle(&mut h, "the bed", |a| a.shell.docs[0].bed_shown());
    h.run_steps(5);
    assert!(
        h.state().shell.print.colour.on_plate,
        "Show on plate is on by default in the Print tab"
    );
    assert!(bed_bodies(&h) > 8, "{} bed bodies", bed_bodies(&h));
    // the bodies stand on it: the box is at z = 0 and the bed just under
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    assert!(lo[2] < 0.0 && lo[2] > -1.0, "{lo:?}");
    // framed by the view itself (no camera set by the test): the whole bed and its volume are in
    // the picture, in the default (perspective) view
    let card = Card::read(&mut h);
    card.dump("iso.ppm");
    assert!(
        card.drawn() > (card.w * card.h) as usize / 10,
        "the bed fills much of the picture: {} of {} x {} (before: {before})",
        card.drawn(),
        card.w,
        card.h
    );
    assert!(card.strip_pixels() > 100, "the front strip is there");
    for x in [0.0, 256.0] {
        for y in [0.0, 200.0] {
            for z in [0.0, 180.0] {
                let (sx, sy) = screen(&h, &card, [x, y, z]);
                assert!(
                    sx > 1.0
                        && sy > 1.0
                        && sx < f64::from(card.w) - 2.0
                        && sy < f64::from(card.h) - 2.0,
                    "corner ({x}, {y}, {z}) is at ({sx:.0}, {sy:.0}) of {} x {}",
                    card.w,
                    card.h
                );
            }
        }
    }
    assert!(hi[2] >= 180.0 - 1e-6 && hi[0] >= 256.0 && hi[1] >= 200.0);
    // and the pixel just inside each corner of the plate is bed, not background
    for (x, y) in [(4.0, 4.0), (252.0, 4.0), (4.0, 196.0), (252.0, 196.0)] {
        let (sx, sy) = screen(&h, &card, [x, y, -0.3]);
        assert!(
            !card.is_bg(card.at(sx, sy)),
            "bed pixel at ({x}, {y}) -> ({sx:.1}, {sy:.1}) is the background"
        );
    }
    // the Top view (key 2, the pointer over the view)
    let rect = h.state().shell.viewport_rects[&0];
    h.hover_at(rect.center());
    h.run_steps(2);
    h.key_press(egui::Key::Num2);
    h.run_steps(5);
    let card = Card::read(&mut h);
    card.dump("top.ppm");
    // an orthographic top view: the formula is the camera's own scale in pixels per mm
    let (x0, y0) = screen(&h, &card, [0.0, 0.0, 0.0]);
    let (x1, y1) = screen(&h, &card, [100.0, 0.0, 0.0]);
    let (x2, y2) = screen(&h, &card, [0.0, 100.0, 0.0]);
    let per_mm = (x1 - x0).hypot(y1 - y0) / 100.0;
    assert!(per_mm > 1.0, "{per_mm} px per mm");
    assert!(
        (x2 - x0).abs() < 1e-6 && (((y2 - y0).abs() / 100.0) - per_mm).abs() < 1e-6,
        "x runs along the row, y up the column, with the same scale"
    );
    let right = x1 > x0;
    assert!(right, "X runs to the right in the top view");
    // the corners of the plate: bed pixels just inside, background just outside
    for (x, y) in [(2.0, 2.0), (254.0, 2.0), (2.0, 198.0), (254.0, 198.0)] {
        let (sx, sy) = screen(&h, &card, [x, y, -0.3]);
        assert!(!card.is_bg(card.at(sx, sy)), "inside ({x}, {y})");
    }
    for (x, y) in [(-5.0, 100.0), (261.0, 100.0), (128.0, 206.0)] {
        let (sx, sy) = screen(&h, &card, [x, y, -0.3]);
        // (front strip is on the south side; the other three sides are bare)
        assert!(
            card.is_bg(card.at(sx, sy)),
            "outside ({x}, {y}) is background"
        );
    }
    // grid lines along the row at y = 105 mm (between the horizontal lines at 100 and 110): a
    // column is a line when it is brighter than the fill beside it
    let (_, row) = screen(&h, &card, [0.0, 105.0, -0.3]);
    let fill = lum(card.at(screen(&h, &card, [15.0, 105.0, -0.3]).0, row));
    let mut found: Vec<(f64, f64)> = Vec::new(); // (x in mm, peak brightness)
    let (cx0, _) = screen(&h, &card, [0.0, 105.0, -0.3]);
    let mut px = cx0 + 0.5 * per_mm;
    let end = cx0 + 256.0 * per_mm;
    while px < end {
        // a one-pixel line that falls between two pixel columns is drawn half in each (smoothed):
        // its brightness is the two together, so a pair of columns counts as one line as well
        let mut peak = 0.0f64;
        for dx in -1..=1 {
            let one = lum(card.at(px + f64::from(dx), row)) - fill;
            let next = lum(card.at(px + f64::from(dx) + 1.0, row)) - fill;
            peak = peak.max(one).max(one.max(0.0) + next.max(0.0));
        }
        if peak > 12.0 {
            found.push(((px - cx0) / per_mm, peak));
        }
        px += 1.0;
    }
    // merge neighbouring columns of one line
    let mut lines: Vec<(f64, f64)> = Vec::new();
    for (x, p) in found {
        match lines.last_mut() {
            Some(l) if x - l.0 < 4.0 / per_mm => {
                l.0 = 0.5 * (l.0 + x);
                l.1 = l.1.max(p);
            }
            _ => lines.push((x, p)),
        }
    }
    // every wanted line (every 10 mm from 20 to 240, not the ones the box and the fade hide)
    let hidden = |x: f64| (118.0..=138.0).contains(&x);
    let mut checked = 0;
    for k in 2..=24 {
        let want = f64::from(k) * 10.0;
        if hidden(want) {
            continue;
        }
        let near = lines
            .iter()
            .find(|(x, _)| (x - want).abs() < 1.5 / per_mm + 0.6)
            .unwrap_or_else(|| panic!("no grid line at x = {want}: {lines:?}"));
        assert!(
            (near.0 - want).abs() * per_mm < 2.0,
            "line {want} at {:.1}",
            near.0
        );
        checked += 1;
    }
    assert!(checked >= 18, "{checked}");
    // the major lines (50, 100, 150, 200) are brighter than their minor neighbours
    for want in [100.0, 150.0, 200.0] {
        let at = |x: f64| lines.iter().find(|(l, _)| (l - x).abs() < 3.0).unwrap().1;
        assert!(at(want) > at(want - 10.0) + 4.0, "major {want}: {lines:?}");
    }
    // the front strip is on the south edge (the default front): bluish pixels under the plate
    let (sx, sy) = screen(&h, &card, [128.0, -7.0, -0.3]);
    let p = card.at(sx, sy);
    assert!(
        i32::from(p[2]) > i32::from(p[0]) + 40,
        "the front strip under the plate: {p:?}"
    );
    // front east: the strip moves to the right edge of the plate
    call(&h, "print.set_plate", json!({"front": "east"}));
    settle(&mut h, "the bed made again", |a| {
        a.shell.docs[0]
            .plate
            .view
            .as_ref()
            .and_then(|v| v.bed.as_ref())
            .is_some_and(|b| b.front == printbed::Front::East)
    });
    h.run_steps(5);
    let card = Card::read(&mut h);
    let (sx, sy) = screen(&h, &card, [256.0 + 7.0, 100.0, -0.3]);
    let p = card.at(sx, sy);
    assert!(
        i32::from(p[2]) > i32::from(p[0]) + 40,
        "the front strip right of the plate: {p:?}"
    );
    let (sx, sy) = screen(&h, &card, [128.0, -7.0, -0.3]);
    assert!(
        card.is_bg(card.at(sx, sy)),
        "nothing under the plate any more"
    );
    // leaving the Print tab takes the bed away
    h.get_by_label("3D Model").click();
    h.run_steps(5);
    assert!(!h.state().shell.docs[0].bed_shown());
    assert_eq!(bed_bodies(&h), 0);
    let after = Card::read(&mut h);
    assert!(card.strip_pixels() > 100);
    assert_eq!(
        after.strip_pixels(),
        0,
        "no front strip once the tab is left"
    );
    // coming back to the Print tab frames the bed and the bodies again, whatever the camera did
    {
        let d = &mut h.state_mut().shell.docs[0];
        d.camera.target = [5000.0, 5000.0, 5000.0];
        d.dirty = true;
    }
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    settle(&mut h, "the bed again", |a| a.shell.docs[0].bed_shown());
    h.run_steps(5);
    let card = Card::read(&mut h);
    for (x, y) in [(0.0, 0.0), (256.0, 200.0)] {
        let (sx, sy) = screen(&h, &card, [x, y, 0.0]);
        assert!(
            sx > 0.0 && sy > 0.0 && sx < f64::from(card.w) && sy < f64::from(card.h),
            "({x}, {y}) is at ({sx:.0}, {sy:.0}): the view was not framed on the bed again"
        );
    }
    assert!(card.strip_pixels() > 100);
}
