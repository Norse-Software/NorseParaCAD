//! A table that is already on a drawing, changed in a window: its words cell by cell, rows and
//! columns added and removed, column widths, row and text height, the heading row, the title, and
//! the whole contents replaced from comma-separated text. Every change is one of the table
//! commands an agent gives (`drawing.set_table_cell`, `drawing.table_edit`,
//! `drawing.set_table_options`, `drawing.import_table_csv`) and so one undo step.

use eframe::egui::{self, Id, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_bridge::TableInfo;

use crate::shell::Shell;

pub const WINDOW: &str = "Edit table";

pub fn tip_keys() -> Vec<String> {
    [
        "Table",
        "Cell",
        "Width",
        "Add row",
        "Remove row",
        "Add column",
        "Remove column",
        "Heading row",
        "Row height",
        "Text height",
        "Fit widths",
        "Title",
        "CSV text",
        "File",
        "Replace",
        "Close",
    ]
    .iter()
    .map(|k| format!("tableedit:{k}"))
    .collect()
}

/// The words in the boxes of one table.
#[derive(Debug, Clone, PartialEq)]
pub struct Fields {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub widths: Vec<String>,
    pub row_height: String,
    pub text_height: String,
    pub heading: bool,
}

/// A length in millimetres as it is written in a box.
fn mm(v: f64) -> String {
    format!("{}", (v * 100.0).round() / 100.0)
}

impl Fields {
    pub fn of(t: &TableInfo) -> Fields {
        let n = t.columns.len();
        Fields {
            title: t.title.clone(),
            columns: t.columns.clone(),
            rows: t
                .rows
                .iter()
                .map(|r| {
                    let mut r = r.clone();
                    r.resize(n, String::new());
                    r
                })
                .collect(),
            widths: (0..n)
                .map(|c| mm(t.widths.get(c).copied().unwrap_or(30.0)))
                .collect(),
            row_height: mm(t.row_height),
            text_height: mm(t.text_height),
            heading: t.heading,
        }
    }

    fn same_shape(&self, other: &Fields) -> bool {
        self.columns.len() == other.columns.len() && self.rows.len() == other.rows.len()
    }

    /// Takes over what changed on the sheet (`old` to `new`), and keeps what is being typed in
    /// the other boxes.
    fn take_changes(&mut self, old: &Fields, new: &Fields) {
        fn one<T: Clone + PartialEq>(mine: &mut T, old: &T, new: &T) {
            if old != new {
                mine.clone_from(new);
            }
        }
        one(&mut self.title, &old.title, &new.title);
        one(&mut self.row_height, &old.row_height, &new.row_height);
        one(&mut self.text_height, &old.text_height, &new.text_height);
        one(&mut self.heading, &old.heading, &new.heading);
        for (c, m) in self.columns.iter_mut().enumerate() {
            one(m, &old.columns[c], &new.columns[c]);
        }
        for (c, m) in self.widths.iter_mut().enumerate() {
            one(m, &old.widths[c], &new.widths[c]);
        }
        for (r, row) in self.rows.iter_mut().enumerate() {
            for (c, m) in row.iter_mut().enumerate() {
                one(m, &old.rows[r][c], &new.rows[r][c]);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct EditForm {
    pub table: i64,
    /// What the sheet held when it was last looked at.
    seen: Fields,
    /// What the sheet holds once the commands sent so far have run.
    sent: Fields,
    /// What is in the boxes.
    pub now: Fields,
    pub replace: bool,
    pub csv: String,
    pub path: String,
    pub error: Option<String>,
}

impl EditForm {
    pub fn new(t: &TableInfo) -> EditForm {
        let f = Fields::of(t);
        EditForm {
            table: t.id,
            seen: f.clone(),
            sent: f.clone(),
            now: f,
            replace: false,
            csv: String::new(),
            path: String::new(),
            error: None,
        }
    }

    /// Brings the boxes up to date with the table as the sheet now has it.
    pub fn refresh(&mut self, t: &TableInfo) {
        let new = Fields::of(t);
        if new == self.seen {
            return;
        }
        if new.same_shape(&self.seen) && self.now.same_shape(&new) {
            self.now.take_changes(&self.seen, &new);
            self.sent.take_changes(&self.seen, &new);
        } else {
            self.now = new.clone();
            self.sent = new.clone();
        }
        self.seen = new;
    }

    /// The commands for the boxes that differ from what was sent. A box for which `busy` says it
    /// is still being typed in waits. A number that is not one is put back and reported.
    pub fn pending(&mut self, busy: impl Fn(Spot) -> bool) -> Vec<(&'static str, Value)> {
        let mut out = Vec::new();
        let id = self.table;
        for c in 0..self.now.columns.len() {
            if self.now.columns[c] != self.sent.columns[c] && !busy(Spot::Heading(c)) {
                self.sent.columns[c] = self.now.columns[c].clone();
                out.push((
                    "drawing.set_table_cell",
                    json!({"table": id, "column": c, "text": self.now.columns[c]}),
                ));
            }
        }
        for r in 0..self.now.rows.len() {
            for c in 0..self.now.columns.len() {
                if self.now.rows[r][c] != self.sent.rows[r][c] && !busy(Spot::Cell(r, c)) {
                    self.sent.rows[r][c] = self.now.rows[r][c].clone();
                    out.push((
                        "drawing.set_table_cell",
                        json!({"table": id, "row": r, "column": c, "text": self.now.rows[r][c]}),
                    ));
                }
            }
        }
        if self.now.title != self.sent.title && !busy(Spot::Title) {
            self.sent.title = self.now.title.clone();
            out.push((
                "drawing.set_table_options",
                json!({"table": id, "title": self.now.title}),
            ));
        }
        if self.now.heading != self.sent.heading {
            self.sent.heading = self.now.heading;
            out.push((
                "drawing.set_table_options",
                json!({"table": id, "heading": self.now.heading}),
            ));
        }
        let widths_changed = (0..self.now.widths.len())
            .any(|c| self.now.widths[c] != self.sent.widths[c] && !busy(Spot::Width(c)));
        if widths_changed && !(0..self.now.widths.len()).any(|c| busy(Spot::Width(c))) {
            let widths: Result<Vec<f64>, String> = self
                .now
                .widths
                .iter()
                .map(|w| positive(w, "A column width"))
                .collect();
            match widths {
                Ok(w) => {
                    self.sent.widths = self.now.widths.clone();
                    self.error = None;
                    out.push((
                        "drawing.set_table_options",
                        json!({"table": id, "widths": w}),
                    ));
                }
                Err(e) => {
                    self.now.widths = self.sent.widths.clone();
                    self.error = Some(e);
                }
            }
        }
        for (spot, key, what) in [
            (Spot::RowHeight, "row_height", "The row height"),
            (Spot::TextHeight, "text_height", "The text height"),
        ] {
            let (now, sent) = match spot {
                Spot::RowHeight => (&mut self.now.row_height, &mut self.sent.row_height),
                _ => (&mut self.now.text_height, &mut self.sent.text_height),
            };
            if now == sent || busy(spot) {
                continue;
            }
            match positive(now, what) {
                Ok(v) => {
                    sent.clone_from(now);
                    self.error = None;
                    let mut args = json!({"table": id});
                    args[key] = json!(v);
                    out.push(("drawing.set_table_options", args));
                }
                Err(e) => {
                    now.clone_from(sent);
                    self.error = Some(e);
                }
            }
        }
        out
    }

    /// The command that replaces the table from the CSV text or file.
    pub fn replace_command(&self) -> Result<(&'static str, Value), String> {
        let (csv, path) = (self.csv.trim(), self.path.trim());
        let mut args = json!({"table": self.table, "header": self.now.heading});
        match (csv.is_empty(), path.is_empty()) {
            (true, true) => return Err("Paste the CSV text or give a file".into()),
            (false, false) => return Err("Use the text or the file, not both".into()),
            (false, true) => args["csv"] = json!(self.csv),
            (true, false) => args["path"] = json!(path),
        }
        Ok(("drawing.import_table_csv", args))
    }
}

/// A box of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Spot {
    Title,
    Heading(usize),
    Width(usize),
    Cell(usize, usize),
    RowHeight,
    TextHeight,
}

fn spot_id(table: i64, spot: Spot) -> Id {
    Id::new(("table-edit", table, spot))
}

/// A number typed in a box; a comma is a point.
fn positive(text: &str, what: &str) -> Result<f64, String> {
    match text.trim().replace(',', ".").parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(v),
        _ => Err(format!("{what} needs a number above zero")),
    }
}

/// A one-line box with its accessible name and tip.
fn boxed(
    ui: &mut egui::Ui,
    text: &mut String,
    id: Id,
    width: f32,
    name: String,
    tip: (&str, &str),
) {
    let r = crate::theme::paint::field(
        ui,
        egui::TextEdit::singleline(text).id(id).desired_width(width),
        "",
    );
    r.widget_info(move || WidgetInfo::labeled(WidgetType::TextEdit, true, name.clone()));
    crate::tips::on(r, tip.0, tip.1, None);
}

fn button(ui: &mut egui::Ui, shown: &str, name: String, tip: (&str, &str)) -> bool {
    let r = ui.add(egui::Button::new(shown));
    r.widget_info(move || WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
    crate::tips::on(r, tip.0, tip.1, None).clicked()
}

fn name_of(t: &TableInfo) -> String {
    format!("{} table {}", t.kind, t.id)
}

impl Shell {
    fn sheet_tables(&self) -> (i64, Vec<TableInfo>) {
        self.shown_drawing(self.active)
            .and_then(|i| i.sheet())
            .map(|s| (s.id, s.tables.clone()))
            .unwrap_or_default()
    }

    /// *Edit Table*: opens the window on the newest table of the sheet.
    pub fn open_table_edit(&mut self) {
        let (_, tables) = self.sheet_tables();
        match tables.last() {
            Some(t) => {
                self.markup.notes.edit = Some(EditForm::new(t));
                self.status = "Edit Table: change the words and sizes".into();
            }
            None => self.status = "Edit Table: there is no table on this sheet".into(),
        }
    }

    pub(crate) fn table_edit_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.markup.notes.edit.take() else {
            return;
        };
        if !self.drawing_in_front() {
            return;
        }
        let (sheet, tables) = self.sheet_tables();
        match tables.iter().find(|t| t.id == form.table) {
            Some(t) => form.refresh(t),
            None => match tables.last() {
                Some(t) => form = EditForm::new(t),
                None => return,
            },
        }
        let mut pick = None;
        let mut edit: Vec<(&'static str, Value)> = Vec::new();
        let (mut close, mut replace) = (false, false);
        let id = Id::new(WINDOW);
        let win = self.centred_fitting(ctx, egui::Window::new(WINDOW).resizable(false), id);
        let head = crate::dialogshell::Head::new(WINDOW)
            .purpose(Some("Change a table that is on the sheet"));
        let room = ctx.content_rect().height();
        let table = form.table;
        crate::dialogshell::show(ctx, id, win, &head, |ui| {
            ui.horizontal(|ui| {
                ui.label("Table");
                let current = tables
                    .iter()
                    .find(|t| t.id == table)
                    .map_or_else(String::new, name_of);
                let combo = egui::ComboBox::from_id_salt("table-edit-choice")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for t in &tables {
                            if ui.selectable_label(t.id == table, name_of(t)).clicked()
                                && t.id != table
                            {
                                pick = Some(t.id);
                            }
                        }
                    });
                combo.response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::ComboBox, true, "Table to edit")
                });
                crate::tips::on(combo.response, "tableedit:Table", "Table", None);
                ui.label("Title");
                boxed(
                    ui,
                    &mut form.now.title,
                    spot_id(table, Spot::Title),
                    140.0,
                    "Edited table title".into(),
                    ("tableedit:Title", "Title"),
                );
            });
            ui.horizontal(|ui| {
                let c = crate::theme::paint::checkbox(ui, &mut form.now.heading, "Heading row");
                c.widget_info({
                    let on = form.now.heading;
                    move || WidgetInfo::selected(WidgetType::Checkbox, true, on, "Heading row")
                });
                crate::tips::on(c, "tableedit:Heading row", "Heading row", None);
                ui.label("Row height");
                boxed(
                    ui,
                    &mut form.now.row_height,
                    spot_id(table, Spot::RowHeight),
                    45.0,
                    "Edited row height".into(),
                    ("tableedit:Row height", "Row height"),
                );
                ui.label("Text height");
                boxed(
                    ui,
                    &mut form.now.text_height,
                    spot_id(table, Spot::TextHeight),
                    45.0,
                    "Edited text height".into(),
                    ("tableedit:Text height", "Text height"),
                );
                if button(
                    ui,
                    "Fit widths",
                    "Fit widths".into(),
                    ("tableedit:Fit widths", "Fit widths"),
                ) {
                    edit.push((
                        "drawing.set_table_options",
                        json!({"table": table, "fit_widths": true}),
                    ));
                }
            });
            egui::ScrollArea::both()
                .id_salt("table-edit-cells")
                .max_height((room - 340.0).clamp(90.0, 260.0))
                .max_width(520.0)
                .show(ui, |ui| {
                    egui::Grid::new("table-edit-grid").show(ui, |ui| {
                        let columns = form.now.columns.len();
                        ui.label("Width (mm)");
                        for (c, text) in form.now.widths.iter_mut().enumerate() {
                            boxed(
                                ui,
                                text,
                                spot_id(table, Spot::Width(c)),
                                80.0,
                                format!("Width of column {}", c + 1),
                                ("tableedit:Width", "Width"),
                            );
                        }
                        ui.end_row();
                        ui.label("Heading");
                        for (c, text) in form.now.columns.iter_mut().enumerate() {
                            boxed(
                                ui,
                                text,
                                spot_id(table, Spot::Heading(c)),
                                80.0,
                                format!("Heading of column {}", c + 1),
                                ("tableedit:Cell", "Cell"),
                            );
                        }
                        ui.end_row();
                        for (r, row) in form.now.rows.iter_mut().enumerate() {
                            ui.label(format!("Row {}", r + 1));
                            for (c, text) in row.iter_mut().enumerate() {
                                boxed(
                                    ui,
                                    text,
                                    spot_id(table, Spot::Cell(r, c)),
                                    80.0,
                                    format!("Cell row {} column {}", r + 1, c + 1),
                                    ("tableedit:Cell", "Cell"),
                                );
                            }
                            if button(
                                ui,
                                "\u{2212}",
                                format!("Remove row {}", r + 1),
                                ("tableedit:Remove row", "Remove row"),
                            ) {
                                edit.push((
                                    "drawing.table_edit",
                                    json!({"table": table, "op": "remove_row", "index": r}),
                                ));
                            }
                            ui.end_row();
                        }
                        if columns > 1 {
                            ui.label("");
                            for c in 0..columns {
                                if button(
                                    ui,
                                    "\u{2212}",
                                    format!("Remove column {}", c + 1),
                                    ("tableedit:Remove column", "Remove column"),
                                ) {
                                    edit.push((
                                        "drawing.table_edit",
                                        json!({"table": table, "op": "remove_column", "index": c}),
                                    ));
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
            ui.horizontal(|ui| {
                if button(
                    ui,
                    "Add row",
                    "Add row".into(),
                    ("tableedit:Add row", "Add row"),
                ) {
                    edit.push((
                        "drawing.table_edit",
                        json!({"table": table, "op": "add_row"}),
                    ));
                }
                if button(
                    ui,
                    "Add column",
                    "Add column".into(),
                    ("tableedit:Add column", "Add column"),
                ) {
                    edit.push((
                        "drawing.table_edit",
                        json!({"table": table, "op": "add_column"}),
                    ));
                }
                let c = crate::theme::paint::checkbox(ui, &mut form.replace, "Replace from CSV");
                c.widget_info({
                    let on = form.replace;
                    move || WidgetInfo::selected(WidgetType::Checkbox, true, on, "Replace from CSV")
                });
                crate::tips::on(c, "tableedit:Replace", "Replace", None);
            });
            if form.replace {
                let t = crate::theme::paint::field(
                    ui,
                    egui::TextEdit::multiline(&mut form.csv)
                        .desired_rows(3)
                        .desired_width(320.0),
                    "",
                );
                t.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Replacement CSV text")
                });
                crate::tips::on(t, "tableedit:CSV text", "CSV text", None);
                ui.horizontal(|ui| {
                    ui.label("Or a file");
                    boxed(
                        ui,
                        &mut form.path,
                        Id::new("table-edit-file"),
                        160.0,
                        "Replacement CSV file".into(),
                        ("tableedit:File", "File"),
                    );
                    replace = button(
                        ui,
                        "Replace",
                        "Replace the table".into(),
                        ("tableedit:Replace", "Replace"),
                    );
                });
            }
            if let Some(why) = &form.error {
                ui.colored_label(crate::theme::tokens_of(ui).danger, why);
            }
            close = crate::dialogshell::footer(ui, None, |ui| {
                let c = crate::dialogshell::secondary_button(ui, "Close", true);
                c.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Close the table window")
                });
                crate::tips::on(c, "tableedit:Close", "Close", None).clicked()
            });
        });

        // what was typed goes first, so a row or column taken away does not move it (a click on a
        // button has taken the focus from the box by now)
        let focused = ctx.memory(|m| m.focused());
        let mut commands = form.pending(|s| focused == Some(spot_id(table, s)));
        commands.append(&mut edit);
        if replace {
            match form.replace_command() {
                Ok(c) => {
                    commands.push(c);
                    form.csv.clear();
                    form.path.clear();
                    form.replace = false;
                    form.error = None;
                }
                Err(e) => {
                    self.status = format!("Edit Table: {e}");
                    form.error = Some(e);
                }
            }
        }
        for (name, mut args) in commands {
            args["sheet"] = json!(sheet);
            self.drawing_command(name, args);
        }
        if let Some(t) = pick.and_then(|p| tables.iter().find(|t| t.id == p)) {
            form = EditForm::new(t);
        }
        if !close {
            self.markup.notes.edit = Some(form);
        }
    }
}
