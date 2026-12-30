//! The "Bed" part of the Print (preview) window (F20): a drop-down with the beds used last, the
//! beds saved under a name and the starter printers, the shape and the front edge, a name field
//! with "Save as..." and "Delete" for a saved bed. Every control gives one of the commands
//! `print.bed_use`, `print.bed_save`, `print.bed_delete`, `print.set_plate` (the same an agent
//! gives); the lists are the answer of `print.bed_list`. The window will be rebuilt later as a
//! docked sidebar; this stays small.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The shapes and front edges the window offers: the word the commands take and what is shown.
pub const SHAPES: [(&str, &str); 2] = [("rectangle", "Rectangle"), ("round", "Round")];
pub const FRONTS: [(&str, &str); 4] = [
    ("south", "South (y = 0)"),
    ("north", "North (y = depth)"),
    ("east", "East (x = width)"),
    ("west", "West (x = 0)"),
];

/// What the Bed part holds.
#[derive(Default)]
pub struct BedUi {
    /// The last answer of `print.bed_list`, `print.bed_save` or `print.bed_delete`.
    pub list: Option<Value>,
    /// The name typed for "Save as...".
    pub name: String,
    /// The shape and front edge as typed (they follow the document's plate when it answers).
    pub shape: String,
    pub front: String,
    /// "Show bed" is off: the plate is drawn without the bed.
    pub hidden: bool,
}

impl BedUi {
    /// Take the shape and the front from the `plate` of a `print.get` answer.
    pub fn follow(&mut self, plate: &Value) {
        self.shape = plate["shape"].as_str().unwrap_or("rectangle").to_owned();
        self.front = plate["front"].as_str().unwrap_or("south").to_owned();
    }

    fn profiles(&self, key: &str) -> Vec<Value> {
        self.list
            .as_ref()
            .and_then(|l| l[key].as_array().cloned())
            .unwrap_or_default()
    }

    /// The name of the profile whose numbers the document's plate has: a saved one first, then a
    /// starter, then one of the last used; `Custom` when none.
    pub fn current(&self, plate: &Value) -> String {
        let same = |p: &Value| {
            ["width", "depth", "height", "shape", "front"]
                .iter()
                .all(|k| p[*k] == plate[*k])
        };
        for key in ["saved", "starters", "last_used"] {
            if let Some(p) = self.profiles(key).iter().find(|p| same(p)) {
                return p["name"].as_str().unwrap_or("Custom").to_owned();
            }
        }
        "Custom".to_owned()
    }

    /// Whether the document's plate is a saved profile (then it can be deleted).
    pub fn is_saved(&self, name: &str) -> bool {
        self.profiles("saved").iter().any(|p| p["name"] == name)
    }
}

fn label_of(words: &[(&str, &str)], word: &str) -> String {
    words
        .iter()
        .find(|(w, _)| *w == word)
        .map_or(word, |(_, l)| l)
        .to_owned()
}

impl Shell {
    /// Why Save as... is grey, if it is.
    pub fn print_bed_save_why_grey(&self) -> Option<String> {
        let n = self.print.bed.name.trim();
        if n.is_empty() {
            return Some("Type a name for the bed first".into());
        }
        None
    }

    /// The Bed part of the window. `plate` is the `plate` of the last `print.get`; commands go to
    /// `send`.
    pub fn print_bed_section(
        &mut self,
        ui: &mut egui::Ui,
        plate: &Value,
        send: &mut Vec<(&'static str, Value)>,
    ) {
        let current = self.print.bed.current(plate);
        // the profile
        ui.horizontal_wrapped(|ui| {
            ui.label("Bed");
            let last = self.print.bed.profiles("last_used");
            let saved = self.print.bed.profiles("saved");
            let starters = self.print.bed.profiles("starters");
            let mut choice: Option<String> = None;
            let combo = egui::ComboBox::from_id_salt("print bed profile")
                .selected_text(current.clone())
                .width((ui.available_width() - 56.0).clamp(90.0, 220.0))
                // the list is long (last used, saved, starters): room for it without scrolling
                .height(700.0)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(current == "Custom", "Custom").clicked() {
                        choice = Some("Custom".into());
                    }
                    for (title, items, prefix) in [
                        ("Last used", &last, "Recent: "),
                        ("Saved", &saved, ""),
                        ("Starters", &starters, ""),
                    ] {
                        if items.is_empty() {
                            continue;
                        }
                        ui.separator();
                        ui.label(RichText::new(title).weak().small());
                        for p in items {
                            let name = p["name"].as_str().unwrap_or("");
                            let text = format!("{prefix}{name}");
                            if ui.selectable_label(false, text).clicked() {
                                choice = Some(name.to_owned());
                            }
                        }
                    }
                });
            combo
                .response
                .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Bed profile"));
            crate::tips::on(combo.response, "print:Bed profile", "Bed profile", None);
            match choice.as_deref() {
                Some("Custom") => {
                    self.status = "Bed: type the size below and press Apply".into();
                }
                Some(name) => {
                    // a name from the last-used list stands for its own numbers (they may be
                    // typed ones called Custom, which cannot be looked up by name)
                    let from_last = last.iter().find(|p| {
                        p["name"] == name
                            && !saved.iter().any(|s| s["name"] == name)
                            && !starters.iter().any(|s| s["name"] == name)
                    });
                    match from_last {
                        Some(p) => send.push((
                            "print.bed_use",
                            json!({"name": name, "width": p["width"], "depth": p["depth"],
                                "height": p["height"], "shape": p["shape"], "front": p["front"]}),
                        )),
                        None => send.push(("print.bed_use", json!({"name": name}))),
                    }
                }
                None => {}
            }
            if current != "Custom" {
                // in one piece: when it does not fit beside the drop-down it goes to the next
                // line whole (it was cut after "256 x" in the docked sidebar)
                ui.add(egui::Label::new(RichText::new(plate_text(plate)).weak()).extend());
            }
        });
        // shape and front edge: a row each (a drop-down cannot wrap inside a row)
        ui.vertical(|ui| {
            for (what, key, words, salt) in [
                ("Shape", "print:Bed shape", &SHAPES[..], "print bed shape"),
                (
                    "Front edge",
                    "print:Bed front edge",
                    &FRONTS[..],
                    "print bed front",
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.label(what);
                    let now = if what == "Shape" {
                        self.print.bed.shape.clone()
                    } else {
                        self.print.bed.front.clone()
                    };
                    let mut want = now.clone();
                    let combo = egui::ComboBox::from_id_salt(salt)
                        .selected_text(label_of(words, &now))
                        .width(if what == "Shape" { 90.0 } else { 140.0 })
                        .show_ui(ui, |ui| {
                            for (w, l) in words {
                                ui.selectable_value(&mut want, (*w).to_owned(), *l);
                            }
                        });
                    let name = if what == "Shape" {
                        "Bed shape"
                    } else {
                        "Bed front edge"
                    };
                    combo
                        .response
                        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, name));
                    crate::tips::on(combo.response, key, name, None);
                    if want != now {
                        // typed, applied with the size by Apply plate
                        if what == "Shape" {
                            self.print.bed.shape = want;
                        } else {
                            self.print.bed.front = want;
                        }
                    }
                });
            }
        });
        // the bed in the picture
        let mut shown = !self.print.bed.hidden;
        let c = crate::theme::paint::checkbox(ui, &mut shown, "Show bed");
        c.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, shown, "Show bed".to_owned())
        });
        crate::tips::on(c, "print:Show bed", "Show bed", None);
        self.print.bed.hidden = !shown;
        // save and delete
        ui.horizontal_wrapped(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.print.bed.name)
                    .hint_text("Name")
                    .desired_width(150.0),
            );
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Bed name"));
            crate::tips::on(r, "print:Bed name", "Bed name", None);
            let why = self.print_bed_save_why_grey();
            let b = ui.add_enabled(why.is_none(), egui::Button::new("Save as..."));
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, why.is_none(), "Save bed as"));
            let b = crate::tips::on(b, "print:Save bed", "Save as...", why.as_deref());
            if b.clicked() && why.is_none() {
                let p = self.print.plate;
                let name = self.print.bed.name.trim().to_owned();
                send.push((
                    "print.bed_save",
                    json!({"name": name, "width": p[0], "depth": p[1], "height": p[2],
                        "shape": self.print.bed.shape, "front": self.print.bed.front}),
                ));
                // use it: the document gets the numbers (it had them typed, maybe not applied)
                // and the bed is first in the last-used list (the numbers are sent too: the
                // commands run side by side, so this one cannot wait for the save)
                send.push((
                    "print.bed_use",
                    json!({"name": name, "width": p[0], "depth": p[1], "height": p[2],
                        "shape": self.print.bed.shape, "front": self.print.bed.front}),
                ));
                self.print.bed.name.clear();
            }
            let saved = self.print.bed.is_saved(&current);
            let why = (!saved).then_some("Only a saved bed can be deleted");
            let b = ui.add_enabled(saved, egui::Button::new("Delete"));
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, saved, "Delete bed"));
            let b = crate::tips::on(b, "print:Delete bed", "Delete", why);
            if b.clicked() && saved {
                send.push(("print.bed_delete", json!({"name": current})));
            }
        });
    }
}

/// "256 x 256 x 256 mm" for a plate.
fn plate_text(plate: &Value) -> String {
    let n = |k: &str| crate::sheetui::nice(plate[k].as_f64().unwrap_or(0.0));
    format!("{} x {} x {} mm", n("width"), n("depth"), n("height"))
}
