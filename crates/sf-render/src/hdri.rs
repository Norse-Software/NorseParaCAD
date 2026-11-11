//! A picture of the sky around the model (F15.1b): a Radiance `.hdr` file (RGBE, run-length
//! coded or flat) read by a small decoder of our own, and looked up by direction.
//!
//! # The maths
//!
//! - A pixel of the file is four bytes (r, g, b, e). With e = 0 the pixel is black; otherwise
//!   each channel is `byte * 2^(e - 136)` (linear light, 1.0 is white on the display).
//! - The picture is an equirectangular map with +Z up. For a unit direction d the column is
//!   `u = 0.5 + atan2(d.y, d.x) / 2pi` (the middle column faces +X, the picture's left edge is
//!   -X) and the row is `v = acos(d.z) / pi` (the top row is straight up). A texel `i` has
//!   its centre at `(i + 0.5) / size`. Lookups blend the four nearest texels (wrapping
//!   sideways, stopping at the poles).
//! - `rotation_deg` turns the sky about +Z, counter-clockwise seen from above: a texel that
//!   lay at compass angle a (from +X) is seen at a + rotation. `intensity` multiplies the
//!   light.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use crate::raster::RenderError;

/// The most pixels a picture may hold (36 million, about 430 MB as floats).
pub const MAX_HDRI_PIXELS: usize = 36_000_000;
/// The longest side, in pixels.
pub const MAX_HDRI_SIDE: usize = 16_384;

/// A sky picture with the light it gives (cloning shares the pixels).
#[derive(Debug, Clone, PartialEq)]
pub struct Hdri {
    width: usize,
    height: usize,
    pixels: Arc<Vec<[f32; 3]>>,
    intensity: f64,
    rotation_deg: f64,
}

impl Hdri {
    /// A picture from linear colours, rows from the top. Returns an error when the size does
    /// not match the number of pixels or is too big.
    pub fn new(width: usize, height: usize, pixels: Vec<[f32; 3]>) -> Result<Hdri, RenderError> {
        check_size(width, height)?;
        if pixels.len() != width * height {
            return Err(RenderError(format!(
                "a sky picture of {width} x {height} needs {} pixels, not {}.",
                width * height,
                pixels.len()
            )));
        }
        Ok(Hdri {
            width,
            height,
            pixels: Arc::new(pixels),
            intensity: 1.0,
            rotation_deg: 0.0,
        })
    }

    /// The same picture with the light multiplied by `intensity` and the sky turned.
    pub fn with_light(mut self, intensity: f64, rotation_deg: f64) -> Hdri {
        self.intensity = intensity;
        self.rotation_deg = rotation_deg;
        self
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn intensity(&self) -> f64 {
        self.intensity
    }

    pub fn rotation_deg(&self) -> f64 {
        self.rotation_deg
    }

    /// The light of the pixel in column `x`, row `y` (without intensity), for tests and
    /// reports.
    pub fn texel(&self, x: usize, y: usize) -> [f32; 3] {
        self.pixels[y * self.width + x]
    }

    /// The light that comes from the unit direction `d` (turned by the rotation, times the
    /// intensity).
    pub fn radiance(&self, d: [f64; 3]) -> [f64; 3] {
        let a = d[1].atan2(d[0]) - self.rotation_deg.to_radians();
        let u = 0.5 + a / TAU;
        let v = d[2].clamp(-1.0, 1.0).acos() / PI;
        let x = u * self.width as f64 - 0.5;
        let y = v * self.height as f64 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let col = |c: f64| (c as i64).rem_euclid(self.width as i64) as usize;
        let row = |r: f64| (r as i64).clamp(0, self.height as i64 - 1) as usize;
        let (xa, xb, ya, yb) = (col(x0), col(x0 + 1.0), row(y0), row(y0 + 1.0));
        let at = |cx: usize, ry: usize| self.pixels[ry * self.width + cx];
        let mut out = [0.0; 3];
        for (k, o) in out.iter_mut().enumerate() {
            let top = f64::from(at(xa, ya)[k]) * (1.0 - fx) + f64::from(at(xb, ya)[k]) * fx;
            let bottom = f64::from(at(xa, yb)[k]) * (1.0 - fx) + f64::from(at(xb, yb)[k]) * fx;
            *o = (top * (1.0 - fy) + bottom * fy) * self.intensity;
        }
        out
    }

    /// Read a Radiance `.hdr` file's bytes. The messages say in plain words what is wrong.
    pub fn from_rgbe(bytes: &[u8]) -> Result<Hdri, RenderError> {
        let err = |m: &str| Err(RenderError(format!("not a usable Radiance .hdr file: {m}")));
        // the header: lines of text up to an empty line
        let mut pos = 0usize;
        let line = |pos: &mut usize| -> Option<&[u8]> {
            let rest = bytes.get(*pos..)?;
            let end = rest.iter().position(|b| *b == b'\n')?;
            *pos += end + 1;
            Some(&rest[..end])
        };
        let Some(magic) = line(&mut pos) else {
            return err("the file is too short to have a header.");
        };
        if magic != b"#?RADIANCE" && magic != b"#?RGBE" {
            return err("it does not start with `#?RADIANCE` (or `#?RGBE`).");
        }
        let mut format_ok = false;
        loop {
            let Some(l) = line(&mut pos) else {
                return err("the header has no empty line before the size.");
            };
            if l.is_empty() {
                break;
            }
            if let Some(f) = l.strip_prefix(b"FORMAT=") {
                if f.trim_ascii() != b"32-bit_rle_rgbe" {
                    return err(&format!(
                        "its format is `{}`; only 32-bit_rle_rgbe is read.",
                        String::from_utf8_lossy(f.trim_ascii())
                    ));
                }
                format_ok = true;
            }
        }
        let _ = format_ok; // a missing FORMAT line means rgbe
        let Some(size) = line(&mut pos) else {
            return err("the size line is missing.");
        };
        let size = String::from_utf8_lossy(size);
        let words: Vec<&str> = size.split_whitespace().collect();
        let [ya, h, xa, w] = words[..] else {
            return err(&format!(
                "the size line `{size}` should be `-Y height +X width`."
            ));
        };
        let flip = match (ya, xa) {
            ("-Y", "+X") => false,
            ("+Y", "+X") => true,
            _ => {
                return err(&format!(
                    "the size line `{size}` turns the picture; only `-Y height +X width` (or +Y) is read."
                ));
            }
        };
        let (Ok(width), Ok(height)) = (w.parse::<usize>(), h.parse::<usize>()) else {
            return err(&format!("the size line `{size}` has no whole numbers."));
        };
        check_size(width, height)?;
        let mut pixels = vec![[0.0f32; 3]; width * height];
        let mut scan = vec![[0u8; 4]; width];
        for row in 0..height {
            read_scanline(bytes, &mut pos, &mut scan, row)?;
            let target = if flip { height - 1 - row } else { row };
            for (x, p) in scan.iter().enumerate() {
                pixels[target * width + x] = rgbe_to_float(*p);
            }
        }
        Hdri::new(width, height, pixels)
    }
}

fn check_size(width: usize, height: usize) -> Result<(), RenderError> {
    if width < 2 || height < 2 {
        return Err(RenderError(format!(
            "a sky picture must be at least 2 x 2 pixels, not {width} x {height}."
        )));
    }
    if width > MAX_HDRI_SIDE || height > MAX_HDRI_SIDE || width * height > MAX_HDRI_PIXELS {
        return Err(RenderError(format!(
            "the sky picture is {width} x {height} pixels; the most allowed is {MAX_HDRI_SIDE} on a side and {MAX_HDRI_PIXELS} pixels in all. Make it smaller (4096 x 2048 is plenty)."
        )));
    }
    Ok(())
}

fn rgbe_to_float(p: [u8; 4]) -> [f32; 3] {
    if p[3] == 0 {
        return [0.0; 3];
    }
    let f = 2f64.powi(i32::from(p[3]) - 136);
    [0, 1, 2].map(|k| (f64::from(p[k]) * f) as f32)
}

fn read_scanline(
    bytes: &[u8],
    pos: &mut usize,
    out: &mut [[u8; 4]],
    row: usize,
) -> Result<(), RenderError> {
    let width = out.len();
    let short = || RenderError(format!("the file ends in the middle of row {row}."));
    let take = |pos: &mut usize, n: usize| -> Result<&[u8], RenderError> {
        let s = bytes.get(*pos..*pos + n).ok_or_else(short)?;
        *pos += n;
        Ok(s)
    };
    let head = bytes.get(*pos..*pos + 4).ok_or_else(short)?;
    let rle = (8..32768).contains(&width) && head[0] == 2 && head[1] == 2 && head[2] & 0x80 == 0;
    if rle {
        if (usize::from(head[2]) << 8 | usize::from(head[3])) != width {
            return Err(RenderError(format!(
                "row {row} says it is {} pixels wide, not {width}.",
                usize::from(head[2]) << 8 | usize::from(head[3])
            )));
        }
        *pos += 4;
        for channel in 0..4 {
            let mut x = 0;
            while x < width {
                let count = usize::from(take(pos, 1)?[0]);
                if count > 128 {
                    let n = count - 128;
                    let value = take(pos, 1)?[0];
                    if x + n > width {
                        return Err(RenderError(format!(
                            "a run in row {row} goes past its end."
                        )));
                    }
                    for p in &mut out[x..x + n] {
                        p[channel] = value;
                    }
                    x += n;
                } else {
                    if count == 0 || x + count > width {
                        return Err(RenderError(format!(
                            "a run in row {row} is empty or goes past its end."
                        )));
                    }
                    let values = take(pos, count)?;
                    for (p, v) in out[x..x + count].iter_mut().zip(values) {
                        p[channel] = *v;
                    }
                    x += count;
                }
            }
        }
        return Ok(());
    }
    // flat pixels, with the old run marker (1, 1, 1, n) repeating the previous pixel
    let mut x = 0;
    let mut shift = 0u32;
    while x < width {
        let p = take(pos, 4)?;
        let p = [p[0], p[1], p[2], p[3]];
        if p[..3] == [1, 1, 1] {
            let n = usize::from(p[3]) << shift;
            if x == 0 || x + n > width {
                return Err(RenderError(format!(
                    "a repeat in row {row} is out of place."
                )));
            }
            let last = out[x - 1];
            for q in &mut out[x..x + n] {
                *q = last;
            }
            x += n;
            shift += 8;
        } else {
            out[x] = p;
            x += 1;
            shift = 0;
        }
    }
    Ok(())
}
