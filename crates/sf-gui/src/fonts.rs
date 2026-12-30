//! The fonts of the window.
//!
//! The text is Noto Sans Regular (SIL Open Font License 1.1, `assets/fonts/NotoSans-Regular.ttf`,
//! 0.6 MB, compiled into the program, so every machine and every test draws the same letters).
//! Before this the text was egui's own default, Ubuntu-Light, a thin weight: its stems rarely fill a
//! whole pixel. egui 0.36 hints glyphs (with the font's own instructions, or its auto-hinter), and
//! Noto Sans Regular carries `ttfautohint` instructions and a heavier stem. At 13.5 points and 100 %
//! `tests/ui_sharpness.rs` measures the share of inked pixels that are fully inked as 0.24 before
//! and 0.33 after, and the average strength of an inked pixel as 0.62 and 0.63; the steepness of the
//! edges is about 0.03 lower (a heavier stem is less often exactly on a pixel). The numbers, and the
//! fonts tried, are in `docs/UI-CRISP.md`. egui's `subpixel_binning` (glyphs at fractional offsets,
//! which blurs) is off at whole scales and on otherwise: see `wants_subpixel_binning`.
//!
//! egui's fonts lack the geometric symbols the ribbon's icons and a few labels use, so DejaVu Sans
//! (a free font that may be shipped; the AppImage carries it in `usr/share/fonts`) stays as the
//! fallback behind the others when it can be found, as before.
//!
//! Titles and captions (`theme::text`) are set in Noto Sans Medium (the same project, version and
//! licence, `assets/fonts/NotoSans-Medium-subset.ttf`, 0.13 MB): cut down to the Latin letters,
//! punctuation, arrows and mathematical signs with `pyftsubset` (hinting kept), since those are
//! the only texts that use it; any other letter falls back to Noto Sans Regular, which comes next
//! in its family. Two families are registered, [`MEDIUM`] and [`SEMIBOLD`]; Noto Sans SemiBold is
//! not bundled yet, so the semibold family is drawn with Medium until the file is added (one line
//! below).

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// Noto Sans Regular 2.015, unmodified.
pub const NOTO_SANS: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");

/// Noto Sans Medium 2.015, cut down to Latin and signs (see above).
pub const NOTO_SANS_MEDIUM: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSans-Medium-subset.ttf");

/// The family name of the medium weight (`FontFamily::Name`): dialog titles.
pub const MEDIUM: &str = "medium";
/// The family name of the semibold weight: section titles and captions.
pub const SEMIBOLD: &str = "semibold";

/// The font definitions of the program: Noto Sans first for the proportional text, egui's own
/// fonts after it, then DejaVu Sans (read from `$APPDIR/usr/share/fonts` or the system) for the
/// symbols.
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "noto-sans".into(),
        std::sync::Arc::new(FontData::from_static(NOTO_SANS)),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "noto-sans".into());
    let bundled = std::env::var_os("APPDIR")
        .map(|d| std::path::Path::new(&d).join("usr/share/fonts/DejaVuSans.ttf"));
    for path in bundled
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .chain([
            "/usr/share/fonts/TTF/DejaVuSans.ttf".to_owned(),
            "/usr/share/fonts/dejavu/DejaVuSans.ttf".to_owned(),
        ])
    {
        if let Ok(bytes) = std::fs::read(&path) {
            fonts.font_data.insert(
                "dejavu".into(),
                std::sync::Arc::new(FontData::from_owned(bytes)),
            );
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .push("dejavu".into());
            }
            break;
        }
    }
    // the weights: their own font first, then everything the proportional family falls back to
    fonts.font_data.insert(
        "noto-sans-medium".into(),
        std::sync::Arc::new(FontData::from_static(NOTO_SANS_MEDIUM)),
    );
    let mut chain = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    chain.insert(0, "noto-sans-medium".into());
    for name in [MEDIUM, SEMIBOLD] {
        fonts
            .families
            .insert(FontFamily::Name(name.into()), chain.clone());
    }
    fonts
}

fn marker() -> egui::Id {
    egui::Id::new("norseparacad-fonts-installed")
}

/// Give the context the program's fonts.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions());
    ctx.data_mut(|d| d.insert_temp(marker(), true));
}

/// `install`, unless it has been done for this context (the window does it when it is made; a
/// test that draws the program without a window gets the same fonts on its first frame).
pub fn install_once(ctx: &egui::Context) {
    if ctx.data(|d| d.get_temp::<bool>(marker())).is_none() {
        install(ctx);
    }
}

/// Whether glyphs are to be drawn at fractional offsets (egui's `subpixel_binning`) at this scale:
/// only when pixels per point is not a whole number.
pub fn wants_subpixel_binning(pixels_per_point: f32) -> bool {
    (pixels_per_point - pixels_per_point.round()).abs() > 1e-3
}
