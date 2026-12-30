//! The table of a document's parameters: name, the expression, what it comes to, and what is wrong
//! with it. A parameter is made, changed, renamed and removed here with the commands an agent uses,
//! so what the person types is checked by the same code.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::json;

use crate::shell::Shell;

/// May this be the name of a parameter: letters, digits and underscores, not starting with a digit.
pub fn valid_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|f| f.is_alphabetic() || f == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Why `name` cannot be the name of a new parameter, in words for the person (`None`: it can).
/// `have` are the names there already. An empty name has no reason yet: nothing is typed.
pub fn name_problem(name: &str, have: &[String]) -> Option<String> {
    if name.is_empty() || (valid_name(name) && !have.iter().any(|h| h == name)) {
        return None;
    }
    if name.chars().any(char::is_whitespace) {
        let mended: String = name.split_whitespace().collect::<Vec<_>>().join("_");
        return Some(format!(
            "Parameter names cannot contain spaces: use _ ({mended})."
        ));
    }
    if name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Some("A parameter name cannot start with a digit.".into());
    }
    if let Some(bad) = name.chars().find(|c| !(c.is_alphanumeric() || *c == '_')) {
        return Some(format!(
            "A parameter name can only have letters, digits and _ (not `{bad}`)."
        ));
    }
    Some(format!("There is a parameter called {name} already."))
}

/// The width of the Parameters panel under which the table puts each expression on its own line.
const NARROW_PANEL: f32 = 330.0;

/// The room the word `Expression` takes before the field on that line.
const EXPRESSION_CAPTION: f32 = 64.0;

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
        crate::theme::panel::section(ui, "Parameters");
        let params = self.docs[a].params.clone();
        let mut commit: Option<(String, String)> = None;
        let mut new_problem: Option<String> = None;
        let mut refused: Option<String> = None;
        let mut remove: Option<String> = None;
        let mut rename_to: Option<(String, String)> = None;
        let mut choose: Option<(String, usize)> = None;
        let mut unlink: Option<String> = None;
        // Name and Expression share the panel's width; Value and Unit are narrow
        let room = ui.available_width();
        let gap = ui.spacing().item_spacing.x;
        let (value_w, unit_w) = (52.0, 30.0);
        // in a panel too narrow for the four columns the expression goes on a line of its own
        // under the name, as wide as the panel, with its caption before it
        let narrow = room < NARROW_PANEL;
        let (name_w, expr_w) = if narrow {
            (
                (room - value_w - unit_w - 3.0 * gap - 16.0).max(60.0),
                (room - EXPRESSION_CAPTION - 2.0 * gap - 16.0).max(90.0),
            )
        } else {
            let text_w = (room - value_w - unit_w - 3.0 * gap - 16.0).max(170.0);
            ((text_w * 0.42).floor(), (text_w * 0.58).floor())
        };
        egui::Grid::new(if narrow {
            "parameters-narrow"
        } else {
            "parameters"
        })
            .striped(true)
            .num_columns(if narrow { 3 } else { 4 })
            .min_col_width(0.0)
            .show(ui, |ui| {
                if !params.is_empty() {
                    let heads: &[&str] = if narrow {
                        &["Name", "Value", "Unit"]
                    } else {
                        &["Name", "Expression", "Value", "Unit"]
                    };
                    for head in heads.iter().copied() {
                        crate::theme::panel::note(ui, head);
                    }
                    ui.end_row();
                }
                for p in &params {
                    let mut expr_cell = |ui: &mut egui::Ui, expr_w: f32| {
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
                            let e = ui
                                .add_enabled_ui(false, |ui| {
                                    ui.add_sized(
                                        [expr_w, ui.spacing().interact_size.y],
                                        egui::TextEdit::singleline(&mut shown),
                                    )
                                })
                                .inner;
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
                            // (a fixed size: in a grid cell the field would take the width the cell had
                            // the frame before, which was the width of its own first draw)
                            let e = ui.add_sized(
                                [expr_w, ui.spacing().interact_size.y],
                                egui::TextEdit::singleline(buf),
                            );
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
                    };
                    let value_cells = |ui: &mut egui::Ui| {
                        // what it comes to, or what is wrong
                        if p.error.is_empty() {
                            let n = trim_number(p.value);
                            let space = if p.unit.is_empty() { "" } else { " " };
                            let said = format!("= {n}{space}{}", p.unit);
                            let r = ui.label(n);
                            r.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Label, true, said.clone())
                            });
                            ui.label(p.unit.as_str());
                        } else {
                            let w =
                                ui.label(RichText::new("⚠").color(crate::theme::tokens_of(ui).warning));
                            w.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Label,
                                    true,
                                    format!("{}: {}", p.name, p.error),
                                )
                            });
                            w.on_hover_text(p.error.as_str());
                            ui.label("");
                        }
                    };
                    // the name: a menu to rename or remove it
                    if let Some((old, text)) = self.param_rename.as_mut()
                        && *old == p.name
                    {
                        let e = ui.add(egui::TextEdit::singleline(text).desired_width(name_w));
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
                        let r = ui
                            .scope(|ui| {
                                ui.set_min_width(name_w);
                                ui.set_max_width(name_w);
                                ui.add(egui::Label::new(p.name.as_str()).truncate())
                            })
                            .inner;
                        let r = ui.interact(r.rect, r.id.with("menu"), egui::Sense::click());
                        // a click puts the name into the number field being typed in
                        let r = crate::tips::on(r, "params:Name", &p.name, None);
                        if r.clicked() && !crate::exprfield::offer(ui.ctx(), &p.name) {
                            self.status = format!(
                                "Click in a number field first, then {} to put it there. Right-click to rename or remove it.",
                                p.name
                            );
                        }
                        r.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Parameter {}", p.name),
                            )
                        });
                        r.context_menu(|ui| {
                            if crate::tips::button(
                                ui,
                                "Rename parameter",
                                None,
                                "params:Rename",
                                None,
                            )
                            .clicked()
                            {
                                self.param_rename = Some((p.name.clone(), p.name.clone()));
                                ui.close();
                            }
                            if p.link.is_some()
                                && crate::tips::button(
                                    ui,
                                    "Unlink parameter",
                                    None,
                                    "params:Unlink",
                                    None,
                                )
                                .clicked()
                            {
                                unlink = Some(p.name.clone());
                                ui.close();
                            }
                            if crate::tips::button(
                                ui,
                                "Remove parameter",
                                None,
                                "params:Remove",
                                None,
                            )
                            .clicked()
                            {
                                remove = Some(p.name.clone());
                                ui.close();
                            }
                        });
                    }
                    if narrow {
                        value_cells(ui);
                        ui.end_row();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Expression").color(crate::theme::tokens_of(ui).text_muted));
                            expr_cell(ui, expr_w);
                        });
                    } else {
                        expr_cell(ui, expr_w);
                        value_cells(ui);
                    }
                    ui.end_row();
                }
            });
        // a new one, in two labelled fields as wide as the panel
        ui.add_space(crate::theme::space::SM);
        crate::theme::panel::note(ui, "New parameter");
        let wide = (ui.available_width() - 92.0).max(120.0);
        egui::Grid::new("new-parameter")
            .num_columns(2)
            .show(ui, |ui| {
                let (n, x) = &mut self.new_param;
                ui.label("Name");
                let en = ui.add(
                    egui::TextEdit::singleline(n)
                        .desired_width(wide)
                        .hint_text("for example width"),
                );
                en.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "New parameter name")
                });
                ui.end_row();
                ui.label("Expression");
                let ex = ui.add(
                    egui::TextEdit::singleline(x)
                        .desired_width(wide)
                        .hint_text("for example 40 or width / 2"),
                );
                ex.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "New parameter expression")
                });
                let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
                let problem = name_problem(n, &names);
                let can = problem.is_none() && !n.is_empty() && !x.trim().is_empty();
                let why = if can {
                    None
                } else if let Some(p) = &problem {
                    Some(p.as_str())
                } else if n.is_empty() {
                    Some("Type a name for the new parameter first.")
                } else {
                    Some("Type an expression for the new parameter first.")
                };
                // Enter in either box adds the parameter, or says why it cannot
                let entered = (en.lost_focus() || ex.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !(n.is_empty() && x.trim().is_empty());
                if entered && !can {
                    refused = why.map(str::to_owned);
                }
                let why = why.map(str::to_owned);
                ui.end_row();
                ui.label("");
                if crate::tips::button(
                    ui,
                    "Add",
                    Some("Add parameter"),
                    "params:Add",
                    why.as_deref(),
                )
                .clicked()
                    || (entered && can)
                {
                    commit = Some((n.clone(), x.clone()));
                    n.clear();
                    x.clear();
                }
                ui.end_row();
                new_problem = problem;
            });
        // what is wrong with the new name, said under the table while it is typed
        if let Some(p) = &new_problem {
            let w = ui.label(RichText::new(p).color(crate::theme::tokens_of(ui).warning));
            w.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, p.as_str()));
        }
        if let Some(r) = refused {
            self.status = r;
        }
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
        // and the variants of an assembly leave components out
        if self.docs[a].kind == crate::docs::Kind::Assembly {
            let b = ui.button("Assembly Variants...");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Assembly Variants"));
            if crate::tips::on(b, "params:Assembly Variants", "Assembly Variants", None).clicked() {
                self.run_command("Assembly Variants");
            }
        }
    }
}

/// The parameters a number field can take: name and what it comes to.
pub fn choices(params: &[sf_bridge::Param]) -> Vec<(String, String)> {
    params
        .iter()
        .filter(|p| p.error.is_empty())
        .map(|p| (p.name.clone(), trim_number(p.value)))
        .collect()
}

/// 40 not 40.000000, 0.125 not 0.12500000000000003.
pub(crate) fn trim_number(v: f64) -> String {
    let t = format!("{v:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}
