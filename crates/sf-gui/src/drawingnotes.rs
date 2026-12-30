//! Notes with a leader and formatted text, and tables from comma-separated text, in the window.
//!
//! The *Leader Note* tool takes clicks on a view: the first is the tip of the leader, any
//! between them are bends, the last is where the text starts, and Enter ends it. A window then
//! takes the words (with buttons for bold, italic, underline, size, superscript, subscript, a
//! stacked fraction and the diameter, degree and plus-minus signs, and a list of fields such as
//! the title or the material) and the end of the leader. OK sends the command an agent gives
//! (`drawing.add_formatted_note`). *Import Table* opens a window for a table made from CSV text
//! or a CSV file (`drawing.import_table_csv`).

use eframe::egui::{self, Id, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;
use crate::sketchedit::V2;

/// The tools of the sheet that collect clicks and end with Enter.
pub const TOOLS: [&str; 1] = ["Leader Note"];
/// The buttons that open a window at once.
pub const ACTIONS: [&str; 2] = ["Import Table", "Edit Table"];

pub const NOTE_WINDOW: &str = "Leader note";
pub const TABLE_WINDOW: &str = "Table from CSV";

pub fn is_tool(name: &str) -> bool {
    TOOLS.contains(&name)
}

pub fn is_action(name: &str) -> bool {
    ACTIONS.contains(&name)
}

pub fn prompt(done: usize) -> &'static str {
    if done == 0 {
        "Leader Note: click the point the leader points at"
    } else {
        "Leader Note: click the bends, then where the text goes, then press Enter (Escape starts again)"
    }
}

/// What a button of the format row puts round the selected words: (name, shown, opening, closing).
const FORMATS: [(&str, &str, &str, &str); 9] = [
    ("Bold", "B", "<b>", "</b>"),
    ("Italic", "I", "<i>", "</i>"),
    ("Underline", "U", "<u>", "</u>"),
    ("Larger text", "A+", "<size=5>", "</size>"),
    ("Superscript", "x\u{b2}", "<sup>", "</sup>"),
    ("Subscript", "x\u{2082}", "<sub>", "</sub>"),
    ("Fraction", "a/b", "<frac>", "</frac>"),
    ("Diameter sign", "\u{2300}", "%%c", ""),
    ("Degree sign", "\u{b0}", "%%d", ""),
];

const PLUS_MINUS: (&str, &str, &str, &str) = ("Plus-minus sign", "\u{b1}", "%%p", "");

/// The fields a note may show; the properties of the title block and of the model.
pub const FIELDS: [&str; 11] = [
    "Drawing.Title",
    "Drawing.Author",
    "Drawing.Company",
    "Drawing.Revision",
    "Drawing.Date",
    "Sheet.Name",
    "Sheet.Number",
    "Sheet.Scale",
    "Sheet.Standard",
    "Material",
    "Mass",
];

const ENDS: [(usize, &str, &str); 3] = [
    (0, "Arrow", "Arrow at the tip"),
    (1, "Dot", "Dot at the tip"),
    (2, "None", "Nothing at the tip"),
];

/// The tips of the windows' own controls.
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = FORMATS
        .iter()
        .chain(std::iter::once(&PLUS_MINUS))
        .map(|f| format!("notes:{}", f.0))
        .collect();
    for k in [
        "notes:Words",
        "notes:Field",
        "notes:Leader end",
        "notes:Text height",
        "table:Title",
        "table:CSV text",
        "table:File",
        "table:Header row",
        "table:Row height",
        "table:Text height",
    ] {
        keys.push(k.to_owned());
    }
    keys.extend(crate::drawingtable::tip_keys());
    keys
}

/// The words with `open` and `close` put round the characters `a..b` (a place between letters
/// when `a == b`), and where the cursor goes after: after the opening tag when nothing was
/// selected, else at the end of what was put in. With nothing to close (a sign, a field) the
/// opening text is put in after the selection instead and the cursor goes after it.
pub fn wrap(text: &str, a: usize, b: usize, open: &str, close: &str) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let (a, b) = (a.min(chars.len()), b.min(chars.len()));
    let (a, b) = (a.min(b), a.max(b));
    if close.is_empty() {
        // a sign or a field has nothing to enclose: it goes in after the selection
        let before: String = chars[..b].iter().collect();
        let after: String = chars[b..].iter().collect();
        return (format!("{before}{open}{after}"), b + open.chars().count());
    }
    let before: String = chars[..a].iter().collect();
    let inside: String = chars[a..b].iter().collect();
    let after: String = chars[b..].iter().collect();
    let cursor = if a == b {
        a + open.chars().count()
    } else {
        a + open.chars().count() + inside.chars().count() + close.chars().count()
    };
    (format!("{before}{open}{inside}{close}{after}"), cursor)
}

#[derive(Debug, Clone)]
pub struct NoteForm {
    pub view: i64,
    pub tip: V2,
    pub bends: Vec<V2>,
    pub seat: V2,
    pub text: String,
    /// 0 arrow, 1 dot, 2 none.
    pub end: usize,
    pub height: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TableForm {
    pub title: String,
    pub csv: String,
    pub path: String,
    pub header: bool,
    pub row_height: String,
    pub text_height: String,
    pub error: Option<String>,
}

impl Default for TableForm {
    fn default() -> Self {
        TableForm {
            title: String::new(),
            csv: String::new(),
            path: String::new(),
            header: true,
            row_height: String::new(),
            text_height: String::new(),
            error: None,
        }
    }
}

/// What the notes and table windows remember between frames.
#[derive(Debug, Default)]
pub struct Notes {
    pub note: Option<NoteForm>,
    pub table: Option<TableForm>,
    pub edit: Option<crate::drawingtable::EditForm>,
}

impl Notes {
    pub fn window_open(&self) -> bool {
        self.note.is_some() || self.table.is_some() || self.edit.is_some()
    }
}

/// A number typed in a box: blank is nothing, a comma is a point, a word is an error.
fn number(text: &str, what: &str) -> Result<Option<f64>, String> {
    let t = text.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    match t.parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(Some(v)),
        _ => Err(format!("{what} needs a number above zero")),
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl NoteForm {
    /// The command that makes the note, or what is wrong with the form.
    pub fn command(&self) -> Result<(&'static str, Value), String> {
        if self.text.trim().is_empty() {
            return Err("Write the words of the note first".into());
        }
        let end = ENDS
            .iter()
            .find(|e| e.0 == self.end)
            .map_or("arrow", |e| match e.0 {
                1 => "dot",
                2 => "none",
                _ => "arrow",
            });
        let mut args = json!({
            "view": self.view,
            "at": self.tip,
            "offset": [round2(self.seat[0] - self.tip[0]), round2(self.seat[1] - self.tip[1])],
            "text": self.text,
            "leader": {"end": end, "path": self.bends},
        });
        if let Some(h) = number(&self.height, "The text height")? {
            args["text_height"] = json!(h);
        }
        Ok(("drawing.add_formatted_note", args))
    }
}

impl TableForm {
    pub fn command(&self) -> Result<(&'static str, Value), String> {
        let (csv, path) = (self.csv.trim(), self.path.trim());
        let mut args = json!({"header": self.header});
        match (csv.is_empty(), path.is_empty()) {
            (true, true) => return Err("Paste the CSV text or give a file".into()),
            (false, false) => return Err("Use the text or the file, not both".into()),
            (false, true) => args["csv"] = json!(self.csv),
            (true, false) => args["path"] = json!(path),
        }
        if !self.title.trim().is_empty() {
            args["title"] = json!(self.title.trim());
        }
        if let Some(h) = number(&self.row_height, "The row height")? {
            args["row_height"] = json!(h);
        }
        if let Some(h) = number(&self.text_height, "The text height")? {
            args["text_height"] = json!(h);
        }
        Ok(("drawing.import_table_csv", args))
    }
}

fn labelled_button(ui: &mut egui::Ui, shown: &str, name: &str, tip_key: &str) -> egui::Response {
    let r = ui.add(egui::Button::new(shown));
    let name = name.to_owned();
    r.widget_info({
        let n = name.clone();
        move || WidgetInfo::labeled(WidgetType::Button, true, n.clone())
    });
    crate::tips::on(r, tip_key, &name, None)
}

impl Shell {
    /// Enter in the Leader Note tool: the first click was the tip, the last the place of the
    /// text and the ones between are bends. Opens the window.
    pub fn leader_note_finish(&mut self) {
        if self.sheet_clicks.len() < 2 {
            self.status =
                "Leader Note: click the point, then where the text goes, then press Enter".into();
            return;
        }
        let view = self.sheet_clicks[0].0;
        let points: Vec<V2> = self.sheet_clicks.drain(..).map(|(_, r)| r).collect();
        let n = points.len();
        self.markup.notes.note = Some(NoteForm {
            view,
            tip: points[0],
            bends: points[1..n - 1].to_vec(),
            seat: points[n - 1],
            text: String::new(),
            end: 0,
            height: String::new(),
            error: None,
        });
        self.status = "Leader Note: write the words".into();
    }

    /// The buttons that open a window at once.
    pub fn notes_action(&mut self, name: &str) {
        if !self.drawing_in_front() {
            self.status = format!("{name}: it works on a drawing");
            return;
        }
        if name == "Edit Table" {
            self.open_table_edit();
            return;
        }
        self.markup.notes.table = Some(TableForm::default());
        self.status = "Import Table: paste the CSV text or give a file".into();
    }

    pub fn notes_escape(&mut self) -> bool {
        let open = self.markup.notes.window_open();
        self.markup.notes.note = None;
        self.markup.notes.table = None;
        self.markup.notes.edit = None;
        open
    }

    pub fn notes_ui(&mut self, ctx: &egui::Context) {
        self.leader_note_ui(ctx);
        self.csv_table_ui(ctx);
        self.table_edit_ui(ctx);
    }

    fn leader_note_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.markup.notes.note.clone() else {
            return;
        };
        let (mut done, mut cancel) = (false, false);
        let id = Id::new(NOTE_WINDOW);
        let text_id = Id::new("leader-note-words");
        let mut insert: Option<(String, String)> = None;
        let win = self.centred_fitting(ctx, egui::Window::new(NOTE_WINDOW).resizable(false), id);
        let head = crate::dialogshell::Head::new(NOTE_WINDOW)
            .purpose(Some("What does the note say, and how does the leader end?"));
        crate::dialogshell::show(ctx, id, win, &head, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, shown, open, close) in FORMATS.iter().chain(std::iter::once(&PLUS_MINUS))
                {
                    if labelled_button(ui, shown, name, &format!("notes:{name}")).clicked() {
                        insert = Some(((*open).to_owned(), (*close).to_owned()));
                    }
                }
            });
            let t = crate::theme::paint::field(
                ui,
                egui::TextEdit::multiline(&mut form.text)
                    .id(text_id)
                    .desired_rows(4)
                    .desired_width(320.0),
                "",
            );
            t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Leader note words"));
            crate::tips::on(t, "notes:Words", "Words", None);
            ui.horizontal(|ui| {
                ui.label("Field");
                let combo = egui::ComboBox::from_id_salt("leader-note-field")
                    .selected_text("Insert a field")
                    .show_ui(ui, |ui| {
                        for f in FIELDS {
                            if ui.selectable_label(false, f).clicked() {
                                insert = Some((format!("{{{f}}}"), String::new()));
                            }
                        }
                    });
                combo.response.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::ComboBox, true, "Insert a field")
                });
                crate::tips::on(combo.response, "notes:Field", "Field", None);
            });
            ui.horizontal(|ui| {
                ui.label("Leader end");
                let options: Vec<(usize, &str, &str)> = ENDS.to_vec();
                let rs = crate::theme::paint::segmented(ui, &mut form.end, &options);
                for r in rs {
                    crate::tips::on(r, "notes:Leader end", "Leader end", None);
                }
            });
            ui.horizontal(|ui| {
                ui.label("Text height (mm, blank: the style's)");
                let h = crate::theme::paint::field(
                    ui,
                    egui::TextEdit::singleline(&mut form.height).desired_width(60.0),
                    "",
                );
                h.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Leader note text height")
                });
                crate::tips::on(h, "notes:Text height", "Text height", None);
            });
            if let Some(why) = &form.error {
                ui.colored_label(crate::theme::tokens_of(ui).danger, why);
            }
            let b = crate::dialogshell::ok_cancel_named(
                ui,
                true,
                None,
                "Add the leader note",
                "Cancel the leader note",
            );
            done |= b.ok;
            cancel |= b.cancel;
        });
        if let Some((open, close)) = insert {
            let mut state = egui::TextEdit::load_state(ctx, text_id).unwrap_or_default();
            let len = form.text.chars().count();
            let (a, b) = state.cursor.char_range().map_or((len, len), |r| {
                let [lo, hi] = r.sorted_cursors();
                (lo.index.into(), hi.index.into())
            });
            let (text, cursor) = wrap(&form.text, a, b, &open, &close);
            form.text = text;
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(cursor),
                )));
            state.store(ctx, text_id);
            ctx.memory_mut(|m| m.request_focus(text_id));
        }
        if done {
            match form.command() {
                Ok((name, args)) => {
                    self.markup.notes.note = None;
                    self.drawing_command(name, args);
                }
                Err(e) => {
                    self.status = format!("Leader Note: {e}");
                    form.error = Some(e);
                    self.markup.notes.note = Some(form);
                }
            }
        } else if cancel {
            self.markup.notes.note = None;
        } else {
            self.markup.notes.note = Some(form);
        }
    }

    fn csv_table_ui(&mut self, ctx: &egui::Context) {
        let Some(mut form) = self.markup.notes.table.clone() else {
            return;
        };
        let (mut done, mut cancel) = (false, false);
        let id = Id::new(TABLE_WINDOW);
        let win = self.centred_fitting(ctx, egui::Window::new(TABLE_WINDOW).resizable(false), id);
        let head = crate::dialogshell::Head::new(TABLE_WINDOW)
            .purpose(Some("Make a table from comma-separated text"));
        crate::dialogshell::show(ctx, id, win, &head, |ui| {
            let small =
                |ui: &mut egui::Ui, label: &str, text: &mut String, name: &str, tip: &str| {
                    ui.horizontal(|ui| {
                        ui.label(label);
                        let r = crate::theme::paint::field(
                            ui,
                            egui::TextEdit::singleline(text).desired_width(160.0),
                            "",
                        );
                        let n = name.to_owned();
                        r.widget_info(move || {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, n.clone())
                        });
                        crate::tips::on(r, tip, label, None);
                    });
                };
            small(
                ui,
                "Title (blank: none)",
                &mut form.title,
                "Table title",
                "table:Title",
            );
            let t = crate::theme::paint::field(
                ui,
                egui::TextEdit::multiline(&mut form.csv)
                    .desired_rows(5)
                    .desired_width(320.0),
                "",
            );
            t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Table CSV text"));
            crate::tips::on(t, "table:CSV text", "CSV text", None);
            small(
                ui,
                "Or a file",
                &mut form.path,
                "Table CSV file",
                "table:File",
            );
            let c =
                crate::theme::paint::checkbox(ui, &mut form.header, "First row is the headings");
            c.widget_info({
                let on = form.header;
                move || {
                    WidgetInfo::selected(
                        WidgetType::Checkbox,
                        true,
                        on,
                        "First row is the headings",
                    )
                }
            });
            crate::tips::on(c, "table:Header row", "Header row", None);
            small(
                ui,
                "Row height (mm)",
                &mut form.row_height,
                "Table row height",
                "table:Row height",
            );
            small(
                ui,
                "Text height (mm)",
                &mut form.text_height,
                "Table text height",
                "table:Text height",
            );
            if let Some(why) = &form.error {
                ui.colored_label(crate::theme::tokens_of(ui).danger, why);
            }
            let b = crate::dialogshell::ok_cancel_named(
                ui,
                true,
                None,
                "Add the CSV table",
                "Cancel the CSV table",
            );
            done |= b.ok;
            cancel |= b.cancel;
        });
        if done {
            match form.command() {
                Ok((name, args)) => {
                    self.markup.notes.table = None;
                    self.drawing_command(name, args);
                }
                Err(e) => {
                    self.status = format!("Import Table: {e}");
                    form.error = Some(e);
                    self.markup.notes.table = Some(form);
                }
            }
        } else if cancel {
            self.markup.notes.table = None;
        } else {
            self.markup.notes.table = Some(form);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn a_tag_goes_round_the_selected_words_and_the_cursor_after_it() {
        // "abcd" with "bc" selected: a<b>bc</b>d, the cursor (10 letters in) after the closing tag
        assert_eq!(
            wrap("abcd", 1, 3, "<b>", "</b>"),
            ("a<b>bc</b>d".into(), 10)
        );
        // nothing selected: the pair is put in and the cursor stands between the tags
        assert_eq!(wrap("ab", 1, 1, "<i>", "</i>"), ("a<i></i>b".into(), 4));
        // a sign alone has nothing to close: it goes in after the selection (a reversed range
        // is the same range), the cursor after it
        assert_eq!(wrap("ab", 2, 0, "%%c", ""), ("ab%%c".into(), 5));
        assert_eq!(wrap("ab", 9, 9, "%%d", ""), ("ab%%d".into(), 5));
    }
}
