//! The window of scripts: what may run, what is waiting to be written again in Rhai, and the
//! language itself. All of it is read from the session (`script.status`, `script.legacy`,
//! `script.help`), as an agent reads it.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// What the session said about scripts.
#[derive(Default)]
pub struct ScriptsUi {
    pub doc: String,
    pub status: Option<Value>,
    pub legacy: Option<Value>,
    pub help: Option<String>,
    pub porting: Option<String>,
    pub topic_porting: bool,
}

impl Shell {
    pub fn scripts_open(&mut self) {
        let Some(id) = self
            .docs
            .get(self.active)
            .and_then(|d| d.id.clone())
            .filter(|_| self.live.is_some() && !self.home)
        else {
            self.status = "Scripts: no document is open".into();
            return;
        };
        if let Some(l) = &self.live {
            l.command("script.status", json!({"doc": id}));
            l.command("script.legacy", json!({"doc": id}));
            l.command("script.help", json!({}));
            l.command("script.help", json!({"topic": "porting"}));
        }
        self.scripts = Some(ScriptsUi {
            doc: id,
            ..ScriptsUi::default()
        });
    }

    /// An answer to one of the commands above. True when it was one.
    pub fn scripts_answered(&mut self, name: &str, result: &Value) -> bool {
        let Some(w) = &mut self.scripts else {
            return false;
        };
        if result["ok"] != json!(true) {
            return false;
        }
        let r = &result["result"];
        match name {
            "script.status" => w.status = Some(r.clone()),
            "script.legacy" => w.legacy = Some(r.clone()),
            "script.help" => {
                let text = r["text"].as_str().map(str::to_owned);
                if r["topic"] == "porting" {
                    w.porting = text;
                } else {
                    w.help = text;
                }
            }
            _ => return false,
        }
        true
    }

    pub fn scripts_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.scripts.take() else {
            return;
        };
        let mut open = true;
        let mut allow: Option<bool> = None;
        self.centred_tall(egui::Window::new("Scripts"))
            .open(&mut open)
            .default_width(560.0)
            .default_height(480.0)
            .show(ctx, |ui| {
                if let Some(st) = &w.status
                    && let Some(d) = st["documents"].as_array().and_then(|l| l.iter().find(|d| d["doc"] == w.doc.as_str()))
                {
                    let may = d["may_run"].as_bool().unwrap_or(true);
                    let text = format!(
                        "This document has {} rule(s) and {} script feature(s). {}",
                        d["rules"].as_u64().unwrap_or(0),
                        d["code_features"].as_u64().unwrap_or(0),
                        if may { "Its scripts may run." } else { "Its scripts do not run until you allow them." }
                    );
                    ui.colored_label(if may { ui.visuals().text_color() } else { Color32::from_rgb(220, 140, 40) }, text);
                    if !may {
                        ui.horizontal(|ui| {
                            let a = ui.button("Allow in this document");
                            a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Allow scripts in this document"));
                            if a.clicked() {
                                allow = Some(false);
                            }
                            let b = ui.button("Allow in this folder");
                            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Allow scripts in this folder"));
                            if b.clicked() {
                                allow = Some(true);
                            }
                        });
                    }
                    let lim = &st["limits"]["rules"];
                    ui.label(
                        RichText::new(format!(
                            "A rule may take {} seconds and {} steps.",
                            lim["seconds"].as_u64().unwrap_or(0),
                            lim["operations"].as_u64().unwrap_or(0)
                        ))
                        .weak(),
                    );
                }
                if let Some(l) = &w.legacy {
                    let py = l["python_rules"].as_array().map_or(0, Vec::len) + l["python_code_features"].as_array().map_or(0, Vec::len);
                    if py > 0 {
                        ui.colored_label(
                            Color32::from_rgb(220, 140, 40),
                            format!("{py} script(s) from the old program are in Python and do not run. Write them again in Rhai:"),
                        );
                        for item in l["python_rules"].as_array().into_iter().flatten().chain(l["python_code_features"].as_array().into_iter().flatten()) {
                            ui.label(RichText::new(format!("• {}", item["name"].as_str().unwrap_or("?"))).strong());
                            ui.label(RichText::new(item["source"].as_str().unwrap_or("")).monospace().small());
                        }
                    } else {
                        ui.label(RichText::new("Nothing waits to be written again.").weak());
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut w.topic_porting, false, "The language");
                    ui.selectable_value(&mut w.topic_porting, true, "From Python to Rhai");
                });
                let text = if w.topic_porting { &w.porting } else { &w.help };
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    match text {
                        Some(t) => ui.label(RichText::new(t.as_str()).monospace().small()),
                        None => ui.label("Reading..."),
                    };
                });
            });
        if let Some(folder) = allow
            && let Some(l) = &self.live
        {
            l.allow_scripts(&w.doc, folder);
            l.command("script.status", json!({"doc": w.doc}));
        }
        if open {
            self.scripts = Some(w);
        }
    }
}
