//! The small windows of the Parameters section: a parameter with several values (Multi-value...),
//! parameters read from a shared parameter file (Link...) or from a spreadsheet saved as CSV
//! (Import CSV...), reading those files again (Refresh links), and the custom properties of the
//! document. Each does what the commands `param.set_values`, `param.link`, `param.import_csv`,
//! `param.refresh_links` and `part.property_set` do for an agent.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// Which window is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Multi,
    Link,
    Csv,
    Properties,
}

/// The tip keys of the crosses that take a value or a property out (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 2] = ["paramwin:Remove value", "paramwin:Remove property"];

impl Kind {
    /// The tip key of the button that opens the window (its short tip is the window's purpose).
    pub fn tip_key(self) -> &'static str {
        match self {
            Kind::Multi => "params:Multi-value",
            Kind::Link => "params:Link",
            Kind::Csv => "params:Import CSV",
            Kind::Properties => "params:Properties",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Multi => "Multi-value parameter",
            Kind::Link => "Link parameters",
            Kind::Csv => "Import CSV",
            Kind::Properties => "Document properties",
        }
    }
}

/// What is typed in the windows.
#[derive(Debug, Default)]
pub struct ParamWin {
    pub kind: Option<Kind>,
    pub name: String,
    pub values: Vec<String>,
    pub selected: usize,
    pub path: String,
    pub names: String,
    pub key: String,
    pub value: String,
    /// The properties of the document, as `part.property_list` gave them: (key, value).
    pub properties: Vec<(String, String)>,
    pub error: Option<String>,
    /// A command is out and the window closes when it comes back well.
    pub pending: bool,
    /// How many answers have come, for tests.
    pub answers: u64,
}

impl Shell {
    pub fn paramwin_open(&mut self, kind: Kind) {
        let w = &mut self.param_win;
        w.kind = Some(kind);
        w.error = None;
        w.pending = false;
        match kind {
            Kind::Multi => {
                w.name.clear();
                w.values = vec![String::new(), String::new()];
                w.selected = 0;
            }
            Kind::Link | Kind::Csv => {
                w.path.clear();
                w.names.clear();
            }
            Kind::Properties => {
                w.key.clear();
                w.value.clear();
                if let (Some(l), Some(id)) = (
                    &self.live,
                    self.docs.get(self.active).and_then(|d| d.id.clone()),
                ) {
                    l.command("part.property_list", json!({"doc": id}));
                }
            }
        }
    }

    /// The session's answers to the commands of these windows. `true`: nothing more to do.
    pub fn paramwin_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        let w = &mut self.param_win;
        match name {
            "param.set_values"
            | "param.link"
            | "param.import_csv"
            | "param.refresh_links"
            | "param.select"
            | "param.unlink" => {
                w.answers += 1;
                if ok {
                    if w.pending {
                        w.kind = None;
                    }
                    w.error = None;
                    // the warnings of the command are worth reading: they say what is wrong
                    let notes: Vec<String> = result["warnings"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(n) = notes.first() {
                        self.status = n.clone();
                    }
                } else {
                    w.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The command did not work.")
                            .to_owned(),
                    );
                    if !w.pending {
                        self.status = w.error.clone().unwrap_or_default();
                    }
                }
                w.pending = false;
                true
            }
            "part.property_list" | "part.property_set" | "part.property_remove" => {
                w.answers += 1;
                if ok {
                    w.properties = result["result"]["properties"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|p| {
                                    (
                                        p["key"].as_str().unwrap_or("").to_owned(),
                                        p["value"].as_str().unwrap_or("").to_owned(),
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    w.error = None;
                } else {
                    w.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The property could not be set.")
                            .to_owned(),
                    );
                }
                true
            }
            _ => false,
        }
    }

    /// The window that is open.
    pub fn paramwin_ui(&mut self, ctx: &egui::Context) {
        let Some(kind) = self.param_win.kind else {
            return;
        };
        let doc_id = self.docs.get(self.active).and_then(|d| d.id.clone());
        let mut ok = false;
        let mut cancel = false;
        let mut remove_key: Option<String> = None;
        let head = crate::dialogshell::Head::new(kind.title())
            .purpose(crate::dialogshell::purpose_of(kind.tip_key()))
            .closable();
        let shown = crate::dialogshell::show(
            ctx,
            egui::Id::new(("param_win", kind.title())),
            self.centred(egui::Window::new(kind.title()))
                .resizable(false),
            &head,
            |ui| {
                ui.set_min_width(360.0);
                let w = &mut self.param_win;
                match kind {
                    Kind::Multi => {
                        text_row(ui, "Parameter name", &mut w.name, "paramwin:Name");
                        ui.label(RichText::new("Values (numbers or expressions)").weak());
                        let mut gone: Option<usize> = None;
                        for (i, v) in w.values.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                let label = format!("Value {}", i + 1);
                                let e = ui.add(egui::TextEdit::singleline(v).desired_width(180.0));
                                e.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::TextEdit, true, label.clone())
                                });
                                crate::tips::on(e, "paramwin:Value", &label, None);
                                let name = format!("Remove value {}", i + 1);
                                if crate::dialogshell::remove_button_for(
                                    ui,
                                    &name,
                                    TIP_KEYS[0],
                                    None,
                                )
                                .clicked()
                                {
                                    gone = Some(i);
                                }
                            });
                        }
                        if let Some(i) = gone {
                            w.values.remove(i);
                            w.selected = w.selected.min(w.values.len().saturating_sub(1));
                        }
                        let add = ui.button("Add value");
                        add.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Button, true, "Add value")
                        });
                        if crate::tips::on(add, "paramwin:Add value", "Add value", None).clicked() {
                            w.values.push(String::new());
                        }
                        ui.horizontal(|ui| {
                            ui.label("Value in use");
                            let cur = format!("Value {}", w.selected + 1);
                            let n = w.values.len();
                            let sel = &mut w.selected;
                            crate::featureui::combo(
                                ui,
                                "Value in use",
                                "paramwin_selected",
                                cur,
                                |ui| {
                                    for i in 0..n {
                                        if ui
                                            .selectable_label(*sel == i, format!("Value {}", i + 1))
                                            .clicked()
                                        {
                                            *sel = i;
                                        }
                                    }
                                },
                            );
                        });
                    }
                    Kind::Link => {
                        text_row(ui, "Parameter file", &mut w.path, "paramwin:File");
                        text_row(
                            ui,
                            "Only these (empty: all)",
                            &mut w.names,
                            "paramwin:Names",
                        );
                    }
                    Kind::Csv => {
                        ui.label(
                            RichText::new(
                                "A spreadsheet saved as CSV: name, value, unit, comment.",
                            )
                            .weak(),
                        );
                        text_row(ui, "CSV file", &mut w.path, "paramwin:CSV file");
                        text_row(
                            ui,
                            "Only these (empty: all)",
                            &mut w.names,
                            "paramwin:Names",
                        );
                    }
                    Kind::Properties => {
                        egui::Grid::new("doc_properties")
                            .num_columns(3)
                            .show(ui, |ui| {
                                for (k, v) in &w.properties {
                                    ui.label(RichText::new(k.as_str()).weak());
                                    ui.label(v.as_str());
                                    let name = format!("Remove property {k}");
                                    if crate::dialogshell::remove_button_for(
                                        ui,
                                        &name,
                                        TIP_KEYS[1],
                                        None,
                                    )
                                    .clicked()
                                    {
                                        remove_key = Some(k.clone());
                                    }
                                    ui.end_row();
                                }
                            });
                        text_row(ui, "Property name", &mut w.key, "paramwin:Property name");
                        text_row(
                            ui,
                            "Property value",
                            &mut w.value,
                            "paramwin:Property value",
                        );
                    }
                }
                if let Some(e) = &w.error {
                    ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                }
                // the primary (OK, or Set for a property) at the right, then Cancel or Close
                crate::dialogshell::footer(ui, Some(crate::dialogshell::ESC_HINT), |ui| {
                    let ok_label = if kind == Kind::Properties {
                        "Set"
                    } else {
                        "OK"
                    };
                    let b = crate::dialogshell::primary_button(ui, ok_label, true);
                    if crate::tips::on(b, &format!("paramwin:{ok_label}"), ok_label, None).clicked()
                    {
                        ok = true;
                    }
                    let close = if kind == Kind::Properties {
                        "Close"
                    } else {
                        "Cancel"
                    };
                    let b = crate::dialogshell::secondary_button(ui, close, true);
                    if crate::tips::on(b, &format!("paramwin:{close}"), close, None).clicked() {
                        cancel = true;
                    }
                });
            },
        );
        if shown.closed
            || (shown.inner.is_some()
                && !ok
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            cancel = true;
        }
        let w = &mut self.param_win;
        if cancel {
            w.kind = None;
            return;
        }
        let names = |t: &str| -> Vec<String> {
            t.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let (command, args) = match kind {
            _ if !ok && remove_key.is_none() => return,
            Kind::Multi => {
                let values: Vec<Value> = w
                    .values
                    .iter()
                    .map(|v| {
                        let t = v.trim();
                        match t.parse::<f64>() {
                            Ok(n) if n.fract() == 0.0 && n.abs() < 1e15 => json!(n as i64),
                            Ok(n) => json!(n),
                            Err(_) => json!(t),
                        }
                    })
                    .collect();
                (
                    "param.set_values",
                    json!({"doc": doc_id, "name": w.name.trim(), "values": values,
                           "selected": w.selected}),
                )
            }
            Kind::Link | Kind::Csv => {
                let mut a = json!({"doc": doc_id, "path": w.path.trim()});
                let n = names(&w.names);
                if !n.is_empty() {
                    a["names"] = json!(n);
                }
                (
                    if kind == Kind::Link {
                        "param.link"
                    } else {
                        "param.import_csv"
                    },
                    a,
                )
            }
            Kind::Properties => match remove_key {
                Some(k) => ("part.property_remove", json!({"doc": doc_id, "key": k})),
                None => (
                    "part.property_set",
                    json!({"doc": doc_id, "key": w.key.trim(), "value": w.value}),
                ),
            },
        };
        w.pending = kind != Kind::Properties;
        if let Some(l) = &self.live {
            l.command(command, args);
        }
    }
}

fn text_row(ui: &mut egui::Ui, label: &str, text: &mut String, tip: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        let e = ui.add(egui::TextEdit::singleline(text).desired_width(200.0));
        e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
        crate::tips::on(e, tip, label, None);
    });
}
