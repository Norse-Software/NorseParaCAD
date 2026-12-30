//! The commands of the video export (F15.2): `video.encoders`, `video.plan`, `video.encode`,
//! `video.probe`. Call [`register`] beside the other modules.

use crate::detect::detect_cached;
use crate::plan::{Options, Plan};
use crate::progress::Progress;
use crate::report::{self, ProgressFile};
use crate::run::run_with;
use crate::{VideoError, ffmpeg_program, ffprobe_program, probe::probe};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use std::path::PathBuf;
use std::rc::Rc;

const MODULE: &str = "video";

/// Who hears the progress of an encode.
pub type ProgressHook = Rc<dyn Fn(&Progress)>;

/// What the session keeps for the video export: the programs to use instead of the ones the
/// environment names (for a front end or a test), and who wants to hear the progress.
#[derive(Default)]
pub struct VideoSession {
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
    /// Called at every progress block of `video.encode`.
    pub on_progress: Option<ProgressHook>,
    /// The latest block of the last or running encode.
    pub last: Option<Progress>,
}

fn programs(s: &mut Session) -> (String, String) {
    let v = s.ext::<VideoSession>();
    (
        v.ffmpeg.clone().unwrap_or_else(ffmpeg_program),
        v.ffprobe.clone().unwrap_or_else(ffprobe_program),
    )
}

/// Paths in the options as the session reads them: the output must stay in the project.
fn resolve(s: &Session, mut o: Options) -> Result<Options, CommandError> {
    let p = |s: &Session, path: &PathBuf, write: bool| -> Result<PathBuf, CommandError> {
        s.resolve_path(&path.to_string_lossy(), write)
    };
    o.frames_dir = p(s, &o.frames_dir, false)?;
    o.output = p(s, &o.output, true)?;
    if let Some(f) = &o.progress_file {
        o.progress_file = Some(p(s, f, true)?);
    }
    if let Some(f) = &o.cancel_file {
        o.cancel_file = Some(p(s, f, true)?);
    }
    for a in &mut o.audio {
        a.path = p(s, &a.path, false)?;
    }
    for ov in &mut o.overlays {
        for f in ov.paths_mut() {
            *f = p(s, f, false)?;
        }
    }
    Ok(o)
}

fn plan_json(program: &str, plan: &Plan) -> Value {
    json!({
        "program": program,
        "args": plan.args,
        "command": plan.command_line(program),
        "encoder": plan.encoder,
        "codec": plan.codec.name(),
        "container": plan.container.name(),
        "frames": plan.frames,
        "duration": plan.duration,
        "expected_frames": plan.expected_frames,
        "has_audio": plan.has_audio,
        "size": plan.size.map(|(w, h)| json!([w, h])),
        "output": plan.output.display().to_string(),
    })
}

// ------------------------------------------------------------------ encoders

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EncodersInput {
    /// Look again instead of using what was found earlier in this run of the program.
    #[serde(default)]
    refresh: bool,
}

fn encoders(s: &mut Session, i: EncodersInput) -> CommandResult {
    let (program, _) = programs(s);
    let caps = detect_cached(&program, i.refresh)?;
    let usable: Vec<&str> = caps
        .encoders
        .iter()
        .filter(|e| e.present && e.hardware_ok.unwrap_or(true))
        .map(|e| e.codec)
        .collect();
    Ok(Output::new(json!({
        "program": caps.program,
        "version": caps.version,
        "encoders": caps.encoders,
        "usable": usable,
        "containers": caps.containers.iter().map(|(n, ok)| (n.clone(), json!(ok))).collect::<serde_json::Map<_, _>>(),
        "audio_decoders": caps.audio_decoders,
        "audio_encoders": caps.audio_encoders,
        "hwaccels": caps.hwaccels,
    })))
}

// ------------------------------------------------------------------ plan and encode

fn plan(s: &mut Session, o: Options) -> CommandResult {
    let (program, _) = programs(s);
    let o = resolve(s, o)?;
    let p = Plan::new(&o)?;
    let mut out = Output::new(plan_json(&program, &p));
    for w in &p.warnings {
        out = out.with_warning(w.clone());
    }
    Ok(out)
}

/// Bytes of the output: the file, or all the numbered files of a sequence.
fn output_bytes(plan: &Plan) -> u64 {
    if plan.codec == crate::plan::Codec::PngSequence {
        let name = plan
            .output
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let Ok((pre, w, post)) = crate::plan::split_pattern(name) else {
            return 0;
        };
        let mut total = 0;
        for n in 1.. {
            let f = plan.output.with_file_name(format!("{pre}{n:0w$}{post}"));
            match std::fs::metadata(&f) {
                Ok(m) => total += m.len(),
                Err(_) => break,
            }
        }
        total
    } else {
        std::fs::metadata(&plan.output)
            .map(|m| m.len())
            .unwrap_or(0)
    }
}

fn remove_partial(plan: &Plan) {
    if plan.codec != crate::plan::Codec::PngSequence {
        let _ = std::fs::remove_file(&plan.output);
    }
}

/// A cancelled run leaves nothing: the film, or every numbered file of a sequence.
fn remove_cancelled(plan: &Plan) {
    if plan.codec == crate::plan::Codec::PngSequence {
        let name = plan
            .output
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if let Ok((pre, w, post)) = crate::plan::split_pattern(name) {
            for n in 1.. {
                let f = plan.output.with_file_name(format!("{pre}{n:0w$}{post}"));
                if std::fs::remove_file(&f).is_err() {
                    break;
                }
            }
        }
    } else {
        let _ = std::fs::remove_file(&plan.output);
    }
}

fn encode(s: &mut Session, o: Options) -> CommandResult {
    let (program, _) = programs(s);
    let o = resolve(s, o)?;
    let first = Plan::new(&o)?;
    // a cancel file left from an earlier run must not stop this one
    if let Some(c) = &o.cancel_file {
        let _ = std::fs::remove_file(c);
    }
    let mut file = o.progress_file.clone().map(ProgressFile::new);
    let result = encode_runs(s, &o, &program, first, &mut file);
    if let Some(f) = &mut file {
        let (state, frames) = match &result {
            Ok(out) => (
                report::DONE,
                out.value["frames_encoded"].as_u64().unwrap_or(0),
            ),
            Err(e) if e.code == "cancelled" => (report::CANCELLED, 0),
            Err(_) => (report::FAILED, 0),
        };
        f.finish(state, frames);
    }
    if let (Err(e), Some(c)) = (&result, &o.cancel_file)
        && e.code == "cancelled"
    {
        let _ = std::fs::remove_file(c);
    }
    result
}

fn encode_runs(
    s: &mut Session,
    o: &Options,
    program: &str,
    first: Plan,
    file: &mut Option<ProgressFile>,
) -> CommandResult {
    let hook = s.ext::<VideoSession>().on_progress.clone();
    let cancel = o.cancel_file.clone();
    let report = |p: &Progress, s_last: &mut Option<Progress>, f: &mut Option<ProgressFile>| {
        *s_last = Some(p.clone());
        if let Some(f) = f {
            f.update(p);
        }
        if let Some(h) = &hook {
            h(p);
        }
    };
    let mut latest: Option<Progress> = None;
    let mut warnings = first.warnings.clone();
    let mut used = first.clone();
    let mut fell_back = false;
    let tried = run_with(program, &first, cancel.as_deref(), &mut |p| {
        report(p, &mut latest, file)
    });
    let stats = match tried {
        Ok(st) => st,
        Err(e) if e.code != "cancelled" && first.codec.is_hardware() && o.fallback => {
            let soft = Plan::software_options(o).ok_or_else(|| CommandError::from(e.clone()))?;
            remove_partial(&first);
            let second = Plan::new(&soft).map_err(|e2| {
                CommandError::from(VideoError::new(
                    "encode_failed",
                    format!(
                        "{} failed ({}), and the software encoder could not be planned: {}",
                        first.encoder, e.message, e2.message
                    ),
                ))
            })?;
            warnings.push(format!(
                "{} did not work here ({}); {} was used instead.",
                first.encoder,
                e.message.lines().next().unwrap_or(""),
                second.encoder
            ));
            warnings.extend(second.warnings.iter().cloned());
            used = second.clone();
            fell_back = true;
            run_with(program, &second, cancel.as_deref(), &mut |p| {
                report(p, &mut latest, file)
            })
            .map_err(|e2| {
                if e2.code == "cancelled" {
                    remove_cancelled(&second);
                    return CommandError::from(e2);
                }
                remove_partial(&second);
                CommandError::from(VideoError::new(
                    "encode_failed",
                    format!(
                        "{} failed ({}), and so did {}: {}",
                        first.encoder, e.message, second.encoder, e2.message
                    ),
                ))
            })?
        }
        Err(e) => {
            if e.code == "cancelled" {
                remove_cancelled(&first);
            } else {
                remove_partial(&first);
            }
            return Err(e.into());
        }
    };
    s.ext::<VideoSession>().last = latest;
    let mut out = Output::new(json!({
        "output": used.output.display().to_string(),
        "bytes": output_bytes(&used),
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

// ------------------------------------------------------------------ probe

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProbeInput {
    /// A video, sound or picture file.
    path: String,
    /// Also count the pictures by reading the file (slower; some containers do not say).
    #[serde(default)]
    count_frames: bool,
}

fn probe_cmd(s: &mut Session, i: ProbeInput) -> CommandResult {
    let (_, ffprobe) = programs(s);
    let path = s.resolve_path(&i.path, false)?;
    let v = probe(&ffprobe, &path.to_string_lossy(), i.count_frames)?;
    Ok(Output::new(v))
}

pub fn register(r: &mut CommandRegistry) {
    crate::publish_commands::register(r);
    r.add(
        MODULE,
        "video.encoders",
        CommandKind::Read,
        "Say what the ffmpeg program on this machine can make: for every codec of the export (h264, hevc, av1, vp9, gif ...) whether its encoder is there and, for the hardware ones (h264_nvenc, hevc_nvenc, av1_nvenc, av1_vaapi), whether a short test encode worked here (`hardware_ok`). Also the containers, the audio formats it reads and the hardware methods. The test runs once for each program and is remembered; `refresh` asks again. Fails with a hint when ffmpeg is not installed (set NORSE_PARACAD_FFMPEG to a full path if it is somewhere else). Example: {}.",
        encoders,
    );
    r.add(
        MODULE,
        "video.plan",
        CommandKind::Read,
        "Check the settings of a film and give the exact ffmpeg command, without running it. The pictures are numbered files in `frames_dir` (frame_0001.png ... as anim.render writes them); `output` ends in mp4, mkv, webm, mov or gif and decides the container. `codec` is h264, h264_nvenc, hevc, hevc_nvenc, av1, av1_aom, av1_nvenc, av1_vaapi, vp9, gif, png_sequence or copy; `crf` or `bitrate_kbps` sets the quality, `preset` the speed; `width` and `height` scale (even numbers for most codecs; `round_size` rounds up, `pad` keeps the shape); `fps` is the pictures a second and `output_fps` converts; `audio` lists sound files with `offset`, `volume`, `fade_in` and `fade_out` in seconds, mixed and cut to the length of the film; `color` {brightness, contrast, saturation} corrects the picture and `overlays` draws a logo, text band, subtitles or watermark on it (as in video.edit_plan). Refuses an odd size, a codec the container cannot hold, missing pictures (naming the first missing number), a missing output folder and an existing output unless `overwrite`. Returns `args`, the joined `command`, the frames and the length. Example: {\"frames_dir\": \"frames\", \"output\": \"film.mp4\", \"fps\": 30, \"codec\": \"h264\", \"crf\": 20}.",
        plan,
    );
    r.add(
        MODULE,
        "video.encode",
        CommandKind::Session,
        "Make the film: the same settings as video.plan, then run ffmpeg and wait for it. The progress (picture, percentage, speed) goes to whoever listens in the session; the answer comes at the end with the output path, its size in bytes, the seconds it took, the pictures encoded and the encoder used. When a hardware encoder fails to start (no device, too many sessions) and `fallback` is true (the default) the matching software encoder is tried once and a warning says so. The output must be inside the project folder. `progress_file` names a file (inside the project) that gets the latest progress as one line of JSON, at most ten times a second: {frame, percent, fps, speed, out_time_s, state} with the state running, done, cancelled or failed; `cancel_file` names a file (inside the project): when it appears ffmpeg is asked to quit (killed after 2 seconds if it does not), the half-made film is removed and the answer is the error `cancelled`. A failed run removes the half-written file and shows what ffmpeg said. Example: {\"frames_dir\": \"frames\", \"output\": \"film.mp4\", \"fps\": 30, \"codec\": \"h264_nvenc\", \"crf\": 23, \"fallback\": true}.",
        encode,
    );
    r.mark_writes_files("video.encode");
    r.add(
        MODULE,
        "video.probe",
        CommandKind::Read,
        "Read a video, sound or picture file with ffprobe: the container, the length in seconds, the size in bytes and each stream (type, codec, width, height, frames a second, duration, sample rate, channels). `count_frames` also counts the pictures by reading the file. For checking a film that was made, or a sound file before it is mixed in. Example: {\"path\": \"film.mp4\", \"count_frames\": true}.",
        probe_cmd,
    );
    crate::editcmd::register(r);
}
