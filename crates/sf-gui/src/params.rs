//! The table of a document's parameters: name, the expression, what it comes to, and what is wrong
//! with it. A parameter is made, changed, renamed and removed here with the commands an agent uses,
//! so what the person types is checked by the same code.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::json;

use crate::shell::Shell;

/// May this be the name of a parameter: letters, digits and underscores, not starting with a digit.
pub fn valid_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|f| f.is_alphabetic() || f == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

impl Shell {
    fn param_command(&mut self, name: &str, args: serde_json::Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
        }
    }

    /// The parameters of the document in front, as a table to edit.
    pub fn parameters_ui(&mut self, ui: &mut egui::Ui, a: usize) {
        let Some(doc_id) = self.docs[a].id.clone() else {
            return;
        };
        ui.add_space(8.0);
        ui.label(RichText::new("Parameters").strong());
        let params = self.docs[a].params.clone();
        let mut commit: Option<(String, String)> = None;
        let mut remove: Option<String> = None;
        let mut rename_to: Option<(String, String)> = None;
        let mut choose: Option<(String, usize)> = None;
        let mut unlink: Option<String> = None;
        egui::Grid::new("parameters")
            .striped(true)
            .num_columns(3)
            .show(ui, |ui| {
                for p in &params {
                    // the name: a menu to rename or remove it
                    if let Some((old, text)) = self.param_rename.as_mut()
                        && *old == p.name
                    {
                        let e = ui.add(egui::TextEdit::singleline(text).desired_width(90.0));
                        e.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "New parameter name")
                        });
                        if !e.has_focus() && !e.lost_focus() {
                            e.request_focus();
                        }
                        if e.lost_focus() {
                            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                rename_to = Some((old.clone(), text.clone()));
                            }
                            self.param_rename = None;
                        }
                    } else {
                        let r = ui.label(RichText::new(p.name.as_str()).weak());
                        let r = ui.interact(r.rect, r.id.with("menu"), egui::Sense::click());
                        r.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Parameter {}", p.name),
                            )
                        });
                        r.context_menu(|ui| {
                            if ui.button("Rename parameter").clicked() {
                                self.param_rename = Some((p.name.clone(), p.name.clone()));
                                ui.close();
                            }
                            if p.link.is_some() && ui.button("Unlink parameter").clicked() {
                                unlink = Some(p.name.clone());
                                ui.close();
                            }
                            if ui.button("Remove parameter").clicked() {
                                remove = Some(p.name.clone());
                                ui.close();
                            }
                        });
                    }
                    // the expression: a list to choose from, the file's, or text to edit
                    if !p.values.is_empty() {
                        let shown = p
                            .values
                            .get(p.selected)
                            .cloned()
                            .unwrap_or_else(|| p.expression.clone());
                        crate::featureui::combo(
                            ui,
                            &format!("{} value", p.name),
                            format!("{doc_id}|{}|values", p.name),
                            shown,
                            |ui| {
                                for (i, v) in p.values.iter().enumerate() {
                                    if ui.selectable_label(i == p.selected, v).clicked() {
                                        choose = Some((p.name.clone(), i));
                                    }
                                }
                            },
                        );
                    } else if let Some((file, name)) = &p.link {
                        let mut shown = p.expression.clone();
                        let e = ui.add_enabled(
                            false,
                            egui::TextEdit::singleline(&mut shown).desired_width(110.0),
                        );
                        e.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::TextEdit,
                                false,
                                format!("{} expression (linked)", p.name),
                            )
                        });
                        e.on_disabled_hover_text(format!("Read from {name} in {file}"));
                    } else {
                        let key = format!("{doc_id}|{}", p.name);
                        let buf = self
                            .param_buf
                            .entry(key.clone())
                            .or_insert_with(|| p.expression.clone());
                        let e = ui.add(egui::TextEdit::singleline(buf).desired_width(110.0));
                        e.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::TextEdit,
                                true,
                                format!("{} expression", p.name),
                            )
                        });
                        if e.lost_focus() {
                            if *buf != p.expression
                                && ui.input(|i| {
                                    i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Tab)
                                })
                            {
                                commit = Some((p.name.clone(), buf.clone()));
                            } else {
                                self.param_buf.remove(&key);
                            }
                        } else if !e.has_focus() && *buf != p.expression {
                            // changed from elsewhere (an agent, a rule, undo): show what it is now
                            self.param_buf.remove(&key);
                        }
                    }
                    // what it comes to, or what is wrong
                    if p.error.is_empty() {
                        let unit = if p.unit.is_empty() {
                            String::new()
                        } else {
                            format!(" {}", p.unit)
                        };
                        ui.label(format!("= {}{}", trim_number(p.value), unit));
                    } else {
                        let w = ui.label(RichText::new("⚠").color(Color32::from_rgb(235, 140, 60)));
                        w.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Label,
                                true,
                                format!("{}: {}", p.name, p.error),
                            )
                        });
                        w.on_hover_text(p.error.as_str());
                    }
                    ui.end_row();
                }
                // a new one
                let (n, x) = &mut self.new_param;
                let en = ui.add(
                    egui::TextEdit::singleline(n)
                        .desired_width(90.0)
                        .hint_text("name"),
                );
                en.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "New parameter name")
                });
                let ex = ui.add(
                    egui::TextEdit::singleline(x)
                        .desired_width(110.0)
                        .hint_text("expression"),
                );
                ex.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "New parameter expression")
                });
                let can =
                    valid_name(n) && !x.trim().is_empty() && !params.iter().any(|p| p.name == *n);
                let add = ui.add_enabled(can, egui::Button::new("Add"));
                add.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add parameter"));
                if add.clicked() {
                    commit = Some((n.clone(), x.clone()));
                    n.clear();
                    x.clear();
                }
                ui.end_row();
            });
        if let Some((name, expr)) = commit {
            self.param_buf.remove(&format!("{doc_id}|{name}"));
            self.param_command(
                "param.set",
                json!({"doc": doc_id, "name": name, "expression": expr}),
            );
            self.status = format!("{name}...");
        }
        if let Some((name, index)) = choose {
            self.param_command(
                "param.select",
                json!({"doc": doc_id, "name": name, "index": index}),
            );
            self.status = "Choosing...".into();
        }
        if let Some(name) = unlink {
            self.param_command("param.unlink", json!({"doc": doc_id, "name": name}));
            self.status = "Unlinking...".into();
        }
        if let Some(name) = remove {
            self.param_command("param.remove", json!({"doc": doc_id, "name": name}));
            self.status = "Removing...".into();
        }
        if let Some((old, new)) = rename_to {
            self.param_command(
                "param.rename",
                json!({"doc": doc_id, "name": old, "new_name": new}),
            );
            self.status = "Renaming...".into();
        }
        // parameters with several values, and parameters that come from a file
        let linked = params.iter().any(|p| p.link.is_some());
        ui.horizontal_wrapped(|ui| {
            for (label, key, kind) in [
                (
                    "Multi-value...",
                    "params:Multi-value",
                    Some(crate::paramwin::Kind::Multi),
                ),
                ("Link...", "params:Link", Some(crate::paramwin::Kind::Link)),
                (
                    "Import CSV...",
                    "params:Import CSV",
                    Some(crate::paramwin::Kind::Csv),
                ),
                ("Refresh links", "params:Refresh links", None),
                (
                    "Properties...",
                    "params:Properties",
                    Some(crate::paramwin::Kind::Properties),
                ),
            ] {
                let can = kind.is_some() || linked;
                let b = ui.add_enabled(can, egui::Button::new(label));
                let name = label.trim_end_matches("...");
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, name));
                let why = (!can).then_some("No parameter is read from a file.");
                if crate::tips::on(b, key, name, why).clicked() {
                    match kind {
                        Some(k) => self.paramwin_open(k),
                        None => {
                            self.param_command("param.refresh_links", json!({"doc": doc_id}));
                            self.status = "Reading the linked files...".into();
                        }
                    }
                }
            }
        });
        // the table of variants of a part (F13.7) is made from its parameters
        if self.docs[a].kind == crate::docs::Kind::Part {
            let b = ui.button("Part Family...");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Part Family"));
            if crate::tips::on(b, "params:Part Family", "Part Family", None).clicked() {
                self.run_command("Part Family");
            }
        }
    }
}

/// 40 not 40.000000, 0.125 not 0.12500000000000003.
pub(crate) fn trim_number(v: f64) -> String {
    let t = format!("{v:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}
