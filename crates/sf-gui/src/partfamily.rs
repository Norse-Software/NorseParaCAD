//! The Part Family window (F13.7): the table of a part's variants, as a common parametric CAD
//! shows its table of sizes. Rows are the variants (a name each). Columns are parameters of the
//! part (each cell a number or an expression), features (each cell a tick: on or off) and the
//! material. *Add row*, *Add column*, *Add feature*, *Add material*, the x of a row or a column,
//! *Activate* on a row (the part takes that row's values at once), OK keeps the table, Cancel
//! leaves it as it was. Everything is `part.family_list`, `part.family_set` and
//! `part.family_activate`, the commands an agent gives.
//!
//! The same window makes the variants of an assembly (*Assembly Variants*): there the columns are
//! components, ticked when they are in the variant (`assembly.family_list`, `_set`).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Map, Value, json};

use crate::shell::Shell;

/// A feature of the part, or a component of the assembly, that variants turn on and off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Switch {
    pub id: i64,
    pub name: String,
    /// The table points at it and it is not there any more.
    pub deleted: bool,
}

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
    /// The document the table belongs to.
    pub doc: Option<String>,
    /// The table is an assembly's: its columns are components, and it has no others.
    pub assembly: bool,
    /// The columns with a tick in each row.
    pub switches: Vec<Switch>,
    /// For each row, whether each of `switches` is on.
    pub ticks: Vec<Vec<bool>>,
    /// Every row has a material.
    pub with_material: bool,
    /// Each row's material, and its density (g/cm3) when it is not to be looked up.
    pub materials: Vec<(String, Option<f64>)>,
    /// Every feature of the part (or component), and whether it is on now.
    pub available: Vec<(Switch, bool)>,
    /// What the part is made of now.
    pub part_material: (String, Option<f64>),
    /// What is wrong with the kept variants, said by the session.
    pub problems: Vec<String>,
}

impl FamilyForm {
    /// The arguments of `part.family_set` (or `assembly.family_set`).
    pub fn args(&self, activate: Option<&str>) -> Value {
        let on = |i: usize| -> Map<String, Value> {
            self.switches
                .iter()
                .enumerate()
                .map(|(k, s)| {
                    let on = self.ticks.get(i).and_then(|t| t.get(k)).copied();
                    (s.id.to_string(), json!(on.unwrap_or(true)))
                })
                .collect()
        };
        let ids: Vec<i64> = self.switches.iter().map(|s| s.id).collect();
        let rows: Vec<Value> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, (name, cells))| {
                if self.assembly {
                    return json!({"name": name.trim(), "components": on(i)});
                }
                let values: Map<String, Value> = self
                    .columns
                    .iter()
                    .zip(cells)
                    // the text as typed: the part keeps expressions as text
                    .map(|(c, t)| (c.clone(), json!(t.trim())))
                    .collect();
                let mut row = json!({"name": name.trim(), "values": values, "features": on(i)});
                if self.with_material
                    && let Some((m, density)) = self.materials.get(i)
                {
                    row["material"] = json!(m);
                    if let Some(d) = density {
                        row["density"] = json!(d);
                    }
                }
                row
            })
            .collect();
        let mut a = if self.assembly {
            json!({"components": ids, "rows": rows})
        } else {
            json!({"columns": self.columns, "features": ids, "rows": rows})
        };
        if let Some(v) = activate {
            a["activate"] = json!(v);
        }
        if let Some(d) = &self.doc {
            a["doc"] = json!(d);
        }
        a
    }

    fn read(r: &Value, doc: Option<String>, assembly: bool) -> FamilyForm {
        let fam = &r["family"];
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let columns: Vec<String> = list(&fam["columns"])
            .iter()
            .filter_map(|c| c.as_str().map(str::to_owned))
            .collect();
        let text = |v: &Value| match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => crate::params::trim_number(other.as_f64().unwrap_or(0.0)),
        };
        let switch = |v: &Value| Switch {
            id: v["id"].as_i64().unwrap_or(0),
            name: v["name"].as_str().unwrap_or("").to_owned(),
            deleted: v["deleted"] == json!(true),
        };
        let (cells, of_part, now) = if assembly {
            ("components", "component_columns", "assembly_components")
        } else {
            ("features", "feature_columns", "part_features")
        };
        let switches: Vec<Switch> = list(&r[of_part]).iter().map(switch).collect();
        let kept = list(&fam["rows"]);
        FamilyForm {
            rows: kept
                .iter()
                .map(|row| {
                    (
                        row["name"].as_str().unwrap_or("").to_owned(),
                        columns.iter().map(|c| text(&row["values"][c])).collect(),
                    )
                })
                .collect(),
            ticks: kept
                .iter()
                .map(|row| {
                    switches
                        .iter()
                        .map(|s| row[cells][s.id.to_string()] != json!(false))
                        .collect()
                })
                .collect(),
            materials: kept
                .iter()
                .map(|row| {
                    (
                        row["material"].as_str().unwrap_or("").to_owned(),
                        row["density"].as_f64(),
                    )
                })
                .collect(),
            with_material: fam["material"] == json!(true),
            columns,
            switches,
            active: r["active"].as_str().map(str::to_owned),
            parameters: list(&r["parameters"])
                .iter()
                .map(|p| {
                    (
                        p["name"].as_str().unwrap_or("").to_owned(),
                        text(&p["expression"]),
                    )
                })
                .collect(),
            available: list(&r[now])
                .iter()
                .map(|f| (switch(f), f["on"] != json!(false)))
                .collect(),
            part_material: (
                r["part_material"]["material"]
                    .as_str()
                    .unwrap_or("Generic")
                    .to_owned(),
                r["part_material"]["density"].as_f64(),
            ),
            problems: list(&r["problems"])
                .iter()
                .map(|p| format!("{}: {}", text(&p["variant"]), text(&p["message"])))
                .collect(),
            error: None,
            loaded: true,
            pending: None,
            doc,
            assembly,
        }
    }

    /// Every row has a tick for every such column and a material, whatever it was made from.
    fn square(&mut self) {
        let n = self.rows.len();
        self.ticks.resize(n, Vec::new());
        for t in &mut self.ticks {
            t.resize(self.switches.len(), true);
        }
        self.materials.resize(n, self.part_material.clone());
    }

    /// A new row: named after the count, with the part's present values.
    pub fn add_row(&mut self) {
        self.square();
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
        self.ticks
            .push(self.switches.iter().map(|s| self.is_on(s.id)).collect());
        self.materials.push(self.part_material.clone());
    }

    pub fn remove_row(&mut self, at: usize) {
        self.square();
        if at < self.rows.len() {
            self.rows.remove(at);
            self.ticks.remove(at);
            self.materials.remove(at);
        }
    }

    /// Whether a feature or component is on in the document now (a deleted one is not).
    fn is_on(&self, id: i64) -> bool {
        self.available.iter().any(|(s, on)| s.id == id && *on)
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

    /// A new column of ticks: every row starts as the feature or component is now.
    pub fn add_switch(&mut self, s: &Switch) {
        self.square();
        if self.switches.iter().any(|x| x.id == s.id) {
            return;
        }
        let on = self.is_on(s.id);
        self.switches.push(s.clone());
        for t in &mut self.ticks {
            t.push(on);
        }
    }

    pub fn remove_switch(&mut self, at: usize) {
        self.square();
        if at < self.switches.len() {
            self.switches.remove(at);
            for t in &mut self.ticks {
                t.remove(at);
            }
        }
    }

    /// The material column: every row starts with what the part is made of now.
    pub fn add_material(&mut self) {
        self.with_material = true;
        self.materials = vec![self.part_material.clone(); self.rows.len()];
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
    /// The Part Family button, and Assembly Variants.
    pub fn family_button(&mut self, name: &str) -> bool {
        let assembly = match name {
            "Part Family" => false,
            "Assembly Variants" => true,
            _ => return false,
        };
        if assembly {
            if let Err(why) = self.command_target(crate::actions::Needs::Assembly) {
                self.status = format!("This needs an assembly: {why}");
                return true;
            }
        } else if self.command_target_part().is_err() {
            return true;
        }
        let doc = self.docs.get(self.active).and_then(|d| d.id.clone());
        let mut args = json!({});
        if let Some(d) = &doc {
            args["doc"] = json!(d);
        }
        self.family = Some(FamilyForm {
            doc,
            assembly,
            ..FamilyForm::default()
        });
        if let Some(l) = &self.live {
            l.command(
                if assembly {
                    "assembly.family_list"
                } else {
                    "part.family_list"
                },
                args,
            );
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
        if !name.starts_with("part.family_") && !name.starts_with("assembly.family_") {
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
        // (an agent may work on another document's table while the window is open)
        if f.doc.is_some() && r["doc"].as_str() != f.doc.as_deref() {
            return false;
        }
        let fresh = FamilyForm::read(r, f.doc.clone(), f.assembly);
        if name.ends_with(".family_list") {
            *f = fresh;
        } else {
            let closing = f.pending == Some("ok");
            let what = if f.assembly {
                "Assembly variants"
            } else {
                "Part family"
            };
            f.active = fresh.active.clone();
            f.parameters = fresh.parameters;
            f.available = fresh.available;
            f.part_material = fresh.part_material;
            f.problems = fresh.problems;
            f.error = None;
            f.pending = None;
            self.status = match &fresh.active {
                Some(a) => format!("{what}: {a} is active"),
                None => format!("{what} kept"),
            };
            if closing {
                self.family = None;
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
        let mut send: Option<Value> = None;
        let mut cancel = false;
        let (title, key) = if f.assembly {
            ("Assembly Variants", "params:Assembly Variants")
        } else {
            ("Part Family", "params:Part Family")
        };
        let head = crate::dialogshell::Head::new(title)
            .purpose(crate::dialogshell::purpose_of(key))
            .closable();
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new(title),
            self.centred(egui::Window::new(title)).resizable(true),
            &head,
            |ui| {
                if !f.loaded {
                    ui.label("Reading the table...");
                    return;
                }
                f.square();
                ui.label(
                    RichText::new(if f.assembly {
                        "Rows are variants, columns are components."
                    } else {
                        "Rows are variants, columns are parameters, features and material."
                    })
                    .weak(),
                );
                let activate = table(ui, &mut f);
                if let Some(a) = activate {
                    f.pending = Some("activate");
                    send = Some(f.args(Some(&a)));
                }
                add_buttons(ui, &mut f);
                // (a few: the window must not grow out of the screen)
                for p in f.problems.iter().take(4) {
                    ui.colored_label(crate::theme::tokens_of(ui).warning, p.as_str());
                }
                if f.problems.len() > 4 {
                    ui.label(RichText::new(format!("and {} more", f.problems.len() - 4)).weak());
                }
                if let Some(e) = &f.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
                }
                let busy = f.pending.is_some().then_some("The table is being saved.");
                let answer = crate::dialogshell::ok_cancel(ui, busy.is_none(), busy);
                if answer.ok {
                    f.pending = Some("ok");
                    send = Some(f.args(None));
                }
                cancel |= answer.cancel;
            },
        );
        if shown.closed {
            open = false;
        }
        if shown.inner.is_some()
            && !cancel
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            cancel = true;
        }
        if let Some(args) = send
            && let Some(l) = &self.live
        {
            let set = if f.assembly {
                "assembly.family_set"
            } else {
                "part.family_set"
            };
            l.command(set, args);
        }
        if open && !cancel {
            self.family = Some(f);
        }
    }
}

/// A column's heading with the x that takes the column out. True when it was pressed.
fn heading(ui: &mut egui::Ui, name: &str, deleted: bool, tip: &str) -> bool {
    ui.horizontal(|ui| {
        if deleted {
            let danger = crate::theme::tokens_of(ui).danger;
            ui.colored_label(danger, RichText::new(format!("{name} (deleted)")).strong());
        } else {
            ui.label(RichText::new(name).strong());
        }
        crate::dialogshell::remove_button_for(ui, &format!("Remove column {name}"), tip, None)
            .clicked()
    })
    .inner
}

/// The table itself. The variant whose *Activate* was pressed, if one was.
fn table(ui: &mut egui::Ui, f: &mut FamilyForm) -> Option<String> {
    let mut remove_col: Option<usize> = None;
    let mut remove_switch: Option<usize> = None;
    let mut remove_material = false;
    let mut remove_row: Option<usize> = None;
    let mut activate: Option<String> = None;
    let height = ui.ctx().content_rect().height() * 0.5;
    egui::ScrollArea::both()
        .id_salt("family_scroll")
        .max_height(height)
        .show(ui, |ui| {
            egui::Grid::new("family_table")
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Variant").strong());
                    for (k, c) in f.columns.iter().enumerate() {
                        if heading(ui, c, false, "family:Remove column") {
                            remove_col = Some(k);
                        }
                    }
                    for (k, s) in f.switches.iter().enumerate() {
                        if heading(ui, &s.name, s.deleted, "family:Remove feature") {
                            remove_switch = Some(k);
                        }
                    }
                    if f.with_material {
                        remove_material = heading(ui, "Material", false, "family:Remove material");
                    }
                    ui.label("");
                    ui.end_row();
                    for i in 0..f.rows.len() {
                        let (name, cells) = &mut f.rows[i];
                        let label = format!("Row {} name", i + 1);
                        // (a size of its own: in a grid column as narrow as its heading, a wish
                        // for a width gave way and the name was cut to "Variar")
                        let size = egui::vec2(96.0, ui.spacing().interact_size.y);
                        let t = ui.add_sized(size, egui::TextEdit::singleline(name));
                        t.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, label.clone())
                        });
                        for (c, cell) in f.columns.iter().zip(cells.iter_mut()) {
                            let label = format!("Row {} {c}", i + 1);
                            let t = ui.add(egui::TextEdit::singleline(cell).desired_width(60.0));
                            t.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, label.clone())
                            });
                        }
                        for (s, on) in f.switches.iter().zip(f.ticks[i].iter_mut()) {
                            let label = format!("Row {} {}", i + 1, s.name);
                            let t = crate::theme::paint::checkbox(ui, on, "");
                            let now = *on;
                            t.widget_info(|| {
                                WidgetInfo::selected(WidgetType::Checkbox, true, now, label.clone())
                            });
                            crate::tips::on(t, "family:On", "On in this variant", None);
                        }
                        if f.with_material {
                            material_cell(ui, i, &mut f.materials[i]);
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
                            if crate::tips::on(a, "family:Activate", "Activate", None).clicked() {
                                activate = Some(name.trim().to_owned());
                            }
                            let label = format!("Remove row {}", i + 1);
                            if crate::dialogshell::remove_button_for(
                                ui,
                                &label,
                                "family:Remove row",
                                None,
                            )
                            .clicked()
                            {
                                remove_row = Some(i);
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    if let Some(k) = remove_col {
        f.remove_column(k);
    }
    if let Some(k) = remove_switch {
        f.remove_switch(k);
    }
    if remove_material {
        f.with_material = false;
    }
    if let Some(i) = remove_row {
        f.remove_row(i);
    }
    activate
}

/// The material of a row: a list of the library, and of what the row has when that is another.
fn material_cell(ui: &mut egui::Ui, row: usize, cell: &mut (String, Option<f64>)) {
    let label = format!("Row {} material", row + 1);
    let mut chosen: Option<String> = None;
    let r = egui::ComboBox::from_id_salt(("family_material", row))
        .selected_text(cell.0.as_str())
        .show_ui(ui, |ui| {
            for m in crate::materialui::rows() {
                if ui.selectable_label(cell.0 == m.name, &m.name).clicked() {
                    chosen = Some(m.name);
                }
            }
        })
        .response;
    r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label.clone()));
    crate::tips::on(r, "family:Material", "Material", None);
    if let Some(m) = chosen
        && m != cell.0
    {
        // its density is looked up when the table is kept
        *cell = (m, None);
    }
}

/// A list that adds what is chosen from it, with a tip. The place in `items` of the chosen one.
fn add_list(ui: &mut egui::Ui, label: &str, tip: &str, items: &[String]) -> Option<usize> {
    let mut chosen = None;
    let r = egui::ComboBox::from_id_salt(label)
        .selected_text(label)
        .show_ui(ui, |ui| {
            for (k, p) in items.iter().enumerate() {
                let r = ui.selectable_label(false, p.as_str());
                r.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::SelectableLabel,
                        true,
                        false,
                        format!("{label} {p}"),
                    )
                });
                if r.clicked() {
                    chosen = Some(k);
                }
            }
            if items.is_empty() {
                ui.label(RichText::new("There are no more to add.").weak());
            }
        })
        .response;
    r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label));
    crate::tips::on(r, tip, label, None);
    chosen
}

/// What adds rows and columns, under the table.
fn add_buttons(ui: &mut egui::Ui, f: &mut FamilyForm) {
    ui.horizontal_wrapped(|ui| {
        let b = ui.button("Add row");
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Add row"));
        if crate::tips::on(b, "family:Add row", "Add row", None).clicked() {
            f.add_row();
        }
        let free: Vec<Switch> = f
            .available
            .iter()
            .map(|(s, _)| s.clone())
            .filter(|s| !f.switches.iter().any(|x| x.id == s.id))
            .collect();
        let names: Vec<String> = free.iter().map(|s| s.name.clone()).collect();
        if f.assembly {
            if let Some(k) = add_list(ui, "Add component", "family:Add component", &names) {
                f.add_switch(&free[k]);
            }
            return;
        }
        let parameters: Vec<String> = f
            .parameters
            .iter()
            .map(|p| p.0.clone())
            .filter(|p| !f.columns.contains(p))
            .collect();
        if let Some(k) = add_list(ui, "Add column", "family:Add column", &parameters) {
            f.add_column(&parameters[k]);
        }
        if let Some(k) = add_list(ui, "Add feature", "family:Add feature", &names) {
            f.add_switch(&free[k]);
        }
        let b = ui.add_enabled(!f.with_material, egui::Button::new("Add material"));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !f.with_material, "Add material"));
        let why = f
            .with_material
            .then_some("The table has a material column.");
        if crate::tips::on(b, "family:Add material", "Add material", why).clicked() {
            f.add_material();
        }
    });
}
