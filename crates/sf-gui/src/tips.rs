//! Tooltips. Hovering a button shows its name, a short line, and a reminder that pressing the
//! mouse wheel over it gives more; pressing the wheel shows a longer explanation in plain English
//! (`tips_data.rs`) for as long as the pointer stays on the button. A tip is drawn in the
//! inverted capsule of the look (`theme::paint::tooltip_frame`): egui's popup frame is taken
//! away ([`frameless`]) and [`fill`] paints the capsule itself.

use eframe::egui::{self, Align, Layout, RichText};

use crate::theme::paint;

pub use crate::tips_data::{TIPS, tip};

/// The line that tells the person about the longer explanation.
pub const HINT: &str = "Press mousewheel for extended tooltips";

/// Put the tooltip of `key` on a button. `title` is the name to show (in the language in use),
/// `why_not` a line to add when the button cannot be used now. A button with no tip in the table
/// still gets its name.
pub fn on(resp: egui::Response, key: &str, title: &str, why_not: Option<&str>) -> egui::Response {
    note_for_help(&resp, key, title);
    let Some((short, long)) = tip(key) else {
        let content = |ui: &mut egui::Ui| {
            capsule(ui, |ui, t| {
                ui.label(RichText::new(title).color(t.tooltip_text));
                if let Some(w) = why_not {
                    ui.label(RichText::new(w).color(paint::tooltip_warning(t)));
                }
            });
        };
        let tt = if resp.enabled() {
            egui::Tooltip::for_enabled(&resp)
        } else {
            egui::Tooltip::for_disabled(&resp)
        };
        let _ = frameless(tt).show(content);
        return resp;
    };
    let id = resp.id.with("extended-tip");
    let ctx = resp.ctx.clone();
    let hovered = resp.contains_pointer();
    // the wheel pressed over the button opens the long text; leaving the button closes it
    let mut open = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    if !hovered {
        open = false;
    } else if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Middle)) {
        open = !open;
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
    let content = |ui: &mut egui::Ui| fill(ui, title, short, long, open, why_not);
    let tt = if open {
        // egui puts a tooltip away after a click; this one stays until the pointer leaves
        egui::Tooltip::for_widget(&resp)
    } else if resp.enabled() {
        egui::Tooltip::for_enabled(&resp)
    } else {
        egui::Tooltip::for_disabled(&resp)
    };
    let _ = frameless(tt).show(content);
    resp
}

/// A plain button that says `label`, with the tip of `key` and the reason it is grey (`why_not`,
/// which also greys it out). `name` is what it says to a screen reader when that is more than
/// the label ("Allow sketch.add_line"); none: the label.
pub fn button(
    ui: &mut egui::Ui,
    label: &str,
    name: Option<&str>,
    key: &str,
    why_not: Option<&str>,
) -> egui::Response {
    let enabled = why_not.is_none();
    let r = ui.add_enabled(enabled, egui::Button::new(label));
    let said = name.unwrap_or(label).to_owned();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &said));
    on(r, key, label, why_not)
}

/// A tooltip without egui's popup frame: [`fill`] draws the capsule in it.
pub fn frameless(mut tt: egui::Tooltip<'_>) -> egui::Tooltip<'_> {
    let popup = tt.popup;
    tt.popup = popup.frame(egui::Frame::NONE);
    tt
}

/// The capsule with `add` in it; the text inside takes the capsule's colours.
fn capsule(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui, &crate::theme::Tokens)) {
    let t = crate::theme::tokens_of(ui);
    paint::tooltip_frame(&t).show(ui, |ui| {
        let v = ui.visuals_mut();
        v.override_text_color = Some(t.tooltip_text);
        v.weak_text_color = Some(paint::tooltip_muted(&t));
        add(ui, &t);
    });
}

/// The body of a tooltip: the name, the short line, the long one when the wheel was pressed (else
/// the reminder about the wheel), and a line saying why the control is grey. Shared by `on` and
/// by controls that are painted, not widgets (the sectors of the radial menu).
pub fn fill(
    ui: &mut egui::Ui,
    title: &str,
    short: &str,
    long: &str,
    open: bool,
    why_not: Option<&str>,
) {
    capsule(ui, |ui, t| {
        ui.set_max_width(320.0);
        ui.label(RichText::new(title).strong().color(t.tooltip_text));
        ui.label(RichText::new(short).color(t.tooltip_text));
        if open {
            ui.add_space(4.0);
            ui.label(RichText::new(long).color(t.tooltip_text));
        }
        if let Some(w) = why_not {
            ui.add_space(4.0);
            ui.label(RichText::new(w).color(paint::tooltip_warning(t)));
        }
        if !open {
            ui.add_space(4.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.label(RichText::new(HINT).small().color(paint::tooltip_muted(t)));
            });
        }
    });
}

// ---------------------------------------------------------------------------------------------
// "What is this?": the help mode. Press the button at the right of the status bar (or Shift+F1; both keys are taken in `app.rs`),
// the pointer becomes the help cursor, and a click on any control shows its long tip instead of
// pressing it. Esc, the button again or Shift+F1 leave the mode. While it is on, every control
// that has a tip reports its place and its key here (`note_for_help`); a transparent sheet over
// the window takes the click, and the control under it (the smallest one that holds the point)
// is explained.

/// The key and name of the status bar button that switches the mode on and off.
pub const HELP_KEY: &str = "What is this?";

/// A control seen this frame, for the help mode to find the one that was clicked.
#[derive(Clone)]
struct Seen {
    key: String,
    title: String,
    rect: egui::Rect,
}

/// The control that was explained last: its key, name and place.
#[derive(Clone)]
struct Shown {
    key: String,
    title: String,
    rect: egui::Rect,
}

fn mode_id() -> egui::Id {
    egui::Id::new("help-mode-on")
}

fn seen_id() -> egui::Id {
    egui::Id::new("help-mode-seen")
}

fn shown_id() -> egui::Id {
    egui::Id::new("help-mode-shown")
}

/// Whether the help mode is on.
pub fn help_mode(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(mode_id())).unwrap_or(false)
}

/// Switch the help mode on or off. Leaving it also puts the explanation away.
pub fn set_help_mode(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| {
        d.insert_temp(mode_id(), on);
        d.remove::<Vec<Seen>>(seen_id());
        if !on {
            d.remove::<Shown>(shown_id());
        }
    });
    ctx.request_repaint();
}

/// The key of the control explained now, if the help mode has shown one.
pub fn help_shown(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<Shown>(shown_id())).map(|s| s.key)
}

fn note_for_help(resp: &egui::Response, key: &str, title: &str) {
    if !help_mode(&resp.ctx) {
        return;
    }
    let seen = Seen {
        key: key.to_owned(),
        title: title.to_owned(),
        rect: resp.rect,
    };
    resp.ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Seen>>(seen_id()).push(seen);
    });
}

/// Draw the help mode over the window: the help cursor, the sheet that takes the click, and the
/// explanation of the control that was clicked. Called once at the end of each frame.
pub fn help_overlay(ctx: &egui::Context) {
    if !help_mode(ctx) {
        return;
    }
    ctx.set_cursor_icon(egui::CursorIcon::Help);
    let screen = ctx.content_rect();
    // what the controls reported while this frame was drawn; the next frame starts afresh
    let seen: Vec<Seen> =
        ctx.data_mut(|d| d.remove_temp::<Vec<Seen>>(seen_id()).unwrap_or_default());
    let sheet = egui::Area::new(egui::Id::new("help-mode-sheet"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            ui.allocate_response(screen.size(), egui::Sense::click())
        });
    ctx.move_to_top(sheet.response.layer_id);
    let r = sheet.inner;
    if r.clicked()
        && let Some(at) = r.interact_pointer_pos()
    {
        let hit = seen
            .iter()
            .filter(|s| s.rect.contains(at))
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()));
        match hit {
            Some(s) if s.key == HELP_KEY => {
                set_help_mode(ctx, false);
                return;
            }
            Some(s) => {
                let shown = Shown {
                    key: s.key.clone(),
                    title: s.title.clone(),
                    rect: s.rect,
                };
                ctx.data_mut(|d| d.insert_temp(shown_id(), shown));
            }
            // a click on nothing explained puts the last explanation away
            None => ctx.data_mut(|d| {
                d.remove::<Shown>(shown_id());
            }),
        }
    }
    let Some(shown) = ctx.data(|d| d.get_temp::<Shown>(shown_id())) else {
        return;
    };
    egui::Area::new(egui::Id::new("help-mode-tip"))
        .order(egui::Order::Tooltip)
        .fixed_pos(shown.rect.left_bottom() + egui::vec2(0.0, 4.0))
        .constrain(true)
        .interactable(false)
        .show(ctx, |ui| match tip(&shown.key) {
            Some((short, long)) => fill(ui, &shown.title, short, long, true, None),
            None => capsule(ui, |ui, t| {
                ui.set_max_width(320.0);
                ui.label(RichText::new(&shown.title).strong().color(t.tooltip_text));
                ui.label(RichText::new("No help text for this control yet.").color(t.tooltip_text));
            }),
        });
}
