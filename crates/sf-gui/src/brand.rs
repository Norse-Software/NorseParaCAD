//! The product's pictures: the Norse ParaCAD wordmark (one for a light and one for a dark
//! ground) and the Tux of Valhalla logo, as egui textures.

use eframe::egui;

/// The logo of the makers, 512 x 512 (`assets/brand/tux-of-valhalla.png`, made from the
/// `.webp` that is kept beside it).
pub const LOGO_PNG: &[u8] = include_bytes!("../../../assets/brand/tux-of-valhalla.png");

/// The wordmark for a light ground, 1200 x 158 ("Norse" in navy, "Para" in dark orange, "CAD" in
/// light orange; `assets/brand/norseparacad-wordmark.svg` is what it is drawn from, by
/// `tools/make-brand.py`, see `docs/BRAND.md`).
pub const WORDMARK_PNG: &[u8] = include_bytes!("../../../assets/brand/norseparacad-wordmark.png");

/// The wordmark for a dark ground, 1200 x 158 ("Norse" in cream, the oranges lighter;
/// `assets/brand/norseparacad-wordmark-dark.svg`).
pub const WORDMARK_DARK_PNG: &[u8] =
    include_bytes!("../../../assets/brand/norseparacad-wordmark-dark.png");

/// The size of both wordmark pictures, in pixels.
pub const WORDMARK_SIZE: [u32; 2] = [1200, 158];

/// The wordmark's width over its height.
pub const WORDMARK_ASPECT: f32 = WORDMARK_SIZE[0] as f32 / WORDMARK_SIZE[1] as f32;

/// The wordmark picture for the theme, and the name its texture is kept under.
pub fn wordmark_png(dark: bool) -> (&'static str, &'static [u8]) {
    if dark {
        ("wordmark-dark", WORDMARK_DARK_PNG)
    } else {
        ("wordmark", WORDMARK_PNG)
    }
}

/// The wordmark for the theme of `ui`, `width` wide, named `label` for a screen reader.
pub fn wordmark(ui: &mut egui::Ui, width: f32, label: &str) -> Option<egui::Rect> {
    let (name, png) = wordmark_png(ui.visuals().dark_mode);
    picture_tinted(ui, name, png, width, label, egui::Color32::WHITE)
}

/// A texture of a picture kept in the program, made once per context under `name`.
pub fn texture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("brand-texture", name));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let t = eframe::icon_data::from_png_bytes(png).ok().map(|icon| {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Draw `png` as wide as `width` and as high as its own proportions say, with `label` as the
/// name a screen reader (and a test) finds it by.
pub fn picture(ui: &mut egui::Ui, name: &str, png: &[u8], width: f32, label: &str) {
    picture_tinted(ui, name, png, width, label, egui::Color32::WHITE);
}

/// Like `picture`, multiplied by `tint`; returns the rectangle it was drawn in.
pub fn picture_tinted(
    ui: &mut egui::Ui,
    name: &str,
    png: &[u8],
    width: f32,
    label: &str,
    tint: egui::Color32,
) -> Option<egui::Rect> {
    let t = texture(ui.ctx(), name, png)?;
    let [w, h] = t.size();
    let size = egui::vec2(width, width * h as f32 / w as f32);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    // a picture scaled down from a large texture is smoothest when its corner is on a whole pixel
    let ppp = ui.ctx().pixels_per_point();
    let at = egui::pos2(
        (rect.min.x * ppp).round() / ppp,
        (rect.min.y * ppp).round() / ppp,
    );
    ui.painter().image(
        t.id(),
        egui::Rect::from_min_size(at, rect.size()),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        tint,
    );
    let label = label.to_owned();
    response.widget_info(move || {
        egui::WidgetInfo::labeled(egui::WidgetType::Image, true, label.clone())
    });
    Some(rect)
}

/// The height of the small wordmark in the quick-access bar, in points.
pub const WORDMARK_BAR_HEIGHT: f32 = 16.0;

/// The width of the small wordmark in the quick-access bar (in the proportions of the picture).
pub const WORDMARK_BAR_WIDTH: f32 = WORDMARK_BAR_HEIGHT * WORDMARK_ASPECT;

/// The three colours of the wordmark for the theme: "Norse", "Para" and "CAD" (the values of
/// `docs/BRAND.md`, as drawn in the two pictures). Each has at least 3:1 against the panel.
pub fn wordmark_colours(dark: bool) -> [egui::Color32; 3] {
    let c = egui::Color32::from_rgb;
    if dark {
        [
            c(0xf2, 0xef, 0xe6),
            c(0xd2, 0x69, 0x1e),
            c(0xff, 0xb0, 0x66),
        ]
    } else {
        [
            c(0x14, 0x21, 0x3d),
            c(0xc2, 0x57, 0x0c),
            c(0xd4, 0x70, 0x0f),
        ]
    }
}

/// The name the small wordmark in the bar has for a screen reader (the Home page's is the
/// product's name alone, and a name that is found once stays found once).
pub const WORDMARK_BAR_LABEL: &str = "Norse ParaCAD, quick-access bar";

/// The small wordmark for a bar: `WORDMARK_BAR_HEIGHT` high, in the picture for the theme.
pub fn wordmark_small(ui: &mut egui::Ui) -> Option<egui::Rect> {
    wordmark(ui, WORDMARK_BAR_WIDTH, WORDMARK_BAR_LABEL)
}
