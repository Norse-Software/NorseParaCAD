//! The Project window: a working folder with shared libraries, catalogues and templates. Every
//! control gives one command (`project.new`, `project.open`, `project.close`, `project.set`,
//! `project.recent`, `document.open` for a part of a library), as an agent does; the window only
//! shows what the session answers. Opening a document that lies in a project folder brings its
//! project along (the session does that; the window follows).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The ribbon button this window belongs to.
pub const LABEL: &str = "Project";

/// The three lists of folders a project has: the command field, the heading, and the short word
/// used in ids and tips.
pub const KINDS: [(&str, &str, &str); 3] = [
    ("libraries", "Libraries (shared parts)", "library"),
    ("catalogues", "Catalogues", "catalogue"),
    ("templates", "Templates", "template"),
];

pub fn is_label(label: &str) -> bool {
    label == LABEL
}

#[derive(Default)]
pub struct ProjectWin {
    /// The answer of `project.info`.
    pub info: Value,
    /// The answer of `project.recent`.
    pub recent: Vec<Value>,
    pub note: String,
    pub new_name: String,
    pub new_folder: String,
    pub open_path: String,
    /// The folder typed for each list, in the order of [`KINDS`].
    pub add: [String; 3],
    pub material: String,
    /// The material the field was last filled from (so a change of project refills it).
    pub material_from: Option<String>,
}

impl ProjectWin {
    fn is_open(&self) -> bool {
        self.info["open"] == json!(true)
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        let head: String = s.chars().take(n.saturating_sub(1)).collect();
        format!("{head}\u{2026}")
    }
}

/// A text field with a name for the screen reader and a tip.
fn field(
    ui: &mut egui::Ui,
    text: &mut String,
    name: &str,
    key: &str,
    width: f32,
) -> egui::Response {
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(width));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    crate::tips::on(r, key, name, None)
}

/// A button with a name for the screen reader and a tip.
fn button(ui: &mut egui::Ui, label: &str, name: &str, key: &str) -> egui::Response {
    let b = ui.button(label);
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    crate::tips::on(b, key, name, None)
}

impl Shell {
    fn pj_send(&self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
        }
    }

    /// Why the button cannot be used now (`None`: it can).
    pub fn project_why(&self) -> Option<String> {
        self.live
            .is_none()
            .then(|| "There is no session here (these documents are only to look at)".to_owned())
    }

    /// The button is lit while the window is open.
    pub fn project_lit(&self) -> bool {
        self.projectwin.is_some()
    }

    /// A press on the button. True when it was this one.
    pub fn project_press(&mut self, label: &str) -> bool {
        if !is_label(label) {
            return false;
        }
        if let Some(why) = self.project_why() {
            self.status = format!("{label}: {why}");
            return true;
        }
        if self.projectwin.is_some() {
            self.projectwin = None;
        } else {
            self.pj_send("project.info", json!({}));
            self.pj_send("project.recent", json!({}));
            self.projectwin = Some(ProjectWin::default());
        }
        true
    }

    /// A document was opened and its answer named a project: show it.
    pub fn project_picked_up(&mut self, result: &Value) {
        if result["result"]["project"].is_string() {
            self.status = "Opened the project this file belongs to".into();
            if self.projectwin.is_some() {
                self.pj_send("project.info", json!({}));
                self.pj_send("project.recent", json!({}));
            }
        }
    }

    /// The answers to the commands above. True when the answer was one of theirs.
    pub fn project_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let message = result["error"]["message"].as_str().unwrap_or("").to_owned();
        if !name.starts_with("project.") {
            return false;
        }
        if !ok {
            if let Some(w) = self.projectwin.as_mut() {
                w.note = message.clone();
            }
            self.status = message;
            return true;
        }
        match name {
            "project.info" | "project.new" | "project.open" | "project.set" => {
                if let Some(w) = self.projectwin.as_mut() {
                    w.info = r.clone();
                    w.note = match name {
                        "project.new" => "Made the project.".into(),
                        "project.open" => "Opened the project.".into(),
                        "project.set" => "Saved the project file.".into(),
                        _ => w.note.clone(),
                    };
                    let m = r["default_material"].as_str().map(str::to_owned);
                    if w.material_from != m || name != "project.info" {
                        w.material = m.clone().unwrap_or_default();
                        w.material_from = m;
                    }
                }
                if name != "project.info" {
                    self.pj_send("project.recent", json!({}));
                    self.status = format!("Project {}", r["name"].as_str().unwrap_or(""));
                }
            }
            "project.close" => {
                if let Some(w) = self.projectwin.as_mut() {
                    w.info = json!({"open": false});
                    w.note = "Closed the project.".into();
                }
            }
            "project.recent" => {
                if let Some(w) = self.projectwin.as_mut() {
                    w.recent = r["recent"].as_array().cloned().unwrap_or_default();
                }
            }
            _ => return false,
        }
        true
    }

    /// The window, while it is open.
    pub fn project_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.projectwin.take() else {
            return;
        };
        let mut open = true;
        let mut cmds: Vec<(&'static str, Value)> = Vec::new();
        let mut open_file: Option<String> = None;
        self.centred_tall(egui::Window::new("Project"))
            .open(&mut open)
            .default_width(560.0)
            .default_height(520.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("project scroll")
                    .show(ui, |ui| {
                        if w.is_open() {
                            open_body(ui, &mut w, &mut cmds, &mut open_file);
                        } else {
                            closed_body(ui, &mut w, &mut cmds);
                        }
                        if !w.note.is_empty() {
                            ui.separator();
                            ui.label(RichText::new(w.note.clone()).weak());
                        }
                    });
            });
        for (name, args) in cmds {
            self.pj_send(name, args);
        }
        if let Some(p) = open_file {
            self.open_path(&p);
        }
        if open {
            self.projectwin = Some(w);
        }
    }
}

fn closed_body(ui: &mut egui::Ui, w: &mut ProjectWin, cmds: &mut Vec<(&'static str, Value)>) {
    ui.label(RichText::new("No project is open").strong());
    ui.label(
        RichText::new("A project is a folder with shared libraries, catalogues and templates.")
            .weak(),
    );
    ui.separator();
    ui.label(RichText::new("New project").strong());
    ui.horizontal(|ui| {
        ui.label("Name");
        field(ui, &mut w.new_name, "Project name", "project:Name", 180.0);
    });
    ui.horizontal(|ui| {
        ui.label("Folder");
        field(
            ui,
            &mut w.new_folder,
            "Project folder",
            "project:Folder",
            320.0,
        );
    });
    let b = button(ui, "Make project", "Make the project", "project:Make");
    if b.clicked() {
        cmds.push((
            "project.new",
            json!({"folder": w.new_folder.trim(), "name": w.new_name.trim()}),
        ));
    }
    ui.separator();
    ui.label(RichText::new("Open a project").strong());
    ui.horizontal(|ui| {
        ui.label("File or folder");
        field(
            ui,
            &mut w.open_path,
            "Project file or folder",
            "project:Path",
            280.0,
        );
        let b = button(ui, "Open", "Open the project", "project:Open");
        if b.clicked() {
            cmds.push(("project.open", json!({"path": w.open_path.trim()})));
        }
    });
    ui.separator();
    ui.label(RichText::new("Recent projects").strong());
    if w.recent.is_empty() {
        ui.label(RichText::new("No project was opened yet.").weak());
    }
    for (i, e) in w.recent.iter().enumerate() {
        let file = e["file"].as_str().unwrap_or("").to_owned();
        let there = e["exists"] == json!(true);
        ui.horizontal(|ui| {
            let name = e["name"].as_str().unwrap_or("");
            let b = ui.add_enabled(there, egui::Button::new(clip(name, 30)));
            b.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, there, format!("Open project {name}"))
            });
            if crate::tips::on(
                b,
                "project:Recent",
                name,
                (!there).then_some("Its file is gone"),
            )
            .clicked()
            {
                cmds.push(("project.open", json!({"path": file})));
            }
            ui.label(RichText::new(clip(&file, 50)).weak())
                .on_hover_text(&file);
            let f = ui.small_button("Forget");
            f.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, format!("Forget project {name}"))
            });
            if crate::tips::on(f, "project:Forget", "Forget", None).clicked() {
                cmds.push(("project.recent", json!({"forget": file})));
            }
            let _ = i;
        });
    }
}

fn open_body(
    ui: &mut egui::Ui,
    w: &mut ProjectWin,
    cmds: &mut Vec<(&'static str, Value)>,
    open_file: &mut Option<String>,
) {
    let info = w.info.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new(info["name"].as_str().unwrap_or("")).heading());
        let b = button(ui, "Close project", "Close the project", "project:Close");
        if b.clicked() {
            cmds.push(("project.close", json!({})));
        }
    });
    ui.label(RichText::new(info["file"].as_str().unwrap_or("")).weak());
    ui.separator();
    for (n, (key, heading, word)) in KINDS.iter().enumerate() {
        ui.label(RichText::new(*heading).strong());
        let folders = info[*key].as_array().cloned().unwrap_or_default();
        if folders.is_empty() {
            ui.label(RichText::new("None named.").weak());
        }
        for f in &folders {
            let entry = f["folder"].as_str().unwrap_or("").to_owned();
            ui.horizontal(|ui| {
                ui.label(clip(&entry, 40))
                    .on_hover_text(f["path"].as_str().unwrap_or(""));
                if f["exists"] != json!(true) {
                    ui.label(RichText::new("Missing").color(ui.visuals().warn_fg_color));
                }
                let b = ui.small_button("Remove");
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, format!("Remove {entry}"))
                });
                if crate::tips::on(b, "project:Remove", "Remove", None).clicked() {
                    let rest: Vec<&Value> = folders
                        .iter()
                        .filter(|g| g["folder"] != f["folder"])
                        .map(|g| &g["folder"])
                        .collect();
                    cmds.push(("project.set", json!({ *key: rest })));
                }
            });
            if *key == "libraries" {
                for file in f["files"].as_array().into_iter().flatten() {
                    let name = file.as_str().unwrap_or("");
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.label(name);
                        let b = ui.small_button("Open");
                        b.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Open part {name}"),
                            )
                        });
                        if crate::tips::on(b, "project:Open part", "Open part", None).clicked() {
                            let dir = f["path"].as_str().unwrap_or("");
                            *open_file = Some(format!("{dir}/{name}"));
                        }
                    });
                }
            } else {
                let count = f["files"].as_array().map_or(0, Vec::len);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(RichText::new(format!("{count} file(s)")).weak());
                });
            }
        }
        ui.horizontal(|ui| {
            field(
                ui,
                &mut w.add[n],
                &format!("New {word} folder"),
                "project:Add folder",
                260.0,
            );
            let b = button(ui, "Add", &format!("Add the {word} folder"), "project:Add");
            if b.clicked() && !w.add[n].trim().is_empty() {
                let mut all: Vec<Value> = folders.iter().map(|g| g["folder"].clone()).collect();
                all.push(json!(w.add[n].trim()));
                cmds.push(("project.set", json!({ *key: all })));
                w.add[n].clear();
            }
        });
        ui.add_space(6.0);
    }
    ui.label(RichText::new("Material new parts start with").strong());
    ui.horizontal(|ui| {
        field(
            ui,
            &mut w.material,
            "Default material",
            "project:Material",
            220.0,
        );
        let b = button(
            ui,
            "Set",
            "Set the default material",
            "project:Set material",
        );
        if b.clicked() {
            cmds.push((
                "project.set",
                json!({"default_material": w.material.trim()}),
            ));
        }
    });
}
