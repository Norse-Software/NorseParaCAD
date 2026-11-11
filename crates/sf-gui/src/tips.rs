//! Tooltips. Hovering a button shows its name, a short line, and a reminder that pressing the
//! mouse wheel over it gives more; pressing the wheel shows a longer explanation in plain English
//! (`tips_data.rs`) for as long as the pointer stays on the button.

use eframe::egui::{self, Align, Layout, RichText};

pub use crate::tips_data::{TIPS, tip};

/// The line that tells the person about the longer explanation.
pub const HINT: &str = "Press mousewheel for extended tooltips";

/// Put the tooltip of `key` on a button. `title` is the name to show (in the language in use),
/// `why_not` a line to add when the button cannot be used now. A button with no tip in the table
/// still gets its name.
pub fn on(resp: egui::Response, key: &str, title: &str, why_not: Option<&str>) -> egui::Response {
    let Some((short, long)) = tip(key) else {
        return resp.on_hover_ui(|ui| {
            ui.label(title);
            if let Some(w) = why_not {
                ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
            }
        });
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
    if open {
        // egui puts a tooltip away after a click; this one stays until the pointer leaves
        let _ = egui::Tooltip::for_widget(&resp).show(content);
        resp
    } else if resp.enabled() {
        resp.on_hover_ui(content)
    } else {
        resp.on_disabled_hover_ui(content)
    }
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
    ui.set_max_width(320.0);
    ui.label(RichText::new(title).strong());
    ui.label(short);
    if open {
        ui.add_space(4.0);
        ui.label(long);
    }
    if let Some(w) = why_not {
        ui.add_space(4.0);
        ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
    }
    if !open {
        ui.add_space(4.0);
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.label(RichText::new(HINT).weak().small());
        });
    }
}
