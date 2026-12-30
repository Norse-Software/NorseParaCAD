#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The About window, opened with the mouse from the ribbon: the product, the version, who
//! publishes and who made it, the credit line, and the two pictures (the wordmark and the logo).
//! The start screen carries the wordmark. (F14.7; the names changed on 1 Nov 2026 to
//! Norse ParaCAD, published by Norse Software: a deliberate change of these tests.)

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;

fn window() -> Harness<'static, App> {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(
            |ui, app: &mut App| app.draw(ui),
            App::new(Shell::new(vec![d])),
        );
    h.run_steps(3);
    h
}

/// A click of the mouse where the control is drawn.
fn click_on(h: &mut Harness<'static, App>, label: &str) {
    let at = h.get_by_role_and_label(Role::Button, label).rect().center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

#[test]
fn the_about_window_opened_by_a_click_names_the_product_its_makers_and_its_credit() {
    let mut h = window();
    assert!(!h.state().shell.about_open);
    // the View tab of a part holds About; the tab is picked with a click as well
    h.state_mut().shell.ribbon_tab = 4;
    h.run_steps(3);
    click_on(&mut h, "About");
    assert!(h.state().shell.about_open);

    h.get_by_label("Norse ParaCAD");
    // the workspace version and the release label: what people see (`26.11.1 alpha`)
    h.get_by_label(&format!("Version {} alpha", env!("CARGO_PKG_VERSION")));
    h.get_by_label("Publisher: Norse Software");
    h.get_by_label("Authors: Tux of Valhalla");
    h.get_by_label(sf_core::credits::ORIGIN_CREDIT);
    h.get_by_label("Norse ParaCAD wordmark");
    h.get_by_label("Tux of Valhalla logo");
    h.get_by_label("About Norse ParaCAD");
}

#[test]
fn the_pictures_are_drawn_with_their_own_proportions_inside_the_window() {
    let mut h = window();
    h.state_mut().shell.about_open = true;
    h.run_steps(3);
    let mark = h.get_by_label("Norse ParaCAD wordmark").rect();
    let logo = h.get_by_label("Tux of Valhalla logo").rect();
    assert!((mark.width() - 300.0).abs() < 1.0, "{mark:?}");
    // in the proportions of the picture
    assert!(
        (mark.width() / mark.height() - sf_gui::brand::WORDMARK_ASPECT).abs() < 0.05,
        "{mark:?}"
    );
    // 512 x 512
    assert!((logo.width() - logo.height()).abs() < 1.0, "{logo:?}");
    assert!(logo.width() > 60.0, "{logo:?}");
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 900.0));
    assert!(screen.contains_rect(mark) && screen.contains_rect(logo));
}

/// The rectangles drawn from a picture (a texture that is not the font's): where, and in what tint.
fn pictures_drawn(h: &Harness<'static, App>) -> Vec<(egui::Rect, egui::Color32)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(egui::Rect, egui::Color32)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if r.fill_texture_id() != egui::TextureId::default() => {
                out.push((r.rect, r.fill));
            }
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => {
                let rect = m.calc_bounds();
                if let Some(v) = m.vertices.first() {
                    out.push((rect, v.color));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, &mut out);
    }
    out
}

#[test]
fn the_pictures_are_really_painted_in_their_own_colours_over_the_labelled_places() {
    let mut h = window();
    h.state_mut().shell.about_open = true;
    h.run_steps(3);
    let drawn = pictures_drawn(&h);
    for label in ["Norse ParaCAD wordmark", "Tux of Valhalla logo"] {
        let at = h.get_by_label(label).rect();
        let hit = drawn
            .iter()
            .find(|(r, _)| (r.min - at.min).length() < 1.0 && (r.max - at.max).length() < 1.0);
        let (_, tint) = hit.unwrap_or_else(|| panic!("{label} is not painted: {drawn:?}"));
        assert_eq!(*tint, egui::Color32::WHITE, "{label} is tinted");
    }
}

#[test]
fn the_about_window_closes_with_its_x() {
    let mut h = window();
    h.state_mut().shell.about_open = true;
    h.run_steps(3);
    h.get_by_label("Authors: Tux of Valhalla");
    h.state_mut().shell.about_open = false;
    h.run_steps(3);
    assert!(h.query_by_label("Authors: Tux of Valhalla").is_none());
}

#[test]
fn the_start_screen_carries_the_wordmark_where_the_name_was() {
    let mut h = window();
    // the Home tab is the start screen: it names the product with the wordmark
    let tab = h
        .get_all_by_label("Home")
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    h.hover_at(tab.center());
    h.step();
    h.drag_at(tab.center());
    h.step();
    h.drop_at(tab.center());
    h.run_steps(3);
    let mark = h.get_by_label("Norse ParaCAD").rect();
    // in the panel on the left, over the version
    let version = h.get_by_label_contains("Version ").rect();
    assert!(mark.max.y <= version.min.y + 1.0, "{mark:?} {version:?}");
    assert!(mark.width() > 100.0 && mark.width() <= 169.0, "{mark:?}");
    assert!(
        (mark.width() / mark.height() - sf_gui::brand::WORDMARK_ASPECT).abs() < 0.05,
        "{mark:?}"
    );
    assert!(mark.min.x < 40.0, "{mark:?}");
}

/// The About window and the Home page show the wordmark drawn for the theme: the picture for a
/// light ground in the light theme and the one for a dark ground in the dark theme.
#[test]
fn the_wordmark_is_the_one_for_the_theme() {
    for dark in [false, true] {
        let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
        let mut shell = Shell::new(vec![d]);
        shell.dark = dark;
        shell.about_open = true;
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
        h.run_steps(3);
        let at = h.get_by_label("Norse ParaCAD wordmark").rect();
        let (name, _) = sf_gui::brand::wordmark_png(dark);
        let ctx = h.ctx.clone();
        let tex = sf_gui::brand::texture(&ctx, name, sf_gui::brand::wordmark_png(dark).1)
            .expect("the picture loads");
        let drawn = h
            .output()
            .shapes
            .iter()
            .any(|c| uses_texture_at(&c.shape, tex.id(), at));
        assert!(
            drawn,
            "dark {dark}: the wordmark for the theme is not painted there"
        );
    }
}

fn uses_texture_at(s: &egui::Shape, id: egui::TextureId, at: egui::Rect) -> bool {
    match s {
        egui::Shape::Vec(v) => v.iter().any(|s| uses_texture_at(s, id, at)),
        egui::Shape::Rect(r) => {
            r.fill_texture_id() == id
                && (r.rect.min - at.min).length() < 1.0
                && (r.rect.max - at.max).length() < 1.0
        }
        egui::Shape::Mesh(m) => {
            let b = m.calc_bounds();
            m.texture_id == id && (b.min - at.min).length() < 1.0 && (b.max - at.max).length() < 1.0
        }
        _ => false,
    }
}

/// Real-window run 5: at 1280x720 the About window, centred under the ribbon, ran over the
/// status line (its room went down to the window's bottom edge). It stays above the status bar.
#[test]
fn the_about_window_stays_above_the_status_bar_at_1280_by_720() {
    for scale in [1.0_f32, 1.25] {
        let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
        let mut shell = Shell::new(vec![d]);
        shell.ui_scale = scale;
        let mut h = Harness::builder()
            .with_size(egui::vec2(1280.0, 720.0))
            .with_step_dt(0.05)
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
        h.run_steps(5);
        h.state_mut().shell.about_open = true;
        h.run_steps(8);
        let win = h
            .ctx
            .memory(|m| {
                m.layer_ids()
                    .filter(|l| l.order == egui::Order::Middle)
                    .filter_map(|l| m.area_rect(l.id))
                    .reduce(|a, b| a.union(b))
            })
            .expect("the About window");
        let middle = h.state().shell.central;
        assert!(
            win.bottom() <= middle.bottom() + 0.5,
            "at {scale}: the window {win:?} runs under the status bar (the middle ends at {})",
            middle.bottom()
        );
        assert!(
            win.top() >= h.state().shell.ribbon_rect.bottom() - 0.5,
            "at {scale}: the window {win:?} lies over the ribbon"
        );
    }
}
