//! `ffprobe` on a file: duration, streams, codecs, sizes.

use crate::VideoError;
use crate::detect::run_limited;
use serde_json::{Value, json};

/// What ffprobe says about a file, tidied.
pub fn probe(program: &str, path: &str, count_frames: bool) -> Result<Value, VideoError> {
    let mut args: Vec<String> = [
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    if count_frames {
        args.push("-count_frames".to_owned());
    }
    args.push(path.to_owned());
    let (ok, out, err) = run_limited(program, &args, 60)?;
    if !ok {
        return Err(VideoError::new(
            "probe_failed",
            format!("ffprobe could not read {path}: {}", err.trim()),
        ));
    }
    parse_probe(&out)
}

/// The tidy form of the JSON ffprobe prints.
pub fn parse_probe(text: &str) -> Result<Value, VideoError> {
    let raw: Value = serde_json::from_str(text)
        .map_err(|e| VideoError::new("probe_failed", format!("ffprobe gave no JSON: {e}")))?;
    let number = |v: &Value| -> Option<f64> {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    };
    let rate = |v: &Value| -> Option<f64> {
        let s = v.as_str()?;
        let (a, b) = s.split_once('/')?;
        let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
        (b != 0.0).then(|| a / b)
    };
    let mut streams = Vec::new();
    for st in raw["streams"].as_array().cloned().unwrap_or_default() {
        let frames = number(&st["nb_read_frames"]).or_else(|| number(&st["nb_frames"]));
        streams.push(json!({
            "index": st["index"], "type": st["codec_type"], "codec": st["codec_name"],
            "width": st["width"], "height": st["height"], "pix_fmt": st["pix_fmt"],
            "fps": rate(&st["avg_frame_rate"]).or_else(|| rate(&st["r_frame_rate"])),
            "duration": number(&st["duration"]),
            "frames": frames,
            "sample_rate": number(&st["sample_rate"]),
            "channels": st["channels"],
        }));
    }
    Ok(json!({
        "format": raw["format"]["format_name"],
        "duration": number(&raw["format"]["duration"]),
        "bytes": number(&raw["format"]["size"]),
        "streams": streams,
    }))
}
