//! The Saved Views window: the views kept in the document (the camera of the 3D view as it was,
//! or a user camera made from an eye, a target and a field of view), each one restored with a
//! click, renamed, deleted or made the home view. Every change is one `view.*` command on the
//! session, as an agent gives it (`view.save`, `view.camera_create`, `view.rename`,
//! `view.delete`, `view.set_home`); the list is read again with `view.list` after each, and the
//! document's home view is what the cube's Home button goes to (`Shell::views_home`).

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_nav::nav::Move;
use sf_nav::overlay::MOVE_MS;
use sf_viewport::OrbitCamera;

use crate::shell::Shell;

/// The commands whose answer changes what the list says.
const CHANGING: [&str; 5] = [
    "view.save",
    "view.camera_create",
    "view.rename",
    "view.delete",
    "view.set_home",
];

/// A saved view as the list gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    /// Made from numbers, not from the view on the screen.
    pub user_camera: bool,
    pub camera: OrbitCamera,
}

/// What the session says a document keeps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocViews {
    pub rows: Vec<Row>,
    pub home: Option<OrbitCamera>,
}

/// The boxes of the user camera form, as typed.
#[derive(Debug, Clone, PartialEq)]
pub struct CamForm {
    pub name: String,
    pub eye: [String; 3],
    pub target: [String; 3],
    pub fov: String,
    pub perspective: bool,
}

impl Default for CamForm {
    fn default() -> Self {
        CamForm {
            name: String::new(),
            eye: ["300".into(), "-300".into(), "200".into()],
            target: ["0".into(), "0".into(), "0".into()],
            fov: "35".into(),
            perspective: true,
        }
    }
}

/// The window's state.
#[derive(Debug, Clone, Default)]
pub struct ViewsUi {
    pub open: bool,
    /// What each document (by the session's id) keeps, as last read.
    pub docs: HashMap<String, DocViews>,
    /// The documents the list was asked for (once each, then after every change).
    asked: HashSet<String>,
    /// The name typed for saving the view on the screen.
    pub save_name: String,
    /// The row chosen, and the new name typed for it.
    pub chosen: Option<String>,
    pub rename: String,
    pub cam: CamForm,
    pub error: Option<String>,
}

/// The camera as the commands take it.
pub fn camera_args(c: &OrbitCamera) -> Value {
    json!({
        "target": c.target, "distance": c.distance, "towards": c.towards, "up": c.up,
        "perspective": c.perspective, "fov_deg": c.fov_deg,
    })
}

fn v3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

/// The camera in an answer of the commands.
pub fn camera_from(v: &Value) -> Option<OrbitCamera> {
    Some(OrbitCamera {
        target: v3(&v["target"])?,
        distance: v["distance"].as_f64()?,
        towards: v3(&v["towards"])?,
        up: v3(&v["up"])?,
        perspective: v["perspective"].as_bool().unwrap_or(true),
        fov_deg: v["fov_deg"].as_f64().unwrap_or(35.0),
    })
}

/// A number typed in a box: a comma counts as a point.
fn num(t: &str) -> Option<f64> {
    t.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

fn triple(t: &[String; 3]) -> Option<[f64; 3]> {
    Some([num(&t[0])?, num(&t[1])?, num(&t[2])?])
}

fn short(n: f64) -> String {
    let s = format!("{n:.1}");
    s.strip_suffix(".0").map_or(s.clone(), str::to_owned)
}

/// The arguments of `view.camera_create` for the form, or what is wrong with it.
pub fn camera_form_args(f: &CamForm) -> Result<Value, String> {
    if f.name.trim().is_empty() {
        return Err("Give the camera a name.".into());
    }
    let eye = triple(&f.eye).ok_or("The eye needs three numbers.")?;
    let target = triple(&f.target).ok_or("The target needs three numbers.")?;
    let fov = num(&f.fov).ok_or("The field of view needs a number.")?;
    if !(5.0..=120.0).contains(&fov) {
        return Err("The field of view is between 5 and 120 degrees.".into());
    }
    if eye == target {
        return Err("The eye and the target are at the same place.".into());
    }
    Ok(json!({
        "name": f.name.trim(), "eye": eye, "target": target, "fov_deg": fov,
        "perspective": f.perspective,
    }))
}

impl Shell {
    /// The Saved Views button.
    pub fn views_button(&mut self, name: &str) -> bool {
        if name != "Saved Views" {
            return false;
        }
        self.saved_views.open = !self.saved_views.open;
        if self.saved_views.open {
            self.saved_views.error = None;
            self.views_refresh_active();
        }
        true
    }

    fn views_doc_id(&self) -> Option<String> {
        self.docs.get(self.active).and_then(|d| d.id.clone())
    }

    fn views_refresh_active(&mut self) {
        if let Some(id) = self.views_doc_id() {
            self.views_ask(&id);
        }
    }

    fn views_ask(&mut self, doc: &str) {
        if let Some(l) = &self.live {
            self.saved_views.asked.insert(doc.to_owned());
            l.command("view.list", json!({"doc": doc}));
        }
    }

    /// The home view of document `i`, when it has set one.
    pub fn views_home(&self, i: usize) -> Option<OrbitCamera> {
        let id = self.docs.get(i)?.id.as_ref()?;
        self.saved_views.docs.get(id)?.home
    }

    /// Move the 3D view of document `i` to a camera, eased as the cube's own moves are.
    pub fn views_go(&mut self, ctx: &egui::Context, i: usize, to: OrbitCamera) {
        self.finish_move_of(i);
        let from = self.docs[i].camera;
        let now = ctx.input(|inp| inp.time);
        self.moves.insert(
            i,
            (
                Move::Ease {
                    from,
                    to,
                    ms: MOVE_MS,
                },
                now,
            ),
        );
        self.docs[i].dirty = true;
        ctx.request_repaint();
    }

    /// An answer that is the window's. True when it was dealt with in full.
    pub fn views_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        if name == "session.undo" || name == "session.redo" {
            // what an undo takes back may be a view: ask again for the documents known
            let known: Vec<String> = self.saved_views.asked.iter().cloned().collect();
            for d in known {
                self.views_ask(&d);
            }
            return false;
        }
        if name == "view.list" {
            let r = &result["result"];
            if ok && let Some(doc) = r["doc"].as_str() {
                let rows = r["views"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| {
                        Some(Row {
                            name: v["name"].as_str()?.to_owned(),
                            user_camera: v["user_camera"] == json!(true),
                            camera: camera_from(v)?,
                        })
                    })
                    .collect();
                self.saved_views.docs.insert(
                    doc.to_owned(),
                    DocViews {
                        rows,
                        home: camera_from(&r["home"]),
                    },
                );
            }
            return true;
        }
        if CHANGING.contains(&name) {
            if ok {
                self.saved_views.error = None;
                if let Some(d) = result["result"]["doc"].as_str() {
                    let d = d.to_owned();
                    self.views_ask(&d);
                }
            } else {
                let e = &result["error"];
                let mut t = e["message"].as_str().unwrap_or("It failed.").to_owned();
                if let Some(h) = e["hint"].as_str() {
                    t.push(' ');
                    t.push_str(h);
                }
                self.saved_views.error = Some(t);
            }
            return true;
        }
        false
    }

    /// Once a frame: read what the document in front keeps, the first time it is seen, so a
    /// saved home view is there for the Home button before the window is ever opened.
    pub fn views_tick(&mut self) {
        let Some(id) = self.views_doc_id() else {
            return;
        };
        if self.live.is_some() && !self.saved_views.asked.contains(&id) {
            self.views_ask(&id);
        }
    }

    /// The Saved Views window, when it is open.
    pub fn views_ui(&mut self, ctx: &egui::Context) {
        self.views_tick();
        if !self.saved_views.open {
            return;
        }
        let i = self.active;
        let Some(doc) = self.views_doc_id() else {
            return;
        };
        let mut w = std::mem::take(&mut self.saved_views);
        let data = w.docs.get(&doc).cloned().unwrap_or_default();
        let current = self.docs[i].camera;
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let mut go: Option<OrbitCamera> = None;
        let mut run: Option<&'static str> = None;
        let mut close = false;
        let win = self
            .centred(egui::Window::new("Saved Views"))
            .resizable(false);
        let head = crate::dialogshell::Head::new("Saved Views")
            .purpose(crate::dialogshell::purpose_of("Saved Views"))
            .closable();
        let shown = crate::dialogshell::show(ctx, egui::Id::new("Saved Views"), win, &head, |ui| {
            ui.set_width(360.0);
            // the standard moves
            ui.horizontal_wrapped(|ui| {
                for (label, key, what) in
                    [("Home", "views:Home", "Home"), ("Fit", "views:Fit", "Fit")]
                {
                    let b = crate::dialogshell::secondary_button(ui, label, true);
                    if crate::tips::on(b, key, label, None).clicked() {
                        run = Some(what);
                    }
                }
                let c = data.home.is_some();
                let b = crate::dialogshell::secondary_button(ui, "Set home", true);
                if crate::tips::on(b, "views:Set home", "Set home", None).clicked() {
                    send.push((
                        "view.set_home",
                        json!({"doc": doc, "camera": camera_args(&current)}),
                    ));
                }
                let b = crate::dialogshell::secondary_button(ui, "Reset home", c);
                if crate::tips::on(b, "views:Reset home", "Reset home", None).clicked() {
                    send.push(("view.set_home", json!({"doc": doc, "clear": true})));
                }
            });
            crate::dialogshell::section(ui, "Saved views");
            if data.rows.is_empty() {
                ui.label(
                    RichText::new("No views are saved in this document yet.")
                        .color(crate::theme::tokens_of(ui).text_muted),
                );
            }
            egui::ScrollArea::vertical()
                .max_height(150.0)
                .show(ui, |ui| {
                    for row in &data.rows {
                        ui.horizontal(|ui| {
                            let chosen = w.chosen.as_deref() == Some(row.name.as_str());
                            let label = if row.user_camera {
                                format!("{} (camera)", row.name)
                            } else {
                                row.name.clone()
                            };
                            let r = crate::theme::paint::selectable_row(ui, chosen, label.clone());
                            let l = format!("View {}", row.name);
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::SelectableLabel,
                                    true,
                                    chosen,
                                    l.clone(),
                                )
                            });
                            if crate::tips::on(r, "views:Choose", &row.name, None).clicked() {
                                w.chosen = Some(row.name.clone());
                                w.rename = row.name.clone();
                            }
                        });
                    }
                });
            if let Some(row) = w
                .chosen
                .as_ref()
                .and_then(|n| data.rows.iter().find(|r| &r.name == n))
            {
                ui.horizontal_wrapped(|ui| {
                    let l = format!("Restore {}", row.name);
                    let b = ui.button("Restore");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, l.clone()));
                    if crate::tips::on(b, "views:Restore", "Restore", None).clicked() {
                        go = Some(row.camera);
                    }
                    let l = format!("Make {} the home view", row.name);
                    let b = ui.button("Make home");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, l.clone()));
                    if crate::tips::on(b, "views:Make home", "Make home", None).clicked() {
                        send.push(("view.set_home", json!({"doc": doc, "name": row.name})));
                    }
                    let l = format!("Delete {}", row.name);
                    let b = ui.button("Delete");
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, l.clone()));
                    if crate::tips::on(b, "views:Delete", "Delete", None).clicked() {
                        send.push(("view.delete", json!({"doc": doc, "name": row.name})));
                        w.chosen = None;
                    }
                });
                ui.horizontal(|ui| {
                    let t = ui.add(egui::TextEdit::singleline(&mut w.rename).desired_width(150.0));
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "New name of the view")
                    });
                    crate::tips::on(t, "views:Rename field", "New name", None);
                    let can = !w.rename.trim().is_empty() && w.rename.trim() != row.name;
                    let b = ui.add_enabled(can, egui::Button::new("Rename"));
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, can, "Rename the view")
                    });
                    if crate::tips::on(b, "views:Rename", "Rename", None).clicked() {
                        send.push((
                            "view.rename",
                            json!({"doc": doc, "name": row.name, "new_name": w.rename.trim()}),
                        ));
                        w.chosen = Some(w.rename.trim().to_owned());
                    }
                });
            }
            crate::dialogshell::section(ui, "Save the view on the screen");
            ui.horizontal(|ui| {
                let t = ui.add(egui::TextEdit::singleline(&mut w.save_name).desired_width(150.0));
                t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Name of the view to save"));
                crate::tips::on(t, "views:Name", "Name", None);
                let can = !w.save_name.trim().is_empty();
                let b = ui.add_enabled(can, egui::Button::new("Save view"));
                b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Save the view"));
                if crate::tips::on(b, "views:Save", "Save view", None).clicked() {
                    send.push((
                        "view.save",
                        json!({"doc": doc, "name": w.save_name.trim(), "camera": camera_args(&current)}),
                    ));
                    w.chosen = Some(w.save_name.trim().to_owned());
                    w.save_name.clear();
                }
            });
            crate::dialogshell::section(ui, "User camera");
            camera_form(ui, &mut w.cam, &current);
            let b = ui.button("Make camera");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Make the camera"));
            if crate::tips::on(b, "views:Make camera", "Make camera", None).clicked() {
                match camera_form_args(&w.cam) {
                    Ok(mut a) => {
                        a["doc"] = json!(doc);
                        w.chosen = Some(w.cam.name.trim().to_owned());
                        send.push(("view.camera_create", a));
                        w.error = None;
                    }
                    Err(e) => w.error = Some(e),
                }
            }
            if let Some(e) = &w.error {
                ui.colored_label(crate::theme::tokens_of(ui).danger, e.as_str());
            }
            crate::dialogshell::footer(ui, None, |ui| {
                let c = crate::dialogshell::secondary_button(ui, "Close", true);
                if crate::tips::on(c, "views:Close", "Close", None).clicked() {
                    close = true;
                }
            });
        });
        if shown.closed {
            close = true;
        }
        if let Some(l) = &self.live {
            for (n, a) in send {
                l.command(n, a);
            }
        }
        if close {
            w.open = false;
        }
        self.saved_views = w;
        if let Some(c) = go {
            self.views_go(ctx, i, c);
        }
        if let Some(name) = run {
            self.run_command(name);
        }
    }
}

/// The boxes of the user camera.
fn camera_form(ui: &mut egui::Ui, f: &mut CamForm, current: &OrbitCamera) {
    ui.horizontal(|ui| {
        ui.label("Name");
        let t = ui.add(egui::TextEdit::singleline(&mut f.name).desired_width(150.0));
        t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Name of the camera"));
        crate::tips::on(t, "views:Camera name", "Name", None);
    });
    for (label, key, boxes) in [
        ("Eye", "views:Eye", &mut f.eye),
        ("Target", "views:Target", &mut f.target),
    ] {
        ui.horizontal(|ui| {
            ui.label(label);
            for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                let t = ui.add(egui::TextEdit::singleline(&mut boxes[k]).desired_width(56.0));
                let l = format!("{label} {axis}");
                t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, l.clone()));
                crate::tips::on(t, key, label, None);
            }
            ui.label("mm");
        });
    }
    ui.horizontal(|ui| {
        ui.label("Field of view");
        let t = ui.add(egui::TextEdit::singleline(&mut f.fov).desired_width(48.0));
        t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Field of view"));
        crate::tips::on(t, "views:Field of view", "Field of view", None);
        ui.label("deg");
        let c = crate::theme::paint::checkbox(ui, &mut f.perspective, "Perspective");
        c.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, f.perspective, "Perspective")
        });
        crate::tips::on(c, "views:Perspective", "Perspective", None);
    });
    let b = ui.button("Use the view on the screen");
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Use the view on the screen"));
    if crate::tips::on(b, "views:Use screen", "Use the view on the screen", None).clicked() {
        let eye = current.eye();
        f.eye = eye.map(short);
        f.target = current.target.map(short);
        f.fov = short(current.fov_deg);
        f.perspective = current.perspective;
    }
}
