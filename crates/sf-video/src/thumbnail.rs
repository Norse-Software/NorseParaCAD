//! The automatic thumbnail (F15.3): one still picked from the render, scaled to a chosen size, a
//! title (and an optional second line) laid inside the safe margins, and a plate behind the text
//! when the picture alone does not give the text enough contrast. Written as PNG or JPG.
//!
//! Every step is a plain function so it can be checked by hand:
//!
//! * [`busyness`] and [`pick_frame`]: which picture of a folder is used when none is named (the
//!   one whose brightness varies most, the middle one, or the first).
//! * [`cover_crop`] and [`resample`]: the part of the picture that is kept, and the scaling
//!   (an area average when shrinking, bilinear when growing).
//! * [`layout_text`]: the size and place of the lines inside the safe area.
//! * [`relative_luminance`], [`contrast_ratio`] and [`choose_plate`]: the text colour and the
//!   least opaque plate that gives every pixel behind the text at least the asked contrast
//!   (the luminance and ratio of WCAG 2: (L1 + 0.05) / (L2 + 0.05)).
//! * [`compose`]: all of it on a picture in memory; [`make_thumbnail`] reads and writes files.

use crate::VideoError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use ttf_parser::{Face, OutlineBuilder};

/// The font of the thumbnail text (the bold sans-serif the drawings use).
const FONT: &[u8] = include_bytes!("../../sf-drawing/fonts/LiberationSans-Bold.ttf");

/// At most this many pictures of a folder are looked at to find the busiest one.
pub const PICK_CANDIDATES: u32 = 24;

/// The steps tried for the plate's opacity: 0, 0.05, 0.10 ... 1.
pub const PLATE_STEPS: u32 = 20;

/// A picture in memory: straight RGBA, 8 bits a channel, rows from the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Rgba {
    /// A picture of one colour.
    pub fn filled(width: u32, height: u32, rgb: [u8; 3]) -> Self {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            data.extend([rgb[0], rgb[1], rgb[2], 255]);
        }
        Rgba {
            width,
            height,
            data,
        }
    }

    /// The colour at (x, y).
    pub fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    pub fn set_rgb(&mut self, x: u32, y: u32, c: [u8; 3]) {
        let i = ((y * self.width + x) * 4) as usize;
        self.data[i..i + 3].copy_from_slice(&c);
        self.data[i + 3] = 255;
    }

    /// Read a PNG file's bytes. A see-through picture is laid on black.
    pub fn from_png(bytes: &[u8]) -> Result<Rgba, VideoError> {
        let p = tiny_skia::Pixmap::decode_png(bytes).map_err(|e| {
            VideoError::new("bad_picture", format!("The picture could not be read: {e}"))
        })?;
        // tiny-skia keeps colours multiplied by alpha, which is the picture laid on black
        let mut data = p.data().to_vec();
        for px in data.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Ok(Rgba {
            width: p.width(),
            height: p.height(),
            data,
        })
    }

    /// The picture as PNG bytes.
    pub fn to_png(&self) -> Result<Vec<u8>, VideoError> {
        let p = self.pixmap()?;
        p.encode_png()
            .map_err(|e| VideoError::new("write_failed", format!("PNG: {e}")))
    }

    /// The picture as JPG bytes at a quality of 1 to 100.
    pub fn to_jpg(&self, quality: u8) -> Result<Vec<u8>, VideoError> {
        let (w, h) = (
            u16::try_from(self.width).map_err(|_| too_big())?,
            u16::try_from(self.height).map_err(|_| too_big())?,
        );
        let rgb: Vec<u8> = self
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100))
            .encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb)
            .map_err(|e| VideoError::new("write_failed", format!("JPG: {e}")))?;
        Ok(out)
    }

    fn pixmap(&self) -> Result<tiny_skia::Pixmap, VideoError> {
        let size = tiny_skia::IntSize::from_wh(self.width, self.height).ok_or_else(too_big)?;
        tiny_skia::Pixmap::from_vec(self.data.clone(), size).ok_or_else(too_big)
    }
}

fn too_big() -> VideoError {
    VideoError::new(
        "invalid_size",
        "The picture size is not usable (0, or over 65535 for JPG).",
    )
}

// ------------------------------------------------------------------ options

/// Which picture of a folder is used when `frame` is not given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    /// The picture whose brightness varies most (see [`busyness`]); the earliest on a tie.
    #[default]
    Busiest,
    /// The middle picture: number start + (count - 1) / 2, rounded down.
    Middle,
    /// The first picture.
    First,
}

/// How the still fills the thumbnail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Fill the whole thumbnail; what sticks out of the shape is cut off evenly on both sides.
    #[default]
    Cover,
    /// Show the whole still; the rest is black.
    Contain,
}

/// Where the text block sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextPosition {
    /// The plate's lower edge on the lower safe margin.
    #[default]
    Bottom,
    /// The plate's upper edge on the upper safe margin.
    Top,
    /// The plate in the middle.
    Center,
}

/// The input of `video.thumbnail`. The still comes from exactly one of `frames_dir`, `image` and
/// `video`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThumbnailOptions {
    /// A folder of numbered pictures (as `anim.render` writes them).
    pub frames_dir: Option<PathBuf>,
    /// The file names in `frames_dir`, with the number as `%04d` (`frame_%04d.png`).
    #[serde(default = "d_pattern")]
    pub pattern: String,
    /// The number of the first picture in `frames_dir` (1).
    #[serde(default = "one")]
    pub start_number: u32,
    /// The picture number to use; when left out `pick` decides.
    pub frame: Option<u32>,
    /// How the picture is picked when `frame` is not given: busiest, middle or first.
    #[serde(default)]
    pub pick: Pick,
    /// A picture file to use (PNG is read here; other kinds through ffmpeg).
    pub image: Option<PathBuf>,
    /// A film to take the still from, at `time` seconds (through ffmpeg).
    pub video: Option<PathBuf>,
    /// Seconds into `video` (0).
    #[serde(default)]
    pub time: f64,
    /// The file to write, ending in .png, .jpg or .jpeg.
    pub output: PathBuf,
    /// Width in pixels (1280).
    #[serde(default = "d_width")]
    pub width: u32,
    /// Height in pixels (720).
    #[serde(default = "d_height")]
    pub height: u32,
    /// cover (fill and cut) or contain (whole still, black around).
    #[serde(default)]
    pub fit: Fit,
    /// The title. Empty gives a picture without text.
    #[serde(default)]
    pub title: String,
    /// A smaller second line under the title.
    #[serde(default)]
    pub subtitle: String,
    /// bottom, top or center.
    #[serde(default)]
    pub position: TextPosition,
    /// The safe margin on each side, as a share of the width (left, right) and height (top,
    /// bottom): 0 to 0.25 (0.05).
    #[serde(default = "d_margin")]
    pub safe_margin: f64,
    /// The height of a capital letter of the title as a share of the height: 0.02 to 0.3
    /// (0.1). Long titles are made smaller (or split in two lines) to fit.
    #[serde(default = "d_title_size")]
    pub title_size: f64,
    /// The least contrast between the text and every pixel behind it, 1 to 21 (4.5).
    #[serde(default = "d_contrast")]
    pub min_contrast: f64,
    /// The text colour as `#rrggbb`; white or black (whichever reads better) when left out.
    pub text_colour: Option<String>,
    /// JPG quality, 1 to 100 (90).
    #[serde(default = "d_quality")]
    pub quality: u8,
    /// Replace the output when it is there already.
    #[serde(default)]
    pub overwrite: bool,
    /// A film whose publishing sidecar file (`<name>.publish.json`) should name this thumbnail.
    pub sidecar_for: Option<PathBuf>,
}

fn d_pattern() -> String {
    "frame_%04d.png".to_owned()
}
fn one() -> u32 {
    1
}
fn d_width() -> u32 {
    1280
}
fn d_height() -> u32 {
    720
}
fn d_margin() -> f64 {
    0.05
}
fn d_title_size() -> f64 {
    0.1
}
fn d_contrast() -> f64 {
    4.5
}
fn d_quality() -> u8 {
    90
}

impl ThumbnailOptions {
    /// Options with the defaults, a folder of pictures and an output.
    pub fn from_frames(frames_dir: impl Into<PathBuf>, output: impl Into<PathBuf>) -> Self {
        ThumbnailOptions {
            frames_dir: Some(frames_dir.into()),
            pattern: d_pattern(),
            start_number: 1,
            frame: None,
            pick: Pick::default(),
            image: None,
            video: None,
            time: 0.0,
            output: output.into(),
            width: d_width(),
            height: d_height(),
            fit: Fit::default(),
            title: String::new(),
            subtitle: String::new(),
            position: TextPosition::default(),
            safe_margin: d_margin(),
            title_size: d_title_size(),
            min_contrast: d_contrast(),
            text_colour: None,
            quality: d_quality(),
            overwrite: false,
            sidecar_for: None,
        }
    }

    /// Every check that needs no file.
    pub fn check(&self) -> Result<(), VideoError> {
        let sources = [
            self.frames_dir.is_some(),
            self.image.is_some(),
            self.video.is_some(),
        ]
        .iter()
        .filter(|x| **x)
        .count();
        if sources != 1 {
            return Err(invalid(
                "Give exactly one of `frames_dir`, `image` and `video` for the still.",
            ));
        }
        if !(16..=7680).contains(&self.width) || !(16..=7680).contains(&self.height) {
            return Err(invalid("`width` and `height` must be 16 to 7680 pixels."));
        }
        if !(0.0..=0.25).contains(&self.safe_margin) {
            return Err(invalid("`safe_margin` must be 0 to 0.25."));
        }
        if !(0.02..=0.3).contains(&self.title_size) {
            return Err(invalid("`title_size` must be 0.02 to 0.3."));
        }
        if !(1.0..=21.0).contains(&self.min_contrast) {
            return Err(invalid(
                "`min_contrast` must be 1 to 21 (21 is black on white).",
            ));
        }
        if !self.time.is_finite() || self.time < 0.0 {
            return Err(invalid("`time` must be 0 or more seconds."));
        }
        if let Some(c) = &self.text_colour {
            parse_colour(c)?;
        }
        output_format(&self.output)?;
        Ok(())
    }
}

fn invalid(msg: impl Into<String>) -> VideoError {
    VideoError::new("invalid_input", msg)
}

/// The kind of file the output name asks for: `png` or `jpg`.
pub fn output_format(path: &Path) -> Result<&'static str, VideoError> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => Ok("png"),
        Some("jpg" | "jpeg") => Ok("jpg"),
        _ => Err(invalid(format!(
            "`{}` must end in .png, .jpg or .jpeg.",
            path.display()
        ))),
    }
}

/// `#rrggbb` (or `rrggbb`) as three numbers.
pub fn parse_colour(text: &str) -> Result<[u8; 3], VideoError> {
    let h = text.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid(format!(
            "`{text}` is not a colour; write it as #rrggbb."
        )));
    }
    let part = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0);
    Ok([part(0), part(2), part(4)])
}

pub fn colour_text(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

// ------------------------------------------------------------------ picking the still

/// How much the brightness varies over the picture: the standard deviation of the luma
/// (0.2126 R + 0.7152 G + 0.0722 B, in 0..255), over every pixel of a picture up to 256 wide and
/// every `ceil(width / 256)`-th pixel in both directions of a larger one. One colour gives 0;
/// half black and half white gives 127.5.
pub fn busyness(img: &Rgba) -> f64 {
    let step = img.width.div_ceil(256).max(1);
    let (mut n, mut sum, mut sq) = (0.0f64, 0.0f64, 0.0f64);
    let mut y = 0;
    while y < img.height {
        let mut x = 0;
        while x < img.width {
            let [r, g, b] = img.rgb(x, y);
            let l = 0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b);
            n += 1.0;
            sum += l;
            sq += l * l;
            x += step;
        }
        y += step;
    }
    if n == 0.0 {
        return 0.0;
    }
    let mean = sum / n;
    (sq / n - mean * mean).max(0.0).sqrt()
}

/// The numbers looked at for `busiest` among `count` pictures from `start`: all of them up to
/// [`PICK_CANDIDATES`], else that many spread evenly from the first to the last
/// (start + round(i · (count − 1) / (PICK_CANDIDATES − 1))).
pub fn candidates(start: u32, count: u32) -> Vec<u32> {
    if count <= PICK_CANDIDATES {
        return (start..start + count).collect();
    }
    let mut v: Vec<u32> = (0..PICK_CANDIDATES)
        .map(|i| {
            let off = (f64::from(i) * f64::from(count - 1) / f64::from(PICK_CANDIDATES - 1)).round()
                as u32;
            start + off
        })
        .collect();
    v.dedup();
    v
}

/// The number picked from pictures given as (number, busyness): the highest busyness, the
/// earliest number on a tie.
pub fn pick_busiest(scores: &[(u32, f64)]) -> Option<u32> {
    let mut best: Option<(u32, f64)> = None;
    for &(n, b) in scores {
        if best.is_none_or(|(_, bb)| b > bb) {
            best = Some((n, b));
        }
    }
    best.map(|(n, _)| n)
}

/// The picture number for `pick` among `count` pictures from `start`, with `score` giving the
/// busyness of a number (only called for `busiest`).
pub fn pick_frame(
    pick: Pick,
    start: u32,
    count: u32,
    mut score: impl FnMut(u32) -> Result<f64, VideoError>,
) -> Result<u32, VideoError> {
    if count == 0 {
        return Err(VideoError::new(
            "no_frames",
            "There are no pictures to pick from.",
        ));
    }
    Ok(match pick {
        Pick::First => start,
        Pick::Middle => start + (count - 1) / 2,
        Pick::Busiest => {
            let mut scores = Vec::new();
            for n in candidates(start, count) {
                scores.push((n, score(n)?));
            }
            pick_busiest(&scores).unwrap_or(start)
        }
    })
}

// ------------------------------------------------------------------ scaling

/// The part of a `sw` x `sh` still that fills a `w` x `h` thumbnail without stretching, as
/// (x, y, width, height) in still pixels: the full height and a centred width when the still is
/// wider than the thumbnail, else the full width and a centred height.
pub fn cover_crop(sw: u32, sh: u32, w: u32, h: u32) -> (f64, f64, f64, f64) {
    let (sw, sh, w, h) = (f64::from(sw), f64::from(sh), f64::from(w), f64::from(h));
    if sw * h > w * sh {
        let cw = sh * w / h;
        ((sw - cw) / 2.0, 0.0, cw, sh)
    } else {
        let ch = sw * h / w;
        (0.0, (sh - ch) / 2.0, sw, ch)
    }
}

/// The size the whole still gets inside a `w` x `h` thumbnail (`contain`), rounded, and where
/// its top left corner is.
pub fn contain_box(sw: u32, sh: u32, w: u32, h: u32) -> (u32, u32, u32, u32) {
    let s = (f64::from(w) / f64::from(sw)).min(f64::from(h) / f64::from(sh));
    let dw = ((f64::from(sw) * s).round() as u32).clamp(1, w);
    let dh = ((f64::from(sh) * s).round() as u32).clamp(1, h);
    ((w - dw) / 2, (h - dh) / 2, dw, dh)
}

/// The source pixels (index, weight) behind output pixel `i` of `n` along one axis, for the
/// stretch [`from`, `from + len`) of a source `size` long. Shrinking averages the covered pixels
/// by how much of each is covered; growing is linear between the two nearest pixel centres.
fn taps(i: u32, n: u32, from: f64, len: f64, size: u32) -> Vec<(u32, f64)> {
    let scale = len / f64::from(n);
    let last = size.saturating_sub(1);
    if scale > 1.0 {
        let a = from + f64::from(i) * scale;
        let b = a + scale;
        let mut v = Vec::new();
        let mut k = a.floor().max(0.0) as u32;
        while f64::from(k) < b && k <= last {
            let lo = a.max(f64::from(k));
            let hi = b.min(f64::from(k + 1));
            if hi > lo {
                v.push((k, (hi - lo) / scale));
            }
            k += 1;
        }
        v
    } else {
        let c = (from + (f64::from(i) + 0.5) * scale - 0.5).clamp(0.0, f64::from(last));
        let k0 = c.floor() as u32;
        let t = c - f64::from(k0);
        if t == 0.0 || k0 >= last {
            vec![(k0.min(last), 1.0)]
        } else {
            vec![(k0, 1.0 - t), (k0 + 1, t)]
        }
    }
}

/// Scale the part (x, y, width, height) of `src` to `w` x `h`, one axis after the other.
pub fn resample(src: &Rgba, crop: (f64, f64, f64, f64), w: u32, h: u32) -> Rgba {
    let (cx, cy, cw, ch) = crop;
    let xt: Vec<Vec<(u32, f64)>> = (0..w).map(|i| taps(i, w, cx, cw, src.width)).collect();
    let yt: Vec<Vec<(u32, f64)>> = (0..h).map(|j| taps(j, h, cy, ch, src.height)).collect();
    // across first: src.height rows of w pixels
    let mut mid = vec![0.0f64; (w * src.height * 3) as usize];
    for y in 0..src.height {
        for (x, t) in xt.iter().enumerate() {
            let mut acc = [0.0f64; 3];
            for &(k, wt) in t {
                let c = src.rgb(k, y);
                for (a, v) in acc.iter_mut().zip(c) {
                    *a += f64::from(v) * wt;
                }
            }
            let o = ((y * w + x as u32) * 3) as usize;
            mid[o..o + 3].copy_from_slice(&acc);
        }
    }
    let mut out = Rgba::filled(w, h, [0, 0, 0]);
    for (y, t) in yt.iter().enumerate() {
        for x in 0..w {
            let mut acc = [0.0f64; 3];
            for &(k, wt) in t {
                let o = ((k * w + x) * 3) as usize;
                for (a, v) in acc.iter_mut().zip(&mid[o..o + 3]) {
                    *a += v * wt;
                }
            }
            out.set_rgb(x, y as u32, acc.map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    out
}

/// The still at the thumbnail size, and the part of it that is shown (x, y, width, height in
/// still pixels).
pub fn fit_still(src: &Rgba, w: u32, h: u32, fit: Fit) -> (Rgba, (f64, f64, f64, f64)) {
    match fit {
        Fit::Cover => {
            let crop = cover_crop(src.width, src.height, w, h);
            (resample(src, crop, w, h), crop)
        }
        Fit::Contain => {
            let full = (0.0, 0.0, f64::from(src.width), f64::from(src.height));
            let (ox, oy, dw, dh) = contain_box(src.width, src.height, w, h);
            let small = resample(src, full, dw, dh);
            let mut out = Rgba::filled(w, h, [0, 0, 0]);
            for y in 0..dh {
                for x in 0..dw {
                    out.set_rgb(ox + x, oy + y, small.rgb(x, y));
                }
            }
            (out, full)
        }
    }
}

// ------------------------------------------------------------------ contrast

/// The relative luminance of an sRGB colour (WCAG 2): each channel c/255 made linear
/// (c/12.92 up to 0.04045, else ((c + 0.055)/1.055)^2.4), then 0.2126 R + 0.7152 G + 0.0722 B.
pub fn relative_luminance(c: [u8; 3]) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// The contrast of two luminances: (lighter + 0.05) / (darker + 0.05), 1 to 21.
pub fn contrast_ratio(a: f64, b: f64) -> f64 {
    let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// One channel of the plate laid over a pixel: round(c · (1 − a) + p · a).
pub fn blend(c: u8, plate: u8, alpha: f64) -> u8 {
    (f64::from(c) * (1.0 - alpha) + f64::from(plate) * alpha)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// The lowest contrast between `text` and the pixels of `region` with a plate of colour `plate`
/// and opacity `alpha` laid over them.
pub fn worst_contrast(region: &[[u8; 3]], text: [u8; 3], plate: [u8; 3], alpha: f64) -> f64 {
    let lt = relative_luminance(text);
    let mut worst = f64::INFINITY;
    let mut seen = std::collections::HashSet::new();
    for p in region {
        if !seen.insert(*p) {
            continue;
        }
        let b = [
            blend(p[0], plate[0], alpha),
            blend(p[1], plate[1], alpha),
            blend(p[2], plate[2], alpha),
        ];
        worst = worst.min(contrast_ratio(lt, relative_luminance(b)));
    }
    if worst.is_finite() { worst } else { 21.0 }
}

/// What [`choose_plate`] decided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlateChoice {
    pub text: [u8; 3],
    pub plate: [u8; 3],
    /// 0 (no plate) to 1, in steps of 1 / [`PLATE_STEPS`].
    pub alpha: f64,
    /// The lowest contrast behind the text with this plate.
    pub contrast: f64,
}

/// The text colour (the given one, else white or black: the one with the higher lowest contrast
/// over the region, white on a tie), the plate colour (black for a text lighter than mid-grey,
/// else white) and the smallest plate opacity in steps of 0.05 that gives at least `min` behind
/// every pixel (1 when none does; then the contrast is below `min` only for a given text colour).
pub fn choose_plate(region: &[[u8; 3]], text: Option<[u8; 3]>, min: f64) -> PlateChoice {
    let white = [255u8; 3];
    let black = [0u8; 3];
    let text = text.unwrap_or_else(|| {
        if worst_contrast(region, white, black, 0.0) >= worst_contrast(region, black, white, 0.0) {
            white
        } else {
            black
        }
    });
    let plate = if relative_luminance(text) > 0.179 {
        black
    } else {
        white
    };
    let mut last = PlateChoice {
        text,
        plate,
        alpha: 1.0,
        contrast: worst_contrast(region, text, plate, 1.0),
    };
    for k in 0..=PLATE_STEPS {
        let a = f64::from(k) / f64::from(PLATE_STEPS);
        let c = worst_contrast(region, text, plate, a);
        if c >= min {
            return PlateChoice {
                text,
                plate,
                alpha: a,
                contrast: c,
            };
        }
        last.contrast = c;
    }
    last
}

// ------------------------------------------------------------------ text

fn face() -> Result<Face<'static>, VideoError> {
    Face::parse(FONT, 0).map_err(|e| VideoError::new("font", format!("The font is broken: {e}")))
}

/// The width of `text` in pixels at a font size (em) of `px`, by the glyph advances.
pub fn text_width(text: &str, px: f64) -> f64 {
    let Ok(f) = face() else { return 0.0 };
    let scale = px / f64::from(f.units_per_em());
    text.chars()
        .map(|c| {
            let g = f.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
            f64::from(f.glyph_hor_advance(g).unwrap_or(0)) * scale
        })
        .sum()
}

/// The height of a capital as a share of the font size, and the depth below the line.
fn metrics() -> (f64, f64) {
    match face() {
        Ok(f) => {
            let em = f64::from(f.units_per_em());
            (
                f64::from(f.capital_height().unwrap_or(1409)) / em,
                f64::from(-f.descender()) / em,
            )
        }
        Err(_) => (0.688, 0.212),
    }
}

/// Characters the font cannot show (they come out as empty boxes).
pub fn missing_glyphs(text: &str) -> Vec<char> {
    let Ok(f) = face() else { return vec![] };
    let mut v: Vec<char> = text
        .chars()
        .filter(|c| !c.is_whitespace() && f.glyph_index(*c).is_none())
        .collect();
    v.dedup();
    v
}

/// One line of text as laid out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub text: String,
    /// The left end of the line and its baseline, in pixels.
    pub x: f64,
    pub baseline: f64,
    /// The font size (em) in pixels.
    pub font_px: f64,
    pub width: f64,
}

/// Where the text and the plate go.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextLayout {
    pub lines: Vec<Line>,
    /// The safe area (x0, y0, x1, y1).
    pub safe: [u32; 4],
    /// The box from the top of the first line's capitals to the depth of the last line.
    pub text_box: [f64; 4],
    /// The plate: the text box grown by `pad` on every side, in whole pixels.
    pub plate: [u32; 4],
    pub pad: f64,
    /// The height of a capital of the title, in pixels.
    pub title_cap_px: f64,
    /// The title's size as a share of the asked size (1 when it fitted).
    pub title_scale: f64,
}

/// The two-line split of `title` with the narrowest wider line, at the space where it is.
fn split_two(title: &str, px: f64) -> Option<(String, String)> {
    let words: Vec<&str> = title.split_whitespace().collect();
    if words.len() < 2 {
        return None;
    }
    (1..words.len())
        .map(|k| (words[..k].join(" "), words[k..].join(" ")))
        .min_by(|a, b| {
            let wa = text_width(&a.0, px).max(text_width(&a.1, px));
            let wb = text_width(&b.0, px).max(text_width(&b.1, px));
            wa.total_cmp(&wb)
        })
}

/// Lay out the title and subtitle in a `w` x `h` picture.
///
/// * Safe area: mx = round(w · margin) and my = round(h · margin) in from each side.
/// * Title: capitals `title_size · h` high (font size = that / the font's capital share); when
///   the line is wider than the safe width it is split at the space that gives the narrowest
///   two lines, if that leaves it larger than one shrunk line, and shrunk to fit. Line pitch
///   1.2 font sizes.
/// * Subtitle: capitals 0.55 of the title's (as asked), shrunk on its own to fit, 0.6 title
///   font sizes below the last title line's baseline plus its own capital height.
/// * pad = 0.4 · title capital height; the plate is the text box grown by pad, and the block is
///   shrunk further if the plate would be taller than the safe area.
/// * The plate's lower edge sits on h − my (bottom), its upper edge on my (top), or it is
///   centred; every line is centred across.
pub fn layout_text(
    title: &str,
    subtitle: &str,
    w: u32,
    h: u32,
    margin: f64,
    title_size: f64,
    position: TextPosition,
) -> TextLayout {
    let (cap, desc) = metrics();
    let mx = (f64::from(w) * margin).round();
    let my = (f64::from(h) * margin).round();
    let safe_w = f64::from(w) - 2.0 * mx;
    let safe_h = f64::from(h) - 2.0 * my;
    let title = title.trim();
    let subtitle = subtitle.trim();

    let mut cap_px = title_size * f64::from(h);
    let mut px = cap_px / cap;
    let mut lines: Vec<String> = vec![];
    let mut scale = 1.0;
    if !title.is_empty() {
        let one = text_width(title, px);
        if one <= safe_w {
            lines.push(title.to_owned());
        } else {
            let s1 = safe_w / one;
            let two = split_two(title, px);
            let s2 = two.as_ref().map_or(0.0, |(a, b)| {
                (safe_w / text_width(a, px).max(text_width(b, px))).min(1.0)
            });
            match two {
                Some((a, b)) if s2 > s1 => {
                    lines = vec![a, b];
                    scale = s2;
                }
                _ => {
                    lines.push(title.to_owned());
                    scale = s1;
                }
            }
        }
    }
    // the subtitle's font size, fitted across on its own
    let sub_nominal = 0.55 * title_size * f64::from(h) / cap;
    let sub_fit = if subtitle.is_empty() {
        0.0
    } else {
        let sw = text_width(subtitle, sub_nominal);
        if sw > safe_w {
            sub_nominal * safe_w / sw
        } else {
            sub_nominal
        }
    };
    // the block's height and pad for a title font size and a subtitle font size
    let n = lines.len() as f64;
    let block = |tpx: f64, spx: f64| -> (f64, f64) {
        let mut height = 0.0;
        if n > 0.0 {
            height = cap * tpx + (n - 1.0) * 1.2 * tpx;
        }
        if spx > 0.0 {
            height += if n > 0.0 { 0.6 * tpx } else { 0.0 } + cap * spx;
        }
        if n > 0.0 || spx > 0.0 {
            height += desc * if spx > 0.0 { spx } else { tpx };
        }
        let pad = 0.4 * cap * if n > 0.0 { tpx } else { spx };
        (height, pad)
    };
    let mut spx = sub_fit;
    let (mut height, mut pad) = block(px * scale, spx);
    if height + 2.0 * pad > safe_h && height > 0.0 {
        // everything is linear in the sizes, so one factor makes the plate exactly as tall
        let f = safe_h / (height + 2.0 * pad);
        scale *= f;
        spx *= f;
        (height, pad) = block(px * scale, spx);
    }
    px *= scale;
    cap_px *= scale;

    let top = match position {
        TextPosition::Top => my + pad,
        TextPosition::Bottom => f64::from(h) - my - pad - height,
        TextPosition::Center => (f64::from(h) - height) / 2.0,
    };
    let mut out = Vec::new();
    let mut baseline = top + cap * px;
    for l in &lines {
        let lw = text_width(l, px);
        out.push(Line {
            text: l.clone(),
            x: (f64::from(w) - lw) / 2.0,
            baseline,
            font_px: px,
            width: lw,
        });
        baseline += 1.2 * px;
    }
    if spx > 0.0 {
        let sb = if lines.is_empty() {
            top + cap * spx
        } else {
            baseline - 1.2 * px + 0.6 * px + cap * spx
        };
        let sw = text_width(subtitle, spx);
        out.push(Line {
            text: subtitle.to_owned(),
            x: (f64::from(w) - sw) / 2.0,
            baseline: sb,
            font_px: spx,
            width: sw,
        });
    }
    let left = out.iter().map(|l| l.x).fold(f64::INFINITY, f64::min);
    let right = out
        .iter()
        .map(|l| l.x + l.width)
        .fold(f64::NEG_INFINITY, f64::max);
    let text_box = if out.is_empty() {
        [0.0; 4]
    } else {
        [left, top, right, top + height]
    };
    let plate = if out.is_empty() {
        [0; 4]
    } else {
        let c = |v: f64, max: u32| v.clamp(0.0, f64::from(max));
        [
            c((left - pad).round(), w) as u32,
            c((top - pad).round(), h) as u32,
            c((right + pad).round(), w) as u32,
            c((top + height + pad).round(), h) as u32,
        ]
    };
    TextLayout {
        lines: out,
        safe: [mx as u32, my as u32, w - mx as u32, h - my as u32],
        text_box,
        plate,
        pad,
        title_cap_px: if lines.is_empty() { 0.0 } else { cap_px },
        title_scale: scale,
    }
}

struct Outline<'a> {
    pb: &'a mut tiny_skia::PathBuilder,
    s: f32,
    dx: f32,
    dy: f32,
}

impl OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.pb.move_to(self.dx + x * self.s, self.dy - y * self.s);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.pb.line_to(self.dx + x * self.s, self.dy - y * self.s);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.pb.quad_to(
            self.dx + x1 * self.s,
            self.dy - y1 * self.s,
            self.dx + x * self.s,
            self.dy - y * self.s,
        );
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pb.cubic_to(
            self.dx + x1 * self.s,
            self.dy - y1 * self.s,
            self.dx + x2 * self.s,
            self.dy - y2 * self.s,
            self.dx + x * self.s,
            self.dy - y * self.s,
        );
    }
    fn close(&mut self) {
        self.pb.close();
    }
}

/// Paint the lines in `colour` (smooth edges).
fn draw_lines(img: &mut Rgba, lines: &[Line], colour: [u8; 3]) -> Result<(), VideoError> {
    let f = face()?;
    let mut pm = img.pixmap()?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(colour[0], colour[1], colour[2], 255);
    paint.anti_alias = true;
    for l in lines {
        let s = (l.font_px / f64::from(f.units_per_em())) as f32;
        let mut pb = tiny_skia::PathBuilder::new();
        let mut x = l.x as f32;
        for c in l.text.chars() {
            let g = f.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
            let mut o = Outline {
                pb: &mut pb,
                s,
                dx: x,
                dy: l.baseline as f32,
            };
            f.outline_glyph(g, &mut o);
            x += f32::from(f.glyph_hor_advance(g).unwrap_or(0)) * s;
        }
        if let Some(path) = pb.finish() {
            pm.fill_path(
                &path,
                &paint,
                tiny_skia::FillRule::Winding,
                tiny_skia::Transform::identity(),
                None,
            );
        }
    }
    img.data = pm.take();
    Ok(())
}

// ------------------------------------------------------------------ composing

/// What was made, for the answer of `video.thumbnail`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThumbnailReport {
    pub width: u32,
    pub height: u32,
    /// The part of the still that is shown (x, y, width, height in still pixels).
    pub crop: [f64; 4],
    pub layout: TextLayout,
    pub text_colour: String,
    pub plate_colour: String,
    /// 0 when no plate was needed.
    pub plate_alpha: f64,
    /// The lowest contrast between the text and any pixel behind it (on the plate).
    pub contrast: f64,
    pub warnings: Vec<String>,
}

/// The thumbnail of `still` in memory: scaled, the plate where needed, the text on top.
pub fn compose(still: &Rgba, o: &ThumbnailOptions) -> Result<(Rgba, ThumbnailReport), VideoError> {
    let (mut img, crop) = fit_still(still, o.width, o.height, o.fit);
    let layout = layout_text(
        &o.title,
        &o.subtitle,
        o.width,
        o.height,
        o.safe_margin,
        o.title_size,
        o.position,
    );
    let mut warnings = Vec::new();
    let text = o.text_colour.as_deref().map(parse_colour).transpose()?;
    let [x0, y0, x1, y1] = layout.plate;
    let mut region = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            region.push(img.rgb(x, y));
        }
    }
    let choice = if layout.lines.is_empty() {
        PlateChoice {
            text: text.unwrap_or([255; 3]),
            plate: [0; 3],
            alpha: 0.0,
            contrast: 21.0,
        }
    } else {
        choose_plate(&region, text, o.min_contrast)
    };
    if choice.alpha > 0.0 {
        for y in y0..y1 {
            for x in x0..x1 {
                let c = img.rgb(x, y);
                img.set_rgb(
                    x,
                    y,
                    [
                        blend(c[0], choice.plate[0], choice.alpha),
                        blend(c[1], choice.plate[1], choice.alpha),
                        blend(c[2], choice.plate[2], choice.alpha),
                    ],
                );
            }
        }
    }
    if !layout.lines.is_empty() {
        draw_lines(&mut img, &layout.lines, choice.text)?;
    }
    if choice.contrast < o.min_contrast {
        warnings.push(format!(
            "The text colour reaches a contrast of only {:.2} (asked {:.2}) even on a full plate; choose a lighter or darker colour.",
            choice.contrast, o.min_contrast
        ));
    }
    if layout.title_scale < 0.6 && !o.title.trim().is_empty() {
        warnings.push(format!(
            "The title was made {:.0} % of the asked size to fit; a shorter title reads better on a small picture.",
            layout.title_scale * 100.0
        ));
    }
    let missing = missing_glyphs(&format!("{}{}", o.title, o.subtitle));
    if !missing.is_empty() {
        let list: String = missing.iter().collect();
        warnings.push(format!("The font has no letters for: {list}"));
    }
    let report = ThumbnailReport {
        width: o.width,
        height: o.height,
        crop: [crop.0, crop.1, crop.2, crop.3],
        layout,
        text_colour: colour_text(choice.text),
        plate_colour: colour_text(choice.plate),
        plate_alpha: choice.alpha,
        contrast: choice.contrast,
        warnings,
    };
    Ok((img, report))
}

// ------------------------------------------------------------------ files

/// The file of picture number `n` for a pattern with `%0Nd`.
pub fn frame_path(dir: &Path, pattern: &str, n: u32) -> Result<PathBuf, VideoError> {
    let (pre, w, post) = crate::plan::split_pattern(pattern)?;
    Ok(dir.join(format!("{pre}{n:0w$}{post}")))
}

/// How many pictures there are from `start` up to the first gap.
pub fn count_frames(dir: &Path, pattern: &str, start: u32) -> Result<u32, VideoError> {
    let mut n = 0;
    while frame_path(dir, pattern, start + n)?.is_file() {
        n += 1;
    }
    Ok(n)
}

/// One picture through ffmpeg, as PNG bytes: the picture at `time` seconds of a film, or the
/// first of any picture file ffmpeg reads.
pub fn still_via_ffmpeg(program: &str, path: &Path, time: Option<f64>) -> Result<Rgba, VideoError> {
    let mut c = Command::new(program);
    c.args(["-v", "error", "-nostdin"]);
    if let Some(t) = time {
        c.args(["-ss", &format!("{t}")]);
    }
    c.arg("-i").arg(path);
    c.args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"]);
    let out = c
        .output()
        .map_err(|e| crate::missing_program(program, &e))?;
    if !out.status.success() || out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(VideoError::new(
            "no_still",
            format!(
                "No picture could be taken from `{}`{}: {}",
                path.display(),
                time.map(|t| format!(" at {t} s")).unwrap_or_default(),
                err.trim()
            ),
        )
        .with_hint("Check the time is inside the film (video.probe gives its length)."));
    }
    Rgba::from_png(&out.stdout)
}

fn read_picture(path: &Path, ffmpeg: &str) -> Result<Rgba, VideoError> {
    let is_png = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if is_png {
        let bytes = std::fs::read(path).map_err(|e| {
            VideoError::new(
                "missing_input",
                format!("`{}` could not be read: {e}", path.display()),
            )
        })?;
        Rgba::from_png(&bytes)
    } else {
        if !path.is_file() {
            return Err(VideoError::new(
                "missing_input",
                format!("`{}` is not there.", path.display()),
            ));
        }
        still_via_ffmpeg(ffmpeg, path, None)
    }
}

/// The still the options ask for, and a word on where it came from (file, and picture number for
/// a folder).
pub fn load_still(
    o: &ThumbnailOptions,
    ffmpeg: &str,
) -> Result<(Rgba, String, Option<u32>), VideoError> {
    if let Some(dir) = &o.frames_dir {
        let count = count_frames(dir, &o.pattern, o.start_number)?;
        if count == 0 {
            return Err(VideoError::new(
                "no_frames",
                format!(
                    "There is no `{}` in `{}`.",
                    frame_path(dir, &o.pattern, o.start_number)?.display(),
                    dir.display()
                ),
            )
            .with_hint(
                "Render the pictures first (anim.render), or name a picture with `image`.",
            ));
        }
        let n = match o.frame {
            Some(n) => {
                if n < o.start_number || n >= o.start_number + count {
                    return Err(invalid(format!(
                        "Picture {n} is not there; the folder has {} to {}.",
                        o.start_number,
                        o.start_number + count - 1
                    )));
                }
                n
            }
            None => pick_frame(o.pick, o.start_number, count, |n| {
                Ok(busyness(&read_picture(
                    &frame_path(dir, &o.pattern, n)?,
                    ffmpeg,
                )?))
            })?,
        };
        let path = frame_path(dir, &o.pattern, n)?;
        Ok((
            read_picture(&path, ffmpeg)?,
            path.display().to_string(),
            Some(n),
        ))
    } else if let Some(p) = &o.image {
        Ok((read_picture(p, ffmpeg)?, p.display().to_string(), None))
    } else if let Some(v) = &o.video {
        if !v.is_file() {
            return Err(VideoError::new(
                "missing_input",
                format!("`{}` is not there.", v.display()),
            ));
        }
        Ok((
            still_via_ffmpeg(ffmpeg, v, Some(o.time))?,
            v.display().to_string(),
            None,
        ))
    } else {
        Err(invalid(
            "Give one of `frames_dir`, `image` and `video` for the still.",
        ))
    }
}

/// Make the thumbnail file. Paths must be resolved already. Returns the report, the still's
/// source, its picture number and the bytes written.
pub fn make_thumbnail(
    o: &ThumbnailOptions,
    ffmpeg: &str,
) -> Result<(ThumbnailReport, String, Option<u32>, usize), VideoError> {
    o.check()?;
    let format = output_format(&o.output)?;
    if o.output.exists() && !o.overwrite {
        return Err(VideoError::new(
            "output_exists",
            format!("`{}` is there already.", o.output.display()),
        )
        .with_hint("Set `overwrite` to replace it."));
    }
    if let Some(parent) = o.output.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        return Err(VideoError::new(
            "missing_folder",
            format!("The folder `{}` is not there.", parent.display()),
        ));
    }
    let (still, source, frame) = load_still(o, ffmpeg)?;
    let (img, report) = compose(&still, o)?;
    let bytes = match format {
        "png" => img.to_png()?,
        _ => img.to_jpg(o.quality)?,
    };
    std::fs::write(&o.output, &bytes).map_err(|e| {
        VideoError::new(
            "write_failed",
            format!("`{}` could not be written: {e}", o.output.display()),
        )
    })?;
    Ok((report, source, frame, bytes.len()))
}
