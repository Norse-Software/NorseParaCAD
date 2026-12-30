//! The Timeline window of the animation: every track in a row grouped as the model of
//! `anim.timeline` gives it (cameras, lights, parts, parameters, sculpt), with a diamond for each
//! key, the cameras of the film and where the film cuts from one to the next. A key is chosen by
//! its diamond; its easing, time, copies and removal, and the options of its track (smooth path,
//! constant speed) are changed with the commands `anim.key_easing`, `anim.key_move`,
//! `anim.key_copy`, `anim.keys_shift`, `anim.keys_remove` and `anim.track_set`. Cuts are made
//! with `anim.cut_set` and `anim.cut_remove`, cameras renamed with `anim.camera_rename`. New
//! kinds of keys (a named camera, a part shown, its opacity and place) are put in at the time of
//! the Animate window.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::animui::{EASINGS, nice};
use crate::sculptwin::parse_number;
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "anim_timeline_window";

/// What a new key can point at here: what the person reads, and the `kind` of the command.
pub const NEW_KINDS: &[(&str, &str)] = &[
    ("Named camera (the view now)", "named_camera"),
    ("Part shown or hidden", "component_visible"),
    ("Part opacity", "component_opacity"),
    ("Part place", "component_place"),
];

/// The width of the label column and the diamond area of the strip.
const LABEL_W: f32 = 120.0;
const ROW_H: f32 = 18.0;

#[derive(Debug, Clone, PartialEq)]
pub struct KeyRef {
    pub target: Value,
    pub time: f64,
    pub row: usize,
}

pub struct TlUi {
    pub open: bool,
    /// What `anim.timeline` answered.
    pub model: Option<Value>,
    pub asked: bool,
    pub sel: Option<KeyRef>,
    pub time_text: String,
    pub shift_text: String,
    pub rename_to: String,
    /// The camera chosen for a cut: 0 is the main camera, then the named ones.
    pub cut_camera: usize,
    pub new_kind: usize,
    pub new_name: String,
    pub new_value: String,
    pub new_pos: [String; 3],
    pub new_angle: String,
    /// Where the strip painted each diamond: (row, time, x, y). For tests.
    pub drawn: Vec<(usize, f64, f32)>,
}

impl Default for TlUi {
    fn default() -> Self {
        TlUi {
            open: false,
            model: None,
            asked: false,
            sel: None,
            time_text: String::new(),
            shift_text: "0.5".into(),
            rename_to: String::new(),
            cut_camera: 0,
            new_kind: 0,
            new_name: String::new(),
            new_value: "1".into(),
            new_pos: ["0".into(), "0".into(), "0".into()],
            new_angle: "0".into(),
            drawn: Vec::new(),
        }
    }
}

/// The names of the cameras of an animation (`anim.get` has them).
pub fn camera_names(anim: &Option<Value>) -> Vec<String> {
    anim.as_ref()
        .and_then(|a| a["cameras"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str().map(str::to_owned))
        .collect()
}

/// The `target` of a new key from what the window says: `None` when the name is missing.
pub fn new_target(kind: usize, name: &str) -> Option<Value> {
    let (_, k) = NEW_KINDS[kind.min(NEW_KINDS.len() - 1)];
    let n = name.trim();
    if n.is_empty() {
        return None;
    }
    Some(json!({"kind": k, "name": n}))
}

/// The value of a new key for a part: shown (1) or hidden (0), opacity, or a place.
pub fn new_value(kind: usize, value: &str, pos: &[String; 3], angle: &str) -> Option<Value> {
    match NEW_KINDS[kind.min(NEW_KINDS.len() - 1)].1 {
        "component_visible" => parse_number(value)
            .filter(|v| *v == 0.0 || *v == 1.0)
            .map(|v| json!(v)),
        "component_opacity" => parse_number(value)
            .filter(|v| (0.05..=1.0).contains(v))
            .map(|v| json!(v)),
        "component_place" => {
            let p: Option<Vec<f64>> = pos.iter().map(|s| parse_number(s)).collect();
            let a = parse_number(angle)?;
            Some(json!({"position": p?, "axis": [0.0, 0.0, 1.0], "angle_deg": a}))
        }
        _ => None,
    }
}

fn field(ui: &mut egui::Ui, text: &mut String, width: f32, name: &str, key: &str) {
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(width));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    crate::tips::on(r, key, name, None);
}

fn button(ui: &mut egui::Ui, label: &str, key: &str, why_not: Option<&str>) -> bool {
    let enabled = why_not.is_none();
    let r = ui.add_enabled(enabled, egui::Button::new(label));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    crate::tips::on(r, key, label, why_not).clicked()
}

impl Shell {
    pub fn anim_timeline_open(&mut self) {
        self.anim.tl.open = true;
        self.anim.tl.asked = false;
    }

    fn tl_send(&mut self, name: &str, args: Value) {
        let mut a = match &self.anim.current {
            Some(n) => json!({"animation": n}),
            None => json!({}),
        };
        for (k, v) in args.as_object().into_iter().flatten() {
            a[k] = v.clone();
        }
        self.anim_send(name, a);
    }

    /// The answers of the commands this window sends; the timeline is asked again after each.
    pub fn tl_answered(&mut self, name: &str, r: &Value) -> bool {
        match name {
            "anim.timeline" => {
                self.anim.tl.model = Some(r.clone());
                // a chosen key that is gone (moved, removed) is not chosen any more
                if let Some(k) = self.anim.tl.sel.clone() {
                    let here =
                        r["rows"].as_array().into_iter().flatten().any(|row| {
                            row["target"] == k.target
                                && row["keys"].as_array().into_iter().flatten().any(|x| {
                                    (x["time"].as_f64().unwrap_or(-1.0) - k.time).abs() < 1e-6
                                })
                        });
                    if !here {
                        self.anim.tl.sel = None;
                    }
                }
                true
            }
            "anim.key_easing" | "anim.key_copy" | "anim.keys_shift" | "anim.keys_remove"
            | "anim.track_set" | "anim.cut_set" | "anim.cut_remove" | "anim.camera_rename" => {
                self.anim.note = Some(
                    match name {
                        "anim.key_easing" => "Easing changed",
                        "anim.key_copy" => "Key copied",
                        "anim.keys_shift" => "Keys moved",
                        "anim.keys_remove" => "Keys taken away",
                        "anim.track_set" => "Track options changed",
                        "anim.cut_set" => "Cut put in",
                        "anim.cut_remove" => "Cut taken away",
                        _ => "Camera renamed",
                    }
                    .to_owned(),
                );
                self.anim_refresh();
                true
            }
            _ => false,
        }
    }

    /// Ask for the timeline model (when the window is open and nothing waits).
    pub fn tl_ask(&mut self) {
        if self.anim.tl.open && self.anim.current.is_some() {
            self.tl_send("anim.timeline", json!({}));
        }
    }

    /// The window.
    pub fn anim_timeline_ui(&mut self, ctx: &egui::Context) {
        if !self.anim.tl.open {
            return;
        }
        if !self.anim.tl.asked && self.anim.current.is_some() && self.anim.pending == 0 {
            self.anim.tl.asked = true;
            self.tl_ask();
        }
        let mut tl = std::mem::take(&mut self.anim.tl);
        let anim = self.anim.anim.clone();
        let cams = camera_names(&anim);
        let time = self.anim.time;
        let screen = ctx.content_rect();
        let mut calls: Vec<(&'static str, Value)> = Vec::new();
        let mut set_time: Option<f64> = None;
        let mut key_new: Option<(Value, Value)> = None;
        let mut close = false;
        egui::Window::new("Timeline")
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 40.0).clamp(300.0, 600.0));
                let room = (screen.height() - 150.0).clamp(120.0, 520.0);
                egui::ScrollArea::vertical()
                    .id_salt("anim_timeline_scroll")
                    .max_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let Some(model) = tl.model.clone() else {
                            ui.label(RichText::new("Asking for the timeline...").weak());
                            return;
                        };
                        strip(ui, &mut tl, &model, time, &mut set_time);
                        key_panel(ui, &mut tl, &model, &mut calls, time);
                        ui.separator();
                        cameras_panel(ui, &mut tl, &model, &cams, time, &mut calls);
                        ui.separator();
                        new_key_panel(ui, &mut tl, &mut key_new);
                    });
                if let Some(e) = &self.anim.error {
                    ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                } else if let Some(n) = &self.anim.note {
                    ui.label(RichText::new(n).weak());
                }
                if button(ui, "Close", "tl:Close", None) {
                    close = true;
                }
            });
        self.anim.tl = tl;
        if close {
            self.anim.tl.open = false;
        }
        if let Some(t) = set_time {
            self.anim.time = t;
            self.anim.time_text = nice(t);
        }
        if let Some((target, value)) = key_new {
            if value.is_null() {
                self.tl_key_named_camera(target["name"].as_str().unwrap_or(""));
            } else {
                let mut args = json!({"target": target, "time": time, "value": value});
                args["easing"] = json!(EASINGS[self.anim.easing].1);
                self.tl_send("anim.key_set", args);
            }
        }
        for (n, a) in calls {
            self.tl_send(n, a);
        }
    }

    /// A named camera key from the view in front (the button of the window).
    pub fn tl_key_named_camera(&mut self, name: &str) {
        let Some(d) = self.docs.get(self.active) else {
            return;
        };
        let cam = d.camera.camera(1.0, 2.0);
        let mut args = json!({
            "target": {"kind": "named_camera", "name": name.trim()},
            "time": self.anim.time,
            "value": crate::renderui::camera_json(&cam),
            "easing": EASINGS[self.anim.easing].1,
        });
        if self.anim.orbit {
            args["value"]["path"] = json!("orbit");
        }
        self.tl_send("anim.key_set", args);
    }
}

fn strip(ui: &mut egui::Ui, tl: &mut TlUi, model: &Value, time: f64, set_time: &mut Option<f64>) {
    let duration = model["duration"].as_f64().unwrap_or(1.0).max(0.001);
    let rows = model["rows"].as_array().cloned().unwrap_or_default();
    let groups = model["groups"].as_array().cloned().unwrap_or_default();
    let t = crate::theme::tokens_of(ui);
    tl.drawn.clear();
    if rows.is_empty() {
        ui.label(
            RichText::new("No keys yet: put keys in with the Animate window or below.").weak(),
        );
    }
    let width = ui.available_width();
    let area_w = (width - LABEL_W - 8.0).max(120.0);
    // the camera spans: who is seen from when
    let spans = model["camera_spans"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !spans.is_empty() {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, ROW_H), egui::Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            "Seen from",
            egui::FontId::proportional(11.0),
            t.text_muted,
        );
        for s in &spans {
            let (a, b) = (
                s["from"].as_f64().unwrap_or(0.0),
                s["to"].as_f64().unwrap_or(0.0),
            );
            let x0 = rect.left() + LABEL_W + area_w * (a / duration) as f32;
            let x1 = rect.left() + LABEL_W + area_w * (b / duration) as f32;
            let r = egui::Rect::from_min_max(
                egui::pos2(x0, rect.top() + 2.0),
                egui::pos2(x1.max(x0 + 2.0), rect.bottom() - 2.0),
            );
            ui.painter().rect_filled(r, 2.0, t.accent_soft);
            ui.painter().rect_stroke(
                r,
                2.0,
                egui::Stroke::new(1.0, t.border_strong),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                r.left_center() + egui::vec2(3.0, 0.0),
                egui::Align2::LEFT_CENTER,
                s["label"].as_str().unwrap_or(""),
                egui::FontId::proportional(10.0),
                t.text,
            );
        }
    }
    let mut last_group = String::new();
    for (ri, row) in rows.iter().enumerate() {
        let g = row["group"].as_str().unwrap_or("").to_owned();
        if g != last_group {
            let title = groups
                .iter()
                .find(|x| x[0].as_str() == Some(&g))
                .and_then(|x| x[1].as_str())
                .unwrap_or("");
            ui.label(RichText::new(title).strong());
            last_group = g;
        }
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, ROW_H), egui::Sense::click());
        let label = row["label"].as_str().unwrap_or("").to_owned();
        let opts = &row["options"];
        let mut tag = String::new();
        if opts["smooth"] == json!(true) {
            tag.push_str(" ~");
        }
        if opts["constant_speed"] == json!(true) {
            tag.push_str(" =");
        }
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            format!("{label}{tag}"),
            egui::FontId::proportional(11.0),
            t.text,
        );
        let lane = egui::Rect::from_min_max(
            egui::pos2(rect.left() + LABEL_W, rect.top() + 2.0),
            egui::pos2(rect.left() + LABEL_W + area_w, rect.bottom() - 2.0),
        );
        ui.painter().rect_filled(lane, 2.0, t.well);
        // a click on the lane puts the time there
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
            && lane.contains(p)
        {
            let f = f64::from((p.x - lane.left()) / lane.width());
            *set_time = Some((f * duration).clamp(0.0, duration));
        }
        let playhead = lane.left() + lane.width() * (time / duration).clamp(0.0, 1.0) as f32;
        ui.painter().line_segment(
            [
                egui::pos2(playhead, rect.top()),
                egui::pos2(playhead, rect.bottom()),
            ],
            egui::Stroke::new(1.0, t.danger),
        );
        for k in row["keys"].as_array().into_iter().flatten() {
            let kt = k["time"].as_f64().unwrap_or(0.0);
            let x = lane.left() + lane.width() * (kt / duration) as f32;
            let c = egui::pos2(x, lane.center().y);
            let hit = egui::Rect::from_center_size(c, egui::vec2(12.0, ROW_H));
            let sel = tl
                .sel
                .as_ref()
                .is_some_and(|s| s.target == row["target"] && (s.time - kt).abs() < 1e-6);
            let r = ui.interact(
                hit,
                ui.id().with(("tlkey", ri, (kt * 1e6) as i64)),
                egui::Sense::click(),
            );
            let name = format!("Key {label} at {} s", nice(kt));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
            let r = crate::tips::on(r, "tl:Key", &name, None);
            if r.clicked() {
                tl.sel = Some(KeyRef {
                    target: row["target"].clone(),
                    time: kt,
                    row: ri,
                });
                tl.time_text = nice(kt);
            }
            let d = 5.0;
            let pts = vec![
                egui::pos2(c.x, c.y - d),
                egui::pos2(c.x + d, c.y),
                egui::pos2(c.x, c.y + d),
                egui::pos2(c.x - d, c.y),
            ];
            ui.painter().add(egui::Shape::convex_polygon(
                pts,
                if sel { t.accent } else { t.text_muted },
                egui::Stroke::new(1.0, t.border_strong),
            ));
            tl.drawn.push((ri, kt, x));
        }
    }
}

fn key_panel(
    ui: &mut egui::Ui,
    tl: &mut TlUi,
    model: &Value,
    calls: &mut Vec<(&'static str, Value)>,
    time: f64,
) {
    let Some(sel) = tl.sel.clone() else {
        ui.label(RichText::new("Click a diamond to work on that key.").weak());
        return;
    };
    let row = model["rows"]
        .as_array()
        .and_then(|r| r.get(sel.row))
        .cloned()
        .unwrap_or(Value::Null);
    let key = row["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|k| (k["time"].as_f64().unwrap_or(-1.0) - sel.time).abs() < 1e-6)
        .cloned()
        .unwrap_or(Value::Null);
    ui.separator();
    ui.label(
        RichText::new(format!(
            "{} at {} s (picture {}): {}",
            row["label"].as_str().unwrap_or(""),
            nice(sel.time),
            key["frame"].as_u64().unwrap_or(0),
            key["summary"].as_str().unwrap_or("")
        ))
        .strong(),
    );
    ui.horizontal(|ui| {
        ui.label("Easing");
        let cur = key["easing"].as_str().unwrap_or("linear");
        let mut pick = None;
        let r = egui::ComboBox::from_id_salt("tl_easing")
            .selected_text(
                EASINGS
                    .iter()
                    .find(|(_, w)| *w == cur)
                    .map_or("Linear", |(n, _)| n),
            )
            .show_ui(ui, |ui| {
                for (n, w) in EASINGS {
                    if ui.selectable_label(*w == cur, *n).clicked() {
                        pick = Some(*w);
                    }
                }
            });
        let r = crate::tips::on(r.response, "tl:Easing", "Chosen key easing", None);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Chosen key easing"));
        if let Some(w) = pick {
            calls.push((
                "anim.key_easing",
                json!({"target": sel.target, "time": sel.time, "easing": w}),
            ));
        }
        if button(ui, "Remove key", "tl:Remove key", None) {
            calls.push((
                "anim.keys_remove",
                json!({"keys": [{"target": sel.target, "time": sel.time}]}),
            ));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Time (s)");
        field(ui, &mut tl.time_text, 54.0, "Key new time", "tl:Key time");
        let t = parse_number(&tl.time_text).filter(|t| *t >= 0.0);
        let why = t.is_none().then_some("Type a time in seconds");
        if button(ui, "Move key", "tl:Move key", why)
            && let Some(t) = t
        {
            calls.push((
                "anim.key_move",
                json!({"target": sel.target, "from": sel.time, "to": t}),
            ));
        }
        if button(ui, "Copy key", "tl:Copy key", why)
            && let Some(t) = t
        {
            calls.push((
                "anim.key_copy",
                json!({"target": sel.target, "from": sel.time, "to": t}),
            ));
        }
        if button(ui, "Copy to time now", "tl:Copy here", None) {
            calls.push((
                "anim.key_copy",
                json!({"target": sel.target, "from": sel.time, "to": time}),
            ));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Shift by (s)");
        field(ui, &mut tl.shift_text, 54.0, "Shift seconds", "tl:Shift by");
        let by = parse_number(&tl.shift_text);
        let why = by.is_none().then_some("Type seconds, - for earlier");
        if button(ui, "Shift this row", "tl:Shift row", why)
            && let Some(by) = by
        {
            let keys: Vec<Value> = row["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|k| json!({"target": sel.target, "time": k["time"]}))
                .collect();
            calls.push(("anim.keys_shift", json!({"keys": keys, "by": by})));
        }
    });
    // the options of the track
    let kind = sel.target["kind"].as_str().unwrap_or("");
    let can_speed = matches!(
        kind,
        "camera" | "named_camera" | "light_point" | "component_place"
    );
    let opts = &row["options"];
    let mut smooth = opts["smooth"] == json!(true);
    let mut speed = opts["constant_speed"] == json!(true);
    ui.horizontal(|ui| {
        let r = crate::theme::paint::checkbox(ui, &mut smooth, "Smooth path");
        let on = smooth;
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Smooth path"));
        let changed_s = r.changed();
        crate::tips::on(r, "tl:Smooth", "Smooth path", None);
        let r = crate::theme::paint::check_enabled(ui, can_speed, egui::Checkbox::new(&mut speed, "Constant speed"));
        let on = speed;
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, can_speed, on, "Constant speed"));
        let changed_c = r.changed();
        crate::tips::on(r, "tl:Constant speed", "Constant speed", (!can_speed).then_some("Only a camera, a lamp or a part's place has a path"));
        if changed_s || changed_c {
            calls.push((
                "anim.track_set",
                json!({"target": sel.target, "smooth": smooth, "constant_speed": speed && can_speed}),
            ));
        }
    });
}

fn cameras_panel(
    ui: &mut egui::Ui,
    tl: &mut TlUi,
    model: &Value,
    cams: &[String],
    time: f64,
    calls: &mut Vec<(&'static str, Value)>,
) {
    ui.label(RichText::new("Cameras and cuts").strong());
    let cuts = model["cuts"].as_array().cloned().unwrap_or_default();
    for c in &cuts {
        ui.horizontal(|ui| {
            let t = c["time"].as_f64().unwrap_or(0.0);
            ui.label(format!(
                "Cut at {} s to {}",
                nice(t),
                c["camera"].as_str().unwrap_or("the main camera")
            ));
            let name = format!("Remove cut at {} s", nice(t));
            if button(ui, &name, "tl:Remove cut", None) {
                calls.push(("anim.cut_remove", json!({"time": t})));
            }
        });
    }
    ui.horizontal(|ui| {
        let mut items: Vec<String> = vec!["Main camera".into()];
        items.extend(cams.iter().cloned());
        tl.cut_camera = tl.cut_camera.min(items.len() - 1);
        let r = egui::ComboBox::from_id_salt("tl_cut_camera")
            .selected_text(items[tl.cut_camera].clone())
            .show_ui(ui, |ui| {
                for (i, n) in items.iter().enumerate() {
                    ui.selectable_value(&mut tl.cut_camera, i, n);
                }
            });
        let r = crate::tips::on(r.response, "tl:Cut camera", "Camera to cut to", None);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Camera to cut to"));
        if button(ui, "Cut here", "tl:Cut here", None) {
            let mut a = json!({"time": time});
            if tl.cut_camera > 0 {
                a["camera"] = json!(items[tl.cut_camera]);
            }
            calls.push(("anim.cut_set", a));
        }
    });
    if !cams.is_empty() {
        ui.horizontal(|ui| {
            ui.label("Rename");
            let from = cams[tl.cut_camera.saturating_sub(1).min(cams.len() - 1)].clone();
            ui.label(RichText::new(&from).strong());
            ui.label("to");
            field(
                ui,
                &mut tl.rename_to,
                100.0,
                "New camera name",
                "tl:Rename to",
            );
            let ok = !tl.rename_to.trim().is_empty();
            let why = (!ok).then_some("Type the new name");
            if button(ui, "Rename camera", "tl:Rename", why) {
                calls.push((
                    "anim.camera_rename",
                    json!({"from": from, "to": tl.rename_to.trim()}),
                ));
            }
        });
    }
}

fn new_key_panel(ui: &mut egui::Ui, tl: &mut TlUi, key_new: &mut Option<(Value, Value)>) {
    ui.label(RichText::new("New key at the time of the Animate window").strong());
    ui.horizontal(|ui| {
        let r = egui::ComboBox::from_id_salt("tl_new_kind")
            .selected_text(NEW_KINDS[tl.new_kind.min(NEW_KINDS.len() - 1)].0)
            .show_ui(ui, |ui| {
                for (i, (n, _)) in NEW_KINDS.iter().enumerate() {
                    ui.selectable_value(&mut tl.new_kind, i, *n);
                }
            });
        let r = crate::tips::on(r.response, "tl:New kind", "New key kind", None);
        r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "New key kind"));
        ui.label("Name");
        field(ui, &mut tl.new_name, 90.0, "New key name", "tl:New name");
    });
    let kind = NEW_KINDS[tl.new_kind.min(NEW_KINDS.len() - 1)].1;
    ui.horizontal(|ui| match kind {
        "component_visible" | "component_opacity" => {
            ui.label(if kind == "component_visible" {
                "1 shown, 0 hidden"
            } else {
                "Opacity"
            });
            field(ui, &mut tl.new_value, 50.0, "New key value", "tl:New value");
        }
        "component_place" => {
            for (i, l) in ["x", "y", "z"].iter().enumerate() {
                ui.label(*l);
                field(
                    ui,
                    &mut tl.new_pos[i],
                    50.0,
                    &format!("New key position {l}"),
                    "tl:New position",
                );
            }
            ui.label("turn");
            field(ui, &mut tl.new_angle, 44.0, "New key turn", "tl:New turn");
        }
        _ => {
            ui.label(RichText::new("The camera of the 3D view is put in.").weak());
        }
    });
    let target = new_target(tl.new_kind, &tl.new_name);
    let value = if kind == "named_camera" {
        Some(Value::Null)
    } else {
        new_value(tl.new_kind, &tl.new_value, &tl.new_pos, &tl.new_angle)
    };
    let why = match (&target, &value) {
        (None, _) => Some("Type the name"),
        (_, None) => Some("The value is not right"),
        _ => None,
    };
    if button(ui, "Put key", "tl:Put key", why)
        && let (Some(t), Some(v)) = (target, value)
    {
        *key_new = Some((t, v));
    }
}
