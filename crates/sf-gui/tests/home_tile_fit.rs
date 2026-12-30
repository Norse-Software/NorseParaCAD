#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The descriptions in the four tiles of the start screen ("Parts placed together .sforge") are
//! drawn whole. In the real window (run 3 of the alpha check, 1280 x 720 at 150 %) the tiles are
//! narrow, a description takes three lines and the box under the name held two: the first and
//! the last line were cut at the top and the bottom. Now the tiles are as tall as the longest
//! description needs. Looked at in what egui really paints: each text and its clip rectangle.

use eframe::egui::{self, Rect};
use egui::epaint::Shape;
use egui_kittest::Harness;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;

const WHAT: [&str; 4] = [
    "A single solid body",
    "Parts placed together",
    "Flat parts nested to cut",
    "Sheets of views",
];

fn home(size: egui::Vec2, scale: f32) -> Harness<'static, App> {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.home = true;
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn texts(shape: &Shape, clip: Rect, out: &mut Vec<(String, Rect, Rect)>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, out)),
        Shape::Text(t) => out.push((
            t.galley.text().replace('\n', " "),
            t.visual_bounding_rect(),
            clip,
        )),
        _ => {}
    }
}

#[test]
fn every_tile_description_is_drawn_whole_in_a_small_and_a_large_window() {
    for (size, scale) in [
        (egui::vec2(1280.0, 720.0), 1.5),
        // (the real window at 150 % also has the agent panel: the tiles are narrower there)
        (egui::vec2(1000.0, 720.0), 1.5),
        (egui::vec2(900.0, 720.0), 1.5),
        (egui::vec2(1280.0, 720.0), 2.0),
        (egui::vec2(1280.0, 720.0), 1.0),
        (egui::vec2(1600.0, 900.0), 1.0),
    ] {
        let h = home(size, scale);
        let mut all = Vec::new();
        for c in &h.output().shapes {
            texts(&c.shape, c.clip_rect, &mut all);
        }
        for what in WHAT {
            let (text, bounds, clip) = all
                .iter()
                .find(|(t, _, _)| t.starts_with(what))
                .unwrap_or_else(|| panic!("{what:?} is not drawn at {size:?}, {scale}"));
            // (at 200 % the start screen scrolls: a tile scrolled out of sight has no room left
            // in its clip, and is not drawn at all)
            if clip.height() <= 0.0 || clip.width() <= 0.0 {
                continue;
            }
            let c = clip.expand(0.6);
            assert!(
                bounds.top() >= c.top() && bounds.bottom() <= c.bottom(),
                "{text:?} at {size:?} and {scale}: text {bounds:?} is cut by its box {clip:?}"
            );
        }
    }
}

#[test]
fn the_tiles_go_to_a_second_row_when_four_do_not_fit_beside_each_other() {
    use egui_kittest::kittest::Queryable;
    // 1000 x 720 pixels at 200 %: 500 points across, less the panel on the left
    for (size, scale, rows) in [
        (egui::vec2(1000.0, 720.0), 2.0, 2),
        (egui::vec2(1600.0, 900.0), 1.0, 1),
    ] {
        let h = home(size, scale);
        let screen = h.ctx.content_rect();
        let tiles: Vec<Rect> = [
            "Part: A single solid body (.sforge)",
            "Assembly: Parts placed together (.sforge)",
            "CAM Sheet: Flat parts nested to cut (.sforge)",
            "Drawing: Sheets of views (.sforge)",
        ]
        .iter()
        .map(|l| h.get_by_label(l).rect())
        .collect();
        for (i, t) in tiles.iter().enumerate() {
            assert!(
                t.right() <= screen.right() + 0.5,
                "{size:?} at {scale}: tile {i} {t:?} runs off the window {screen:?}"
            );
            for u in tiles.iter().skip(i + 1) {
                assert!(t.intersect(*u).area() <= 0.0, "tiles overlap: {t:?} {u:?}");
            }
        }
        let mut tops: Vec<i32> = tiles.iter().map(|t| t.top().round() as i32).collect();
        tops.dedup();
        assert_eq!(
            tops.len(),
            rows,
            "{size:?} at {scale}: rows of tiles {tops:?}"
        );
    }
}
