//! The Drawing Standards window (the drawing panel's *Drawing Standards* button): put ISO, ANSI or
//! DIN or a style set of one's own on the drawing, change its line widths, line types, text
//! heights and arrowheads, save the styles as one's own; save the sheet as a template and start a
//! sheet or a drawing from one; and build a title block with fields bound to properties. It sends
//! the same commands an agent would (`drawing.standard_list`, `drawing.set_standard`,
//! `drawing.set_style`, `drawing.style_save`, `drawing.template_*`, `drawing.title_block_*`).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The button that opens the window (in the drawing panel, under Title block).
pub const BUTTON: &str = "Drawing Standards";

/// The tip keys of the window's controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 28] = [
    BUTTON,
    "dwgstd:Page",
    "dwgstd:Standard",
    "dwgstd:Style set",
    "dwgstd:Delete style set",
    "dwgstd:Width",
    "dwgstd:Line type",
    "dwgstd:Text height",
    "dwgstd:Arrow length",
    "dwgstd:Arrowhead",
    "dwgstd:Opening",
    "dwgstd:Decimal sign",
    "dwgstd:Apply",
    "dwgstd:Style set name",
    "dwgstd:Save style set",
    "dwgstd:Use template",
    "dwgstd:New drawing",
    "dwgstd:Delete template",
    "dwgstd:Template name",
    "dwgstd:Save template",
    "dwgstd:Block",
    "dwgstd:Use block",
    "dwgstd:Field",
    "dwgstd:Field kind",
    "dwgstd:Field text",
    "dwgstd:Field place",
    "dwgstd:Add field",
    "dwgstd:Make block",
];

/// The commands the window sends.
pub const COMMANDS: [&str; 12] = [
    "drawing.standard_list",
    "drawing.set_standard",
    "drawing.set_style",
    "drawing.style_save",
    "drawing.style_delete",
    "drawing.template_save",
    "drawing.template_list",
    "drawing.template_apply",
    "drawing.new_from_template",
    "drawing.template_delete",
    "drawing.title_block_set",
    "drawing.title_block_field",
];

/// The three pages of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Standard,
    Templates,
    TitleBlock,
}

impl Page {
    pub const ALL: [Page; 3] = [Page::Standard, Page::Templates, Page::TitleBlock];

    pub fn label(self) -> &'static str {
        match self {
            Page::Standard => "Standard and styles",
            Page::Templates => "Templates",
            Page::TitleBlock => "Title block",
        }
    }
}

/// One style of the drawing as the window edits it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StyleRow {
    pub key: String,
    pub name: String,
    pub width: String,
    pub line_type: String,
    pub height: String,
    pub arrow: String,
    orig: [String; 4],
}

impl StyleRow {
    fn now(&self) -> [String; 4] {
        [
            self.width.clone(),
            self.line_type.clone(),
            self.height.clone(),
            self.arrow.clone(),
        ]
    }

    pub fn changed(&self) -> bool {
        self.now() != self.orig
    }
}

/// A field of a title block being typed.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDraft {
    pub name: String,
    pub kind: String,
    pub text: String,
    pub x: String,
    pub y: String,
    pub height: String,
}

impl Default for FieldDraft {
    fn default() -> Self {
        FieldDraft {
            name: String::new(),
            kind: "property".into(),
            text: "Model.PartNumber".into(),
            x: "2".into(),
            y: "2".into(),
            height: "3.5".into(),
        }
    }
}

/// What the window holds.
#[derive(Debug, Default)]
pub struct DwgStdUi {
    pub open: bool,
    pub page: Page,
    /// The last answer of `drawing.standard_list`.
    pub state: Value,
    /// The last answer of `drawing.template_list`.
    pub templates: Value,
    pub rows: Vec<StyleRow>,
    /// The dimension style's arrowhead, opening and decimal sign, and what they were.
    pub arrow: String,
    pub opening: String,
    pub decimal: String,
    dim_orig: [String; 3],
    pub set_name: String,
    pub template_name: String,
    /// The title block shown on the third page.
    pub block: String,
    pub new_block: String,
    pub start_empty: bool,
    pub field: FieldDraft,
    pub error: Option<String>,
    /// Commands sent and not answered yet.
    pub pending: usize,
    /// How many answers have come, for tests.
    pub answers: u64,
    /// Where the style sets and templates are kept (`drawing-styles` and `drawing-templates` in
    /// it); the settings folder when none. Kept when the window is opened again.
    pub folder: Option<std::path::PathBuf>,
}

/// The arguments of a command with the window's folder put in, for the commands that take one.
fn with_folder(folder: Option<&std::path::Path>, name: &str, mut args: Value) -> Value {
    let Some(root) = folder else {
        return args;
    };
    let sub = match name {
        "drawing.standard_list"
        | "drawing.set_standard"
        | "drawing.style_save"
        | "drawing.style_delete" => "drawing-styles",
        "drawing.template_save"
        | "drawing.template_list"
        | "drawing.template_apply"
        | "drawing.new_from_template"
        | "drawing.template_delete" => "drawing-templates",
        _ => return args,
    };
    args["folder"] = json!(root.join(sub).display().to_string());
    args
}

fn num(v: &Value) -> String {
    v.as_f64()
        .map(crate::params::trim_number)
        .unwrap_or_default()
}

impl DwgStdUi {
    fn read(&mut self, r: &Value) {
        self.state = r.clone();
        let d = &r["drawing"];
        let roles = r["roles"].as_array().cloned().unwrap_or_default();
        self.rows = roles
            .iter()
            .map(|role| {
                let key = role["key"].as_str().unwrap_or("").to_owned();
                let s = &d["styles"][&key];
                let mut row = StyleRow {
                    name: role["name"].as_str().unwrap_or("").to_owned(),
                    width: num(&s["line_width"]),
                    line_type: s["line_type"].as_str().unwrap_or("").to_owned(),
                    height: num(&s["text_height"]),
                    arrow: num(&s["arrow_length"]),
                    key,
                    orig: Default::default(),
                };
                row.orig = row.now();
                row
            })
            .collect();
        let dim = &d["styles"]["dimension"];
        self.arrow = dim["arrow"].as_str().unwrap_or("filled").to_owned();
        self.opening = dim["arrow_angle"]
            .as_f64()
            .map_or_else(String::new, crate::params::trim_number);
        self.decimal = dim["decimal_separator"].as_str().unwrap_or(".").to_owned();
        self.dim_orig = [
            self.arrow.clone(),
            self.opening.clone(),
            self.decimal.clone(),
        ];
        let blocks = d["title_blocks"].as_object();
        if blocks.is_none_or(|b| !b.contains_key(&self.block)) {
            self.block = d["sheet"]["title_block"]
                .as_str()
                .filter(|b| !b.is_empty())
                .or_else(|| blocks.and_then(|b| b.keys().next().map(String::as_str)))
                .unwrap_or("")
                .to_owned();
        }
    }

    fn dim_changed(&self) -> bool {
        [
            self.arrow.clone(),
            self.opening.clone(),
            self.decimal.clone(),
        ] != self.dim_orig
    }

    /// The row of a style, for tests.
    pub fn row(&self, key: &str) -> Option<&StyleRow> {
        self.rows.iter().find(|r| r.key == key)
    }

    /// The drawing's standard, as the session said.
    pub fn standard(&self) -> &str {
        self.state["drawing"]["standard"].as_str().unwrap_or("")
    }

    /// The commands Apply sends: one `drawing.set_style` a changed style.
    fn apply_commands(&self, doc: &Option<String>) -> Result<Vec<(&'static str, Value)>, String> {
        let n = |t: &str, what: String| {
            t.trim()
                .replace(',', ".")
                .parse::<f64>()
                .map_err(|_| format!("{what} is not a number: {}.", t.trim()))
        };
        let mut out = Vec::new();
        for r in self.rows.iter().filter(|r| r.changed()) {
            let mut a = json!({"doc": doc, "style": r.key});
            if r.width != r.orig[0] {
                a["line_width"] = json!(n(&r.width, format!("The width of {}", r.name))?);
            }
            if r.line_type != r.orig[1] && !r.line_type.is_empty() {
                a["line_type"] = json!(r.line_type);
            }
            if r.height != r.orig[2] {
                a["text_height"] = json!(n(&r.height, format!("The text height of {}", r.name))?);
            }
            if r.arrow != r.orig[3] {
                a["arrow_length"] = json!(n(&r.arrow, format!("The arrow length of {}", r.name))?);
            }
            out.push(("drawing.set_style", a));
        }
        if self.dim_changed() {
            let mut a = json!({"doc": doc, "style": "dimension", "arrow": self.arrow,
                               "decimal_separator": self.decimal});
            if !self.opening.trim().is_empty() {
                a["arrow_angle"] = json!(n(&self.opening, "The opening".into())?);
            }
            out.push(("drawing.set_style", a));
        }
        Ok(out)
    }
}

impl Shell {
    fn dwgstd_doc(&self) -> Option<String> {
        self.drawing_in_front()
            .then(|| self.docs.get(self.active).and_then(|d| d.id.clone()))
            .flatten()
    }

    /// Open the window and read the standards, the styles and the templates.
    pub fn dwgstd_open(&mut self) {
        let Some(doc) = self.dwgstd_doc() else {
            self.status = format!("{BUTTON}: open a drawing first.");
            return;
        };
        let keep_page = self.dwgstd.page;
        let folder = self.dwgstd.folder.take();
        self.dwgstd = DwgStdUi {
            open: true,
            page: keep_page,
            folder,
            ..DwgStdUi::default()
        };
        self.dwgstd_send(vec![
            ("drawing.standard_list", json!({"doc": doc})),
            ("drawing.template_list", json!({})),
        ]);
    }

    fn dwgstd_send(&mut self, send: Vec<(&'static str, Value)>) {
        if send.is_empty() {
            return;
        }
        self.dwgstd.error = None;
        self.dwgstd.pending += send.len();
        if let Some(l) = &self.live {
            for (name, args) in send {
                l.command(name, with_folder(self.dwgstd.folder.as_deref(), name, args));
            }
        }
    }

    /// The ribbon or panel button. True when it was this one.
    pub fn dwgstd_button(&mut self, name: &str) -> bool {
        if name != BUTTON {
            return false;
        }
        self.dwgstd_open();
        true
    }

    /// The button in the drawing panel.
    pub fn dwgstd_panel_button(&mut self, ui: &mut egui::Ui) {
        let b = ui.button(BUTTON);
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, BUTTON));
        if crate::tips::on(b, BUTTON, BUTTON, None).clicked() {
            self.dwgstd_open();
        }
    }

    /// An answer to one of the window's commands. Never takes the answer from the others (the
    /// drawing is read again as after any drawing command).
    pub fn dwgstd_answered(&mut self, name: &str, result: &Value) -> bool {
        if !self.dwgstd.open || !COMMANDS.contains(&name) || self.dwgstd.pending == 0 {
            return false;
        }
        let w = &mut self.dwgstd;
        w.answers += 1;
        w.pending -= 1;
        if result["ok"] != json!(true) {
            let e = &result["error"];
            let mut t = e["message"]
                .as_str()
                .unwrap_or("The drawing could not be changed.")
                .to_owned();
            if let Some(h) = e["hint"].as_str() {
                t.push(' ');
                t.push_str(h);
            }
            w.error = Some(t);
            return false;
        }
        let r = &result["result"];
        let mut again: Vec<(&'static str, Value)> = Vec::new();
        match name {
            "drawing.standard_list" => w.read(r),
            "drawing.template_list" => w.templates = r.clone(),
            _ => {
                again.push(("drawing.standard_list", json!({"doc": r["doc"].as_str()})));
                if name.contains("template") {
                    again.push(("drawing.template_list", json!({})));
                }
                self.status = match name {
                    "drawing.style_save" => "Style set saved".into(),
                    "drawing.template_save" => "Template saved".into(),
                    "drawing.new_from_template" => "Drawing made from the template".into(),
                    _ => "Drawing standards changed".into(),
                };
            }
        }
        if !again.is_empty() {
            // (a new drawing is in front now: ask about it)
            if let Some(doc) = self.dwgstd_doc() {
                again[0].1 = json!({"doc": doc});
            }
            self.dwgstd_send(again);
        }
        false
    }

    /// The window, when it is open.
    pub fn dwgstd_ui(&mut self, ctx: &egui::Context) {
        if !self.dwgstd.open {
            return;
        }
        let doc = self.dwgstd_doc();
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let mut close = false;
        let room = self.dialog_area().height();
        let head = crate::dialogshell::Head::new(BUTTON)
            .purpose(crate::dialogshell::purpose_of(BUTTON))
            .closable();
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new("drawing_standards"),
            self.centred(egui::Window::new(BUTTON))
                .resizable(true)
                .default_width(600.0),
            &head,
            |ui| {
                let w = &mut self.dwgstd;
                ui.horizontal(|ui| {
                    for p in Page::ALL {
                        let on = w.page == p;
                        let r = crate::theme::paint::selectable_row(ui, on, p.label());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                on,
                                format!("Page {}", p.label()),
                            )
                        });
                        if crate::tips::on(r, "dwgstd:Page", p.label(), None).clicked() {
                            w.page = p;
                        }
                    }
                });
                if w.state.is_null() {
                    ui.label("Reading the standards...");
                } else {
                    // (the room under the ribbon less the window's own head, pages and buttons:
                    // the window stays whole at 150 % in a low window, and scrolls)
                    egui::ScrollArea::vertical()
                        .max_height((room - 190.0).clamp(70.0, 330.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| match w.page {
                            Page::Standard => standard_page(ui, w, &doc, &mut send),
                            Page::Templates => templates_page(ui, w, &doc, &mut send),
                            Page::TitleBlock => block_page(ui, w, &doc, &mut send),
                        });
                    if w.page == Page::Standard {
                        apply_row(ui, w, &doc, &mut send);
                    }
                }
                if let Some(e) = &w.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
                }
                let answer = crate::dialogshell::ok_cancel(ui, true, None);
                close = answer.ok || answer.cancel;
            },
        );
        if shown.closed
            || close
            || (shown.inner.is_some()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            self.dwgstd.open = false;
            return;
        }
        self.dwgstd_send(send);
    }
}

fn field(ui: &mut egui::Ui, text: &mut String, width: f32, label: String, key: &str, tip: &str) {
    let e = crate::theme::paint::field(
        ui,
        egui::TextEdit::singleline(text).desired_width(width),
        "",
    );
    e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label.clone()));
    crate::tips::on(e, key, tip, None);
}

fn button(
    ui: &mut egui::Ui,
    text: &str,
    name: &str,
    key: &str,
    can: bool,
    why: Option<&str>,
) -> bool {
    let b = ui.add_enabled(can, egui::Button::new(text));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, name));
    crate::tips::on(b, key, text, if can { None } else { why }).clicked()
}

fn choice(
    ui: &mut egui::Ui,
    label: &str,
    id: &str,
    value: &mut String,
    items: &[String],
    key: &str,
) {
    let mut chosen = None;
    crate::featureui::combo(ui, label, id, value.clone(), |ui| {
        for it in items {
            let on = it == value;
            let r = ui.selectable_label(on, it.as_str());
            r.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    true,
                    on,
                    format!("{label} {it}"),
                )
            });
            if crate::tips::on(r, key, it, None).clicked() {
                chosen = Some(it.clone());
            }
        }
    });
    if let Some(c) = chosen {
        *value = c;
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn standard_page(
    ui: &mut egui::Ui,
    w: &mut DwgStdUi,
    doc: &Option<String>,
    send: &mut Vec<(&'static str, Value)>,
) {
    let d = w.state["drawing"].clone();
    let current = d["standard"].as_str().unwrap_or("").to_owned();
    let set = d["style_name"].as_str().unwrap_or("").to_owned();
    crate::dialogshell::section(ui, "Standard");
    ui.horizontal_wrapped(|ui| {
        for s in w.state["standards"].as_array().cloned().unwrap_or_default() {
            let name = s["name"].as_str().unwrap_or("").to_owned();
            let on = set.is_empty() && name == current;
            let r = crate::theme::paint::selectable_row(ui, on, name.as_str());
            r.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    true,
                    on,
                    format!("Standard {name}"),
                )
            });
            if crate::tips::on(r, "dwgstd:Standard", &name, None).clicked() {
                send.push((
                    "drawing.set_standard",
                    json!({"doc": doc, "standard": name}),
                ));
            }
        }
        for s in w.state["style_sets"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let name = s["name"].as_str().unwrap_or("").to_owned();
            let on = name == set;
            let r = crate::theme::paint::selectable_row(ui, on, name.as_str());
            r.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    true,
                    on,
                    format!("Style set {name}"),
                )
            });
            if crate::tips::on(r, "dwgstd:Style set", &name, None).clicked() {
                send.push((
                    "drawing.set_standard",
                    json!({"doc": doc, "standard": name}),
                ));
            }
            if crate::dialogshell::remove_button_for(
                ui,
                &format!("Delete style set {name}"),
                "dwgstd:Delete style set",
                None,
            )
            .clicked()
            {
                send.push(("drawing.style_delete", json!({"name": name})));
            }
        }
    });
    if let Some(s) = w.state["standards"].as_array().and_then(|a| {
        a.iter()
            .find(|s| s["name"].as_str() == Some(current.as_str()))
    }) {
        let angle = d["angle"].as_str().unwrap_or("");
        ui.label(
            RichText::new(format!(
                "{} ({angle} angle projection): {}",
                current,
                s["source"].as_str().unwrap_or("")
            ))
            .weak(),
        );
    }
    crate::dialogshell::section(ui, "Styles");
    let types = strings(&w.state["line_types"]);
    egui::Grid::new("drawing_standards_styles")
        .striped(true)
        .show(ui, |ui| {
            for h in ["Style", "Width", "Line type", "Text", "Arrow"] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for r in &mut w.rows {
                let name = r.name.clone();
                ui.label(&name);
                field(
                    ui,
                    &mut r.width,
                    48.0,
                    format!("{name} width"),
                    "dwgstd:Width",
                    "Width",
                );
                if r.line_type.is_empty() {
                    ui.label(RichText::new("as drawn").weak());
                } else {
                    choice(
                        ui,
                        &format!("{name} line type"),
                        &format!("dwgstd-type-{}", r.key),
                        &mut r.line_type,
                        &types,
                        "dwgstd:Line type",
                    );
                }
                field(
                    ui,
                    &mut r.height,
                    40.0,
                    format!("{name} text height"),
                    "dwgstd:Text height",
                    "Text height",
                );
                field(
                    ui,
                    &mut r.arrow,
                    40.0,
                    format!("{name} arrow length"),
                    "dwgstd:Arrow length",
                    "Arrow length",
                );
                ui.end_row();
            }
        });
    ui.horizontal_wrapped(|ui| {
        ui.label("Arrowhead");
        let arrows = strings(&w.state["arrows"]);
        choice(
            ui,
            "Arrowhead",
            "dwgstd-arrow",
            &mut w.arrow,
            &arrows,
            "dwgstd:Arrowhead",
        );
        ui.label("Opening");
        field(
            ui,
            &mut w.opening,
            40.0,
            "Arrowhead opening".into(),
            "dwgstd:Opening",
            "Opening",
        );
        ui.label("Decimal sign");
        let signs = vec![".".to_owned(), ",".to_owned()];
        choice(
            ui,
            "Decimal sign",
            "dwgstd-decimal",
            &mut w.decimal,
            &signs,
            "dwgstd:Decimal sign",
        );
    });
    crate::dialogshell::section(ui, "Save as a style set of your own");
    ui.horizontal(|ui| {
        field(
            ui,
            &mut w.set_name,
            160.0,
            "Style set name".into(),
            "dwgstd:Style set name",
            "Name",
        );
        let can = !w.set_name.trim().is_empty();
        if button(
            ui,
            "Save style set",
            "Save style set",
            "dwgstd:Save style set",
            can,
            Some("Type a name first."),
        ) {
            send.push((
                "drawing.style_save",
                json!({"doc": doc, "name": w.set_name.trim(), "overwrite": true}),
            ));
            w.set_name.clear();
        }
    });
}

/// Apply, under the page of styles (outside its scrolling, so it is always in sight).
fn apply_row(
    ui: &mut egui::Ui,
    w: &mut DwgStdUi,
    doc: &Option<String>,
    send: &mut Vec<(&'static str, Value)>,
) {
    let changed = w.rows.iter().any(StyleRow::changed) || w.dim_changed();
    if button(
        ui,
        "Apply",
        "Apply styles",
        "dwgstd:Apply",
        changed,
        Some("Nothing has been changed."),
    ) {
        match w.apply_commands(doc) {
            Ok(c) => send.extend(c),
            Err(e) => w.error = Some(e),
        }
    }
}

fn templates_page(
    ui: &mut egui::Ui,
    w: &mut DwgStdUi,
    doc: &Option<String>,
    send: &mut Vec<(&'static str, Value)>,
) {
    crate::dialogshell::section(ui, "Your templates");
    let list = w.templates["templates"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if list.is_empty() {
        ui.label(RichText::new("None yet. Save a sheet as a template below.").weak());
    }
    egui::Grid::new("drawing_standards_templates")
        .striped(true)
        .show(ui, |ui| {
            for t in &list {
                let name = t["name"].as_str().unwrap_or("").to_owned();
                ui.label(RichText::new(&name).strong());
                ui.label(format!(
                    "{} {}, {}, {} fields",
                    t["size"].as_str().unwrap_or(""),
                    t["orientation"].as_str().unwrap_or(""),
                    t["standard"].as_str().unwrap_or(""),
                    t["fields"].as_u64().unwrap_or(0)
                ));
                if button(
                    ui,
                    "Use on sheet",
                    &format!("Use template {name}"),
                    "dwgstd:Use template",
                    true,
                    None,
                ) {
                    send.push(("drawing.template_apply", json!({"doc": doc, "name": name})));
                }
                if button(
                    ui,
                    "New drawing",
                    &format!("New drawing from {name}"),
                    "dwgstd:New drawing",
                    true,
                    None,
                ) {
                    send.push(("drawing.new_from_template", json!({"template": name})));
                }
                if crate::dialogshell::remove_button_for(
                    ui,
                    &format!("Delete template {name}"),
                    "dwgstd:Delete template",
                    None,
                )
                .clicked()
                {
                    send.push(("drawing.template_delete", json!({"name": name})));
                }
                ui.end_row();
            }
        });
    crate::dialogshell::section(ui, "Save this sheet as a template");
    ui.horizontal(|ui| {
        field(
            ui,
            &mut w.template_name,
            160.0,
            "Template name".into(),
            "dwgstd:Template name",
            "Name",
        );
        let can = !w.template_name.trim().is_empty();
        if button(
            ui,
            "Save template",
            "Save template",
            "dwgstd:Save template",
            can,
            Some("Type a name first."),
        ) {
            send.push((
                "drawing.template_save",
                json!({"doc": doc, "name": w.template_name.trim(), "overwrite": true}),
            ));
            w.template_name.clear();
        }
    });
    if let Some(f) = w.templates["folder"].as_str() {
        ui.label(RichText::new(format!("Kept in {f}")).weak());
    }
}

fn block_page(
    ui: &mut egui::Ui,
    w: &mut DwgStdUi,
    doc: &Option<String>,
    send: &mut Vec<(&'static str, Value)>,
) {
    let d = w.state["drawing"].clone();
    let on_sheet = d["sheet"]["title_block"].as_str().unwrap_or("").to_owned();
    let sheet = d["sheet"]["id"].clone();
    crate::dialogshell::section(ui, "Title blocks");
    ui.horizontal_wrapped(|ui| {
        for name in d["title_blocks"]
            .as_object()
            .map(|o| o.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            let on = name == w.block;
            let text = if name == on_sheet {
                format!("{name} (on sheet)")
            } else {
                name.clone()
            };
            let r = crate::theme::paint::selectable_row(ui, on, text);
            r.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::SelectableLabel,
                    true,
                    on,
                    format!("Title block {name}"),
                )
            });
            if crate::tips::on(r, "dwgstd:Block", &name, None).clicked() {
                w.block = name.clone();
            }
        }
        let can = !w.block.is_empty() && w.block != on_sheet;
        if button(
            ui,
            "Use on sheet",
            "Use title block on sheet",
            "dwgstd:Use block",
            can,
            Some("It is on the sheet already."),
        ) {
            send.push((
                "drawing.title_block_set",
                json!({"doc": doc, "name": w.block, "use_on": sheet}),
            ));
        }
    });
    let block = d["title_blocks"][&w.block].clone();
    let values = d["values"].clone();
    if block.is_object() {
        crate::dialogshell::section(ui, "Fields");
        egui::Grid::new("drawing_standards_fields")
            .striped(true)
            .show(ui, |ui| {
                for h in ["Field", "Kind", "Text or property", "Shows now", ""] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for f in block["fields"].as_array().cloned().unwrap_or_default() {
                    let name = f["name"].as_str().unwrap_or("").to_owned();
                    let kind = f["kind"].as_str().unwrap_or("").to_owned();
                    let text = f["text"].as_str().unwrap_or("").to_owned();
                    let on = w.field.name == name;
                    let r = crate::theme::paint::selectable_row(ui, on, name.as_str());
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            true,
                            on,
                            format!("Field {name}"),
                        )
                    });
                    if crate::tips::on(r, "dwgstd:Field", &name, None).clicked() {
                        w.field = FieldDraft {
                            name: name.clone(),
                            kind: kind.clone(),
                            text: text.clone(),
                            x: num(&f["x"]),
                            y: num(&f["y"]),
                            height: num(&f["height"]),
                        };
                    }
                    ui.label(&kind);
                    ui.label(&text);
                    let shows = match kind.as_str() {
                        "property" => values[&text].as_str().unwrap_or("").to_owned(),
                        _ => text.clone(),
                    };
                    ui.label(RichText::new(shows).weak());
                    if crate::dialogshell::remove_button_for(
                        ui,
                        &format!("Remove field {name}"),
                        "dwgstd:Add field",
                        None,
                    )
                    .clicked()
                    {
                        send.push((
                            "drawing.title_block_field",
                            json!({"doc": doc, "block": w.block, "field": name, "remove": true}),
                        ));
                    }
                    ui.end_row();
                }
            });
        crate::dialogshell::section(ui, "Add or change a field");
        let f = &mut w.field;
        ui.horizontal_wrapped(|ui| {
            field(
                ui,
                &mut f.name,
                90.0,
                "Field name".into(),
                "dwgstd:Field",
                "Field",
            );
            let kinds = vec![
                "property".to_owned(),
                "static".to_owned(),
                "prompted".to_owned(),
            ];
            choice(
                ui,
                "Field kind",
                "dwgstd-field-kind",
                &mut f.kind,
                &kinds,
                "dwgstd:Field kind",
            );
            if f.kind == "property" {
                let keys = strings(&d["keys"]);
                choice(
                    ui,
                    "Field property",
                    "dwgstd-field-key",
                    &mut f.text,
                    &keys,
                    "dwgstd:Field text",
                );
            } else {
                field(
                    ui,
                    &mut f.text,
                    120.0,
                    "Field text".into(),
                    "dwgstd:Field text",
                    "Text",
                );
            }
        });
        ui.horizontal(|ui| {
            for (label, value) in [("X", &mut f.x), ("Y", &mut f.y), ("Height", &mut f.height)] {
                ui.label(label);
                field(
                    ui,
                    value,
                    40.0,
                    format!("Field {}", label.to_lowercase()),
                    "dwgstd:Field place",
                    label,
                );
            }
            let can = !f.name.trim().is_empty();
            if button(
                ui,
                "Add field",
                "Add field",
                "dwgstd:Add field",
                can,
                Some("Type a name first."),
            ) {
                let n = |t: &str| t.trim().replace(',', ".").parse::<f64>().ok();
                let mut a = json!({"doc": doc, "block": w.block, "field": f.name.trim(),
                                   "kind": f.kind, "text": f.text});
                for (k, v) in [("x", &f.x), ("y", &f.y), ("height", &f.height)] {
                    if let Some(x) = n(v) {
                        a[k] = json!(x);
                    }
                }
                send.push(("drawing.title_block_field", a));
            }
        });
    }
    crate::dialogshell::section(ui, "New title block");
    ui.horizontal_wrapped(|ui| {
        field(
            ui,
            &mut w.new_block,
            140.0,
            "New title block name".into(),
            "dwgstd:Make block",
            "Name",
        );
        let r = crate::theme::paint::checkbox(ui, &mut w.start_empty, "Start empty");
        r.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, w.start_empty, "Start empty")
        });
        crate::tips::on(r, "dwgstd:Make block", "Start empty", None);
        let can = !w.new_block.trim().is_empty();
        if button(
            ui,
            "Make block",
            "Make title block",
            "dwgstd:Make block",
            can,
            Some("Type a name first."),
        ) {
            let from = if w.start_empty {
                "empty".to_owned()
            } else {
                w.block.clone()
            };
            send.push((
                "drawing.title_block_set",
                json!({"doc": doc, "name": w.new_block.trim(), "from": from, "use_on": sheet}),
            ));
            w.block = w.new_block.trim().to_owned();
            w.new_block.clear();
        }
    });
}
