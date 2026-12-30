//! The parts every side panel is made of, so the Model tree, Properties, the Print sidebar,
//! Sculpt, Assembly, the cutting sheet and the drawing panel look alike in the Classic and the
//! Floating layout (wave 2): a title, section captions, rows (with [`super::paint::selectable_row`]),
//! the indent of a tree level or of the controls under a row, quiet notes and empty states.
//!
//! Sizes come from `space`, `size` and `text`, colours from the [`Tokens`](super::Tokens).

use eframe::egui::{self, Response, RichText, TextStyle, Ui};

use super::{space, styles, text};

/// The text in a named style of the theme, or at `fallback` points in a context the theme has
/// not dressed (a bare test).
fn styled(ui: &Ui, rich: RichText, name: &str, fallback: f32) -> RichText {
    let style = TextStyle::Name(name.into());
    if ui.style().text_styles.contains_key(&style) {
        rich.text_style(style)
    } else {
        rich.size(fallback)
    }
}

/// The indent of one tree level, and of the controls that belong to the row above them.
pub const INDENT: f32 = space::XL;

/// The room the open/close arrow of a tree row takes (a row without one keeps the same room, so
/// the icons and names of one level stand in one column).
pub const EXPANDER_W: f32 = space::XL + space::XS;

/// The panel's title ("Model: Part1"): the title size, strong, with a small gap under it.
pub fn title(ui: &mut Ui, words: impl Into<String>) -> Response {
    let rich = styled(
        ui,
        RichText::new(words.into()).strong(),
        styles::TITLE,
        text::TITLE,
    );
    let r = ui.label(rich);
    ui.add_space(space::XS);
    r
}

/// The caption over a group of rows ("Components", "Constraints"): the caption size, muted, with
/// the gap of a new group over it.
pub fn section(ui: &mut Ui, caption: &str) -> Response {
    let t = super::tokens_of(ui);
    ui.add_space(space::MD);
    let rich = RichText::new(caption).color(t.text_muted);
    let r = ui.label(styled(ui, rich, styles::CAPTION, text::CAPTION));
    ui.add_space(space::XS);
    r
}

/// A quiet line: what the panel shows, a hint or a short explanation (muted body text).
pub fn note(ui: &mut Ui, text: impl Into<String>) -> Response {
    let t = super::tokens_of(ui);
    ui.label(RichText::new(text.into()).color(t.text_muted))
}

/// What a group with nothing in it says ("None yet. Use Place to add a part."): muted, set in
/// from the rows' edge as a row's name is.
pub fn empty(ui: &mut Ui, text: impl Into<String>) -> Response {
    let t = super::tokens_of(ui);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(space::SM);
        ui.label(RichText::new(text.into()).color(t.text_muted))
    })
    .inner
}

/// Set the next widgets in by `levels` tree levels.
pub fn indent(ui: &mut Ui, levels: usize) {
    ui.add_space(INDENT * levels as f32);
}

/// The height of a tree row without the gap between rows: a control's height, or the tree
/// icon's if that is taller (for `ScrollArea::show_rows`, which adds the gap itself).
pub fn row_height(ui: &Ui) -> f32 {
    ui.spacing().interact_size.y.max(crate::icons::size::TREE)
}

/// The open/close arrow of a tree row, in a fixed room ([`EXPANDER_W`]).
pub fn expander(ui: &mut Ui, open: bool) -> Response {
    let h = row_height(ui);
    ui.scope(|ui| {
        // (the button's own padding would make it wider than the room of a row without one)
        ui.spacing_mut().button_padding.x = space::XS;
        ui.add_sized(
            [EXPANDER_W, h],
            egui::Button::new(if open { "▾" } else { "▸" }).frame(false),
        )
    })
    .inner
}

/// The room of a missing arrow, so the row lines up with its neighbours that have one.
pub fn no_expander(ui: &mut Ui) {
    // (a widget is followed by the item gap, a space is not)
    ui.add_space(EXPANDER_W + ui.spacing().item_spacing.x);
}
