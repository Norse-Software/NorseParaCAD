//! The one dialog shell (phase 3 of `docs/design-study/PHASES.md`): every dialog has the same
//! frame (the overlay colour, a hairline edge, `radius::XXL`, `size::WINDOW_MARGIN` inside, the
//! window shadow), a title row (the title in the heading size, 18 medium, with a one-line purpose
//! under it in muted text, and a close cross when the dialog has one), the body (sections with a
//! semibold caption over a hairline) and a footer under a hairline: a quiet hint at the left
//! ("Esc cancels"), the secondary buttons and the one primary button at the right.
//!
//! ```ignore
//! let head = dialogshell::Head::new("Extrude").purpose(Some("Push a sketch out into a solid."));
//! let shown = dialogshell::show(ctx, id, egui::Window::new("Extrude"), &head, |ui| {
//!     /* fields */
//!     dialogshell::ok_cancel(ui, can, why)
//! });
//! ```
//!
//! The title and the purpose are painted, not labels: the window itself carries the title as its
//! accessibility name (egui gives a window without a title bar its title as before) and the
//! purpose as its description, so a screen reader reads them once and a test that looks for a
//! button by its name ("Extrude") does not find the title too.
//!
//! The window is moved by its title row (egui would let a window without a title bar be dragged
//! from anywhere, which takes the drags meant for what is inside it).

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Id, Layout, Margin, Rect, Response, RichText, Sense,
    Stroke, TextStyle, Ui, WidgetInfo, WidgetType, pos2, vec2,
};

use crate::theme::{self, Tokens, mix, radius, size, space, stroke, styles};

/// The tip keys of the shell's own controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 2] = ["dialog:Close window", "dialog:Remove"];

/// The accessibility name of the close cross (egui's own title bar used the same).
pub const CLOSE: &str = "Close window";

/// The footer's hint in the dialogs that Esc closes without doing anything.
pub const ESC_HINT: &str = "Esc cancels";

fn corner(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// The title row of a dialog: what it is and what it is for.
#[derive(Debug, Clone, Copy)]
pub struct Head<'a> {
    pub title: &'a str,
    /// One line under the title saying what the dialog is for (none: the title says it).
    pub purpose: Option<&'a str>,
    /// A close cross at the right of the title row.
    pub close: bool,
}

impl<'a> Head<'a> {
    pub fn new(title: &'a str) -> Head<'a> {
        Head {
            title,
            purpose: None,
            close: false,
        }
    }

    pub fn purpose(mut self, purpose: Option<&'a str>) -> Head<'a> {
        self.purpose = purpose;
        self
    }

    /// With the close cross.
    pub fn closable(mut self) -> Head<'a> {
        self.close = true;
        self
    }
}

/// The short tip of a button, as the purpose line of the dialog it opens.
pub fn purpose_of(button: &str) -> Option<&'static str> {
    crate::tips::tip(button).map(|(short, _)| short)
}

/// What `show` gives back: what the body returned (none while egui keeps the window closed), the
/// window's rectangle, and whether the close cross was clicked.
pub struct Shown<R> {
    pub inner: Option<R>,
    pub rect: Option<Rect>,
    pub closed: bool,
}

/// The frame of a dialog: the overlay colour with a hairline edge, the window radius, the window
/// margin and the window shadow of the look.
pub fn frame(ctx: &egui::Context) -> Frame {
    let t = theme::tokens(ctx);
    Frame::window(&ctx.global_style())
        .fill(t.overlay)
        .stroke(Stroke::new(stroke::HAIRLINE, t.border))
        .corner_radius(corner(radius::XXL))
        .inner_margin(Margin::same(size::WINDOW_MARGIN as i8))
}

fn drag_id(window: Id) -> Id {
    window.with("dialogshell-title-drag")
}

fn hand_id(window: Id) -> Id {
    window.with("dialogshell-moved-by-hand")
}

/// The person has dragged the window (`id`) by its title row: its place is theirs.
pub fn moved_by_hand(ctx: &egui::Context, id: Id) -> bool {
    ctx.data(|m| m.get_temp(hand_id(id))).unwrap_or(false)
}

/// `w` in the shell: no egui title bar (the title row is drawn inside), not collapsible, moved by
/// its title row only, in the shell's frame.
pub fn dress<'a>(ctx: &egui::Context, w: egui::Window<'a>) -> egui::Window<'a> {
    w.title_bar(false)
        .collapsible(false)
        .movable(false)
        .frame(frame(ctx))
}

/// Shows `w` (whose id is `id`; it is set here) as a dialog of the shell: the title row of `head`,
/// then `body`. The window keeps every other rule the caller gave it (place, size, scrolling).
pub fn show<'a, R>(
    ctx: &egui::Context,
    id: Id,
    w: egui::Window<'a>,
    head: &Head<'_>,
    body: impl FnOnce(&mut Ui) -> R,
) -> Shown<R> {
    let mut w = dress(ctx, w.id(id));
    // the title row was dragged in the last pass: the window follows the pointer (applied before
    // the window is laid out, as egui does it for its own title bar)
    if ctx.read_response(drag_id(id)).is_some_and(|r| r.dragged()) {
        let delta = ctx.input(|i| i.pointer.delta());
        if delta != egui::Vec2::ZERO
            && let Some(p) = egui::AreaState::load(ctx, id).and_then(|s| s.pivot_pos)
        {
            w = w.current_pos(p + delta);
            ctx.data_mut(|m| m.insert_temp(hand_id(id), true));
            ctx.request_repaint();
        }
    }
    let mut closed = false;
    let shown = w.show(ctx, |ui| {
        ui.spacing_mut().scroll = scroll_style();
        closed = title_row(ui, id, head);
        body(ui)
    });
    if let Some(p) = head.purpose {
        // (egui names the window's node after its area: the id with "move")
        ctx.accesskit_node_builder(id.with("move"), |n| n.set_description(p.to_owned()));
    }
    match shown {
        Some(r) => Shown {
            inner: r.inner,
            rect: Some(r.response.rect),
            closed,
        },
        None => Shown {
            inner: None,
            rect: None,
            closed,
        },
    }
}

/// The scroll bars of a dialog's scrolled parts: egui's floating bars, whose handle is in sight
/// whenever the part overflows, not only under the pointer (run 6: the Loft dialog's fields
/// scrolled with no sign that they did). Thin at rest over the content's right edge, wide under
/// the pointer, as egui's own.
pub fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        floating_width: 3.0,
        dormant_handle_opacity: 0.6,
        dormant_background_opacity: 0.0,
        ..egui::style::ScrollStyle::floating()
    }
}

/// How tall the title row is (with the gap under it), for a dialog that works out its own room.
pub fn title_height(ui: &Ui, purpose: bool) -> f32 {
    let title = ui.text_style_height(&TextStyle::Heading);
    let line = ui.text_style_height(&TextStyle::Body);
    let under = if purpose {
        space::XS + line + space::SM
    } else {
        0.0
    };
    title + under + ui.spacing().item_spacing.y
}

/// The title row: the title in the heading size, the purpose under it in muted text, the close
/// cross at the right. The row moves the window. Returns whether the cross was clicked.
fn title_row(ui: &mut Ui, window: Id, head: &Head<'_>) -> bool {
    let t = theme::tokens_of(ui);
    let title = ui.painter().layout_no_wrap(
        head.title.to_owned(),
        TextStyle::Heading.resolve(ui.style()),
        t.text_strong,
    );
    let purpose = head.purpose.map(|p| {
        ui.painter().layout_no_wrap(
            p.to_owned(),
            TextStyle::Body.resolve(ui.style()),
            t.text_muted,
        )
    });
    let cross = ui.spacing().interact_size.y;
    let text_w = title
        .size()
        .x
        .max(purpose.as_ref().map_or(0.0, |g| g.size().x));
    let text_h = title.size().y + purpose.as_ref().map_or(0.0, |g| space::XS + g.size().y);
    let want = text_w + if head.close { space::LG + cross } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width().max(want), text_h.max(cross)),
        Sense::hover(),
    );
    // made before the cross, so the cross stays on top of it
    let drag = ui.interact(rect, drag_id(window), Sense::drag());
    if drag.hovered() || drag.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
    let mut closed = false;
    if head.close {
        let at = Rect::from_min_size(pos2(rect.right() - cross, rect.top()), vec2(cross, cross));
        let r = ui.interact(at, window.with("dialogshell-close"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, CLOSE));
        paint_cross(ui, &r, &t);
        closed = crate::tips::on(r, TIP_KEYS[0], CLOSE, None).clicked();
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let title_h = title.size().y;
        p.galley(rect.left_top(), title, t.text_strong);
        if let Some(g) = purpose {
            p.galley(
                rect.left_top() + vec2(0.0, title_h + space::XS),
                g,
                t.text_muted,
            );
        }
    }
    // (some air under a title with its purpose; a bare title, in a short room, keeps it)
    if head.purpose.is_some() {
        ui.add_space(space::SM);
    }
    closed
}

/// The close cross: two strokes in the muted text colour, the hover fill under the pointer.
fn paint_cross(ui: &Ui, r: &Response, t: &Tokens) {
    if !ui.is_rect_visible(r.rect) {
        return;
    }
    let p = ui.painter();
    let ink = if r.hovered() {
        p.rect_filled(r.rect, corner(radius::SM), t.hover);
        t.text_strong
    } else {
        t.text_muted
    };
    let c = r.rect.center();
    let k = (r.rect.width() * 0.2).round();
    let s = Stroke::new(1.5, ink);
    p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], s);
    p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], s);
}

/// A hairline across the room the `ui` has, in the border colour.
pub fn hairline(ui: &mut Ui) {
    let t = theme::tokens_of(ui);
    let (r, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), stroke::HAIRLINE), Sense::hover());
    if ui.is_rect_visible(r) {
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.border);
    }
}

/// The head of a section of a dialog: its caption (11 semibold, muted) over a hairline.
pub fn section(ui: &mut Ui, caption: &str) {
    let t = theme::tokens_of(ui);
    ui.add_space(space::XS);
    ui.label(
        RichText::new(caption)
            .text_style(TextStyle::Name(styles::CAPTION.into()))
            .color(t.text_muted),
    );
    hairline(ui);
}

/// How tall the footer is (its gaps, the hairline and a row of buttons), for a dialog that works
/// out its own room.
pub fn footer_height(ui: &Ui) -> f32 {
    let sp = ui.spacing();
    stroke::HAIRLINE + sp.interact_size.y + 4.0 * sp.item_spacing.y
}

/// The footer: a hairline, then the hint at the left (quiet: the muted text) and `right` laid
/// out from the right: add the primary button first, then the secondary ones.
///
/// The buttons are laid out first; the hint goes at the left of their row only when it fits
/// there with a gap, and on a line of its own under them when it does not (run 6: in the
/// over-constraining question and the quit prompt the buttons ran over "Esc cancels").
pub fn footer<R>(ui: &mut Ui, hint: Option<&str>, right: impl FnOnce(&mut Ui) -> R) -> R {
    let t = theme::tokens_of(ui);
    hairline(ui);
    let label = |h: &str| egui::Label::new(RichText::new(h).color(t.text_muted)).selectable(false);
    let (inner, below) = ui
        .horizontal(|ui| {
            let left = ui.cursor().left();
            let buttons = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let inner = right(ui);
                (inner, ui.min_rect())
            });
            let (inner, used) = buttons.inner;
            let Some(h) = hint else {
                return (inner, None);
            };
            let size = ui
                .painter()
                .layout_no_wrap(
                    h.to_owned(),
                    TextStyle::Body.resolve(ui.style()),
                    t.text_muted,
                )
                .size();
            let gap = ui.spacing().item_spacing.x.max(space::MD);
            if left + size.x + gap <= used.left() {
                let y = buttons.response.rect.center().y - size.y / 2.0;
                ui.put(Rect::from_min_size(pos2(left, y), size), label(h));
                (inner, None)
            } else {
                (inner, Some(h))
            }
        })
        .inner;
    if let Some(h) = below {
        ui.add(label(h).wrap());
    }
    inner
}

/// The fill of the primary button under the pointer and while pressed: the accent moved towards
/// the strong text, which takes it away from the text on it in both modes.
pub fn primary_fills(t: &Tokens) -> [Color32; 3] {
    [
        t.accent,
        mix(t.accent, 0.86, t.text_strong),
        mix(t.accent, 0.74, t.text_strong),
    ]
}

/// The one primary button of a dialog: the accent with the text on it. One that cannot be used
/// now is an ordinary grey button (a faded accent would read as chosen).
pub fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let t = theme::tokens_of(ui);
    // the Navy look: the accent as a gradient (`accent_2` at the left to `accent` at the
    // right), painted under the button's text in the place kept for it before the button (the
    // button's own fill is then clear)
    let gradient = enabled && t.accent_2 != t.accent;
    ui.scope(|ui| {
        if enabled {
            let [rest, hover, pressed] = primary_fills(&t);
            let w = &mut ui.visuals_mut().widgets;
            for (v, fill) in [
                (&mut w.inactive, rest),
                (&mut w.hovered, hover),
                (&mut w.active, pressed),
            ] {
                let fill = if gradient { Color32::TRANSPARENT } else { fill };
                v.weak_bg_fill = fill;
                v.bg_fill = fill;
                v.bg_stroke = Stroke::new(stroke::HAIRLINE, fill);
                v.fg_stroke.color = t.text_on_accent;
            }
        }
        let ground = gradient.then(|| ui.painter().add(egui::Shape::Noop));
        let r = ui.add_enabled(enabled, egui::Button::new(label));
        if let Some(at) = ground {
            let [rest, hover, pressed] = primary_fills(&t);
            let [rest2, hover2, pressed2] = primary_fills_2(&t);
            let (left, right) = if r.is_pointer_button_down_on() {
                (pressed2, pressed)
            } else if r.hovered() {
                (hover2, hover)
            } else {
                (rest2, rest)
            };
            let rounding = ui.visuals().widgets.inactive.corner_radius;
            ui.painter()
                .set(at, gradient_shape(r.rect, rounding, left, right));
        }
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
        r
    })
    .inner
}

/// The other end of the primary's gradient, at rest, under the pointer and pressed (the same
/// mixes as [`primary_fills`], from `accent_2`).
pub fn primary_fills_2(t: &Tokens) -> [Color32; 3] {
    [
        t.accent_2,
        mix(t.accent_2, 0.86, t.text_strong),
        mix(t.accent_2, 0.74, t.text_strong),
    ]
}

/// A rounded rectangle filled from `left` to `right`: under it an opaque rectangle of `right`
/// (the accent, so that a contrast check that reads rectangles finds the button's ground), over
/// that the gradient as a mesh (a fan from the middle round the rounded outline).
pub fn gradient_shape(
    rect: Rect,
    rounding: CornerRadius,
    left: Color32,
    right: Color32,
) -> egui::Shape {
    let r = f32::from(rounding.nw)
        .min(rect.height() / 2.0)
        .min(rect.width() / 2.0);
    let mut outline = Vec::new();
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0_f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    const STEPS: usize = 6;
    for (c, start) in corners {
        for k in 0..=STEPS {
            let a = (start + 90.0 * k as f32 / STEPS as f32).to_radians();
            outline.push(c + r * vec2(a.cos(), a.sin()));
        }
    }
    let colour = |x: f32| {
        let f = ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        mix(left, 1.0 - f, right)
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), colour(rect.center().x));
    for p in &outline {
        mesh.colored_vertex(*p, colour(p.x));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    egui::Shape::Vec(vec![
        egui::Shape::rect_filled(rect, rounding, right),
        egui::Shape::mesh(mesh),
    ])
}

/// A secondary button (raised with the pearl edge, as egui's own are in the look).
pub fn secondary_button(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let r = ui.add_enabled(enabled, egui::Button::new(label));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    r
}

/// A small cross that takes one row out of a list (a sheet, a view, a note): the muted cross of
/// the close button in a square as high as a control, the hover fill under the pointer. `name`
/// is what it says to a screen reader ("Remove Sheet 2"); its tip is `dialog:Remove`. In place
/// of a lone "x" text button, which read as a letter (run 3).
pub fn remove_button(ui: &mut Ui, name: &str) -> Response {
    remove_button_for(ui, name, TIP_KEYS[1], None)
}

/// [`remove_button`] with a tip of its own (`key`: "family:Remove row" says what a row of the
/// family is), and greyed out with the reason in its tip when `why_not` is given.
pub fn remove_button_for(ui: &mut Ui, name: &str, key: &str, why_not: Option<&str>) -> Response {
    let enabled = why_not.is_none();
    ui.scope(|ui| {
        if !enabled {
            ui.disable();
        }
        let t = theme::tokens_of(ui);
        let side = ui.spacing().interact_size.y;
        let (_, r) = ui.allocate_exact_size(vec2(side, side), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
        paint_cross(ui, &r, &t);
        crate::tips::on(r, key, name, why_not)
    })
    .inner
}

/// [`ok_cancel`] whose buttons tell a screen reader (and a test) what they do ("Set dimension",
/// "Add the note") while they still read "OK" and "Cancel".
pub fn ok_cancel_named(
    ui: &mut Ui,
    can: bool,
    why: Option<&str>,
    ok_name: &str,
    cancel_name: &str,
) -> OkCancel {
    footer(ui, Some(ESC_HINT), |ui| {
        let ok = primary_button(ui, "OK", can);
        ok.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, ok_name));
        let ok = crate::tips::on(ok, "dialog:OK", "OK", why).clicked();
        let c = secondary_button(ui, "Cancel", true);
        c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, cancel_name));
        let cancel = crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked();
        OkCancel { ok, cancel }
    })
}

/// A grid of labelled rows for the body of a dialog: the labels in the first column (left), the
/// fields in the second, with the gaps of the look between them, so that a label and its field
/// never wrap apart.
pub fn form<R>(ui: &mut Ui, id: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing(vec2(space::LG, space::SM))
        .show(ui, body)
        .inner
}

/// What the footer of OK and Cancel was clicked for.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OkCancel {
    pub ok: bool,
    pub cancel: bool,
}

/// The footer of a dialog that makes something: "Esc cancels" at the left, Cancel, and OK as the
/// primary at the right. `why` says why OK cannot be used now (in its tip).
pub fn ok_cancel(ui: &mut Ui, can: bool, why: Option<&str>) -> OkCancel {
    footer(ui, Some(ESC_HINT), |ui| {
        let ok = primary_button(ui, "OK", can);
        let ok = crate::tips::on(ok, "dialog:OK", "OK", why).clicked();
        let c = secondary_button(ui, "Cancel", true);
        let cancel = crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked();
        OkCancel { ok, cancel }
    })
}

/// How much wider a field is made for its unit inside it (`theme::paint::field`): the unit in
/// the small size and a gap (none without a unit).
pub fn unit_room(ui: &Ui, unit: &str) -> f32 {
    if unit.is_empty() {
        return 0.0;
    }
    let font = egui::FontId::proportional(theme::text::SMALL);
    let ink = ui.visuals().weak_text_color();
    let w = ui
        .painter()
        .layout_no_wrap(unit.to_owned(), font, ink)
        .size()
        .x;
    w + ui.spacing().item_spacing.x
}

/// The edge of a well (a pane of a dialog, the catalogue's form): the 3:1 field edge would be
/// loud round a whole pane, so it is the border.
pub fn pane_frame(t: &Tokens) -> Frame {
    Frame::new()
        .stroke(Stroke::new(stroke::HAIRLINE, t.border))
        .corner_radius(corner(radius::LG))
        .inner_margin(Margin::same(space::MD as i8))
}
