//! Rules in the window: write one, check it, run it, and answer the form it asks (sliders and
//! choices) with the part following as the answer moves. A rule is a small program kept in the
//! document; every button here is a command (`rule.add`, `rule.set`, `script.check`, `rule.run`),
//! the commands an agent gives.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Map, Value, json};

use crate::shell::Shell;

/// A rule, as `rule.list` shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleRow {
    pub id: i64,
    pub name: String,
    pub source: String,
    pub enabled: bool,
    pub on_open: bool,
    pub on_rebuild: bool,
    pub before_save: bool,
    pub button: bool,
    pub watch: Vec<String>,
    pub language: String,
    /// It runs here (a rule from the old program, written in Python, does not).
    pub runs: bool,
}

impl RuleRow {
    fn from_json(v: &Value) -> Option<RuleRow> {
        Some(RuleRow {
            id: v.get("id")?.as_i64()?,
            name: v["name"].as_str()?.to_owned(),
            source: v["source"].as_str().unwrap_or("").to_owned(),
            enabled: v["enabled"].as_bool().unwrap_or(true),
            on_open: v["on_open"].as_bool().unwrap_or(false),
            on_rebuild: v["on_rebuild"].as_bool().unwrap_or(false),
            before_save: v["before_save"].as_bool().unwrap_or(false),
            button: v["button"].as_bool().unwrap_or(false),
            watch: v["watch"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            language: v["language"].as_str().unwrap_or("rhai").to_owned(),
            runs: v["runs"].as_bool().unwrap_or(true),
        })
    }
}

/// What is being written: the rule picked, changed but not yet saved.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Draft {
    pub name: String,
    pub source: String,
    pub enabled: bool,
    pub on_open: bool,
    pub on_rebuild: bool,
    pub before_save: bool,
    pub button: bool,
    pub watch: String,
}

impl Draft {
    fn of(r: &RuleRow) -> Draft {
        Draft {
            name: r.name.clone(),
            source: r.source.clone(),
            enabled: r.enabled,
            on_open: r.on_open,
            on_rebuild: r.on_rebuild,
            before_save: r.before_save,
            button: r.button,
            watch: r.watch.join(", "),
        }
    }

    fn watch_list(&self) -> Vec<String> {
        self.watch
            .split(',')
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

/// The window of the rules of a document.
pub struct RulesUi {
    pub doc: String,
    pub rules: Vec<RuleRow>,
    pub may_run: bool,
    pub sel: Option<i64>,
    pub draft: Draft,
    /// What the last check or run said.
    pub note: String,
    pub note_is_error: bool,
    /// Asked of the session and not yet answered.
    pub waiting_run: bool,
}

/// One control of a form a rule asks.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Note(String),
    Slider {
        param: String,
        label: String,
        low: f64,
        high: f64,
        step: f64,
    },
    Number {
        param: String,
        label: String,
    },
    Choice {
        param: String,
        label: String,
        options: Vec<Value>,
    },
}

/// A form a rule asks, with the answers so far.
pub struct RuleForm {
    pub rule: String,
    pub title: String,
    pub controls: Vec<Control>,
    pub values: Map<String, Value>,
    /// The preview of the part with these answers: what was asked, and whether it is back.
    pub asked: Option<Value>,
    pub inflight: bool,
    pub token: u64,
    pub previews: u64,
    pub error: Option<String>,
}

fn form_of(rule: &str, v: &Value) -> Option<RuleForm> {
    let title = v["title"].as_str().unwrap_or(rule).to_owned();
    let mut controls = vec![];
    let mut values = Map::new();
    for c in v["controls"].as_array()? {
        let label = c["label"].as_str().unwrap_or("").to_owned();
        let param = c["param"].as_str().unwrap_or("").to_owned();
        match c["kind"].as_str()? {
            "note" => controls.push(Control::Note(label)),
            "slider" => {
                values.insert(param.clone(), c["value"].clone());
                controls.push(Control::Slider {
                    param,
                    label,
                    low: c["low"].as_f64()?,
                    high: c["high"].as_f64()?,
                    step: c["step"].as_f64().unwrap_or(0.0),
                });
            }
            "number" => {
                values.insert(param.clone(), c["value"].clone());
                controls.push(Control::Number { param, label });
            }
            "choice" => {
                values.insert(param.clone(), c["value"].clone());
                controls.push(Control::Choice {
                    param,
                    label,
                    options: c["options"].as_array().cloned().unwrap_or_default(),
                });
            }
            _ => controls.push(Control::Note(label)),
        }
    }
    Some(RuleForm {
        rule: rule.to_owned(),
        title,
        controls,
        values,
        asked: None,
        inflight: false,
        token: 0,
        previews: 0,
        error: None,
    })
}

fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

impl Shell {
    /// Open the window of the rules of the document in front.
    pub fn rules_open(&mut self) {
        let Some(id) = self
            .docs
            .get(self.active)
            .and_then(|d| d.id.clone())
            .filter(|_| self.live.is_some() && !self.home)
        else {
            self.status = "Rules: no document is open".into();
            return;
        };
        self.rules = Some(RulesUi {
            doc: id,
            rules: vec![],
            may_run: true,
            sel: None,
            draft: Draft::default(),
            note: String::new(),
            note_is_error: false,
            waiting_run: false,
        });
        self.rules_refresh();
    }

    /// Ask the session for the rules again.
    pub fn rules_refresh(&mut self) {
        if let (Some(r), Some(l)) = (&self.rules, &self.live) {
            l.command("rule.list", json!({"doc": r.doc}));
        }
    }

    /// An answer to a command of the rules window. True when it was one.
    pub fn rules_answered(&mut self, name: &str, result: &Value) -> bool {
        if self.rules.is_none() && self.rule_form.is_none() {
            return false;
        }
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        match name {
            "rule.list" => {
                let Some(w) = &mut self.rules else {
                    return false;
                };
                if ok {
                    w.rules = r["rules"]
                        .as_array()
                        .map(|l| l.iter().filter_map(RuleRow::from_json).collect())
                        .unwrap_or_default();
                    w.may_run = r["may_run"].as_bool().unwrap_or(true);
                    // the rule picked is still there, or the first
                    let keep = w.sel.filter(|id| w.rules.iter().any(|x| x.id == *id));
                    if keep.is_none() && w.sel.is_some() {
                        w.sel = None;
                    }
                    if let (Some(id), true) = (w.sel, w.draft == Draft::default())
                        && let Some(row) = w.rules.iter().find(|x| x.id == id)
                    {
                        w.draft = Draft::of(row);
                    }
                }
                true
            }
            "rule.add" | "rule.set" | "rule.remove" => {
                let Some(w) = &mut self.rules else {
                    return false;
                };
                if ok {
                    if name == "rule.add"
                        && let Some(row) = RuleRow::from_json(&r["rule"])
                    {
                        w.sel = Some(row.id);
                        w.draft = Draft::of(&row);
                    }
                    if name == "rule.remove" {
                        w.sel = None;
                        w.draft = Draft::default();
                    }
                    w.note = match name {
                        "rule.add" => "Rule made",
                        "rule.set" => "Rule saved",
                        _ => "Rule removed",
                    }
                    .into();
                    w.note_is_error = false;
                } else {
                    w.note = result["error"]["message"]
                        .as_str()
                        .unwrap_or("That did not work")
                        .into();
                    w.note_is_error = true;
                }
                self.rules_refresh();
                true
            }
            "script.check" => {
                let Some(w) = &mut self.rules else {
                    return false;
                };
                if ok && r["ok"] == json!(true) {
                    w.note = "The script is fine".into();
                    w.note_is_error = false;
                } else if ok {
                    w.note = format!(
                        "Line {}: {}",
                        r["line"].as_i64().unwrap_or(0),
                        r["message"].as_str().unwrap_or("")
                    );
                    w.note_is_error = true;
                }
                true
            }
            "rule.run" => {
                let waiting = self.rules.as_ref().is_some_and(|w| w.waiting_run);
                if !waiting && self.rule_form.is_none() {
                    return false;
                }
                if let Some(w) = &mut self.rules {
                    w.waiting_run = false;
                }
                if !ok {
                    let m = result["error"]["message"]
                        .as_str()
                        .unwrap_or("The rule did not run")
                        .to_owned();
                    if let Some(w) = &mut self.rules {
                        w.note = m;
                        w.note_is_error = true;
                    }
                    return true;
                }
                let results = r["results"].as_array().cloned().unwrap_or_default();
                let mut text = vec![];
                let mut bad = false;
                let mut asked: Option<RuleForm> = None;
                for res in &results {
                    let name = res["rule"].as_str().unwrap_or("");
                    if res["ok"] == json!(false) {
                        bad = true;
                        text.push(format!(
                            "{name} failed (line {}): {}",
                            res["line"].as_i64().unwrap_or(0),
                            res["error"].as_str().unwrap_or("")
                        ));
                    } else {
                        text.push(res["summary"].as_str().unwrap_or(name).to_owned());
                    }
                    let out = res["output"].as_str().unwrap_or("").trim();
                    if !out.is_empty() {
                        text.push(out.to_owned());
                    }
                    // a form the rule asked and nobody answered: ask the person
                    if self.rule_form.is_none()
                        && asked.is_none()
                        && let Some(f) = res["forms"].as_array().and_then(|l| l.first())
                        && res["changed"].as_array().is_none_or(Vec::is_empty)
                    {
                        asked = form_of(name, f);
                    }
                }
                if let Some(w) = &mut self.rules {
                    w.note = text.join("\n");
                    w.note_is_error = bad;
                }
                if let Some(mut f) = asked {
                    f.token = self.next_preview_token();
                    self.rule_form = Some(f);
                }
                true
            }
            _ => false,
        }
    }

    /// The window of the rules.
    pub fn rules_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.rules.take() else {
            return;
        };
        // another document came to the front
        if self.docs.get(self.active).and_then(|d| d.id.as_deref()) != Some(w.doc.as_str()) {
            return;
        }
        let mut open = true;
        let mut cmd: Option<(&'static str, Value)> = None;
        let mut run_now = false;
        self.centred_tall(egui::Window::new("Rules"))
            .open(&mut open)
            .default_width(520.0)
            .show(ctx, |ui| {
                if !w.may_run {
                    ui.colored_label(
                        crate::theme::tokens_of(ui).warning,
                        "These rules came with a file and do not run until you allow them.",
                    );
                    let key = crate::documents::TIP_KEYS[5];
                    if crate::tips::button(ui, "Allow the rules", None, key, None).clicked()
                        && let Some(l) = &self.live
                    {
                        l.allow_scripts(&w.doc, false);
                        cmd = Some(("rule.list", json!({"doc": w.doc})));
                    }
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_min_width(150.0);
                        ui.label(RichText::new("Rules").weak());
                        if w.rules.is_empty() {
                            ui.label("None yet.");
                        }
                        for r in &w.rules {
                            let on = w.sel == Some(r.id);
                            let mut t = RichText::new(r.name.clone());
                            if !r.enabled || !r.runs {
                                t = t.weak();
                            }
                            let sel = ui.selectable_label(on, t);
                            sel.widget_info(|| {
                                WidgetInfo::selected(WidgetType::SelectableLabel, true, on, r.name.clone())
                            });
                            if sel.clicked() {
                                w.sel = Some(r.id);
                                w.draft = Draft::of(r);
                            }
                        }
                        let new = ui.button("New rule");
                        new.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "New rule"));
                        if crate::tips::on(new, "rules:New rule", "New rule", None).clicked() {
                            cmd = Some((
                                "rule.add",
                                json!({"doc": w.doc, "source": "// what this rule does\nlog(\"hello\");\n"}),
                            ));
                        }
                    });
                    ui.vertical(|ui| {
                        let Some(row) = w.sel.and_then(|id| w.rules.iter().find(|x| x.id == id)).cloned() else {
                            ui.label("Pick a rule, or make a new one.");
                            return;
                        };
                        if !row.runs {
                            ui.colored_label(
                                crate::theme::tokens_of(ui).warning,
                                "Written in Python, which this program does not run. Write it again in Rhai.",
                            );
                        }
                        ui.horizontal(|ui| {
                            ui.label("Name");
                            let n = ui.add(egui::TextEdit::singleline(&mut w.draft.name).desired_width(160.0));
                            n.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Rule name"));
                        });
                        ui.horizontal_wrapped(|ui| {
                            for (flag, label) in [
                                (&mut w.draft.enabled, "Switched on"),
                                (&mut w.draft.on_open, "When the file is opened"),
                                (&mut w.draft.on_rebuild, "After every change"),
                                (&mut w.draft.before_save, "Before saving"),
                                (&mut w.draft.button, "Has a button"),
                            ] {
                                let on = *flag;
                                let c = crate::theme::paint::checkbox(ui, flag, label);
                                c.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Watches");
                            let t = ui.add(egui::TextEdit::singleline(&mut w.draft.watch).desired_width(220.0).hint_text("parameter names, with commas"));
                            t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Rule watches"));
                        });
                        let s = ui.add(
                            egui::TextEdit::multiline(&mut w.draft.source)
                                .code_editor()
                                .desired_rows(12)
                                .desired_width(f32::INFINITY),
                        );
                        s.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Rule script"));
                        ui.horizontal(|ui| {
                            let save = ui.add_enabled(w.draft != Draft::of(&row), egui::Button::new("Save"));
                            save.widget_info(|| WidgetInfo::labeled(WidgetType::Button, w.draft != Draft::of(&row), "Save the rule"));
                            if crate::tips::on(save, "rules:Save", "Save", None).clicked() {
                                cmd = Some((
                                    "rule.set",
                                    json!({"doc": w.doc, "rule": row.id, "name": w.draft.name, "source": w.draft.source,
                                           "enabled": w.draft.enabled, "on_open": w.draft.on_open,
                                           "on_rebuild": w.draft.on_rebuild, "before_save": w.draft.before_save,
                                           "button": w.draft.button, "watch": w.draft.watch_list()}),
                                ));
                            }
                            let check = ui.button("Check");
                            check.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Check the script"));
                            if crate::tips::on(check, "rules:Check", "Check", None).clicked() {
                                cmd = Some(("script.check", json!({"source": w.draft.source})));
                            }
                            let run = ui.add_enabled(w.may_run && row.runs, egui::Button::new("Run"));
                            run.widget_info(|| WidgetInfo::labeled(WidgetType::Button, w.may_run && row.runs, "Run the rule"));
                            if crate::tips::on(run, "rules:Run", "Run", None).clicked() {
                                run_now = true;
                            }
                            let rm = ui.button("Remove");
                            rm.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Remove the rule"));
                            if crate::tips::on(rm, "rules:Remove", "Remove", None).clicked() {
                                cmd = Some(("rule.remove", json!({"doc": w.doc, "rule": row.id})));
                            }
                        });
                    });
                });
                if !w.note.is_empty() {
                    let c = if w.note_is_error { crate::theme::tokens_of(ui).danger } else { ui.visuals().text_color() };
                    ui.colored_label(c, w.note.clone());
                }
                if let Some(l) = &self.live
                    && !l.rule_log.is_empty()
                {
                    ui.separator();
                    ui.label(RichText::new("What rules have said").weak());
                    for line in l.rule_log.iter().rev().take(5) {
                        ui.label(RichText::new(line.as_str()).small());
                    }
                }
            });
        if run_now && let Some(id) = w.sel {
            w.waiting_run = true;
            cmd = Some(("rule.run", json!({"doc": w.doc, "rule": id})));
        }
        if open {
            self.rules = Some(w);
        }
        if let Some((name, args)) = cmd
            && let Some(l) = &self.live
        {
            l.command(name, args);
        }
    }

    pub fn next_preview_token(&mut self) -> u64 {
        self.preview_token += 1;
        self.preview_token
    }

    /// The answers as `rule.run` takes them.
    fn form_answers(f: &RuleForm) -> Value {
        Value::Object(f.values.clone())
    }

    /// The form a rule asks, with the part following the answers.
    pub fn rule_form_ui(&mut self, ctx: &egui::Context) {
        let Some(mut f) = self.rule_form.take() else {
            return;
        };
        let a = self.active;
        let mut ok = false;
        let mut cancel = false;
        self.at_view_right(egui::Window::new(f.title.clone()))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_min_width(280.0);
                let controls = f.controls.clone();
                for c in &controls {
                    match c {
                        Control::Note(t) => {
                            ui.label(RichText::new(t.as_str()).weak());
                        }
                        Control::Slider {
                            param,
                            label,
                            low,
                            high,
                            step,
                        } => {
                            let mut v = f.values.get(param).and_then(Value::as_f64).unwrap_or(*low);
                            let mut s =
                                egui::Slider::new(&mut v, *low..=*high).text(label.as_str());
                            if *step > 0.0 {
                                s = s.step_by(*step);
                            }
                            let r = crate::theme::paint::slider(ui, s);
                            r.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Slider, true, label.clone())
                            });
                            if r.changed() {
                                f.values.insert(param.clone(), json!(v));
                            }
                        }
                        Control::Number { param, label } => {
                            let mut v = f.values.get(param).and_then(Value::as_f64).unwrap_or(0.0);
                            ui.horizontal(|ui| {
                                ui.label(label.as_str());
                                let r = ui.add(egui::DragValue::new(&mut v));
                                r.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::DragValue, true, label.clone())
                                });
                                if r.changed() {
                                    f.values.insert(param.clone(), json!(v));
                                }
                            });
                        }
                        Control::Choice {
                            param,
                            label,
                            options,
                        } => {
                            let cur = f.values.get(param).cloned().unwrap_or(Value::Null);
                            ui.horizontal(|ui| {
                                ui.label(label.as_str());
                                crate::featureui::combo(
                                    ui,
                                    label.as_str(),
                                    param.as_str(),
                                    shown(&cur),
                                    |ui| {
                                        for o in options {
                                            if ui.selectable_label(&cur == o, shown(o)).clicked() {
                                                f.values.insert(param.clone(), o.clone());
                                            }
                                        }
                                    },
                                );
                            });
                        }
                    }
                }
                if let Some(e) = &f.error {
                    ui.colored_label(crate::theme::tokens_of(ui).danger, e);
                }
                ui.horizontal(|ui| {
                    let b = ui.add_enabled(f.error.is_none(), egui::Button::new("OK"));
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, f.error.is_none(), "OK")
                    });
                    if crate::tips::on(b, "dialog:OK", "OK", f.error.as_deref()).clicked() {
                        ok = true;
                    }
                    let c = ui.button("Cancel");
                    c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Cancel"));
                    if crate::tips::on(c, "dialog:Cancel", "Cancel", None).clicked() {
                        cancel = true;
                    }
                });
            });
        // the part with the answers, tried and taken back
        let answers = Self::form_answers(&f);
        if let (Some(live), Some(doc)) = (
            self.live.as_ref(),
            self.docs.get(a).and_then(|d| d.id.clone()),
        ) && !f.inflight
            && f.asked.as_ref() != Some(&answers)
        {
            f.asked = Some(answers.clone());
            f.inflight = true;
            f.token = {
                self.preview_token += 1;
                self.preview_token
            };
            live.preview(
                f.token,
                &doc,
                "rule.run",
                json!({"doc": doc, "rule": f.rule, "answers": answers}),
            );
        }
        let rule = f.rule.clone();
        let doc = self.docs.get(a).and_then(|d| d.id.clone());
        if ok {
            if let Some(d) = self.docs.get_mut(a) {
                d.clear_preview();
            }
            self.preview_token += 1;
            if let (Some(l), Some(doc)) = (&self.live, doc) {
                l.command(
                    "rule.run",
                    json!({"doc": doc, "rule": rule, "answers": answers}),
                );
            }
            if let Some(w) = &mut self.rules {
                w.waiting_run = true;
            }
        } else if cancel {
            if let Some(d) = self.docs.get_mut(a) {
                d.clear_preview();
            }
            self.preview_token += 1;
        } else {
            self.rule_form = Some(f);
        }
    }

    /// A preview of the part with the answers has come back.
    pub fn rule_form_previewed(
        &mut self,
        p: crate::live::Previewed,
    ) -> Option<crate::live::Previewed> {
        let a = self.active;
        let Some(f) = &mut self.rule_form else {
            return Some(p);
        };
        if p.token != f.token {
            return Some(p);
        }
        f.inflight = false;
        f.previews += 1;
        // a rule that fails on the answers is a rule that ran and said no
        let refused = p.answer["result"]["results"].as_array().and_then(|l| {
            l.iter().find(|r| r["ok"] == json!(false)).map(|r| {
                r["error"]
                    .as_str()
                    .unwrap_or("The rule does not take those answers")
                    .to_owned()
            })
        });
        match p.scene.filter(|_| refused.is_none()) {
            Some(scene) => {
                f.error = None;
                if let Some(d) = self.docs.get_mut(a) {
                    d.set_preview(scene.bodies);
                }
            }
            None if refused.is_some() => {
                f.error = refused;
                if let Some(d) = self.docs.get_mut(a) {
                    d.clear_preview();
                }
            }
            None => {
                f.error = Some(
                    p.answer["error"]["message"]
                        .as_str()
                        .unwrap_or("The rule does not take those answers")
                        .to_owned(),
                );
                if let Some(d) = self.docs.get_mut(a) {
                    d.clear_preview();
                }
            }
        }
        None
    }
}
