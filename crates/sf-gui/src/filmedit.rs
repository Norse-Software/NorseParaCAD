//! The Film editor window: clips on tracks (trim, split, move, transitions, colour, sound), overlays
//! (logo, text band, subtitles, watermark), sound files and a colour correction of the whole film,
//! made into one film by `video.edit_render` (checked first with `video.edit_plan`, cut in two with
//! `video.edit_split`). The window only keeps what the person typed and builds the arguments of the
//! commands from it ([`edit_args`], pure); ffmpeg does the work. The format, encoder, quality, size
//! and frames a second are those of the film part of the Render window (presets included).

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::sculptwin::parse_number;
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "film_editor_window";

/// How a clip joins the one before it: what the person reads, and the word of the command.
pub const TRANSITIONS: &[(&str, &str)] = &[
    ("Cut", "cut"),
    ("Crossfade", "crossfade"),
    ("Fade through black", "fade_black"),
];

/// Where a picture sits: what the person reads, and the word of the command.
pub const ANCHORS: &[(&str, &str)] = &[
    ("Top left", "top_left"),
    ("Top right", "top_right"),
    ("Bottom left", "bottom_left"),
    ("Bottom right", "bottom_right"),
    ("Centre", "center"),
];

/// What can be drawn on the film: what the person reads, and the word of the command.
pub const OVERLAYS: &[(&str, &str)] = &[
    ("Logo", "logo"),
    ("Text band", "text_band"),
    ("Subtitles", "subtitles"),
    ("Watermark", "watermark"),
];

/// The tabs of the window.
pub const TABS: &[&str] = &["Clips", "Overlays", "Sound and colour", "Make"];

#[derive(Debug, Clone, PartialEq)]
pub struct ClipUi {
    pub path: String,
    pub trim_start: String,
    pub trim_end: String,
    pub transition: usize,
    pub trans_secs: String,
    pub volume: String,
    pub start: String,
    pub bright: String,
    pub contrast: String,
    pub sat: String,
}

impl ClipUi {
    pub fn new(path: &str) -> ClipUi {
        ClipUi {
            path: path.to_owned(),
            trim_start: String::new(),
            trim_end: String::new(),
            transition: 0,
            trans_secs: "0.5".into(),
            volume: "1".into(),
            start: String::new(),
            bright: "0".into(),
            contrast: "1".into(),
            sat: "1".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackUi {
    pub clips: Vec<ClipUi>,
    pub volume: String,
    pub mute: bool,
    pub anchor: usize,
    pub scale: String,
    pub opacity: String,
}

impl Default for TrackUi {
    fn default() -> Self {
        TrackUi {
            clips: Vec::new(),
            volume: "1".into(),
            mute: false,
            anchor: 4,
            scale: "0.3".into(),
            opacity: "1".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OverlayUi {
    pub kind: usize,
    pub file: String,
    pub text: String,
    pub anchor: usize,
    pub size: String,
    pub opacity: String,
    pub bottom: bool,
    pub from: String,
    pub to: String,
    pub lines: String,
}

impl OverlayUi {
    pub fn new(kind: usize) -> OverlayUi {
        OverlayUi {
            kind,
            file: String::new(),
            text: String::new(),
            anchor: 1,
            size: String::new(),
            opacity: String::new(),
            bottom: true,
            from: String::new(),
            to: String::new(),
            lines: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SoundUi {
    pub path: String,
    pub volume: String,
    pub offset: String,
    pub fade_in: String,
    pub fade_out: String,
}

impl SoundUi {
    pub fn new(path: &str) -> SoundUi {
        SoundUi {
            path: path.to_owned(),
            volume: "1".into(),
            offset: "0".into(),
            fade_in: "0".into(),
            fade_out: "0".into(),
        }
    }
}

/// What the Film editor keeps.
pub struct EditUi {
    pub open: bool,
    pub tab: usize,
    pub tracks: Vec<TrackUi>,
    pub sel_track: usize,
    pub sel_clip: usize,
    pub overlays: Vec<OverlayUi>,
    pub sel_overlay: usize,
    pub new_overlay: usize,
    pub sounds: Vec<SoundUi>,
    pub sel_sound: usize,
    pub new_sound: String,
    /// Colour correction of the whole film.
    pub bright: String,
    pub contrast: String,
    pub sat: String,
    pub split_at: String,
    pub output: String,
    pub replace: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub note: Option<String>,
    /// What `video.edit_plan` said last: the timeline (where every clip lies) and the length.
    pub plan: Option<Value>,
    pub result: Option<String>,
    pub last_args: Option<Value>,
    pub progress: Option<crate::videoui::FilmProgress>,
    pub progress_path: Option<std::path::PathBuf>,
    pub cancel_path: Option<std::path::PathBuf>,
    pub last_poll: Option<std::time::Instant>,
    /// Answers that came back, for tests.
    pub answers: u64,
    /// What the timeline strip painted: the rectangle of each clip as (track, clip, x0, x1).
    pub strip: Vec<(usize, usize, f32, f32)>,
}

impl Default for EditUi {
    fn default() -> Self {
        EditUi {
            open: false,
            tab: 0,
            tracks: vec![TrackUi::default()],
            sel_track: 0,
            sel_clip: 0,
            overlays: Vec::new(),
            sel_overlay: 0,
            new_overlay: 0,
            sounds: Vec::new(),
            sel_sound: 0,
            new_sound: String::new(),
            bright: "0".into(),
            contrast: "1".into(),
            sat: "1".into(),
            split_at: String::new(),
            output: String::new(),
            replace: false,
            busy: false,
            error: None,
            note: None,
            plan: None,
            result: None,
            last_args: None,
            progress: None,
            progress_path: None,
            cancel_path: None,
            last_poll: None,
            answers: 0,
            strip: Vec::new(),
        }
    }
}

// ------------------------------------------------------------------ the arguments (pure)

/// A number typed in a box: empty is `None`, anything else must be a number.
pub fn opt_num(text: &str, what: &str) -> Result<Option<f64>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    parse_number(t)
        .filter(|v| v.is_finite())
        .map(Some)
        .ok_or_else(|| format!("{what} must be a number."))
}

fn num_or(text: &str, what: &str, default: f64) -> Result<f64, String> {
    Ok(opt_num(text, what)?.unwrap_or(default))
}

fn word(list: &[(&'static str, &'static str)], i: usize) -> &'static str {
    list.get(i).map_or("", |(_, w)| *w)
}

fn colour_json(b: &str, c: &str, s: &str, what: &str) -> Result<Option<Value>, String> {
    let (b, c, s) = (
        num_or(b, &format!("{what} brightness"), 0.0)?,
        num_or(c, &format!("{what} contrast"), 1.0)?,
        num_or(s, &format!("{what} saturation"), 1.0)?,
    );
    if b == 0.0 && c == 1.0 && s == 1.0 {
        return Ok(None);
    }
    Ok(Some(
        json!({"brightness": b, "contrast": c, "saturation": s}),
    ))
}

/// One clip as `video.edit_plan` reads it. `main`: on the main track; `joined`: not the first
/// clip of its track (a transition has a clip before it).
pub fn clip_json(c: &ClipUi, main: bool, joined: bool) -> Result<Value, String> {
    if c.path.trim().is_empty() {
        return Err("A clip has no file: type its path.".into());
    }
    let mut v = json!({"path": c.path.trim()});
    if let Some(s) = opt_num(&c.trim_start, "Trim start")? {
        v["trim_start"] = json!(s);
    }
    if let Some(e) = opt_num(&c.trim_end, "Trim end")? {
        v["trim_end"] = json!(e);
    }
    if main && joined && c.transition > 0 {
        v["transition"] = json!({
            "kind": word(TRANSITIONS, c.transition),
            "duration": num_or(&c.trans_secs, "The transition length", 0.5)?,
        });
    }
    if !main && let Some(s) = opt_num(&c.start, "Start")? {
        v["start"] = json!(s);
    }
    let vol = num_or(&c.volume, "The clip volume", 1.0)?;
    if vol != 1.0 {
        v["volume"] = json!(vol);
    }
    if let Some(col) = colour_json(&c.bright, &c.contrast, &c.sat, "The clip")? {
        v["color"] = col;
    }
    Ok(v)
}

/// One track.
pub fn track_json(t: &TrackUi, main: bool) -> Result<Value, String> {
    let mut clips = Vec::new();
    for (i, c) in t.clips.iter().enumerate() {
        clips.push(clip_json(c, main, i > 0)?);
    }
    let mut v = json!({"clips": clips});
    let vol = num_or(&t.volume, "The track volume", 1.0)?;
    if vol != 1.0 {
        v["volume"] = json!(vol);
    }
    if t.mute {
        v["mute"] = json!(true);
    }
    if !main {
        v["layout"] = json!({
            "anchor": word(ANCHORS, t.anchor),
            "scale": num_or(&t.scale, "The track size", 0.3)?,
            "opacity": num_or(&t.opacity, "The track opacity", 1.0)?,
        });
    }
    Ok(v)
}

/// The lines of a subtitle box: each is `start end text`, in seconds of the film.
pub fn subtitle_lines(text: &str) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.splitn(3, char::is_whitespace);
        let (a, b, t) = (it.next(), it.next(), it.next());
        let bad = || format!("Subtitle line {}: write start, end and the text.", n + 1);
        let start = a.and_then(parse_number).ok_or_else(bad)?;
        let end = b.and_then(parse_number).ok_or_else(bad)?;
        let t = t.map(str::trim).filter(|t| !t.is_empty()).ok_or_else(bad)?;
        out.push(json!({"start": start, "end": end, "text": t}));
    }
    Ok(out)
}

/// One overlay.
pub fn overlay_json(o: &OverlayUi) -> Result<Value, String> {
    let kind = word(OVERLAYS, o.kind);
    let mut v = json!({"kind": kind});
    let opacity = opt_num(&o.opacity, "The overlay opacity")?;
    let size = opt_num(&o.size, "The overlay size")?;
    let from = opt_num(&o.from, "The overlay start")?;
    let to = opt_num(&o.to, "The overlay end")?;
    match kind {
        "logo" => {
            if o.file.trim().is_empty() {
                return Err("The logo has no picture file: type its path.".into());
            }
            v["path"] = json!(o.file.trim());
            v["anchor"] = json!(word(ANCHORS, o.anchor));
            if let Some(s) = size {
                v["scale"] = json!(s);
            }
            if let Some(p) = opacity {
                v["opacity"] = json!(p);
            }
        }
        "text_band" => {
            if o.text.trim().is_empty() {
                return Err("The text band has no text.".into());
            }
            v["text"] = json!(o.text.trim());
            v["position"] = json!(if o.bottom { "bottom" } else { "top" });
            if let Some(s) = size {
                v["height"] = json!(s);
            }
            if let Some(p) = opacity {
                v["band_opacity"] = json!(p);
            }
        }
        "subtitles" => {
            let lines = subtitle_lines(&o.lines)?;
            if lines.is_empty() {
                return Err("The subtitles have no lines.".into());
            }
            v["lines"] = json!(lines);
            return Ok(v);
        }
        _ => {
            if o.text.trim().is_empty() && o.file.trim().is_empty() {
                return Err("The watermark needs a word or a picture file.".into());
            }
            if !o.text.trim().is_empty() {
                v["text"] = json!(o.text.trim());
            }
            if !o.file.trim().is_empty() {
                v["path"] = json!(o.file.trim());
            }
            v["anchor"] = json!(word(ANCHORS, o.anchor));
            if let Some(p) = opacity {
                v["opacity"] = json!(p);
            }
            if let Some(s) = size {
                v["scale"] = json!(s);
            }
            return Ok(v);
        }
    }
    if let Some(f) = from {
        v["start"] = json!(f);
    }
    if let Some(t) = to {
        v["end"] = json!(t);
    }
    Ok(v)
}

/// The arguments of `video.edit_plan` and `video.edit_render` (without the film settings and
/// the output, which the caller adds).
pub fn edit_args(e: &EditUi) -> Result<Value, String> {
    let mut tracks = Vec::new();
    for (i, t) in e.tracks.iter().enumerate() {
        tracks.push(track_json(t, i == 0)?);
    }
    if e.tracks.first().is_none_or(|t| t.clips.is_empty()) {
        return Err("The main track has no clip: add one first.".into());
    }
    let mut v = json!({"tracks": tracks});
    let mut audio = Vec::new();
    for s in &e.sounds {
        if s.path.trim().is_empty() {
            return Err("A sound has no file: type its path.".into());
        }
        audio.push(json!({
            "path": s.path.trim(),
            "volume": num_or(&s.volume, "The sound volume", 1.0)?,
            "offset": num_or(&s.offset, "The sound offset", 0.0)?,
            "fade_in": num_or(&s.fade_in, "The sound fade in", 0.0)?,
            "fade_out": num_or(&s.fade_out, "The sound fade out", 0.0)?,
        }));
    }
    if !audio.is_empty() {
        v["audio"] = json!(audio);
    }
    if let Some(c) = colour_json(&e.bright, &e.contrast, &e.sat, "The film")? {
        v["color"] = c;
    }
    let mut overlays = Vec::new();
    for o in &e.overlays {
        overlays.push(overlay_json(o)?);
    }
    if !overlays.is_empty() {
        v["overlays"] = json!(overlays);
    }
    Ok(v)
}

fn s(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Number(n) => crate::animui::nice(n.as_f64().unwrap_or(0.0)),
        other => other.as_str().unwrap_or("").to_owned(),
    }
}

/// The tracks of an answer of `video.edit_split` back into what the window keeps.
pub fn tracks_from_json(v: &Value) -> Vec<TrackUi> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let mut tr = TrackUi {
                volume: t["volume"].as_f64().map_or("1".into(), crate::animui::nice),
                mute: t["mute"].as_bool().unwrap_or(false),
                ..TrackUi::default()
            };
            if let Some(l) = t.get("layout").filter(|l| l.is_object()) {
                tr.anchor = ANCHORS
                    .iter()
                    .position(|(_, w)| Some(*w) == l["anchor"].as_str())
                    .unwrap_or(4);
                tr.scale = l["scale"]
                    .as_f64()
                    .map_or("0.3".into(), crate::animui::nice);
                tr.opacity = l["opacity"]
                    .as_f64()
                    .map_or("1".into(), crate::animui::nice);
            }
            for c in t["clips"].as_array().into_iter().flatten() {
                let mut cu = ClipUi::new(c["path"].as_str().unwrap_or(""));
                cu.trim_start = match c["trim_start"].as_f64() {
                    Some(x) if x != 0.0 => crate::animui::nice(x),
                    _ => String::new(),
                };
                cu.trim_end = s(&c["trim_end"]);
                cu.start = s(&c["start"]);
                cu.volume = c["volume"].as_f64().map_or("1".into(), crate::animui::nice);
                if let Some(tr) = c.get("transition").filter(|t| t.is_object()) {
                    cu.transition = TRANSITIONS
                        .iter()
                        .position(|(_, w)| Some(*w) == tr["kind"].as_str())
                        .unwrap_or(0);
                    cu.trans_secs = tr["duration"]
                        .as_f64()
                        .map_or("0.5".into(), crate::animui::nice);
                }
                if let Some(col) = c.get("color").filter(|t| t.is_object()) {
                    cu.bright = col["brightness"]
                        .as_f64()
                        .map_or("0".into(), crate::animui::nice);
                    cu.contrast = col["contrast"]
                        .as_f64()
                        .map_or("1".into(), crate::animui::nice);
                    cu.sat = col["saturation"]
                        .as_f64()
                        .map_or("1".into(), crate::animui::nice);
                }
                tr.clips.push(cu);
            }
            tr
        })
        .collect()
}

/// The short words of a clip row: its file name and where it lies in the plan, when known.
pub fn clip_row(c: &ClipUi, placed: Option<(f64, f64)>) -> String {
    let name = std::path::Path::new(c.path.trim())
        .file_name()
        .map_or("(no file)".to_owned(), |n| n.to_string_lossy().into_owned());
    match placed {
        Some((a, b)) => format!(
            "{name}  {} to {} s",
            crate::animui::nice(a),
            crate::animui::nice(b)
        ),
        None => name,
    }
}

/// Where each clip lies in a plan's timeline: `(track, clip) -> (start, end)`.
pub fn placed(plan: &Option<Value>, track: usize, clip: usize) -> Option<(f64, f64)> {
    plan.as_ref()?["timeline"]["clips"]
        .as_array()?
        .iter()
        .find(|p| {
            p["track"].as_u64() == Some(track as u64) && p["clip"].as_u64() == Some(clip as u64)
        })
        .map(|p| {
            (
                p["start"].as_f64().unwrap_or(0.0),
                p["end"].as_f64().unwrap_or(0.0),
            )
        })
}

// ------------------------------------------------------------------ the window

#[derive(Debug)]
enum Act {
    AddClip(String),
    RemoveClip,
    MoveClip(isize),
    AddTrack,
    RemoveTrack,
    Split,
    AddOverlay,
    RemoveOverlay,
    AddSound,
    RemoveSound,
    Check,
    Render,
    Cancel,
    UseLastFilm,
    Close,
}

/// A text box with its words for a screen reader and its tip.
fn field(
    ui: &mut egui::Ui,
    text: &mut String,
    width: f32,
    name: &str,
    key: &str,
) -> egui::Response {
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(width));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    crate::tips::on(r, key, name, None)
}

/// A button with its tip; `why_not` greys it.
fn button(ui: &mut egui::Ui, label: &str, name: &str, key: &str, why_not: Option<&str>) -> bool {
    let enabled = why_not.is_none();
    let r = ui.add_enabled(enabled, egui::Button::new(label));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    crate::tips::on(r, key, name, why_not).clicked()
}

fn list_combo(
    ui: &mut egui::Ui,
    id: &str,
    name: &str,
    key: &str,
    list: &[(&'static str, &'static str)],
    cur: &mut usize,
) {
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text(list[(*cur).min(list.len() - 1)].0)
        .show_ui(ui, |ui| {
            for (i, (label, _)) in list.iter().enumerate() {
                ui.selectable_value(cur, i, *label);
            }
        });
    let r = crate::tips::on(r.response, key, name, None);
    r.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, name));
}

impl Shell {
    /// The Edit film button of the Render window: open the window.
    pub fn film_edit_open(&mut self) {
        self.video.edit.open = true;
        self.video.publish.open = false;
    }

    fn film_edit_output(&self) -> String {
        let e = &self.video.edit;
        let ext =
            crate::videoui::FORMATS[self.video.format.min(crate::videoui::FORMATS.len() - 1)].1;
        if e.output.trim().is_empty() {
            self.export_path(&format!("edited.{ext}"))
                .display()
                .to_string()
        } else {
            self.export_path(e.output.trim()).display().to_string()
        }
    }

    /// The arguments of a plan or render: the clips and what is on them, and the film settings
    /// of the Render window.
    pub fn film_edit_request_args(&self) -> Result<Value, String> {
        let mut a = edit_args(&self.video.edit)?;
        let choices = self.video_choices();
        let codec = self
            .video
            .encoder
            .checked_sub(1)
            .and_then(|i| choices.get(i))
            .or(choices.first())
            .map(|(c, _)| *c)
            .ok_or("There is no encoder for this format on this machine.")?;
        let ext =
            crate::videoui::FORMATS[self.video.format.min(crate::videoui::FORMATS.len() - 1)].1;
        if ext == "gif" {
            return Err("The film editor makes mp4, mkv, webm or mov: choose another format in the Render window.".into());
        }
        a["codec"] = json!(codec);
        a["crf"] = json!(crate::videoui::QUALITY[self.video.quality.min(2)].1);
        if let Some((w, h)) =
            crate::videoui::SIZES[self.video.size.min(crate::videoui::SIZES.len() - 1)].1
        {
            a["width"] = json!(w);
            a["height"] = json!(h);
        }
        if !self.video.fps_text.trim().is_empty() {
            let f = parse_number(&self.video.fps_text)
                .filter(|f| (1.0..=240.0).contains(f))
                .ok_or("Frames a second must be a number from 1 to 240.")?;
            a["fps"] = json!(f);
        }
        a["output"] = json!(self.film_edit_output());
        a["overwrite"] = json!(self.video.edit.replace);
        a["fallback"] = json!(true);
        Ok(a)
    }

    fn film_edit_send(&mut self, name: &str, render: bool) {
        let mut args = match self.film_edit_request_args() {
            Ok(a) => a,
            Err(e) => {
                self.video.edit.error = Some(e);
                return;
            }
        };
        let Some(l) = &self.live else {
            self.video.edit.error = Some("Open a part or an assembly first.".into());
            return;
        };
        if render {
            let folder = l
                .host
                .run(|s, _| s.project_dir.clone())
                .flatten()
                .unwrap_or_else(std::env::temp_dir);
            let (progress, cancel) = crate::videoui::temp_files(&folder, std::process::id() + 1);
            let _ = std::fs::remove_file(&progress);
            let _ = std::fs::remove_file(&cancel);
            args["progress_file"] = json!(progress.display().to_string());
            args["cancel_file"] = json!(cancel.display().to_string());
            let e = &mut self.video.edit;
            e.progress_path = Some(progress);
            e.cancel_path = Some(cancel);
            e.progress = None;
            e.last_poll = None;
            e.busy = true;
            e.result = None;
        }
        l.command(name, args.clone());
        let e = &mut self.video.edit;
        e.error = None;
        e.note = None;
        e.last_args = Some(args);
    }

    fn film_edit_split(&mut self) {
        let e = &self.video.edit;
        let at = match parse_number(&e.split_at) {
            Some(a) if a >= 0.0 => a,
            _ => {
                self.video.edit.error = Some("Split at must be a number of seconds.".into());
                return;
            }
        };
        let args = match edit_args(e) {
            Ok(a) => a,
            Err(m) => {
                self.video.edit.error = Some(m);
                return;
            }
        };
        let fps = parse_number(&self.video.fps_text)
            .filter(|f| (1.0..=240.0).contains(f))
            .unwrap_or(30.0);
        if let Some(l) = &self.live {
            l.command(
                "video.edit_split",
                json!({"tracks": args["tracks"], "fps": fps, "track": e.sel_track, "at": at}),
            );
            self.video.edit.error = None;
        }
    }

    /// The answers of the three edit commands. `true`: handled.
    pub fn film_edit_answered(&mut self, name: &str, result: &Value) -> bool {
        let ok = result["ok"] == json!(true);
        let msg = result["error"]["message"]
            .as_str()
            .unwrap_or("The command did not work.")
            .to_owned();
        let e = &mut self.video.edit;
        e.answers += 1;
        match name {
            "video.edit_plan" => {
                if ok {
                    let r = &result["result"];
                    e.note = Some(format!(
                        "The film is {} s long, {} pictures.",
                        crate::animui::nice(
                            (r["duration"].as_f64().unwrap_or(0.0) * 100.0).round() / 100.0
                        ),
                        r["frames"].as_u64().unwrap_or(0)
                    ));
                    e.plan = Some(r.clone());
                } else {
                    e.error = Some(msg);
                }
            }
            "video.edit_render" => {
                e.busy = false;
                if ok {
                    let r = &result["result"];
                    e.result = Some(format!(
                        "Film made: {} ({}, {} pictures, {})",
                        r["output"].as_str().unwrap_or(""),
                        crate::videoui::size_words(r["bytes"].as_u64().unwrap_or(0)),
                        r["frames_encoded"].as_u64().unwrap_or(0),
                        r["encoder"].as_str().unwrap_or("")
                    ));
                    e.progress = Some(crate::videoui::FilmProgress {
                        percent: 100.0,
                        frame: 0,
                        state: "done".into(),
                    });
                } else if result["error"]["code"] == json!("cancelled") {
                    e.note = Some("The film was cancelled.".into());
                } else {
                    e.error = Some(msg);
                }
            }
            "video.edit_split" => {
                if ok {
                    let r = &result["result"];
                    let tracks = tracks_from_json(&r["tracks"]);
                    if !tracks.is_empty() {
                        // the other tracks keep what was typed beyond the clips (volume, layout)
                        e.tracks = tracks;
                        e.sel_clip = r["second"].as_u64().unwrap_or(0) as usize;
                        e.plan = None;
                        e.note = Some("The clip was cut in two.".into());
                    }
                } else {
                    e.error = Some(msg);
                }
            }
            _ => return false,
        }
        true
    }

    fn film_edit_poll(&mut self, ctx: &egui::Context) {
        let e = &mut self.video.edit;
        if !e.busy {
            return;
        }
        ctx.request_repaint_after(crate::videoui::POLL);
        if e.last_poll
            .is_some_and(|t| t.elapsed() < crate::videoui::POLL)
        {
            return;
        }
        e.last_poll = Some(std::time::Instant::now());
        if let Some(p) = e
            .progress_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| crate::videoui::parse_progress(&t))
        {
            e.progress = Some(p);
        }
    }

    /// The window.
    pub fn film_edit_ui(&mut self, ctx: &egui::Context) {
        if !self.video.edit.open {
            return;
        }
        self.video_ask_caps();
        self.film_edit_poll(ctx);
        let hint_output = self.film_edit_output();
        let mut e = std::mem::take(&mut self.video.edit);
        let mut act: Vec<Act> = Vec::new();
        let screen = ctx.content_rect();
        let last_film = self.video.result.is_some();
        let settings = format!(
            "Film settings (set in the Render window): {}, {}, {}, {}.",
            crate::videoui::FORMATS[self.video.format.min(4)].0,
            crate::videoui::QUALITY[self.video.quality.min(2)].0,
            crate::videoui::SIZES[self.video.size.min(crate::videoui::SIZES.len() - 1)].0,
            if self.video.fps_text.trim().is_empty() {
                "frames a second as the animation".to_owned()
            } else {
                format!("{} frames a second", self.video.fps_text.trim())
            }
        );
        egui::Window::new("Film editor")
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 40.0).clamp(300.0, 560.0));
                ui.horizontal(|ui| {
                    for (i, name) in TABS.iter().enumerate() {
                        let r = ui.selectable_label(e.tab == i, *name);
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::Button, true, e.tab == i, *name)
                        });
                        if crate::tips::on(r, "edit:Tab", name, None).clicked() {
                            e.tab = i;
                        }
                    }
                });
                film_strip(ui, &mut e);
                let room = (screen.height() - 190.0).clamp(120.0, 420.0);
                egui::ScrollArea::vertical()
                    .id_salt("film_edit_scroll")
                    .max_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match e.tab {
                        0 => clips_tab(ui, &mut e, &mut act, last_film),
                        1 => overlays_tab(ui, &mut e, &mut act),
                        2 => sound_tab(ui, &mut e, &mut act),
                        _ => make_tab(ui, &mut e, &mut act, &settings, &hint_output),
                    });
                if let Some(m) = &e.error {
                    ui.label(RichText::new(m).color(crate::theme::tokens_of(ui).danger));
                }
                if let Some(m) = &e.note {
                    ui.label(RichText::new(m).weak());
                }
                ui.horizontal(|ui| {
                    if button(ui, "Close", "Close film editor", "edit:Close", None) {
                        act.push(Act::Close);
                    }
                });
            });
        self.video.edit = e;
        for a in act {
            self.film_edit_act(a);
        }
    }

    fn film_edit_act(&mut self, a: Act) {
        match a {
            Act::Close => self.video.edit.open = false,
            Act::UseLastFilm => {
                if let Some((p, ..)) = self.video.result.clone() {
                    self.film_edit_add(&p);
                }
            }
            Act::AddClip(p) => self.film_edit_add(&p),
            Act::RemoveClip => {
                let e = &mut self.video.edit;
                if let Some(t) = e.tracks.get_mut(e.sel_track)
                    && e.sel_clip < t.clips.len()
                {
                    t.clips.remove(e.sel_clip);
                    e.sel_clip = e.sel_clip.min(t.clips.len().saturating_sub(1));
                    e.plan = None;
                }
            }
            Act::MoveClip(d) => {
                let e = &mut self.video.edit;
                if let Some(t) = e.tracks.get_mut(e.sel_track) {
                    let to = e.sel_clip as isize + d;
                    if to >= 0 && (to as usize) < t.clips.len() && e.sel_clip < t.clips.len() {
                        t.clips.swap(e.sel_clip, to as usize);
                        e.sel_clip = to as usize;
                        e.plan = None;
                    }
                }
            }
            Act::AddTrack => {
                let e = &mut self.video.edit;
                e.tracks.push(TrackUi::default());
                e.sel_track = e.tracks.len() - 1;
                e.sel_clip = 0;
            }
            Act::RemoveTrack => {
                let e = &mut self.video.edit;
                if e.tracks.len() > 1 && e.sel_track > 0 {
                    e.tracks.remove(e.sel_track);
                    e.sel_track = 0;
                    e.sel_clip = 0;
                    e.plan = None;
                }
            }
            Act::Split => self.film_edit_split(),
            Act::AddOverlay => {
                let e = &mut self.video.edit;
                e.overlays.push(OverlayUi::new(e.new_overlay));
                e.sel_overlay = e.overlays.len() - 1;
            }
            Act::RemoveOverlay => {
                let e = &mut self.video.edit;
                if e.sel_overlay < e.overlays.len() {
                    e.overlays.remove(e.sel_overlay);
                    e.sel_overlay = e.sel_overlay.min(e.overlays.len().saturating_sub(1));
                }
            }
            Act::AddSound => {
                let e = &mut self.video.edit;
                let p = std::mem::take(&mut e.new_sound);
                e.sounds.push(SoundUi::new(p.trim()));
                e.sel_sound = e.sounds.len() - 1;
            }
            Act::RemoveSound => {
                let e = &mut self.video.edit;
                if e.sel_sound < e.sounds.len() {
                    e.sounds.remove(e.sel_sound);
                    e.sel_sound = e.sel_sound.min(e.sounds.len().saturating_sub(1));
                }
            }
            Act::Check => self.film_edit_send("video.edit_plan", false),
            Act::Render => self.film_edit_send("video.edit_render", true),
            Act::Cancel => {
                if let Some(p) = &self.video.edit.cancel_path {
                    let _ = std::fs::write(p, b"cancel\n");
                }
            }
        }
    }

    /// A clip on the selected track (a new one when the selected track is not there).
    pub fn film_edit_add(&mut self, path: &str) {
        let e = &mut self.video.edit;
        if e.sel_track >= e.tracks.len() {
            e.sel_track = 0;
        }
        let t = &mut e.tracks[e.sel_track];
        t.clips.push(ClipUi::new(path.trim()));
        e.sel_clip = t.clips.len() - 1;
        e.plan = None;
    }
}

/// The strip of clips along the time: one row for each track, a block for each clip where the plan
/// says it lies (known after Check film).
fn film_strip(ui: &mut egui::Ui, e: &mut EditUi) {
    const ROW: f32 = 14.0;
    let rows = e.tracks.len().max(1);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ROW * rows as f32 + 4.0),
        egui::Sense::hover(),
    );
    let t = crate::theme::tokens_of(ui);
    ui.painter().rect_filled(rect, 3.0, t.well);
    e.strip.clear();
    let duration = e
        .plan
        .as_ref()
        .and_then(|p| p["duration"].as_f64())
        .unwrap_or(0.0);
    if duration <= 0.0 {
        ui.painter().text(
            rect.left_center() + egui::vec2(6.0, 0.0),
            egui::Align2::LEFT_CENTER,
            "Press Check film to see where the clips lie.",
            egui::FontId::proportional(11.0),
            t.text_muted,
        );
        return;
    }
    for (ti, track) in e.tracks.iter().enumerate() {
        for ci in 0..track.clips.len() {
            let Some((a, b)) = placed(&e.plan, ti, ci) else {
                continue;
            };
            let x0 = rect.left() + rect.width() * (a / duration) as f32;
            let x1 = rect.left() + rect.width() * (b / duration) as f32;
            let y = rect.top() + 2.0 + ROW * ti as f32;
            let r = egui::Rect::from_min_max(
                egui::pos2(x0, y),
                egui::pos2(x1.max(x0 + 2.0), y + ROW - 2.0),
            );
            let sel = ti == e.sel_track && ci == e.sel_clip;
            ui.painter()
                .rect_filled(r, 2.0, if sel { t.accent } else { t.accent_soft });
            ui.painter().rect_stroke(
                r,
                2.0,
                egui::Stroke::new(1.0, t.border_strong),
                egui::StrokeKind::Inside,
            );
            e.strip.push((ti, ci, x0, x1));
        }
    }
}

fn clips_tab(ui: &mut egui::Ui, e: &mut EditUi, act: &mut Vec<Act>, last_film: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Track");
        for i in 0..e.tracks.len() {
            let name = if i == 0 {
                "Main".to_owned()
            } else {
                format!("Layer {i}")
            };
            let r = ui.selectable_label(e.sel_track == i, &name);
            r.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::Button,
                    true,
                    e.sel_track == i,
                    format!("Track {name}"),
                )
            });
            if crate::tips::on(r, "edit:Track row", &format!("Track {name}"), None).clicked() {
                e.sel_track = i;
                e.sel_clip = 0;
            }
        }
        if button(ui, "Add track", "Add track", "edit:Add track", None) {
            act.push(Act::AddTrack);
        }
        let why = (e.sel_track == 0).then_some("The main track stays");
        if button(ui, "Remove track", "Remove track", "edit:Remove track", why) {
            act.push(Act::RemoveTrack);
        }
    });
    let main = e.sel_track == 0;
    let st = e.sel_track.min(e.tracks.len() - 1);
    // the clips of the track
    for ci in 0..e.tracks[st].clips.len() {
        let label = clip_row(&e.tracks[st].clips[ci], placed(&e.plan, st, ci));
        let sel = e.sel_clip == ci;
        let r = ui.selectable_label(sel, format!("{}. {label}", ci + 1));
        r.widget_info(|| {
            WidgetInfo::selected(WidgetType::Button, true, sel, format!("Clip {}", ci + 1))
        });
        if crate::tips::on(r, "edit:Clip row", &format!("Clip {}", ci + 1), None).clicked() {
            e.sel_clip = ci;
        }
    }
    ui.horizontal(|ui| {
        ui.label("File");
        field(
            ui,
            &mut e.new_sound,
            250.0,
            "New clip file",
            "edit:Clip file",
        );
        let ok = !e.new_sound.trim().is_empty();
        let why = (!ok).then_some("Type the path of a video or picture first");
        if button(ui, "Add clip", "Add clip", "edit:Add clip", why) {
            let p = std::mem::take(&mut e.new_sound);
            act.push(Act::AddClip(p));
        }
        let why = (!last_film).then_some("No film has been made in the Render window yet");
        if button(
            ui,
            "Use last film",
            "Use last film",
            "edit:Use last film",
            why,
        ) {
            act.push(Act::UseLastFilm);
        }
    });
    let has = e.sel_clip < e.tracks[st].clips.len();
    if has {
        let ci = e.sel_clip;
        let n = e.tracks[st].clips.len();
        ui.horizontal(|ui| {
            let why = (ci == 0).then_some("This is the first clip");
            if button(ui, "Earlier", "Move clip earlier", "edit:Clip earlier", why) {
                act.push(Act::MoveClip(-1));
            }
            let why = (ci + 1 >= n).then_some("This is the last clip");
            if button(ui, "Later", "Move clip later", "edit:Clip later", why) {
                act.push(Act::MoveClip(1));
            }
            if button(ui, "Remove clip", "Remove clip", "edit:Remove clip", None) {
                act.push(Act::RemoveClip);
            }
        });
        let c = &mut e.tracks[st].clips[ci];
        egui::Grid::new("film_clip_grid")
            .num_columns(4)
            .show(ui, |ui| {
                ui.label("File");
                field(ui, &mut c.path, 180.0, "Clip path", "edit:Clip path");
                ui.label("Volume");
                field(ui, &mut c.volume, 50.0, "Clip volume", "edit:Clip volume");
                ui.end_row();
                ui.label("Trim start (s)");
                field(ui, &mut c.trim_start, 60.0, "Trim start", "edit:Trim start");
                ui.label("Trim end (s)");
                field(ui, &mut c.trim_end, 60.0, "Trim end", "edit:Trim end");
                ui.end_row();
                if main && ci > 0 {
                    ui.label("Joins with");
                    list_combo(
                        ui,
                        "film_trans",
                        "Transition",
                        "edit:Transition",
                        TRANSITIONS,
                        &mut c.transition,
                    );
                    ui.label("Length (s)");
                    field(
                        ui,
                        &mut c.trans_secs,
                        60.0,
                        "Transition length",
                        "edit:Transition length",
                    );
                    ui.end_row();
                } else if !main {
                    ui.label("Starts at (s)");
                    field(ui, &mut c.start, 60.0, "Clip start", "edit:Clip start");
                    ui.end_row();
                }
                ui.label("Brightness");
                field(
                    ui,
                    &mut c.bright,
                    60.0,
                    "Clip brightness",
                    "edit:Clip brightness",
                );
                ui.label("Contrast");
                field(
                    ui,
                    &mut c.contrast,
                    60.0,
                    "Clip contrast",
                    "edit:Clip contrast",
                );
                ui.end_row();
                ui.label("Saturation");
                field(
                    ui,
                    &mut c.sat,
                    60.0,
                    "Clip saturation",
                    "edit:Clip saturation",
                );
                ui.end_row();
            });
    }
    ui.horizontal(|ui| {
        ui.label("Split at (s)");
        field(ui, &mut e.split_at, 60.0, "Split time", "edit:Split time");
        let why = e
            .split_at
            .trim()
            .is_empty()
            .then_some("Type the time of the film where to cut");
        if button(ui, "Split", "Split clip", "edit:Split", why) {
            act.push(Act::Split);
        }
    });
    if !main {
        let t = &mut e.tracks[st];
        ui.horizontal(|ui| {
            ui.label("Layer: corner");
            list_combo(
                ui,
                "film_track_anchor",
                "Track corner",
                "edit:Track corner",
                ANCHORS,
                &mut t.anchor,
            );
            ui.label("size");
            field(ui, &mut t.scale, 44.0, "Track size", "edit:Track size");
            ui.label("opacity");
            field(
                ui,
                &mut t.opacity,
                44.0,
                "Track opacity",
                "edit:Track opacity",
            );
        });
    }
    let t = &mut e.tracks[st];
    ui.horizontal(|ui| {
        ui.label("Track volume");
        field(ui, &mut t.volume, 50.0, "Track volume", "edit:Track volume");
        let r = crate::theme::paint::checkbox(ui, &mut t.mute, "Mute track");
        let on = t.mute;
        r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Mute track"));
        crate::tips::on(r, "edit:Mute track", "Mute track", None);
    });
}

fn overlays_tab(ui: &mut egui::Ui, e: &mut EditUi, act: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        list_combo(
            ui,
            "film_new_overlay",
            "New overlay kind",
            "edit:Overlay kind",
            OVERLAYS,
            &mut e.new_overlay,
        );
        if button(ui, "Add overlay", "Add overlay", "edit:Add overlay", None) {
            act.push(Act::AddOverlay);
        }
        let why = e.overlays.is_empty().then_some("There is no overlay");
        if button(
            ui,
            "Remove overlay",
            "Remove overlay",
            "edit:Remove overlay",
            why,
        ) {
            act.push(Act::RemoveOverlay);
        }
    });
    for i in 0..e.overlays.len() {
        let label = format!("{}. {}", i + 1, OVERLAYS[e.overlays[i].kind.min(3)].0);
        let sel = e.sel_overlay == i;
        let r = ui.selectable_label(sel, &label);
        r.widget_info(|| {
            WidgetInfo::selected(WidgetType::Button, true, sel, format!("Overlay {}", i + 1))
        });
        if crate::tips::on(r, "edit:Overlay row", &format!("Overlay {}", i + 1), None).clicked() {
            e.sel_overlay = i;
        }
    }
    let Some(o) = e.overlays.get_mut(e.sel_overlay) else {
        ui.label(
            RichText::new(
                "Logos, text bands, subtitles and watermarks are drawn on the whole film.",
            )
            .weak(),
        );
        return;
    };
    let kind = OVERLAYS[o.kind.min(3)].1;
    egui::Grid::new("film_overlay_grid")
        .num_columns(4)
        .show(ui, |ui| {
            if matches!(kind, "logo" | "watermark") {
                ui.label("Picture file");
                field(ui, &mut o.file, 200.0, "Overlay file", "edit:Overlay file");
                ui.end_row();
            }
            if matches!(kind, "text_band" | "watermark") {
                ui.label("Text");
                field(ui, &mut o.text, 200.0, "Overlay text", "edit:Overlay text");
                ui.end_row();
            }
            if matches!(kind, "logo" | "watermark") {
                ui.label("Corner");
                list_combo(
                    ui,
                    "film_overlay_anchor",
                    "Overlay corner",
                    "edit:Overlay corner",
                    ANCHORS,
                    &mut o.anchor,
                );
                ui.end_row();
            }
            if kind == "text_band" {
                ui.label("Place");
                let r = crate::theme::paint::checkbox(ui, &mut o.bottom, "Band at the bottom");
                let on = o.bottom;
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Checkbox, true, on, "Band at the bottom")
                });
                crate::tips::on(r, "edit:Overlay band", "Band at the bottom", None);
                ui.end_row();
            }
            if kind != "subtitles" {
                ui.label("Size (share)");
                field(ui, &mut o.size, 60.0, "Overlay size", "edit:Overlay size");
                ui.label("Opacity");
                field(
                    ui,
                    &mut o.opacity,
                    60.0,
                    "Overlay opacity",
                    "edit:Overlay opacity",
                );
                ui.end_row();
            }
            if matches!(kind, "logo" | "text_band") {
                ui.label("Shown from (s)");
                field(ui, &mut o.from, 60.0, "Overlay from", "edit:Overlay from");
                ui.label("to (s)");
                field(ui, &mut o.to, 60.0, "Overlay to", "edit:Overlay to");
                ui.end_row();
            }
        });
    if kind == "subtitles" {
        ui.label("One line each: start, end, then the words (seconds of the film).");
        let r = ui.add(
            egui::TextEdit::multiline(&mut o.lines)
                .desired_width(380.0)
                .desired_rows(4),
        );
        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Subtitle lines"));
        crate::tips::on(r, "edit:Subtitle lines", "Subtitle lines", None);
    }
}

fn sound_tab(ui: &mut egui::Ui, e: &mut EditUi, act: &mut Vec<Act>) {
    ui.label(RichText::new("Sound").strong());
    ui.horizontal(|ui| {
        ui.label("File");
        field(
            ui,
            &mut e.new_sound,
            250.0,
            "New sound file",
            "edit:Sound file",
        );
        let ok = !e.new_sound.trim().is_empty();
        let why = (!ok).then_some("Type the path of a sound file first");
        if button(ui, "Add sound", "Add sound", "edit:Add sound", why) {
            act.push(Act::AddSound);
        }
        let why = e.sounds.is_empty().then_some("There is no sound");
        if button(ui, "Remove sound", "Remove sound", "edit:Remove sound", why) {
            act.push(Act::RemoveSound);
        }
    });
    for i in 0..e.sounds.len() {
        let label = format!(
            "{}. {}",
            i + 1,
            clip_row(&ClipUi::new(&e.sounds[i].path), None)
        );
        let sel = e.sel_sound == i;
        let r = ui.selectable_label(sel, &label);
        r.widget_info(|| {
            WidgetInfo::selected(WidgetType::Button, true, sel, format!("Sound {}", i + 1))
        });
        if crate::tips::on(r, "edit:Sound row", &format!("Sound {}", i + 1), None).clicked() {
            e.sel_sound = i;
        }
    }
    if let Some(s) = e.sounds.get_mut(e.sel_sound) {
        egui::Grid::new("film_sound_grid")
            .num_columns(4)
            .show(ui, |ui| {
                ui.label("Volume");
                field(ui, &mut s.volume, 50.0, "Sound volume", "edit:Sound volume");
                ui.label("Starts at (s)");
                field(ui, &mut s.offset, 50.0, "Sound offset", "edit:Sound offset");
                ui.end_row();
                ui.label("Fade in (s)");
                field(
                    ui,
                    &mut s.fade_in,
                    50.0,
                    "Sound fade in",
                    "edit:Sound fade in",
                );
                ui.label("Fade out (s)");
                field(
                    ui,
                    &mut s.fade_out,
                    50.0,
                    "Sound fade out",
                    "edit:Sound fade out",
                );
                ui.end_row();
            });
    }
    ui.separator();
    ui.label(RichText::new("Colour of the whole film").strong());
    ui.horizontal(|ui| {
        ui.label("Brightness");
        field(
            ui,
            &mut e.bright,
            50.0,
            "Film brightness",
            "edit:Film brightness",
        );
        ui.label("Contrast");
        field(
            ui,
            &mut e.contrast,
            50.0,
            "Film contrast",
            "edit:Film contrast",
        );
        ui.label("Saturation");
        field(
            ui,
            &mut e.sat,
            50.0,
            "Film saturation",
            "edit:Film saturation",
        );
    });
}

fn make_tab(ui: &mut egui::Ui, e: &mut EditUi, act: &mut Vec<Act>, settings: &str, hint: &str) {
    ui.label(RichText::new(settings).weak());
    ui.horizontal(|ui| {
        ui.label("Film file");
        let r = ui.add(
            egui::TextEdit::singleline(&mut e.output)
                .desired_width(280.0)
                .hint_text(hint),
        );
        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Edited film file"));
        crate::tips::on(r, "edit:Film file", "Edited film file", None);
    });
    ui.horizontal(|ui| {
        let r = crate::theme::paint::checkbox(ui, &mut e.replace, "Replace edited film");
        let on = e.replace;
        r.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, true, on, "Replace edited film")
        });
        crate::tips::on(r, "edit:Replace film", "Replace edited film", None);
        let why = e.busy.then_some("A film is being made");
        if button(ui, "Check film", "Check film", "edit:Check film", why) {
            act.push(Act::Check);
        }
        let label = if e.busy {
            "Rendering..."
        } else {
            "Render film"
        };
        if button(ui, label, "Render edited film", "edit:Render film", why) {
            act.push(Act::Render);
        }
        if e.busy && button(ui, "Cancel", "Cancel edited film", "edit:Cancel film", None) {
            act.push(Act::Cancel);
        }
    });
    if let Some(p) = &e.progress {
        let f = (p.percent / 100.0) as f32;
        let words = crate::videoui::percent_words(p.percent);
        let value = f64::from(f);
        let bar = ui.add(egui::ProgressBar::new(f).text(words).desired_width(300.0));
        bar.widget_info(|| {
            let mut i =
                WidgetInfo::labeled(WidgetType::ProgressIndicator, true, "Edited film progress");
            i.value = Some(value);
            i
        });
    }
    if let Some(r) = &e.result {
        ui.label(RichText::new(r).weak());
    }
}
