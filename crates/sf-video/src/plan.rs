//! The plan: from options to the exact ffmpeg argument list, checked before anything runs.

use crate::VideoError;
use crate::overlay::{ColorCorrection, Overlay, OverlayGraph, overlay_graph};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The device the VAAPI encoders use.
pub const VAAPI_DEVICE: &str = "/dev/dri/renderD128";

/// The video codec (and with it the encoder) to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    /// H.264 with libx264.
    H264,
    H264Nvenc,
    /// H.265 with libx265.
    Hevc,
    HevcNvenc,
    /// AV1 with libsvtav1.
    Av1,
    /// AV1 with libaom-av1 (slow, but often there when libsvtav1 is not).
    Av1Aom,
    Av1Nvenc,
    Av1Vaapi,
    /// VP9 with libvpx-vp9.
    Vp9,
    /// An animated picture with a palette made from the frames.
    Gif,
    /// Numbered PNG files; `output` is a pattern such as `out/shot_%04d.png`.
    PngSequence,
    /// The frames as they are (PNG pictures) in an mkv or mov file.
    Copy,
}

impl Codec {
    pub const ALL: [Codec; 12] = [
        Codec::H264,
        Codec::H264Nvenc,
        Codec::Hevc,
        Codec::HevcNvenc,
        Codec::Av1,
        Codec::Av1Aom,
        Codec::Av1Nvenc,
        Codec::Av1Vaapi,
        Codec::Vp9,
        Codec::Gif,
        Codec::PngSequence,
        Codec::Copy,
    ];

    /// The name in the options (`h264_nvenc`).
    pub fn name(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::H264Nvenc => "h264_nvenc",
            Codec::Hevc => "hevc",
            Codec::HevcNvenc => "hevc_nvenc",
            Codec::Av1 => "av1",
            Codec::Av1Aom => "av1_aom",
            Codec::Av1Nvenc => "av1_nvenc",
            Codec::Av1Vaapi => "av1_vaapi",
            Codec::Vp9 => "vp9",
            Codec::Gif => "gif",
            Codec::PngSequence => "png_sequence",
            Codec::Copy => "copy",
        }
    }

    /// The name of the encoder in ffmpeg.
    pub fn encoder(self) -> &'static str {
        match self {
            Codec::H264 => "libx264",
            Codec::H264Nvenc => "h264_nvenc",
            Codec::Hevc => "libx265",
            Codec::HevcNvenc => "hevc_nvenc",
            Codec::Av1 => "libsvtav1",
            Codec::Av1Aom => "libaom-av1",
            Codec::Av1Nvenc => "av1_nvenc",
            Codec::Av1Vaapi => "av1_vaapi",
            Codec::Vp9 => "libvpx-vp9",
            Codec::Gif => "gif",
            Codec::PngSequence => "png",
            Codec::Copy => "copy",
        }
    }

    pub fn is_hardware(self) -> bool {
        matches!(
            self,
            Codec::H264Nvenc | Codec::HevcNvenc | Codec::Av1Nvenc | Codec::Av1Vaapi
        )
    }

    /// The software encoder that makes the same kind of file when the hardware one fails.
    pub fn software_fallback(self) -> Option<Codec> {
        match self {
            Codec::H264Nvenc => Some(Codec::H264),
            Codec::HevcNvenc => Some(Codec::Hevc),
            Codec::Av1Nvenc | Codec::Av1Vaapi => Some(Codec::Av1),
            _ => None,
        }
    }

    /// Whether the picture is converted to `yuv420p`, which needs an even width and height.
    pub fn needs_even_size(self) -> bool {
        matches!(
            self,
            Codec::H264
                | Codec::H264Nvenc
                | Codec::Hevc
                | Codec::HevcNvenc
                | Codec::Av1
                | Codec::Av1Aom
                | Codec::Av1Nvenc
                | Codec::Av1Vaapi
        )
    }

    /// The range of `crf` (the constant quality number; lower is better) for this encoder.
    pub fn crf_range(self) -> Option<(u32, u32)> {
        match self {
            Codec::H264 | Codec::Hevc | Codec::H264Nvenc | Codec::HevcNvenc => Some((0, 51)),
            Codec::Av1 | Codec::Av1Aom | Codec::Vp9 => Some((0, 63)),
            Codec::Av1Nvenc | Codec::Av1Vaapi => Some((0, 255)),
            _ => None,
        }
    }

    fn default_crf(self) -> u32 {
        match self {
            Codec::H264 => 20,
            Codec::Hevc => 24,
            Codec::H264Nvenc | Codec::HevcNvenc => 23,
            Codec::Av1 | Codec::Av1Aom | Codec::Av1Nvenc | Codec::Av1Vaapi => 30,
            Codec::Vp9 => 31,
            _ => 0,
        }
    }

    /// The presets this encoder takes; the first is not the default (see `default_preset`).
    pub fn presets(self) -> Vec<String> {
        let list: &[&str] = match self {
            Codec::H264 | Codec::Hevc => &[
                "ultrafast",
                "superfast",
                "veryfast",
                "faster",
                "fast",
                "medium",
                "slow",
                "slower",
                "veryslow",
            ],
            Codec::H264Nvenc | Codec::HevcNvenc | Codec::Av1Nvenc => {
                &["p1", "p2", "p3", "p4", "p5", "p6", "p7"]
            }
            Codec::Av1 => &[
                "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
            ],
            Codec::Av1Aom | Codec::Vp9 => &["0", "1", "2", "3", "4", "5", "6", "7", "8"],
            _ => &[],
        };
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn default_preset(self) -> Option<&'static str> {
        match self {
            Codec::H264 | Codec::Hevc => Some("medium"),
            Codec::H264Nvenc | Codec::HevcNvenc | Codec::Av1Nvenc => Some("p5"),
            Codec::Av1 => Some("8"),
            Codec::Av1Aom => Some("8"),
            Codec::Vp9 => Some("2"),
            _ => None,
        }
    }

    fn is_nvenc(self) -> bool {
        matches!(self, Codec::H264Nvenc | Codec::HevcNvenc | Codec::Av1Nvenc)
    }

    fn is_hevc(self) -> bool {
        matches!(self, Codec::Hevc | Codec::HevcNvenc)
    }
}

/// An audio file laid on the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioInput {
    /// The file (any format ffmpeg reads: wav, flac, mp3, aac, ogg, opus ...).
    pub path: PathBuf,
    /// Seconds into the film where the sound starts (0 when left out).
    #[serde(default)]
    pub offset: f64,
    /// Loudness factor: 1 is as it is, 0.5 half as loud (0 to 10).
    #[serde(default = "one_f")]
    pub volume: f64,
    /// Seconds of fade-in from the start of the sound.
    #[serde(default)]
    pub fade_in: f64,
    /// Seconds of fade-out that end at the end of the film.
    #[serde(default)]
    pub fade_out: f64,
}

impl AudioInput {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        AudioInput {
            path: path.into(),
            offset: 0.0,
            volume: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
        }
    }
}

fn one_f() -> f64 {
    1.0
}
fn one() -> u32 {
    1
}
fn d_fps() -> f64 {
    30.0
}
fn yes() -> bool {
    true
}
fn d_pattern() -> String {
    "frame_%04d.png".to_owned()
}

/// Everything that decides what ffmpeg is asked to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Options {
    /// The folder with the numbered pictures (as `anim.render` writes them).
    pub frames_dir: PathBuf,
    /// The file names, with the number as `%04d` (`frame_%04d.png` when left out).
    #[serde(default = "d_pattern")]
    pub pattern: String,
    /// The number of the first picture (1 when left out).
    #[serde(default = "one")]
    pub start_number: u32,
    /// How many pictures to use (all of them, up to the first gap, when left out).
    pub frame_count: Option<u32>,
    /// Pictures a second in the folder, 1 to 240 (30 when left out); decides the length.
    #[serde(default = "d_fps")]
    pub fps: f64,
    /// Pictures a second in the film when that is not the same as `fps` (1 to 240).
    pub output_fps: Option<f64>,
    /// The file to make; its ending (mp4, mkv, webm, mov, gif) decides the container. For
    /// `png_sequence` a pattern with `%04d` ending in `.png`.
    pub output: PathBuf,
    /// The codec (by the ending of `output` when left out: h264, vp9 for webm, gif).
    pub codec: Option<Codec>,
    /// Constant quality; lower is better. The range depends on the codec (0 to 51 for h264).
    pub crf: Option<u32>,
    /// Bitrate in kilobits a second, instead of `crf`.
    pub bitrate_kbps: Option<u32>,
    /// The speed/size trade-off of the encoder (`medium`, `p5`, `8` ...).
    pub preset: Option<String>,
    /// Width of the film in pixels (even for most codecs).
    pub width: Option<u32>,
    /// Height of the film in pixels.
    pub height: Option<u32>,
    /// With both `width` and `height`: keep the shape of the pictures and fill the rest black.
    #[serde(default)]
    pub pad: bool,
    /// Round an odd width or height up to the next even number instead of refusing it.
    #[serde(default)]
    pub round_size: bool,
    /// Sound files, mixed together (not with gif or png_sequence).
    #[serde(default)]
    pub audio: Vec<AudioInput>,
    /// Brightness, contrast and saturation of the whole film.
    #[serde(default)]
    pub color: Option<ColorCorrection>,
    /// Logo, text band, subtitles and watermark, drawn in this order (not with copy).
    #[serde(default)]
    pub overlays: Vec<Overlay>,
    /// Replace the output when it is there already.
    #[serde(default)]
    pub overwrite: bool,
    /// For `video.encode`: when a hardware encoder fails to start, try the software one once.
    #[serde(default = "yes")]
    pub fallback: bool,
    /// For `video.encode`: a file that gets the latest progress as one line of JSON (frame,
    /// percent, fps, speed, out_time_s, state), rewritten whole a few times a second.
    pub progress_file: Option<PathBuf>,
    /// For `video.encode`: when this file appears the run is stopped and the half-made film
    /// removed; the answer is the error `cancelled`.
    pub cancel_file: Option<PathBuf>,
}

impl Options {
    /// Options with nothing but the two paths.
    pub fn new(frames_dir: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        Options {
            frames_dir: frames_dir.into(),
            pattern: d_pattern(),
            start_number: 1,
            frame_count: None,
            fps: 30.0,
            output_fps: None,
            output: output.into(),
            codec: None,
            crf: None,
            bitrate_kbps: None,
            preset: None,
            width: None,
            height: None,
            pad: false,
            round_size: false,
            audio: Vec::new(),
            color: None,
            overlays: Vec::new(),
            overwrite: false,
            fallback: true,
            progress_file: None,
            cancel_file: None,
        }
    }
}

/// The container, from the ending of the output file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mkv,
    Webm,
    Mov,
    Gif,
    Png,
}

impl Container {
    pub fn from_path(p: &Path) -> Result<Container, VideoError> {
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        match ext.as_str() {
            "mp4" => Ok(Container::Mp4),
            "mkv" => Ok(Container::Mkv),
            "webm" => Ok(Container::Webm),
            "mov" => Ok(Container::Mov),
            "gif" => Ok(Container::Gif),
            "png" => Ok(Container::Png),
            _ => Err(VideoError::new(
                "invalid_input",
                format!("The ending `.{ext}` of the output is not a container this export makes."),
            )
            .with_hint(
                "Use .mp4, .mkv, .webm, .mov or .gif (or a .png pattern with png_sequence).",
            )),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Webm => "webm",
            Container::Mov => "mov",
            Container::Gif => "gif",
            Container::Png => "png",
        }
    }

    pub(crate) fn default_codec(self) -> Codec {
        match self {
            Container::Mp4 | Container::Mkv | Container::Mov => Codec::H264,
            Container::Webm => Codec::Vp9,
            Container::Gif => Codec::Gif,
            Container::Png => Codec::PngSequence,
        }
    }

    /// Whether the codec may go into this container.
    pub(crate) fn allows(self, c: Codec) -> bool {
        match self {
            Container::Mp4 => !matches!(c, Codec::Gif | Codec::PngSequence | Codec::Copy),
            Container::Mkv => !matches!(c, Codec::Gif | Codec::PngSequence),
            Container::Webm => matches!(
                c,
                Codec::Vp9 | Codec::Av1 | Codec::Av1Aom | Codec::Av1Nvenc | Codec::Av1Vaapi
            ),
            Container::Mov => matches!(
                c,
                Codec::H264 | Codec::H264Nvenc | Codec::Hevc | Codec::HevcNvenc | Codec::Copy
            ),
            Container::Gif => c == Codec::Gif,
            Container::Png => c == Codec::PngSequence,
        }
    }
}

/// The checked plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The arguments to give ffmpeg (not the program itself).
    pub args: Vec<String>,
    pub codec: Codec,
    pub container: Container,
    /// The ffmpeg name of the encoder.
    pub encoder: &'static str,
    /// Pictures used from the folder.
    pub frames: u32,
    /// Length of the film in seconds (pictures divided by `fps`).
    pub duration: f64,
    /// Pictures the film will hold (what the progress counts towards).
    pub expected_frames: u32,
    pub has_audio: bool,
    pub output: PathBuf,
    /// The width and height of the film, when they are known before it runs.
    pub size: Option<(u32, u32)>,
    pub warnings: Vec<String>,
}

impl Plan {
    /// The arguments as one line to read (and paste into a shell): names with spaces or
    /// characters a shell reads are put in quotes.
    pub fn command_line(&self, program: &str) -> String {
        let mut parts = vec![quote(program)];
        parts.extend(self.args.iter().map(|a| quote(a)));
        parts.join(" ")
    }

    /// Check the options against the files and build the arguments.
    pub fn new(o: &Options) -> Result<Plan, VideoError> {
        let bad = |m: String| VideoError::new("invalid_input", m);
        check_fps("fps", o.fps)?;
        if let Some(f) = o.output_fps {
            check_fps("output_fps", f)?;
        }
        let container = Container::from_path(&o.output)?;
        let codec = o.codec.unwrap_or_else(|| container.default_codec());
        if !container.allows(codec) {
            return Err(bad(format!(
                "The codec {} cannot go into a .{} file.",
                codec.name(),
                container.name()
            ))
            .with_hint(allowed_hint(container)));
        }
        check_quality(codec, o.crf, o.bitrate_kbps, o.preset.as_deref())?;
        if codec == Codec::Copy
            && (o.width.is_some()
                || o.height.is_some()
                || o.output_fps.is_some_and(|f| f != o.fps)
                || o.pad)
        {
            return Err(bad(
                "copy keeps the pictures as they are: no size or frame rate change.".to_owned(),
            ));
        }
        // frames
        let found = check_frames(o)?;
        let frames = found.count;
        let duration = f64::from(frames) / o.fps;
        let out_fps = o.output_fps.unwrap_or(o.fps);
        let expected_frames = (duration * out_fps).round().max(1.0) as u32;
        // output place
        let out_check = if codec == Codec::PngSequence {
            sequence_first(&o.output)?
        } else {
            o.output.clone()
        };
        let folder = o.output.parent().filter(|p| !p.as_os_str().is_empty());
        if let Some(f) = folder
            && !f.is_dir()
        {
            return Err(VideoError::new(
                "output_folder_missing",
                format!("The folder {} does not exist.", f.display()),
            )
            .with_hint("Make the folder first."));
        }
        if out_check.exists() && !o.overwrite {
            return Err(VideoError::new(
                "file_exists",
                format!("{} already exists.", out_check.display()),
            )
            .with_hint("Choose another file name, or set overwrite: true."));
        }
        // size
        let mut warnings = Vec::new();
        let mut width = o.width;
        let mut height = o.height;
        if o.pad && (width.is_none() || height.is_none()) {
            return Err(bad("`pad` needs both `width` and `height`.".to_owned()));
        }
        for (name, v) in [("width", width), ("height", height)] {
            if v == Some(0) {
                return Err(bad(format!("The {name} must be at least 1.")));
            }
        }
        if codec.needs_even_size() {
            if width.is_none()
                && height.is_none()
                && let Some((w, h)) = found.size
                && (w % 2 == 1 || h % 2 == 1)
            {
                if !o.round_size {
                    return Err(bad(format!(
                        "The pictures are {w} x {h}, and {} needs an even width and height.",
                        codec.name()
                    ))
                    .with_hint("Give an even width and height, or set round_size: true."));
                }
                warnings.push(format!(
                    "The pictures are {w} x {h}; the film is {} x {}.",
                    w + w % 2,
                    h + h % 2
                ));
                width = Some(w + w % 2);
                height = Some(h + h % 2);
            }
            for (name, v) in [("width", &mut width), ("height", &mut height)] {
                if let Some(x) = *v
                    && x % 2 == 1
                {
                    if !o.round_size {
                        return Err(bad(format!(
                            "The {name} {x} is odd, and {} needs an even width and height.",
                            codec.name()
                        ))
                        .with_hint(format!("Use {} or set round_size: true.", x + 1)));
                    }
                    warnings.push(format!(
                        "The {name} {x} is odd; it was rounded up to {}.",
                        x + 1
                    ));
                    *v = Some(x + 1);
                }
            }
        }
        // sound
        let has_audio = !o.audio.is_empty();
        if has_audio && matches!(codec, Codec::Gif | Codec::PngSequence) {
            return Err(bad(format!("{} cannot carry sound.", codec.name())));
        }
        if has_audio && codec == Codec::Copy {
            return Err(bad("copy cannot be mixed with sound.".to_owned()));
        }
        for (i, a) in o.audio.iter().enumerate() {
            check_audio(i, a, duration)?;
        }
        let size = match (width, height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => None,
        };
        // colour and overlays
        if let Some(c) = &o.color {
            c.check("The film's colour")?;
        }
        let decorated = o.color.is_some_and(|c| !c.is_neutral()) || !o.overlays.is_empty();
        if decorated && codec == Codec::Copy {
            return Err(bad(
                "copy keeps the pictures as they are: no colour correction or overlays.".to_owned(),
            ));
        }
        let overlay = if o.overlays.is_empty() {
            None
        } else {
            let film = film_size(width, height, found.size).ok_or_else(|| {
                bad("The size of the pictures is not known (they are not PNG files): give width and height for the overlays.".to_owned())
            })?;
            let og = overlay_graph(&o.overlays, "pre", "ov", 1 + o.audio.len(), film, duration)?;
            warnings.extend(og.warnings.iter().cloned());
            Some(og)
        };
        let args = build_args(
            o,
            codec,
            container,
            &found,
            duration,
            width,
            height,
            overlay.as_ref(),
        );
        Ok(Plan {
            args,
            codec,
            container,
            encoder: codec.encoder(),
            frames,
            duration,
            expected_frames,
            has_audio,
            output: o.output.clone(),
            size,
            warnings,
        })
    }

    /// The same options with the software encoder of a hardware one; `None` when it is not
    /// hardware. A quality number that does not fit the software encoder is dropped.
    pub fn software_options(o: &Options) -> Option<Options> {
        let codec = o.codec?;
        let soft = codec.software_fallback()?;
        let mut n = o.clone();
        n.codec = Some(soft);
        n.preset = None;
        n.overwrite = o.overwrite;
        if let (Some(c), Some((lo, hi))) = (n.crf, soft.crf_range())
            && (c < lo || c > hi)
        {
            n.crf = None;
        }
        Some(n)
    }
}

/// The checks of `crf`, `bitrate_kbps` and `preset` against the codec.
pub(crate) fn check_quality(
    codec: Codec,
    crf: Option<u32>,
    bitrate_kbps: Option<u32>,
    preset: Option<&str>,
) -> Result<(), VideoError> {
    let bad = |m: String| VideoError::new("invalid_input", m);
    if crf.is_some() && bitrate_kbps.is_some() {
        return Err(bad(
            "Give either `crf` or `bitrate_kbps`, not both.".to_owned()
        ));
    }
    let quality_free = matches!(codec, Codec::Gif | Codec::PngSequence | Codec::Copy);
    if quality_free && (crf.is_some() || bitrate_kbps.is_some() || preset.is_some()) {
        return Err(bad(format!(
            "{} takes no crf, bitrate or preset.",
            codec.name()
        )));
    }
    if let (Some(c), Some((lo, hi))) = (crf, codec.crf_range())
        && (c < lo || c > hi)
    {
        return Err(bad(format!(
            "crf {c} is outside {lo} to {hi}, which is the range of {}.",
            codec.encoder()
        )));
    }
    if let Some(b) = bitrate_kbps
        && !(50..=500_000).contains(&b)
    {
        return Err(bad(format!(
            "The bitrate {b} kbit/s is outside 50 to 500000."
        )));
    }
    if let Some(p) = preset {
        let list = codec.presets();
        if list.is_empty() {
            return Err(bad(format!("{} takes no preset.", codec.encoder())));
        }
        if !list.iter().any(|x| x == p) {
            return Err(bad(format!(
                "The preset `{p}` is not one of {} for {}.",
                list.join(", "),
                codec.encoder()
            )));
        }
    }
    Ok(())
}

/// The size of the film: the given one, or the pictures' scaled to a given width or height
/// (even, as `scale=-2` makes it), or the pictures' own.
fn film_size(w: Option<u32>, h: Option<u32>, pics: Option<(u32, u32)>) -> Option<(u32, u32)> {
    let even = |x: f64| -> u32 { ((x / 2.0).round() as u32 * 2).max(2) };
    match (w, h, pics) {
        (Some(w), Some(h), _) => Some((w, h)),
        (Some(w), None, Some((pw, ph))) => {
            Some((w, even(f64::from(w) * f64::from(ph) / f64::from(pw))))
        }
        (None, Some(h), Some((pw, ph))) => {
            Some((even(f64::from(h) * f64::from(pw) / f64::from(ph)), h))
        }
        (None, None, p) => p,
        _ => None,
    }
}

pub(crate) fn allowed_hint(c: Container) -> &'static str {
    match c {
        Container::Mp4 => "mp4 takes h264, hevc, av1 and vp9 codecs.",
        Container::Mkv => "mkv takes every video codec and copy.",
        Container::Webm => "webm takes vp9 and av1.",
        Container::Mov => "mov takes h264, hevc and copy.",
        Container::Gif => "A .gif file takes the gif codec.",
        Container::Png => "A .png pattern takes png_sequence.",
    }
}

fn check_fps(name: &str, f: f64) -> Result<(), VideoError> {
    if !f.is_finite() || !(1.0..=240.0).contains(&f) {
        return Err(VideoError::new(
            "invalid_input",
            format!("{name} must be from 1 to 240, not {f}."),
        ));
    }
    Ok(())
}

pub(crate) fn check_audio(i: usize, a: &AudioInput, duration: f64) -> Result<(), VideoError> {
    let bad = |m: String| VideoError::new("invalid_input", format!("Audio {}: {m}", i + 1));
    if !a.path.is_file() {
        return Err(VideoError::new(
            "file_not_found",
            format!("Audio {}: {} is not a file.", i + 1, a.path.display()),
        ));
    }
    if !(a.offset.is_finite() && a.offset >= 0.0) || a.offset >= duration {
        return Err(bad(format!(
            "the start offset {} must be from 0 to the length of the film ({}).",
            num(a.offset, 3),
            num(duration, 3)
        )));
    }
    if !(a.volume.is_finite() && (0.0..=10.0).contains(&a.volume)) {
        return Err(bad(format!(
            "the volume {} must be from 0 to 10.",
            num(a.volume, 3)
        )));
    }
    for (n, v) in [("fade_in", a.fade_in), ("fade_out", a.fade_out)] {
        if !(v.is_finite() && v >= 0.0) {
            return Err(bad(format!("{n} cannot be negative.")));
        }
    }
    if a.fade_in + a.fade_out > duration - a.offset + 1e-9 {
        return Err(bad(format!(
            "the fades ({} s and {} s) do not fit in the {} s the sound plays.",
            num(a.fade_in, 3),
            num(a.fade_out, 3),
            num(duration - a.offset, 3)
        )));
    }
    Ok(())
}

// ------------------------------------------------------------------ frames

struct Found {
    count: u32,
    /// The size of the first picture, when it is a PNG.
    size: Option<(u32, u32)>,
}

/// A `%0Nd` pattern split into what comes before, the digits and what comes after.
pub fn split_pattern(p: &str) -> Result<(String, usize, String), VideoError> {
    let bad = || {
        VideoError::new(
            "invalid_input",
            format!("The pattern `{p}` needs a number such as %04d in it."),
        )
    };
    let at = p.find("%0").ok_or_else(bad)?;
    let rest = &p[at + 2..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || !rest[digits.len()..].starts_with('d') {
        return Err(bad());
    }
    let width: usize = digits.parse().map_err(|_| bad())?;
    if width == 0 || width > 9 || p[at + 2 + digits.len() + 1..].contains('%') {
        return Err(bad());
    }
    Ok((
        p[..at].to_owned(),
        width,
        p[at + 2 + digits.len() + 1..].to_owned(),
    ))
}

fn numbered(pattern: &str, n: u32) -> Result<String, VideoError> {
    let (pre, w, post) = split_pattern(pattern)?;
    Ok(format!("{pre}{n:0w$}{post}"))
}

/// The file the first number of an output pattern names.
fn sequence_first(out: &Path) -> Result<PathBuf, VideoError> {
    let name = out.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let first = numbered(name, 1)?;
    Ok(out.with_file_name(first))
}

fn check_frames(o: &Options) -> Result<Found, VideoError> {
    if !o.frames_dir.is_dir() {
        return Err(VideoError::new(
            "file_not_found",
            format!("The folder {} does not exist.", o.frames_dir.display()),
        ));
    }
    let (pre, width, post) = split_pattern(&o.pattern)?;
    let mut have = BTreeSet::new();
    let entries = std::fs::read_dir(&o.frames_dir).map_err(|e| {
        VideoError::new(
            "file_error",
            format!("Could not read {}: {e}", o.frames_dir.display()),
        )
    })?;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(mid) = name
            .strip_prefix(pre.as_str())
            .and_then(|r| r.strip_suffix(post.as_str()))
            && mid.len() == width
            && mid.chars().all(|c| c.is_ascii_digit())
            && let Ok(n) = mid.parse::<u32>()
        {
            have.insert(n);
        }
    }
    let start = o.start_number;
    let missing = |n: u32, extra: &str| {
        VideoError::new(
            "missing_frames",
            format!(
                "Frame {n} is missing: {} is not in {}.{extra}",
                numbered(&o.pattern, n).unwrap_or_default(),
                o.frames_dir.display()
            ),
        )
        .with_hint("The pictures must be numbered one after the other without a gap.")
    };
    let count = match o.frame_count {
        Some(0) => {
            return Err(VideoError::new(
                "invalid_input",
                "frame_count must be at least 1.",
            ));
        }
        Some(n) => {
            for k in start..start.saturating_add(n) {
                if !have.contains(&k) {
                    return Err(missing(k, ""));
                }
            }
            n
        }
        None => {
            let mut k = start;
            while have.contains(&k) {
                k += 1;
            }
            let run = k - start;
            if run == 0 {
                return Err(missing(start, ""));
            }
            if let Some(after) = have.range(k..).next() {
                return Err(missing(
                    k,
                    &format!(" (Frame {after} and later ones come after the gap.)"),
                ));
            }
            run
        }
    };
    let first = o.frames_dir.join(numbered(&o.pattern, start)?);
    Ok(Found {
        count,
        size: png_size(&first),
    })
}

/// The width and height from the header of a PNG file.
pub fn png_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut b = [0u8; 24];
    f.read_exact(&mut b).ok()?;
    if b[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] || &b[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
    let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
    Some((w, h))
}

// ------------------------------------------------------------------ arguments

/// A number with at most `decimals` decimals and no zeros at the end.
pub fn num(x: f64, decimals: usize) -> String {
    let s = format!("{x:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

fn quote(a: &str) -> String {
    let plain = !a.is_empty()
        && a.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=%+,@".contains(c));
    if plain {
        a.to_owned()
    } else {
        format!("'{}'", a.replace('\'', "'\\''"))
    }
}

fn s(x: &str) -> String {
    x.to_owned()
}

#[allow(clippy::too_many_arguments)]
fn build_args(
    o: &Options,
    codec: Codec,
    container: Container,
    found: &Found,
    duration: f64,
    width: Option<u32>,
    height: Option<u32>,
    overlay: Option<&OverlayGraph>,
) -> Vec<String> {
    let mut a: Vec<String> = [
        "-progress",
        "pipe:1",
        "-nostats",
        "-hide_banner",
        "-loglevel",
        "error",
    ]
    .iter()
    .map(|x| s(x))
    .collect();
    a.push(s(if o.overwrite { "-y" } else { "-n" }));
    if codec == Codec::Av1Vaapi {
        a.extend([s("-vaapi_device"), s(VAAPI_DEVICE)]);
    }
    // the pictures
    a.extend([s("-framerate"), num(o.fps, 3)]);
    a.extend([s("-start_number"), o.start_number.to_string()]);
    if o.frame_count.is_some() {
        // cut the length a little short (floor, 6 decimals) so a partial picture is not added
        let t = (found.count as f64 / o.fps * 1e6).floor() / 1e6;
        a.extend([s("-t"), num(t, 6)]);
    }
    a.extend([s("-i"), o.frames_dir.join(&o.pattern).display().to_string()]);
    // the sound
    for au in &o.audio {
        a.extend([s("-i"), au.path.display().to_string()]);
    }
    if let Some(og) = overlay {
        for img in &og.images {
            a.extend([s("-i"), img.display().to_string()]);
        }
        let mut graph = video_graph(o, codec, width, height, og);
        if !o.audio.is_empty() {
            graph.push(';');
            graph.push_str(&audio_filter(&o.audio, duration));
        }
        a.extend([s("-filter_complex"), graph, s("-map"), s("[vout]")]);
        if !o.audio.is_empty() {
            a.extend([s("-map"), s("[aout]")]);
        }
    } else if !o.audio.is_empty() {
        a.extend([s("-filter_complex"), audio_filter(&o.audio, duration)]);
        a.extend([s("-map"), s("0:v"), s("-map"), s("[aout]")]);
    }
    // the picture
    a.extend([s("-c:v"), s(codec.encoder())]);
    a.extend(quality_args(
        codec,
        o.crf,
        o.bitrate_kbps,
        o.preset.as_deref(),
    ));
    if (codec.needs_even_size() && codec != Codec::Av1Vaapi) || codec == Codec::Vp9 {
        a.extend([s("-pix_fmt"), s("yuv420p")]);
    }
    if overlay.is_none()
        && let Some(vf) = video_filter(o, codec, width, height)
    {
        a.extend([s("-vf"), vf]);
    }
    if codec.is_hevc() && matches!(container, Container::Mp4 | Container::Mov) {
        a.extend([s("-tag:v"), s("hvc1")]);
    }
    if codec == Codec::Gif {
        a.extend([s("-loop"), s("0")]);
    }
    if !o.audio.is_empty() {
        if container == Container::Webm {
            a.extend([s("-c:a"), s("libopus"), s("-b:a"), s("128k")]);
        } else {
            a.extend([s("-c:a"), s("aac"), s("-b:a"), s("192k")]);
        }
    }
    if matches!(container, Container::Mp4 | Container::Mov) {
        a.extend([s("-movflags"), s("+faststart")]);
    }
    a.push(o.output.display().to_string());
    a
}

pub(crate) fn quality_args(
    codec: Codec,
    crf: Option<u32>,
    bitrate_kbps: Option<u32>,
    preset: Option<&str>,
) -> Vec<String> {
    let mut a = Vec::new();
    if codec.crf_range().is_none() {
        return a;
    }
    let preset = preset.map(s).or_else(|| codec.default_preset().map(s));
    let crf = crf.unwrap_or_else(|| codec.default_crf());
    let rate = bitrate_kbps.map(|b| format!("{b}k"));
    match codec {
        Codec::Vp9 => {
            a.extend([s("-deadline"), s("good")]);
            a.extend([s("-cpu-used"), preset.unwrap_or_default()]);
            match rate {
                Some(r) => a.extend([s("-b:v"), r]),
                None => a.extend([s("-b:v"), s("0"), s("-crf"), crf.to_string()]),
            }
        }
        Codec::Av1Aom => {
            a.extend([s("-cpu-used"), preset.unwrap_or_default()]);
            match rate {
                Some(r) => a.extend([s("-b:v"), r]),
                None => a.extend([s("-b:v"), s("0"), s("-crf"), crf.to_string()]),
            }
        }
        Codec::Av1Vaapi => match rate {
            Some(r) => a.extend([s("-b:v"), r]),
            None => a.extend([s("-qp"), crf.to_string()]),
        },
        c if c.is_nvenc() => {
            a.extend([s("-preset"), preset.unwrap_or_default(), s("-rc"), s("vbr")]);
            match rate {
                Some(r) => a.extend([s("-b:v"), r]),
                None => a.extend([s("-cq"), crf.to_string(), s("-b:v"), s("0")]),
            }
        }
        _ => {
            a.extend([s("-preset"), preset.unwrap_or_default()]);
            match rate {
                Some(r) => a.extend([s("-b:v"), r]),
                None => a.extend([s("-crf"), crf.to_string()]),
            }
        }
    }
    a
}

const GIF_PALETTE: &str =
    "split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=5";

/// The picture filters before the overlays (frame rate, size, colour) and the one after them
/// (the hardware upload or the palette of a gif).
fn video_steps(
    o: &Options,
    codec: Codec,
    w: Option<u32>,
    h: Option<u32>,
) -> (Vec<String>, Option<&'static str>) {
    let mut f: Vec<String> = Vec::new();
    if let Some(r) = o.output_fps
        && r != o.fps
    {
        f.push(format!("fps={}", num(r, 3)));
    }
    match (w, h) {
        (Some(w), Some(h)) if o.pad => {
            f.push(format!(
                "scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos"
            ));
            f.push(format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"));
        }
        (Some(w), Some(h)) => f.push(format!("scale={w}:{h}:flags=lanczos")),
        (Some(w), None) => f.push(format!("scale={w}:-2:flags=lanczos")),
        (None, Some(h)) => f.push(format!("scale=-2:{h}:flags=lanczos")),
        (None, None) => {}
    }
    if let Some(c) = o.color.and_then(|c| c.filter()) {
        f.push(c);
    }
    let post = match codec {
        Codec::Av1Vaapi => Some("format=nv12,hwupload"),
        Codec::Gif => Some(GIF_PALETTE),
        _ => None,
    };
    (f, post)
}

fn video_filter(o: &Options, codec: Codec, w: Option<u32>, h: Option<u32>) -> Option<String> {
    if codec == Codec::Copy {
        return None;
    }
    let (mut f, post) = video_steps(o, codec, w, h);
    f.extend(post.map(s));
    if f.is_empty() {
        None
    } else {
        Some(f.join(","))
    }
}

/// The picture graph with overlays: `[0:v]` through the steps and the overlays to `[vout]`.
fn video_graph(
    o: &Options,
    codec: Codec,
    w: Option<u32>,
    h: Option<u32>,
    og: &OverlayGraph,
) -> String {
    let (pre, post) = video_steps(o, codec, w, h);
    let pre = if pre.is_empty() {
        s("null")
    } else {
        pre.join(",")
    };
    let mut parts = vec![format!("[0:v]{pre}[pre]")];
    parts.extend(og.parts.iter().cloned());
    parts.push(format!("[ov]{}[vout]", post.unwrap_or("null")));
    parts.join(";")
}

/// The sound graph: each file delayed, loudness set and faded on the timeline of the film,
/// then mixed, padded and cut to exactly the length of the film. The result is `[aout]`.
pub fn audio_filter(audio: &[AudioInput], duration: f64) -> String {
    let mut parts = Vec::new();
    for (i, a) in audio.iter().enumerate() {
        let chain = audio_chain(a, duration);
        parts.push(format!("[{}:a]{}[a{}]", i + 1, chain.join(","), i + 1));
    }
    let tail = format!("apad=whole_dur={d},atrim=end={d}", d = num(duration, 3));
    if audio.len() == 1 {
        parts.push(format!("[a1]{tail}[aout]"));
    } else {
        let labels: String = (1..=audio.len()).map(|i| format!("[a{i}]")).collect();
        parts.push(format!(
            "{labels}amix=inputs={}:duration=longest:normalize=0,{tail}[aout]",
            audio.len()
        ));
    }
    parts.join(";")
}

/// The filters of one sound file on the timeline of a film `duration` seconds long: delay,
/// loudness and fades (`anull` when nothing is changed).
pub(crate) fn audio_chain(a: &AudioInput, duration: f64) -> Vec<String> {
    let mut chain: Vec<String> = Vec::new();
    let ms = (a.offset * 1000.0).round() as u64;
    if ms > 0 {
        chain.push(format!("adelay={ms}:all=1"));
    }
    if (a.volume - 1.0).abs() > 1e-9 {
        chain.push(format!("volume={}", num(a.volume, 3)));
    }
    if a.fade_in > 0.0 {
        chain.push(format!(
            "afade=t=in:st={}:d={}",
            num(a.offset, 3),
            num(a.fade_in, 3)
        ));
    }
    if a.fade_out > 0.0 {
        chain.push(format!(
            "afade=t=out:st={}:d={}",
            num(duration - a.fade_out, 3),
            num(a.fade_out, 3)
        ));
    }
    if chain.is_empty() {
        chain.push(s("anull"));
    }
    chain
}
