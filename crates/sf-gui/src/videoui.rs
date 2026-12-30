//! The film part of the Render window: the frames drawn from an animation become a video file.
//! The window chooses the container, the encoder (the graphics card's when it works, else the
//! processor's), the quality, the frames a second, an optional sound file and where the film goes,
//! and sends `video.encode` (the command an agent gives; it runs ffmpeg). The encoders on offer
//! are what `video.encoders` found on this machine: only the ones that work here are listed.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::sculptwin::parse_number;
use crate::shell::Shell;

/// The containers: what the person reads, and the ending of the file.
pub const FORMATS: &[(&str, &str)] = &[
    ("MP4", "mp4"),
    ("WebM", "webm"),
    ("MKV", "mkv"),
    ("MOV", "mov"),
    ("GIF", "gif"),
];

/// The quality: what the person reads, and the constant quality number (lower is better).
pub const QUALITY: &[(&str, u32)] = &[("Draft", 28), ("Good", 23), ("High", 18)];

/// The sizes of the film: what the person reads, and the width and height (`None`: as the pictures).
pub const SIZES: &[(&str, Option<(u32, u32)>)] = &[
    ("Same as the pictures", None),
    ("1920 x 1080", Some((1920, 1080))),
    ("1280 x 720", Some((1280, 720))),
    ("854 x 480", Some((854, 480))),
    ("1080 x 1080 (square)", Some((1080, 1080))),
    ("1080 x 1920 (vertical)", Some((1080, 1920))),
];

/// How often the progress file is read while a film is made.
pub const POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// The words on the progress bar: whole percent.
pub fn percent_words(percent: f64) -> String {
    format!("{} %", percent.clamp(0.0, 100.0).round() as u32)
}

/// What the progress file says (see `video.encode`).
#[derive(Debug, Clone, PartialEq)]
pub struct FilmProgress {
    pub percent: f64,
    pub frame: u64,
    pub state: String,
}

/// Read a line of the progress file; `None` when it is not (yet) there or not understood.
pub fn parse_progress(text: &str) -> Option<FilmProgress> {
    let v: Value = serde_json::from_str(text.trim()).ok()?;
    Some(FilmProgress {
        percent: v["percent"].as_f64()?.clamp(0.0, 100.0),
        frame: v["frame"].as_u64().unwrap_or(0),
        state: v["state"].as_str()?.to_owned(),
    })
}

/// The progress file and the cancel file of a film made by the process `pid`, in `folder`.
pub fn temp_files(folder: &std::path::Path, pid: u32) -> (std::path::PathBuf, std::path::PathBuf) {
    (
        folder.join(format!(".norseparacad-film-{pid}.progress.json")),
        folder.join(format!(".norseparacad-film-{pid}.cancel")),
    )
}

/// The encoders a container can hold, best first (the graphics card's before the processor's):
/// the codec of the command, what the person reads, and whether it is the graphics card's.
pub fn codec_table(ext: &str) -> &'static [(&'static str, &'static str, bool)] {
    match ext {
        "mp4" => &[
            ("h264_nvenc", "H.264 (graphics card)", true),
            ("h264", "H.264 (processor)", false),
            ("hevc_nvenc", "H.265 (graphics card)", true),
            ("hevc", "H.265 (processor)", false),
            ("av1_nvenc", "AV1 (graphics card)", true),
            ("av1_vaapi", "AV1 (graphics card, VAAPI)", true),
            ("av1", "AV1 (processor)", false),
            ("vp9", "VP9 (processor)", false),
        ],
        "mkv" => &[
            ("h264_nvenc", "H.264 (graphics card)", true),
            ("h264", "H.264 (processor)", false),
            ("hevc_nvenc", "H.265 (graphics card)", true),
            ("hevc", "H.265 (processor)", false),
            ("av1_nvenc", "AV1 (graphics card)", true),
            ("av1_vaapi", "AV1 (graphics card, VAAPI)", true),
            ("av1", "AV1 (processor)", false),
            ("vp9", "VP9 (processor)", false),
        ],
        "mov" => &[
            ("h264_nvenc", "H.264 (graphics card)", true),
            ("h264", "H.264 (processor)", false),
            ("hevc_nvenc", "H.265 (graphics card)", true),
            ("hevc", "H.265 (processor)", false),
        ],
        "webm" => &[
            ("av1_nvenc", "AV1 (graphics card)", true),
            ("av1_vaapi", "AV1 (graphics card, VAAPI)", true),
            ("vp9", "VP9 (processor)", false),
            ("av1", "AV1 (processor)", false),
        ],
        "gif" => &[("gif", "GIF", false)],
        _ => &[],
    }
}

/// The encoders on offer for a container: the table, cut down to the ones `video.encoders` said
/// work here (`usable`), in the order of the table.
pub fn choices(ext: &str, usable: &[String]) -> Vec<(&'static str, &'static str)> {
    codec_table(ext)
        .iter()
        .filter(|(codec, _, _)| *codec == "gif" || usable.iter().any(|u| u == codec))
        .map(|(codec, label, _)| (*codec, *label))
        .collect()
}

/// What Make film says when the numbered pictures have a gap (also its tooltip while it is grey).
pub const GAP_NOTE: &str =
    "Quick look frames have gaps: switch Quick look off and render the frames again";

/// The first number missing in the numbered pictures (`frame_0001.png`, ...) of a folder: `None`
/// when they follow one another from 1 without a gap, or when there are none (the film command
/// says that in its own words).
pub fn first_gap(dir: &std::path::Path) -> Option<u32> {
    let mut have = std::collections::BTreeSet::new();
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(mid) = name
            .strip_prefix("frame_")
            .and_then(|r| r.strip_suffix(".png"))
            && mid.len() == 4
            && let Ok(n) = mid.parse::<u32>()
        {
            have.insert(n);
        }
    }
    if have.is_empty() {
        return None;
    }
    let mut k = 1;
    while have.contains(&k) {
        k += 1;
    }
    have.range(k..)
        .next()
        .map(|_| k)
        .or(if have.contains(&1) { None } else { Some(1) })
}

pub struct VideoUi {
    /// The folder looked at for gaps, when, and what was found (looked at again now and then).
    pub gap_checked: Option<(String, std::time::Instant, Option<u32>)>,
    /// The frames folder of the last film asked for (a message about it goes with a new folder).
    pub request_folder: Option<String>,
    /// The length of the last film in seconds.
    pub length: f64,
    /// The project folder of the session, once asked (`Some(None)`: there is none).
    pub project_dir: Option<Option<std::path::PathBuf>>,
    pub format: usize,
    /// 0 is automatic (the first of `choices`), then the choices in order.
    pub encoder: usize,
    pub quality: usize,
    /// An index into [`SIZES`].
    pub size: usize,
    pub fps_text: String,
    pub audio: String,
    pub volume_text: String,
    pub fade_text: String,
    /// The film file as typed (empty: next to the frames folder).
    pub output: String,
    pub replace: bool,
    /// What `video.encoders` answered, or why it could not.
    pub usable: Option<Vec<String>>,
    pub program: String,
    pub caps_error: Option<String>,
    pub asked_caps: bool,
    pub busy: bool,
    /// The last film: path, bytes, seconds, pictures, encoder.
    pub result: Option<(String, u64, f64, u64, String)>,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    /// The last arguments sent to `video.encode`, for tests.
    pub last_args: Option<Value>,
    pub answers: u64,
    /// The latest the progress file said (kept at 100 after a film is made).
    pub progress: Option<FilmProgress>,
    /// The files of the running film, and when the progress file was last read.
    pub progress_path: Option<std::path::PathBuf>,
    pub cancel_path: Option<std::path::PathBuf>,
    pub last_poll: Option<std::time::Instant>,
    /// Cancel was pressed for the running film.
    pub cancel_asked: bool,
    /// The last film was cancelled.
    pub cancelled: bool,
    /// Film presets (see `filmpresets`): the saved ones, whether the file was read, the preset in
    /// use with the choices as it set them, the name typed for a new one and the note after
    /// the last save or delete.
    pub user_presets: Vec<crate::filmpresets::Preset>,
    pub presets_loaded: bool,
    pub preset: Option<String>,
    pub preset_state: (usize, usize, usize, usize, String),
    pub preset_name: String,
    pub preset_note: Option<String>,
    /// The Film editor window (see `filmedit`).
    pub edit: crate::filmedit::EditUi,
    /// The Publish window (see `filmpublish`).
    pub publish: crate::filmpublish::PublishUi,
}

impl VideoUi {
    /// The choices a preset sets, for telling whether one was changed by hand afterwards.
    pub fn choice_state(&self) -> (usize, usize, usize, usize, String) {
        (
            self.format,
            self.encoder,
            self.quality,
            self.size,
            self.fps_text.trim().to_owned(),
        )
    }
}

impl Default for VideoUi {
    fn default() -> Self {
        VideoUi {
            gap_checked: None,
            request_folder: None,
            length: 0.0,
            project_dir: None,
            format: 0,
            encoder: 0,
            quality: 1,
            size: 0,
            fps_text: String::new(),
            audio: String::new(),
            volume_text: "100".into(),
            fade_text: "0".into(),
            output: String::new(),
            replace: false,
            usable: None,
            program: String::new(),
            caps_error: None,
            asked_caps: false,
            busy: false,
            result: None,
            warnings: Vec::new(),
            error: None,
            last_args: None,
            answers: 0,
            progress: None,
            progress_path: None,
            cancel_path: None,
            last_poll: None,
            cancel_asked: false,
            cancelled: false,
            user_presets: Vec::new(),
            presets_loaded: false,
            preset: None,
            preset_state: (0, 0, 0, 0, String::new()),
            preset_name: String::new(),
            preset_note: None,
            edit: crate::filmedit::EditUi::default(),
            publish: crate::filmpublish::PublishUi::default(),
        }
    }
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// Bytes as a person reads them.
pub fn size_words(bytes: u64) -> String {
    let b = bytes as f64;
    if b < 1024.0 {
        format!("{bytes} bytes")
    } else if b < 1024.0 * 1024.0 {
        format!("{:.1} kB", b / 1024.0)
    } else {
        format!("{:.1} MB", b / 1024.0 / 1024.0)
    }
}

/// The arguments of `video.encode` for what the window says. `fps` is the frames a second of the
/// pictures; `crf` is left out for a GIF (it has no quality number).
pub fn encode_args(
    ui: &VideoUi,
    frames_dir: &str,
    output: &str,
    fps: f64,
    codec: &str,
) -> Result<Value, String> {
    let ext = FORMATS[ui.format.min(FORMATS.len() - 1)].1;
    let mut a = json!({
        "frames_dir": frames_dir, "output": output, "fps": fps, "codec": codec,
        "overwrite": ui.replace, "fallback": true,
    });
    if ext != "gif" {
        a["crf"] = json!(QUALITY[ui.quality.min(QUALITY.len() - 1)].1);
    }
    if let Some((w, h)) = SIZES[ui.size.min(SIZES.len() - 1)].1 {
        // the shape of the pictures is kept: the rest is black
        a["width"] = json!(w);
        a["height"] = json!(h);
        a["pad"] = json!(true);
        a["round_size"] = json!(true);
    }
    if !ui.audio.trim().is_empty() {
        let volume = parse_number(&ui.volume_text)
            .filter(|v| (0.0..=1000.0).contains(v))
            .ok_or("The sound volume must be a number of percent from 0 to 1000.")?;
        let fade = parse_number(&ui.fade_text)
            .filter(|v| *v >= 0.0)
            .ok_or("The fade out must be a number of seconds, 0 or more.")?;
        a["audio"] = json!([{"path": ui.audio.trim(), "volume": volume / 100.0, "fade_out": fade}]);
    }
    Ok(a)
}

impl Shell {
    /// Ask what ffmpeg can do here (once, when the Render window is first open).
    pub fn video_ask_caps(&mut self) {
        if self.video.asked_caps {
            return;
        }
        if let Some(l) = &self.live {
            l.command("video.encoders", json!({}));
            self.video.asked_caps = true;
        }
    }

    /// The film file: what is typed, else the frames folder with the ending of the format.
    pub fn video_output(&self) -> String {
        if !self.video.output.trim().is_empty() {
            // a bare name goes by the document, not to the folder the program was started from
            return self
                .export_path(self.video.output.trim())
                .display()
                .to_string();
        }
        let ext = FORMATS[self.video.format.min(FORMATS.len() - 1)].1;
        format!("{}.{ext}", self.frames_folder())
    }

    /// The encoders on offer now.
    pub fn video_choices(&self) -> Vec<(&'static str, &'static str)> {
        let ext = FORMATS[self.video.format.min(FORMATS.len() - 1)].1;
        choices(ext, self.video.usable.as_deref().unwrap_or(&[]))
    }

    fn video_request(&mut self) {
        let choices = self.video_choices();
        let Some((codec, _)) = self
            .video
            .encoder
            .checked_sub(1)
            .and_then(|i| choices.get(i))
            .or(choices.first())
            .copied()
        else {
            self.video.error = Some("There is no encoder for this format on this machine.".into());
            return;
        };
        let default_fps = self
            .anim
            .anim
            .as_ref()
            .map_or(30.0, |a| num(&a["fps"]).max(1.0));
        let fps = if self.video.fps_text.trim().is_empty() {
            default_fps
        } else {
            match parse_number(&self.video.fps_text).filter(|f| (1.0..=240.0).contains(f)) {
                Some(f) => f,
                None => {
                    self.video.error =
                        Some("Frames a second must be a number from 1 to 240.".into());
                    return;
                }
            }
        };
        let frames = self.frames_folder();
        self.video.request_folder = Some(frames.clone());
        let out = self.video_output();
        match encode_args(&self.video, &frames, &out, fps, codec) {
            Err(e) => self.video.error = Some(e),
            Ok(mut args) => {
                if let Some(l) = &self.live {
                    // the files that carry the progress out and the cancel in: in the project
                    // folder when there is one, else in the temporary folder
                    let folder = l
                        .host
                        .run(|s, _| s.project_dir.clone())
                        .flatten()
                        .unwrap_or_else(std::env::temp_dir);
                    let (progress, cancel) = temp_files(&folder, std::process::id());
                    let _ = std::fs::remove_file(&progress);
                    let _ = std::fs::remove_file(&cancel);
                    args["progress_file"] = json!(progress.display().to_string());
                    args["cancel_file"] = json!(cancel.display().to_string());
                    self.video.progress_path = Some(progress);
                    self.video.cancel_path = Some(cancel);
                    self.video.progress = None;
                    self.video.last_poll = None;
                    self.video.cancel_asked = false;
                    self.video.cancelled = false;
                    l.command("video.encode", args.clone());
                    self.video.last_args = Some(args);
                    self.video.busy = true;
                    self.video.error = None;
                    self.video.result = None;
                    self.video.warnings.clear();
                }
            }
        }
    }

    /// The answers to `video.encoders` and `video.encode`. `true`: nothing more to do with it.
    pub fn video_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        match name {
            "video.encoders" => {
                if ok {
                    let r = &result["result"];
                    self.video.usable = Some(
                        r["usable"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|c| c.as_str().map(str::to_owned))
                            .collect(),
                    );
                    self.video.program = format!(
                        "{} {}",
                        r["program"].as_str().unwrap_or("ffmpeg"),
                        r["version"].as_str().unwrap_or("")
                    );
                    self.video.caps_error = None;
                } else {
                    self.video.usable = Some(Vec::new());
                    self.video.caps_error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("ffmpeg could not be asked.")
                            .to_owned(),
                    );
                }
                true
            }
            "video.encode" => {
                self.video.busy = false;
                self.video.answers += 1;
                self.video_clean_files();
                let cancelled = result["error"]["code"] == json!("cancelled");
                self.video.cancelled = cancelled;
                self.video.cancel_asked = false;
                if cancelled {
                    self.video.result = None;
                    self.video.error = None;
                    self.video.progress = None;
                    self.status = "Film: cancelled".into();
                } else if ok {
                    self.video.progress = Some(FilmProgress {
                        percent: 100.0,
                        frame: result["result"]["frames_encoded"].as_u64().unwrap_or(0),
                        state: "done".into(),
                    });
                    let r = &result["result"];
                    let frames_done = r["frames_encoded"].as_u64().unwrap_or(0);
                    let fps = self
                        .video
                        .last_args
                        .as_ref()
                        .map_or(0.0, |a| num(&a["fps"]));
                    // the length of the film (the probe's own number), else pictures / rate
                    self.video.length = if num(&r["duration"]) > 0.0 {
                        num(&r["duration"])
                    } else if fps > 0.0 {
                        frames_done as f64 / fps
                    } else {
                        0.0
                    };
                    self.video.result = Some((
                        r["output"].as_str().unwrap_or("").to_owned(),
                        r["bytes"].as_u64().unwrap_or(0),
                        num(&r["seconds"]),
                        r["frames_encoded"].as_u64().unwrap_or(0),
                        r["encoder"].as_str().unwrap_or("").to_owned(),
                    ));
                    self.video.warnings = result["warnings"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|w| w.as_str().map(str::to_owned))
                        .collect();
                    self.video.error = None;
                    self.status = "Film: ready".into();
                } else {
                    self.video.progress = None;
                    self.video.result = None;
                    self.video.error = Some(
                        result["error"]["message"]
                            .as_str()
                            .unwrap_or("The film could not be made.")
                            .to_owned(),
                    );
                }
                true
            }
            "video.edit_plan" | "video.edit_render" | "video.edit_split" => {
                self.film_edit_answered(name, result)
            }
            "video.publish_preset" | "video.thumbnail" | "video.description" => {
                self.film_publish_answered(name, result, None)
            }
            _ => false,
        }
    }

    /// Take the progress and cancel files away (the film is over).
    fn video_clean_files(&mut self) {
        for p in [
            self.video.progress_path.take(),
            self.video.cancel_path.take(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = std::fs::remove_file(&p);
            let mut tmp = p.into_os_string();
            tmp.push(".tmp");
            let _ = std::fs::remove_file(tmp);
        }
    }

    /// Read the progress file now and then while a film is made.
    fn video_poll(&mut self, ctx: &egui::Context) {
        if !self.video.busy {
            return;
        }
        ctx.request_repaint_after(POLL);
        let due = self.video.last_poll.is_none_or(|t| t.elapsed() >= POLL);
        if !due {
            return;
        }
        self.video.last_poll = Some(std::time::Instant::now());
        if let Some(text) = self
            .video
            .progress_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            && let Some(p) = parse_progress(&text)
        {
            self.video.progress = Some(p);
        }
    }

    /// Cancel was pressed: the cancel file is made, and the session stops ffmpeg.
    fn video_cancel(&mut self) {
        if let Some(p) = &self.video.cancel_path
            && std::fs::write(p, b"cancel\n").is_ok()
        {
            self.video.cancel_asked = true;
        }
    }

    /// A sound file was picked.
    pub fn video_audio_picked(&mut self, path: &std::path::Path) {
        self.video.audio = path.display().to_string();
    }

    /// A film file was picked: the ending decides the format.
    pub fn video_output_picked(&mut self, path: &std::path::Path) {
        let mut p = path.to_path_buf();
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match FORMATS.iter().position(|(_, e)| *e == ext) {
            Some(i) => self.video.format = i,
            None => {
                p.set_extension(FORMATS[self.video.format.min(FORMATS.len() - 1)].1);
            }
        }
        self.video.output = p.display().to_string();
        self.video.encoder = 0;
    }

    fn quick_look_on(&self) -> bool {
        self.picture_ui.quick
    }

    /// The first gap in the pictures of `folder`, looked up again twice a second at most.
    fn frames_gap(&mut self, folder: &str) -> Option<u32> {
        let stale = match &self.video.gap_checked {
            Some((f, t, _)) => f != folder || t.elapsed() >= std::time::Duration::from_millis(500),
            None => true,
        };
        if stale {
            // a folder that is not complete is taken from the project folder, as the session does.
            // The session is asked once and only when it is idle: while it works at a film or at
            // frames it does not answer, and the window would stand still.
            if self.video.project_dir.is_none()
                && !self.video.busy
                && !self.picture_ui.sequence_busy
                && let Some(l) = &self.live
            {
                self.video.project_dir = Some(l.host.run(|s, _| s.project_dir.clone()).flatten());
            }
            let mut path = std::path::PathBuf::from(folder);
            if path.is_relative()
                && let Some(Some(base)) = &self.video.project_dir
            {
                path = base.join(path);
            }
            let gap = first_gap(&path);
            self.video.gap_checked = Some((folder.to_owned(), std::time::Instant::now(), gap));
        }
        self.video.gap_checked.as_ref().and_then(|g| g.2)
    }

    /// The film part of the Render window.
    pub fn video_ui(&mut self, ui: &mut egui::Ui) {
        self.video_ask_caps();
        self.video_poll(&ui.ctx().clone());
        ui.separator();
        ui.label(RichText::new("Film").strong());
        if let Some(e) = &self.video.caps_error {
            ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
            ui.label(RichText::new("Install ffmpeg to make films.").weak());
        } else if self.video.usable.is_none() {
            ui.label(RichText::new("Asking ffmpeg what it can do...").weak());
        }
        let ready = self.video.usable.as_ref().is_some_and(|u| !u.is_empty())
            && self.video.caps_error.is_none();
        // a message about another folder than the one in the box is old
        let folder_now = self.frames_folder();
        if self.video.error.is_some()
            && self
                .video
                .request_folder
                .as_ref()
                .is_some_and(|f| *f != folder_now)
        {
            self.video.error = None;
        }
        let gap = self.frames_gap(&folder_now);
        let gappy = gap.is_some();
        let mut browse_audio = false;
        let mut choose_file = false;
        let mut make = false;
        let mut cancel = false;
        self.film_presets_ui(ui);
        egui::Grid::new("film_settings")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label("Format");
                let cur = FORMATS[self.video.format].0.to_owned();
                let mut changed = false;
                crate::featureui::combo(ui, "Film format", "film_format", cur, |ui| {
                    for (i, (name, _)) in FORMATS.iter().enumerate() {
                        if ui
                            .selectable_value(&mut self.video.format, i, *name)
                            .clicked()
                        {
                            changed = true;
                        }
                    }
                });
                if changed {
                    self.video.encoder = 0;
                }
                ui.end_row();
                ui.label("Encoder");
                let choices = self.video_choices();
                let label = match self
                    .video
                    .encoder
                    .checked_sub(1)
                    .and_then(|i| choices.get(i))
                {
                    Some((_, l)) => (*l).to_owned(),
                    None => choices
                        .first()
                        .map_or("None available".to_owned(), |(_, l)| {
                            format!("Automatic: {l}")
                        }),
                };
                crate::featureui::combo(ui, "Film encoder", "film_encoder", label, |ui| {
                    if let Some((_, l)) = choices.first() {
                        ui.selectable_value(&mut self.video.encoder, 0, format!("Automatic: {l}"));
                    }
                    for (i, (_, l)) in choices.iter().enumerate() {
                        ui.selectable_value(&mut self.video.encoder, i + 1, *l);
                    }
                });
                ui.end_row();
                ui.label("Quality");
                crate::featureui::combo(
                    ui,
                    "Film quality",
                    "film_quality",
                    QUALITY[self.video.quality].0.to_owned(),
                    |ui| {
                        for (i, (name, _)) in QUALITY.iter().enumerate() {
                            ui.selectable_value(&mut self.video.quality, i, *name);
                        }
                    },
                );
                ui.end_row();
                ui.label("Size");
                let r = egui::ComboBox::from_id_salt("film_size")
                    .selected_text(SIZES[self.video.size.min(SIZES.len() - 1)].0)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in SIZES.iter().enumerate() {
                            ui.selectable_value(&mut self.video.size, i, *name);
                        }
                    });
                let r = crate::tips::on(r.response, "video:Film size", "Film size", None);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Film size"));
                ui.end_row();
                ui.label("Frames a second");
                let hint = self
                    .anim
                    .anim
                    .as_ref()
                    .map_or("30".to_owned(), |a| format!("{}", num(&a["fps"]).max(1.0)));
                let f = ui.add(
                    egui::TextEdit::singleline(&mut self.video.fps_text)
                        .desired_width(60.0)
                        .hint_text(hint),
                );
                f.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Film frames a second")
                });
                ui.end_row();
            });
        ui.horizontal(|ui| {
            ui.label("Sound file");
            let a = ui.add(
                egui::TextEdit::singleline(&mut self.video.audio)
                    .desired_width(240.0)
                    .hint_text("none"),
            );
            a.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Film sound file"));
            let b = ui.button("Browse");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Browse for sound"));
            if crate::tips::on(b, "video:Browse sound", "Browse for sound", None).clicked() {
                browse_audio = true;
            }
        });
        if !self.video.audio.trim().is_empty() {
            ui.horizontal(|ui| {
                ui.label("Volume (%)");
                let v = ui.add(
                    egui::TextEdit::singleline(&mut self.video.volume_text).desired_width(46.0),
                );
                v.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Film sound volume")
                });
                ui.label("Fade out (s)");
                let f = ui
                    .add(egui::TextEdit::singleline(&mut self.video.fade_text).desired_width(46.0));
                f.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Film sound fade out")
                });
            });
        }
        ui.horizontal(|ui| {
            ui.label("Film file");
            let hint = self.video_output();
            let o = ui.add(
                egui::TextEdit::singleline(&mut self.video.output)
                    .desired_width(240.0)
                    .hint_text(hint),
            );
            o.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Film file"));
            let b = ui.button("Choose");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Choose film file"));
            if crate::tips::on(b, "video:Choose file", "Choose film file", None).clicked() {
                choose_file = true;
            }
        });
        ui.horizontal(|ui| {
            let r = crate::theme::paint::checkbox(ui, &mut self.video.replace, "Replace film");
            let on = self.video.replace;
            r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Replace film"));
            crate::tips::on(r, "video:Replace film", "Replace film", None);
            let busy = self.video.busy;
            let label = if busy { "Encoding..." } else { "Make film" };
            let can = ready && !busy && !gappy;
            let b = ui.add_enabled(can, egui::Button::new(label));
            let b = if gappy {
                b.on_disabled_hover_text(GAP_NOTE)
            } else {
                b
            };
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, label));
            if crate::tips::on(b, "video:Make film", "Make film", None).clicked() {
                make = true;
            }
            let pb = ui.button("Publish");
            pb.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Publish film"));
            if crate::tips::on(pb, "video:Publish", "Publish film", None).clicked() {
                self.film_publish_open();
            }
            let e = ui.button("Edit film");
            e.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Edit film"));
            if crate::tips::on(e, "video:Edit film", "Edit film", None).clicked() {
                self.film_edit_open();
            }
            if busy {
                let asked = self.video.cancel_asked;
                let c = ui.add_enabled(!asked, egui::Button::new("Cancel"));
                c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !asked, "Cancel film"));
                if crate::tips::on(c, "video:Cancel film", "Cancel film", None).clicked() {
                    cancel = true;
                }
            }
        });
        if gappy || self.quick_look_on() {
            ui.label(RichText::new(GAP_NOTE).color(crate::theme::tokens_of(ui).warning));
        }
        if let Some(p) = &self.video.progress {
            let f = (p.percent / 100.0) as f32;
            let words = percent_words(p.percent);
            let value = f64::from(f);
            let bar = ui.add(egui::ProgressBar::new(f).text(words).desired_width(300.0));
            bar.widget_info(|| {
                let mut i =
                    WidgetInfo::labeled(WidgetType::ProgressIndicator, true, "Film progress");
                i.value = Some(value);
                i
            });
        } else if self.video.busy {
            let bar = ui.add(egui::ProgressBar::new(0.0).text("0 %").desired_width(300.0));
            bar.widget_info(|| {
                let mut i =
                    WidgetInfo::labeled(WidgetType::ProgressIndicator, true, "Film progress");
                i.value = Some(0.0);
                i
            });
        }
        if self.video.cancelled {
            ui.label("The film was cancelled.");
        }
        if let Some(e) = &self.video.error {
            ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
        }
        for w in &self.video.warnings {
            ui.label(RichText::new(w).color(crate::theme::tokens_of(ui).warning));
        }
        if let Some((path, bytes, secs, frames, enc)) = &self.video.result {
            ui.label(
                RichText::new(format!(
                    "Film made: {path} ({}, {frames} frames, film length {:.1} s, encoded in {secs:.1} s, {enc})",
                    size_words(*bytes),
                    self.video.length
                ))
                .weak(),
            );
        }
        if !self.video.program.is_empty() {
            ui.label(RichText::new(&self.video.program).weak().small());
        }
        if browse_audio {
            self.ask_file(crate::files::Purpose::ChooseSound);
        }
        if choose_file {
            self.ask_file(crate::files::Purpose::ExportFilm);
        }
        if cancel {
            self.video_cancel();
        }
        if make {
            self.video_request();
        }
    }
}
