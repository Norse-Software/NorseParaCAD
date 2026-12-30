//! Publishing presets for a film (F15.3): size, pictures a second and bitrates for the usual
//! places a film is shown, chapters, and a description text made from the project (title, date,
//! parts list, parameters). Everything is kept on this machine in a sidecar file next to the film
//! (`film.mp4` gets `film.publish.json`, and `film.description.txt` for the text); nothing is
//! uploaded anywhere.
//!
//! * [`PRESETS`], [`preset`], [`PublishSettings`]: the presets and a chosen one with changes.
//! * [`Chapter`], [`timestamp`], [`parse_time`], [`check_chapters`]: the chapter list.
//! * [`ProjectInfo`], [`description_text`]: the description.
//! * [`Sidecar`], [`sidecar_path`], [`description_path`]: the files.

use crate::VideoError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// One publishing preset.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PublishPreset {
    /// The key used in commands (`web_1080p30` ...).
    pub name: &'static str,
    /// What a person reads in a list.
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// A codec name of `video.plan` (h264, hevc ...).
    pub codec: &'static str,
    /// The file ending (and container).
    pub container: &'static str,
    /// The video bitrate in kilobits a second.
    pub video_kbps: u32,
    /// The sound bitrate in kilobits a second (for when sound is added).
    pub audio_kbps: u32,
    /// The thumbnail size that goes with it.
    pub thumbnail: (u32, u32),
    /// When to use it.
    pub note: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn p(
    name: &'static str,
    label: &'static str,
    (width, height): (u32, u32),
    fps: f64,
    (codec, container): (&'static str, &'static str),
    (video_kbps, audio_kbps): (u32, u32),
    thumbnail: (u32, u32),
    note: &'static str,
) -> PublishPreset {
    PublishPreset {
        name,
        label,
        width,
        height,
        fps,
        codec,
        container,
        video_kbps,
        audio_kbps,
        thumbnail,
        note,
    }
}

/// The presets. The bitrates follow what the large video sites ask for in an upload of that size
/// and rate (standard dynamic range, 8 bits): generous, since the site encodes again.
pub const PRESETS: &[PublishPreset] = &[
    p(
        "web_720p30",
        "Web 720p, 30 fps",
        (1280, 720),
        30.0,
        ("h264", "mp4"),
        (5000, 128),
        (1280, 720),
        "Small file; fine for a quick demo or a forum post.",
    ),
    p(
        "web_1080p30",
        "Web 1080p, 30 fps",
        (1920, 1080),
        30.0,
        ("h264", "mp4"),
        (8000, 192),
        (1280, 720),
        "The usual choice for a video site.",
    ),
    p(
        "web_1080p60",
        "Web 1080p, 60 fps",
        (1920, 1080),
        60.0,
        ("h264", "mp4"),
        (12000, 192),
        (1280, 720),
        "Smooth motion: fast camera paths and turntables.",
    ),
    p(
        "web_1440p30",
        "Web 1440p, 30 fps",
        (2560, 1440),
        30.0,
        ("h264", "mp4"),
        (16000, 192),
        (1280, 720),
        "Sharper than 1080p; sites often give it a better encode.",
    ),
    p(
        "web_2160p30",
        "Web 4K (2160p), 30 fps",
        (3840, 2160),
        30.0,
        ("h264", "mp4"),
        (40000, 192),
        (1280, 720),
        "Full detail; large file and long render.",
    ),
    p(
        "web_2160p60",
        "Web 4K (2160p), 60 fps",
        (3840, 2160),
        60.0,
        ("h264", "mp4"),
        (60000, 192),
        (1280, 720),
        "Full detail and smooth motion; the largest.",
    ),
    p(
        "vertical_1080x1920",
        "Vertical 1080 x 1920, 30 fps",
        (1080, 1920),
        30.0,
        ("h264", "mp4"),
        (8000, 192),
        (1080, 1920),
        "For phones held upright: short clips.",
    ),
    p(
        "square_1080",
        "Square 1080 x 1080, 30 fps",
        (1080, 1080),
        30.0,
        ("h264", "mp4"),
        (6000, 192),
        (1080, 1080),
        "For feeds that show square posts.",
    ),
    p(
        "archive_1080p_hevc",
        "Archive 1080p, HEVC",
        (1920, 1080),
        30.0,
        ("hevc", "mkv"),
        (20000, 256),
        (1280, 720),
        "A high-quality copy to keep, not to upload.",
    ),
];

/// The preset with this name.
pub fn preset(name: &str) -> Option<&'static PublishPreset> {
    PRESETS.iter().find(|p| p.name == name)
}

/// A preset as chosen, with any value changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PublishSettings {
    pub preset: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    pub container: String,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub thumbnail_width: u32,
    pub thumbnail_height: u32,
}

/// Changes to a preset (all optional).
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PresetChanges {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub codec: Option<String>,
    pub video_kbps: Option<u32>,
    pub audio_kbps: Option<u32>,
}

const CODECS: [&str; 5] = ["h264", "h264_nvenc", "hevc", "hevc_nvenc", "av1"];

impl PublishSettings {
    /// The preset `name` with `changes`, checked: a known preset, even width and height of 16 to
    /// 7680, 1 to 240 pictures a second, a bitrate of 100 to 500000 kbit/s for video and 32 to
    /// 1024 for sound, and a codec of h264, h264_nvenc, hevc, hevc_nvenc or av1.
    pub fn new(name: &str, changes: &PresetChanges) -> Result<Self, VideoError> {
        let p = preset(name).ok_or_else(|| {
            let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
            VideoError::new(
                "unknown_preset",
                format!(
                    "There is no preset `{name}`; there are: {}.",
                    names.join(", ")
                ),
            )
        })?;
        let s = PublishSettings {
            preset: p.name.to_owned(),
            width: changes.width.unwrap_or(p.width),
            height: changes.height.unwrap_or(p.height),
            fps: changes.fps.unwrap_or(p.fps),
            codec: changes.codec.clone().unwrap_or_else(|| p.codec.to_owned()),
            container: p.container.to_owned(),
            video_kbps: changes.video_kbps.unwrap_or(p.video_kbps),
            audio_kbps: changes.audio_kbps.unwrap_or(p.audio_kbps),
            thumbnail_width: p.thumbnail.0,
            thumbnail_height: p.thumbnail.1,
        };
        s.check()?;
        Ok(s)
    }

    pub fn check(&self) -> Result<(), VideoError> {
        let bad = |m: String| VideoError::new("invalid_input", m);
        for (n, v) in [("width", self.width), ("height", self.height)] {
            if !(16..=7680).contains(&v) || v % 2 != 0 {
                return Err(bad(format!(
                    "`{n}` must be an even number of 16 to 7680 pixels, not {v}."
                )));
            }
        }
        if !self.fps.is_finite() || !(1.0..=240.0).contains(&self.fps) {
            return Err(bad(format!("`fps` must be 1 to 240, not {}.", self.fps)));
        }
        if !(100..=500_000).contains(&self.video_kbps) {
            return Err(bad("`video_kbps` must be 100 to 500000.".to_owned()));
        }
        if !(32..=1024).contains(&self.audio_kbps) {
            return Err(bad("`audio_kbps` must be 32 to 1024.".to_owned()));
        }
        if !CODECS.contains(&self.codec.as_str()) {
            return Err(bad(format!(
                "`codec` must be one of {}, not `{}`.",
                CODECS.join(", "),
                self.codec
            )));
        }
        Ok(())
    }

    /// The settings as options for `video.plan` / `video.encode` (add `frames_dir`, `fps` of the
    /// pictures and `output`): size, `output_fps`, codec and bitrate.
    pub fn encode_options(&self) -> Value {
        json!({
            "width": self.width,
            "height": self.height,
            "output_fps": self.fps,
            "codec": self.codec,
            "bitrate_kbps": self.video_kbps,
        })
    }
}

// ------------------------------------------------------------------ chapters

/// A time given as seconds or as text (`75`, `"1:15"`, `"0:01:15"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TimeInput {
    Seconds(f64),
    Text(String),
}

impl TimeInput {
    pub fn seconds(&self) -> Result<f64, VideoError> {
        match self {
            TimeInput::Seconds(s) if s.is_finite() && *s >= 0.0 => Ok(*s),
            TimeInput::Seconds(s) => Err(VideoError::new(
                "invalid_input",
                format!("`{s}` is not a time."),
            )),
            TimeInput::Text(t) => parse_time(t),
        }
    }
}

/// `"75"`, `"1:15"`, `"1:15.5"` or `"1:01:15"` as seconds.
pub fn parse_time(text: &str) -> Result<f64, VideoError> {
    let bad = || {
        VideoError::new(
            "invalid_input",
            format!("`{text}` is not a time; write seconds, m:ss or h:mm:ss."),
        )
    };
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return Err(bad());
    }
    let mut total = 0.0;
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let v: f64 = if last {
            part.parse().map_err(|_| bad())?
        } else {
            f64::from(part.parse::<u32>().map_err(|_| bad())?)
        };
        if !v.is_finite() || v < 0.0 || (i > 0 && v >= 60.0) {
            return Err(bad());
        }
        total = total * 60.0 + v;
    }
    Ok(total)
}

/// Seconds as a chapter time, rounded down to whole seconds: `m:ss` under an hour, else
/// `h:mm:ss` (0 → `0:00`, 75 → `1:15`, 3725 → `1:02:05`).
pub fn timestamp(seconds: f64) -> String {
    let t = seconds.max(0.0).floor() as u64;
    let (h, m, s) = (t / 3600, (t / 60) % 60, t % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// One chapter: where it starts and its title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Chapter {
    pub start: TimeInput,
    pub title: String,
}

/// A chapter with its start in seconds, as kept in the sidecar file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChapterAt {
    pub start_s: f64,
    pub title: String,
}

/// Check the chapters and give them in seconds, with warnings for what the large video sites
/// need before they show chapters: the first at 0:00, at least three, each at least 10 seconds
/// long (the last one to `duration` when it is known). A start that is not after the one before,
/// an empty title or a start past the end is an error.
pub fn check_chapters(
    list: &[Chapter],
    duration: Option<f64>,
) -> Result<(Vec<ChapterAt>, Vec<String>), VideoError> {
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for c in list {
        let s = c.start.seconds()?;
        let title = c.title.trim();
        if title.is_empty() {
            return Err(VideoError::new(
                "invalid_input",
                format!("The chapter at {} has no title.", timestamp(s)),
            ));
        }
        if let Some(prev) = out.last().map(|p: &ChapterAt| p.start_s)
            && s.floor() <= prev.floor()
        {
            return Err(VideoError::new(
                "invalid_input",
                format!(
                    "The chapter \"{title}\" starts at {}, not after the one before ({}).",
                    timestamp(s),
                    timestamp(prev)
                ),
            ));
        }
        if let Some(d) = duration
            && s >= d
        {
            return Err(VideoError::new(
                "invalid_input",
                format!(
                    "The chapter \"{title}\" starts at {}, after the end of the film ({}).",
                    timestamp(s),
                    timestamp(d)
                ),
            ));
        }
        out.push(ChapterAt {
            start_s: s,
            title: title.to_owned(),
        });
    }
    if out.is_empty() {
        return Ok((out, warnings));
    }
    if out[0].start_s.floor() != 0.0 {
        warnings.push(
            "The first chapter does not start at 0:00; most video sites then show no chapters."
                .to_owned(),
        );
    }
    if out.len() < 3 {
        warnings.push(format!(
            "There are {} chapters; most video sites show chapters only from three.",
            out.len()
        ));
    }
    for (i, c) in out.iter().enumerate() {
        let end = out.get(i + 1).map(|n| n.start_s).or(duration);
        if let Some(e) = end
            && e - c.start_s < 10.0
        {
            warnings.push(format!(
                "The chapter \"{}\" is {} seconds long; most video sites need at least 10.",
                c.title,
                (e - c.start_s).floor()
            ));
        }
    }
    Ok((out, warnings))
}

/// The chapter lines: `0:00 Intro`.
pub fn chapter_lines(list: &[ChapterAt]) -> Vec<String> {
    list.iter()
        .map(|c| format!("{} {}", timestamp(c.start_s), c.title))
        .collect()
}

// ------------------------------------------------------------------ the description

/// One line of the parts list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PartLine {
    pub name: String,
    #[serde(default = "one")]
    pub quantity: u32,
}

fn one() -> u32 {
    1
}

/// One parameter as shown: `name = value unit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ParamLine {
    pub name: String,
    /// The value as text (a number is written as given).
    pub value: String,
    #[serde(default)]
    pub unit: String,
}

/// What the description is made of.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ProjectInfo {
    pub title: String,
    /// A free text under the title.
    pub summary: String,
    /// `YYYY-MM-DD`, or empty.
    pub date: String,
    pub chapters: Vec<ChapterAt>,
    pub parts: Vec<PartLine>,
    pub parameters: Vec<ParamLine>,
    /// Ends the text with "Made with <program>."
    pub credit: bool,
}

/// The longest description most video sites take, in characters.
pub const DESCRIPTION_LIMIT: usize = 5000;

/// The description text. Blocks, each left out when empty, with one empty line between them:
///
/// ```text
/// <title>
///
/// <summary>
///
/// Date: <date>
///
/// Chapters:
/// 0:00 <title>
///
/// Parts:
/// <quantity> x <name>
///
/// Parameters:
/// <name> = <value> <unit>
///
/// Made with <program>.
/// ```
///
/// The text ends with one line break.
pub fn description_text(info: &ProjectInfo) -> String {
    let mut blocks: Vec<String> = Vec::new();
    if !info.title.trim().is_empty() {
        blocks.push(info.title.trim().to_owned());
    }
    if !info.summary.trim().is_empty() {
        blocks.push(info.summary.trim().to_owned());
    }
    if !info.date.trim().is_empty() {
        blocks.push(format!("Date: {}", info.date.trim()));
    }
    if !info.chapters.is_empty() {
        let mut b = vec!["Chapters:".to_owned()];
        b.extend(chapter_lines(&info.chapters));
        blocks.push(b.join("\n"));
    }
    if !info.parts.is_empty() {
        let mut b = vec!["Parts:".to_owned()];
        b.extend(
            info.parts
                .iter()
                .map(|p| format!("{} x {}", p.quantity, p.name.trim())),
        );
        blocks.push(b.join("\n"));
    }
    if !info.parameters.is_empty() {
        let mut b = vec!["Parameters:".to_owned()];
        b.extend(info.parameters.iter().map(|p| {
            let unit = p.unit.trim();
            if unit.is_empty() {
                format!("{} = {}", p.name, p.value)
            } else {
                format!("{} = {} {unit}", p.name, p.value)
            }
        }));
        blocks.push(b.join("\n"));
    }
    if info.credit {
        blocks.push(format!("Made with {}.", sf_core::names::APP_NAME));
    }
    let mut t = blocks.join("\n\n");
    t.push('\n');
    t
}

// ------------------------------------------------------------------ the sidecar file

/// The format name in the sidecar file.
pub fn sidecar_format() -> String {
    format!("{}-PUBLISH", sf_core::names::DOCUMENT_FORMAT)
}

/// `dir/film.mp4` → `dir/film.publish.json`.
pub fn sidecar_path(video: &Path) -> PathBuf {
    with_suffix(video, "publish.json")
}

/// `dir/film.mp4` → `dir/film.description.txt`.
pub fn description_path(video: &Path) -> PathBuf {
    with_suffix(video, "description.txt")
}

fn with_suffix(video: &Path, suffix: &str) -> PathBuf {
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "film".to_owned());
    video.with_file_name(format!("{stem}.{suffix}"))
}

/// What the sidecar file keeps. Unknown keys of an older or newer file are kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sidecar {
    pub format: String,
    pub version: u32,
    /// The film's file name (next to this file).
    pub video: String,
    #[serde(default)]
    pub settings: Option<PublishSettings>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub chapters: Vec<ChapterAt>,
    /// The thumbnail's file name or path.
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(flatten)]
    pub other: serde_json::Map<String, Value>,
}

impl Sidecar {
    pub fn new(video: &Path) -> Self {
        Sidecar {
            format: sidecar_format(),
            version: 1,
            video: video
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            settings: None,
            title: None,
            description: None,
            chapters: vec![],
            thumbnail: None,
            other: serde_json::Map::new(),
        }
    }

    /// The sidecar of `video`, or a new one when there is none.
    pub fn load(video: &Path) -> Result<Self, VideoError> {
        let p = sidecar_path(video);
        match std::fs::read_to_string(&p) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| {
                VideoError::new(
                    "bad_sidecar",
                    format!("`{}` could not be read: {e}", p.display()),
                )
                .with_hint("Fix or remove the file; it is made again.")
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Sidecar::new(video)),
            Err(e) => Err(VideoError::new(
                "bad_sidecar",
                format!("`{}` could not be read: {e}", p.display()),
            )),
        }
    }

    /// Write it next to `video`; returns the path.
    pub fn save(&self, video: &Path) -> Result<PathBuf, VideoError> {
        let p = sidecar_path(video);
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| VideoError::new("write_failed", e.to_string()))?;
        write_text(&p, &format!("{text}\n"))?;
        Ok(p)
    }
}

/// Write a text file whose folder must be there.
pub fn write_text(path: &Path, text: &str) -> Result<(), VideoError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        return Err(VideoError::new(
            "missing_folder",
            format!("The folder `{}` is not there.", parent.display()),
        ));
    }
    std::fs::write(path, text).map_err(|e| {
        VideoError::new(
            "write_failed",
            format!("`{}` could not be written: {e}", path.display()),
        )
    })
}
