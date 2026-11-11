//! Measuring legibility: the WCAG 2.x contrast ratio between two colours, with the alpha of the
//! front colour blended over the ground it sits on (egui's weak and disabled text are
//! see-through). Used by `tests/ui_crisp.rs`; the numbers are written up in `docs/UI-CRISP.md`.

use eframe::egui::Color32;

fn channel(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Relative luminance of an opaque colour (WCAG 2.x).
pub fn luminance(c: Color32) -> f64 {
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// The colour as it looks when `front` (maybe see-through) is drawn over the opaque `ground`.
/// egui blends in gamma space on the screen, and so does this.
pub fn over(front: Color32, ground: Color32) -> Color32 {
    let a = f64::from(front.a()) / 255.0;
    // Color32 stores premultiplied colour: the stored channels already carry the alpha
    let mix = |f: u8, g: u8| {
        (f64::from(f) + f64::from(g) * (1.0 - a))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        mix(front.r(), ground.r()),
        mix(front.g(), ground.g()),
        mix(front.b(), ground.b()),
    )
}

/// The WCAG contrast ratio, 1.0 (none) to 21.0 (black on white), of `front` drawn over `ground`.
pub fn contrast(front: Color32, ground: Color32) -> f64 {
    let a = luminance(over(front, ground));
    let b = luminance(ground);
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}
