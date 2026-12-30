//! The Document Properties window (File > Document > Document Properties): every standard
//! property of the part or assembly (title, part number, description, revision, author, project,
//! vendor, material, mass, cost ...) and the ones the person adds, each with its type, value,
//! unit and expression, as `part.property_list`, `part.property_set` and `part.property_remove`
//! do for an agent (see `sf_core::properties`).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_core::properties::PropertyType;

use crate::shell::Shell;

/// The ribbon button that opens the window.
pub const BUTTON: &str = "Document Properties";

/// The tip keys of the window's controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 8] = [
    "props:Value",
    "props:Unit",
    "props:Expression",
    "props:Remove",
    "props:New name",
    "props:New type",
    "props:Add",
    "props:Apply",
];

/// One row of the window: a property as the session worked it out, and what is typed in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub kind: String,
    /// What the session shows (`0.5 kg`), or the error.
    pub shown: String,
    pub error: String,
    pub standard: bool,
    /// Set in the document (a standard one that is not set can still be filled in).
    pub set: bool,
    pub value: String,
    pub unit: String,
    pub expression: String,
    /// What came from the session, to know what changed.
    orig: (String, String, String),
}

impl Row {
    fn read(v: &Value, set: bool) -> Row {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_owned();
        let kind = s("type");
        let expression = s("expression");
        // a number is edited as the number in its unit, without the unit after it
        let value = if !expression.is_empty() {
            String::new()
        } else if kind == "number" {
            v["number"]
                .as_f64()
                .map(sf_core::properties::plain)
                .unwrap_or_default()
        } else {
            s("value")
        };
        let from_model = v["from_model"].as_bool().unwrap_or(false);
        Row {
            name: s("name"),
            shown: s("value"),
            error: s("error"),
            standard: v["standard"].as_bool().unwrap_or(false),
            set: set && !from_model,
            orig: (
                if from_model {
                    String::new()
                } else {
                    value.clone()
                },
                s("unit"),
                expression.clone(),
            ),
            value: if from_model { String::new() } else { value },
            unit: s("unit"),
            expression,
            kind,
        }
    }

    pub fn changed(&self) -> bool {
        (&self.value, &self.unit, &self.expression) != (&self.orig.0, &self.orig.1, &self.orig.2)
    }

    fn args(&self, doc: &Option<String>) -> Value {
        json!({"doc": doc, "key": self.name, "type": self.kind, "value": self.value.trim(),
               "unit": self.unit.trim(), "expression": self.expression.trim()})
    }
}

/// What the window holds.
#[derive(Debug, Default)]
pub struct PropsUi {
    pub open: bool,
    pub loaded: bool,
    pub rows: Vec<Row>,
    pub new_name: String,
    pub new_type: Option<PropertyType>,
    pub new_value: String,
    pub new_unit: String,
    pub new_expression: String,
    pub error: Option<String>,
    /// Commands sent and not answered yet.
    pub pending: usize,
    /// Close when the last answer comes back well (OK was pressed).
    pub closing: bool,
    /// How many answers have come, for tests.
    pub answers: u64,
}

impl PropsUi {
    fn read(&mut self, r: &Value) {
        let set: Vec<&str> = r["properties"]
            .as_array()
            .map(|a| a.iter().filter_map(|p| p["name"].as_str()).collect())
            .unwrap_or_default();
        self.rows = r["all"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|p| Row::read(p, set.contains(&p["name"].as_str().unwrap_or(""))))
                    .collect()
            })
            .unwrap_or_default();
        self.loaded = true;
    }

    /// The row of a property, for tests.
    pub fn row(&self, name: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.name == name)
    }
}

impl Shell {
    /// Open the window and ask for the properties of the active document.
    pub fn propsui_open(&mut self) {
        let doc = self
            .docs
            .get(self.active)
            .filter(|d| {
                !self.home
                    && d.session
                    && matches!(
                        d.kind,
                        crate::docs::Kind::Part | crate::docs::Kind::Assembly
                    )
            })
            .and_then(|d| d.id.clone());
        if doc.is_none() || self.live.is_none() {
            self.status = format!("{BUTTON}: open a part or an assembly first.");
            return;
        }
        self.props_ui = PropsUi {
            open: true,
            new_type: Some(PropertyType::Text),
            ..PropsUi::default()
        };
        if let Some(l) = &self.live {
            l.command("part.property_list", json!({"doc": doc}));
        }
    }

    /// The ribbon button. True when it was this one.
    pub fn propsui_button(&mut self, name: &str) -> bool {
        if name != BUTTON {
            return false;
        }
        self.propsui_open();
        true
    }

    /// An answer to a property command (the Properties... window reads the same answers).
    pub fn propsui_answered(&mut self, name: &str, result: &Value) {
        if !matches!(
            name,
            "part.property_list" | "part.property_set" | "part.property_remove"
        ) || !self.props_ui.open
        {
            return;
        }
        let w = &mut self.props_ui;
        w.answers += 1;
        w.pending = w.pending.saturating_sub(1);
        if result["ok"] == json!(true) {
            if w.pending == 0 {
                w.read(&result["result"]);
                if w.closing && w.error.is_none() {
                    w.open = false;
                }
            }
            if name == "part.property_set" {
                self.status = "Property set".into();
            }
        } else {
            let e = &result["error"];
            let mut t = e["message"]
                .as_str()
                .unwrap_or("The property could not be set.")
                .to_owned();
            if let Some(h) = e["hint"].as_str() {
                t.push(' ');
                t.push_str(h);
            }
            w.error = Some(t);
            w.closing = false;
        }
    }

    /// The window, when it is open.
    pub fn propsui_ui(&mut self, ctx: &egui::Context) {
        if !self.props_ui.open {
            return;
        }
        let doc = self.docs.get(self.active).and_then(|d| d.id.clone());
        // never wider than the room the window is kept in: the names at the left and OK at the
        // right stay in sight, and a table that needs more scrolls sideways
        let room = (self.dialog_room().0.width() - 48.0).max(300.0);
        // and the table gives way in a low view, so that the buttons under it are inside it
        let table_high = (self.dialog_room().0.height() - AROUND_TABLE).clamp(100.0, 420.0);
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let mut cancel = false;
        let mut ok = false;
        let head = crate::dialogshell::Head::new(BUTTON)
            .purpose(crate::dialogshell::purpose_of(BUTTON))
            .closable();
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new("document_properties"),
            self.centred(egui::Window::new(BUTTON)).resizable(true),
            &head,
            |ui| {
                ui.set_max_width(room);
                let w = &mut self.props_ui;
                if !w.loaded {
                    ui.label("Reading the properties...");
                    return;
                }
                ui.label(
                    RichText::new(
                        "Type a value, or an expression: numbers can use parameters, other \
                         properties and Mass, Volume, Area; text can use {Name}.",
                    )
                    .weak(),
                );
                let danger = crate::theme::tokens_of(ui).danger;
                egui::ScrollArea::both()
                    .max_height(table_high)
                    .min_scrolled_height(table_high.min(120.0))
                    .show(ui, |ui| {
                        egui::Grid::new("document_properties_grid")
                            .striped(true)
                            .show(ui, |ui| {
                                for h in [
                                    "Property",
                                    "Type",
                                    "Value",
                                    "Unit",
                                    "Expression",
                                    "Shows",
                                    "",
                                ] {
                                    ui.label(RichText::new(h).strong());
                                }
                                ui.end_row();
                                for row in &mut w.rows {
                                    row_ui(ui, row, danger, &doc, &mut send);
                                }
                            });
                    });
                crate::dialogshell::section(ui, "New property");
                new_row(ui, w, &doc, &mut send);
                if let Some(e) = &w.error {
                    ui.colored_label(danger, e.as_str());
                }
                ui.horizontal(|ui| {
                    let changed = w.rows.iter().any(Row::changed);
                    let b = ui.add_enabled(changed, egui::Button::new("Apply"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, changed, "Apply"));
                    let why = (!changed).then_some("Nothing has been changed.");
                    if crate::tips::on(b, "props:Apply", "Apply", why).clicked() {
                        for r in w.rows.iter().filter(|r| r.changed()) {
                            send.push(("part.property_set", r.args(&doc)));
                        }
                    }
                });
                let busy = (w.pending > 0).then_some("The properties are being saved.");
                let answer = crate::dialogshell::ok_cancel(ui, busy.is_none(), busy);
                ok = answer.ok;
                cancel |= answer.cancel;
            },
        );
        let w = &mut self.props_ui;
        if ok {
            for r in w.rows.iter().filter(|r| r.changed()) {
                send.push(("part.property_set", r.args(&doc)));
            }
            if send.is_empty() {
                w.open = false;
            } else {
                w.closing = true;
            }
        }
        if shown.closed
            || cancel
            || (shown.inner.is_some()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            w.open = false;
            return;
        }
        if !send.is_empty() {
            w.error = None;
            w.pending += send.len();
        }
        if let Some(l) = &self.live {
            for (name, args) in send {
                l.command(name, args);
            }
        }
    }
}

fn field(ui: &mut egui::Ui, text: &mut String, width: f32, label: String, key: &str, tip: &str) {
    // (a grid's cell starts 40 points wide and a field takes only what the cell has: the width is
    // asked for as the least too)
    let e = ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .min_size(egui::vec2(width, 0.0)),
    );
    e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label.clone()));
    crate::tips::on(e, key, tip, None);
}

/// What stands over and under the table: the title with its purpose, the hint (two lines in a
/// narrow view), the row for a new property, an error, Apply and the footer.
const AROUND_TABLE: f32 = 300.0;

/// The widest the *Shows* column gets: a longer text goes on over more lines.
const SHOWS_WIDTH: f32 = 240.0;

/// A cell of the *Shows* column. A grid gives a label all the width it asks for, so a long
/// description made the window wider than the view.
fn shows(ui: &mut egui::Ui, text: RichText) -> egui::Response {
    ui.vertical(|ui| {
        ui.set_max_width(SHOWS_WIDTH);
        ui.add(egui::Label::new(text).wrap())
    })
    .inner
}

fn row_ui(
    ui: &mut egui::Ui,
    row: &mut Row,
    danger: egui::Color32,
    doc: &Option<String>,
    send: &mut Vec<(&'static str, Value)>,
) {
    let name = row.name.clone();
    if row.standard {
        ui.label(RichText::new(&name).strong());
    } else {
        ui.label(&name);
    }
    ui.label(PropertyType::parse(&row.kind).map_or(row.kind.as_str(), |t| t.label()));
    field(
        ui,
        &mut row.value,
        120.0,
        format!("{name} value"),
        "props:Value",
        "Value",
    );
    if row.kind == "number" {
        field(
            ui,
            &mut row.unit,
            50.0,
            format!("{name} unit"),
            "props:Unit",
            "Unit",
        );
    } else {
        ui.label("");
    }
    if row.kind == "date" {
        ui.label("");
    } else {
        field(
            ui,
            &mut row.expression,
            160.0,
            format!("{name} expression"),
            "props:Expression",
            "Expression",
        );
    }
    if row.error.is_empty() {
        let l = shows(ui, RichText::new(&row.shown));
        l.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Label,
                true,
                format!("{name} shows {}", row.shown),
            )
        });
    } else {
        shows(ui, RichText::new(&row.error).color(danger));
    }
    if row.set {
        let why = None;
        if crate::dialogshell::remove_button_for(ui, &format!("Remove {name}"), "props:Remove", why)
            .clicked()
        {
            send.push(("part.property_remove", json!({"doc": doc, "key": name})));
        }
    } else {
        ui.label("");
    }
    ui.end_row();
}

fn new_row(
    ui: &mut egui::Ui,
    w: &mut PropsUi,
    doc: &Option<String>,
    send: &mut Vec<(&'static str, Value)>,
) {
    ui.horizontal(|ui| {
        field(ui, &mut w.new_name, 110.0, "New property name".into(), "props:New name", "Name");
        let kind = w.new_type.unwrap_or(PropertyType::Text);
        let mut chosen = None;
        crate::featureui::combo(
            ui,
            "New property type",
            "new_property_type",
            kind.label().to_owned(),
            |ui| {
                for t in PropertyType::ALL {
                    let r = ui.selectable_label(t == kind, t.label());
                    r.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::SelectableLabel,
                            true,
                            t == kind,
                            format!("Type {}", t.label()),
                        )
                    });
                    if crate::tips::on(r, "props:New type", "Type", None).clicked() {
                        chosen = Some(t);
                    }
                }
            },
        );
        if let Some(t) = chosen {
            w.new_type = Some(t);
        }
        field(ui, &mut w.new_value, 90.0, "New property value".into(), "props:Value", "Value");
        if kind == PropertyType::Number {
            field(ui, &mut w.new_unit, 40.0, "New property unit".into(), "props:Unit", "Unit");
        }
        if kind != PropertyType::Date {
            field(
                ui,
                &mut w.new_expression,
                120.0,
                "New property expression".into(),
                "props:Expression",
                "Expression",
            );
        }
        let can = !w.new_name.trim().is_empty();
        let b = ui.add_enabled(can, egui::Button::new("Add"));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add property"));
        let why = (!can).then_some("Type a name first.");
        if crate::tips::on(b, "props:Add", "Add", why).clicked() {
            send.push((
                "part.property_set",
                json!({"doc": doc, "key": w.new_name.trim(), "type": kind.key(),
                       "value": w.new_value.trim(),
                       "unit": if kind == PropertyType::Number { w.new_unit.trim() } else { "" },
                       "expression": if kind == PropertyType::Date { "" } else { w.new_expression.trim() }}),
            ));
            w.new_name.clear();
            w.new_value.clear();
            w.new_unit.clear();
            w.new_expression.clear();
        }
    });
}
