//! Help > Keyboard shortcuts: one window that lists every key by area. The list is made from the
//! key map itself (`shortcuts::ACTIONS` with the keys now in use, the tool keys of the Print
//! tab from `printtools::TOOLS`), so a key that is added or changed there shows here by itself;
//! only the keys that are not in a map (Esc, F1, Delete and so on) are written out in [`FIXED`],
//! and a test checks that every key of the maps is in the list.

use eframe::egui::{self, RichText};

use crate::shell::Shell;
use crate::shortcuts::Keys;

/// The key that opens the window.
pub const OPEN_KEY: &str = "F1";

/// The keys that are not in a map: (area, keys, what it does).
pub const FIXED: [(&str, &str, &str); 12] = [
    ("Everywhere", "F1", "Show this list of keyboard shortcuts"),
    (
        "Everywhere",
        "Esc",
        "Leave the tool or close the window on top",
    ),
    (
        "Everywhere",
        "Middle mouse button",
        "On a button: open its longer explanation",
    ),
    (
        "Everywhere",
        "Enter / Tab",
        "In a number field: accept it (Enter) or go on to the next (Tab)",
    ),
    (
        "3D view",
        "Left drag",
        "Turn the view (the Print tab's tools may use it)",
    ),
    ("3D view", "Right drag", "Open the radial menu"),
    ("3D view", "Middle drag", "Move the view"),
    (
        "Model tree",
        "F2",
        "Rename the feature or sketch selected in the tree",
    ),
    (
        "Sketch",
        "Delete / Backspace",
        "Delete the selected sketch items",
    ),
    ("Print tab", "Delete", "Delete the selected support"),
    (
        "Print tab",
        "Up / Down / Home / End",
        "Layer slider: one layer up or down, the first, the last",
    ),
    (
        "Print tab",
        "Wheel over the slider",
        "One layer for each notch",
    ),
];

/// A row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub keys: String,
    pub what: String,
}

/// An area of the program with its keys.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub name: &'static str,
    pub rows: Vec<Row>,
}

/// The area an action of the key map belongs to.
fn area_of(action: &str) -> &'static str {
    match action {
        "New" | "Open" | "Save" | "Save As" | "Quit" => "File",
        "Undo" | "Redo" => "Edit",
        "Fit" | "Front" | "Top" | "Right" | "Iso" | "Wireframe" | "Theme" => "View",
        _ => "General",
    }
}

/// The whole list, by area, with the keys as they are now (a key the person has changed shows
/// as changed).
pub fn sheet(keys: &Keys) -> Vec<Area> {
    let mut areas: Vec<Area> = Vec::new();
    let mut push = |name: &'static str, keys: String, what: String| {
        let row = Row { keys, what };
        match areas.iter_mut().find(|a| a.name == name) {
            Some(a) => a.rows.push(row),
            None => areas.push(Area {
                name,
                rows: vec![row],
            }),
        }
    };
    for (action, what) in crate::shortcuts::ACTIONS {
        if let Some(c) = keys.get(action) {
            push(area_of(action), c.text(), what.to_owned());
        }
    }
    // the commands of the ribbon the person gave a key
    for (command, c) in keys.own_commands() {
        push("General", c.text(), command.to_owned());
    }
    for t in &crate::printtools::TOOLS {
        let what = format!("Print tab, toolbar: {}", t.name);
        match t.key {
            Some(k) => push("Print tab", k.name().to_owned(), what),
            None => push("Print tab", "(button only)".to_owned(), what),
        }
    }
    for (area, k, what) in FIXED {
        push(area, k.to_owned(), what.to_owned());
    }
    // the areas in the order a person meets them
    let order = [
        "Everywhere",
        "File",
        "Edit",
        "View",
        "3D view",
        "Sketch",
        "Print tab",
        "General",
    ];
    areas.sort_by_key(|a| {
        order
            .iter()
            .position(|o| *o == a.name)
            .unwrap_or(order.len())
    });
    areas
}

impl Shell {
    /// The Keyboard shortcuts window.
    pub fn shortcut_sheet_ui(&mut self, ctx: &egui::Context) {
        if !self.sheet_open {
            return;
        }
        let mut open = true;
        let areas = sheet(&self.keys);
        // Centred in the work area under the ribbon; the height follows a small window.
        let screen = ctx.content_rect();
        let top = self.ribbon_rect.bottom().max(screen.top()) + 8.0;
        let room = (screen.bottom() - top - 8.0).max(120.0);
        let width = 440.0_f32.min((screen.width() - 16.0).max(200.0));
        let height = 520.0_f32.min(room);
        let pos = egui::pos2(
            (screen.center().x - width / 2.0).max(screen.left()),
            top + (room - height) / 2.0,
        );
        egui::Window::new("Keyboard shortcuts")
            .open(&mut open)
            .collapsible(false)
            .default_pos(pos)
            .default_width(width)
            .default_height(height)
            .max_height(room)
            .constrain_to(egui::Rect::from_min_max(
                egui::pos2(screen.left(), top),
                screen.max,
            ))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for a in &areas {
                            ui.add_space(4.0);
                            ui.label(RichText::new(a.name).strong());
                            egui::Grid::new(("shortcut-area", a.name))
                                .num_columns(2)
                                .spacing(egui::vec2(14.0, 3.0))
                                .show(ui, |ui| {
                                    for r in &a.rows {
                                        ui.label(RichText::new(r.keys.as_str()).monospace());
                                        ui.add(egui::Label::new(r.what.as_str()).wrap());
                                        ui.end_row();
                                    }
                                });
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Keys of the first group can be changed in Settings.")
                                .weak()
                                .small(),
                        );
                    });
            });
        if !open {
            self.sheet_open = false;
        }
    }
}
