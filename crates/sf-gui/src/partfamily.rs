//! The Part Family window (F13.7): the table of a part's variants, as a common parametric CAD
//! shows its table of sizes. Rows are the variants (a name each), columns are parameters of the
//! part, each cell a number or an expression. *Add row*, *Add column*, the x of a row or a column,
//! *Activate* on a row (the part takes that row's values at once), OK keeps the table, Cancel
//! leaves it as it was. Everything is `part.family_list`, `part.family_set` and
//! `part.family_activate`, the commands an agent gives.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Map, Value, json};

use crate::shell::Shell;

const RED: Color32 = Color32::from_rgb(220, 80, 70);

/// The table being edited.
#[derive(Debug, Clone, Default)]
pub struct FamilyForm {
    pub columns: Vec<String>,
    /// Each variant: its name and the text of each cell, in column order.
    pub rows: Vec<(String, Vec<String>)>,
    pub active: Option<String>,
    /// The part's parameters and their expressions (for new columns and new rows).
    pub parameters: Vec<(String, String)>,
    pub error: Option<String>,
    /// Read from the part yet.
    pub loaded: bool,
    /// What was sent and is waiting for an answer: closes the window when it is OK's.
    pub pending: Option<&'static str>,
}

impl FamilyForm {
    /// The arguments of `part.family_set`.
    pub fn args(&self, activate: Option<&str>) -> Value {
        let rows: Vec<Value> = self
            .rows
            .iter()
            .map(|(name, cells)| {
                let values: Map<String, Value> = self
                    .columns
                    .iter()
                    .zip(cells)
                    // the text as typed: the part keeps expressions as text
                    .map(|(c, t)| (c.clone(), json!(t.trim())))
                    .collect();
                json!({"name": name.trim(), "values": values})
            })
            .collect();
        let mut a = json!({"columns": self.columns, "rows": rows});
        if let Some(v) = activate {
            a["activate"] = json!(v);
        }
        a
    }

    fn read(r: &Value) -> FamilyForm {
        let fam = &r["family"];
        let columns: Vec<String> = fam["columns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str().map(str::to_owned))
            .collect();
        let text = |v: &Value| match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => crate::params::trim_number(other.as_f64().unwrap_or(0.0)),
        };
        let rows = fam["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                (
                    row["name"].as_str().unwrap_or("").to_owned(),
                    columns.iter().map(|c| text(&row["values"][c])).collect(),
                )
            })
            .collect();
        FamilyForm {
            columns,
            rows,
            active: r["active"].as_str().map(str::to_owned),
            parameters: r["parameters"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    (
                        p["name"].as_str().unwrap_or("").to_owned(),
                        text(&p["expression"]),
                    )
                })
                .collect(),
            error: None,
            loaded: true,
            pending: None,
        }
    }

    /// A new row: named after the count, with the part's present values.
    pub fn add_row(&mut self) {
        let mut n = self.rows.len() + 1;
        while self.rows.iter().any(|r| r.0 == format!("Variant{n}")) {
            n += 1;
        }
        let cells = self
            .columns
            .iter()
            .map(|c| {
                self.parameters
                    .iter()
                    .find(|p| &p.0 == c)
                    .map_or_else(String::new, |p| p.1.clone())
            })
            .collect();
        self.rows.push((format!("Variant{n}"), cells));
    }

    /// A new column: every row starts with the parameter's present expression.
    pub fn add_column(&mut self, name: &str) {
        if self.columns.iter().any(|c| c == name) {
            return;
        }
        let now = self
            .parameters
            .iter()
            .find(|p| p.0 == name)
            .map_or_else(String::new, |p| p.1.clone());
        self.columns.push(name.to_owned());
        for r in &mut self.rows {
            r.1.push(now.clone());
        }
    }

    pub fn remove_column(&mut self, at: usize) {
        if at < self.columns.len() {
            self.columns.remove(at);
            for r in &mut self.rows {
                if at < r.1.len() {
                    r.1.remove(at);
                }
            }
        }
    }
}

fn message(r: &Value) -> String {
    let e = &r["error"];
    let mut t = e["message"].as_str().unwrap_or("it failed").to_owned();
    if let Some(h) = e["hint"].as_str() {
        t.push(' ');
        t.push_str(h);
    }
    t
}

impl Shell {
    /// The Part Family button.
    pub fn family_button(&mut self, name: &str) -> bool {
        if name != "Part Family" {
            return false;
        }
        if self.command_target_part().is_err() {
            return true;
        }
        self.family = Some(FamilyForm::default());
        if let Some(l) = &self.live {
            l.command("part.family_list", json!({}));
        }
        true
    }

    /// An answer to a family command. True when it was dealt with in full.
    pub fn family_answered(&mut self, name: &str, result: &Value) -> bool {
        // the variants the Variant dialog of an assembly can choose from
        if name == "assembly.variants" {
            if result["ok"] == json!(true)
                && let Some(d) = self.dialog.as_mut()
                && d.spec.command == "assembly.set_variant"
                && d.values.get("occurrence").and_then(Value::as_str)
                    == result["result"]["occurrence"].as_str()
            {
                d.values
                    .insert("_variants".into(), result["result"]["variants"].clone());
            }
            return true;
        }
        if !name.starts_with("part.family_") {
            return false;
        }
        let ok = result["ok"] == json!(true);
        let Some(f) = &mut self.family else {
            return false;
        };
        if !ok {
            f.pending = None;
            f.error = Some(message(result));
            return true;
        }
        let r = &result["result"];
        match name {
            "part.family_list" => *f = FamilyForm::read(r),
            _ => {
                let closing = f.pending == Some("ok");
                let fresh = FamilyForm::read(r);
                f.active = fresh.active.clone();
                f.parameters = fresh.parameters;
                f.error = None;
                f.pending = None;
                self.status = match &fresh.active {
                    Some(a) => format!("Part family: {a} is active"),
                    None => "Part family kept".into(),
                };
                if closing {
                    self.family = None;
                }
            }
        }
        false
    }

    /// The Part Family window, when it is open.
    pub fn family_ui(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.family.take() else {
            return;
        };
        let mut open = true;
        let mut send: Option<(&'static str, Value)> = None;
        let mut cancel = false;
        self.centred(egui::Window::new("Part Family"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                if !f.loaded {
                    ui.label("Reading the table...");
                    return;
                }
                ui.label(RichText::new("Rows are variants, columns are parameters.").weak());
                let mut remove_col: Option<usize> = None;
                let mut remove_row: Option<usize> = None;
                let mut activate: Option<String> = None;
                egui::Grid::new("family_table")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Variant").strong());
                        for (k, c) in f.columns.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(c).strong());
                                let x = ui.small_button("x");
                                let label = format!("Remove column {c}");
                                x.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, true, label.clone())
                                });
                                if crate::tips::on(x, "family:Remove column", "Remove column", None)
                                    .clicked()
                                {
                                    remove_col = Some(k);
                                }
                            });
                        }
                        ui.label("");
                        ui.end_row();
                        for (i, (name, cells)) in f.rows.iter_mut().enumerate() {
                            let label = format!("Row {} name", i + 1);
                            let t = ui.add(egui::TextEdit::singleline(name).desired_width(80.0));
                            t.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, label.clone())
                            });
                            for (c, cell) in f.columns.iter().zip(cells.iter_mut()) {
                                let label = format!("Row {} {c}", i + 1);
                                let t =
                                    ui.add(egui::TextEdit::singleline(cell).desired_width(60.0));
                                t.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::TextEdit, true, label.clone())
                                });
                            }
                            ui.horizontal(|ui| {
                                let on = f.active.as_deref() == Some(name.trim());
                                let a = ui.add_enabled(
                                    !on && f.pending.is_none(),
                                    egui::Button::new(if on { "Active" } else { "Activate" }),
                                );
                                let label = format!("Activate row {}", i + 1);
                                a.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, !on, label.clone())
                                });
                                if crate::tips::on(a, "family:Activate", "Activate", None).clicked()
                                {
                                    activate = Some(name.trim().to_owned());
                                }
                                let x = ui.small_button("x");
                                let label = format!("Remove row {}", i + 1);
                                x.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::Button, true, label.clone())
                                });
                                if crate::tips::on(x, "family:Remove row", "Remove row", None)
                                    .clicked()
                                {
                                    remove_row = Some(i);
                                }
                            });
                            ui.end_row();
                        }
                    });
                if let Some(k) = remove_col {
                    f.remove_column(k);
                }
                if let Some(i) = remove_row {
                    f.rows.remove(i);
                }
                if let Some(a) = activate {
                    f.pending = Some("activate");
                    send = Some(("part.family_set", f.args(Some(&a))));
                }
                ui.horizontal(|ui| {
                    let b = ui.button("Add row");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add row"));
                    if crate::tips::on(b, "family:Add row", "Add row", None).clicked() {
                        f.add_row();
                    }
                    let free: Vec<String> = f
                        .parameters
                        .iter()
                        .map(|p| p.0.clone())
                        .filter(|p| !f.columns.contains(p))
                        .collect();
                    let mut chosen: Option<String> = None;
                    crate::featureui::combo(
                        ui,
                        "Add column",
                        "family_add_column",
                        "Add column".to_owned(),
                        |ui| {
                            for p in &free {
                                let r = ui.selectable_label(false, p.as_str());
                                r.widget_info(|| {
                                    WidgetInfo::selected(
                                        WidgetType::SelectableLabel,
                                        true,
                                        false,
                                        format!("Add column {p}"),
                                    )
                                });
                                if r.clicked() {
                                    chosen = Some(p.clone());
                                }
                            }
                        },
                    );
                    if let Some(p) = chosen {
                        f.add_column(&p);
                    }
                });
                if let Some(e) = &f.error {
                    ui.colored_label(RED, e.as_str());
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let b = ui.add_enabled(f.pending.is_none(), egui::Button::new("OK"));
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, f.pending.is_none(), "OK")
                    });
                    if crate::tips::on(b, "dialog:OK", "OK", None).clicked() {
                        f.pending = Some("ok");
                        send = Some(("part.family_set", f.args(None)));
                    }
                    let c = ui.button("Cancel");
                    c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Cancel"));
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        if let Some((name, args)) = send
            && let Some(l) = &self.live
        {
            l.command(name, args);
        }
        if open && !cancel {
            self.family = Some(f);
        }
    }
}
