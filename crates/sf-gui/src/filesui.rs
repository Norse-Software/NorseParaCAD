//! Files among files, and the work that is done again: the windows References, Pack and Go,
//! Document History (state, read-only, the log of changes, revisions) and Macros. Every control
//! gives one command (`document.references`, `document.pack`, `document.replace_reference`,
//! `document.update_references`, `document.revision_*`, `document.set_state`, `macro.*` …), as
//! an agent does; the windows only show what the session answers.

use std::collections::HashMap;

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The ribbon buttons these windows belong to.
pub fn is_label(label: &str) -> bool {
    matches!(
        label,
        "Save a Copy"
            | "Pack and Go"
            | "References"
            | "Document History"
            | "Record Macro"
            | "Stop Recording"
            | "Play Macro"
            | "Macros"
    )
}

/// The lifecycle states a document can be in.
pub const STATES: [&str; 3] = ["Draft", "In review", "Released"];

#[derive(Default)]
pub struct RefsWin {
    pub doc: String,
    pub folder: String,
    pub rows: Vec<Value>,
    pub note: String,
}

pub struct PackWin {
    pub doc: String,
    pub rows: Vec<Value>,
    pub folder: String,
    pub keep_structure: bool,
    pub allow_missing: bool,
    pub overwrite: bool,
    pub note: String,
    pub packed: Option<Value>,
}

#[derive(Default)]
pub struct HistoryWin {
    pub doc: String,
    pub state: String,
    pub read_only: bool,
    pub entries: Vec<Value>,
    pub total: usize,
    pub user: String,
    pub user_edit: String,
    pub revisions: Vec<Value>,
    pub revision_note: String,
    pub note: String,
    /// Read-only was switched on while nothing was unsaved: the flag is then written to the file.
    pub save_after: bool,
}

#[derive(Default)]
pub struct MacrosWin {
    pub list: Vec<Value>,
    pub selected: Option<String>,
    pub detail: Option<Value>,
    /// What is typed for each variable of the selected macro.
    pub values: HashMap<String, String>,
    pub rename: String,
    pub confirm_delete: bool,
    pub note: String,
}

pub struct SaveMacroWin {
    pub name: String,
    pub note: String,
    pub steps: usize,
}

#[derive(Default)]
pub struct FileWins {
    pub refs: Option<RefsWin>,
    pub pack: Option<PackWin>,
    pub history: Option<HistoryWin>,
    pub macros: Option<MacrosWin>,
    pub save_macro: Option<SaveMacroWin>,
    pub recording: bool,
    /// The reference being swapped while the file dialog is open: the document and the old path.
    pub replacing: Option<(String, String)>,
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        let head: String = s.chars().take(n.saturating_sub(1)).collect();
        format!("{head}\u{2026}")
    }
}

/// What a value typed for a variable means: a number when it reads as one.
fn typed(text: &str) -> Value {
    let t = text.trim();
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() => json!(x),
        _ => json!(t),
    }
}

fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

impl Shell {
    fn fw_send(&self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
        }
    }

    fn fw_doc(&self) -> Option<String> {
        if self.home {
            return None;
        }
        self.docs.get(self.active).and_then(|d| d.id.clone())
    }

    /// Why one of the buttons cannot be used now (`None`: it can).
    pub fn filewins_why(&self, label: &str) -> Option<String> {
        if self.live.is_none() {
            return Some("There is no session here (these documents are only to look at)".into());
        }
        match label {
            "Record Macro" if self.filewins.recording => Some("A recording is already on".into()),
            "Stop Recording" if !self.filewins.recording => Some("No recording is on".into()),
            "Play Macro" if self.filewins.recording => Some("Stop the recording first".into()),
            "Record Macro" | "Stop Recording" | "Play Macro" | "Macros" => None,
            _ if self.fw_doc().is_none() => Some("Open or make a document first".into()),
            _ => None,
        }
    }

    /// The buttons that are on: a recording is running, or the window is open.
    pub fn filewins_lit(&self) -> Vec<&'static str> {
        let mut lit = Vec::new();
        if self.filewins.recording {
            lit.push("Record Macro");
        }
        if self.filewins.refs.is_some() {
            lit.push("References");
        }
        if self.filewins.pack.is_some() {
            lit.push("Pack and Go");
        }
        if self.filewins.history.is_some() {
            lit.push("Document History");
        }
        if self.filewins.macros.is_some() {
            lit.push("Macros");
        }
        lit
    }

    /// A press on one of the buttons. True when it was one of them.
    pub fn filewins_press(&mut self, label: &str) -> bool {
        if !is_label(label) {
            return false;
        }
        if let Some(why) = self.filewins_why(label) {
            self.status = format!("{label}: {why}");
            return true;
        }
        match label {
            "Save a Copy" => self.ask_file(crate::files::Purpose::SaveCopy),
            "References" => self.refs_open(),
            "Pack and Go" => self.pack_open(),
            "Document History" => self.history_open(),
            "Record Macro" => self.fw_send("macro.record_start", json!({})),
            "Stop Recording" => self.fw_send("macro.record_stop", json!({})),
            "Play Macro" | "Macros" => self.macros_open(),
            _ => {}
        }
        true
    }

    fn refs_open(&mut self) {
        let Some(doc) = self.fw_doc() else {
            return;
        };
        self.fw_send("document.references", json!({"doc": doc}));
        self.filewins.refs = Some(RefsWin {
            doc,
            ..RefsWin::default()
        });
    }

    fn pack_open(&mut self) {
        let Some(doc) = self.fw_doc() else {
            return;
        };
        self.fw_send("document.references", json!({"doc": doc}));
        let d = &self.docs[self.active];
        let stem = d.title.trim_end_matches(".sforge").trim().to_owned();
        let stem = if stem.is_empty() {
            "document".to_owned()
        } else {
            stem
        };
        let parent = d
            .path
            .as_deref()
            .and_then(|p| std::path::Path::new(p).parent())
            .map(std::path::Path::to_path_buf)
            .or_else(|| self.last_folder.clone())
            .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from))
            .unwrap_or_default();
        let folder = parent.join(format!("{stem}-packed")).display().to_string();
        self.filewins.pack = Some(PackWin {
            doc,
            rows: Vec::new(),
            folder,
            keep_structure: true,
            allow_missing: false,
            overwrite: false,
            note: String::new(),
            packed: None,
        });
    }

    fn history_open(&mut self) {
        let Some(doc) = self.fw_doc() else {
            return;
        };
        self.history_refresh(&doc);
        self.filewins.history = Some(HistoryWin {
            doc,
            state: "Draft".into(),
            ..HistoryWin::default()
        });
    }

    fn history_refresh(&self, doc: &str) {
        self.fw_send("document.info", json!({"doc": doc}));
        self.fw_send("document.history", json!({"doc": doc}));
        self.fw_send("document.revision_list", json!({"doc": doc}));
    }

    fn macros_open(&mut self) {
        self.fw_send("macro.list", json!({}));
        self.filewins.macros = Some(MacrosWin::default());
    }

    /// The file picked for Replace...: the swap is asked of the session.
    pub fn replace_picked(&mut self, path: &std::path::Path) {
        if let Some((doc, old)) = self.filewins.replacing.take() {
            self.fw_send(
                "document.replace_reference",
                json!({"doc": doc, "old": old, "new": path.display().to_string()}),
            );
        }
    }

    /// The answers to the commands above. True when the answer was one of theirs.
    pub fn filewins_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let message = result["error"]["message"].as_str().unwrap_or("").to_owned();
        let doc_of = |r: &Value| {
            r["doc"]
                .as_str()
                .or_else(|| r["id"].as_str())
                .unwrap_or("")
                .to_owned()
        };
        match name {
            "document.references" => {
                if !ok {
                    self.status = message;
                    return true;
                }
                if let Some(w) = self.filewins.refs.as_mut().filter(|w| w.doc == doc_of(r)) {
                    w.rows = r["references"].as_array().cloned().unwrap_or_default();
                    w.folder = r["folder"].as_str().unwrap_or("").to_owned();
                }
                if let Some(w) = self.filewins.pack.as_mut().filter(|w| w.doc == doc_of(r)) {
                    w.rows = r["references"].as_array().cloned().unwrap_or_default();
                }
            }
            "document.update_references" => {
                let doc = doc_of(r);
                if let Some(w) = self.filewins.refs.as_mut() {
                    w.note = if !ok {
                        message.clone()
                    } else if r["updated"].as_u64().unwrap_or(0) == 0 {
                        "Everything is up to date.".to_owned()
                    } else {
                        format!(
                            "Read again: {}.",
                            r["changed"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|c| c["path"].as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    };
                }
                if ok {
                    self.fw_send("document.references", json!({"doc": doc}));
                } else {
                    self.status = message;
                }
            }
            "document.replace_reference" => {
                let doc = doc_of(r);
                if let Some(w) = self.filewins.refs.as_mut() {
                    w.note = if ok {
                        format!(
                            "Swapped in {} place(s).",
                            r["replaced"].as_u64().unwrap_or(0)
                        )
                    } else {
                        message.clone()
                    };
                }
                if ok {
                    let doc = if doc.is_empty() {
                        self.filewins
                            .refs
                            .as_ref()
                            .map(|w| w.doc.clone())
                            .unwrap_or_default()
                    } else {
                        doc
                    };
                    self.fw_send("document.references", json!({"doc": doc}));
                } else {
                    self.status = message;
                }
            }
            "document.pack" => {
                if let Some(w) = self.filewins.pack.as_mut() {
                    if ok {
                        w.note = format!(
                            "Packed {} file(s) into {}.",
                            r["count"].as_u64().unwrap_or(0),
                            r["folder"].as_str().unwrap_or("")
                        );
                        w.packed = Some(r.clone());
                    } else {
                        w.note = message.clone();
                        w.packed = None;
                    }
                }
                self.status = if ok {
                    format!("Packed {} file(s)", r["count"].as_u64().unwrap_or(0))
                } else {
                    message
                };
            }
            "document.save_copy" => {
                self.status = if ok {
                    format!("Saved a copy: {}", r["copy"].as_str().unwrap_or(""))
                } else {
                    message
                };
            }
            "document.info" | "document.history" | "document.revision_list" => {
                let Some(w) = self
                    .filewins
                    .history
                    .as_mut()
                    .filter(|w| ok && w.doc == doc_of(r))
                else {
                    return false;
                };
                match name {
                    "document.info" => {
                        w.state = r["state"].as_str().unwrap_or("Draft").to_owned();
                        w.read_only = r["read_only"].as_bool().unwrap_or(false);
                    }
                    "document.history" => {
                        w.entries = r["entries"].as_array().cloned().unwrap_or_default();
                        w.total = r["total"].as_u64().unwrap_or(0) as usize;
                        w.user = r["user"].as_str().unwrap_or("").to_owned();
                        if w.user_edit.is_empty() {
                            w.user_edit.clone_from(&w.user);
                        }
                    }
                    _ => w.revisions = r["revisions"].as_array().cloned().unwrap_or_default(),
                }
            }
            "document.revision_save"
            | "document.revision_restore"
            | "document.set_state"
            | "document.set_read_only"
            | "document.set_user_name" => {
                let doc = self.filewins.history.as_ref().map(|w| w.doc.clone());
                if let Some(w) = self.filewins.history.as_mut() {
                    w.note = if !ok {
                        message.clone()
                    } else {
                        match name {
                            "document.revision_save" => {
                                format!("Kept as revision {}.", r["revision"])
                            }
                            "document.revision_restore" => {
                                format!("The document is now revision {}.", r["restored"])
                            }
                            _ => String::new(),
                        }
                    };
                }
                if !ok {
                    self.status = message;
                }
                if let Some(doc) = doc {
                    self.history_refresh(&doc);
                    // a flag on a document with nothing unsaved is the only thing to save
                    if ok && name == "document.set_read_only" && r["read_only"] == json!(true) {
                        let save = self
                            .filewins
                            .history
                            .as_mut()
                            .is_some_and(|w| std::mem::take(&mut w.save_after));
                        if save {
                            self.fw_send("document.save", json!({"doc": doc}));
                        }
                    }
                }
            }
            "document.revision_open" => {
                if let Some(w) = self.filewins.history.as_mut() {
                    w.note = if ok {
                        format!(
                            "Revision {} is open, to look at (read-only).",
                            r["revision"]
                        )
                    } else {
                        message.clone()
                    };
                }
                if !ok {
                    self.status = message;
                    return true;
                }
                return false;
            }
            "macro.record_start" => {
                if ok {
                    self.filewins.recording = true;
                    self.status =
                        "Recording a macro: what you do is kept until you press Stop Recording"
                            .into();
                } else {
                    self.status = message;
                }
            }
            "macro.record_stop" => {
                if ok {
                    self.filewins.recording = false;
                    let steps = r["steps"].as_u64().unwrap_or(0) as usize;
                    if steps == 0 {
                        self.status = "Nothing was recorded".into();
                    } else {
                        self.status = format!("Recorded {steps} step(s)");
                        let n = self.filewins.macros.as_ref().map_or(0, |m| m.list.len()) + 1;
                        self.filewins.save_macro = Some(SaveMacroWin {
                            name: format!("Macro {n}"),
                            note: String::new(),
                            steps,
                        });
                    }
                } else {
                    self.filewins.recording = false;
                    self.status = message;
                }
            }
            "macro.save" => {
                if ok {
                    self.filewins.save_macro = None;
                    self.status = format!("Saved the macro {}", r["name"].as_str().unwrap_or(""));
                    self.fw_send("macro.list", json!({}));
                } else {
                    self.status = message;
                }
            }
            "macro.list" => {
                if ok && let Some(w) = self.filewins.macros.as_mut() {
                    w.list = r["macros"].as_array().cloned().unwrap_or_default();
                    // the selection follows a rename or a delete
                    let sel = w.selected.clone();
                    if let Some(s) = sel
                        && !w.list.iter().any(|m| m["name"] == s.as_str())
                    {
                        w.selected = None;
                        w.detail = None;
                    }
                } else if !ok {
                    self.status = message;
                }
            }
            "macro.get" => {
                if ok && let Some(w) = self.filewins.macros.as_mut() {
                    w.values = r["variables"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|v| {
                            (
                                v["name"].as_str().unwrap_or("").to_owned(),
                                shown(&v["default"]),
                            )
                        })
                        .collect();
                    w.detail = Some(r.clone());
                } else if !ok {
                    self.status = message;
                }
            }
            "macro.play" => {
                let text = if ok {
                    format!(
                        "Played {} step(s) of the macro",
                        r["played"].as_u64().unwrap_or(0)
                    )
                } else {
                    message
                };
                if let Some(w) = self.filewins.macros.as_mut() {
                    w.note = text.clone();
                }
                self.status = text;
            }
            "macro.delete" | "macro.rename" | "macro.set_variable" | "macro.clear_variable" => {
                let selected = self
                    .filewins
                    .macros
                    .as_ref()
                    .and_then(|w| w.selected.clone());
                if ok {
                    if name == "macro.rename" {
                        let to = r["to"].as_str().map(str::to_owned);
                        if let Some(w) = self.filewins.macros.as_mut() {
                            w.selected = to.clone();
                            w.rename.clear();
                        }
                        if let Some(to) = to {
                            self.fw_send("macro.get", json!({"name": to}));
                        }
                    } else if let Some(s) = selected.filter(|_| name != "macro.delete") {
                        self.fw_send("macro.get", json!({"name": s}));
                    }
                    self.fw_send("macro.list", json!({}));
                } else {
                    if let Some(w) = self.filewins.macros.as_mut() {
                        w.note = message.clone();
                    }
                    self.status = message;
                }
            }
            "macro.status" => return false,
            _ => return false,
        }
        true
    }

    /// The windows, while they are open.
    pub fn filewins_ui(&mut self, ctx: &egui::Context) {
        self.refs_ui(ctx);
        self.pack_ui(ctx);
        self.history_ui(ctx);
        self.macros_ui(ctx);
        self.save_macro_ui(ctx);
    }

    fn refs_ui(&mut self, ctx: &egui::Context) {
        let Some(w) = self.filewins.refs.take() else {
            return;
        };
        let mut open = true;
        let mut update = false;
        let mut replace: Option<String> = None;
        self.centred_tall(egui::Window::new("References"))
            .open(&mut open)
            .default_width(620.0)
            .show(ctx, |ui| {
                if w.rows.is_empty() {
                    ui.label("This document references no other files.");
                } else {
                    ui.label(
                        RichText::new(format!("Paths are kept relative to {}", w.folder)).weak(),
                    );
                    egui::Grid::new("references grid")
                        .striped(true)
                        .show(ui, |ui| {
                            for h in ["File", "Used by", "Used", "Changed", "State", ""] {
                                ui.label(RichText::new(h).strong());
                            }
                            ui.end_row();
                            for row in &w.rows {
                                let path = row["path"].as_str().unwrap_or("");
                                ui.label(clip(path, 44))
                                    .on_hover_text(row["resolved"].as_str().unwrap_or(""));
                                ui.label(
                                    row["kinds"]
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .filter_map(Value::as_str)
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                );
                                ui.label(row["uses"].to_string());
                                ui.label(
                                    row["modified"]
                                        .as_str()
                                        .unwrap_or("-")
                                        .replace("+00:00", "")
                                        .replace('T', " "),
                                );
                                let (text, bad) = if row["exists"] != json!(true) {
                                    ("Missing", true)
                                } else if row["changed"] == json!(true) {
                                    ("Changed on disk", true)
                                } else {
                                    ("Up to date", false)
                                };
                                ui.label(if bad {
                                    RichText::new(text).color(ui.visuals().warn_fg_color)
                                } else {
                                    RichText::new(text)
                                });
                                let b = ui.button("Replace...");
                                b.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!("Replace {path}"),
                                    )
                                });
                                if crate::tips::on(b, "files:Replace", "Replace...", None).clicked()
                                {
                                    replace = Some(path.to_owned());
                                }
                                ui.end_row();
                            }
                        });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let b = ui.button("Update");
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Update references")
                    });
                    if crate::tips::on(b, "files:Update", "Update", None).clicked() {
                        update = true;
                    }
                    if !w.note.is_empty() {
                        ui.label(&w.note);
                    }
                });
            });
        if update {
            self.fw_send("document.update_references", json!({"doc": w.doc}));
        }
        if let Some(old) = replace {
            self.filewins.replacing = Some((w.doc.clone(), old));
            self.ask_file(crate::files::Purpose::ReplaceReference);
        }
        if open {
            self.filewins.refs = Some(w);
        }
    }

    fn pack_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.filewins.pack.take() else {
            return;
        };
        let mut open = true;
        let mut go = false;
        self.centred_tall(egui::Window::new("Pack and Go"))
            .open(&mut open)
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label("Copies this document and every file it needs into one folder, and rewrites the paths so the folder opens anywhere. The open document is not changed.");
                ui.add_space(4.0);
                let missing = w.rows.iter().filter(|r| r["exists"] != json!(true)).count();
                ui.label(format!(
                    "{} file(s) are referenced{}.",
                    w.rows.len(),
                    if missing > 0 { format!(", {missing} of them missing") } else { String::new() }
                ));
                ui.horizontal(|ui| {
                    ui.label("Folder");
                    let t = ui.add(egui::TextEdit::singleline(&mut w.folder).desired_width(380.0));
                    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Pack folder"));
                });
                for (flag, label) in [
                    (&mut w.keep_structure, "Keep the folder structure"),
                    (&mut w.allow_missing, "Pack although files are missing"),
                    (&mut w.overwrite, "Use a folder that has files in it"),
                ] {
                    let on = *flag;
                    let c = crate::theme::paint::checkbox(ui, flag, label);
                    c.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
                }
                ui.horizontal(|ui| {
                    let b = ui.button("Pack");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Pack the document"));
                    if crate::tips::on(b, "files:Pack", "Pack", None).clicked() {
                        go = true;
                    }
                });
                if !w.note.is_empty() {
                    ui.label(&w.note);
                }
                if let Some(p) = &w.packed {
                    egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                        for f in p["files"].as_array().into_iter().flatten() {
                            ui.label(RichText::new(clip(f["packed"].as_str().unwrap_or(""), 90)).weak().small());
                        }
                    });
                }
            });
        if go {
            self.fw_send(
                "document.pack",
                json!({"doc": w.doc, "to_folder": w.folder, "flat": !w.keep_structure,
                       "allow_missing": w.allow_missing, "overwrite": w.overwrite}),
            );
        }
        if open {
            self.filewins.pack = Some(w);
        }
    }

    fn history_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.filewins.history.take() else {
            return;
        };
        let mut open = true;
        let mut cmds: Vec<(&'static str, Value)> = Vec::new();
        let clean_now = self
            .docs
            .iter()
            .find(|d| d.id.as_deref() == Some(w.doc.as_str()))
            .is_some_and(|d| !d.modified && d.path.is_some());
        self.centred_tall(egui::Window::new("Document History"))
            .open(&mut open)
            .default_width(600.0)
            .default_height(520.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("State");
                    let mut chosen = w.state.clone();
                    crate::featureui::combo(
                        ui,
                        "Lifecycle state",
                        "lifecycle state",
                        w.state.clone(),
                        |ui| {
                            for s in STATES {
                                if ui.selectable_label(w.state == s, s).clicked() {
                                    chosen = s.to_owned();
                                }
                            }
                        },
                    );
                    if chosen != w.state {
                        cmds.push(("document.set_state", json!({"doc": w.doc, "state": chosen})));
                    }
                    let mut ro = w.read_only;
                    let c = crate::theme::paint::checkbox(ui, &mut ro, "Read-only");
                    c.widget_info(|| {
                        WidgetInfo::selected(WidgetType::Checkbox, true, w.read_only, "Read-only")
                    });
                    if crate::tips::on(c, "files:Read-only", "Read-only", None).changed() {
                        w.save_after = ro && clean_now;
                        cmds.push((
                            "document.set_read_only",
                            json!({"doc": w.doc, "read_only": ro}),
                        ));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Name in the log");
                    let t =
                        ui.add(egui::TextEdit::singleline(&mut w.user_edit).desired_width(160.0));
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Name in the log")
                    });
                    let b = ui.button("Set name");
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Set the name in the log")
                    });
                    if crate::tips::on(b, "files:Set name", "Set name", None).clicked() {
                        cmds.push(("document.set_user_name", json!({"name": w.user_edit})));
                    }
                });
                ui.separator();
                ui.label(RichText::new("Revisions").strong());
                ui.horizontal(|ui| {
                    let t = ui.add(
                        egui::TextEdit::singleline(&mut w.revision_note)
                            .desired_width(300.0)
                            .hint_text("what this revision is"),
                    );
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Revision note")
                    });
                    let b = ui.button("Save as revision");
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Save as revision")
                    });
                    if crate::tips::on(b, "files:Save revision", "Save as revision", None).clicked()
                    {
                        cmds.push((
                            "document.revision_save",
                            json!({"doc": w.doc, "note": w.revision_note}),
                        ));
                        w.revision_note.clear();
                    }
                });
                if w.revisions.is_empty() {
                    ui.label(RichText::new("No revisions yet.").weak());
                }
                egui::ScrollArea::vertical()
                    .id_salt("revisions")
                    .max_height(130.0)
                    .show(ui, |ui| {
                        for r in w.revisions.iter().rev() {
                            let n = r["revision"].as_u64().unwrap_or(0);
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "{n}  {}  {}  {}  {}",
                                    r["when"]
                                        .as_str()
                                        .unwrap_or("")
                                        .replace("+00:00", "")
                                        .replace('T', " "),
                                    r["who"].as_str().unwrap_or(""),
                                    r["state"].as_str().unwrap_or(""),
                                    clip(r["note"].as_str().unwrap_or(""), 40)
                                ));
                                let o = ui.button("Open");
                                o.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!("Open revision {n}"),
                                    )
                                });
                                if crate::tips::on(o, "files:Open revision", "Open", None).clicked()
                                {
                                    cmds.push((
                                        "document.revision_open",
                                        json!({"doc": w.doc, "revision": n}),
                                    ));
                                }
                                let b = ui.button("Restore");
                                b.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!("Restore revision {n}"),
                                    )
                                });
                                if crate::tips::on(b, "files:Restore revision", "Restore", None)
                                    .clicked()
                                {
                                    cmds.push((
                                        "document.revision_restore",
                                        json!({"doc": w.doc, "revision": n}),
                                    ));
                                }
                            });
                        }
                    });
                ui.separator();
                ui.label(RichText::new(format!("Changes ({} kept)", w.total)).strong());
                egui::ScrollArea::vertical()
                    .id_salt("changes")
                    .max_height(200.0)
                    .show(ui, |ui| {
                        for e in w.entries.iter().rev() {
                            ui.label(
                                RichText::new(format!(
                                    "{}  {}  {}  {}",
                                    e["t"]
                                        .as_str()
                                        .unwrap_or("")
                                        .replace("+00:00", "")
                                        .replace('T', " "),
                                    e["u"].as_str().unwrap_or(""),
                                    e["c"].as_str().unwrap_or(""),
                                    clip(e["a"].as_str().unwrap_or(""), 50)
                                ))
                                .monospace()
                                .small(),
                            );
                        }
                    });
                if !w.note.is_empty() {
                    ui.label(&w.note);
                }
            });
        for (name, args) in cmds {
            self.fw_send(name, args);
        }
        if open {
            self.filewins.history = Some(w);
        }
    }

    fn macros_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.filewins.macros.take() else {
            return;
        };
        let mut open = true;
        let mut cmds: Vec<(&'static str, Value)> = Vec::new();
        let recording = self.filewins.recording;
        self.centred_tall(egui::Window::new("Macros"))
            .open(&mut open)
            .default_width(640.0)
            .default_height(460.0)
            .show(ctx, |ui| {
                if w.list.is_empty() {
                    ui.label("No macros yet. Press Record Macro, do some work, then Stop Recording.");
                }
                egui::ScrollArea::vertical().id_salt("macro list").max_height(130.0).show(ui, |ui| {
                    for m in &w.list {
                        let name = m["name"].as_str().unwrap_or("").to_owned();
                        let selected = w.selected.as_deref() == Some(name.as_str());
                        let label = format!(
                            "{name}  ({} steps{})",
                            m["steps"].as_u64().unwrap_or(0),
                            match m["variables"].as_array().map_or(0, Vec::len) {
                                0 => String::new(),
                                n => format!(", {n} to fill in"),
                            }
                        );
                        let r = ui.selectable_label(selected, label);
                        r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, format!("Macro {name}")));
                        if r.clicked() {
                            w.selected = Some(name.clone());
                            w.confirm_delete = false;
                            cmds.push(("macro.get", json!({"name": name})));
                        }
                    }
                });
                if let Some(sel) = w.selected.clone() {
                    ui.separator();
                    if let Some(d) = w.detail.clone().filter(|d| d["name"] == sel.as_str()) {
                        if !d["note"].as_str().unwrap_or("").is_empty() {
                            ui.label(d["note"].as_str().unwrap_or(""));
                        }
                        let vars = d["variables"].as_array().cloned().unwrap_or_default();
                        if !vars.is_empty() {
                            ui.label(RichText::new("Asked when it is played").strong());
                            for v in &vars {
                                let vn = v["name"].as_str().unwrap_or("").to_owned();
                                ui.horizontal(|ui| {
                                    ui.label(v["prompt"].as_str().filter(|p| !p.is_empty()).unwrap_or(&vn));
                                    let text = w.values.entry(vn.clone()).or_default();
                                    let t = ui.add(egui::TextEdit::singleline(text).desired_width(120.0));
                                    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, format!("Value of {vn}")));
                                });
                            }
                        }
                        ui.label(RichText::new("Steps").strong());
                        egui::ScrollArea::vertical().id_salt("macro steps").max_height(150.0).show(ui, |ui| {
                            for (i, st) in d["steps"].as_array().into_iter().flatten().enumerate() {
                                let n = i + 1;
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(format!("{n}. {}", st["command"].as_str().unwrap_or(""))).monospace());
                                    let Some(args) = st["args"].as_object() else {
                                        return;
                                    };
                                    for (k, val) in args {
                                        if val.is_object() || val.is_array() || val.is_null() {
                                            continue;
                                        }
                                        let ptr = format!("/{k}");
                                        let marked = vars.iter().find(|v| {
                                            v["at"].as_array().into_iter().flatten().any(|t| t["step"] == n && t["pointer"] == ptr.as_str())
                                        });
                                        let label = format!("{k} = {}", clip(&shown(val), 20));
                                        let b = ui.selectable_label(marked.is_some(), label);
                                        b.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, marked.is_some(), format!("Ask for {k} in step {n}")));
                                        if crate::tips::on(b, "macros:Ask", "Ask for this value", None).clicked() {
                                            if let Some(v) = marked {
                                                cmds.push(("macro.clear_variable", json!({"name": sel, "variable": v["name"]})));
                                            } else {
                                                let taken = vars.iter().any(|v| v["name"] == k.as_str());
                                                let vname = if taken { format!("{k}_{n}") } else { k.clone() };
                                                cmds.push(("macro.set_variable", json!({"name": sel, "variable": vname, "step": n, "pointer": ptr, "prompt": format!("{k} (step {n})")})));
                                            }
                                        }
                                    }
                                });
                            }
                        });
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        let p = ui.add_enabled(!recording, egui::Button::new("Play"));
                        p.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !recording, "Play the macro"));
                        if crate::tips::on(p, "macros:Play", "Play", recording.then_some("Stop the recording first")).clicked() {
                            let vars: serde_json::Map<String, Value> = w.values.iter().map(|(k, v)| (k.clone(), typed(v))).collect();
                            cmds.push(("macro.play", json!({"macro": sel, "variables": vars})));
                        }
                        let t = ui.add(egui::TextEdit::singleline(&mut w.rename).desired_width(110.0).hint_text("new name"));
                        t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "New macro name"));
                        let b = ui.add_enabled(!w.rename.trim().is_empty(), egui::Button::new("Rename"));
                        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !w.rename.trim().is_empty(), "Rename the macro"));
                        if crate::tips::on(b, "macros:Rename", "Rename", None).clicked() {
                            cmds.push(("macro.rename", json!({"name": sel, "new_name": w.rename})));
                        }
                        let label = if w.confirm_delete { "Click again to delete" } else { "Delete" };
                        let d = ui.button(label);
                        d.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Delete the macro"));
                        if crate::tips::on(d, "macros:Delete", "Delete", None).clicked() {
                            if w.confirm_delete {
                                cmds.push(("macro.delete", json!({"name": sel})));
                                w.confirm_delete = false;
                            } else {
                                w.confirm_delete = true;
                            }
                        }
                    });
                }
                if !w.note.is_empty() {
                    ui.label(&w.note);
                }
            });
        for (name, args) in cmds {
            self.fw_send(name, args);
        }
        if open {
            self.filewins.macros = Some(w);
        }
    }

    fn save_macro_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.filewins.save_macro.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let mut discard = false;
        self.centred(egui::Window::new("Save Macro"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("{} step(s) were recorded.", w.steps));
                ui.horizontal(|ui| {
                    ui.label("Name");
                    let t = ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(220.0));
                    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Macro name"));
                });
                ui.horizontal(|ui| {
                    ui.label("Note");
                    let t = ui.add(egui::TextEdit::singleline(&mut w.note).desired_width(220.0));
                    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Macro note"));
                });
                ui.horizontal(|ui| {
                    let ok = !w.name.trim().is_empty();
                    let b = ui.add_enabled(ok, egui::Button::new("Save"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ok, "Save the macro"));
                    if crate::tips::on(b, "macros:Save", "Save", None).clicked() {
                        save = true;
                    }
                    let d = ui.button("Discard");
                    d.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Discard the recording")
                    });
                    if crate::tips::on(d, "macros:Discard", "Discard", None).clicked() {
                        discard = true;
                    }
                });
            });
        if save {
            self.fw_send("macro.save", json!({"name": w.name, "note": w.note}));
        }
        if open && !discard {
            self.filewins.save_macro = Some(w);
        }
    }
}
