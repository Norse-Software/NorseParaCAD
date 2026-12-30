//! The rasteriser: a depth buffer, flat colours lit from the camera's side, lines
//! hidden where they pass behind a surface, and numbers on top.

use std::fmt;

use crate::MAX_SIDE;
use crate::camera::{Camera, Projection, dot, sub};
use crate::font::{self, GAP, GLYPH_H, GLYPH_W};
use crate::scene::{Scene, V3};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderError(pub String);

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

/// A finished picture: three bytes per pixel, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Image {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = (y as usize * self.width as usize + x as usize) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub width: u32,
    pub height: u32,
    pub background: [u8; 3],
    /// Darken the background towards the bottom a little.
    pub gradient: bool,
    /// The colour at the bottom of the picture, to which the background runs (the window's
    /// ground goes from its top colour to its bottom one). `None` keeps the small darkening of
    /// `gradient`; `gradient: false` keeps the flat background whatever this says.
    pub background_bottom: Option<[u8; 3]>,
    /// Draw this many times larger in each direction and average down: 1 turns it off.
    pub supersample: u32,
    /// How many pixels of the finished image one pixel of a number's glyph takes.
    pub label_scale: u32,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            width: 800,
            height: 600,
            background: [238, 240, 244],
            gradient: true,
            background_bottom: None,
            supersample: 2,
            label_scale: 2,
        }
    }
}

/// The most pixels drawn before averaging down.
const MAX_WORK_PIXELS: usize = 24_000_000;

struct Frame {
    w: usize,
    h: usize,
    colour: Vec<[u8; 3]>,
    depth: Vec<f32>,
}

struct View<'a> {
    cam: &'a Camera,
    r: V3,
    u: V3,
    f: V3,
    sw: f64,
    sh: f64,
    aspect: f64,
}

impl View<'_> {
    /// Screen position (in drawing pixels) and depth along the view direction.
    fn project(&self, p: V3) -> Option<(f64, f64, f64)> {
        let rel = sub(p, self.cam.eye);
        let (x, y, z) = (dot(rel, self.r), dot(rel, self.u), dot(rel, self.f));
        match self.cam.projection {
            Projection::Orthographic => {
                let h = self.cam.ortho_height;
                Some((
                    (x / (h * self.aspect) + 0.5) * self.sw,
                    (0.5 - y / h) * self.sh,
                    z,
                ))
            }
            Projection::Perspective { fov_deg } => {
                if z <= self.cam.near * 0.5 {
                    return None;
                }
                let t = (fov_deg.to_radians() / 2.0).tan();
                // tan(fov / 2) is half the height at distance z, so the picture spans twice it
                Some((
                    (x / (2.0 * z * t * self.aspect) + 0.5) * self.sw,
                    (0.5 - y / (2.0 * z * t)) * self.sh,
                    z,
                ))
            }
        }
    }
}

fn normalise(v: V3) -> V3 {
    let n = dot(v, v).sqrt();
    if n < 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / n, v[1] / n, v[2] / n]
    }
}

fn scale3(v: V3, s: f64) -> V3 {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn shade(base: [u8; 3], n: V3, view: &View) -> [u8; 3] {
    // surfaces are lit from where the eye is, a little above and to one side,
    // with a weaker light from the other side so no face goes black
    let key = normalise(add3(
        add3(scale3(view.f, -0.8), scale3(view.u, 0.5)),
        scale3(view.r, -0.3),
    ));
    let fill = normalise(add3(
        add3(scale3(view.f, -0.6), scale3(view.u, -0.3)),
        scale3(view.r, 0.7),
    ));
    let mut n = normalise(n);
    if dot(n, view.f) > 0.0 {
        // seen from behind (an open surface): light the side that faces us
        n = scale3(n, -1.0);
    }
    let k = (0.28 + 0.62 * dot(n, key).max(0.0) + 0.25 * dot(n, fill).max(0.0)).min(1.0);
    [0, 1, 2].map(|i| (f64::from(base[i]) * k).round().clamp(0.0, 255.0) as u8)
}

fn triangle(frame: &mut Frame, view: &View, t: &crate::scene::Triangle) {
    let Some(a) = view.project(t.p[0]) else {
        return;
    };
    let Some(b) = view.project(t.p[1]) else {
        return;
    };
    let Some(c) = view.project(t.p[2]) else {
        return;
    };
    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if area.abs() < 1e-12 {
        return;
    }
    let x0 = a.0.min(b.0).min(c.0).floor().max(0.0) as usize;
    let x1 = (a.0.max(b.0).max(c.0).ceil().min(frame.w as f64 - 1.0)).max(0.0) as usize;
    let y0 = a.1.min(b.1).min(c.1).floor().max(0.0) as usize;
    let y1 = (a.1.max(b.1).max(c.1).ceil().min(frame.h as f64 - 1.0)).max(0.0) as usize;
    if a.0.max(b.0).max(c.0) < 0.0 || a.1.max(b.1).max(c.1) < 0.0 {
        return;
    }
    let perspective = matches!(view.cam.projection, Projection::Perspective { .. });
    let (wa, wb, wc) = (1.0 / a.2, 1.0 / b.2, 1.0 / c.2);
    for y in y0..=y1 {
        let py = y as f64 + 0.5;
        for x in x0..=x1 {
            let px = x as f64 + 0.5;
            let l0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / area;
            let l1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / area;
            let l2 = 1.0 - l0 - l1;
            const EPS: f64 = -1e-9;
            if l0 < EPS || l1 < EPS || l2 < EPS {
                continue;
            }
            let (b0, b1, b2) = if perspective {
                let s = l0 * wa + l1 * wb + l2 * wc;
                (l0 * wa / s, l1 * wb / s, l2 * wc / s)
            } else {
                (l0, l1, l2)
            };
            let z = (b0 * a.2 + b1 * b.2 + b2 * c.2) as f32;
            let i = y * frame.w + x;
            if z >= frame.depth[i] {
                continue;
            }
            frame.depth[i] = z;
            let n = [0, 1, 2].map(|k| b0 * t.n[0][k] + b1 * t.n[1][k] + b2 * t.n[2][k]);
            frame.colour[i] = shade(t.colour, n, view);
        }
    }
}

/// A square of drawing pixels, kept only where it is not behind a surface.
fn stamp(frame: &mut Frame, cx: f64, cy: f64, side: usize, z: f64, bias: f64, colour: [u8; 3]) {
    let half = side as f64 / 2.0;
    let (x0, x1) = (
        (cx - half).round() as i64,
        (cx - half).round() as i64 + side as i64,
    );
    let (y0, y1) = (
        (cy - half).round() as i64,
        (cy - half).round() as i64 + side as i64,
    );
    for y in y0.max(0)..y1.min(frame.h as i64) {
        for x in x0.max(0)..x1.min(frame.w as i64) {
            let i = y as usize * frame.w + x as usize;
            if (z - bias) as f32 <= frame.depth[i] {
                frame.colour[i] = colour;
            }
        }
    }
}

fn line(
    frame: &mut Frame,
    view: &View,
    points: &[V3],
    colour: [u8; 3],
    width_px: f64,
    ss: f64,
    bias: f64,
) {
    let side = ((width_px * ss).round() as usize).max(1);
    let projected: Vec<Option<(f64, f64, f64)>> = points.iter().map(|p| view.project(*p)).collect();
    for pair in projected.windows(2) {
        let (Some(a), Some(b)) = (pair[0], pair[1]) else {
            continue;
        };
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let steps = (len * 2.0).ceil().max(1.0) as usize;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            stamp(
                frame,
                a.0 + (b.0 - a.0) * t,
                a.1 + (b.1 - a.1) * t,
                side,
                a.2 + (b.2 - a.2) * t,
                bias,
                colour,
            );
        }
    }
}

fn marker(frame: &mut Frame, view: &View, m: &crate::scene::Marker, ss: f64, bias: f64) {
    let Some((cx, cy, z)) = view.project(m.at) else {
        return;
    };
    let r = (m.radius * ss).max(1.0);
    let (x0, x1) = ((cx - r).floor() as i64, (cx + r).ceil() as i64);
    let (y0, y1) = ((cy - r).floor() as i64, (cy + r).ceil() as i64);
    for y in y0.max(0)..=y1.min(frame.h as i64 - 1) {
        for x in x0.max(0)..=x1.min(frame.w as i64 - 1) {
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            if dx * dx + dy * dy <= r * r {
                let i = y as usize * frame.w + x as usize;
                if (z - bias) as f32 <= frame.depth[i] {
                    frame.colour[i] = m.colour;
                }
            }
        }
    }
}

fn fill_rect(frame: &mut Frame, x0: i64, y0: i64, x1: i64, y1: i64, colour: [u8; 3]) {
    for y in y0.max(0)..y1.min(frame.h as i64) {
        for x in x0.max(0)..x1.min(frame.w as i64) {
            frame.colour[y as usize * frame.w + x as usize] = colour;
        }
    }
}

fn label(frame: &mut Frame, view: &View, l: &crate::scene::Label, scale: usize, bias: f64) {
    let Some((ax, ay, az)) = view.project(l.at) else {
        return;
    };
    if l.depth_test {
        // hidden when something is in front of the point it names
        let (px, py) = (ax.floor(), ay.floor());
        if px < 0.0 || py < 0.0 || px >= frame.w as f64 || py >= frame.h as f64 {
            return;
        }
        if (az - bias) as f32 > frame.depth[py as usize * frame.w + px as usize] {
            return;
        }
    }
    let text_w = font::text_width(&l.text) * scale;
    if text_w == 0 {
        return;
    }
    let text_h = GLYPH_H * scale;
    // up and to the right of the point it names
    let x = ax.round() as i64 + (3 * scale) as i64;
    let y = ay.round() as i64 - (3 * scale) as i64 - text_h as i64;
    let pad = scale as i64;
    fill_rect(
        frame,
        x - pad,
        y - pad,
        x + text_w as i64 + pad,
        y + text_h as i64 + pad,
        [246, 246, 246],
    );
    let mut gx = x;
    for c in l.text.chars() {
        let Some(rows) = font::glyph(c) else { continue };
        for (ry, row) in rows.iter().enumerate() {
            for rx in 0..GLYPH_W {
                if row >> (GLYPH_W - 1 - rx) & 1 == 1 {
                    let (px, py) = (gx + (rx * scale) as i64, y + (ry * scale) as i64);
                    fill_rect(
                        frame,
                        px,
                        py,
                        px + scale as i64,
                        py + scale as i64,
                        l.colour,
                    );
                }
            }
        }
        gx += ((GLYPH_W + GAP) * scale) as i64;
    }
}

/// Draw a scene.
pub fn render(scene: &Scene, camera: &Camera, options: &Options) -> Result<Image, RenderError> {
    let (w, h, ss) = (options.width, options.height, options.supersample);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(RenderError(format!(
            "the image must be from 1 to {MAX_SIDE} pixels each way, not {w} x {h}"
        )));
    }
    if !(1..=4).contains(&ss) {
        return Err(RenderError("supersample must be from 1 to 4".to_owned()));
    }
    let (sw, sh) = ((w * ss) as usize, (h * ss) as usize);
    if sw * sh > MAX_WORK_PIXELS {
        return Err(RenderError(format!(
            "{w} x {h} is too large to draw; use a smaller image"
        )));
    }
    let (r, u, f) = camera.basis();
    let view = View {
        cam: camera,
        r,
        u,
        f,
        sw: sw as f64,
        sh: sh as f64,
        aspect: f64::from(w) / f64::from(h),
    };

    let mut frame = Frame {
        w: sw,
        h: sh,
        colour: Vec::with_capacity(sw * sh),
        depth: vec![f32::INFINITY; sw * sh],
    };
    for y in 0..sh {
        let t = y as f64 / (sh.max(2) - 1) as f64;
        let c = match options.background_bottom.filter(|_| options.gradient) {
            Some(bottom) => {
                let mix =
                    |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
                [0, 1, 2].map(|i| mix(options.background[i], bottom[i]))
            }
            None => {
                let k = if options.gradient {
                    1.0 - 0.14 * t
                } else {
                    1.0
                };
                options.background.map(|v| (f64::from(v) * k).round() as u8)
            }
        };
        frame.colour.extend(std::iter::repeat_n(c, sw));
    }

    for t in &scene.triangles {
        triangle(&mut frame, &view, t);
    }
    let bias = (camera.far - camera.near).abs() * 0.003;
    for l in &scene.lines {
        line(
            &mut frame,
            &view,
            &l.points,
            l.colour,
            l.width,
            f64::from(ss),
            bias,
        );
    }
    for m in &scene.markers {
        marker(&mut frame, &view, m, f64::from(ss), bias);
    }
    let scale = (options.label_scale.max(1) * ss) as usize;
    for l in &scene.labels {
        label(&mut frame, &view, l, scale, bias);
    }

    // average the drawing pixels down to the image's
    let n = ss * ss;
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let mut sum = [0u32; 3];
            for dy in 0..ss as usize {
                for dx in 0..ss as usize {
                    let c = frame.colour[(y * ss as usize + dy) * sw + x * ss as usize + dx];
                    for k in 0..3 {
                        sum[k] += u32::from(c[k]);
                    }
                }
            }
            rgb.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
    Ok(Image {
        width: w,
        height: h,
        rgb,
    })
}
