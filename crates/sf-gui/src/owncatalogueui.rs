//! The Own Catalogue window: the person's own parts (and the project's), each a table of variants
//! over some of the part's parameters with the supplier's data (vendor, article number, cost,
//! mass and any other property) per variant. The open part is added as a new entry, cells and
//! properties are typed into the table, variants added, deleted and placed in the assembly in
//! front, and the table goes out to and comes in from a CSV file. Every change is one
//! `catalog.own_*` command, as an agent gives it; the list is read again after each.

use std::collections::HashMap;

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::docs::Kind;
use crate::shell::Shell;

/// The tooltip keys of the window's controls (the ribbon button's key is `Own Catalogue`).
pub const TIP_KEYS: [&str; 19] = [
    "owncat:Shared",
    "owncat:Project",
    "owncat:User",
    "owncat:Entry",
    "owncat:Cell",
    "owncat:Property",
    "owncat:Insert",
    "owncat:Delete variant",
    "owncat:Variant name",
    "owncat:Add variant",
    "owncat:Property name",
    "owncat:Add property",
    "owncat:Entry name",
    "owncat:Add open part",
    "owncat:CSV file",
    "owncat:Export CSV",
    "owncat:Import CSV",
    "owncat:Delete entry",
    "owncat:Close",
];

/// The window's state.
#[derive(Debug, Clone, Default)]
pub struct OwnCatWin {
    /// The user's catalogue rather than the project's.
    pub user: bool,
    /// The catalogue folders the open project names: as written in its file, and where they are.
    pub folders: Vec<(String, String)>,
    /// The one of them that is shown, by where it is.
    pub folder: Option<String>,
    /// The last answer of `catalog.own_list`.
    pub list: Value,
    /// The entry shown, by name.
    pub chosen: Option<String>,
    /// Text being typed into a cell, by its label, until it is sent.
    pub editing: HashMap<String, String>,
    pub new_variant: String,
    pub new_property: String,
    pub new_entry: String,
    pub csv: String,
    pub error: Option<String>,
    pub note: Option<String>,
    /// A command has been sent and not answered.
    pub busy: bool,
}

impl OwnCatWin {
    fn scope(&self) -> &'static str {
        if self.user { "user" } else { "project" }
    }

    /// Point a command's arguments at the catalogue shown.
    fn aim(&self, args: &mut Value) {
        args["scope"] = json!(self.scope());
        if let Some(f) = &self.folder {
            args["folder"] = json!(f);
        }
    }

    fn entries(&self) -> Vec<Value> {
        self.list["entries"].as_array().cloned().unwrap_or_default()
    }

    fn entry(&self) -> Option<Value> {
        let chosen = self.chosen.as_deref()?;
        self.entries()
            .into_iter()
            .find(|e| e["name"].as_str() == Some(chosen))
    }
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|l| {
            l.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn error_text(result: &Value) -> String {
    let e = &result["error"];
    let mut t = e["message"].as_str().unwrap_or("It failed.").to_owned();
    if let Some(h) = e["hint"].as_str() {
        t.push(' ');
        t.push_str(h);
    }
    t
}

impl Shell {
    /// The Own Catalogue button.
    pub fn owncat_button(&mut self, name: &str) -> bool {
        if name != "Own Catalogue" {
            return false;
        }
        let (project, info) = self
            .live
            .as_ref()
            .and_then(|l| {
                l.host
                    .run(|s, _| (s.project_dir.clone(), sf_io::project::info(s)))
            })
            .unwrap_or((None, Value::Null));
        let folders: Vec<(String, String)> = info["catalogues"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                Some((
                    c["folder"].as_str()?.to_owned(),
                    c["path"].as_str()?.to_owned(),
                ))
            })
            .collect();
        let fresh = self.owncat.is_none();
        let mut w = self.owncat.take().unwrap_or(OwnCatWin {
            user: project.is_none(),
            ..OwnCatWin::default()
        });
        // a project that names catalogue folders starts on its first one; a folder that is no
        // longer named is left
        let gone = w
            .folder
            .as_ref()
            .is_some_and(|f| !folders.iter().any(|x| &x.1 == f));
        if fresh || gone {
            w.folder = folders.first().map(|x| x.1.clone());
            w.user &= w.folder.is_none();
            w.chosen = None;
            w.list = Value::Null;
        }
        w.folders = folders;
        self.owncat = Some(w);
        self.owncat_refresh();
        true
    }

    fn owncat_refresh(&mut self) {
        let Some(w) = &self.owncat else {
            return;
        };
        if let Some(l) = &self.live {
            let mut args = json!({});
            w.aim(&mut args);
            l.command("catalog.own_list", args);
        }
    }

    /// An answer for the window. True when it was dealt with in full.
    pub fn owncat_answered(&mut self, name: &str, result: &Value) -> bool {
        if !name.starts_with("catalog.own_") {
            return false;
        }
        let Some(w) = self.owncat.as_mut() else {
            return false;
        };
        let ok = result["ok"] == json!(true);
        if name == "catalog.own_list" {
            if ok {
                w.list = result["result"].clone();
                let names: Vec<String> = w
                    .entries()
                    .iter()
                    .filter_map(|e| e["name"].as_str().map(str::to_owned))
                    .collect();
                if w.chosen.as_ref().is_none_or(|c| !names.contains(c)) {
                    w.chosen = names.first().cloned();
                }
            } else {
                w.error = Some(error_text(result));
            }
            return true;
        }
        w.busy = false;
        if ok {
            w.error = None;
            w.editing.clear();
            let r = &result["result"];
            w.note = match name {
                "catalog.own_create" | "catalog.own_edit" => {
                    w.chosen = r["name"].as_str().map(str::to_owned);
                    None
                }
                "catalog.own_insert" => Some(format!(
                    "{} is in the assembly.",
                    r["name"].as_str().unwrap_or("The variant")
                )),
                "catalog.own_export_csv" => Some(format!(
                    "{} rows written to {}.",
                    r["rows"],
                    r["path"].as_str().unwrap_or("the file")
                )),
                "catalog.own_import_csv" => Some(format!(
                    "{} added, {} changed.",
                    r["added"].as_array().map_or(0, Vec::len),
                    r["changed"].as_array().map_or(0, Vec::len)
                )),
                _ => None,
            };
        } else {
            w.error = Some(error_text(result));
            w.note = None;
        }
        let placed = name == "catalog.own_insert";
        self.owncat_refresh();
        // a placement changed the assembly: the usual handling shows it
        !placed
    }

    /// The Own Catalogue window, when it is open.
    pub fn owncat_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.owncat.take() else {
            return;
        };
        let front = self.docs.get(self.active);
        let front_kind = front.map(|d| d.kind);
        let front_id = front.and_then(|d| d.id.clone());
        let mut open = true;
        let mut close = false;
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let mut rescope = false;
        self.centred(egui::Window::new("Own Catalogue"))
            .default_width(820.0)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (written, path) in w.folders.clone() {
                        let on = w.folder.as_deref() == Some(path.as_str());
                        let r = ui.selectable_label(on, &written);
                        let l = format!("Shared catalogue {written}");
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, on, l.clone())
                        });
                        if crate::tips::on(r, "owncat:Shared", &written, None).clicked() && !on {
                            w.folder = Some(path);
                            w.user = false;
                            w.chosen = None;
                            w.list = Value::Null;
                            rescope = true;
                        }
                    }
                    for (user, label, key) in [
                        (false, "Project catalogue", "owncat:Project"),
                        (true, "User catalogue", "owncat:User"),
                    ] {
                        let on = w.folder.is_none() && w.user == user;
                        let r = ui.selectable_label(on, label);
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, on, label)
                        });
                        if crate::tips::on(r, key, label, None).clicked() && !on {
                            w.user = user;
                            w.folder = None;
                            w.chosen = None;
                            w.list = Value::Null;
                            rescope = true;
                        }
                    }
                });
                if let Some(f) = w.list["folder"].as_str() {
                    ui.label(RichText::new(f).weak().small());
                }
                ui.separator();
                let entries = w.entries();
                if entries.is_empty() {
                    ui.label(RichText::new("No entries yet. Open a part and add it below.").weak());
                }
                ui.horizontal_wrapped(|ui| {
                    for e in &entries {
                        let n = e["name"].as_str().unwrap_or("").to_owned();
                        let on = w.chosen.as_deref() == Some(n.as_str());
                        let shown = match e["group"].as_str().filter(|g| !g.is_empty()) {
                            Some(g) => format!("{g} / {n}"),
                            None => n.clone(),
                        };
                        let r = ui.selectable_label(on, shown);
                        let l = format!("Entry {n}");
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, on, l.clone())
                        });
                        if crate::tips::on(r, "owncat:Entry", &n, None).clicked() {
                            w.chosen = Some(n);
                            w.editing.clear();
                        }
                    }
                });
                if let Some(e) = w.entry() {
                    ui.separator();
                    entry_table(ui, &mut w, &e, front_kind, &mut send);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let t =
                        ui.add(egui::TextEdit::singleline(&mut w.new_entry).desired_width(140.0));
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "New entry name")
                    });
                    crate::tips::on(t, "owncat:Entry name", "Name", None);
                    let part = front_kind == Some(Kind::Part);
                    let can = part && !w.new_entry.trim().is_empty() && !w.busy;
                    let b = ui.add_enabled(can, egui::Button::new("Add open part"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add open part"));
                    let why = (!part).then_some("Open a part first: it becomes the entry.");
                    if crate::tips::on(b, "owncat:Add open part", "Add open part", why).clicked() {
                        let mut a = json!({"name": w.new_entry.trim()});
                        if let Some(d) = &front_id {
                            a["doc"] = json!(d);
                        }
                        send.push(("catalog.own_create", a));
                        w.new_entry.clear();
                    }
                });
                if let Some(e) = &w.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
                } else if let Some(n) = &w.note {
                    ui.label(n.as_str());
                }
                ui.separator();
                let c = ui.button("Close");
                c.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Close Own Catalogue")
                });
                if crate::tips::on(c, "owncat:Close", "Close", None).clicked() {
                    close = true;
                }
            });
        if !send.is_empty()
            && let Some(l) = &self.live
        {
            for (n, mut a) in send {
                w.aim(&mut a);
                w.busy = true;
                l.command(n, a);
            }
        }
        if open && !close {
            self.owncat = Some(w);
            if rescope {
                self.owncat_refresh();
            }
        }
    }
}

/// A cell that sends its text when it loses focus (or Enter is pressed) after a change.
fn cell(ui: &mut egui::Ui, w: &mut OwnCatWin, label: &str, now: &str, tip: &str) -> Option<String> {
    let mut text = w
        .editing
        .get(label)
        .cloned()
        .unwrap_or_else(|| now.to_owned());
    let t = ui.add(egui::TextEdit::singleline(&mut text).desired_width(70.0));
    let l = label.to_owned();
    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, l.clone()));
    let t = crate::tips::on(t, tip, label, None);
    let done = t.lost_focus() && text.trim() != now;
    if t.changed() || t.has_focus() {
        w.editing.insert(label.to_owned(), text.clone());
    }
    if t.lost_focus() && !done {
        w.editing.remove(label);
    }
    if done {
        w.editing.remove(label);
        return Some(text.trim().to_owned());
    }
    None
}

/// The chosen entry: its table (a row per variant, a column per parameter and per property, with
/// Insert and Delete), a new variant, a new property column, CSV and Delete entry.
fn entry_table(
    ui: &mut egui::Ui,
    w: &mut OwnCatWin,
    e: &Value,
    front: Option<Kind>,
    send: &mut Vec<(&'static str, Value)>,
) {
    let name = e["name"].as_str().unwrap_or("").to_owned();
    let scope = w.scope();
    if let Some(d) = e["description"].as_str().filter(|d| !d.is_empty()) {
        ui.label(RichText::new(d).weak());
    }
    let columns = strs(&e["columns"]);
    let props = strs(&e["properties"]);
    let currency = e["currency"].as_str().unwrap_or("");
    let rows = e["rows"].as_array().cloned().unwrap_or_default();
    let assembly = front == Some(Kind::Assembly);
    egui::ScrollArea::both()
        .max_height(320.0)
        .id_salt("owncat_table")
        .show(ui, |ui| {
            egui::Grid::new("owncat_grid").striped(true).show(ui, |ui| {
                ui.label(RichText::new("Variant").strong());
                ui.label("");
                ui.label("");
                for c in &columns {
                    ui.label(RichText::new(c).strong());
                }
                for p in &props {
                    let head = match (p.as_str(), currency) {
                        ("Cost", c) if !c.is_empty() => format!("Cost ({c})"),
                        ("Mass", _) => "Mass (kg)".to_owned(),
                        _ => p.clone(),
                    };
                    ui.label(RichText::new(head).strong());
                }
                ui.end_row();
                for r in &rows {
                    let v = r["name"].as_str().unwrap_or("").to_owned();
                    ui.label(&v);
                    let can = assembly && !w.busy;
                    let b = ui.add_enabled(can, egui::Button::new("Insert"));
                    let l = format!("Insert {v}");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, l.clone()));
                    let why = (!assembly).then_some("Open an assembly to place the variant in.");
                    if crate::tips::on(b, "owncat:Insert", "Insert", why).clicked() {
                        send.push((
                            "catalog.own_insert",
                            json!({"entry": name, "variant": v, "scope": scope}),
                        ));
                    }
                    let x = ui.add_enabled(!w.busy, egui::Button::new("x"));
                    let l = format!("Delete variant {v}");
                    x.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, l.clone()));
                    if crate::tips::on(x, "owncat:Delete variant", "Delete variant", None).clicked()
                    {
                        send.push((
                            "catalog.own_delete_row",
                            json!({"entry": name, "variant": v, "scope": scope}),
                        ));
                    }
                    for c in &columns {
                        let now = r["values"][c].as_str().unwrap_or("").to_owned();
                        let label = format!("{v} {c}");
                        if let Some(t) = cell(ui, w, &label, &now, "owncat:Cell") {
                            send.push((
                                "catalog.own_set_row",
                                json!({"entry": name, "variant": v, "values": {c: t}, "scope": scope}),
                            ));
                        }
                    }
                    for p in &props {
                        let now = r["properties"][p].as_str().unwrap_or("").to_owned();
                        let label = format!("{v} {p}");
                        if let Some(t) = cell(ui, w, &label, &now, "owncat:Property") {
                            send.push((
                                "catalog.own_set_row",
                                json!({"entry": name, "variant": v, "properties": {p: t}, "scope": scope}),
                            ));
                        }
                    }
                    ui.end_row();
                }
            });
        });
    ui.horizontal(|ui| {
        let t = ui.add(egui::TextEdit::singleline(&mut w.new_variant).desired_width(110.0));
        t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "New variant name"));
        crate::tips::on(t, "owncat:Variant name", "Variant name", None);
        let can = !w.new_variant.trim().is_empty() && !w.busy;
        let b = ui.add_enabled(can, egui::Button::new("Add variant"));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add variant"));
        if crate::tips::on(b, "owncat:Add variant", "Add variant", None).clicked() {
            send.push((
                "catalog.own_set_row",
                json!({"entry": name, "variant": w.new_variant.trim(), "scope": scope}),
            ));
            w.new_variant.clear();
        }
        let t = ui.add(egui::TextEdit::singleline(&mut w.new_property).desired_width(110.0));
        t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "New property name"));
        crate::tips::on(t, "owncat:Property name", "Property name", None);
        let can = !w.new_property.trim().is_empty() && !w.busy;
        let b = ui.add_enabled(can, egui::Button::new("Add property"));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add property"));
        if crate::tips::on(b, "owncat:Add property", "Add property", None).clicked() {
            let mut all = props.clone();
            all.push(w.new_property.trim().to_owned());
            send.push((
                "catalog.own_edit",
                json!({"entry": name, "properties": all, "scope": scope}),
            ));
            w.new_property.clear();
        }
    });
    ui.horizontal(|ui| {
        if w.csv.is_empty() {
            w.csv = format!("{}.csv", e["slug"].as_str().unwrap_or("catalogue"));
        }
        ui.label("CSV file");
        let t = ui.add(egui::TextEdit::singleline(&mut w.csv).desired_width(180.0));
        t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "CSV file"));
        crate::tips::on(t, "owncat:CSV file", "CSV file", None);
        let can = !w.csv.trim().is_empty() && !w.busy;
        for (label, key, command) in [
            ("Export CSV", "owncat:Export CSV", "catalog.own_export_csv"),
            ("Import CSV", "owncat:Import CSV", "catalog.own_import_csv"),
        ] {
            let b = ui.add_enabled(can, egui::Button::new(label));
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, label));
            if crate::tips::on(b, key, label, None).clicked() {
                send.push((
                    command,
                    json!({"entry": name, "path": w.csv.trim(), "scope": scope}),
                ));
            }
        }
        let b = ui.add_enabled(!w.busy, egui::Button::new("Delete entry"));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Delete entry"));
        if crate::tips::on(b, "owncat:Delete entry", "Delete entry", None).clicked() {
            send.push(("catalog.own_delete", json!({"entry": name, "scope": scope})));
            w.chosen = None;
            w.csv.clear();
        }
    });
}
