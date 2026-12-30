//! The house icons (`sf_icons::house`) as egui textures: one white picture per (icon, style,
//! physical pixels, strength), tinted when it is painted, so the normal, hovered, disabled, light
//! and dark looks share one texture.
//!
//! A picture is drawn for exactly the physical pixels it covers (the 16 grid master at 18 pixels
//! or fewer, the 24 grid above) and placed on whole pixels ([`crate::icons::snap_to_pixels`]),
//! so at 100, 125, 150 and 200 % one texel lands on one pixel. Names without a house icon are not
//! painted here ([`IconTextures::paint`] answers `false`): the caller then paints the old drawing
//! with [`crate::icons::Icons`], so the call sites can move to the house set group by group.
//!
//! The colours come from the caller ([`Tint`]): the theme supplies its tokens; [`Tint::fallback`]
//! holds the values of the icon study for a dark and a light window until it does.

use std::collections::HashMap;

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureId, TextureOptions};
use sf_icons::house::{self, Strength, Style};

/// The state of the control an icon sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Normal,
    /// The pointer is over the control.
    Hovered,
    /// The current tool or a toggled command: the active master (bodies solid).
    Active,
    /// The control does nothing now.
    Disabled,
}

/// Which of the house looks is drawn (the theme's icon style token).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Look {
    /// Outlines, secondary parts weaker.
    #[default]
    Mono,
    /// The outlines in the ink over the bodies in the highlight, see-through ([`DUO_FILL`]).
    Duo,
    /// The subject of the command in the highlight colour, the rest in the ink.
    Accent,
}

/// The colours and strengths an icon is painted with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    /// The ink of an icon at rest and of an active one.
    pub ink: Color32,
    /// The ink under the pointer.
    pub hovered: Color32,
    /// The accented parts of the accent look.
    pub highlight: Color32,
    /// A disabled icon, all of it (already see-through).
    pub disabled: Color32,
    /// The strength of the secondary and faint parts for this theme.
    pub strength: Strength,
}

impl Tint {
    /// The values of the icon study (`crates/sf-icons/house/STYLE.md`, contrast): the old set's
    /// line silver on dark and slate on light, the program's highlight blue, disabled at 45 %.
    pub fn fallback(dark: bool) -> Tint {
        let rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        if dark {
            let l = sf_icons::tone::LINE;
            Tint {
                ink: Color32::from_rgb(l[0], l[1], l[2]),
                hovered: Color32::from_rgb(0xf4, 0xf7, 0xfa),
                highlight: rgb(sf_icons::HIGHLIGHT_DARK),
                disabled: Color32::from_rgba_unmultiplied(0x9a, 0x9a, 0x9a, 115),
                strength: Strength::DARK,
            }
        } else {
            Tint {
                ink: Color32::from_rgb(0x2c, 0x38, 0x47),
                hovered: Color32::from_rgb(0x14, 0x1c, 0x26),
                highlight: rgb(sf_icons::HIGHLIGHT),
                disabled: Color32::from_rgba_unmultiplied(0x6a, 0x6a, 0x6a, 115),
                strength: Strength::LIGHT,
            }
        }
    }

    /// The colour of the ink in a state.
    pub fn colour(&self, state: State) -> Color32 {
        match state {
            State::Normal | State::Active => self.ink,
            State::Hovered => self.hovered,
            State::Disabled => self.disabled,
        }
    }
}

/// How strong the highlight fills the bodies of a duotone icon (under its ink).
pub const DUO_FILL: f32 = 0.4;

/// How many textures are kept before the least recently used ones go (a change of scale makes
/// new sizes; a ribbon tab and the tree show well under 200).
pub const TEXTURE_LIMIT: usize = 512;

type Key = (&'static str, Style, u32, (u16, u16));

fn strength_key(s: Strength) -> (u16, u16) {
    let k = |v: f32| (v.clamp(0.0, 1.0) * 1000.0).round() as u16;
    (k(s.secondary), k(s.faint))
}

/// The textures of the house icons, kept per (id, style, physical pixels, strength).
#[derive(Default)]
pub struct IconTextures {
    cache: HashMap<Key, (TextureHandle, u64)>,
    clock: u64,
}

impl IconTextures {
    /// How many textures are kept.
    pub fn len(&self) -> usize {
        self.cache.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    /// The texture of house icon `id` (a house id, not an alias) drawn for `px` physical pixels,
    /// made on first use. `None` when there is no such house icon.
    pub fn texture(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        style: Style,
        px: u32,
        strength: Strength,
    ) -> Option<TextureId> {
        let info = house::info(id)?;
        let px = px.max(1);
        let key = (info.id, style, px, strength_key(strength));
        self.clock += 1;
        if let Some((handle, used)) = self.cache.get_mut(&key) {
            *used = self.clock;
            return Some(handle.id());
        }
        let mask = house::mask(info.id, style, px, strength)?;
        let image = ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &mask.rgba);
        let handle = ctx.load_texture(
            format!("house-{}-{style:?}-{px}", info.id),
            image,
            TextureOptions::LINEAR,
        );
        if self.cache.len() >= TEXTURE_LIMIT {
            // the oldest quarter goes: their textures are freed when the handles drop
            let mut ages: Vec<u64> = self.cache.values().map(|(_, u)| *u).collect();
            ages.sort_unstable();
            let cut = ages[ages.len() / 4];
            self.cache.retain(|_, (_, u)| *u > cut);
        }
        let id = handle.id();
        self.cache.insert(key, (handle, self.clock));
        Some(id)
    }

    /// Paint the house icon of one of the program's icon names (an alias such as `c3d_mate`, or a
    /// house id) into `rect`, moved to whole physical pixels first. Answers `false`, painting
    /// nothing, when the name has no house icon: the caller paints the old drawing then.
    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        name: &str,
        rect: egui::Rect,
        look: Look,
        state: State,
        tint: &Tint,
    ) -> bool {
        let Some(id) = house::house_id(name) else {
            return false;
        };
        let ppp = ui.ctx().pixels_per_point();
        let rect = crate::icons::snap_to_pixels(ppp, rect);
        let px = (rect.width() * ppp).round() as u32;
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        let colour = tint.colour(state);
        let accent = look == Look::Accent
            && state != State::Active
            && house::has_mark(id, house::Grid::for_pixels(px));
        let base = match (state, look) {
            (State::Active, _) => Style::Active,
            (_, Look::Duo) => Style::Duo,
            _ if accent => Style::AccentBase,
            _ => Style::Mono,
        };
        let Some(tex) = self.texture(ui.ctx(), id, base, px, tint.strength) else {
            return false;
        };
        // the duotone's second tone: the bodies (the active master's solid shapes) in the
        // highlight, see-through, under the ink. The files' 22 % fill is in the ink only, and at
        // 16 or 17 points it cannot be told from the outlines (run 4: Navy's small icons looked
        // like Frost's); proposal C has duotone icons with an orange fill.
        if look == Look::Duo
            && matches!(state, State::Normal | State::Hovered)
            && let Some(fill) = self.texture(ui.ctx(), id, Style::Active, px, tint.strength)
        {
            ui.painter()
                .image(fill, rect, uv, tint.highlight.gamma_multiply(DUO_FILL));
        }
        ui.painter().image(tex, rect, uv, colour);
        if accent {
            let mark = if state == State::Disabled {
                tint.disabled
            } else {
                tint.highlight
            };
            if let Some(tex) = self.texture(ui.ctx(), id, Style::AccentMark, px, tint.strength) {
                ui.painter().image(tex, rect, uv, mark);
            }
        }
        true
    }
}
