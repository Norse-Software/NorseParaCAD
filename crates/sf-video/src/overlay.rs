//! Overlays and colour correction (F15.3): a logo picture, a text band, subtitle lines and a
//! watermark drawn on the film, and brightness, contrast and saturation, all as pieces of an
//! ffmpeg filter graph. Pure: the pieces are built from the options and checked here; nothing
//! runs.
//!
//! Text goes through `drawtext`, which needs a font file: `font_file` when given, else the
//! first of [`font_candidates`] that exists (see [`default_font`]).

use crate::VideoError;
use crate::plan::num;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------ colour correction

fn one_f() -> f64 {
    1.0
}

/// Brightness, contrast and saturation (the `eq` filter of ffmpeg).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorCorrection {
    /// Added to the lightness: -1 (black) to 1 (white); 0 changes nothing.
    #[serde(default)]
    pub brightness: f64,
    /// Spread of light and dark around the middle: 0 (flat grey) to 3; 1 changes nothing.
    #[serde(default = "one_f")]
    pub contrast: f64,
    /// Strength of the colours: 0 (grey) to 3; 1 changes nothing.
    #[serde(default = "one_f")]
    pub saturation: f64,
}

impl Default for ColorCorrection {
    fn default() -> Self {
        ColorCorrection {
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

impl ColorCorrection {
    /// Whether it changes nothing.
    pub fn is_neutral(&self) -> bool {
        self.brightness.abs() < 1e-9
            && (self.contrast - 1.0).abs() < 1e-9
            && (self.saturation - 1.0).abs() < 1e-9
    }

    pub fn check(&self, what: &str) -> Result<(), VideoError> {
        for (name, v, lo, hi) in [
            ("brightness", self.brightness, -1.0, 1.0),
            ("contrast", self.contrast, 0.0, 3.0),
            ("saturation", self.saturation, 0.0, 3.0),
        ] {
            if !(v.is_finite() && (lo..=hi).contains(&v)) {
                return Err(VideoError::new(
                    "invalid_input",
                    format!(
                        "{what}: the {name} {} must be from {lo} to {hi}.",
                        num(v, 3)
                    ),
                ));
            }
        }
        Ok(())
    }

    /// The `eq` filter, or `None` when it changes nothing.
    pub fn filter(&self) -> Option<String> {
        if self.is_neutral() {
            return None;
        }
        Some(format!(
            "eq=brightness={}:contrast={}:saturation={}",
            num(self.brightness, 4),
            num(self.contrast, 4),
            num(self.saturation, 4)
        ))
    }
}

// ------------------------------------------------------------------ overlays

/// Where on the picture a logo, a watermark or a picture of an upper track sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
}

impl Anchor {
    /// The `x` and `y` of the `overlay` filter (`W`, `H` the film, `w`, `h` the picture laid
    /// on it), `margin` pixels from the edges.
    pub fn overlay_xy(self, margin: u32) -> (String, String) {
        let m = margin;
        match self {
            Anchor::TopLeft => (format!("{m}"), format!("{m}")),
            Anchor::TopRight => (format!("W-w-{m}"), format!("{m}")),
            Anchor::BottomLeft => (format!("{m}"), format!("H-h-{m}")),
            Anchor::BottomRight => (format!("W-w-{m}"), format!("H-h-{m}")),
            Anchor::Center => ("(W-w)/2".to_owned(), "(H-h)/2".to_owned()),
        }
    }

    /// The same for `drawtext` (`w`, `h` the film, `text_w`, `text_h` the text).
    fn text_xy(self, margin: u32) -> (String, String) {
        let m = margin;
        match self {
            Anchor::TopLeft => (format!("{m}"), format!("{m}")),
            Anchor::TopRight => (format!("w-text_w-{m}"), format!("{m}")),
            Anchor::BottomLeft => (format!("{m}"), format!("h-text_h-{m}")),
            Anchor::BottomRight => (format!("w-text_w-{m}"), format!("h-text_h-{m}")),
            Anchor::Center => ("(w-text_w)/2".to_owned(), "(h-text_h)/2".to_owned()),
        }
    }
}

/// Top or bottom, for a text band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum BandPosition {
    Top,
    #[default]
    Bottom,
}

/// One subtitle line: the text and when it shows, in seconds of the film.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubtitleLine {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

fn d_margin() -> u32 {
    16
}
fn d_logo_scale() -> f64 {
    0.15
}
fn d_band_height() -> f64 {
    0.12
}
fn d_band_opacity() -> f64 {
    0.6
}
fn d_black() -> String {
    "#000000".to_owned()
}
fn d_white() -> String {
    "#ffffff".to_owned()
}
fn d_box_opacity() -> f64 {
    0.5
}
fn d_sub_margin() -> f64 {
    0.06
}
fn d_wm_opacity() -> f64 {
    0.3
}
fn d_wm_scale() -> f64 {
    0.2
}
fn d_wm_anchor() -> Anchor {
    Anchor::BottomRight
}

/// A picture (PNG, JPEG ...) on top of the film.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Logo {
    pub path: PathBuf,
    #[serde(default)]
    pub anchor: Anchor,
    /// Pixels from the edges.
    #[serde(default = "d_margin")]
    pub margin: u32,
    /// Width of the logo as a part of the film's width (0.01 to 1; 0.15 when left out).
    #[serde(default = "d_logo_scale")]
    pub scale: f64,
    /// 0 (unseen) to 1 (solid).
    #[serde(default = "one_f")]
    pub opacity: f64,
    /// Seconds of the film when it appears (from the start when left out).
    pub start: Option<f64>,
    /// Seconds of the film when it goes (to the end when left out).
    pub end: Option<f64>,
}

/// A band of colour across the film with a line of text in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextBand {
    pub text: String,
    #[serde(default)]
    pub position: BandPosition,
    /// Height of the band as a part of the film's height (0.02 to 0.5; 0.12 when left out).
    #[serde(default = "d_band_height")]
    pub height: f64,
    /// `#rrggbb`.
    #[serde(default = "d_black")]
    pub band_color: String,
    #[serde(default = "d_band_opacity")]
    pub band_opacity: f64,
    /// `#rrggbb`.
    #[serde(default = "d_white")]
    pub text_color: String,
    /// Text height in pixels (a little over half the band when left out).
    pub font_size: Option<u32>,
    pub font_file: Option<PathBuf>,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// Lines of text near the bottom, each with its own start and end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Subtitles {
    #[serde(default)]
    pub lines: Vec<SubtitleLine>,
    /// An `.srt` file whose lines are added to `lines`.
    pub srt: Option<PathBuf>,
    /// Text height in pixels (a 16th of the film's height when left out).
    pub font_size: Option<u32>,
    #[serde(default = "d_white")]
    pub text_color: String,
    /// Darkness of the box behind the text, 0 (no box) to 1.
    #[serde(default = "d_box_opacity")]
    pub box_opacity: f64,
    /// Space under the text as a part of the film's height (0 to 0.4; 0.06 when left out).
    #[serde(default = "d_sub_margin")]
    pub bottom_margin: f64,
    pub font_file: Option<PathBuf>,
}

/// A faint mark over the whole film: a picture (`path`) or a word (`text`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Watermark {
    pub text: Option<String>,
    pub path: Option<PathBuf>,
    #[serde(default = "d_wm_anchor")]
    pub anchor: Anchor,
    #[serde(default = "d_margin")]
    pub margin: u32,
    /// 0.3 when left out.
    #[serde(default = "d_wm_opacity")]
    pub opacity: f64,
    /// For a picture: its width as a part of the film's width (0.2 when left out).
    #[serde(default = "d_wm_scale")]
    pub scale: f64,
    /// For a word: its height in pixels (a 12th of the film's height when left out).
    pub font_size: Option<u32>,
    #[serde(default = "d_white")]
    pub text_color: String,
    pub font_file: Option<PathBuf>,
}

/// Something drawn on the film, after the clips are joined and the colour corrected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Overlay {
    Logo(Logo),
    TextBand(TextBand),
    Subtitles(Subtitles),
    Watermark(Watermark),
}

impl Overlay {
    /// The picture file it reads, when it reads one (each becomes an input of ffmpeg).
    pub fn image(&self) -> Option<&Path> {
        match self {
            Overlay::Logo(l) => Some(&l.path),
            Overlay::Watermark(w) => w.path.as_deref(),
            _ => None,
        }
    }

    fn font_file(&self) -> Option<&Path> {
        match self {
            Overlay::Logo(_) => None,
            Overlay::TextBand(t) => t.font_file.as_deref(),
            Overlay::Subtitles(s) => s.font_file.as_deref(),
            Overlay::Watermark(w) => w.font_file.as_deref(),
        }
    }

    fn needs_font(&self) -> bool {
        match self {
            Overlay::Logo(_) => false,
            Overlay::Watermark(w) => w.text.is_some(),
            _ => true,
        }
    }

    /// The paths in it, for a caller that resolves them (against a project folder).
    pub fn paths_mut(&mut self) -> Vec<&mut PathBuf> {
        let mut v = Vec::new();
        match self {
            Overlay::Logo(l) => v.push(&mut l.path),
            Overlay::TextBand(t) => v.extend(t.font_file.as_mut()),
            Overlay::Subtitles(s) => {
                v.extend(s.srt.as_mut());
                v.extend(s.font_file.as_mut());
            }
            Overlay::Watermark(w) => {
                v.extend(w.path.as_mut());
                v.extend(w.font_file.as_mut());
            }
        }
        v
    }
}

// ------------------------------------------------------------------ escaping

/// A value for a filter option, quoted twice: once for the option parser (inside `'...'`)
/// and once for the graph parser (a backslash before `\ ' [ ] , ;`). Any text survives.
pub fn quote_value(v: &str) -> String {
    let inner = format!("'{}'", v.replace('\'', "'\\''"));
    let mut out = String::with_capacity(inner.len() + 8);
    for c in inner.chars() {
        if "\\'[],;".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `#rrggbb` to `0xrrggbb@a` as ffmpeg reads a colour.
pub fn ff_color(c: &str, opacity: f64, what: &str) -> Result<String, VideoError> {
    let hex = c.strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.chars().all(|x| x.is_ascii_hexdigit()) {
        return Err(VideoError::new(
            "invalid_input",
            format!("{what}: the colour `{c}` is not of the form #rrggbb."),
        ));
    }
    Ok(format!("0x{}@{}", hex.to_lowercase(), num(opacity, 3)))
}

fn enable(start: Option<f64>, end: Option<f64>) -> Option<String> {
    match (start, end) {
        (None, None) => None,
        (s, e) => Some(quote_value(&format!(
            "between(t,{},{})",
            num(s.unwrap_or(0.0), 3),
            e.map_or_else(|| "1e9".to_owned(), |e| num(e, 3))
        ))),
    }
}

fn with_enable(f: String, start: Option<f64>, end: Option<f64>) -> String {
    match enable(start, end) {
        Some(e) => format!("{f}:enable={e}"),
        None => f,
    }
}

// ------------------------------------------------------------------ fonts

/// Font files looked for when no `font_file` is given, in this order.
pub fn font_candidates() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if let Some(p) = sf_core::names::env_var("VIDEO_FONT")
        && !p.trim().is_empty()
    {
        v.push(PathBuf::from(p.trim()));
    }
    for p in [
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/TTF/LiberationSans-Regular.ttf",
        "/usr/share/fonts/gnu-free/FreeSans.otf",
    ] {
        v.push(PathBuf::from(p));
    }
    v
}

/// The first font file of [`font_candidates`] that is there.
pub fn default_font() -> Option<PathBuf> {
    font_candidates().into_iter().find(|p| p.is_file())
}

fn pick_font(given: Option<&Path>, what: &str) -> Result<PathBuf, VideoError> {
    match given {
        Some(p) if p.is_file() => Ok(p.to_owned()),
        Some(p) => Err(VideoError::new(
            "file_not_found",
            format!("{what}: the font file {} is not there.", p.display()),
        )),
        None => default_font().ok_or_else(|| {
            VideoError::new(
                "font_missing",
                format!("{what}: no font file was found for the text."),
            )
            .with_hint("Give `font_file`, or set NORSE_PARACAD_VIDEO_FONT to a .ttf file.")
        }),
    }
}

// ------------------------------------------------------------------ subtitles from .srt

/// The lines of an `.srt` file (`00:00:01,000 --> 00:00:02,500` and the text under it).
pub fn parse_srt(text: &str) -> Result<Vec<SubtitleLine>, VideoError> {
    let bad = |m: String| VideoError::new("invalid_input", format!("The .srt file: {m}"));
    let time = |s: &str| -> Option<f64> {
        let s = s.trim().replace(',', ".");
        let mut it = s.split(':');
        let (h, m, sec) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() {
            return None;
        }
        let h: f64 = h.parse().ok()?;
        let m: f64 = m.parse().ok()?;
        let sec: f64 = sec.parse().ok()?;
        Some(h * 3600.0 + m * 60.0 + sec)
    };
    let mut out = Vec::new();
    let text = text.replace("\r\n", "\n");
    for (i, block) in text
        .trim_start_matches('\u{feff}')
        .split("\n\n")
        .enumerate()
    {
        let lines: Vec<&str> = block.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let at = lines
            .iter()
            .position(|l| l.contains("-->"))
            .ok_or_else(|| bad(format!("block {} has no `-->` time line.", i + 1)))?;
        let (a, b) = lines[at].split_once("-->").unwrap_or(("", ""));
        let start = time(a).ok_or_else(|| bad(format!("block {}: `{}`.", i + 1, a.trim())))?;
        let end = time(b.split_whitespace().next().unwrap_or(""))
            .ok_or_else(|| bad(format!("block {}: `{}`.", i + 1, b.trim())))?;
        out.push(SubtitleLine {
            start,
            end,
            text: lines[at + 1..].join("\n"),
        });
    }
    Ok(out)
}

// ------------------------------------------------------------------ the graph

/// What the overlays add to a graph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OverlayGraph {
    /// Graph pieces, `;`-joined by the caller.
    pub parts: Vec<String>,
    /// The picture files to add as inputs, in this order, from input number `first_input`.
    pub images: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

fn check_unit(what: &str, name: &str, v: f64, lo: f64, hi: f64) -> Result<(), VideoError> {
    if !(v.is_finite() && (lo..=hi).contains(&v)) {
        return Err(VideoError::new(
            "invalid_input",
            format!(
                "{what}: the {name} {} must be from {lo} to {hi}.",
                num(v, 3)
            ),
        ));
    }
    Ok(())
}

fn check_times(
    what: &str,
    start: Option<f64>,
    end: Option<f64>,
    duration: f64,
) -> Result<(), VideoError> {
    let s = start.unwrap_or(0.0);
    let e = end.unwrap_or(duration);
    if !(s.is_finite() && e.is_finite() && s >= 0.0 && e > s && s < duration) {
        return Err(VideoError::new(
            "invalid_input",
            format!(
                "{what}: the time {} to {} s must lie in the film (0 to {} s) and end after it starts.",
                num(s, 3),
                num(e, 3),
                num(duration, 3)
            ),
        ));
    }
    Ok(())
}

/// The graph that draws `overlays` on `[input]` and names the result `[output]`. The film is
/// `w` x `h` pixels and `duration` seconds; picture files become ffmpeg inputs numbered from
/// `first_input`. Errors name the overlay (`Overlay 2 (logo): ...`).
pub fn overlay_graph(
    overlays: &[Overlay],
    input: &str,
    output: &str,
    first_input: usize,
    size: (u32, u32),
    duration: f64,
) -> Result<OverlayGraph, VideoError> {
    let (fw, fh) = size;
    let mut g = OverlayGraph::default();
    let mut cur = input.to_owned();
    // the font is found once for all text
    let mut font: Option<String> = None;
    let n = overlays.len();
    for (i, o) in overlays.iter().enumerate() {
        let kind = match o {
            Overlay::Logo(_) => "logo",
            Overlay::TextBand(_) => "text band",
            Overlay::Subtitles(_) => "subtitles",
            Overlay::Watermark(_) => "watermark",
        };
        let what = format!("Overlay {} ({kind})", i + 1);
        let next = if i + 1 == n {
            output.to_owned()
        } else {
            format!("ov{}", i + 1)
        };
        let font_arg = if o.needs_font() {
            let f = match (o.font_file(), &font) {
                (None, Some(f)) => f.clone(),
                (given, _) => {
                    let p = quote_value(&pick_font(given, &what)?.display().to_string());
                    if given.is_none() {
                        font = Some(p.clone());
                    }
                    p
                }
            };
            format!("fontfile={f}:expansion=none:")
        } else {
            String::new()
        };
        match o {
            Overlay::Logo(l) => {
                picture(
                    &mut g,
                    &what,
                    &l.path,
                    (l.scale, l.opacity, l.anchor, l.margin),
                    (l.start, l.end),
                    (&cur, &next, first_input, fw),
                    duration,
                )?;
            }
            Overlay::Watermark(w) => match (&w.text, &w.path) {
                (Some(_), Some(_)) | (None, None) => {
                    return Err(VideoError::new(
                        "invalid_input",
                        format!("{what}: give either `text` or `path`."),
                    ));
                }
                (None, Some(p)) => picture(
                    &mut g,
                    &what,
                    p,
                    (w.scale, w.opacity, w.anchor, w.margin),
                    (None, None),
                    (&cur, &next, first_input, fw),
                    duration,
                )?,
                (Some(t), None) => {
                    check_unit(&what, "opacity", w.opacity, 0.0, 1.0)?;
                    let size = w.font_size.unwrap_or((fh / 12).max(8));
                    let (x, y) = w.anchor.text_xy(w.margin);
                    g.parts.push(format!(
                        "[{cur}]drawtext={font_arg}text={}:fontsize={size}:fontcolor={}:x={x}:y={y}[{next}]",
                        quote_value(t),
                        ff_color(&w.text_color, w.opacity, &what)?
                    ));
                }
            },
            Overlay::TextBand(t) => {
                check_unit(&what, "height", t.height, 0.02, 0.5)?;
                check_unit(&what, "band_opacity", t.band_opacity, 0.0, 1.0)?;
                check_times(&what, t.start, t.end, duration)?;
                let bh = ((f64::from(fh) * t.height).round() as u32).max(2);
                let by = match t.position {
                    BandPosition::Top => 0,
                    BandPosition::Bottom => fh.saturating_sub(bh),
                };
                let size = t.font_size.unwrap_or(((bh * 11) / 20).max(6));
                let bx = with_enable(
                    format!(
                        "drawbox=x=0:y={by}:w={fw}:h={bh}:color={}:t=fill",
                        ff_color(&t.band_color, t.band_opacity, &what)?
                    ),
                    t.start,
                    t.end,
                );
                let tx = with_enable(
                    format!(
                        "drawtext={font_arg}text={}:fontsize={size}:fontcolor={}:x=(w-text_w)/2:y={by}+({bh}-text_h)/2",
                        quote_value(&t.text),
                        ff_color(&t.text_color, 1.0, &what)?
                    ),
                    t.start,
                    t.end,
                );
                g.parts.push(format!("[{cur}]{bx},{tx}[{next}]"));
            }
            Overlay::Subtitles(s) => {
                check_unit(&what, "box_opacity", s.box_opacity, 0.0, 1.0)?;
                check_unit(&what, "bottom_margin", s.bottom_margin, 0.0, 0.4)?;
                let mut lines = s.lines.clone();
                if let Some(p) = &s.srt {
                    let text = std::fs::read_to_string(p).map_err(|e| {
                        VideoError::new(
                            "file_not_found",
                            format!("{what}: could not read {}: {e}", p.display()),
                        )
                    })?;
                    lines.extend(parse_srt(&text)?);
                }
                if lines.is_empty() {
                    return Err(VideoError::new(
                        "invalid_input",
                        format!("{what}: there are no lines."),
                    ));
                }
                let size = s.font_size.unwrap_or((fh / 16).max(8));
                let color = ff_color(&s.text_color, 1.0, &what)?;
                let boxed = if s.box_opacity > 0.0 {
                    format!(
                        ":box=1:boxcolor=0x000000@{}:boxborderw={}",
                        num(s.box_opacity, 3),
                        (size / 4).max(2)
                    )
                } else {
                    String::new()
                };
                let bottom = (f64::from(fh) * s.bottom_margin).round() as u32;
                let mut chain = Vec::new();
                for (k, l) in lines.iter().enumerate() {
                    let lw = format!("{what}, line {}", k + 1);
                    check_times(&lw, Some(l.start), Some(l.end), duration)?;
                    if l.end > duration + 1e-9 {
                        g.warnings.push(format!(
                            "{lw} ends at {} s, after the film ({} s).",
                            num(l.end, 3),
                            num(duration, 3)
                        ));
                    }
                    chain.push(with_enable(
                        format!(
                            "drawtext={font_arg}text={}:fontsize={size}:fontcolor={color}{boxed}:x=(w-text_w)/2:y=h-text_h-{bottom}",
                            quote_value(&l.text)
                        ),
                        Some(l.start),
                        Some(l.end),
                    ));
                }
                g.parts.push(format!("[{cur}]{}[{next}]", chain.join(",")));
            }
        }
        cur = next;
    }
    if n == 0 {
        g.parts.push(format!("[{input}]null[{output}]"));
    }
    Ok(g)
}

/// A picture laid on the film: scaled to a part of the film's width, made see-through and
/// placed at an anchor.
fn picture(
    g: &mut OverlayGraph,
    what: &str,
    path: &Path,
    (scale, opacity, anchor, margin): (f64, f64, Anchor, u32),
    (start, end): (Option<f64>, Option<f64>),
    (cur, next, first_input, fw): (&str, &str, usize, u32),
    duration: f64,
) -> Result<(), VideoError> {
    if !path.is_file() {
        return Err(VideoError::new(
            "file_not_found",
            format!("{what}: {} is not a file.", path.display()),
        ));
    }
    check_unit(what, "scale", scale, 0.01, 1.0)?;
    check_unit(what, "opacity", opacity, 0.0, 1.0)?;
    check_times(what, start, end, duration)?;
    let input = first_input + g.images.len();
    g.images.push(path.to_owned());
    let pw = ((f64::from(fw) * scale).round() as u32).max(2);
    let label = format!("img{input}");
    let alpha = if (opacity - 1.0).abs() > 1e-9 {
        format!(",colorchannelmixer=aa={}", num(opacity, 3))
    } else {
        String::new()
    };
    g.parts.push(format!(
        "[{input}:v]scale={pw}:-2:flags=lanczos,format=rgba{alpha}[{label}]"
    ));
    let (x, y) = anchor.overlay_xy(margin);
    g.parts.push(format!(
        "[{cur}][{label}]{}[{next}]",
        with_enable(format!("overlay=x={x}:y={y}:format=auto"), start, end)
    ));
    Ok(())
}
