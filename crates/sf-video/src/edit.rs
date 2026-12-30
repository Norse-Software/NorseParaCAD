//! Clip editing (F15.3): video clips trimmed, split and joined on a main track with cuts,
//! crossfades or fades through black; more video tracks laid on top (picture in picture);
//! sound tracks mixed with the clips' own sound; colour correction per clip and for the whole
//! film; overlays (logo, text band, subtitles, watermark) drawn last. All of it becomes one
//! ffmpeg filter graph and a [`Plan`] that `run` makes, as `video.plan` does for pictures.
//!
//! Lengths are counted in pictures of the film (`fps`): a clip of `trim_end - trim_start`
//! seconds holds that times `fps` pictures, rounded; a transition of `d` seconds overlaps the
//! two clips by `d` times `fps` pictures, rounded. The film's length is the sum of the clips
//! less the overlaps.
//!
//! The planner is pure: what it needs to know about the source files (length, sound, size)
//! comes from a function the caller gives ([`probe_source`] with ffprobe, or a fixed table in
//! a test).

use crate::VideoError;
use crate::overlay::{Anchor, ColorCorrection, Overlay, overlay_graph};
use crate::plan::{
    AudioInput, Codec, Container, Plan, VAAPI_DEVICE, allowed_hint, audio_chain, check_audio,
    check_quality, num, quality_args,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn one_f() -> f64 {
    1.0
}
fn d_fps() -> f64 {
    30.0
}
fn yes() -> bool {
    true
}
fn d_transition() -> f64 {
    0.5
}

/// How a clip joins the one before it on the main track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    /// Straight from one to the next; no overlap.
    #[default]
    Cut,
    /// The pictures and the sound blend from one clip into the next.
    Crossfade,
    /// The picture goes dark and comes up again on the next clip (the sound blends).
    FadeBlack,
}

impl TransitionKind {
    pub fn name(self) -> &'static str {
        match self {
            TransitionKind::Cut => "cut",
            TransitionKind::Crossfade => "crossfade",
            TransitionKind::FadeBlack => "fade_black",
        }
    }
}

/// A transition into a clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    #[serde(default)]
    pub kind: TransitionKind,
    /// Seconds the two clips overlap (0.5 when left out; not used by `cut`).
    #[serde(default = "d_transition")]
    pub duration: f64,
}

/// A piece of a source file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    /// A video file, or a picture (png, jpg) shown for `trim_end` seconds.
    pub path: PathBuf,
    /// Seconds into the source where the clip starts (0 when left out).
    #[serde(default)]
    pub trim_start: f64,
    /// Seconds into the source where the clip ends (the end of the file when left out; the
    /// length for a picture).
    pub trim_end: Option<f64>,
    /// Main track: how it joins the clip before (a cut when left out).
    pub transition: Option<Transition>,
    /// Upper tracks: seconds of the film where it starts (right after the clip before on the
    /// track when left out).
    pub start: Option<f64>,
    /// Loudness of the clip's own sound: 0 to 10, 1 as it is.
    #[serde(default = "one_f")]
    pub volume: f64,
    /// Colour correction of this clip only.
    pub color: Option<ColorCorrection>,
}

impl Clip {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Clip {
            path: path.into(),
            trim_start: 0.0,
            trim_end: None,
            transition: None,
            start: None,
            volume: 1.0,
            color: None,
        }
    }

    /// Whether the file is a still picture (by its ending).
    pub fn is_still(&self) -> bool {
        let ext = self
            .path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff"
        )
    }
}

/// How an upper track lies on the picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    #[serde(default = "d_center")]
    pub anchor: Anchor,
    /// Pixels from the edges.
    #[serde(default)]
    pub margin: u32,
    /// Width as a part of the film's width (0.05 to 1; 1 fills the width).
    #[serde(default = "one_f")]
    pub scale: f64,
    /// 0 (unseen) to 1 (solid).
    #[serde(default = "one_f")]
    pub opacity: f64,
}

fn d_center() -> Anchor {
    Anchor::Center
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            anchor: Anchor::Center,
            margin: 0,
            scale: 1.0,
            opacity: 1.0,
        }
    }
}

/// A video track. The first is the main track (clips one after the other, with transitions);
/// each later one is laid on top of the ones under it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub clips: Vec<Clip>,
    /// Loudness of the track's sound: 0 to 10, 1 as it is.
    #[serde(default = "one_f")]
    pub volume: f64,
    /// No sound from this track.
    #[serde(default)]
    pub mute: bool,
    /// Upper tracks: place, size and opacity (the whole picture when left out).
    pub layout: Option<Layout>,
}

impl Track {
    pub fn new(clips: Vec<Clip>) -> Self {
        Track {
            clips,
            volume: 1.0,
            mute: false,
            layout: None,
        }
    }
}

/// Everything that decides an edited film.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditOptions {
    /// The video tracks; the first is the main track and must hold a clip.
    pub tracks: Vec<Track>,
    /// Sound files (music, voice) mixed with the clips' sound, as in `video.plan`.
    #[serde(default)]
    pub audio: Vec<AudioInput>,
    /// Colour correction of the whole film (after the tracks are laid together, before the
    /// overlays).
    pub color: Option<ColorCorrection>,
    /// Drawn on the film last, in this order.
    #[serde(default)]
    pub overlays: Vec<Overlay>,
    /// mp4, mkv, webm or mov.
    pub output: PathBuf,
    /// h264 (the default for mp4, mkv, mov), vp9 (webm), hevc, av1 or a hardware one.
    pub codec: Option<Codec>,
    pub crf: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub preset: Option<String>,
    /// Size of the film (the first clip's, rounded up to even, when left out). Every clip is
    /// scaled to fit and padded with black.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Pictures a second of the film, 1 to 240 (30 when left out).
    #[serde(default = "d_fps")]
    pub fps: f64,
    #[serde(default)]
    pub overwrite: bool,
    /// For `video.edit_render`: try the software encoder once when a hardware one fails.
    #[serde(default = "yes")]
    pub fallback: bool,
    /// For `video.edit_render`: as in `video.encode`.
    pub progress_file: Option<PathBuf>,
    pub cancel_file: Option<PathBuf>,
}

impl EditOptions {
    pub fn new(tracks: Vec<Track>, output: impl Into<PathBuf>) -> Self {
        EditOptions {
            tracks,
            audio: Vec::new(),
            color: None,
            overlays: Vec::new(),
            output: output.into(),
            codec: None,
            crf: None,
            bitrate_kbps: None,
            preset: None,
            width: None,
            height: None,
            fps: 30.0,
            overwrite: false,
            fallback: true,
            progress_file: None,
            cancel_file: None,
        }
    }
}

/// What the planner must know about a source file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceInfo {
    /// Seconds (`f64::INFINITY` for a still picture).
    pub duration: f64,
    pub has_audio: bool,
    pub size: Option<(u32, u32)>,
}

/// A clip as it lies on the film.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Placed {
    pub track: usize,
    pub clip: usize,
    /// Seconds of the film.
    pub start: f64,
    pub end: f64,
    /// Pictures of the clip.
    pub frames: u32,
    /// Pictures it overlaps the clip before (main track transitions).
    pub overlap: u32,
    /// Seconds into the source.
    pub source_start: f64,
    pub source_end: f64,
}

/// The placed clips and the film's length, from the options and what the sources are.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Timeline {
    pub clips: Vec<Placed>,
    /// Pictures of the film.
    pub frames: u32,
    /// Seconds of the film.
    pub duration: f64,
}

/// The checked plan of an edit, with the timeline the window draws.
#[derive(Debug, Clone, PartialEq)]
pub struct EditPlan {
    pub plan: Plan,
    pub timeline: Timeline,
    /// The whole filter graph (also in `plan.args` after `-filter_complex`).
    pub graph: String,
}

fn bad(m: String) -> VideoError {
    VideoError::new("invalid_input", m)
}

fn frames_of(seconds: f64, fps: f64) -> u32 {
    (seconds * fps).round().max(0.0) as u32
}

/// Where every clip lies, checked against the sources.
pub fn timeline(e: &EditOptions, infos: &[Vec<SourceInfo>]) -> Result<Timeline, VideoError> {
    let fps = e.fps;
    if e.tracks.is_empty() || e.tracks[0].clips.is_empty() {
        return Err(bad(
            "The main track (the first) needs at least one clip.".to_owned()
        ));
    }
    let mut placed = Vec::new();
    let mut total: u32 = 0;
    let mut prev_frames: u32 = 0;
    // main track
    for (t, track) in e.tracks.iter().enumerate() {
        let mut cursor: f64 = 0.0;
        for (k, c) in track.clips.iter().enumerate() {
            let what = format!("Track {}, clip {}", t + 1, k + 1);
            let info = infos[t][k];
            let (s0, s1) = source_span(c, &info, &what)?;
            let frames = frames_of(s1 - s0, fps);
            if frames == 0 {
                return Err(bad(format!(
                    "{what} is shorter than one picture ({} s at {} a second).",
                    num(s1 - s0, 4),
                    num(fps, 3)
                )));
            }
            if !(c.volume.is_finite() && (0.0..=10.0).contains(&c.volume)) {
                return Err(bad(format!("{what}: the volume must be from 0 to 10.")));
            }
            if let Some(col) = &c.color {
                col.check(&what)?;
            }
            if t == 0 {
                if c.start.is_some() {
                    return Err(bad(format!(
                        "{what}: `start` is for upper tracks; the main track lays its clips one after the other."
                    )));
                }
                let mut overlap = 0;
                if let Some(tr) = c.transition
                    && tr.kind != TransitionKind::Cut
                {
                    if k == 0 {
                        return Err(bad(format!(
                            "{what}: the first clip has no clip before it to blend from."
                        )));
                    }
                    if !(tr.duration.is_finite() && tr.duration > 0.0) {
                        return Err(bad(format!(
                            "{what}: the transition must last more than 0 s."
                        )));
                    }
                    overlap = frames_of(tr.duration, fps).max(1);
                    if overlap >= frames || overlap >= prev_frames {
                        return Err(bad(format!(
                            "{what}: the {} of {} s is as long as a clip it joins (clips of {} and {} s).",
                            tr.kind.name(),
                            num(tr.duration, 3),
                            num(f64::from(prev_frames) / fps, 3),
                            num(f64::from(frames) / fps, 3)
                        )));
                    }
                }
                let start = total - overlap;
                total = start + frames;
                prev_frames = frames;
                placed.push(Placed {
                    track: t,
                    clip: k,
                    start: f64::from(start) / fps,
                    end: f64::from(total) / fps,
                    frames,
                    overlap,
                    source_start: s0,
                    source_end: s1,
                });
            } else {
                if c.transition.is_some_and(|x| x.kind != TransitionKind::Cut) {
                    return Err(bad(format!("{what}: transitions are for the main track.")));
                }
                let start = c.start.unwrap_or(cursor);
                if !(start.is_finite() && start >= 0.0) {
                    return Err(bad(format!("{what}: `start` cannot be negative.")));
                }
                let sf = frames_of(start, fps);
                cursor = f64::from(sf + frames) / fps;
                placed.push(Placed {
                    track: t,
                    clip: k,
                    start: f64::from(sf) / fps,
                    end: f64::from(sf + frames) / fps,
                    frames,
                    overlap: 0,
                    source_start: s0,
                    source_end: s1,
                });
            }
        }
        if t > 0 {
            check_track(t, track)?;
        }
    }
    let duration = f64::from(total) / fps;
    for p in placed.iter().filter(|p| p.track > 0) {
        if p.start >= duration - 1e-9 {
            return Err(bad(format!(
                "Track {}, clip {} starts at {} s, after the film ends ({} s).",
                p.track + 1,
                p.clip + 1,
                num(p.start, 3),
                num(duration, 3)
            )));
        }
    }
    Ok(Timeline {
        clips: placed,
        frames: total,
        duration,
    })
}

fn check_track(t: usize, track: &Track) -> Result<(), VideoError> {
    let l = track.layout.unwrap_or_default();
    if !(l.scale.is_finite() && (0.05..=1.0).contains(&l.scale)) {
        return Err(bad(format!(
            "Track {}: the scale must be from 0.05 to 1.",
            t + 1
        )));
    }
    if !(l.opacity.is_finite() && (0.0..=1.0).contains(&l.opacity)) {
        return Err(bad(format!(
            "Track {}: the opacity must be from 0 to 1.",
            t + 1
        )));
    }
    Ok(())
}

/// The seconds of the source a clip uses.
fn source_span(c: &Clip, info: &SourceInfo, what: &str) -> Result<(f64, f64), VideoError> {
    let s0 = c.trim_start;
    if !(s0.is_finite() && s0 >= 0.0) {
        return Err(bad(format!("{what}: trim_start cannot be negative.")));
    }
    if c.is_still() {
        if s0 != 0.0 {
            return Err(bad(format!("{what}: a picture has no trim_start.")));
        }
        let Some(len) = c.trim_end else {
            return Err(bad(format!(
                "{what}: a picture needs trim_end, the seconds it is shown."
            )));
        };
        if !(len.is_finite() && len > 0.0) {
            return Err(bad(format!("{what}: trim_end must be more than 0.")));
        }
        return Ok((0.0, len));
    }
    let s1 = c.trim_end.unwrap_or(info.duration);
    if !s1.is_finite() || s1 <= s0 {
        return Err(bad(format!(
            "{what}: trim_end ({} s) must come after trim_start ({} s).",
            num(s1, 3),
            num(s0, 3)
        )));
    }
    if s1 > info.duration + 1e-3 {
        return Err(bad(format!(
            "{what}: trim_end {} s is after the end of {} ({} s).",
            num(s1, 3),
            c.path.display(),
            num(info.duration, 3)
        )));
    }
    Ok((s0, s1))
}

/// Split the clip of `track` that runs at `at` seconds of the film into two clips that meet
/// there (the second joins the first with a cut). Returns the index of the second clip. Not
/// inside a transition.
pub fn split(
    e: &mut EditOptions,
    infos: &[Vec<SourceInfo>],
    track: usize,
    at: f64,
) -> Result<usize, VideoError> {
    let tl = timeline(e, infos)?;
    if track >= e.tracks.len() {
        return Err(bad(format!("There is no track {}.", track + 1)));
    }
    let fps = e.fps;
    let at_f = frames_of(at, fps);
    let list: Vec<&Placed> = tl.clips.iter().filter(|p| p.track == track).collect();
    for (i, p) in list.iter().enumerate() {
        let start_f = frames_of(p.start, fps);
        let end_f = start_f + p.frames;
        if at_f <= start_f || at_f >= end_f {
            continue;
        }
        let next_overlap = list.get(i + 1).map_or(0, |n| n.overlap);
        if at_f < start_f + p.overlap || at_f > end_f - next_overlap {
            return Err(bad(format!(
                "{} s is inside a transition; split before or after it.",
                num(at, 3)
            )));
        }
        let cut_src = p.source_start + f64::from(at_f - start_f) / fps;
        let k = p.clip;
        let clips = &mut e.tracks[track].clips;
        let mut second = clips[k].clone();
        clips[k].trim_end = Some(cut_src);
        if clips[k].is_still() {
            clips[k].trim_end = Some(f64::from(at_f - start_f) / fps);
            second.trim_end = Some(f64::from(end_f - at_f) / fps);
        } else {
            second.trim_start = cut_src;
            second.trim_end = Some(p.source_end);
        }
        second.transition = None;
        if track > 0 {
            second.start = Some(f64::from(at_f) / fps);
        }
        clips.insert(k + 1, second);
        return Ok(k + 1);
    }
    Err(bad(format!(
        "No clip of track {} runs at {} s.",
        track + 1,
        num(at, 3)
    )))
}

/// What ffprobe says a source is.
pub fn probe_source(ffprobe: &str, path: &Path) -> Result<SourceInfo, VideoError> {
    if !path.is_file() {
        return Err(VideoError::new(
            "file_not_found",
            format!("{} is not a file.", path.display()),
        ));
    }
    let v = crate::probe::probe(ffprobe, &path.to_string_lossy(), false)?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s["type"] == "video");
    let size =
        video.and_then(|s| Some((s["width"].as_u64()? as u32, s["height"].as_u64()? as u32)));
    if video.is_none() {
        return Err(VideoError::new(
            "invalid_input",
            format!("{} has no picture.", path.display()),
        ));
    }
    Ok(SourceInfo {
        duration: v["duration"].as_f64().unwrap_or(f64::INFINITY),
        has_audio: streams.iter().any(|s| s["type"] == "audio"),
        size,
    })
}

/// The infos of every clip, track by track, from `lookup`.
pub fn gather_infos(
    e: &EditOptions,
    lookup: &mut dyn FnMut(&Path) -> Result<SourceInfo, VideoError>,
) -> Result<Vec<Vec<SourceInfo>>, VideoError> {
    let mut out = Vec::new();
    for (t, track) in e.tracks.iter().enumerate() {
        let mut v = Vec::new();
        for (k, c) in track.clips.iter().enumerate() {
            let info = lookup(&c.path).map_err(|err| VideoError {
                message: format!("Track {}, clip {}: {}", t + 1, k + 1, err.message),
                ..err
            })?;
            v.push(info);
        }
        out.push(v);
    }
    Ok(out)
}

/// Fade through black, the same on both sides: the first clip darkens over the first half,
/// the second comes up over the second half, black exactly halfway. `P` runs from 1 to 0; in
/// studio-range YUV black is 16 for the lightness and 128 for the colour planes.
pub const FADE_BLACK: &str = "if(gt(P,0.5),if(eq(PLANE,0),16+(A-16)*(2*P-1),128+(A-128)*(2*P-1)),if(eq(PLANE,0),16+(B-16)*(1-2*P),128+(B-128)*(1-2*P)))";

const AFMT: &str = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo";

impl EditPlan {
    /// Check the edit and build the arguments; `lookup` says what a source file is.
    pub fn new(
        e: &EditOptions,
        lookup: &mut dyn FnMut(&Path) -> Result<SourceInfo, VideoError>,
    ) -> Result<EditPlan, VideoError> {
        if !e.fps.is_finite() || !(1.0..=240.0).contains(&e.fps) {
            return Err(bad(format!("fps must be from 1 to 240, not {}.", e.fps)));
        }
        let container = Container::from_path(&e.output)?;
        let codec = e.codec.unwrap_or_else(|| container.default_codec());
        if matches!(codec, Codec::Gif | Codec::PngSequence | Codec::Copy)
            || matches!(container, Container::Gif | Container::Png)
        {
            return Err(bad(
                "An edited film is made as mp4, mkv, webm or mov with h264, hevc, av1 or vp9."
                    .to_owned(),
            ));
        }
        if !container.allows(codec) {
            return Err(bad(format!(
                "The codec {} cannot go into a .{} file.",
                codec.name(),
                container.name()
            ))
            .with_hint(allowed_hint(container)));
        }
        check_quality(codec, e.crf, e.bitrate_kbps, e.preset.as_deref())?;
        check_output(&e.output, e.overwrite)?;
        for (t, track) in e.tracks.iter().enumerate() {
            if !(track.volume.is_finite() && (0.0..=10.0).contains(&track.volume)) {
                return Err(bad(format!(
                    "Track {}: the volume must be from 0 to 10.",
                    t + 1
                )));
            }
            for (k, c) in track.clips.iter().enumerate() {
                if c.is_still() && !c.path.is_file() {
                    return Err(VideoError::new(
                        "file_not_found",
                        format!(
                            "Track {}, clip {}: {} is not a file.",
                            t + 1,
                            k + 1,
                            c.path.display()
                        ),
                    ));
                }
            }
        }
        if let Some(c) = &e.color {
            c.check("The film's colour")?;
        }
        let infos = gather_infos(e, lookup)?;
        let tl = timeline(e, &infos)?;
        for (i, a) in e.audio.iter().enumerate() {
            check_audio(i, a, tl.duration)?;
        }
        // size
        let mut warnings = Vec::new();
        let first = infos[0][0].size;
        let (w, h) = match (e.width, e.height, first) {
            (Some(w), Some(h), _) => (w, h),
            (Some(w), None, Some((sw, sh))) => (
                w,
                (f64::from(w) * f64::from(sh) / f64::from(sw)).round() as u32,
            ),
            (None, Some(h), Some((sw, sh))) => (
                (f64::from(h) * f64::from(sw) / f64::from(sh)).round() as u32,
                h,
            ),
            (None, None, Some(s)) => s,
            _ => {
                return Err(bad(
                    "The size of the first clip is not known: give width and height.".to_owned(),
                ));
            }
        };
        if w == 0 || h == 0 {
            return Err(bad("The width and height must be at least 1.".to_owned()));
        }
        let (w2, h2) = (w + w % 2, h + h % 2);
        if (w2, h2) != (w, h) {
            warnings.push(format!(
                "The size {w} x {h} was rounded up to {w2} x {h2} (the codec needs even numbers)."
            ));
        }
        let (w, h) = (w2, h2);
        let (graph, inputs, has_audio, ov_warn) = build_graph(e, &infos, &tl, (w, h), codec)?;
        warnings.extend(ov_warn);
        let mut a: Vec<String> = [
            "-progress",
            "pipe:1",
            "-nostats",
            "-hide_banner",
            "-loglevel",
            "error",
        ]
        .iter()
        .map(|x| (*x).to_owned())
        .collect();
        a.push(if e.overwrite { "-y" } else { "-n" }.to_owned());
        if codec == Codec::Av1Vaapi {
            a.extend(["-vaapi_device".to_owned(), VAAPI_DEVICE.to_owned()]);
        }
        for i in inputs {
            a.extend(i);
        }
        a.extend(["-filter_complex".to_owned(), graph.clone()]);
        a.extend(["-map".to_owned(), "[vout]".to_owned()]);
        if has_audio {
            a.extend(["-map".to_owned(), "[aout]".to_owned()]);
        }
        a.extend(["-c:v".to_owned(), codec.encoder().to_owned()]);
        a.extend(quality_args(
            codec,
            e.crf,
            e.bitrate_kbps,
            e.preset.as_deref(),
        ));
        if codec != Codec::Av1Vaapi {
            a.extend(["-pix_fmt".to_owned(), "yuv420p".to_owned()]);
        }
        if matches!(codec, Codec::Hevc | Codec::HevcNvenc)
            && matches!(container, Container::Mp4 | Container::Mov)
        {
            a.extend(["-tag:v".to_owned(), "hvc1".to_owned()]);
        }
        if has_audio {
            if container == Container::Webm {
                a.extend(["-c:a", "libopus", "-b:a", "128k"].map(str::to_owned));
            } else {
                a.extend(["-c:a", "aac", "-b:a", "192k"].map(str::to_owned));
            }
        }
        if matches!(container, Container::Mp4 | Container::Mov) {
            a.extend(["-movflags".to_owned(), "+faststart".to_owned()]);
        }
        a.push(e.output.display().to_string());
        let plan = Plan {
            args: a,
            codec,
            container,
            encoder: codec.encoder(),
            frames: tl.frames,
            duration: tl.duration,
            expected_frames: tl.frames,
            has_audio,
            output: e.output.clone(),
            size: Some((w, h)),
            warnings,
        };
        Ok(EditPlan {
            plan,
            timeline: tl,
            graph,
        })
    }

    /// The same edit with the software encoder of a hardware one (`None` when it is not one).
    pub fn software_options(e: &EditOptions) -> Option<EditOptions> {
        let soft = e.codec?.software_fallback()?;
        let mut n = e.clone();
        n.codec = Some(soft);
        n.preset = None;
        if let (Some(c), Some((lo, hi))) = (n.crf, soft.crf_range())
            && (c < lo || c > hi)
        {
            n.crf = None;
        }
        Some(n)
    }
}

fn check_output(out: &Path, overwrite: bool) -> Result<(), VideoError> {
    let folder = out.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(f) = folder
        && !f.is_dir()
    {
        return Err(VideoError::new(
            "output_folder_missing",
            format!("The folder {} does not exist.", f.display()),
        )
        .with_hint("Make the folder first."));
    }
    if out.exists() && !overwrite {
        return Err(
            VideoError::new("file_exists", format!("{} already exists.", out.display()))
                .with_hint("Choose another file name, or set overwrite: true."),
        );
    }
    Ok(())
}

type Built = (String, Vec<Vec<String>>, bool, Vec<String>);

/// The filter graph and the input arguments.
fn build_graph(
    e: &EditOptions,
    infos: &[Vec<SourceInfo>],
    tl: &Timeline,
    (w, h): (u32, u32),
    codec: Codec,
) -> Result<Built, VideoError> {
    let fps = e.fps;
    let f = num(fps, 3);
    let mut inputs: Vec<Vec<String>> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    let placed = |t: usize, k: usize| -> &Placed {
        tl.clips
            .iter()
            .find(|p| p.track == t && p.clip == k)
            .expect("every clip is placed")
    };
    // inputs: one per clip, track by track
    let mut index = Vec::new();
    for (t, track) in e.tracks.iter().enumerate() {
        let mut row = Vec::new();
        for (k, c) in track.clips.iter().enumerate() {
            let p = placed(t, k);
            let len = num(p.source_end - p.source_start, 6);
            let mut a = Vec::new();
            if c.is_still() {
                a.extend(["-loop".to_owned(), "1".to_owned()]);
                a.extend(["-framerate".to_owned(), f.clone()]);
            } else if p.source_start > 0.0 {
                a.extend(["-ss".to_owned(), num(p.source_start, 6)]);
            }
            a.extend(["-t".to_owned(), len]);
            a.extend(["-i".to_owned(), c.path.display().to_string()]);
            row.push(inputs.len());
            inputs.push(a);
        }
        index.push(row);
    }
    // the pictures of each clip: its own length in pictures, the film's size
    let mut audio_parts: Vec<String> = Vec::new();
    let mut mix: Vec<String> = Vec::new();
    let main = &e.tracks[0];
    let main_sound = !main.mute
        && main
            .clips
            .iter()
            .zip(&infos[0])
            .any(|(c, i)| i.has_audio && !c.is_still());
    for (t, track) in e.tracks.iter().enumerate() {
        for (k, c) in track.clips.iter().enumerate() {
            let p = placed(t, k);
            let n = index[t][k];
            let mut chain = vec![
                "setpts=PTS-STARTPTS".to_owned(),
                format!("fps={f}"),
                "tpad=stop=-1:stop_mode=clone".to_owned(),
                format!("trim=end_frame={}", p.frames),
            ];
            if let Some(col) = c.color.and_then(|x| x.filter()) {
                chain.push(col);
            }
            if t == 0 {
                chain.push(format!(
                    "scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos"
                ));
                chain.push(format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black"));
                chain.push("setsar=1".to_owned());
                chain.push("format=yuv420p".to_owned());
            } else {
                let l = track.layout.unwrap_or_default();
                let pw = ((f64::from(w) * l.scale).round() as u32).max(2);
                chain.push(format!("scale={pw}:-2:flags=lanczos"));
                chain.push("setsar=1".to_owned());
                chain.push("format=rgba".to_owned());
                if (l.opacity - 1.0).abs() > 1e-9 {
                    chain.push(format!("colorchannelmixer=aa={}", num(l.opacity, 3)));
                }
                chain.push(format!("setpts=PTS+{}/TB", num(p.start, 6)));
            }
            parts.push(format!("[{n}:v]{}[v{t}_{k}]", chain.join(",")));
            // sound
            let len = num(f64::from(p.frames) / fps, 6);
            let sound = infos[t][k].has_audio && !c.is_still() && !track.mute;
            let vol = c.volume * track.volume;
            let volf = if (vol - 1.0).abs() > 1e-9 {
                format!(",volume={}", num(vol, 3))
            } else {
                String::new()
            };
            if t == 0 && main_sound {
                if sound {
                    audio_parts.push(format!(
                        "[{n}:a]asetpts=PTS-STARTPTS,{AFMT},apad=whole_dur={len},atrim=end={len}{volf}[a{t}_{k}]"
                    ));
                } else {
                    audio_parts.push(format!(
                        "anullsrc=r=48000:cl=stereo,atrim=end={len},{AFMT}[a{t}_{k}]"
                    ));
                }
            } else if t > 0 && sound {
                let ms = (p.start * 1000.0).round() as u64;
                let delay = if ms > 0 {
                    format!(",adelay={ms}:all=1")
                } else {
                    String::new()
                };
                audio_parts.push(format!(
                    "[{n}:a]asetpts=PTS-STARTPTS,{AFMT},atrim=end={len}{volf}{delay}[a{t}_{k}]"
                ));
                mix.push(format!("a{t}_{k}"));
            }
        }
    }
    // the main track joined
    let mut cur = "v0_0".to_owned();
    let mut acur = "a0_0".to_owned();
    let mut acc: u32 = placed(0, 0).frames;
    for (k, clip) in main.clips.iter().enumerate().skip(1) {
        let p = placed(0, k);
        let next = format!("m{k}");
        let anext = format!("am{k}");
        match clip.transition.map(|t| t.kind) {
            None | Some(TransitionKind::Cut) => {
                parts.push(format!("[{cur}][v0_{k}]concat=n=2:v=1:a=0[{next}]"));
                if main_sound {
                    audio_parts.push(format!("[{acur}][a0_{k}]concat=n=2:v=0:a=1[{anext}]"));
                }
            }
            Some(kind) => {
                let d = num(f64::from(p.overlap) / fps, 6);
                let off = num(f64::from(acc - p.overlap) / fps, 6);
                let name = if kind == TransitionKind::Crossfade {
                    "fade".to_owned()
                } else {
                    format!("custom:expr={}", crate::overlay::quote_value(FADE_BLACK))
                };
                parts.push(format!(
                    "[{cur}][v0_{k}]xfade=transition={name}:duration={d}:offset={off}[{next}]"
                ));
                if main_sound {
                    audio_parts.push(format!(
                        "[{acur}][a0_{k}]acrossfade=d={d}:c1=tri:c2=tri[{anext}]"
                    ));
                }
            }
        }
        acc = acc - p.overlap + p.frames;
        cur = next;
        acur = anext;
    }
    // upper tracks laid on
    for (t, track) in e.tracks.iter().enumerate().skip(1) {
        let l = track.layout.unwrap_or_default();
        let (x, y) = l.anchor.overlay_xy(l.margin);
        for k in 0..track.clips.len() {
            let p = placed(t, k);
            let next = format!("u{t}_{k}");
            let en = crate::overlay::quote_value(&format!(
                "between(t,{},{})",
                num(p.start, 6),
                num(p.end - 0.5 / fps, 6)
            ));
            parts.push(format!(
                "[{cur}][v{t}_{k}]overlay=x={x}:y={y}:eof_action=pass:format=auto:enable={en}[{next}]"
            ));
            cur = next;
        }
    }
    // the film's colour and length
    let mut tail = vec![format!("trim=end_frame={}", tl.frames)];
    if let Some(col) = e.color.and_then(|c| c.filter()) {
        tail.push(col);
    }
    parts.push(format!("[{cur}]{}[base]", tail.join(",")));
    // overlays
    let first_image = inputs.len() + e.audio.len();
    let og = overlay_graph(&e.overlays, "base", "ov", first_image, (w, h), tl.duration)?;
    parts.extend(og.parts);
    let fin = if codec == Codec::Av1Vaapi {
        "format=nv12,hwupload"
    } else {
        "format=yuv420p"
    };
    parts.push(format!("[ov]{fin}[vout]"));
    // sound tracks and the mix
    let audio_base = inputs.len();
    for (i, a) in e.audio.iter().enumerate() {
        inputs.push(vec!["-i".to_owned(), a.path.display().to_string()]);
        audio_parts.push(format!(
            "[{}:a]{AFMT},{}[t{i}]",
            audio_base + i,
            audio_chain(a, tl.duration).join(",")
        ));
        mix.push(format!("t{i}"));
    }
    for img in &og.images {
        inputs.push(vec!["-i".to_owned(), img.display().to_string()]);
    }
    if main_sound {
        mix.insert(0, acur);
    }
    let has_audio = !mix.is_empty();
    if has_audio {
        let d = num(tl.duration, 6);
        let tailf = format!("apad=whole_dur={d},atrim=end={d}");
        if mix.len() == 1 {
            audio_parts.push(format!("[{}]{tailf}[aout]", mix[0]));
        } else {
            let labels: String = mix.iter().map(|m| format!("[{m}]")).collect();
            audio_parts.push(format!(
                "{labels}amix=inputs={}:duration=longest:normalize=0,{tailf}[aout]",
                mix.len()
            ));
        }
    }
    parts.extend(audio_parts);
    Ok((parts.join(";"), inputs, has_audio, og.warnings))
}
