//! The Bill of materials window: the list of an assembly as the session counts it
//! (`assembly.bom_table`), as what the assembly places, level by level (*Structured*) or as each
//! part once (*Parts only*); the parts' own properties as columns, which can be left out; a click
//! on a heading sorts by it (again: the other way); the type of each component in the list
//! (normal, phantom, reference, purchased); and the list written to a CSV file
//! (`assembly.bom_export`).
//!
//! Until the session's table has come, the window shows the plain list `assembly.bom` gave, as it
//! always did.

use std::collections::BTreeSet;

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// Which list the window shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// What the assembly itself places, one line per file.
    #[default]
    Top,
    /// Level by level, each sub-assembly followed by what it holds.
    Structured,
    /// Every part once, with how many there are in the whole assembly.
    Parts,
}

impl Mode {
    pub fn view(self) -> &'static str {
        match self {
            Mode::Top => "top",
            Mode::Structured => "structured",
            Mode::Parts => "parts",
        }
    }
}

/// The state of the window.
#[derive(Clone, Debug)]
pub struct BomView {
    pub mode: Mode,
    /// The session's last answer to `assembly.bom_table`.
    pub table: Option<Value>,
    /// What the session warned of with that answer (parts without a material).
    pub warnings: Vec<String>,
    /// Asked, and the answer has not come yet.
    pub asked: bool,
    /// The scene the table was asked for: a newer one asks again.
    pub scene: u64,
    /// The column sorted by, and whether the other way round.
    pub sort: Option<(String, bool)>,
    /// The columns left out.
    pub hidden: BTreeSet<String>,
    /// The CSV file's name, in the project folder.
    pub file: String,
    /// Semicolons between the fields and decimal commas.
    pub semicolons: bool,
    /// The assemblies whose kept visibility (and cut) has been asked for (`compvis.rs`).
    pub read: std::collections::HashSet<String>,
}

impl Default for BomView {
    fn default() -> Self {
        BomView {
            mode: Mode::Top,
            table: None,
            warnings: Vec::new(),
            asked: false,
            scene: 0,
            sort: None,
            // the level, the kind and the total mass are there to be asked for
            hidden: ["level", "kind", "total_mass_g"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            file: "bill-of-materials.csv".to_owned(),
            semicolons: false,
            read: Default::default(),
        }
    }
}

/// The tips of the window.
pub const TIPS: [&str; 8] = [
    "bom:Parts only",
    "bom:Columns",
    "bom:Column",
    "bom:Sort",
    "bom:Type",
    "bom:File",
    "bom:Semicolons",
    "bom:Export CSV",
];

/// Every key this file needs a tip for (the components' visibility words are in the menus).
pub fn tip_keys() -> Vec<String> {
    let mut v: Vec<String> = TIPS.iter().map(|s| (*s).to_owned()).collect();
    v.push(crate::compvis::KEEP_CUT_TIP.to_owned());
    v
}

/// The text of a cell as the window shows it: masses to a tenth of a gram, items indented by
/// their level in the structured list.
pub fn shown(row: &Value, column: &str, structured: bool) -> String {
    match column {
        "item" => {
            let level = row["level"].as_u64().unwrap_or(1).max(1) as usize;
            let item = row["item"].as_str().unwrap_or("");
            if structured {
                format!("{}{item}", "    ".repeat(level - 1))
            } else {
                item.to_owned()
            }
        }
        "unit_mass_g" | "total_mass_g" => row[column]
            .as_f64()
            .map_or_else(|| "-".to_owned(), |m| format!("{m:.1}")),
        "kind" => match row["kind"].as_str() {
            Some("assembly") => "Assembly".to_owned(),
            _ => "Part".to_owned(),
        },
        other => match &row["cells"][other] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        },
    }
}

/// The words the type list offers, and what each means.
pub const TYPES: [(&str, &str); 4] = [
    ("normal", "Normal"),
    ("phantom", "Phantom"),
    ("reference", "Reference"),
    ("purchased", "Purchased"),
];

/// The warnings that came with an answer.
fn warnings_of(result: &Value) -> Vec<String> {
    result["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w.as_str().map(str::to_owned))
        .collect()
}

impl Shell {
    /// Ask the session for the table as the window wants it now.
    pub fn bom_ask(&mut self) {
        if self.live.is_none() {
            return;
        }
        let v = &self.bom_view;
        let mut args = json!({"view": v.mode.view()});
        if let Some((c, down)) = &v.sort {
            args["sort"] = json!(c);
            args["descending"] = json!(down);
        }
        if let Some(d) = self.docs.get(self.active).and_then(|d| d.id.clone()) {
            args["doc"] = json!(d);
        }
        self.bom_view.asked = true;
        self.bom_view.scene = self.docs.get(self.active).map_or(0, |d| d.scene_gen);
        if let Some(l) = &self.live {
            l.command("assembly.bom_table", args);
        }
    }

    /// An answer of the session for this window (true: nothing else needs it).
    pub fn bom_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        match name {
            "assembly.bom_table" => {
                self.bom_view.asked = false;
                if ok {
                    self.bom_view.table = Some(result["result"].clone());
                    self.bom_view.warnings = warnings_of(result);
                } else {
                    self.status = crate::actions::said(name, result);
                }
                true
            }
            "assembly.bom_export" => {
                self.status = if ok {
                    let mut said = format!(
                        "Wrote {} line(s) to {}",
                        result["result"]["rows"],
                        result["result"]["path"].as_str().unwrap_or("")
                    );
                    for w in warnings_of(result) {
                        said.push_str(". ");
                        said.push_str(&w);
                    }
                    said
                } else {
                    crate::actions::said(name, result)
                };
                true
            }
            "assembly.set_bom_type" if ok => {
                // the list counts differently now
                self.bom_view.table = None;
                false
            }
            _ => false,
        }
    }

    /// The Bill of materials window (shown while `self.bom` holds the plain list).
    pub fn bom_window_ui(&mut self, ctx: &egui::Context) {
        self.compvis_frame();
        let Some(rows) = self.bom.clone() else {
            if self.bom_view.table.is_some() || self.bom_view.mode != Mode::Top {
                self.bom_view.mode = Mode::Top;
                self.bom_view.table = None;
                self.bom_view.sort = None;
                self.bom_view.asked = false;
            }
            return;
        };
        // the assembly changed (or nothing has been asked yet): ask again
        let scene = self.docs.get(self.active).map_or(0, |d| d.scene_gen);
        if !self.bom_view.asked
            && (self.bom_view.table.is_none() || scene != self.bom_view.scene)
            && self.assembly_in_front()
        {
            self.bom_ask();
        }
        let title = crate::assemblyui::BOM_TITLE;
        let head = crate::dialogshell::Head::new(title)
            .purpose(crate::dialogshell::purpose_of("Bill of Materials"))
            .closable();
        let shown_win = crate::dialogshell::show(
            ctx,
            egui::Id::new(title),
            self.centred(egui::Window::new(title)),
            &head,
            |ui| {
                if rows.is_empty() {
                    ui.label("There are no components.");
                    return;
                }
                self.bom_mode_ui(ui);
                if self.bom_view.table.is_some() {
                    for w in &self.bom_view.warnings {
                        ui.colored_label(crate::theme::tokens_of(ui).warning, w);
                    }
                }
                match self.bom_view.table.clone() {
                    Some(t) => self.bom_table_ui(ui, &t),
                    None => plain_list(ui, &rows),
                }
                ui.separator();
                self.bom_export_ui(ui);
            },
        );
        if shown_win.closed {
            self.bom = None;
            self.asm_more.bom_levels = None;
        }
    }

    /// *Structured* and *Parts only*, and the Columns menu.
    fn bom_mode_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.bom_view.mode;
        ui.horizontal(|ui| {
            let mut structured = before == Mode::Structured;
            let c = crate::theme::paint::checkbox(ui, &mut structured, "Structured");
            c.widget_info(|| {
                WidgetInfo::selected(WidgetType::Checkbox, true, structured, "Structured")
            });
            if crate::tips::on(c, "bom:Structured", "Structured", None).changed() {
                self.bom_view.mode = if structured {
                    Mode::Structured
                } else {
                    Mode::Top
                };
            }
            let mut parts = before == Mode::Parts;
            let p = crate::theme::paint::checkbox(ui, &mut parts, "Parts only");
            p.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, parts, "Parts only"));
            if crate::tips::on(p, "bom:Parts only", "Parts only", None).changed() {
                self.bom_view.mode = if parts { Mode::Parts } else { Mode::Top };
            }
            let cols: Vec<(String, String)> = self
                .bom_view
                .table
                .as_ref()
                .and_then(|t| t["columns"].as_array())
                .map(|l| {
                    l.iter()
                        .map(|c| {
                            (
                                c["id"].as_str().unwrap_or("").to_owned(),
                                c["title"].as_str().unwrap_or("").to_owned(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let why = cols.is_empty().then_some("The list has not come yet");
            let m = ui.add_enabled_ui(why.is_none(), |ui| {
                ui.menu_button("Columns", |ui| {
                    for (id, title) in &cols {
                        if id == "item" {
                            continue;
                        }
                        let mut on = !self.bom_view.hidden.contains(id);
                        let r = crate::theme::paint::checkbox(ui, &mut on, title);
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::Checkbox,
                                true,
                                on,
                                format!("Column {title}"),
                            )
                        });
                        if crate::tips::on(r, "bom:Column", title, None).changed() {
                            if on {
                                self.bom_view.hidden.remove(id);
                            } else {
                                self.bom_view.hidden.insert(id.clone());
                            }
                        }
                    }
                })
            });
            let r = m.inner.response;
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, why.is_none(), "Columns"));
            crate::tips::on(r, "bom:Columns", "Columns", why);
        });
        if self.bom_view.mode != before {
            self.bom_view.table = None;
            self.bom_view.sort = None;
            // the table first: the levels' answer comes after it
            self.bom_ask();
            if self.bom_view.mode == Mode::Structured {
                self.assembly_command("assembly.bom", json!({"structured": true}));
                self.asm_more.bom_levels = Some(Vec::new());
            } else {
                self.asm_more.bom_levels = None;
            }
        }
    }

    /// The session's table: headings that sort, a type per line of the assembly's own.
    fn bom_table_ui(&mut self, ui: &mut egui::Ui, t: &Value) {
        let structured = t["view"] == "structured";
        let cols: Vec<(String, String)> = t["columns"]
            .as_array()
            .map(|l| {
                l.iter()
                    .map(|c| {
                        (
                            c["id"].as_str().unwrap_or("").to_owned(),
                            c["title"].as_str().unwrap_or("").to_owned(),
                        )
                    })
                    .filter(|(id, _)| !self.bom_view.hidden.contains(id))
                    .collect()
            })
            .unwrap_or_default();
        let rows = t["rows"].as_array().cloned().unwrap_or_default();
        let mut sort_by: Option<String> = None;
        let mut retype: Option<(Vec<i64>, &'static str)> = None;
        egui::ScrollArea::both().max_height(420.0).show(ui, |ui| {
            egui::Grid::new("bom_table").striped(true).show(ui, |ui| {
                for (id, title) in &cols {
                    let mark = match &self.bom_view.sort {
                        Some((c, down)) if c == id => {
                            if *down {
                                " v"
                            } else {
                                " ^"
                            }
                        }
                        _ => "",
                    };
                    let r = ui.add(egui::Button::new(
                        RichText::new(format!("{title}{mark}")).strong(),
                    ));
                    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, title));
                    if crate::tips::on(r, "bom:Sort", title, None).clicked() {
                        sort_by = Some(id.clone());
                    }
                }
                ui.end_row();
                for row in &rows {
                    for (id, _) in &cols {
                        if id == "bom_type" {
                            let ids: Vec<i64> = row["occurrences"]
                                .as_array()
                                .map(|l| l.iter().filter_map(Value::as_i64).collect())
                                .unwrap_or_default();
                            let now = row["bom_type"].as_str().unwrap_or("normal").to_owned();
                            let item = row["item"].as_str().unwrap_or("").to_owned();
                            if let Some(to) = type_choice(ui, &item, &now, ids.is_empty()) {
                                retype = Some((ids, to));
                            }
                            continue;
                        }
                        let text = shown(row, id, structured);
                        let l = ui.label(text.clone());
                        if text == "-" && id == "unit_mass_g" {
                            l.on_hover_text(
                                "The mass is not known: the part has no shape to measure, or it is a variant inside a sub-assembly.",
                            );
                        }
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(c) = sort_by {
            self.bom_view.sort = match self.bom_view.sort.take() {
                Some((was, down)) if was == c => Some((c, !down)),
                _ => Some((c, false)),
            };
            self.bom_ask();
        }
        if let Some((ids, to)) = retype {
            self.assembly_command(
                "assembly.set_bom_type",
                json!({"components": ids, "bom_type": to}),
            );
        }
    }

    /// The CSV file: its name, the separator, and the button that writes it.
    fn bom_export_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("File");
            let r =
                ui.add(egui::TextEdit::singleline(&mut self.bom_view.file).desired_width(200.0));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "CSV file name"));
            crate::tips::on(r, "bom:File", "File", None);
            let s = crate::theme::paint::checkbox(ui, &mut self.bom_view.semicolons, "Semicolons");
            let on = self.bom_view.semicolons;
            s.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Semicolons"));
            crate::tips::on(s, "bom:Semicolons", "Semicolons", None);
            let why = if self.live.is_none() {
                Some("There is no session here")
            } else if self.bom_view.file.trim().is_empty() {
                Some("Give the file a name")
            } else {
                None
            };
            if crate::tips::button(ui, "Export CSV", None, "bom:Export CSV", why).clicked() {
                let v = &self.bom_view;
                let mut args = json!({
                    "path": v.file.trim(), "view": v.mode.view(), "overwrite": true,
                    "separator": if v.semicolons { ";" } else { "," },
                });
                if let Some((c, down)) = &v.sort {
                    args["sort"] = json!(c);
                    args["descending"] = json!(down);
                }
                // the columns as shown
                if let Some(cols) = v.table.as_ref().and_then(|t| t["columns"].as_array()) {
                    let shown: Vec<&str> = cols
                        .iter()
                        .filter_map(|c| c["id"].as_str())
                        .filter(|id| !v.hidden.contains(*id))
                        .collect();
                    args["columns"] = json!(shown);
                }
                self.assembly_command("assembly.bom_export", args);
            }
        });
    }
}

/// The type of one line, as a list to choose from; the new type when one is chosen. A line below
/// the first level is a component of a sub-assembly: its type is changed in that file.
fn type_choice(ui: &mut egui::Ui, item: &str, now: &str, below: bool) -> Option<&'static str> {
    let shown = TYPES
        .iter()
        .find(|(k, _)| *k == now)
        .map_or(now, |(_, w)| *w)
        .to_owned();
    let mut chosen = None;
    let why = below.then_some("Change it in the sub-assembly that places it");
    let r = ui.add_enabled_ui(!below, |ui| {
        egui::ComboBox::from_id_salt(("bom_type", item))
            .selected_text(shown.clone())
            .show_ui(ui, |ui| {
                for (k, w) in TYPES {
                    let b = ui.selectable_label(k == now, w);
                    b.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, k == now, w)
                    });
                    if b.clicked() && k != now {
                        chosen = Some(k);
                    }
                }
            })
    });
    let resp = r.inner.response;
    let name = format!("Type of item {item}");
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, !below, &name));
    crate::tips::on(resp, "bom:Type", "Type", why);
    chosen
}

/// The plain list `assembly.bom` gave, while the table is on its way.
fn plain_list(ui: &mut egui::Ui, rows: &[Value]) {
    egui::Grid::new("bom").striped(true).show(ui, |ui| {
        for h in [
            "Item",
            "Quantity",
            "Part number",
            "Description",
            "Material",
            "Mass (g)",
        ] {
            ui.label(RichText::new(h).strong());
        }
        ui.end_row();
        for r in rows {
            let text = |k: &str| match &r[k] {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            ui.label(text("item"));
            ui.label(text("quantity"));
            ui.label(text("part_number"));
            ui.label(text("description"));
            let material = text("material");
            if material.is_empty() {
                ui.label("-")
                    .on_hover_text("The part has no material set. Choose one with Material.");
            } else {
                ui.label(material);
            }
            match r["mass_g"].as_f64() {
                Some(m) => ui.label(format!("{m:.1}")),
                None => ui.label("-").on_hover_text(
                    "The mass is not known: the part has no shape to measure (it is missing or failed to build).",
                ),
            };
            ui.end_row();
        }
    });
}
