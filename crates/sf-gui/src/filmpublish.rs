//! The Publish window: a thumbnail with a title on it, a publishing preset (size, frames a second,
//! encoder and bitrates the large video sites ask for) and a description with chapters, all made
//! as files beside the film. Nothing is uploaded. The window asks `video.thumbnail`,
//! `video.publish_preset` and `video.description`; what it shows is what they answer.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::sculptwin::parse_number;
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "film_publish_window";

/// Where the picture of the thumbnail comes from: what the person reads.
pub const SOURCES: &[&str] = &["Frames folder", "Picture file", "Film at a time"];
/// Where the title sits: what the person reads, and the word.
pub const POSITIONS: &[(&str, &str)] =
    &[("Bottom", "bottom"), ("Centre", "center"), ("Top", "top")];
/// How the picture fills the thumbnail.
pub const FITS: &[(&str, &str)] = &[
    ("Fill, cut the edges", "cover"),
    ("Whole picture, black bars", "contain"),
];

pub struct PublishUi {
    pub open: bool,
    /// The film (empty: the last film made, else the Render window's file).
    pub film: String,
    /// The presets `video.publish_preset` listed: (name, label, note).
    pub presets: Vec<(String, String, String)>,
    pub preset: usize,
    pub asked: bool,
    pub preset_note: Option<String>,
    /// The settings the last `set` answered (for the Render window).
    pub settings: Option<Value>,
    pub source: usize,
    pub source_text: String,
    pub time_text: String,
    pub title: String,
    pub subtitle: String,
    pub position: usize,
    pub fit: usize,
    pub width_text: String,
    pub height_text: String,
    pub thumb_out: String,
    pub replace: bool,
    pub thumb_note: Option<String>,
    pub thumb_result: Option<Value>,
    pub texture: Option<egui::TextureHandle>,
    pub summary: String,
    pub chapters: String,
    pub with_parts: bool,
    pub with_params: bool,
    pub description: Option<String>,
    pub error: Option<String>,
    pub last_args: Option<Value>,
    pub answers: u64,
}

impl Default for PublishUi {
    fn default() -> Self {
        PublishUi {
            open: false,
            film: String::new(),
            presets: Vec::new(),
            preset: 0,
            asked: false,
            preset_note: None,
            settings: None,
            source: 0,
            source_text: String::new(),
            time_text: "0".into(),
            title: String::new(),
            subtitle: String::new(),
            position: 0,
            fit: 0,
            width_text: "1280".into(),
            height_text: "720".into(),
            thumb_out: String::new(),
            replace: false,
            thumb_note: None,
            thumb_result: None,
            texture: None,
            summary: String::new(),
            chapters: String::new(),
            with_parts: true,
            with_params: false,
            description: None,
            error: None,
            last_args: None,
            answers: 0,
        }
    }
}

/// The chapter lines of a box: each is `time title` (`1:15 The motor`, or seconds). The time stays
/// as typed: the command reads both forms.
pub fn chapter_lines(text: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.splitn(2, char::is_whitespace);
        let at = it.next().unwrap_or("");
        let title = it.next().map(str::trim).filter(|t| !t.is_empty());
        let Some(title) = title else {
            return Err(format!(
                "Chapter line {}: write the time, then the title.",
                n + 1
            ));
        };
        let start = match parse_number(at) {
            Some(s) if !at.contains(':') => json!(s),
            _ => json!(at),
        };
        out.push(json!({"start": start, "title": title}));
    }
    Ok(out)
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

fn combo(ui: &mut egui::Ui, id: &str, name: &str, key: &str, items: &[&str], cur: &mut usize) {
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text(items.get(*cur).copied().unwrap_or(""))
        .show_ui(ui, |ui| {
            for (i, it) in items.iter().enumerate() {
                ui.selectable_value(cur, i, *it);
            }
        });
    let r = crate::tips::on(r.response, key, name, None);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, name));
}

impl Shell {
    pub fn film_publish_open(&mut self) {
        self.video.publish.open = true;
        // both stand in the middle of the window: one at a time (what was typed is kept)
        self.video.edit.open = false;
    }

    /// The film the window works on: what is typed, else the last film made, else the file the
    /// Render window would write.
    pub fn publish_film(&self) -> String {
        let p = &self.video.publish;
        if !p.film.trim().is_empty() {
            return self.export_path(p.film.trim()).display().to_string();
        }
        if let Some((path, ..)) = &self.video.result {
            return path.clone();
        }
        self.video_output()
    }

    fn publish_send(&mut self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args.clone());
            self.video.publish.last_args = Some(args);
            self.video.publish.error = None;
        } else {
            self.video.publish.error = Some("Open a part or an assembly first.".into());
        }
    }

    fn publish_thumbnail_args(&self) -> Result<Value, String> {
        let p = &self.video.publish;
        let film = self.publish_film();
        let w = parse_number(&p.width_text).filter(|v| (16.0..=7680.0).contains(v));
        let h = parse_number(&p.height_text).filter(|v| (16.0..=7680.0).contains(v));
        let (Some(w), Some(h)) = (w, h) else {
            return Err("The thumbnail size must be numbers from 16 to 7680.".into());
        };
        let out = if p.thumb_out.trim().is_empty() {
            std::path::Path::new(&film)
                .with_extension("thumbnail.png")
                .display()
                .to_string()
        } else {
            self.export_path(p.thumb_out.trim()).display().to_string()
        };
        let mut a = json!({
            "output": out, "width": w as u32, "height": h as u32,
            "fit": FITS[p.fit.min(1)].1, "position": POSITIONS[p.position.min(2)].1,
            "overwrite": p.replace, "sidecar_for": film,
        });
        match p.source {
            0 => {
                let f = if p.source_text.trim().is_empty() {
                    self.frames_folder()
                } else {
                    p.source_text.trim().to_owned()
                };
                a["frames_dir"] = json!(f);
            }
            1 => {
                if p.source_text.trim().is_empty() {
                    return Err("Type the path of the picture file.".into());
                }
                a["image"] = json!(p.source_text.trim());
            }
            _ => {
                let t = parse_number(&p.time_text)
                    .filter(|t| *t >= 0.0)
                    .ok_or("The time must be a number of seconds.")?;
                a["video"] = json!(if p.source_text.trim().is_empty() {
                    film
                } else {
                    p.source_text.trim().to_owned()
                });
                a["time"] = json!(t);
            }
        }
        if !p.title.trim().is_empty() {
            a["title"] = json!(p.title.trim());
        }
        if !p.subtitle.trim().is_empty() {
            a["subtitle"] = json!(p.subtitle.trim());
        }
        Ok(a)
    }

    fn publish_description_args(&self) -> Result<Value, String> {
        let p = &self.video.publish;
        let mut a = json!({
            "video": self.publish_film(), "write": true, "summary": p.summary.trim(),
            "include_parts": p.with_parts, "include_parameters": p.with_params,
        });
        if !p.title.trim().is_empty() {
            a["title"] = json!(p.title.trim());
        }
        let ch = chapter_lines(&p.chapters)?;
        if !ch.is_empty() {
            a["chapters"] = json!(ch);
        }
        Ok(a)
    }

    /// Put the settings of the chosen preset in the film part of the Render window.
    pub fn publish_use_in_render(&mut self) {
        let Some(s) = self.video.publish.settings.clone() else {
            return;
        };
        let size = match (s["width"].as_u64(), s["height"].as_u64()) {
            (Some(w), Some(h)) => Some((w as u32, h as u32)),
            _ => None,
        };
        self.video.size = crate::filmpresets::size_index(size);
        self.video.format =
            crate::filmpresets::format_index(s["container"].as_str().unwrap_or("mp4"));
        self.video.fps_text = s["fps"]
            .as_f64()
            .map(crate::animui::nice)
            .unwrap_or_default();
        let choices = self.video_choices();
        self.video.encoder = s["codec"]
            .as_str()
            .and_then(|c| {
                choices
                    .iter()
                    .position(|(k, _)| *k == c || (c == "h264" && *k == "h264"))
            })
            .map_or(0, |i| i + 1);
        self.video.preset = None;
        self.video.publish.preset_note = Some(match size {
            Some(sz) if crate::videoui::SIZES.iter().any(|(_, k)| *k == Some(sz)) => {
                "Put in the Render window: size, frames a second, format and encoder.".to_owned()
            }
            _ => "Put in the Render window, but its size is not in the list there: the size is left as the pictures.".to_owned(),
        });
    }

    /// The answers of the three publishing commands. `true`: handled.
    pub fn film_publish_answered(
        &mut self,
        name: &str,
        result: &Value,
        ctx: Option<&egui::Context>,
    ) -> bool {
        let ok = result["ok"] == json!(true);
        let msg = result["error"]["message"]
            .as_str()
            .unwrap_or("The command did not work.")
            .to_owned();
        let p = &mut self.video.publish;
        p.answers += 1;
        match name {
            "video.publish_preset" => {
                if !ok {
                    p.error = Some(msg);
                } else {
                    let r = &result["result"];
                    if let Some(list) = r["presets"].as_array() {
                        p.presets = list
                            .iter()
                            .map(|e| {
                                (
                                    e["name"].as_str().unwrap_or("").to_owned(),
                                    e["label"].as_str().unwrap_or("").to_owned(),
                                    e["note"].as_str().unwrap_or("").to_owned(),
                                )
                            })
                            .collect();
                    } else if r["settings"].is_object() {
                        p.settings = Some(r["settings"].clone());
                        p.preset_note = Some("The preset is kept for this film.".into());
                    }
                }
            }
            "video.thumbnail" => {
                if ok {
                    let r = &result["result"];
                    p.thumb_note = Some(format!(
                        "Thumbnail made: {} ({} x {}, text contrast {:.1}).",
                        r["output"].as_str().unwrap_or(""),
                        r["width"].as_u64().unwrap_or(0),
                        r["height"].as_u64().unwrap_or(0),
                        r["contrast"].as_f64().unwrap_or(0.0)
                    ));
                    p.thumb_result = Some(r.clone());
                    p.texture = None;
                    if let (Some(path), Some(ctx)) = (r["output"].as_str(), ctx)
                        && path.ends_with(".png")
                        && let Ok(bytes) = std::fs::read(path)
                        && let Ok(icon) = eframe::icon_data::from_png_bytes(&bytes)
                    {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [icon.width as usize, icon.height as usize],
                            &icon.rgba,
                        );
                        p.texture = Some(ctx.load_texture(
                            "film-thumbnail",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                } else {
                    p.error = Some(msg);
                }
            }
            "video.description" => {
                if ok {
                    p.description = result["result"]["text"].as_str().map(str::to_owned);
                } else {
                    p.error = Some(msg);
                }
            }
            _ => return false,
        }
        true
    }

    /// The window.
    pub fn film_publish_ui(&mut self, ctx: &egui::Context) {
        if !self.video.publish.open {
            return;
        }
        if !self.video.publish.asked && self.live.is_some() {
            self.video.publish.asked = true;
            self.publish_send("video.publish_preset", json!({"action": "list"}));
        }
        // a thumbnail answer carries the file: the texture is made here, where the context is
        if self.video.publish.texture.is_none()
            && let Some(r) = self.video.publish.thumb_result.clone()
            && let Some(path) = r["output"].as_str()
            && path.ends_with(".png")
            && let Ok(bytes) = std::fs::read(path)
            && let Ok(icon) = eframe::icon_data::from_png_bytes(&bytes)
        {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            self.video.publish.texture =
                Some(ctx.load_texture("film-thumbnail", image, egui::TextureOptions::LINEAR));
        }
        let hint_film = self.publish_film();
        let mut p = std::mem::take(&mut self.video.publish);
        let screen = ctx.content_rect();
        let mut send: Vec<(&'static str, Value)> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut use_render = false;
        let mut thumb = false;
        let mut desc = false;
        let mut close = false;
        egui::Window::new("Publish")
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 40.0).clamp(300.0, 560.0));
                let room = (screen.height() - 140.0).clamp(120.0, 520.0);
                egui::ScrollArea::vertical()
                    .id_salt("film_publish_scroll")
                    .max_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Film");
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut p.film)
                                    .desired_width(400.0)
                                    .hint_text(&hint_film),
                            );
                            r.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, "Publish film file")
                            });
                            crate::tips::on(r, "pub:Film file", "Publish film file", None);
                        });
                        ui.separator();
                        ui.label(RichText::new("Preset").strong());
                        ui.horizontal(|ui| {
                            let names: Vec<&str> =
                                p.presets.iter().map(|(_, l, _)| l.as_str()).collect();
                            let mut cur = p.preset;
                            combo(
                                ui,
                                "film_pub_preset",
                                "Publish preset",
                                "pub:Preset",
                                &names,
                                &mut cur,
                            );
                            p.preset = cur;
                            let why = p
                                .presets
                                .is_empty()
                                .then_some("The presets have not come yet");
                            if button(ui, "Keep for this film", "pub:Keep preset", why)
                                && let Some((name, ..)) = p.presets.get(p.preset)
                            {
                                send.push((
                                    "video.publish_preset",
                                    json!({"action": "set", "preset": name, "video": hint_film}),
                                ));
                            }
                            let why = p
                                .settings
                                .is_none()
                                .then_some("Press Keep for this film first");
                            if button(ui, "Use in Render window", "pub:Use preset", why) {
                                use_render = true;
                            }
                        });
                        if let Some((_, _, note)) = p.presets.get(p.preset)
                            && !note.is_empty()
                        {
                            ui.label(RichText::new(note).weak());
                        }
                        if let Some(n) = &p.preset_note {
                            ui.label(RichText::new(n).weak());
                        }
                        ui.separator();
                        ui.label(RichText::new("Thumbnail").strong());
                        egui::Grid::new("film_pub_thumb")
                            .num_columns(2)
                            .show(ui, |ui| {
                                ui.label("Picture from");
                                ui.horizontal(|ui| {
                                    let mut cur = p.source;
                                    combo(
                                        ui,
                                        "film_pub_source",
                                        "Thumbnail source",
                                        "pub:Source",
                                        SOURCES,
                                        &mut cur,
                                    );
                                    p.source = cur;
                                    field(
                                        ui,
                                        &mut p.source_text,
                                        220.0,
                                        "Thumbnail source path",
                                        "pub:Source path",
                                    );
                                    if p.source == 2 {
                                        ui.label("at (s)");
                                        field(
                                            ui,
                                            &mut p.time_text,
                                            44.0,
                                            "Thumbnail time",
                                            "pub:Source time",
                                        );
                                    }
                                });
                                ui.end_row();
                                ui.label("Title");
                                field(ui, &mut p.title, 300.0, "Thumbnail title", "pub:Title");
                                ui.end_row();
                                ui.label("Subtitle");
                                field(
                                    ui,
                                    &mut p.subtitle,
                                    300.0,
                                    "Thumbnail subtitle",
                                    "pub:Subtitle",
                                );
                                ui.end_row();
                                ui.label("Text at");
                                ui.horizontal(|ui| {
                                    let names: Vec<&str> =
                                        POSITIONS.iter().map(|(n, _)| *n).collect();
                                    let mut cur = p.position;
                                    combo(
                                        ui,
                                        "film_pub_pos",
                                        "Thumbnail text place",
                                        "pub:Text place",
                                        &names,
                                        &mut cur,
                                    );
                                    p.position = cur;
                                    let names: Vec<&str> = FITS.iter().map(|(n, _)| *n).collect();
                                    let mut cur = p.fit;
                                    combo(
                                        ui,
                                        "film_pub_fit",
                                        "Thumbnail fit",
                                        "pub:Fit",
                                        &names,
                                        &mut cur,
                                    );
                                    p.fit = cur;
                                });
                                ui.end_row();
                                ui.label("Size");
                                ui.horizontal(|ui| {
                                    field(
                                        ui,
                                        &mut p.width_text,
                                        50.0,
                                        "Thumbnail width",
                                        "pub:Width",
                                    );
                                    ui.label("x");
                                    field(
                                        ui,
                                        &mut p.height_text,
                                        50.0,
                                        "Thumbnail height",
                                        "pub:Height",
                                    );
                                });
                                ui.end_row();
                                ui.label("File");
                                field(
                                    ui,
                                    &mut p.thumb_out,
                                    300.0,
                                    "Thumbnail file",
                                    "pub:Thumbnail file",
                                );
                                ui.end_row();
                            });
                        ui.horizontal(|ui| {
                            let r = crate::theme::paint::checkbox(
                                ui,
                                &mut p.replace,
                                "Replace thumbnail",
                            );
                            let on = p.replace;
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::Checkbox,
                                    true,
                                    on,
                                    "Replace thumbnail",
                                )
                            });
                            crate::tips::on(r, "pub:Replace", "Replace thumbnail", None);
                            if button(ui, "Make thumbnail", "pub:Make thumbnail", None) {
                                thumb = true;
                            }
                        });
                        if let Some(n) = &p.thumb_note {
                            ui.label(RichText::new(n).weak());
                        }
                        if let Some(r) = &p.thumb_result
                            && let Some(ws) = r["warnings"].as_array()
                        {
                            for w in ws.iter().filter_map(Value::as_str) {
                                ui.label(
                                    RichText::new(w).color(crate::theme::tokens_of(ui).warning),
                                );
                            }
                        }
                        if let Some(t) = &p.texture {
                            let w = ui.available_width().min(280.0);
                            let aspect = t.aspect_ratio().max(0.1);
                            ui.image((t.id(), egui::vec2(w, w / aspect)));
                        }
                        ui.separator();
                        ui.label(RichText::new("Description").strong());
                        ui.label("Summary");
                        let r = ui.add(
                            egui::TextEdit::multiline(&mut p.summary)
                                .desired_width(500.0)
                                .desired_rows(2),
                        );
                        r.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "Description summary")
                        });
                        crate::tips::on(r, "pub:Summary", "Description summary", None);
                        ui.label("Chapters: one line each, the time and then the title");
                        let r = ui.add(
                            egui::TextEdit::multiline(&mut p.chapters)
                                .desired_width(500.0)
                                .desired_rows(3),
                        );
                        r.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "Description chapters")
                        });
                        crate::tips::on(r, "pub:Chapters", "Description chapters", None);
                        ui.horizontal(|ui| {
                            let r = crate::theme::paint::checkbox(
                                ui,
                                &mut p.with_parts,
                                "List the parts",
                            );
                            let on = p.with_parts;
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::Checkbox,
                                    true,
                                    on,
                                    "List the parts",
                                )
                            });
                            crate::tips::on(r, "pub:Parts", "List the parts", None);
                            let r = crate::theme::paint::checkbox(
                                ui,
                                &mut p.with_params,
                                "List the parameters",
                            );
                            let on = p.with_params;
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::Checkbox,
                                    true,
                                    on,
                                    "List the parameters",
                                )
                            });
                            crate::tips::on(r, "pub:Parameters", "List the parameters", None);
                            if button(ui, "Make description", "pub:Make description", None) {
                                desc = true;
                            }
                        });
                        if let Some(t) = &p.description {
                            let mut shown = t.clone();
                            let r = ui.add(
                                egui::TextEdit::multiline(&mut shown)
                                    .desired_width(500.0)
                                    .desired_rows(5)
                                    .interactive(true),
                            );
                            r.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, "Description text")
                            });
                            crate::tips::on(r, "pub:Description text", "Description text", None);
                        }
                    });
                if let Some(e) = &p.error {
                    ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                }
                if button(ui, "Close", "pub:Close", None) {
                    close = true;
                }
            });
        self.video.publish = p;
        if close {
            self.video.publish.open = false;
        }
        if use_render {
            self.publish_use_in_render();
        }
        if thumb {
            match self.publish_thumbnail_args() {
                Ok(a) => self.publish_send("video.thumbnail", a),
                Err(e) => errors.push(e),
            }
        }
        if desc {
            match self.publish_description_args() {
                Ok(a) => self.publish_send("video.description", a),
                Err(e) => errors.push(e),
            }
        }
        for (n, a) in send {
            self.publish_send(n, a);
        }
        if let Some(e) = errors.pop() {
            self.video.publish.error = Some(e);
        }
    }
}
