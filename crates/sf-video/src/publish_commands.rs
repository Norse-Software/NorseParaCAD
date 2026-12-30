//! The commands of the thumbnail and the publishing presets (F15.3): `video.thumbnail`,
//! `video.publish_preset` and `video.description`. Nothing is uploaded: the results are files
//! next to the film. Registered by [`crate::commands::register`].

use crate::commands::VideoSession;
use crate::ffmpeg_program;
use crate::publish::{
    self, Chapter, ChapterAt, ParamLine, PartLine, PresetChanges, ProjectInfo, PublishSettings,
    Sidecar,
};
use crate::thumbnail::{ThumbnailOptions, make_thumbnail};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::session::Session;
use std::path::{Path, PathBuf};

const MODULE: &str = "video";

/// What the session keeps: the publishing settings chosen last (for a front end that has not
/// named a film yet).
#[derive(Default)]
pub struct PublishSession {
    pub settings: Option<PublishSettings>,
}

fn ffmpeg(s: &mut Session) -> String {
    s.ext::<VideoSession>()
        .ffmpeg
        .clone()
        .unwrap_or_else(ffmpeg_program)
}

fn path_in(s: &Session, p: &Path, write: bool) -> Result<PathBuf, CommandError> {
    s.resolve_path(&p.to_string_lossy(), write)
}

/// How the sidecar names a file: by its name when it is in the same folder, else in full.
fn name_beside(video: &Path, file: &Path) -> String {
    if file.parent() == video.parent() {
        file.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        file.display().to_string()
    }
}

// ------------------------------------------------------------------ thumbnail

fn thumbnail(s: &mut Session, mut o: ThumbnailOptions) -> CommandResult {
    o.check()?;
    if let Some(d) = &o.frames_dir {
        o.frames_dir = Some(path_in(s, d, false)?);
    }
    if let Some(p) = &o.image {
        o.image = Some(path_in(s, p, false)?);
    }
    if let Some(p) = &o.video {
        o.video = Some(path_in(s, p, false)?);
    }
    o.output = path_in(s, &o.output, true)?;
    let sidecar_video = match &o.sidecar_for {
        Some(v) => Some(path_in(s, v, true)?),
        None => None,
    };
    let program = ffmpeg(s);
    let (report, source, frame, bytes) = make_thumbnail(&o, &program)?;
    let mut sidecar = None;
    if let Some(v) = &sidecar_video {
        let mut sc = Sidecar::load(v)?;
        sc.thumbnail = Some(name_beside(v, &o.output));
        sidecar = Some(sc.save(v)?.display().to_string());
    }
    let mut out = Output::new(json!({
        "output": o.output.display().to_string(),
        "format": crate::thumbnail::output_format(&o.output)?,
        "bytes": bytes,
        "source": source,
        "frame": frame,
        "width": report.width,
        "height": report.height,
        "crop": report.crop,
        "lines": report.layout.lines,
        "safe": report.layout.safe,
        "text_box": report.layout.text_box,
        "plate": report.layout.plate,
        "plate_alpha": report.plate_alpha,
        "plate_colour": report.plate_colour,
        "text_colour": report.text_colour,
        "contrast": report.contrast,
        "title_cap_px": report.layout.title_cap_px,
        "title_scale": report.layout.title_scale,
        "sidecar": sidecar,
    }));
    for w in report.warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

// ------------------------------------------------------------------ presets

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PresetAction {
    /// Every preset, and the settings chosen in this session.
    List,
    /// The settings of a film's sidecar file (or of this session without `video`).
    Get,
    /// Choose a preset (with changes) for this session, and for a film's sidecar file.
    Set,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PresetInput {
    /// list, get or set.
    action: PresetAction,
    /// For set: the preset's name (see list).
    preset: Option<String>,
    /// A film (it need not be made yet): its sidecar file `<name>.publish.json` is read or written.
    video: Option<String>,
    /// For set: a width other than the preset's (even).
    width: Option<u32>,
    /// For set: a height other than the preset's (even).
    height: Option<u32>,
    /// For set: pictures a second other than the preset's.
    fps: Option<f64>,
    /// For set: h264, h264_nvenc, hevc, hevc_nvenc or av1.
    codec: Option<String>,
    /// For set: the video bitrate in kbit/s.
    video_kbps: Option<u32>,
    /// For set: the sound bitrate in kbit/s.
    audio_kbps: Option<u32>,
}

fn settings_json(st: Option<&PublishSettings>) -> Value {
    match st {
        Some(st) => json!({
            "settings": st,
            "encode_options": st.encode_options(),
            "preset": publish::preset(&st.preset),
        }),
        None => json!({"settings": null, "encode_options": null, "preset": null}),
    }
}

fn publish_preset(s: &mut Session, i: PresetInput) -> CommandResult {
    let video = match &i.video {
        Some(v) => Some(s.resolve_path(v, matches!(i.action, PresetAction::Set))?),
        None => None,
    };
    match i.action {
        PresetAction::List => Ok(Output::new(json!({
            "presets": publish::PRESETS,
            "current": s.ext::<PublishSession>().settings,
        }))),
        PresetAction::Get => {
            let st = match &video {
                Some(v) => Sidecar::load(v)?.settings,
                None => s.ext::<PublishSession>().settings.clone(),
            };
            let mut v = settings_json(st.as_ref());
            v["sidecar"] = json!(
                video
                    .as_deref()
                    .map(|v| publish::sidecar_path(v).display().to_string())
            );
            Ok(Output::new(v))
        }
        PresetAction::Set => {
            let name = i.preset.as_deref().ok_or_else(|| {
                CommandError::new("invalid_input", "Name the `preset` to set (see list).")
            })?;
            let changes = PresetChanges {
                width: i.width,
                height: i.height,
                fps: i.fps,
                codec: i.codec.clone(),
                video_kbps: i.video_kbps,
                audio_kbps: i.audio_kbps,
            };
            let st = PublishSettings::new(name, &changes)?;
            s.ext::<PublishSession>().settings = Some(st.clone());
            let mut sidecar = None;
            if let Some(v) = &video {
                let mut sc = Sidecar::load(v)?;
                sc.settings = Some(st.clone());
                sidecar = Some(sc.save(v)?.display().to_string());
            }
            let mut v = settings_json(Some(&st));
            v["sidecar"] = json!(sidecar);
            Ok(Output::new(v))
        }
    }
}

// ------------------------------------------------------------------ description

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DescriptionInput {
    /// The document the project facts come from (the active one when left out).
    doc: Option<String>,
    /// A film: its sidecar file gets the text and chapters, and `<name>.description.txt` the
    /// text (unless `write` is false). Chapters not given are taken from the sidecar.
    video: Option<String>,
    /// Write the files (true when `video` is given).
    write: Option<bool>,
    /// The title (else the document's Title property, else its file name).
    title: Option<String>,
    /// A free text under the title.
    #[serde(default)]
    summary: String,
    /// `YYYY-MM-DD` (else the day the document was last changed). Empty leaves it out.
    date: Option<String>,
    /// Chapters: [{"start": 0 or "0:00", "title": "Intro"}, ...].
    chapters: Option<Vec<Chapter>>,
    /// The film's length in seconds, to check the last chapter's length.
    duration: Option<f64>,
    /// The parts list (else the document's, for an assembly).
    parts: Option<Vec<PartLine>>,
    /// The parameters (else the document's).
    parameters: Option<Vec<ParamLine>>,
    /// Show the parts list (true).
    #[serde(default = "yes")]
    include_parts: bool,
    /// Show the parameters (true).
    #[serde(default = "yes")]
    include_parameters: bool,
    /// End with "Made with" and the program's name (true).
    #[serde(default = "yes")]
    credit: bool,
}

fn yes() -> bool {
    true
}

/// The parts of an assembly through `assembly.bom`: (quantity, description, else part number,
/// else file name).
fn parts_of(s: &mut Session, doc: &str) -> Result<Vec<PartLine>, CommandError> {
    let Some(reg) = s.registry() else {
        return Ok(vec![]);
    };
    if reg.spec("assembly.bom").is_none() {
        return Ok(vec![]);
    }
    let v = reg.run(s, "assembly.bom", json!({"doc": doc}))?.value;
    let rows = v
        .get("rows")
        .or_else(|| v.get("bom"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(rows
        .iter()
        .map(|r| {
            let txt = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").trim();
            let name = [txt("description"), txt("part_number")]
                .into_iter()
                .find(|t| !t.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    Path::new(txt("path"))
                        .file_stem()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_else(|| txt("key").to_owned())
                });
            PartLine {
                name,
                quantity: r
                    .get("quantity")
                    .and_then(Value::as_u64)
                    .and_then(|q| u32::try_from(q).ok())
                    .unwrap_or(1),
            }
        })
        .collect())
}

/// Title, date (YYYY-MM-DD), parameters and the document's kind, from a document.
fn facts_of(s: &Session, doc: Option<&str>) -> Option<(String, String, Vec<ParamLine>, DocKind)> {
    let (_, e) = s.entry(doc).ok()?;
    let d = &e.doc;
    let props = sf_core::properties::Properties::from_model(&d.model);
    let title = [props.text("Title")]
        .into_iter()
        .find(|t| !t.trim().is_empty())
        .or_else(|| {
            e.path
                .as_ref()
                .and_then(|p| p.file_stem())
                .map(|f| f.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    let date = d.modified.get(..10).unwrap_or("").to_owned();
    let date = if sf_core::properties::valid_date(&date) {
        date
    } else {
        String::new()
    };
    let mut table = d.parameters();
    table.evaluate_all();
    let params = table
        .iter()
        .filter(|p| p.error.is_empty())
        .map(|p| ParamLine {
            name: p.name.clone(),
            value: sf_core::properties::plain(p.value),
            unit: p.unit.clone(),
        })
        .collect();
    Some((title, date, params, d.kind))
}

fn description(s: &mut Session, i: DescriptionInput) -> CommandResult {
    let video = match &i.video {
        Some(v) => Some(s.resolve_path(v, true)?),
        None => None,
    };
    let write = i.write.unwrap_or(video.is_some());
    if write && video.is_none() {
        return Err(CommandError::new(
            "invalid_input",
            "Name the `video` the description belongs to, or leave `write` false.",
        ));
    }
    let facts = facts_of(s, i.doc.as_deref());
    let mut warnings: Vec<String> = Vec::new();
    let title = i
        .title
        .clone()
        .or_else(|| facts.as_ref().map(|f| f.0.clone()))
        .unwrap_or_default();
    if title.trim().is_empty() {
        return Err(CommandError::new(
            "invalid_input",
            "There is no title: give `title`, or open a document with a Title property or a file name.",
        ));
    }
    let date = i
        .date
        .clone()
        .or_else(|| facts.as_ref().map(|f| f.1.clone()))
        .unwrap_or_default();
    if !date.is_empty() && !sf_core::properties::valid_date(&date) {
        return Err(CommandError::new(
            "invalid_input",
            format!("`{date}` is not a date; write YYYY-MM-DD."),
        ));
    }
    let sidecar = match &video {
        Some(v) => Some(Sidecar::load(v)?),
        None => None,
    };
    let chapters: Vec<ChapterAt> = match &i.chapters {
        Some(list) => {
            let (c, w) = publish::check_chapters(list, i.duration)?;
            warnings.extend(w);
            c
        }
        None => sidecar
            .as_ref()
            .map(|sc| sc.chapters.clone())
            .unwrap_or_default(),
    };
    let parts = if !i.include_parts {
        vec![]
    } else if let Some(p) = &i.parts {
        p.clone()
    } else if let Some((_, _, _, DocKind::Assembly)) = &facts {
        let id = s.resolve(i.doc.as_deref())?;
        match parts_of(s, &id) {
            Ok(p) => p,
            Err(e) => {
                warnings.push(format!("The parts list could not be made: {}", e.message));
                vec![]
            }
        }
    } else {
        vec![]
    };
    let parameters = if !i.include_parameters {
        vec![]
    } else if let Some(p) = &i.parameters {
        p.clone()
    } else {
        facts.as_ref().map(|f| f.2.clone()).unwrap_or_default()
    };
    let info = ProjectInfo {
        title: title.trim().to_owned(),
        summary: i.summary.clone(),
        date,
        chapters,
        parts,
        parameters,
        credit: i.credit,
    };
    let text = publish::description_text(&info);
    let chars = text.chars().count();
    if chars > publish::DESCRIPTION_LIMIT {
        warnings.push(format!(
            "The text is {chars} characters; most video sites take at most {}. Leave out the parameters or the parts list.",
            publish::DESCRIPTION_LIMIT
        ));
    }
    if info.title.chars().count() > 100 {
        warnings
            .push("The title is over 100 characters; most video sites cut it there.".to_owned());
    }
    let mut files = json!(null);
    if write && let (Some(v), Some(mut sc)) = (&video, sidecar) {
        let dp = publish::description_path(v);
        publish::write_text(&dp, &text)?;
        sc.title = Some(info.title.clone());
        sc.description = Some(text.clone());
        sc.chapters = info.chapters.clone();
        let sp = sc.save(v)?;
        files =
            json!({"sidecar": sp.display().to_string(), "description": dp.display().to_string()});
    }
    let mut out = Output::new(json!({
        "text": text,
        "characters": chars,
        "title": info.title,
        "date": info.date,
        "chapters": publish::chapter_lines(&info.chapters),
        "chapter_list": info.chapters,
        "parts": info.parts,
        "parameters": info.parameters,
        "files": files,
    }));
    for w in warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "video.thumbnail",
        CommandKind::Session,
        "Make a thumbnail picture for a film: one still (from `frames_dir` with `frame`, or picked by `pick`: busiest = the picture whose brightness varies most, middle or first; or from `image`; or from `video` at `time` seconds), scaled to `width` x `height` (1280 x 720; `fit` cover cuts evenly, contain keeps all on black), with `title` and an optional `subtitle` inside the safe margins (`safe_margin`, 0.05 of each side) at `position` bottom, top or center. The text is white or black, whichever reads better, or `text_colour`; when the picture behind it does not give `min_contrast` (4.5) a plate is laid behind the text, as clear as allowed. Writes PNG or JPG (by the ending of `output`, `quality` for JPG); `sidecar_for` names the film whose sidecar file records it. Returns the layout, the plate and the contrast reached. Example: {\"frames_dir\": \"frames\", \"output\": \"thumb.png\", \"title\": \"Gearbox\"}.",
        thumbnail,
    );
    r.mark_writes_files("video.thumbnail");
    r.add(
        MODULE,
        "video.publish_preset",
        CommandKind::Session,
        "Publishing presets for a film, kept on this machine (nothing is uploaded). `action` list gives every preset (web_720p30, web_1080p30, web_1080p60, web_1440p30, web_2160p30, web_2160p60, vertical_1080x1920, square_1080, archive_1080p_hevc) with size, fps, codec, bitrates and thumbnail size; set chooses one by `preset`, with any of `width`, `height`, `fps`, `codec`, `video_kbps`, `audio_kbps` changed, for this session and, with `video`, in the film's sidecar file `<name>.publish.json`; get reads them back. `encode_options` are the matching settings for video.plan and video.encode. Example: {\"action\": \"set\", \"preset\": \"web_1080p60\", \"video\": \"film.mp4\"}.",
        publish_preset,
    );
    r.mark_writes_files("video.publish_preset");
    r.add(
        MODULE,
        "video.description",
        CommandKind::Session,
        "Write a description text for a film from the project: the title (the document's Title, else its file name), a `summary`, the date the document was changed, the chapters (`chapters` as [{\"start\": \"1:15\", \"title\": \"Assembly\"}], else from the sidecar), the parts list of an assembly and the parameters as name = value unit, and \"Made with\" the program's name. Any of them can be given instead or left out (`include_parts`, `include_parameters`, `credit`). Chapters are checked: each after the one before; warnings when the first is not at 0:00, there are fewer than three or one is under 10 seconds, as most video sites need. With `video` the text goes to `<name>.description.txt` and the sidecar file `<name>.publish.json`. Example: {\"video\": \"film.mp4\", \"chapters\": [{\"start\": 0, \"title\": \"Intro\"}, {\"start\": 12, \"title\": \"Parts\"}, {\"start\": 30, \"title\": \"Assembly\"}]}.",
        description,
    );
    r.mark_writes_files("video.description");
}
