#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sharpness measured on a picture: the ribbon and a block of text are drawn on the processor
//! (`crisp_common::CpuRenderer`, the triangles egui makes filled pixel by pixel) and the edges in
//! the picture are measured (`crisp_common::sharpness`). The numbers before and after the work of
//! 26 Oct 2026 are in `docs/UI-CRISP.md`; here a floor holds them.
mod crisp_common;

use crisp_common::{CpuRenderer, sharpness};
use eframe::egui;
use egui_kittest::Harness;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;

/// The top of the window, 140 points: the quick-access bar, the tabs and the ribbon.
fn ribbon_picture(dark: bool, scale: f32) -> image::RgbaImage {
    let mut shell = Shell::new(vec![Doc::new("Doc1.sforge", Kind::Part, vec![], vec![])]);
    shell.dark = dark;
    shell.ui_scale = scale;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_step_dt(0.05)
        .renderer(CpuRenderer::default())
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(8);
    h.render().unwrap()
}

#[test]
fn the_ribbon_is_drawn_with_clean_edges_in_both_themes() {
    for (dark, floor_acuity, floor_solid) in [(true, 0.65, 0.18), (false, 0.61, 0.10)] {
        let v = sf_gui::app::visuals(dark);
        let img = ribbon_picture(dark, 1.0);
        let s = sharpness(&img, [0, 0, img.width(), 140], v.panel_fill, v.text_color());
        if let Some(dir) = std::env::var_os("SF_CRISP_PNG") {
            let name = format!("ribbon-{}.png", if dark { "dark" } else { "light" });
            img.save(std::path::Path::new(&dir).join(name)).unwrap();
        }
        println!(
            "RIBBON dark {dark}: acuity {:.3} solid {:.3}",
            s.acuity, s.solid
        );
        assert!(s.acuity >= floor_acuity, "acuity {:.3}", s.acuity);
        assert!(s.solid >= floor_solid, "solid {:.3}", s.solid);
    }
}

/// The fonts the program had before: egui's own (Ubuntu-Light first) with DejaVu Sans behind them
/// for the symbols, glyphs at fractional offsets.
fn old_fonts() -> egui::FontDefinitions {
    let mut f = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("/usr/share/fonts/TTF/DejaVuSans.ttf") {
        f.font_data.insert(
            "dejavu".into(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            f.families.entry(fam).or_default().push("dejavu".into());
        }
    }
    f
}

/// A block of text of the body size on the panel colour, in the way the program draws it
/// (`old`: the way it drew it before).
fn text_block(old: bool, ppp: f32) -> crisp_common::Sharpness {
    use sf_gui::icons::size;
    let v0 = sf_gui::app::visuals(true);
    let (ground, ink) = (v0.panel_fill, v0.text_color());
    let text = "Extrude Revolve Sweep Loft Hole Fillet Chamfer Shell Draft Mirror Pattern Sketch Dimension Constraint Assembly";
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 120.0))
        .with_pixels_per_point(ppp)
        .renderer(CpuRenderer::default())
        .build_ui(move |ui| {
            let mut v = sf_gui::app::visuals(true);
            v.text_options.subpixel_binning =
                old || sf_gui::fonts::wants_subpixel_binning(ui.ctx().pixels_per_point());
            ui.ctx().set_visuals(v);
            ui.painter().rect_filled(ui.max_rect(), 0.0, ground);
            ui.label(egui::RichText::new(text).size(size::TEXT).color(ink));
            ui.label(
                egui::RichText::new(text.to_lowercase())
                    .size(size::TEXT)
                    .color(ink),
            );
        });
    h.ctx.set_fonts(if old {
        old_fonts()
    } else {
        sf_gui::fonts::definitions()
    });
    h.run_steps(3);
    let img = h.render().unwrap();
    let rows = (70.0 * ppp) as u32;
    let s = sharpness(&img, [0, 0, img.width(), rows], ground, ink);
    println!(
        "TEXT old {old} ppp {ppp}: acuity {:.3} solid {:.3} strength {:.3}",
        s.acuity, s.solid, s.strength
    );
    s
}

#[test]
fn body_text_has_fuller_ink_than_it_had() {
    // at 100 %: the fonts of before against the fonts now, both at the body size
    let (old, new) = (text_block(true, 1.0), text_block(false, 1.0));
    assert!(
        new.solid >= old.solid + 0.05,
        "full-ink share {:.3} against {:.3} before",
        new.solid,
        old.solid
    );
    assert!(
        new.strength >= old.strength,
        "{:.3} {:.3}",
        new.strength,
        old.strength
    );
    // the edges are about as steep (a heavier stem is a little less often exactly on a pixel)
    assert!(
        new.acuity >= old.acuity - 0.06,
        "{:.3} {:.3}",
        new.acuity,
        old.acuity
    );
    // at 125 % the glyphs cannot all sit on whole pixels; the ink is still fuller than before
    let (old, new) = (text_block(true, 1.25), text_block(false, 1.25));
    assert!(
        new.solid >= old.solid,
        "{:.3} {:.3} at 125 %",
        new.solid,
        old.solid
    );
    assert!(
        new.strength >= old.strength - 0.01,
        "{:.3} {:.3}",
        new.strength,
        old.strength
    );
    assert!(
        new.acuity >= old.acuity - 0.06,
        "{:.3} {:.3}",
        new.acuity,
        old.acuity
    );
}

// ---------------------------------------------------------------- the measuring tools themselves

#[test]
fn the_processor_renderer_fills_a_see_through_rectangle_evenly_with_no_seam() {
    let ground = egui::Color32::from_rgb(40, 40, 40);
    let mut h = Harness::builder()
        .with_size(egui::vec2(64.0, 64.0))
        .renderer(CpuRenderer::default())
        .build_ui(move |ui| {
            ui.painter().rect_filled(ui.max_rect(), 0.0, ground);
            let r = egui::Rect::from_min_size(egui::pos2(8.0, 8.0), egui::vec2(32.0, 32.0));
            ui.painter()
                .rect_filled(r, 0.0, egui::Color32::from_white_alpha(128));
        });
    h.run_steps(2);
    let img = h.render().unwrap();
    // 128/255 white over 40: 128 + 40 * (1 - 128/255) = 148.1
    let inside: Vec<u8> = (8..40)
        .flat_map(|y| (8..40).map(move |x| (x, y)))
        .map(|(x, y)| img.get_pixel(x, y)[0])
        .collect();
    let (lo, hi) = (*inside.iter().min().unwrap(), *inside.iter().max().unwrap());
    assert!(
        lo >= 147 && hi <= 149,
        "inside the rectangle: {lo}..{hi}, a seam on the diagonal?"
    );
    assert_eq!(img.get_pixel(40, 20)[0], 40, "just right of it");
    assert_eq!(img.get_pixel(20, 40)[0], 40, "just below it");
}

#[test]
fn the_sharpness_measure_tells_a_clean_edge_from_a_soft_one() {
    let (ground, ink) = (egui::Color32::BLACK, egui::Color32::WHITE);
    let stripes = |soft: bool| {
        let mut img = image::RgbaImage::new(40, 8);
        for (x, _y, p) in img.enumerate_pixels_mut() {
            let on = (x / 4) % 2 == 0;
            let v = if soft {
                // every edge spread over two pixels
                let k = x % 4;
                match (on, k) {
                    (true, 0) | (false, 3) => 128,
                    (true, _) => 255,
                    (false, _) => 0,
                }
            } else if on {
                255
            } else {
                0
            };
            *p = image::Rgba([v, v, v, 255]);
        }
        sharpness(&img, [0, 0, 40, 8], ground, ink)
    };
    let (clean, soft) = (stripes(false), stripes(true));
    assert!((clean.acuity - 1.0).abs() < 1e-9, "{}", clean.acuity);
    assert!(soft.acuity < 0.9, "{}", soft.acuity);
    assert!(clean.solid > 0.99 && soft.solid < clean.solid);
}
