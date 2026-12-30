//! Icons as textures at the size the screen needs: a drawing made for this many pixels, kept.
//! The house set (`sf_icons::house`, through [`crate::icon_tex`]) comes first; a name it has no
//! icon for keeps its old drawing (`sf_icons::set`).

use std::collections::HashMap;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};
use sf_icons::house::Strength;
use sf_icons::{Palette, render, set};

pub use crate::icon_tex::State;
use crate::icon_tex::{IconTextures, Look as HouseLook, Tint};
use crate::theme::{Look as ThemeLook, Tokens};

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

/// Where an icon is shown: decides its house look ([`look_for`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A large ribbon button.
    Large,
    /// A small ribbon button.
    Small,
    /// The quick-access bar.
    Quick,
    /// A document tab.
    Tab,
    /// A row of the model tree.
    Tree,
    /// The Print tools bar and its card.
    Tool,
    /// A start-screen tile.
    Home,
}

/// Which picture was painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawn {
    /// The house icon (`sf_icons::house`), tinted with the theme's tokens.
    House,
    /// The old drawing (`sf_icons::set`), for a name without a house icon yet.
    Old,
}

/// The colours of the house icons in a look and mode: the ink is the text colour, the pointer's
/// the strong text, the accented parts the accent, a disabled icon the disabled text; the
/// secondary strength is the house one for a dark or a light ground.
pub fn tint(t: &Tokens) -> Tint {
    Tint {
        ink: t.text,
        hovered: t.text_strong,
        highlight: t.accent,
        disabled: t.text_disabled,
        strength: if t.dark() {
            Strength::DARK
        } else {
            Strength::LIGHT
        },
    }
}

/// The house look of an icon in a place: the accent look (the subject of the command in the
/// accent) on the large ribbon buttons and the start screen (`STYLE.md`, styles); elsewhere the
/// outlines in Frost and the duotone (bodies filled in the accent, see-through, under the outlines)
/// in Navy, whose proposal has duotone icons with an orange fill, and in Rose, whose icons get a
/// light pink body that way (in the outlines alone the pack would be pink only in the marks).
pub fn look_for(t: &Tokens, place: Place) -> HouseLook {
    match place {
        Place::Large | Place::Home => HouseLook::Accent,
        _ => match t.look {
            ThemeLook::Navy | ThemeLook::Rose => HouseLook::Duo,
            ThemeLook::Frost => HouseLook::Mono,
        },
    }
}

#[derive(Default)]
pub struct Icons {
    cache: HashMap<(String, u32, bool, bool), TextureHandle>,
    house: IconTextures,
}

impl Icons {
    /// The texture of an old drawing `size` points on a side, drawn for the pixels it will cover.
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

    /// Paint an icon into a rectangle: the house icon of the name when there is one, tinted with
    /// the theme's tokens for its state and given the look of its place; else the old drawing
    /// (dimmed when disabled). The rectangle is first moved and sized to whole physical pixels
    /// (`snap_to_pixels`): an icon is a texture drawn for exactly that many pixels, and on a half
    /// pixel (a centred icon in an odd-sized button, a scale of 125 %) every texel would be
    /// blended with its neighbour and the picture would be soft.
    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        name: &str,
        rect: egui::Rect,
        place: Place,
        state: State,
    ) -> Drawn {
        let rect = snap_to_pixels(ui.ctx().pixels_per_point(), rect);
        let t = crate::theme::tokens_of(ui);
        if self
            .house
            .paint(ui, name, rect, look_for(&t, place), state, &tint(&t))
        {
            return Drawn::House;
        }
        let light = !ui.visuals().dark_mode;
        let (id, _) = self.image(
            ui.ctx(),
            name,
            rect.width(),
            light,
            state == State::Disabled,
        );
        ui.painter().image(
            id,
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        Drawn::Old
    }
}

/// The state of a control from its response: disabled, the active master when it is selected
/// (a toggled command, the current tool), hovered under the pointer, else at rest.
pub fn state_of(enabled: bool, selected: bool, hovered: bool) -> State {
    if !enabled {
        State::Disabled
    } else if selected {
        State::Active
    } else if hovered {
        State::Hovered
    } else {
        State::Normal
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
