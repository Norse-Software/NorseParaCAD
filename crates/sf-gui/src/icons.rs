//! Icons as textures at the size the screen needs: a drawing made for this many pixels, kept.

use std::collections::HashMap;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use sf_icons::{Palette, render, set};

/// How big things are, in points at a scale of 100%. The icons and buttons are the old program's
/// own sizes in pixels (large icons of 26 in a button 68 high, small icons of 17 in a row 20 high,
/// quick-access icons of 16). The text is larger than the old program's 12, 11 and 10 (feedback asked
/// for a crisper, easier to read interface, 26 Oct 2026): 13.5 for text and buttons, 12 for ribbon
/// captions, 11 for group names. 13.5 and not 14 because Noto Sans (`fonts.rs`) at 13.5 points
/// measured the fullest ink at 100% (`tests/ui_sharpness.rs`).
/// Everything on the screen keeps these proportions when the interface is made bigger.
pub mod size {
    pub const TEXT: f32 = 13.5;
    pub const CAPTION: f32 = 12.0;
    pub const GROUP: f32 = 11.0;
    pub const BIG: f32 = 26.0;
    pub const SMALL: f32 = 17.0;
    pub const QUICK: f32 = 16.0;
    pub const TREE: f32 = 16.0;
    pub const LARGE_BUTTON_HEIGHT: f32 = 68.0;
    pub const SMALL_BUTTON_HEIGHT: f32 = 20.0;
    pub const TAB_STRIP: f32 = 27.0;
}

#[derive(Default)]
pub struct Icons {
    cache: HashMap<(String, u32, bool, bool), TextureHandle>,
}

impl Icons {
    /// The texture of an icon `size` points on a side, drawn for the pixels it will cover.
    pub fn image(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        size: f32,
        light: bool,
        dim: bool,
    ) -> (egui::TextureId, Vec2) {
        let px = ((size * ctx.pixels_per_point()).round() as u32).max(8);
        let key = (name.to_owned(), px, light, dim);
        let handle = self.cache.entry(key).or_insert_with(|| {
            let icon = set()
                .get(name)
                .or_else(|| set().get("box"))
                .expect("the set has a box");
            let mut palette = if light {
                Palette::light()
            } else {
                Palette::dark_screen()
            };
            if dim {
                palette = palette.dimmed();
            }
            let rgba = render(icon, px, &palette);
            let image = ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &rgba);
            ctx.load_texture(format!("icon-{name}-{px}"), image, TextureOptions::LINEAR)
        });
        (handle.id(), Vec2::splat(size))
    }

    /// Paint an icon into a rectangle. The rectangle is first moved and sized to whole physical
    /// pixels (`snap_to_pixels`): an icon is a texture drawn for exactly that many pixels, and on
    /// a half pixel (a centred icon in an odd-sized button, a scale of 125 %) every texel would
    /// be blended with its neighbour and the picture would be soft.
    pub fn paint(&mut self, ui: &egui::Ui, name: &str, rect: egui::Rect, dim: bool) {
        let rect = snap_to_pixels(ui.ctx().pixels_per_point(), rect);
        let light = !ui.visuals().dark_mode;
        let (id, _) = self.image(ui.ctx(), name, rect.width(), light, dim);
        ui.painter().image(
            id,
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }
}

/// The rectangle with its corner and its size rounded to whole physical pixels at this scale
/// (`round(x * ppp) / ppp`), never smaller than one pixel. egui rounds the position of text and
/// of rectangles on its own (`TessellationOptions::round_text_to_pixels` and
/// `round_rects_to_pixels`, both on by default in epaint 0.36), but an image is a mesh and is not
/// rounded: it lands where it is told.
pub fn snap_to_pixels(ppp: f32, rect: egui::Rect) -> egui::Rect {
    let snap = |v: f32| (v * ppp).round() / ppp;
    let min = egui::pos2(snap(rect.min.x), snap(rect.min.y));
    let size = egui::vec2(
        ((rect.width() * ppp).round() / ppp).max(1.0 / ppp),
        ((rect.height() * ppp).round() / ppp).max(1.0 / ppp),
    );
    egui::Rect::from_min_size(min, size)
}
