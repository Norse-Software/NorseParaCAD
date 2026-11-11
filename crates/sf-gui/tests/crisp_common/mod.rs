//! A drawing device on the processor for tests: it takes what egui has tessellated (triangles with
//! a texture and a colour per corner) and fills the pixels, so a test can look at the picture the
//! window would show and measure it, without a card, a driver or a window.
//!
//! What it copies from egui's own renderer: a pixel belongs to the triangle that covers its centre
//! (the top-left rule for the pixels exactly on an edge, so a quad drawn as two triangles is not
//! blended twice along its diagonal), the texture is sampled bilinearly at the centre of the
//! pixel (nearest when the texture asks for it), the colour of a corner multiplies the texel, and
//! the result is blended over what is there as premultiplied colour in gamma space. Only the
//! scissor rectangle, the triangle fill and this blending are in it; no dithering.
#![allow(dead_code)]

use std::collections::HashMap;

use eframe::egui::epaint::Primitive;
use eframe::egui::{self, Color32, ImageData, TextureFilter, TextureId, TexturesDelta};
use egui_kittest::TestRenderer;

struct Tex {
    size: [usize; 2],
    pixels: Vec<Color32>,
    nearest: bool,
}

#[derive(Default)]
pub struct CpuRenderer {
    textures: HashMap<TextureId, Tex>,
}

fn sample(t: &Tex, u: f64, v: f64) -> [f64; 4] {
    let [w, h] = t.size;
    let at = |x: i64, y: i64| -> [f64; 4] {
        let x = x.clamp(0, w as i64 - 1) as usize;
        let y = y.clamp(0, h as i64 - 1) as usize;
        let c = t.pixels[y * w + x];
        [
            f64::from(c.r()),
            f64::from(c.g()),
            f64::from(c.b()),
            f64::from(c.a()),
        ]
    };
    let (x, y) = (u * w as f64, v * h as f64);
    if t.nearest {
        return at(x.floor() as i64, y.floor() as i64);
    }
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (a, b, c, d) = (
        at(x0, y0),
        at(x0 + 1, y0),
        at(x0, y0 + 1),
        at(x0 + 1, y0 + 1),
    );
    let mut out = [0.0; 4];
    for i in 0..4 {
        out[i] =
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy;
    }
    out
}

impl TestRenderer for CpuRenderer {
    fn handle_delta(&mut self, delta: &mut TexturesDelta) {
        let mut delta = std::mem::take(delta);
        for (id, ds) in &delta.set {
            for d in ds {
                let ImageData::Color(img) = &d.image;
                let nearest = d.options.magnification == TextureFilter::Nearest;
                match d.pos {
                    None => {
                        self.textures.insert(
                            *id,
                            Tex {
                                size: img.size,
                                pixels: img.pixels.clone(),
                                nearest,
                            },
                        );
                    }
                    Some([px, py]) => {
                        if let Some(t) = self.textures.get_mut(id) {
                            for y in 0..img.size[1] {
                                for x in 0..img.size[0] {
                                    t.pixels[(py + y) * t.size[0] + px + x] =
                                        img.pixels[y * img.size[0] + x];
                                }
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
        delta.clear();
    }

    fn render(
        &mut self,
        ctx: &egui::Context,
        output: &egui::FullOutput,
    ) -> Result<image::RgbaImage, String> {
        let ppp = f64::from(output.pixels_per_point);
        let screen = ctx.content_rect();
        let (w, h) = (
            (f64::from(screen.width()) * ppp).round() as usize,
            (f64::from(screen.height()) * ppp).round() as usize,
        );
        let ground = ctx.global_style().visuals.panel_fill;
        let mut buf = vec![
            [
                f64::from(ground.r()),
                f64::from(ground.g()),
                f64::from(ground.b()),
                255.0
            ];
            w * h
        ];
        for prim in ctx.tessellate(output.shapes.clone(), output.pixels_per_point) {
            let Primitive::Mesh(mesh) = &prim.primitive else {
                continue;
            };
            let tex = self.textures.get(&mesh.texture_id);
            let clip = prim.clip_rect;
            let (cx0, cy0) = (
                ((f64::from(clip.min.x) * ppp).round().max(0.0)) as usize,
                ((f64::from(clip.min.y) * ppp).round().max(0.0)) as usize,
            );
            let (cx1, cy1) = (
                ((f64::from(clip.max.x) * ppp).round() as usize).min(w),
                ((f64::from(clip.max.y) * ppp).round() as usize).min(h),
            );
            for tri in mesh.indices.as_chunks::<3>().0 {
                let v = [
                    mesh.vertices[tri[0] as usize],
                    mesh.vertices[tri[1] as usize],
                    mesh.vertices[tri[2] as usize],
                ];
                let p = |i: usize| (f64::from(v[i].pos.x) * ppp, f64::from(v[i].pos.y) * ppp);
                let (mut a, mut b, mut c) = (p(0), p(1), p(2));
                let (mut va, mut vb, mut vc) = (v[0], v[1], v[2]);
                let edge = |u: (f64, f64), v: (f64, f64), q: (f64, f64)| {
                    (v.0 - u.0) * (q.1 - u.1) - (v.1 - u.1) * (q.0 - u.0)
                };
                let area = edge(a, b, c);
                if area == 0.0 {
                    continue;
                }
                if area < 0.0 {
                    std::mem::swap(&mut b, &mut c);
                    std::mem::swap(&mut vb, &mut vc);
                }
                let area = edge(a, b, c);
                // the pixels exactly on an edge go to one of the two triangles that share it
                let owns = |u: (f64, f64), v: (f64, f64)| {
                    let (dx, dy) = (v.0 - u.0, v.1 - u.1);
                    dy < 0.0 || (dy == 0.0 && dx < 0.0)
                };
                let (own0, own1, own2) = (owns(b, c), owns(c, a), owns(a, b));
                let x0 = (a.0.min(b.0).min(c.0).floor().max(cx0 as f64)) as usize;
                let x1 = (a.0.max(b.0).max(c.0).ceil().min(cx1 as f64)) as usize;
                let y0 = (a.1.min(b.1).min(c.1).floor().max(cy0 as f64)) as usize;
                let y1 = (a.1.max(b.1).max(c.1).ceil().min(cy1 as f64)) as usize;
                let _ = &mut a;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let q = (x as f64 + 0.5, y as f64 + 0.5);
                        let (w0, w1, w2) = (edge(b, c, q), edge(c, a, q), edge(a, b, q));
                        let inside = |w: f64, own: bool| w > 0.0 || (w == 0.0 && own);
                        if !(inside(w0, own0) && inside(w1, own1) && inside(w2, own2)) {
                            continue;
                        }
                        let (l0, l1, l2) = (w0 / area, w1 / area, w2 / area);
                        let u = l0 * f64::from(va.uv.x)
                            + l1 * f64::from(vb.uv.x)
                            + l2 * f64::from(vc.uv.x);
                        let vv = l0 * f64::from(va.uv.y)
                            + l1 * f64::from(vb.uv.y)
                            + l2 * f64::from(vc.uv.y);
                        let col = |f: &dyn Fn(Color32) -> u8| {
                            l0 * f64::from(f(va.color))
                                + l1 * f64::from(f(vb.color))
                                + l2 * f64::from(f(vc.color))
                        };
                        let vcol = [
                            col(&|c| c.r()),
                            col(&|c| c.g()),
                            col(&|c| c.b()),
                            col(&|c| c.a()),
                        ];
                        let t = tex.map_or([255.0; 4], |t| sample(t, u, vv));
                        let src: Vec<f64> = (0..4).map(|i| t[i] * vcol[i] / 255.0).collect();
                        let dst = &mut buf[y * w + x];
                        let k = 1.0 - src[3] / 255.0;
                        for i in 0..4 {
                            dst[i] = src[i] + dst[i] * k;
                        }
                    }
                }
                let _ = (&mut va,);
            }
        }
        let mut img = image::RgbaImage::new(w as u32, h as u32);
        for (i, px) in buf.iter().enumerate() {
            let c = |v: f64| v.round().clamp(0.0, 255.0) as u8;
            img.put_pixel(
                (i % w) as u32,
                (i / w) as u32,
                image::Rgba([c(px[0]), c(px[1]), c(px[2]), 255]),
            );
        }
        Ok(img)
    }
}

// ---------------------------------------------------------------- measuring

/// How sharp the edges in a region are, on the lightness of the pixels scaled so that the ground
/// is 0 and the ink is 1.
#[derive(Debug, Clone, Copy)]
pub struct Sharpness {
    /// Over every step from a pixel to its right neighbour (and below): the sum of the squares of
    /// the steps over the sum of the steps. 1.0 when every edge is one clean step from ground to
    /// ink, 0.5 when each is spread over two pixels, and so on. 0 with no edges at all.
    pub acuity: f64,
    /// Of the pixels that carry ink at all (more than 5 % of the way to the ink colour), the share
    /// that are fully ink (more than 95 %): the heart of a stem against its soft rim.
    pub solid: f64,
    /// Of the pixels that carry ink at all, how far towards the ink colour they are on average
    /// (0 to 1): a thin letter is made of pale pixels, a well-drawn stem of dark ones.
    pub strength: f64,
}

fn lightness(p: &image::Rgba<u8>) -> f64 {
    let c = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * c(p[0]) + 0.7152 * c(p[1]) + 0.0722 * c(p[2])
}

/// Measure the rectangle `[x0, x1) x [y0, y1)` of the picture. `ground` and `ink` are the two
/// colours the text is drawn in and over (every pixel is placed between their lightnesses).
pub fn sharpness(
    img: &image::RgbaImage,
    region: [u32; 4],
    ground: Color32,
    ink: Color32,
) -> Sharpness {
    let l = |c: Color32| lightness(&image::Rgba([c.r(), c.g(), c.b(), 255]));
    let (lg, li) = (l(ground), l(ink));
    let [x0, y0, x1, y1] = region;
    let t = |x: u32, y: u32| ((lightness(img.get_pixel(x, y)) - lg) / (li - lg)).clamp(0.0, 1.0);
    let (mut sum, mut sum_sq) = (0.0, 0.0);
    let (mut inked, mut solid) = (0usize, 0usize);
    let mut ink_sum = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let here = t(x, y);
            if here > 0.05 {
                inked += 1;
                ink_sum += here;
                if here > 0.95 {
                    solid += 1;
                }
            }
            if x + 1 < x1 {
                let g = (t(x + 1, y) - here).abs();
                sum += g;
                sum_sq += g * g;
            }
            if y + 1 < y1 {
                let g = (t(x, y + 1) - here).abs();
                sum += g;
                sum_sq += g * g;
            }
        }
    }
    Sharpness {
        acuity: if sum > 0.0 { sum_sq / sum } else { 0.0 },
        solid: if inked > 0 {
            solid as f64 / inked as f64
        } else {
            0.0
        },
        strength: if inked > 0 {
            ink_sum / inked as f64
        } else {
            0.0
        },
    }
}
