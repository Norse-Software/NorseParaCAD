#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The start screen in a wide window (wave 3 polish): the tiles and the recent files are one
//! column in the middle, no wider than four tiles; in the floating layout the hero band's wordmark
//! starts where that column starts, its buttons end where it ends (New Part last, on the
//! wordmark's row) and the tip line is at the foot; in a narrow window the buttons go under the
//! wordmark. The About window has its pictures and the name on one middle line.

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::home::{MAIN_MAX, TIP_LINE};
use sf_gui::shell::Shell;
use sf_gui::theme::Layout;

const TILES: [&str; 4] = [
    "Part: A single solid body (.sforge)",
    "Assembly: Parts placed together (.sforge)",
    "CAM Sheet: Flat parts nested to cut (.sforge)",
    "Drawing: Sheets of views (.sforge)",
];

fn window(
    layout: Layout,
    size: egui::Vec2,
    scale: f32,
    recent: &[String],
) -> Harness<'static, App> {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    shell.ui_scale = scale;
    shell.home = true;
    for f in recent {
        shell.remember_file(f);
    }
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn tile_span(h: &Harness<'static, App>) -> (f32, f32) {
    let first = h.get_by_role_and_label(Role::Button, TILES[0]).rect();
    let last = h.get_by_role_and_label(Role::Button, TILES[3]).rect();
    (first.left(), last.right())
}

#[test]
fn the_column_is_in_the_middle_and_no_wider_than_four_tiles() {
    let dir = std::env::temp_dir().join(format!("sf-home-column-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("bracket.sforge");
    std::fs::write(&f, "x").unwrap();
    let recent = [f.display().to_string()];
    for layout in [Layout::Classic, Layout::Floating] {
        let h = window(layout, egui::vec2(1900.0, 1000.0), 1.0, &recent);
        let (l, r) = tile_span(&h);
        assert!(r - l <= MAIN_MAX + 0.5, "{layout:?}: {l} {r}");
        // the room at each side of the column is the same (the main part starts after the left
        // panel in the classic layout)
        let panel = if layout == Layout::Classic {
            sf_gui::home::LEFT_WIDTH
        } else {
            0.0
        };
        let main = egui::Rangef::new(panel, 1900.0);
        let (gl, gr) = (l - main.min, main.max - r);
        assert!((gl - gr).abs() < 3.0, "{layout:?}: {gl} left, {gr} right");
        // the row of a recent file is as wide as the column, under the tiles
        let row = h
            .get_by_role_and_label(Role::Button, "Open bracket.sforge")
            .rect();
        assert!(row.left() >= l - 0.5 && row.right() <= r + 0.5, "{row:?}");
        assert!(row.width() > (r - l) * 0.9, "{row:?}");
    }
}

#[test]
fn the_hero_band_lines_up_with_the_column_and_keeps_new_part_last() {
    let h = window(Layout::Floating, egui::vec2(1600.0, 900.0), 1.0, &[]);
    let (l, r) = tile_span(&h);
    let mark = h
        .get_all_by_label("Norse ParaCAD")
        .map(|n| n.rect())
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .unwrap();
    assert!((mark.left() - l).abs() < 1.0, "{mark:?} {l}");
    let part = h.get_by_role_and_label(Role::Button, "New Part").rect();
    assert!((part.right() - r).abs() < 2.0, "{part:?} {r}");
    // on the wordmark's row, after the other ways to begin
    assert!(part.center().y > mark.top() && part.center().y < mark.bottom());
    for b in ["Open...", "New Assembly", "New CAM Sheet", "Quick start"] {
        let o = h.get_by_role_and_label(Role::Button, b).rect();
        assert!(o.right() < part.left(), "{b} {o:?}");
        assert!((o.center().y - part.center().y).abs() < 1.0, "{b} {o:?}");
    }
    // the tip line is at the foot of the column
    let tip = h.get_by_label(TIP_LINE).rect();
    assert!(tip.top() > h.get_by_label("Recent").rect().bottom());
    assert!((tip.left() - l).abs() < 1.0, "{tip:?}");
}

#[test]
fn in_a_narrow_window_the_hero_buttons_go_under_the_wordmark() {
    let h = window(Layout::Floating, egui::vec2(1280.0, 720.0), 1.5, &[]);
    let mark = h
        .get_all_by_label("Norse ParaCAD")
        .map(|n| n.rect())
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .unwrap();
    let screen = h.ctx.content_rect();
    for b in [
        "Open...",
        "New Assembly",
        "New CAM Sheet",
        "New Part",
        "Quick start",
    ] {
        let o = h.get_by_role_and_label(Role::Button, b).rect();
        assert!(screen.contains_rect(o), "{b} {o:?}");
        assert!(o.top() >= mark.bottom(), "{b} {o:?} under {mark:?}");
    }
}

#[test]
fn the_about_window_has_its_pictures_and_name_on_one_middle_line() {
    for dark in [true, false] {
        let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
        let mut shell = Shell::new(vec![d]);
        shell.dark = dark;
        shell.about_open = true;
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
        h.run_steps(4);
        let mark = h.get_by_label("Norse ParaCAD wordmark").rect();
        let logo = h.get_by_label("Tux of Valhalla logo").rect();
        let name = h.get_by_label("Norse ParaCAD").rect();
        let version = h.get_by_label_contains("Version ").rect();
        for r in [logo, name, version] {
            assert!(
                (r.center().x - mark.center().x).abs() < 1.5,
                "{r:?} {mark:?}"
            );
        }
        // in this order down the window
        assert!(mark.bottom() < logo.top() && logo.bottom() < name.top());
        assert!(name.bottom() <= version.top() + 0.5);
        // the details under them start at the window's left edge
        let publisher = h.get_by_label("Publisher: Norse Software").rect();
        assert!(publisher.left() < mark.left(), "{publisher:?} {mark:?}");
        assert!(publisher.top() > version.bottom());
    }
}

/// Real-window run 6: at 1000x720 and 150 % in the classic layout the left panel's last button,
/// New CAM Sheet, was cut at the bottom of the panel. In a low panel the gaps close up so the
/// four buttons are whole above the document tabs.
#[test]
fn at_1000_by_720_and_150_percent_the_left_panel_shows_its_four_buttons_whole() {
    let h = window(Layout::Classic, egui::vec2(1000.0, 720.0), 1.5, &[]);
    let home_tab = h
        .query_all_by_role_and_label(Role::Button, "Home")
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the Home tab");
    for b in ["Open...", "New Part", "New Assembly", "New CAM Sheet"] {
        let r = h.get_by_role_and_label(Role::Button, b).rect();
        assert!(
            r.bottom() <= home_tab.top() - 2.0,
            "{b} {r:?} cut by the panel's end above the tabs {home_tab:?}"
        );
    }
}
