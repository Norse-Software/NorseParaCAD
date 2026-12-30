//! The tokens as egui's `Visuals` and `Style`: every surface and text colour, the fills and edges
//! of widgets per state, the selection, links, radii, shadows, spacing, the control height and the
//! text styles. What egui has no field for (the accent mark, the line-tab underline, the focus
//! ring with a gap, switches, segmented controls, the inverted tooltip) is painted by the
//! helpers in `paint.rs`.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Visuals,
};

use super::{Tokens, motion, radius, size, stroke, styles, text};

fn corner(r: f32) -> CornerRadius {
    CornerRadius::same(r.round() as u8)
}

fn widget(fill: Color32, weak: Color32, edge: Color32, ink: Color32) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: weak,
        bg_stroke: Stroke::new(stroke::HAIRLINE, edge),
        corner_radius: corner(radius::MD),
        fg_stroke: Stroke::new(stroke::HAIRLINE, ink),
        expansion: 0.0,
    }
}

/// The colours, radii and shadows of the window in a look.
pub fn visuals(t: &Tokens) -> Visuals {
    let mut v = if t.dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.override_text_color = None;
    v.weak_text_color = Some(t.text_muted);
    v.panel_fill = t.surface;
    v.window_fill = t.overlay;
    v.window_stroke = Stroke::new(stroke::HAIRLINE, t.border);
    v.extreme_bg_color = t.well;
    v.text_edit_bg_color = Some(t.well);
    v.code_bg_color = t.well;
    v.faint_bg_color = t.hover;
    v.hyperlink_color = t.info;
    v.warn_fg_color = t.warning;
    v.error_fg_color = t.danger;
    // a selection is the soft accent; its text is the strong text, and a focused text field
    // gets an edge of it. (The tree, the document tabs and the line tabs paint their own
    // selection, `paint`; this becomes `raised` once every selectable label paints the mark.)
    v.selection.bg_fill = t.selected;
    v.selection.stroke = Stroke::new(stroke::HAIRLINE, t.text_strong);
    let w = &mut v.widgets;
    // labels, frames, separators
    // (egui reads the weak fill of `noninteractive` only to grey out a control that cannot be
    // used: its text goes half way to this colour; the pearl keeps it at 3:1 or more on every
    // ground, the surface did not in the light looks)
    w.noninteractive = widget(t.surface, t.pearl, t.border, t.text);
    // at rest: raised with the pearl edge (check boxes and slider rails take `bg_fill`)
    w.inactive = widget(t.raised, t.raised, t.pearl, t.text);
    w.hovered = widget(t.hover, t.hover, t.border_strong, t.text_strong);
    w.hovered.expansion = 1.0;
    // pressed, and what has the keyboard focus: the well with the focus colour as its edge
    w.active = widget(t.pressed, t.pressed, t.focus_ring, t.text_strong);
    w.active.expansion = 1.0;
    // an open drop-down
    w.open = widget(t.raised, t.hover, t.border_strong, t.text_strong);
    v.window_corner_radius = corner(radius::XXL);
    v.menu_corner_radius = corner(radius::XL);
    v.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: t.shadow_popup,
    };
    v.window_shadow = Shadow {
        offset: [0, 14],
        blur: 36,
        spread: 0,
        color: t.shadow_window,
    };
    v.text_cursor.stroke = Stroke::new(2.0, t.accent);
    v.slider_trailing_fill = true;
    v
}

/// Spacing, control height, text styles and animation time of a look, into a `Style`. `weights`
/// says whether the context has the medium and semibold families yet (`fonts::install` takes
/// effect at the next frame; until then those styles use the regular face, as egui panics on a
/// family it does not know).
pub fn style_into(_t: &Tokens, s: &mut egui::Style, weights: bool) {
    let family = |name: &str| {
        if weights {
            FontFamily::Name(name.into())
        } else {
            FontFamily::Proportional
        }
    };
    let medium = family(crate::fonts::MEDIUM);
    let semibold = family(crate::fonts::SEMIBOLD);
    let ts = &mut s.text_styles;
    ts.insert(TextStyle::Body, FontId::proportional(text::BODY));
    ts.insert(TextStyle::Button, FontId::proportional(text::BODY));
    ts.insert(TextStyle::Small, FontId::proportional(text::EGUI_SMALL));
    ts.insert(TextStyle::Monospace, FontId::monospace(text::MONO));
    ts.insert(TextStyle::Heading, FontId::new(text::HEADING, medium));
    ts.insert(
        TextStyle::Name(styles::DISPLAY.into()),
        FontId::new(text::DISPLAY, semibold.clone()),
    );
    ts.insert(
        TextStyle::Name(styles::TITLE.into()),
        FontId::new(text::TITLE, semibold.clone()),
    );
    ts.insert(
        TextStyle::Name(styles::CAPTION.into()),
        FontId::new(text::CAPTION, semibold),
    );
    let sp = &mut s.spacing;
    sp.item_spacing = egui::vec2(size::GAP_X, size::GAP_Y);
    sp.button_padding = egui::vec2(size::BUTTON_PAD_X, size::BUTTON_PAD_Y);
    sp.interact_size.y = size::CONTROL;
    sp.combo_height = size::COMBO_ROWS * (size::CONTROL + size::GAP_Y);
    sp.default_area_size.y = size::AREA_ROWS * (size::CONTROL + size::GAP_Y);
    sp.menu_margin = Margin::same(size::MENU_MARGIN as i8);
    sp.window_margin = Margin::same(size::WINDOW_MARGIN as i8);
    s.animation_time = motion::SHORT;
}
