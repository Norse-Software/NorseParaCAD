//! Video export (F15.2): numbered picture files in, a film out, through the external program
//! `ffmpeg` (never linked; found as `NORSE_PARACAD_FFMPEG` or on `PATH`).
//!
//! * [`plan`]: the exact argument list from a set of options, with every check made before
//!   anything runs (pure, tested without ffmpeg).
//! * [`progress`]: reads the `-progress` stream.
//! * [`report`]: the progress file of `video.encode`.
//! * [`detect`]: which encoders this ffmpeg has, and which hardware encoders work here.
//! * [`run`]: starts ffmpeg, follows the progress, and says what went wrong.
//! * [`probe`]: `ffprobe` on a file.
//! * [`edit`]: clip editing (trim, split, tracks, transitions, colour, sound mix) as one
//!   filter graph; [`overlay`]: logo, text band, subtitles, watermark, colour correction.
//! * [`commands`]: `video.encoders`, `video.plan`, `video.encode`, `video.probe`; call
//!   [`commands::register`] beside the other modules.
//! * [`thumbnail`], [`publish`], [`publish_commands`]: the thumbnail with text, publishing
//!   presets, chapters and the description (`video.thumbnail`, `video.publish_preset`,
//!   `video.description`; F15.3, files next to the film, nothing uploaded).

pub mod commands;
pub mod detect;
pub mod edit;
pub mod editcmd;
pub mod overlay;
pub mod plan;
pub mod probe;
pub mod progress;
pub mod publish;
pub mod publish_commands;
pub mod report;
pub mod run;
pub mod thumbnail;

use sf_core::command::CommandError;

/// What went wrong, with a code for programs and a hint for people.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoError {
    pub code: &'static str,
    pub message: String,
    pub hint: Option<String>,
}

impl VideoError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        VideoError {
            code,
            message: message.into(),
            hint: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl std::fmt::Display for VideoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl From<VideoError> for CommandError {
    fn from(e: VideoError) -> Self {
        let c = CommandError::new(e.code, e.message);
        match e.hint {
            Some(h) => c.with_hint(h),
            None => c,
        }
    }
}

/// The program that is run for ffmpeg: `NORSE_PARACAD_FFMPEG` (or the variable of an old name of
/// the program) when set and not empty, else `ffmpeg`.
pub fn ffmpeg_program() -> String {
    program_from(sf_core::names::env_var("FFMPEG").as_deref(), "ffmpeg")
}

/// The program that is run for ffprobe: `NORSE_PARACAD_FFPROBE`, else `ffprobe`.
pub fn ffprobe_program() -> String {
    program_from(sf_core::names::env_var("FFPROBE").as_deref(), "ffprobe")
}

/// `value` when it holds something, else `default`.
pub fn program_from(value: Option<&str>, default: &str) -> String {
    match value {
        Some(v) if !v.trim().is_empty() => v.trim().to_owned(),
        _ => default.to_owned(),
    }
}

/// The error for a program that cannot be started.
pub fn missing_program(program: &str, err: &std::io::Error) -> VideoError {
    if err.kind() == std::io::ErrorKind::NotFound {
        VideoError::new(
            "ffmpeg_missing",
            format!("The program `{program}` was not found."),
        )
        .with_hint(
            "Install ffmpeg (with your package manager), or set NORSE_PARACAD_FFMPEG to the full path of the ffmpeg program.",
        )
    } else {
        VideoError::new(
            "ffmpeg_failed_to_start",
            format!("The program `{program}` could not be started: {err}"),
        )
    }
}
