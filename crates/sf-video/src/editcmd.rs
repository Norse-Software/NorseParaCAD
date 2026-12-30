//! The commands of clip editing (F15.3): `video.edit_plan`, `video.edit_render`,
//! `video.edit_split`. Registered from [`crate::commands::register`].

use crate::commands::VideoSession;
use crate::edit::{EditOptions, EditPlan, SourceInfo, Track, gather_infos, probe_source, split};
use crate::plan::Plan;
use crate::progress::Progress;
use crate::report::{self, ProgressFile};
use crate::run::run_with;
use crate::{VideoError, ffmpeg_program, ffprobe_program};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MODULE: &str = "video";

fn programs(s: &mut Session) -> (String, String) {
    let v = s.ext::<VideoSession>();
    (
        v.ffmpeg.clone().unwrap_or_else(ffmpeg_program),
        v.ffprobe.clone().unwrap_or_else(ffprobe_program),
    )
}

fn rp(s: &Session, p: &Path, write: bool) -> Result<PathBuf, CommandError> {
    s.resolve_path(&p.to_string_lossy(), write)
}

fn resolve_tracks(s: &Session, tracks: &mut [Track]) -> Result<(), CommandError> {
    for t in tracks {
        for c in &mut t.clips {
            c.path = rp(s, &c.path, false)?;
        }
    }
    Ok(())
}

/// Paths as the session reads them: the output (and progress and cancel files) must stay in
/// the project.
fn resolve(s: &Session, mut e: EditOptions) -> Result<EditOptions, CommandError> {
    resolve_tracks(s, &mut e.tracks)?;
    for a in &mut e.audio {
        a.path = rp(s, &a.path, false)?;
    }
    for o in &mut e.overlays {
        for p in o.paths_mut() {
            *p = rp(s, p, false)?;
        }
    }
    e.output = rp(s, &e.output, true)?;
    if let Some(f) = &e.progress_file {
        e.progress_file = Some(rp(s, f, true)?);
    }
    if let Some(f) = &e.cancel_file {
        e.cancel_file = Some(rp(s, f, true)?);
    }
    Ok(e)
}

/// ffprobe on each source once.
fn lookup(ffprobe: String) -> impl FnMut(&Path) -> Result<SourceInfo, VideoError> {
    let mut seen: HashMap<PathBuf, SourceInfo> = HashMap::new();
    move |p: &Path| {
        if let Some(i) = seen.get(p) {
            return Ok(*i);
        }
        let i = probe_source(&ffprobe, p)?;
        seen.insert(p.to_owned(), i);
        Ok(i)
    }
}

fn plan_json(program: &str, p: &EditPlan) -> Value {
    json!({
        "program": program,
        "args": p.plan.args,
        "command": p.plan.command_line(program),
        "graph": p.graph,
        "encoder": p.plan.encoder,
        "codec": p.plan.codec.name(),
        "container": p.plan.container.name(),
        "frames": p.plan.expected_frames,
        "duration": p.plan.duration,
        "has_audio": p.plan.has_audio,
        "size": p.plan.size.map(|(w, h)| json!([w, h])),
        "output": p.plan.output.display().to_string(),
        "timeline": p.timeline,
    })
}

fn edit_plan(s: &mut Session, e: EditOptions) -> CommandResult {
    let (program, ffprobe) = programs(s);
    let e = resolve(s, e)?;
    let p = EditPlan::new(&e, &mut lookup(ffprobe))?;
    let mut out = Output::new(plan_json(&program, &p));
    for w in &p.plan.warnings {
        out = out.with_warning(w.clone());
    }
    Ok(out)
}

fn edit_render(s: &mut Session, e: EditOptions) -> CommandResult {
    let (program, ffprobe) = programs(s);
    let e = resolve(s, e)?;
    let mut look = lookup(ffprobe);
    let first = EditPlan::new(&e, &mut look)?;
    if let Some(c) = &e.cancel_file {
        let _ = std::fs::remove_file(c);
    }
    let mut file = e.progress_file.clone().map(ProgressFile::new);
    let hook = s.ext::<VideoSession>().on_progress.clone();
    let mut latest: Option<Progress> = None;
    let mut warnings = first.plan.warnings.clone();
    let cancel = e.cancel_file.clone();
    let mut report = |p: &Progress| {
        latest = Some(p.clone());
        if let Some(f) = &mut file {
            f.update(p);
        }
        if let Some(h) = &hook {
            h(p);
        }
    };
    let mut used: Plan = first.plan.clone();
    let mut fell_back = false;
    let result = match run_with(&program, &first.plan, cancel.as_deref(), &mut report) {
        Ok(st) => Ok(st),
        Err(err) if err.code != "cancelled" && first.plan.codec.is_hardware() && e.fallback => {
            let _ = std::fs::remove_file(&first.plan.output);
            match EditPlan::software_options(&e).map(|soft| EditPlan::new(&soft, &mut look)) {
                Some(Ok(second)) => {
                    warnings.push(format!(
                        "{} did not work here ({}); {} was used instead.",
                        first.plan.encoder,
                        err.message.lines().next().unwrap_or(""),
                        second.plan.encoder
                    ));
                    used = second.plan.clone();
                    fell_back = true;
                    run_with(&program, &second.plan, cancel.as_deref(), &mut report)
                }
                _ => Err(err),
            }
        }
        Err(err) => Err(err),
    };
    let state = match &result {
        Ok(_) => report::DONE,
        Err(err) if err.code == "cancelled" => report::CANCELLED,
        Err(_) => report::FAILED,
    };
    if let Some(f) = &mut file {
        f.finish(
            state,
            result.as_ref().map(|st| st.frames).unwrap_or_default(),
        );
    }
    let stats = match result {
        Ok(st) => st,
        Err(err) => {
            let _ = std::fs::remove_file(&used.output);
            if err.code == "cancelled"
                && let Some(c) = &e.cancel_file
            {
                let _ = std::fs::remove_file(c);
            }
            return Err(err.into());
        }
    };
    s.ext::<VideoSession>().last = latest;
    let mut out = Output::new(json!({
        "output": used.output.display().to_string(),
        "bytes": std::fs::metadata(&used.output).map(|m| m.len()).unwrap_or(0),
        "seconds": stats.seconds,
        "frames_encoded": stats.frames,
        "expected_frames": used.expected_frames,
        "duration": used.duration,
        "encoder": used.encoder,
        "codec": used.codec.name(),
        "container": used.container.name(),
        "used_fallback": fell_back,
    }));
    for w in warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

fn d_fps() -> f64 {
    30.0
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitInput {
    /// The tracks as in `video.edit_plan`.
    tracks: Vec<Track>,
    /// Pictures a second of the film (30 when left out); the cut falls on a picture.
    #[serde(default = "d_fps")]
    fps: f64,
    /// The track, counted from 0 (the main track).
    #[serde(default)]
    track: usize,
    /// Seconds of the film where the clip is cut in two.
    at: f64,
}

fn edit_split(s: &mut Session, i: SplitInput) -> CommandResult {
    let (_, ffprobe) = programs(s);
    if !i.fps.is_finite() || !(1.0..=240.0).contains(&i.fps) {
        return Err(CommandError::new(
            "invalid_input",
            format!("fps must be from 1 to 240, not {}.", i.fps),
        ));
    }
    let mut e = EditOptions::new(i.tracks, "split.mp4");
    e.fps = i.fps;
    let mut resolved = e.clone();
    resolve_tracks(s, &mut resolved.tracks)?;
    let infos = gather_infos(&resolved, &mut lookup(ffprobe))?;
    let second = split(&mut e, &infos, i.track, i.at)?;
    Ok(Output::new(json!({
        "tracks": e.tracks,
        "track": i.track,
        "first": second - 1,
        "second": second,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "video.edit_plan",
        CommandKind::Read,
        "Check an edited film and give the exact ffmpeg command, without running it. `tracks` lists video tracks: the first is the main track, whose `clips` follow one another; each clip has `path` (a video, or a png/jpg shown for `trim_end` seconds), `trim_start` and `trim_end` (seconds into the source), `transition` {kind: cut, crossfade or fade_black, duration} from the clip before, `volume` and `color` {brightness -1..1, contrast 0..3, saturation 0..3}. Later tracks lie on top: clips at `start` seconds, `layout` {anchor, margin, scale, opacity}. A track has `volume` and `mute`. `audio` adds sound files (offset, volume, fade_in, fade_out); `color` corrects the whole film; `overlays` lists {kind: logo, text_band, subtitles or watermark, ...}. `output` ends in mp4, mkv, webm or mov; codec, crf, bitrate_kbps, preset, width, height and fps as in video.plan. Returns `args`, `command`, `graph`, the frames, the length and `timeline` (where every clip lies). Example: {\"tracks\": [{\"clips\": [{\"path\": \"a.mp4\", \"trim_end\": 4}, {\"path\": \"b.mp4\", \"transition\": {\"kind\": \"crossfade\", \"duration\": 1}}]}], \"output\": \"cut.mp4\"}.",
        edit_plan,
    );
    r.add(
        MODULE,
        "video.edit_render",
        CommandKind::Session,
        "Make the edited film: the same settings as video.edit_plan, then run ffmpeg and wait for it, as video.encode does (progress to the session and to `progress_file`, `cancel_file` stops it, a hardware encoder that fails falls back to software once when `fallback` is true). The output must be inside the project folder. Returns the output path, its size in bytes, the seconds it took, the pictures encoded and the encoder used. Example: {\"tracks\": [{\"clips\": [{\"path\": \"a.mp4\"}]}], \"overlays\": [{\"kind\": \"logo\", \"path\": \"logo.png\", \"anchor\": \"top_right\"}], \"output\": \"film.mp4\"}.",
        edit_render,
    );
    r.mark_writes_files("video.edit_render");
    r.add(
        MODULE,
        "video.edit_split",
        CommandKind::Read,
        "Cut a clip in two at a time of the film and give the tracks back changed (nothing is written): the clip of `track` (0 is the main track) that runs at `at` seconds ends there, and a copy that starts there follows it with a cut. The cut falls on a picture of `fps`. Refused inside a transition. Returns `tracks`, `first` and `second` (the indexes of the two halves). Example: {\"tracks\": [{\"clips\": [{\"path\": \"a.mp4\"}]}], \"track\": 0, \"at\": 2.5}.",
        edit_split,
    );
}
