//! The Render window: a realistic picture of the part or assembly in front, traced on the
//! processor by `view.render_realistic` (the command an agent gives). The window chooses the size,
//! the quality (rays per pixel), the view (the camera of the window, or a standard one), the
//! background and what to leave out, shows the picture it gets back and writes it as a PNG.
//! Nothing is worked out here except the camera of the window, which is handed to the command.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_core::model::DocKind;

use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "render_window";

/// Sizes in pixels: what the person reads, width, height.
pub const SIZES: &[(&str, u32, u32)] = &[
    ("640 x 480", 640, 480),
    ("800 x 600", 800, 600),
    ("1280 x 720 (HD)", 1280, 720),
    ("1920 x 1080 (Full HD)", 1920, 1080),
    ("1080 x 1080 (square)", 1080, 1080),
];

/// Quality: what the person reads, and the rays per pixel it means.
pub const QUALITY: &[(&str, u32)] = &[("Draft", 1), ("Good", 4), ("Best", 16)];

/// Backgrounds: what the person reads and the word the command takes.
pub const BACKGROUNDS: &[(&str, &str)] = &[
    ("Sky", "sky"),
    ("White", "white"),
    ("Transparent", "transparent"),
];

/// Views: what the person reads and the word the command takes (`current` is the camera of the
/// window, given in full).
pub const VIEWS: &[(&str, &str)] = &[
    ("Current view", "current"),
    ("Iso", "iso"),
    ("Front", "front"),
    ("Back", "back"),
    ("Left", "left"),
    ("Right", "right"),
    ("Top", "top"),
    ("Bottom", "bottom"),
    ("Look camera", "look"),
];

/// A picture that came back.
pub struct Picture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
    pub triangles: u64,
    pub view: String,
}

pub struct RenderUi {
    pub open: bool,
    pub size: usize,
    pub quality: usize,
    pub background: usize,
    pub view: usize,
    pub ground: bool,
    pub shadows: bool,
    pub reflections: bool,
    pub occlusion: bool,
    /// The document a picture has been asked for, while it is being traced.
    pub busy: Option<String>,
    pub picture: Option<Picture>,
    texture: Option<egui::TextureHandle>,
    pub error: Option<String>,
    pub saved: Option<String>,
    /// The last arguments sent to the command, for tests.
    pub last_args: Option<Value>,
    /// How many pictures have come back, for tests.
    pub answers: u64,
    /// The folder the frames of an animation go in (the default when empty).
    pub folder: String,
    /// Draw every 5th frame only.
    pub quick: bool,
    /// Replace frames that are there already.
    pub replace: bool,
    /// The frames are being traced.
    pub sequence_busy: bool,
    /// What the last sequence wrote: folder, frames drawn, seconds.
    pub sequence: Option<(String, u64, f64)>,
    pub sequence_error: Option<String>,
    /// The last arguments sent to `anim.render`, for tests.
    pub sequence_args: Option<Value>,
    /// The Light group (`lightui.rs`).
    pub light: crate::lightui::LightUi,
}

impl Default for RenderUi {
    fn default() -> Self {
        RenderUi {
            open: false,
            size: 1,
            quality: 1,
            background: 0,
            view: 0,
            ground: true,
            shadows: true,
            reflections: true,
            occlusion: true,
            busy: None,
            picture: None,
            texture: None,
            error: None,
            saved: None,
            last_args: None,
            answers: 0,
            folder: String::new(),
            quick: false,
            replace: false,
            sequence_busy: false,
            sequence: None,
            sequence_error: None,
            sequence_args: None,
            light: crate::lightui::LightUi::default(),
        }
    }
}

/// Where frames go for a document that has no file: a `Norse ParaCAD` folder under the Videos folder
/// (else the Pictures folder) of the home folder when that exists, else the temporary folder.
/// Never the home folder itself.
pub fn default_frames_folder(
    home: Option<&std::path::Path>,
    temp: &std::path::Path,
) -> std::path::PathBuf {
    if let Some(home) = home {
        for name in ["Videos", "Pictures"] {
            let base = home.join(name);
            if base.is_dir() {
                return base.join("Norse ParaCAD");
            }
        }
    }
    temp.join("NorseParaCAD_frames")
}

/// The camera of the window as the command takes a camera in full.
pub fn camera_json(cam: &sf_render::Camera) -> Value {
    let mut v = json!({"eye": cam.eye, "target": cam.target, "up": cam.up});
    match cam.projection {
        sf_render::Projection::Perspective { fov_deg } => v["fov_deg"] = json!(fov_deg),
        sf_render::Projection::Orthographic => v["ortho_height"] = json!(cam.ortho_height),
    }
    v
}

/// The arguments of `view.render_realistic` for what the window says.
pub fn render_args(ui: &RenderUi, doc: &str, cam: &sf_render::Camera) -> Value {
    let (_, w, h) = SIZES[ui.size.min(SIZES.len() - 1)];
    let (_, samples) = QUALITY[ui.quality.min(QUALITY.len() - 1)];
    let (_, background) = BACKGROUNDS[ui.background.min(BACKGROUNDS.len() - 1)];
    let (_, view) = VIEWS[ui.view.min(VIEWS.len() - 1)];
    let mut args = json!({
        "doc": doc, "width": w, "height": h, "samples": samples,
        "view": if view == "current" { camera_json(cam) } else { json!(view) },
        "background": background,
        "ground": ui.ground, "shadows": ui.shadows,
        "reflections": ui.reflections, "ambient_occlusion": ui.occlusion,
    });
    // a box with a bad number is never sent (the window checks first); daylight otherwise
    if let Ok(l) = ui.light.lighting() {
        args["lighting"] = l;
    }
    args
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

impl Shell {
    /// The Render button: open the window.
    pub fn render_open(&mut self) {
        let ok = !self.home
            && self.live.is_some()
            && self.docs.get(self.active).is_some_and(|d| {
                d.session && matches!(d.session_kind, Some(DocKind::Part | DocKind::Assembly))
            });
        if !ok {
            self.status = "Render: open a part or an assembly first".into();
            return;
        }
        self.picture_ui.open = true;
        self.picture_ui.saved = None;
        self.anim_refresh();
        self.status = "Render: a realistic picture of what is in front".into();
    }

    /// Ask for the picture the window says.
    fn render_request(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let Some(id) = doc.id.clone() else {
            return;
        };
        let cam = doc.camera.camera(1.0, 2.0);
        let args = render_args(&self.picture_ui, &id, &cam);
        if let Some(l) = &self.live {
            l.command("view.render_realistic", args.clone());
            self.picture_ui.last_args = Some(args);
            self.picture_ui.busy = Some(id);
            self.picture_ui.error = None;
            self.picture_ui.saved = None;
        }
    }

    /// The session's answer to `view.render_realistic`. `true`: nothing more to do with it.
    pub fn render_answered(&mut self, name: &str, result: &Value) -> bool {
        if name != "view.render_realistic" || self.picture_ui.busy.is_none() {
            return false;
        }
        self.picture_ui.busy = None;
        self.picture_ui.answers += 1;
        self.picture_ui.texture = None;
        if result["ok"] != json!(true) {
            self.picture_ui.picture = None;
            self.picture_ui.error = Some(
                result["error"]["message"]
                    .as_str()
                    .unwrap_or("The picture could not be made.")
                    .to_owned(),
            );
            return true;
        }
        let r = &result["result"];
        use base64::Engine as _;
        let png = r["image"]["data_base64"]
            .as_str()
            .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok());
        match png {
            Some(png) => {
                self.picture_ui.picture = Some(Picture {
                    png,
                    width: r["image"]["width"].as_u64().unwrap_or(0) as u32,
                    height: r["image"]["height"].as_u64().unwrap_or(0) as u32,
                    seconds: num(&r["stats"]["seconds"]),
                    triangles: r["stats"]["triangles"].as_u64().unwrap_or(0),
                    view: r["view"].as_str().unwrap_or("").to_owned(),
                });
                self.picture_ui.error = None;
                self.status = "Render: the picture is ready".into();
            }
            None => {
                self.picture_ui.picture = None;
                self.picture_ui.error = Some("The answer had no picture in it.".into());
            }
        }
        true
    }

    /// Where the frames of an animation go when no folder is typed: beside the file of the
    /// document, else in a folder of the home folder.
    pub fn sequence_default_folder(&self) -> String {
        let doc = self.docs.get(self.active);
        if let Some(p) = doc.and_then(|d| d.path.as_deref()) {
            let p = std::path::Path::new(p);
            let stem = p
                .file_stem()
                .map_or("frames".into(), |s| s.to_string_lossy().into_owned());
            if let Some(dir) = p.parent() {
                return dir.join(format!("{stem}_frames")).display().to_string();
            }
        }
        default_frames_folder(
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .as_deref(),
            &std::env::temp_dir(),
        )
        .display()
        .to_string()
    }

    /// The folder of the frames: what is typed, else beside the file of the document.
    pub fn frames_folder(&self) -> String {
        if self.picture_ui.folder.trim().is_empty() {
            self.sequence_default_folder()
        } else {
            self.picture_ui.folder.trim().to_owned()
        }
    }

    /// Draw the frames of the animation of the document, with the choices of the window.
    fn render_sequence_request(&mut self) {
        let Some(doc) = self.docs.get(self.active).and_then(|d| d.id.clone()) else {
            return;
        };
        let cam = self.docs[self.active].camera.camera(1.0, 2.0);
        let mut args = render_args(&self.picture_ui, &doc, &cam);
        let folder = self.frames_folder();
        args["directory"] = json!(folder);
        args["preview"] = json!(self.picture_ui.quick);
        args["overwrite"] = json!(self.picture_ui.replace);
        if let Some(n) = &self.anim.current {
            args["animation"] = json!(n);
        }
        if let Some(l) = &self.live {
            l.command("anim.render", args.clone());
            self.picture_ui.sequence_args = Some(args);
            self.picture_ui.sequence_busy = true;
            self.picture_ui.sequence_error = None;
            self.picture_ui.sequence = None;
        }
    }

    /// The answer to `anim.render`.
    pub fn render_sequence_answered(&mut self, ok: bool, result: &Value) -> bool {
        self.picture_ui.sequence_busy = false;
        if ok {
            // the film said "Frame 2 is missing": the frames are new now
            self.video.error = None;
            self.video.gap_checked = None;
        }
        if !ok {
            self.picture_ui.sequence_error = Some(
                result["error"]["message"]
                    .as_str()
                    .unwrap_or("The frames could not be made.")
                    .to_owned(),
            );
            return true;
        }
        let r = &result["result"];
        self.picture_ui.sequence = Some((
            r["directory"].as_str().unwrap_or("").to_owned(),
            // the files written (`frames` is the numbers of the frames drawn)
            r["files"].as_array().map_or(0, |f| f.len() as u64),
            num(&r["seconds"]),
        ));
        self.status = "Render: the frames are ready".into();
        true
    }

    /// A file was picked for the picture: write the PNG that is in the window.
    pub fn render_picked(&mut self, path: &std::path::Path) {
        let Some(p) = &self.picture_ui.picture else {
            self.status = "Save picture: there is no picture to save".into();
            return;
        };
        let mut path = path.to_path_buf();
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("png"))
        {
            path.set_extension("png");
        }
        match std::fs::write(&path, &p.png) {
            Ok(()) => {
                self.picture_ui.saved = Some(path.display().to_string());
                self.status = format!("Saved {}", path.display());
            }
            Err(e) => {
                self.picture_ui.error = Some(format!("Could not write {}: {e}", path.display()));
            }
        }
    }

    /// The window.
    pub fn render_ui(&mut self, ctx: &egui::Context) {
        if !self.picture_ui.open {
            return;
        }
        let mut close = false;
        let mut go = false;
        let mut save = false;
        let mut frames = false;
        // the picture as a texture, made once per answer
        if self.picture_ui.texture.is_none()
            && let Some(p) = &self.picture_ui.picture
            && let Ok(icon) = eframe::icon_data::from_png_bytes(&p.png)
        {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            self.picture_ui.texture =
                Some(ctx.load_texture("render-picture", image, egui::TextureOptions::LINEAR));
        }
        let busy = self.picture_ui.busy.is_some();
        // The window has one size whatever it holds, so it does not grow, shrink or jump when a
        // picture arrives, and the picture is never below the edge of the screen: the settings
        // scroll in the upper part, the picture has a place of its own under them (shown whole,
        // with its proportions, inside it).
        let layout = Layout::of(ctx.content_rect().height());
        egui::Window::new("Render picture")
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -84.0))
            .show(ctx, |ui| {
                ui.set_min_width(440.0);
                ui.set_min_height(layout.content);
                ui.set_max_height(layout.content);
                // the window can be taller than the screen: it scrolls
                egui::ScrollArea::vertical()
                    .max_height(layout.settings)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("render_settings")
                            .num_columns(2)
                            .show(ui, |ui| {
                                ui.label("Size");
                                let s = &mut self.picture_ui;
                                crate::featureui::combo(
                                    ui,
                                    "Picture size",
                                    "render_size",
                                    SIZES[s.size].0.to_owned(),
                                    |ui| {
                                        for (i, (name, _, _)) in SIZES.iter().enumerate() {
                                            ui.selectable_value(&mut s.size, i, *name);
                                        }
                                    },
                                );
                                ui.end_row();
                                ui.label("Quality");
                                crate::featureui::combo(
                                    ui,
                                    "Picture quality",
                                    "render_quality",
                                    format!(
                                        "{} ({} rays a pixel)",
                                        QUALITY[s.quality].0, QUALITY[s.quality].1
                                    ),
                                    |ui| {
                                        for (i, (name, rays)) in QUALITY.iter().enumerate() {
                                            ui.selectable_value(
                                                &mut s.quality,
                                                i,
                                                format!("{name} ({rays} rays a pixel)"),
                                            );
                                        }
                                    },
                                );
                                ui.end_row();
                                ui.label("View");
                                crate::featureui::combo(
                                    ui,
                                    "Picture view",
                                    "render_view",
                                    VIEWS[s.view].0.to_owned(),
                                    |ui| {
                                        for (i, (name, _)) in VIEWS.iter().enumerate() {
                                            ui.selectable_value(&mut s.view, i, *name);
                                        }
                                    },
                                );
                                ui.end_row();
                                ui.label("Background");
                                crate::featureui::combo(
                                    ui,
                                    "Picture background",
                                    "render_background",
                                    BACKGROUNDS[s.background].0.to_owned(),
                                    |ui| {
                                        for (i, (name, _)) in BACKGROUNDS.iter().enumerate() {
                                            ui.selectable_value(&mut s.background, i, *name);
                                        }
                                    },
                                );
                                ui.end_row();
                            });
                        ui.horizontal_wrapped(|ui| {
                            for (label, key, flag) in [
                                ("Ground", "render:Ground", &mut self.picture_ui.ground),
                                ("Shadows", "render:Shadows", &mut self.picture_ui.shadows),
                                (
                                    "Reflections",
                                    "render:Reflections",
                                    &mut self.picture_ui.reflections,
                                ),
                                (
                                    "Dark corners",
                                    "render:Dark corners",
                                    &mut self.picture_ui.occlusion,
                                ),
                            ] {
                                let r = crate::theme::paint::checkbox(ui, flag, label);
                                let on = *flag;
                                r.widget_info(|| {
                                    WidgetInfo::selected(WidgetType::Checkbox, true, on, label)
                                });
                                crate::tips::on(r, key, label, None);
                            }
                        });
                        self.light_section(ui);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let label = if busy { "Tracing..." } else { "Render" };
                            let b = ui.add_enabled(!busy, egui::Button::new(label));
                            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !busy, label));
                            if crate::tips::on(b, "render:Render", "Render", None).clicked() {
                                go = true;
                            }
                            let has = self.picture_ui.picture.is_some();
                            let b = ui.add_enabled(has, egui::Button::new("Save PNG"));
                            b.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, has, "Save PNG")
                            });
                            if crate::tips::on(b, "render:Save PNG", "Save PNG", None).clicked() {
                                save = true;
                            }
                            let b = ui.button("Close");
                            b.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, "Close")
                            });
                            if crate::tips::on(b, "render:Close", "Close", None).clicked() {
                                close = true;
                            }
                        });
                        if busy {
                            ui.label(RichText::new("Tracing rays on the processor...").weak());
                        }
                        if let Some(e) = &self.picture_ui.error {
                            ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                        }
                        if let Some(path) = &self.picture_ui.saved {
                            ui.label(RichText::new(format!("Saved as {path}")).weak());
                        }
                        ui.separator();
                        let hint = self.sequence_default_folder();
                        let animated = !self.anim.list.is_empty();
                        ui.horizontal(|ui| {
                            ui.label("Frames folder");
                            let f = ui.add(
                                egui::TextEdit::singleline(&mut self.picture_ui.folder)
                                    .desired_width(300.0)
                                    .hint_text(hint),
                            );
                            f.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::TextEdit, true, "Frames folder")
                            });
                        });
                        ui.horizontal(|ui| {
                            for (label, key, flag) in [
                                (
                                    "Quick look",
                                    "render:Quick look",
                                    &mut self.picture_ui.quick,
                                ),
                                (
                                    "Replace frames",
                                    "render:Replace frames",
                                    &mut self.picture_ui.replace,
                                ),
                            ] {
                                let r = crate::theme::paint::checkbox(ui, flag, label);
                                let on = *flag;
                                r.widget_info(|| {
                                    WidgetInfo::selected(WidgetType::Checkbox, true, on, label)
                                });
                                crate::tips::on(r, key, label, None);
                            }
                            let seq_busy = self.picture_ui.sequence_busy;
                            let label = if seq_busy {
                                "Tracing frames..."
                            } else {
                                "Render frames"
                            };
                            let can = animated && !seq_busy;
                            let b = ui.add_enabled(can, egui::Button::new(label));
                            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, label));
                            if crate::tips::on(b, "render:Render frames", "Render frames", None)
                                .clicked()
                            {
                                frames = true;
                            }
                        });
                        if !animated {
                            ui.label(
                                RichText::new(
                                    "Make an animation in the Animate window to draw its frames.",
                                )
                                .weak(),
                            );
                        }
                        self.video_ui(ui);
                        if let Some(e) = &self.picture_ui.sequence_error {
                            ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
                        }
                        if let Some((dir, n, s)) = &self.picture_ui.sequence {
                            ui.label(
                                RichText::new(format!("{n} frames in {dir} ({s:.1} s)")).weak(),
                            );
                        }
                    });
                ui.add_space(4.0);
                // the place of the picture: always there, the picture inside it
                let (slot, response) = ui.allocate_exact_size(
                    egui::vec2(layout.width, layout.picture),
                    egui::Sense::hover(),
                );
                ui.painter()
                    .rect_filled(slot, 2.0, ui.visuals().extreme_bg_color);
                match (&self.picture_ui.picture, &self.picture_ui.texture) {
                    (Some(p), Some(t)) => {
                        let (w, h) = (p.width.max(1) as f32, p.height.max(1) as f32);
                        let scale = (slot.width() / w).min(slot.height() / h);
                        let shown = egui::Rect::from_center_size(
                            slot.center(),
                            egui::vec2(w * scale, h * scale),
                        );
                        ui.painter().image(
                            t.id(),
                            shown,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        response.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Image, true, "Rendered picture")
                        });
                        ui.label(
                            RichText::new(format!(
                                "{} x {} px, {:.1} s, {} triangles",
                                p.width, p.height, p.seconds, p.triangles
                            ))
                            .weak(),
                        );
                    }
                    _ => {
                        ui.painter().text(
                            slot.center(),
                            egui::Align2::CENTER_CENTER,
                            "The picture appears here",
                            egui::FontId::proportional(13.0),
                            ui.visuals().weak_text_color(),
                        );
                        ui.label(RichText::new(" ").weak());
                    }
                }
            });
        if go && self.light_ok() {
            self.render_request();
        }
        if frames && self.light_ok() {
            self.render_sequence_request();
        }
        if save {
            self.ask_file(crate::files::Purpose::ExportRender);
        }
        if close {
            self.picture_ui.open = false;
        }
    }
}

/// The sizes of the Render window, from the height of the screen.
struct Layout {
    /// The height of everything inside the window.
    content: f32,
    /// The height the settings may use (they scroll in it).
    settings: f32,
    /// The height of the place of the picture.
    picture: f32,
    /// Its width.
    width: f32,
}

impl Layout {
    fn of(screen_height: f32) -> Layout {
        // the window sits 84 points above the bottom edge; a title bar and a frame come on top of
        // the content, and some air above the window
        let content = (screen_height - 84.0 - 60.0 - 36.0).max(300.0);
        let picture = (content * 0.4).clamp(150.0, 330.0);
        // the line under the picture, the space round it
        let settings = (content - picture - 40.0).max(120.0);
        Layout {
            content,
            settings,
            picture,
            width: 420.0,
        }
    }
}
