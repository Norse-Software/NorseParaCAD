//! The pieces egui has no field for, painted from the tokens (phase 2 of
//! `docs/design-study/PHASES.md`):
//!
//! * [`accent_mark`]: the 3 x 18 accent bar on the leading edge of a selected row, tool or
//!   document tab; [`selectable_row`] is a selectable label drawn that way (raised fill + mark).
//! * [`underline`]: the 3-point accent line under the chosen line tab.
//! * [`focus_ring`]: one pass at the end of the frame that rings the control with the keyboard
//!   focus (2 points, 2 points away), only while the keyboard moves the focus (Tab or an arrow
//!   key; a pointer press hides it), like the "focus-visible" rule of web pages.
//! * [`switch`] (on/off that applies at once) and [`segmented`] (two to five short exclusive
//!   choices): a check box and radio buttons to the accessibility tree.
//! * [`field`]: a text field with the 3:1 field edge and its unit inside, right-aligned.
//! * [`tooltip_frame`]: the inverted capsule the tooltips are drawn in (`tips::fill`).
//!
//! Every colour comes from [`Tokens`]; sizes from `size`, `stroke`, `radius` and `space`.

use eframe::egui::{
    self, Color32, CornerRadius, Event, Frame, Id, Key, LayerId, Margin, Painter, Rect, Response,
    RichText, Sense, Shadow, Stroke, StrokeKind, Ui, WidgetInfo, WidgetText, WidgetType, pos2,
    vec2,
};

use super::{Tokens, mix, motion, radius, size, space, stroke, text};

fn corner(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

// ------------------------------------------------------------------ the accent mark

/// Where the accent mark of a row goes: `size::MARK_W` wide on its leading edge, `size::MARK_H`
/// high (or the row's height, if it is lower), centred on the row.
pub fn mark_rect(row: Rect) -> Rect {
    let h = size::MARK_H.min(row.height());
    Rect::from_min_size(
        pos2(row.left(), row.center().y - h / 2.0),
        vec2(size::MARK_W, h),
    )
}

/// The accent bar on the leading edge of a selected row, tool or document tab.
pub fn accent_mark(painter: &Painter, row_rect: Rect, t: &Tokens) {
    painter.rect_filled(mark_rect(row_rect), corner(1.0), t.accent);
}

/// A selectable label as the tree draws it: when selected, the raised fill with the accent mark
/// on its leading edge (not a coloured fill); else a plain label that lights up under the
/// pointer. A name longer than the room ends in "..." (run 3: "XY Plane (hidden" was cut hard
/// at the panel's edge).
pub fn selectable_row(ui: &mut Ui, selected: bool, text: impl Into<WidgetText>) -> Response {
    let t = super::tokens_of(ui);
    let mut b = egui::Button::selectable(selected, text).truncate();
    if selected {
        b = b.fill(t.raised);
    }
    let r = ui.add(b);
    if selected {
        accent_mark(ui.painter(), r.rect, &t);
    }
    r
}

// ------------------------------------------------------------------ the line-tab underline

/// Where the underline of a chosen tab goes: `stroke::UNDERLINE` high on the tab's bottom edge,
/// `space::SM` in from each side (none for a tab too narrow for that).
pub fn underline_rect(tab_rect: Rect) -> Rect {
    let inset = if tab_rect.width() > 4.0 * space::SM {
        space::SM
    } else {
        0.0
    };
    Rect::from_min_max(
        pos2(
            tab_rect.left() + inset,
            tab_rect.bottom() - stroke::UNDERLINE,
        ),
        pos2(tab_rect.right() - inset, tab_rect.bottom()),
    )
}

/// The accent line under the chosen line tab.
pub fn underline(painter: &Painter, tab_rect: Rect, t: &Tokens) {
    painter.rect_filled(underline_rect(tab_rect), corner(1.0), t.accent);
}

// ------------------------------------------------------------------ the focus ring

fn ring_flag() -> Id {
    Id::new("norseparacad-focus-ring-keyboard")
}

fn shape_id(id: Id) -> Id {
    Id::new(("norseparacad-focus-ring-shape", id))
}

/// Whether the ring shows: the keyboard moved the focus since the last pointer press.
pub fn focus_visible(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(ring_flag()).unwrap_or(false))
}

/// Reads this frame's input: Tab and the arrow keys show the ring, a pointer press hides it.
fn note_keys(ctx: &egui::Context) {
    let mut on = focus_visible(ctx);
    ctx.input(|i| {
        for e in &i.events {
            match e {
                Event::Key {
                    key:
                        Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight,
                    pressed: true,
                    ..
                } => on = true,
                Event::PointerButton { pressed: true, .. } | Event::Touch { .. } => on = false,
                _ => {}
            }
        }
    });
    ctx.data_mut(|d| d.insert_temp(ring_flag(), on));
}

/// For a control whose ring is not round its whole rectangle (the pill of a switch): the ring
/// goes round `rect` with corners of `radius` (both without the gap) while `id` has the focus.
pub fn set_ring_shape(ctx: &egui::Context, id: Id, rect: Rect, radius: f32) {
    ctx.data_mut(|d| d.insert_temp(shape_id(id), (rect, radius)));
}

/// Where the ring of the focused control goes now, if one shows: the layer of the control, the
/// ring's rectangle (the control and the gap), its corner radius and the clip rectangle. A text
/// field shows that it takes the typing with its own edge, so it gets no ring.
pub fn ring_now(ctx: &egui::Context) -> Option<(LayerId, Rect, f32, Rect)> {
    if !focus_visible(ctx) {
        return None;
    }
    let id = ctx.memory(|m| m.focused())?;
    if egui::TextEdit::load_state(ctx, id).is_some() {
        return None;
    }
    let widget = ctx.read_response(id)?;
    if !widget.interact_rect.is_positive() {
        return None;
    }
    let (rect, r) = ctx
        .data(|d| d.get_temp::<(Rect, f32)>(shape_id(id)))
        .unwrap_or((widget.rect, radius::MD));
    Some((
        widget.layer_id,
        rect.expand(stroke::FOCUS_GAP),
        r + stroke::FOCUS_GAP,
        widget
            .interact_rect
            .expand(stroke::FOCUS_GAP + stroke::FOCUS + 1.0),
    ))
}

/// The keyboard focus ring: called once, at the end of the frame (`App::draw`, last line). It
/// paints `stroke::FOCUS` of `focus_ring` round the focused control, `stroke::FOCUS_GAP` away,
/// on the control's own layer (a window over it hides it as it hides the control).
pub fn focus_ring(ctx: &egui::Context, t: &Tokens) {
    note_keys(ctx);
    let Some((layer, rect, r, clip)) = ring_now(ctx) else {
        return;
    };
    ctx.layer_painter(layer).with_clip_rect(clip).rect_stroke(
        rect,
        corner(r),
        Stroke::new(stroke::FOCUS, t.focus_ring),
        StrokeKind::Outside,
    );
}

// ------------------------------------------------------------------ switch

/// The pill of a switch: across and high.
pub const SWITCH_W: f32 = 34.0;
pub const SWITCH_H: f32 = 20.0;

/// The colours of a switch's pill and knob: (track, edge, knob). Off: the well with the 3:1
/// field edge and a muted knob; on: the accent with a knob in the colour of text on it.
pub fn switch_colours(t: &Tokens, on: bool, enabled: bool) -> (Color32, Color32, Color32) {
    match (enabled, on) {
        (false, _) => (t.raised, t.border, t.text_disabled),
        (true, true) => (t.accent, t.accent, t.text_on_accent),
        (true, false) => (t.well, t.field_edge, t.text_muted),
    }
}

/// A switch for something that applies at once: the pill (`SWITCH_W` x `SWITCH_H`, the accent
/// when on) and its label after it; the whole row is clicked. A check box named `label` to the
/// accessibility tree, ticked when on.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let t = super::tokens_of(ui);
    let enabled = ui.is_enabled();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let ink = if enabled { t.text } else { t.text_disabled };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
    let gap = ui.spacing().item_spacing.x;
    let h = SWITCH_H.max(ui.spacing().interact_size.y);
    let w = SWITCH_W
        + if label.is_empty() {
            0.0
        } else {
            gap + galley.size().x
        };
    let (rect, mut r) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    let now = *on;
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, now, label));
    let pill = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - SWITCH_H / 2.0),
        vec2(SWITCH_W, SWITCH_H),
    );
    let half = SWITCH_H / 2.0;
    set_ring_shape(ui.ctx(), r.id, pill, half);
    if ui.is_rect_visible(rect) {
        let k = ui.ctx().animate_bool_with_time(r.id, now, motion::SHORT);
        let (track, edge, knob) = switch_colours(&t, now, enabled);
        let p = ui.painter();
        p.rect(
            pill,
            corner(half),
            track,
            Stroke::new(stroke::HAIRLINE, edge),
            StrokeKind::Inside,
        );
        let knob_r = half - 4.0 + if r.hovered() && enabled { 0.5 } else { 0.0 };
        let x = egui::lerp((pill.left() + half)..=(pill.right() - half), k);
        p.circle_filled(pos2(x, pill.center().y), knob_r, knob);
        if !label.is_empty() {
            p.galley(
                pos2(pill.right() + gap, rect.center().y - galley.size().y / 2.0),
                galley,
                ink,
            );
        }
    }
    r
}

// ------------------------------------------------------------------ segmented control

/// The room between a segmented control's track and its segments.
pub const SEGMENT_INSET: f32 = 2.0;

/// Where the accent line of the chosen segment goes: `stroke::UNDERLINE` high along its bottom,
/// in from its rounded corners.
pub fn segment_mark_rect(segment: Rect) -> Rect {
    let inset = radius::MD.min(segment.width() / 4.0);
    Rect::from_min_max(
        pos2(
            segment.left() + inset,
            segment.bottom() - stroke::UNDERLINE - stroke::HAIRLINE,
        ),
        pos2(segment.right() - inset, segment.bottom() - stroke::HAIRLINE),
    )
}

/// A segmented control: the options in a row on a well track, the chosen one a raised knob with
/// the pearl edge and the accent line along its bottom (as the chosen line tab; run 3: the
/// raised knob alone was told from the others only by a slightly lighter fill). Each option is `(value, text shown, accessibility name)` and a radio button to
/// the accessibility tree; a click or the left and right arrow keys (with an option focused)
/// choose. Returns the response of every option, in order (for their tooltips).
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str, &str)],
) -> Vec<Response> {
    let t = super::tokens_of(ui);
    let enabled = ui.is_enabled();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let h = ui.spacing().interact_size.y - 2.0 * SEGMENT_INSET;
    let pad = size::BUTTON_PAD_X;
    let before = *value;
    let mut out = Vec::with_capacity(options.len());
    let mut step: i32 = 0;
    Frame::new()
        .fill(t.well)
        .corner_radius(corner(radius::MD + SEGMENT_INSET))
        .inner_margin(Margin::same(SEGMENT_INSET as i8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                for (v, shown, name) in options {
                    let chosen = before == *v;
                    let ink = match (enabled, chosen) {
                        (false, _) => t.text_disabled,
                        (true, true) => t.text_strong,
                        (true, false) => t.text,
                    };
                    let galley =
                        ui.painter()
                            .layout_no_wrap((*shown).to_owned(), font.clone(), ink);
                    let w = galley.size().x + 2.0 * pad;
                    let (rect, mut r) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                    if r.clicked() {
                        // as a radio group: the clicked choice takes the focus, so the arrow
                        // keys go on from it
                        r.request_focus();
                        if !chosen {
                            *value = *v;
                            r.mark_changed();
                        }
                    }
                    if r.has_focus() {
                        ui.input(|i| {
                            if i.key_pressed(Key::ArrowRight) {
                                step = 1;
                            } else if i.key_pressed(Key::ArrowLeft) {
                                step = -1;
                            }
                        });
                    }
                    r.widget_info(|| {
                        WidgetInfo::selected(WidgetType::RadioButton, enabled, chosen, *name)
                    });
                    if ui.is_rect_visible(rect) {
                        let p = ui.painter();
                        if chosen {
                            p.rect(
                                rect,
                                corner(radius::MD),
                                t.raised,
                                Stroke::new(stroke::HAIRLINE, t.pearl),
                                StrokeKind::Inside,
                            );
                            p.rect_filled(segment_mark_rect(rect), corner(1.0), t.accent);
                        } else if r.hovered() && enabled {
                            p.rect_filled(rect, corner(radius::MD), t.hover);
                        }
                        p.galley(rect.center() - galley.size() / 2.0, galley, ink);
                    }
                    out.push(r);
                }
            });
        });
    if step != 0 && enabled {
        let at = options.iter().position(|(v, ..)| *v == before).unwrap_or(0) as i32;
        let next = (at + step).clamp(0, options.len() as i32 - 1) as usize;
        if next as i32 != at {
            *value = options[next].0;
            out[next].request_focus();
            out[next].mark_changed();
        }
    }
    out
}

// ------------------------------------------------------------------ field

/// A text field in the field look: the well, the 3:1 `field_edge` at rest and under the pointer,
/// the accent edge while typed in, and the unit (`mm`, `deg`; empty for none) right-aligned
/// inside in muted text.
pub fn field(ui: &mut Ui, text_edit: egui::TextEdit<'_>, unit: &str) -> Response {
    let t = super::tokens_of(ui);
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        let edge = Stroke::new(stroke::HAIRLINE, t.field_edge);
        v.widgets.inactive.bg_stroke = edge;
        v.widgets.hovered.bg_stroke = edge;
        v.selection.stroke = Stroke::new(stroke::FOCUS, t.focus_ring);
        let te = text_edit.background_color(t.well);
        let te = if unit.is_empty() {
            te
        } else {
            te.suffix(RichText::new(unit).color(t.text_muted).size(text::SMALL))
        };
        ui.add(te)
    })
    .inner
}

// ------------------------------------------------------------------ tooltip

/// The inverted capsule of a tooltip: dark in both modes (`tooltip_bg`), `radius::TOOLTIP`, the
/// popup shadow. The text in it takes `tooltip_text` ([`tooltip_muted`] for the hint line).
pub fn tooltip_frame(t: &Tokens) -> Frame {
    Frame::new()
        .fill(t.tooltip_bg)
        .corner_radius(corner(radius::TOOLTIP))
        .inner_margin(Margin::symmetric(
            (space::MD + space::XS) as i8,
            (space::SM + space::XS) as i8,
        ))
        .shadow(Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: t.shadow_popup,
        })
}

/// Secondary text on the capsule (the reminder about the wheel): the tooltip text part way to
/// the capsule, still well over 4.5:1.
pub fn tooltip_muted(t: &Tokens) -> Color32 {
    mix(t.tooltip_text, 0.72, t.tooltip_bg)
}

/// A warning on the capsule ("why this is grey"): the dark mode's warning, as the capsule is dark
/// in both modes.
pub fn tooltip_warning(t: &Tokens) -> Color32 {
    Tokens::of(t.look, super::Mode::Dark).warning
}

// ------------------------------------------------------------------ slider

/// A slider with a rail that can be seen: egui paints the rail in `widgets.inactive.bg_fill`
/// (`raised`, a shade off the ground; run 3 measured 1.05:1) and the part left of the knob in
/// the soft selection. Here the rail takes [`Tokens::rail`] (3:1 on every ground) and the part
/// left of the knob the accent, while the knob, check boxes, radio buttons and scroll handles
/// keep `raised`. Every slider of the window goes through here (`tests/theme.rs` holds that no
/// `egui::Slider` is added any other way). The `slider` may be a disabled one: what egui paints
/// for it is faded, and the rail is faded as much.
pub fn slider(ui: &mut Ui, slider: egui::Slider<'_>) -> Response {
    let t = super::tokens_of(ui);
    let layer = ui.layer_id();
    let start = ui
        .ctx()
        .graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
    let rail_h = ui.spacing().slider_rail_height;
    let opacity = ui.painter().opacity();
    let r = ui.add(slider);
    let fade = |c: Color32| {
        if opacity < 1.0 {
            c.gamma_multiply(opacity)
        } else {
            c
        }
    };
    ui.ctx().graphics_mut(|g| {
        let Some(list) = g.get_mut(layer) else {
            return;
        };
        let end = list.next_idx().0;
        // egui paints the rail first, then (with the trailing fill) the part left of the knob,
        // both `slider_rail_height` high inside the slider's rectangle, then the knob
        let mut found = 0;
        for i in start..end {
            let mut done = false;
            list.mutate_shape(egui::layers::ShapeIdx(i), |c| {
                if let egui::Shape::Rect(s) = &mut c.shape
                    && (s.rect.height() - rail_h).abs() < 0.01
                    && r.rect.expand(1.0).contains_rect(s.rect)
                {
                    s.fill = if found == 0 {
                        fade(t.rail)
                    } else {
                        fade(t.accent)
                    };
                    found += 1;
                    done = found == 2;
                }
            });
            if done {
                break;
            }
        }
    });
    r
}

// ------------------------------------------------------------------ check box

/// A check box as egui draws it (the pearl edge, the well under the pointer, the tick in the
/// text colour), but square with `radius::CHECK` corners: egui gives the box the corner radius
/// of every widget (`radius::MD`, 8 on a 14-point box), which made it a circle like a radio
/// button. `widget` is an `egui::Checkbox` (or anything drawn the same way); it is added with
/// `enabled` as `ui.add_enabled` would. Every check box of the window goes through here
/// ([`checkbox`] for the plain one; `tests/theme.rs` holds that none is added another way).
pub fn check_enabled(ui: &mut Ui, enabled: bool, widget: impl egui::Widget) -> Response {
    // (the radii are changed on this Ui and put back after, not in a child Ui: a child in a
    // wrapping row would change how the rest of the row wraps)
    let saved = ui.visuals().widgets.clone();
    let w = &mut ui.visuals_mut().widgets;
    let c = corner(radius::CHECK);
    for v in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        v.corner_radius = c;
    }
    let r = ui.add_enabled(enabled, widget);
    ui.visuals_mut().widgets = saved;
    r
}

/// A plain check box: `crate::theme::paint::checkbox(ui, checked, text)`, square ([`check_enabled`]).
pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: impl Into<WidgetText>) -> Response {
    check_enabled(ui, true, egui::Checkbox::new(checked, text))
}
