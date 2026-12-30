//! The hard-coded colours of the window before the tokens, and the role each stands for: a guide
//! for replacing them (phase 4 of `docs/design-study/PHASES.md`). `Color32::from_rgb(220, 70,
//! 60)` in an error line becomes `theme::tokens(ctx).danger`, and so on. The table lists the
//! literals as they were counted in November 2026 (about 227 in 56 files), the most used first;
//! a colour that is the picture's own (the colour of a filament, a body, a texture) is not a
//! token and stays.
//!
//! Two rules decide where the table cannot: an orange that says "careful" becomes the yellow
//! `warning` (never the accent), and an orange or a blue that says "this one is chosen" becomes
//! the `accent` (or `selected` as a fill).

use eframe::egui::Color32;

use super::{Role, Tokens};

/// One old colour and what it is for.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub rgb: [u8; 3],
    pub role: Role,
    /// Where it was used, so a replacement can be checked.
    pub note: &'static str,
}

const fn e(r: u8, g: u8, b: u8, role: Role, note: &'static str) -> Entry {
    Entry {
        rgb: [r, g, b],
        role,
        note,
    }
}

/// The old colours, the most used first.
pub const TABLE: &[Entry] = &[
    e(
        220,
        80,
        70,
        Role::Danger,
        "error lines in dialogs and status (25 uses)",
    ),
    e(
        220,
        70,
        60,
        Role::Danger,
        "error notes, failed checks (24 uses)",
    ),
    e(
        235,
        140,
        60,
        Role::Warning,
        "warnings in the Print sidebar and catalogue: orange becomes yellow",
    ),
    e(220, 140, 40, Role::Warning, "script and rule warnings"),
    e(60, 170, 90, Role::Success, "passed checks, Ready"),
    e(40, 100, 200, Role::Info, "notes and links in light windows"),
    e(255, 170, 40, Role::Warning, "warnings on dark grounds"),
    e(
        255,
        150,
        40,
        Role::Warning,
        "degrees of freedom, unverified data",
    ),
    e(220, 170, 60, Role::Warning, "soft warnings"),
    e(200, 140, 30, Role::Warning, "warnings on light grounds"),
    e(
        120,
        200,
        120,
        Role::Success,
        "passed checks on dark grounds",
    ),
    e(70, 170, 90, Role::Success, "ok badges"),
    e(70, 150, 240, Role::Info, "info marks"),
    e(
        60,
        140,
        240,
        Role::Accent,
        "the chosen tool or slot (blue selection)",
    ),
    e(40, 130, 220, Role::Info, "links in cards"),
    e(
        40,
        110,
        230,
        Role::Accent,
        "a selected row's mark (blue selection)",
    ),
    e(
        36,
        40,
        46,
        Role::Text,
        "light theme text (old `app::visuals`)",
    ),
    e(
        214,
        219,
        226,
        Role::Text,
        "dark theme text (old `app::visuals`)",
    ),
    e(
        31,
        110,
        58,
        Role::Success,
        "the green Export 3MF button: the one primary becomes the accent",
    ),
    e(255, 210, 90, Role::Warning, "warning icons"),
    e(
        240,
        140,
        20,
        Role::Warning,
        "warning badges: orange becomes yellow",
    ),
    e(230, 160, 60, Role::Warning, "warning text"),
    e(220, 160, 40, Role::Warning, "warning text"),
    e(20, 105, 40, Role::Success, "success on light grounds"),
    e(170, 40, 40, Role::Danger, "errors on light grounds"),
    e(90, 190, 120, Role::Success, "success"),
    e(90, 180, 100, Role::Success, "success"),
    e(70, 190, 90, Role::Success, "success"),
    e(40, 190, 90, Role::Success, "success"),
    e(90, 160, 255, Role::Info, "info on dark grounds"),
    e(80, 140, 240, Role::Info, "info"),
    e(30, 70, 170, Role::Info, "info on light grounds"),
    e(40, 70, 130, Role::Selected, "a selected card's fill (dark)"),
    e(
        46,
        66,
        92,
        Role::Selected,
        "the old dark selection fill (`app::visuals`)",
    ),
    e(
        196,
        218,
        246,
        Role::Selected,
        "the old light selection fill (`app::visuals`)",
    ),
    e(
        58,
        64,
        74,
        Role::Hover,
        "the old dark hover fill (`app::visuals`)",
    ),
    e(
        76,
        96,
        124,
        Role::Pressed,
        "the old dark pressed fill (`app::visuals`)",
    ),
    e(
        31,
        33,
        38,
        Role::Surface,
        "the old dark panel (`app::visuals`)",
    ),
    e(
        22,
        24,
        28,
        Role::Well,
        "the old dark field ground (`app::visuals`)",
    ),
    e(
        88,
        95,
        106,
        Role::TextMuted,
        "the old light weak text (`app::visuals`)",
    ),
    e(
        166,
        174,
        186,
        Role::TextMuted,
        "the old dark weak text (`app::visuals`)",
    ),
    e(
        110,
        175,
        255,
        Role::Info,
        "the old dark link colour (`app::visuals`)",
    ),
    e(
        0,
        85,
        170,
        Role::Info,
        "the old light link colour (`app::visuals`)",
    ),
    e(
        255,
        189,
        96,
        Role::Warning,
        "the old dark warning colour (orange; `app::visuals`)",
    ),
    e(
        140,
        78,
        0,
        Role::Warning,
        "the old light warning colour (`app::visuals`)",
    ),
    e(
        255,
        112,
        100,
        Role::Danger,
        "the old dark error colour (`app::visuals`)",
    ),
    e(
        190,
        30,
        30,
        Role::Danger,
        "the old light error colour (`app::visuals`)",
    ),
    e(52, 56, 62, Role::Raised, "cards on dark panels"),
    e(30, 32, 36, Role::Well, "plates and wells (dark)"),
    e(28, 30, 34, Role::Well, "plates and wells (dark)"),
    e(
        25,
        25,
        30,
        Role::Base,
        "the ground of the drawing sheet's surround (dark)",
    ),
    e(250, 250, 248, Role::Raised, "cards on light panels"),
    e(245, 245, 245, Role::Raised, "cards on light panels"),
    e(255, 255, 255, Role::Raised, "white cards (light)"),
    e(255, 214, 80, Role::Warning, "warning marks"),
    e(240, 200, 60, Role::Warning, "warning marks"),
    e(
        79,
        79,
        82,
        Role::ViewBg,
        "the old dark 3D view ground (`shell::background`)",
    ),
    e(
        222,
        228,
        238,
        Role::ViewBg,
        "the old light 3D view ground (`shell::background`)",
    ),
];

/// Grey literals (`Color32::from_gray`): by lightness, the role they stood for.
pub const GREYS: &[(u8, Role, &str)] = &[
    (
        38,
        Role::Raised,
        "the cutting sheet's surround (dark, camui)",
    ),
    (
        50,
        Role::Raised,
        "the drawing sheet's surround (dark, drawingui)",
    ),
    (90, Role::TextDisabled, "greyed marks"),
    (140, Role::BorderStrong, "outlines"),
    (
        215,
        Role::Raised,
        "the drawing sheet's surround (light, drawingui)",
    ),
    (
        225,
        Role::Raised,
        "the cutting sheet's surround (light, camui)",
    ),
];

/// The role an old colour stood for, if it is in the table.
pub fn role_of(c: Color32) -> Option<Role> {
    let rgb = [c.r(), c.g(), c.b()];
    TABLE
        .iter()
        .find(|e| e.rgb == rgb)
        .map(|e| e.role)
        .or_else(|| {
            (c.r() == c.g() && c.g() == c.b())
                .then(|| GREYS.iter().find(|g| g.0 == c.r()).map(|g| g.1))
                .flatten()
        })
}

/// What an old colour becomes in a look: its role's token, or the colour itself when it is not
/// in the table.
pub fn replace(c: Color32, t: &Tokens) -> Color32 {
    role_of(c).map_or(c, |r| t.get(r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Look, Mode};

    #[test]
    fn every_old_colour_is_listed_once_and_maps_to_a_token() {
        let mut seen = std::collections::HashSet::new();
        for e in TABLE {
            assert!(seen.insert(e.rgb), "{:?} listed twice", e.rgb);
        }
        let t = Tokens::of(Look::Frost, Mode::Dark);
        assert_eq!(replace(Color32::from_rgb(220, 70, 60), &t), t.danger);
        assert_eq!(replace(Color32::from_rgb(235, 140, 60), &t), t.warning);
        assert_eq!(replace(Color32::from_gray(140), &t), t.border_strong);
        // a colour not in the table stays (a filament's own colour)
        let own = Color32::from_rgb(1, 2, 3);
        assert_eq!(replace(own, &t), own);
    }
}
