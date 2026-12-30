//! The right-hand panel of the Print tab (tester feedback 6.19 and 6.20). In the other tabs the
//! panel holds the CAD Properties and Parameters; in the Print tab those are no use, so it holds
//! print controls instead: the **Preview Slice** button, the layer preview's numbers (layer
//! height, first layer, ghost) and the numbers of the selected support. The left sidebar
//! (`printsidebar.rs`) keeps the printer, the filaments, the objects and the settings tabs.
//!
//! Everything here is a view over commands that exist already (`print.layers`,
//! `print.layers_set`, `print.support_set`); nothing is worked out here.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};

use crate::shell::Shell;

/// How much larger than the theme's body sizes the Print panels draw their text (the sidebar
/// used the small sizes; the tester could not read it).
pub const TEXT_SCALE: f32 = 1.08;

/// A panel narrower than this (points) keeps the compact text sizes.
pub const NARROW: f32 = 300.0;

/// Make the text of this panel larger and give the rows more air (the panels of the Print tab).
pub fn roomier(ui: &mut egui::Ui) {
    // (in a narrow panel the compact sizes stay: rows that cannot wrap would stick out)
    if ui.available_width() < NARROW {
        return;
    }
    let style = ui.style_mut();
    for font in style.text_styles.values_mut() {
        font.size *= TEXT_SCALE;
    }
    style.spacing.item_spacing.y += 2.0;
}

impl Shell {
    /// The right-hand panel while the Print tab is in front.
    pub fn print_right_ui(&mut self, ui: &mut egui::Ui) {
        roomier(ui);
        crate::theme::panel::title(ui, "Print options");
        // (both ways: a vertical-only area takes the width of its widest row and would widen the
        // card or the dock leaf the panel is in)
        let wrap_at = (ui.available_width() - 6.0).max(60.0);
        egui::ScrollArea::both()
            .id_salt("print right panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(wrap_at);
                self.print_preview_slice_button(ui);
                crate::theme::panel::section(ui, "Layers");
                self.print_layers_panel(ui);
                crate::theme::panel::section(ui, "Selected support");
                let mut send: crate::printsidebar::Send = Vec::new();
                if self.print.support.selected.is_some() {
                    self.print_support_selected_ui(ui, &mut send);
                } else {
                    ui.label(
                        RichText::new(
                            "Click a support in the 3D view to see and change its numbers here.",
                        )
                        .weak(),
                    );
                }
                for (name, args) in send {
                    self.print_send(name, args);
                }
            });
    }

    /// The button that shows where the layers lie (the layer preview with the default 0.2 mm
    /// layer height and the slider at the right edge of the 3D view). Not a slicer.
    fn print_preview_slice_button(&mut self, ui: &mut egui::Ui) {
        let usable = self.print_part().is_some();
        let on = self.print_layers().is_some_and(|l| l.on);
        let button = egui::Button::selectable(on, RichText::new("Preview Slice").strong());
        // (not as wide as the panel: a button of the full width plus its padding made the scrolled
        // content wider than the panel, and the sidebar's number fields lost their Enter)
        let b = ui.add_enabled(usable, button.min_size(egui::vec2(0.0, 32.0)));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, usable, "Preview Slice"));
        let why = (!usable).then_some("Needs a part: open or make one");
        if crate::tips::on(b, "print:Preview slice", "Preview Slice", why).clicked() {
            self.print_layers_switch(!on);
        }
        ui.label(
            RichText::new("A mock slice at the layer height below: no G-code, no toolpaths.")
                .weak()
                .small(),
        );
    }
}
