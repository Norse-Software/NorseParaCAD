#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The tab strip and "More buttons" at every size: no tab lies under the "More buttons" fold
//! (real-window run 3: at 200 % in 1280x720 the Print tab was half under it), every tab is inside
//! the window, and the tabs do not overlap one another. Classic and Floating, 100, 125, 150 and
//! 200 %, 1280x720 and 1600x900, with the Print tab and with a sketch open (the most tabs).
//!
//! With `SF_RIBBON_PNG=<folder>` the top of the window is also drawn on the processor
//! (`crisp_common::CpuRenderer`) in every look (`Look::ALL`), dark and light, and saved there, so
//! the ribbon can be looked at without a window.
mod crisp_common;

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;
use sf_gui::theme::{Layout, Look};

fn window(layout: Layout, scale: f32, size: (f32, f32), sketching: bool) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    shell.ui_scale = scale;
    shell.show_print = true;
    if sketching {
        shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    h
}

fn overlaps(a: egui::Rect, b: egui::Rect) -> bool {
    a.min.x < b.max.x - 0.5
        && b.min.x < a.max.x - 0.5
        && a.min.y < b.max.y - 0.5
        && b.min.y < a.max.y - 0.5
}

/// The rectangles of the tabs of the strip (or the top bar), by name.
fn tab_rects(h: &Harness<'static, App>, tabs: &[&str]) -> Vec<(String, egui::Rect)> {
    let top = h.state().shell.ribbon_groups_top;
    let mut out = Vec::new();
    for t in tabs {
        let found: Vec<egui::Rect> = h
            .query_all_by_label(t)
            .map(|n| n.rect())
            .filter(|r| r.max.y <= top + 0.5)
            .collect();
        assert_eq!(
            found.len(),
            1,
            "the tab {t} once above the groups: {found:?}"
        );
        out.push(((*t).to_owned(), found[0]));
    }
    out
}

fn check(layout: Layout, scale: f32, size: (f32, f32), sketching: bool, tab: &str) -> bool {
    let mut h = window(layout, scale, size, sketching);
    let mut tabs = sf_gui::ribbon::tabs_now(false, sketching);
    tabs.push("Print");
    h.state_mut().shell.ribbon_tab = tabs.iter().position(|t| *t == tab).unwrap();
    h.run_steps(5);
    let at = format!("{layout:?} {tab} at {scale} in {}x{}", size.0, size.1);
    let right = h.ctx.content_rect().right();
    let rects = tab_rects(&h, &tabs);
    for (i, (n1, r1)) in rects.iter().enumerate() {
        assert!(
            r1.min.x >= -0.5 && r1.max.x <= right + 0.5,
            "the tab {n1} {r1:?} is inside the window of {right} ({at})"
        );
        for (n2, r2) in &rects[i + 1..] {
            assert!(
                !overlaps(*r1, *r2),
                "tabs {n1} {r1:?} and {n2} {r2:?} overlap ({at})"
            );
        }
    }
    let more: Vec<egui::Rect> = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
        .map(|n| n.rect())
        .collect();
    for m in &more {
        assert!(
            m.min.x >= -0.5 && m.max.x <= right + 0.5,
            "More buttons {m:?} is inside the window ({at})"
        );
        for (n, r) in &rects {
            assert!(
                !overlaps(*r, *m),
                "the tab {n} {r:?} lies under More buttons {m:?} ({at})"
            );
        }
    }
    !more.is_empty()
}

/// The run 3 finding first: 200 % in 1280x720, the 3D Model tab in front (it folds into "More
/// buttons"), the Print tab the last in the strip; it was half under the fold in Classic.
#[test]
fn the_print_tab_is_not_under_more_buttons_at_200_percent_in_1280_by_720() {
    for layout in [Layout::Classic, Layout::Floating] {
        assert!(
            check(layout, 2.0, (1280.0, 720.0), false, "3D Model"),
            "{layout:?}: the ribbon folds at 200 % in 1280x720"
        );
    }
}

/// The padding of the tabs shrinks before they would reach the fold, and says when even the
/// least does not do (then the strip wraps).
#[test]
fn the_tab_padding_shrinks_to_the_room_and_no_further_than_the_least() {
    use sf_gui::ribbon::{TAB_PAD, TAB_PAD_LEAST, tab_padding};
    let w = [40.0, 60.0, 50.0];
    // plenty of room: the full padding
    assert_eq!(tab_padding(&w, 2.0, 1000.0), (TAB_PAD, true));
    // just room for 8 each side: 150 + 4 + 6 * 8 = 202
    let (p, fits) = tab_padding(&w, 2.0, 202.0);
    assert!((p - 8.0).abs() < 1e-4 && fits, "{p}");
    // not even the least: the least, and it does not fit
    assert_eq!(tab_padding(&w, 2.0, 160.0), (TAB_PAD_LEAST, false));
}

#[test]
fn no_tab_lies_under_more_buttons_at_any_size_in_either_layout() {
    for layout in [Layout::Classic, Layout::Floating] {
        for size in [(1280.0, 720.0), (1600.0, 900.0)] {
            for scale in [1.0_f32, 1.25, 1.5, 2.0] {
                for (sketching, tab) in [
                    (false, "3D Model"),
                    (false, "Print"),
                    (false, "Manage"),
                    (true, "Sketch"),
                ] {
                    check(layout, scale, size, sketching, tab);
                }
            }
        }
    }
}

/// The pictures, only when asked for (`SF_RIBBON_PNG`): the top 200 points of the window in each
/// look and mode, at 100 % and 200 %.
#[test]
fn ribbon_pictures_when_asked() {
    let Some(dir) = std::env::var_os("SF_RIBBON_PNG") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for look in Look::ALL {
        for dark in [true, false] {
            for (layout, scale, size, sketching, tab) in [
                (Layout::Classic, 1.0, (1600.0, 900.0), false, "3D Model"),
                (Layout::Classic, 1.0, (1600.0, 900.0), true, "Sketch"),
                (Layout::Classic, 1.0, (1600.0, 900.0), false, "Manage"),
                (Layout::Classic, 2.0, (1280.0, 720.0), false, "Print"),
                (Layout::Classic, 2.0, (1280.0, 720.0), false, "3D Model"),
                (Layout::Classic, 2.0, (1280.0, 720.0), true, "Sketch"),
                (Layout::Classic, 1.25, (1280.0, 720.0), true, "Sketch"),
                (Layout::Classic, 1.5, (1280.0, 720.0), false, "3D Model"),
                (Layout::Floating, 1.0, (1600.0, 900.0), false, "3D Model"),
                (Layout::Floating, 2.0, (1280.0, 720.0), false, "Print"),
            ] {
                let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
                let mut shell = Shell::new(vec![d]);
                shell.layout = layout;
                shell.ui_scale = scale;
                shell.show_print = true;
                shell.look = look;
                shell.dark = dark;
                if sketching {
                    shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
                }
                let mut h = Harness::builder()
                    .with_size(egui::vec2(size.0, size.1))
                    .with_step_dt(0.05)
                    .renderer(crisp_common::CpuRenderer::default())
                    .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
                h.run_steps(4);
                let mut tabs = sf_gui::ribbon::tabs_now(false, sketching);
                tabs.push("Print");
                h.state_mut().shell.ribbon_tab = tabs.iter().position(|t| *t == tab).unwrap();
                h.run_steps(6);
                let img = h.render().unwrap();
                let ppp = h.ctx.pixels_per_point();
                let bottom = ((h.state().shell.ribbon_rect.bottom().max(140.0) + 8.0) * ppp) as u32;
                let crop =
                    image::imageops::crop_imm(&img, 0, 0, img.width(), bottom.min(img.height()))
                        .to_image();
                let name = format!(
                    "{look:?}-{}-{layout:?}-{}-{}x{}-{}.png",
                    if dark { "dark" } else { "light" },
                    (scale * 100.0) as u32,
                    size.0 as u32,
                    size.1 as u32,
                    tab.replace(' ', "")
                );
                crop.save(dir.join(name)).unwrap();
            }
        }
    }
}

/// The states of the buttons, only when asked for (`SF_RIBBON_PNG`): in each look and mode at
/// 100 %, the left of the 3D Model ribbon with a large button under the pointer, a small one under
/// the pointer and a large one pressed, one under the other, twice the size.
#[test]
fn ribbon_state_pictures_when_asked() {
    let Some(dir) = std::env::var_os("SF_RIBBON_PNG") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for look in Look::ALL {
        for dark in [true, false] {
            let mut rows = Vec::new();
            for (target, press) in [("Extrude", false), ("Loft", false), ("Fillet", true)] {
                let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
                let mut shell = Shell::new(vec![d]);
                shell.look = look;
                shell.dark = dark;
                let mut h = Harness::builder()
                    .with_size(egui::vec2(1600.0, 900.0))
                    .with_step_dt(0.05)
                    .renderer(crisp_common::CpuRenderer::default())
                    .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
                h.run_steps(4);
                let at = h
                    .query_all_by_label(target)
                    .map(|n| n.rect())
                    .find(|r| r.min.y < 200.0)
                    .unwrap()
                    .center();
                h.hover_at(at - egui::vec2(3.0, 3.0));
                h.run_steps(2);
                h.hover_at(at);
                h.run_steps(2);
                if press {
                    h.event(egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::default(),
                    });
                    h.run_steps(2);
                }
                let img = h.render().unwrap();
                let crop = image::imageops::crop_imm(&img, 0, 60, 800, 110).to_image();
                rows.push(crop);
            }
            let mut all = image::RgbaImage::new(800, 330);
            for (i, r) in rows.iter().enumerate() {
                image::imageops::overlay(&mut all, r, 0, (i * 110) as i64);
            }
            let all =
                image::imageops::resize(&all, 1600, 660, image::imageops::FilterType::Nearest);
            let name = format!(
                "states-{look:?}-{}.png",
                if dark { "dark" } else { "light" }
            );
            all.save(dir.join(name)).unwrap();
        }
    }
}

/// Whether the pixels of a band (in points) are all the ground: the most common colour of the
/// band, give or take a little.
fn band_is_ground(img: &image::RgbaImage, ppp: f32, band: egui::Rect) -> bool {
    let (x0, x1) = ((band.min.x * ppp) as u32, (band.max.x * ppp) as u32);
    let (y0, y1) = ((band.min.y * ppp) as u32, (band.max.y * ppp) as u32);
    let mut count = std::collections::HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            *count.entry(img.get_pixel(x, y).0).or_insert(0) += 1;
        }
    }
    let ground = count.into_iter().max_by_key(|e| e.1).unwrap().0;
    (y0..y1).all(|y| {
        (x0..x1).all(|x| {
            let p = img.get_pixel(x, y).0;
            (0..3).all(|i| p[i].abs_diff(ground[i]) <= 12)
        })
    })
}

/// Whether a band (in points) holds a thin upright line: a pixel column that is not the ground
/// over most of the band's height.
fn band_has_upright_line(img: &image::RgbaImage, ppp: f32, band: egui::Rect) -> bool {
    let (x0, x1) = ((band.min.x * ppp) as u32, (band.max.x * ppp) as u32);
    let (y0, y1) = ((band.min.y * ppp) as u32, (band.max.y * ppp) as u32);
    let ground = img.get_pixel(x0, y0).0;
    (x0..x1).any(|x| {
        let off = (y0..y1)
            .filter(|y| {
                let p = img.get_pixel(x, *y).0;
                (0..3).any(|i| p[i].abs_diff(ground[i]) > 8)
            })
            .count();
        off * 10 >= (y1 - y0) as usize * 7
    })
}

/// Two details of the review of the ribbon's pictures (wave 3), in every look and mode at 100 %:
/// the widest name of a column of small buttons ends inside its own button, with clear ground up
/// to the next column's icon (it ran 2 points past the button and touched the icon, run 3), and
/// the last group of the row has no thin line after it (the line parts two groups; at the end of
/// the ribbon it parted nothing), while the line between two groups is there.
#[test]
fn small_columns_keep_clear_and_no_line_ends_the_ribbon() {
    for look in Look::ALL {
        for dark in [true, false] {
            let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
            let mut shell = Shell::new(vec![d]);
            shell.look = look;
            shell.dark = dark;
            let mut h = Harness::builder()
                .with_size(egui::vec2(1600.0, 900.0))
                .with_step_dt(0.05)
                .renderer(crisp_common::CpuRenderer::default())
                .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
            h.run_steps(6);
            let at = format!("{look:?} dark {dark}");
            let rect = |name: &str| {
                h.query_all_by_role_and_label(egui::accesskit::Role::Button, name)
                    .map(|n| n.rect())
                    .find(|r| r.min.y < 200.0)
                    .unwrap_or_else(|| panic!("{name} in the ribbon ({at})"))
            };
            let (import, sphere) = (rect("Import"), rect("Sphere"));
            let (unfold, weld) = (rect("Unfold"), rect("Weld"));
            let img = h.render().unwrap();
            let ppp = h.ctx.pixels_per_point();
            // from 2 points inside the end of Import's button to 2 points into the next column
            let gap = egui::Rect::from_min_max(
                egui::pos2(import.max.x - 2.0, import.min.y + 2.0),
                egui::pos2(sphere.min.x + 2.0, import.max.y - 2.0),
            );
            assert!(
                band_is_ground(&img, ppp, gap),
                "clear ground between Import and the next column: {gap:?} ({at})"
            );
            // the line between Sheet Metal and Joining is there; none after Joining
            let between = egui::Rect::from_min_max(
                egui::pos2(unfold.max.x + 1.0, unfold.min.y + 4.0),
                egui::pos2(weld.min.x - 1.0, unfold.max.y),
            );
            assert!(
                band_has_upright_line(&img, ppp, between),
                "a line between two groups ({at})"
            );
            let after = egui::Rect::from_min_max(
                egui::pos2(weld.max.x + 1.0, weld.min.y + 4.0),
                egui::pos2((weld.max.x + 40.0).min(1599.0), weld.max.y),
            );
            assert!(
                !band_has_upright_line(&img, ppp, after),
                "no line after the last group ({at})"
            );
        }
    }
}
