#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The number of the plate really drawn (F20, several plates): the window gets a drawing device
//! on the processor (the software Vulkan), the Print tab shows plate 1 with a box on it and the
//! digit 1 on the bed; a plate added with the + tab and shown has the digit 2 on its bed, found
//! by reading the picture back at the strokes of the glyph (worked out from the font and the
//! bed's size), and the box is not there. The Top view (key 2) is the only camera change.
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
}

/// Where a point of the plate is on the card.
fn screen(h: &Harness<'static, App>, card: &Card, p: [f64; 3]) -> (f64, f64) {
    let (x, y, _) = h.state().shell.docs[0]
        .camera
        .project(p, f64::from(card.w), f64::from(card.h))
        .expect("in front of the eye");
    (x, y)
}

fn lum(p: [u8; 3]) -> f64 {
    0.3 * f64::from(p[0]) + 0.59 * f64::from(p[1]) + 0.11 * f64::from(p[2])
}

/// The dimmest brightness in the 3 x 3 pixels round a place: a stroke of the number is bright
/// all over, a grid line is a pixel or two wide.
fn solid(card: &Card, (x, y): (f64, f64)) -> f64 {
    let mut least = f64::MAX;
    for dx in -1..=1 {
        for dy in -1..=1 {
            least = least.min(lum(card.at(x + f64::from(dx), y + f64::from(dy))));
        }
    }
    least
}

/// Where a point of the glyph (in the font's cell, 1 high) is on the plate, for the number text
/// of a bed that faces south: the baseline starts at `number_origin`, X to the right, Y away.
fn glyph_point(bed: &printbed::Bed, p: [f64; 2]) -> [f64; 3] {
    let o = printbed::number_origin(bed);
    let h = printbed::number_height(bed);
    [o[0] + p[0] * h, o[1] + p[1] * h, printbed::MARK_Z]
}

#[test]
fn the_number_two_is_drawn_on_the_bed_of_plate_two_and_the_box_of_plate_one_is_not_there() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-print-plates-view-{}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 30}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(5);
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [128, 128]}),
    );
    h.get_by_label("Print").click();
    h.run_steps(3);
    settle(&mut h, "the bed", |a| a.shell.docs[0].bed_shown());
    h.run_steps(5);
    // the Top view
    let rect = h.state().shell.viewport_rects[&0];
    h.hover_at(rect.center());
    h.run_steps(2);
    h.key_press(egui::Key::Num2);
    h.run_steps(5);

    let bed = |n: u32| printbed::Bed {
        width: 256.0,
        depth: 256.0,
        height: 256.0,
        round: false,
        front: printbed::Front::South,
        number: n,
    };
    // the strokes of the 2 that the 1 does not cover: a point low on the diagonal, one on the top
    let on_two = [[0.2, 0.15], [0.6, 1.0]];
    let fill_at = [20.0, 20.0, printbed::FILL_Z];
    let box_at = [128.0, 128.0, 30.0];

    // plate 1: the box is there, the digit 2 is not
    let card = Card::read(&mut h);
    card.dump("plate1.ppm");
    let fill = lum(card.at(screen(&h, &card, fill_at).0, screen(&h, &card, fill_at).1));
    let (bx, by) = screen(&h, &card, box_at);
    assert!(lum(card.at(bx, by)) > fill + 60.0, "the box is on plate 1");
    for p in on_two {
        let (sx, sy) = screen(&h, &card, glyph_point(&bed(2), p));
        assert!(
            solid(&card, (sx, sy)) < fill + 40.0,
            "no digit 2 on plate 1 at {p:?}"
        );
    }

    // + : plate 2, empty
    h.get_by_label("Add plate").click();
    settle(&mut h, "plate 2 shown", |a| {
        a.shell.print_active_plate() == 2
            && a.shell.docs[0]
                .plate
                .view
                .as_ref()
                .and_then(|v| v.bed.as_ref())
                .is_some_and(|b| b.number == 2)
    });
    h.run_steps(8);
    // the camera is framed again for the new bed; the Top view is kept by the test
    h.hover_at(rect.center());
    h.key_press(egui::Key::Num2);
    h.run_steps(5);
    let card = Card::read(&mut h);
    card.dump("plate2.ppm");
    let fill2 = lum(card.at(screen(&h, &card, fill_at).0, screen(&h, &card, fill_at).1));
    let (bx, by) = screen(&h, &card, box_at);
    assert!(
        lum(card.at(bx, by)) < fill2 + 25.0,
        "the box of plate 1 is not on plate 2"
    );
    for p in on_two {
        let (sx, sy) = screen(&h, &card, glyph_point(&bed(2), p));
        let l = solid(&card, (sx, sy));
        assert!(
            l > fill2 + 50.0,
            "the digit 2 is drawn at {p:?}: {l} vs bed {fill2}"
        );
    }
    // the bed is the same size: its far corner is still bed
    let (cx, cy) = screen(&h, &card, [250.0, 250.0, printbed::FILL_Z]);
    assert!(!card.is_bg(card.at(cx, cy)));
}
