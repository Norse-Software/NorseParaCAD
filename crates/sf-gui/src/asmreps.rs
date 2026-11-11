//! The Representations window of an assembly: one table per kind (design views, positions, levels
//! of detail) with Master and the named ones, Activate and Delete per row, a name and New, and
//! under the table what the chosen one holds: per component Shown and Colour (a design view), per
//! constraint and joint its value (a position), per component its level (a level of detail). Every
//! change is one `assembly.representation_*` command, as an agent gives it; the table is read
//! again with `assembly.representation_list` after each.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

const RED: Color32 = Color32::from_rgb(220, 80, 70);

/// The kinds, as the command calls them and as the window says them.
pub const KINDS: [(&str, &str, &str); 3] = [
    ("design_view", "Design Views", "design_views"),
    ("position", "Positions", "positions"),
    ("lod", "Levels of Detail", "lods"),
];

/// The window's state.
#[derive(Debug, Clone, Default)]
pub struct RepsWin {
    /// Which kind is shown (0, 1, 2 in `KINDS`).
    pub kind: usize,
    /// The last answer of `assembly.representation_list`.
    pub list: Value,
    /// The components, constraints and joints of the assembly (from `assembly.info`).
    pub info: Value,
    /// The one whose entries are shown under the table.
    pub chosen: Option<String>,
    /// The name typed for a new one.
    pub new_name: String,
    /// Text being typed into an entry, by its label, until it is sent.
    pub editing: std::collections::HashMap<String, String>,
    pub error: Option<String>,
    /// A command has been sent and not answered.
    pub busy: bool,
}

impl RepsWin {
    fn active(&self) -> String {
        let k = KINDS[self.kind].0;
        self.list["active"][k]
            .as_str()
            .unwrap_or("Master")
            .to_owned()
    }

    fn names(&self) -> Vec<String> {
        self.list[KINDS[self.kind].2]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|v| v["name"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn entry(&self, name: &str) -> Value {
        self.list[KINDS[self.kind].2]
            .as_array()
            .and_then(|l| l.iter().find(|v| v["name"].as_str() == Some(name)).cloned())
            .unwrap_or(Value::Null)
    }
}

fn names_of(info: &Value, key: &str) -> Vec<String> {
    info[key]
        .as_array()
        .map(|l| {
            l.iter()
                .filter_map(|v| v["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

impl Shell {
    /// The Representations button.
    pub fn reps_button(&mut self, name: &str) -> bool {
        if name != "Representations" {
            return false;
        }
        self.reps = Some(RepsWin::default());
        self.reps_refresh();
        true
    }

    fn reps_refresh(&mut self) {
        let doc = self.docs.get(self.active).and_then(|d| d.id.clone());
        if let Some(l) = &self.live {
            let mut a = json!({});
            if let Some(d) = doc {
                a["doc"] = json!(d);
            }
            l.command("assembly.representation_list", a.clone());
            l.command("assembly.info", a);
        }
    }

    /// An answer for the window. True when it was dealt with in full.
    pub fn reps_answered(&mut self, name: &str, result: &Value) -> bool {
        let Some(w) = self.reps.as_mut() else {
            return false;
        };
        let ok = result["ok"] == json!(true);
        match name {
            "assembly.representation_list" => {
                if ok {
                    w.list = result["result"].clone();
                }
                true
            }
            "assembly.info" => {
                if ok {
                    w.info = result["result"].clone();
                }
                false
            }
            n if n.starts_with("assembly.representation_") => {
                w.busy = false;
                if ok {
                    w.error = None;
                    w.editing.clear();
                } else {
                    let e = &result["error"];
                    let mut t = e["message"].as_str().unwrap_or("It failed.").to_owned();
                    if let Some(h) = e["hint"].as_str() {
                        t.push(' ');
                        t.push_str(h);
                    }
                    w.error = Some(t);
                }
                self.reps_refresh();
                false
            }
            _ => false,
        }
    }

    /// The Representations window, when it is open.
    pub fn reps_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.reps.take() else {
            return;
        };
        let mut open = true;
        let mut close = false;
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let kind = KINDS[w.kind].0;
        self.centred(egui::Window::new("Representations"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (k, (_, label, _)) in KINDS.iter().enumerate() {
                        let r = ui.selectable_label(w.kind == k, *label);
                        let l = (*label).to_owned();
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                w.kind == k,
                                l.clone(),
                            )
                        });
                        if crate::tips::on(r, &format!("reps:{label}"), label, None).clicked() {
                            w.kind = k;
                            w.chosen = None;
                        }
                    }
                });
                ui.separator();
                let active = w.active();
                let mut rows = vec!["Master".to_owned()];
                rows.extend(w.names());
                egui::Grid::new("reps_table").striped(true).show(ui, |ui| {
                    ui.label(RichText::new("Name").strong());
                    ui.label(RichText::new("Active").strong());
                    ui.label("");
                    ui.end_row();
                    for n in &rows {
                        let r = ui.selectable_label(w.chosen.as_deref() == Some(n.as_str()), n);
                        let l = format!("Representation {n}");
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                false,
                                l.clone(),
                            )
                        });
                        if crate::tips::on(r, "reps:Choose", n, None).clicked() {
                            w.chosen = (n != "Master").then(|| n.clone());
                        }
                        let on = *n == active;
                        let a = ui.add_enabled(
                            !on && !w.busy,
                            egui::Button::new(if on { "Active" } else { "Activate" }),
                        );
                        let l = format!("Activate {n}");
                        a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !on, l.clone()));
                        if crate::tips::on(a, "reps:Activate", "Activate", None).clicked() {
                            send.push((
                                "assembly.representation_activate",
                                json!({"kind": kind, "name": n}),
                            ));
                        }
                        if n == "Master" {
                            ui.label("");
                        } else {
                            let x = ui.add_enabled(!w.busy, egui::Button::new("Delete"));
                            let l = format!("Delete {n}");
                            x.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, l.clone())
                            });
                            if crate::tips::on(x, "reps:Delete", "Delete", None).clicked() {
                                send.push((
                                    "assembly.representation_delete",
                                    json!({"kind": kind, "name": n}),
                                ));
                                if w.chosen.as_deref() == Some(n.as_str()) {
                                    w.chosen = None;
                                }
                            }
                        }
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let t =
                        ui.add(egui::TextEdit::singleline(&mut w.new_name).desired_width(140.0));
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "New representation name")
                    });
                    crate::tips::on(t, "reps:Name", "Name", None);
                    let can = !w.new_name.trim().is_empty() && !w.busy;
                    let b = ui.add_enabled(can, egui::Button::new("New"));
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, can, "New representation")
                    });
                    if crate::tips::on(b, "reps:New", "New", None).clicked() {
                        let n = w.new_name.trim().to_owned();
                        send.push((
                            "assembly.representation_create",
                            json!({"kind": kind, "name": n}),
                        ));
                        w.chosen = Some(n);
                        w.new_name.clear();
                    }
                });
                if let Some(chosen) = w.chosen.clone() {
                    ui.separator();
                    ui.label(RichText::new(format!("{chosen}:")).strong());
                    let entry = w.entry(&chosen);
                    reps_entries(ui, &mut w, kind, &chosen, &entry, &mut send);
                }
                if let Some(e) = &w.error {
                    ui.colored_label(RED, e.as_str());
                }
                ui.separator();
                let c = ui.button("Close");
                c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close"));
                if crate::tips::on(c, "reps:Close", "Close", None).clicked() {
                    close = true;
                }
            });
        if !send.is_empty() {
            let doc = self.docs.get(self.active).and_then(|d| d.id.clone());
            if let Some(l) = &self.live {
                for (n, mut a) in send {
                    if let Some(d) = &doc {
                        a["doc"] = json!(d);
                    }
                    w.busy = true;
                    l.command(n, a);
                }
            }
        }
        if open && !close {
            self.reps = Some(w);
        }
    }
}

/// A text field that sends its value when Enter is pressed or it loses focus.
fn sent_field(
    ui: &mut egui::Ui,
    w: &mut RepsWin,
    label: &str,
    now: &str,
    tip: &str,
) -> Option<String> {
    let mut text = w
        .editing
        .get(label)
        .cloned()
        .unwrap_or_else(|| now.to_owned());
    let t = ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0));
    let l = label.to_owned();
    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, l.clone()));
    let t = crate::tips::on(t, tip, label, None);
    let done = t.lost_focus() && text.trim() != now;
    if t.changed() || t.has_focus() {
        w.editing.insert(label.to_owned(), text.clone());
    }
    if done {
        w.editing.remove(label);
        return Some(text.trim().to_owned());
    }
    None
}

/// What the chosen representation holds, each entry a control that sends a set.
fn reps_entries(
    ui: &mut egui::Ui,
    w: &mut RepsWin,
    kind: &'static str,
    chosen: &str,
    entry: &Value,
    send: &mut Vec<(&'static str, Value)>,
) {
    let components = names_of(&w.info, "occurrences");
    let set = |extra: Value| {
        let mut a = json!({"kind": kind, "name": chosen});
        if let (Some(a), Some(e)) = (a.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                a.insert(k.clone(), v.clone());
            }
        }
        ("assembly.representation_set", a)
    };
    egui::Grid::new("reps_entries")
        .striped(true)
        .show(ui, |ui| match kind {
            "design_view" => {
                ui.label(RichText::new("Component").strong());
                ui.label(RichText::new("Shown").strong());
                ui.label(RichText::new("Colour").strong());
                ui.end_row();
                for c in &components {
                    ui.label(c);
                    let e = &entry["components"][c];
                    let mut shown = e["visible"].as_bool().unwrap_or(true);
                    let r = ui.checkbox(&mut shown, "");
                    let l = format!("Shown {c}");
                    r.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, shown, l.clone())
                    });
                    if crate::tips::on(r, "reps:Shown", "Shown", None).changed() {
                        send.push(set(json!({"component": c, "visible": shown})));
                    }
                    let now = e["colour"].as_str().unwrap_or("");
                    if let Some(t) = sent_field(ui, w, &format!("Colour {c}"), now, "reps:Colour") {
                        send.push(set(json!({"component": c, "colour": t})));
                    }
                    ui.end_row();
                }
            }
            "position" => {
                ui.label(RichText::new("Constraint or joint").strong());
                ui.label(RichText::new("Value").strong());
                ui.end_row();
                let constraints: Vec<(String, String)> = w.info["constraints"]
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .filter_map(|c| {
                                Some((
                                    c["name"].as_str()?.to_owned(),
                                    c["offset"].as_str().unwrap_or("0").to_owned(),
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for (c, master) in &constraints {
                    ui.label(c);
                    let now = entry["constraints"][c]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| master.clone());
                    if let Some(t) = sent_field(ui, w, &format!("Value {c}"), &now, "reps:Value") {
                        send.push(set(json!({"constraint": c, "value": t})));
                    }
                    ui.end_row();
                }
                for j in names_of(&w.info, "joints") {
                    ui.label(&j);
                    let e = &entry["joints"][&j];
                    let now = e["value"]
                        .as_f64()
                        .or_else(|| e["slide"].as_f64())
                        .map_or_else(String::new, crate::params::trim_number);
                    if let Some(t) = sent_field(ui, w, &format!("Value {j}"), &now, "reps:Value") {
                        match t.parse::<f64>() {
                            Ok(x) => send.push(set(json!({"joint": j, "value": x}))),
                            Err(_) => w.error = Some(format!("The value of {j} must be a number.")),
                        }
                    }
                    ui.end_row();
                }
            }
            _ => {
                ui.label(RichText::new("Component").strong());
                ui.label(RichText::new("Level").strong());
                ui.end_row();
                for c in &components {
                    ui.label(c);
                    let now = entry["components"][c].as_str().unwrap_or("Full").to_owned();
                    let label = format!("Level {c}");
                    let mut chosen_level: Option<&str> = None;
                    let r = egui::ComboBox::from_id_salt(("reps_level", c))
                        .selected_text(now.clone())
                        .show_ui(ui, |ui| {
                            for l in ["Full", "Simplified", "Box"] {
                                if ui.selectable_label(now == l, l).clicked() {
                                    chosen_level = Some(l);
                                }
                            }
                        });
                    r.response.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::ComboBox, true, label.clone())
                    });
                    crate::tips::on(r.response, "reps:Level", "Level", None);
                    if let Some(l) = chosen_level {
                        send.push(set(json!({"component": c, "level": l})));
                    }
                    ui.end_row();
                }
                ui.label("Holes filled up to (mm)");
                let now = entry["hole_limit"]
                    .as_f64()
                    .map_or_else(|| "10".to_owned(), crate::params::trim_number);
                if let Some(t) = sent_field(ui, w, "Hole limit", &now, "reps:Hole limit") {
                    match t.parse::<f64>() {
                        Ok(x) => send.push(set(json!({"hole_limit": x}))),
                        Err(_) => w.error = Some("The hole limit must be a number.".to_owned()),
                    }
                }
                ui.end_row();
            }
        });
}
