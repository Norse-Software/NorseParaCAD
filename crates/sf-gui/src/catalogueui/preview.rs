//! The picture of the chosen part in the catalogue window: a schematic in the manner of a
//! dimension drawing (outlines, thin thread and root lines, dashed hidden edges, chain centre
//! lines and a few dimensions), drawn from the numbers `catalog.dimensions` answered for the size
//! or the parameters chosen. It changes with them: an M8 x 30 bolt is drawn 30 long, a gear of 40
//! teeth has 40.
//!
//! Why a schematic and not the part drawn by the 3D renderer: before "Make a part" the part does
//! not exist in the session (no mesh to draw), and the 3D view draws through wgpu on the graphics
//! card; a second device for thumbnails (in the tests a software Vulkan device, of which two in
//! one process can crash) is neither cheap nor safe. The schematic is a few hundred painted lines,
//! made again each frame from the answer that is kept (no texture, nothing to cache or free).
//!
//! Colours are the theme's tokens only: the plate is `well` (the ground of fields and preview
//! plates) with the `border` hairline, outlines `text`, thin lines `text_muted`, centre and
//! dimension lines `accent`, a cut section `accent_soft`, the numbers `text`.

use std::f32::consts::{PI, TAU};

use eframe::egui::{
    Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use serde_json::Value;

use super::KindRow;
use crate::theme::{self, Tokens, radius, space, stroke, text};

/// The kinds of line of the drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ink {
    /// A visible edge.
    Outline,
    /// A thread's root, a ring seen edge on, a back strand of a spring.
    Thin,
    /// An edge behind the material (dashed).
    Hidden,
    /// An axis or a pitch circle (long dash, dot).
    Centre,
}

#[derive(Clone, Debug)]
enum Item {
    Line(Pos2, Pos2, Ink),
    Poly(Vec<Pos2>, bool, Ink),
    Circle(Pos2, f32, Ink),
    /// An arc about a centre, from one angle to another (radians, y down).
    Arc(Pos2, f32, f32, f32, Ink),
    /// A rectangle of a cut section, filled (`ground`: filled with the plate's colour instead,
    /// for the hole in a tube).
    FillRect(Rect, bool),
    FillCircle(Pos2, f32, bool),
    /// A wire of a spring between two points, as thick as the wire (front: drawn in the outline
    /// ink, else thin).
    Strand(Pos2, Pos2, f32, bool),
    Dim(Dim),
}

/// A dimension: the distance from `a` to `b` along x (`horizontal`) or y, its line at `at` (mm,
/// across the measured direction) moved `off` points further out, its words in the middle.
#[derive(Clone, Debug)]
struct Dim {
    a: Pos2,
    b: Pos2,
    horizontal: bool,
    at: f32,
    off: f32,
    words: String,
}

/// One view of the part (a side view, an end view), in millimetres, y down.
#[derive(Clone, Debug, Default)]
pub struct View {
    items: Vec<Item>,
    bounds: Option<Rect>,
}

impl View {
    fn grow(&mut self, p: Pos2) {
        self.bounds = Some(match self.bounds {
            Some(b) => b.union(Rect::from_min_max(p, p)),
            None => Rect::from_min_max(p, p),
        });
    }
    fn line(&mut self, a: Pos2, b: Pos2, ink: Ink) {
        self.grow(a);
        self.grow(b);
        self.items.push(Item::Line(a, b, ink));
    }
    fn poly(&mut self, pts: Vec<Pos2>, closed: bool, ink: Ink) {
        for p in &pts {
            self.grow(*p);
        }
        self.items.push(Item::Poly(pts, closed, ink));
    }
    fn rect(&mut self, r: Rect, ink: Ink) {
        self.poly(
            vec![
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ],
            true,
            ink,
        );
    }
    fn circle(&mut self, c: Pos2, r: f32, ink: Ink) {
        self.grow(c - Vec2::splat(r));
        self.grow(c + Vec2::splat(r));
        self.items.push(Item::Circle(c, r, ink));
    }
    fn arc(&mut self, c: Pos2, r: f32, from: f32, to: f32, ink: Ink) {
        self.grow(c - Vec2::splat(r));
        self.grow(c + Vec2::splat(r));
        self.items.push(Item::Arc(c, r, from, to, ink));
    }
    fn fill_rect(&mut self, r: Rect) {
        self.grow(r.min);
        self.grow(r.max);
        self.items.push(Item::FillRect(r, false));
    }
    fn hole_rect(&mut self, r: Rect) {
        self.items.push(Item::FillRect(r, true));
    }
    fn fill_circle(&mut self, c: Pos2, r: f32, ground: bool) {
        self.grow(c - Vec2::splat(r));
        self.grow(c + Vec2::splat(r));
        self.items.push(Item::FillCircle(c, r, ground));
    }
    fn strand(&mut self, a: Pos2, b: Pos2, w: f32, front: bool) {
        self.grow(a);
        self.grow(b);
        self.items.push(Item::Strand(a, b, w, front));
    }
    /// A centre line through the view, a little longer than what it crosses.
    fn axis_x(&mut self, y: f32, x0: f32, x1: f32) {
        let over = (x1 - x0).abs() * 0.06;
        self.items.push(Item::Line(
            pos2(x0 - over, y),
            pos2(x1 + over, y),
            Ink::Centre,
        ));
    }
    fn axis_y(&mut self, x: f32, y0: f32, y1: f32) {
        let over = (y1 - y0).abs() * 0.06;
        self.items.push(Item::Line(
            pos2(x, y0 - over),
            pos2(x, y1 + over),
            Ink::Centre,
        ));
    }
    /// The cross of centre lines of a round view of radius `r` about `c`.
    fn cross(&mut self, c: Pos2, r: f32) {
        self.axis_x(c.y, c.x - r, c.x + r);
        self.axis_y(c.x, c.y - r, c.y + r);
    }
    /// A dimension along x from `x0` to `x1`, measured at height `y` (its line under it when
    /// `off` is positive, over it when negative).
    fn dim_x(&mut self, x0: f32, x1: f32, y: f32, off: f32, words: String) {
        self.items.push(Item::Dim(Dim {
            a: pos2(x0, y),
            b: pos2(x1, y),
            horizontal: true,
            at: y,
            off,
            words,
        }));
    }
    /// A dimension along y from `y0` to `y1`, measured at `x` (its line right of it when `off` is
    /// positive).
    fn dim_y(&mut self, y0: f32, y1: f32, x: f32, off: f32, words: String) {
        self.items.push(Item::Dim(Dim {
            a: pos2(x, y0),
            b: pos2(x, y1),
            horizontal: false,
            at: x,
            off,
            words,
        }));
    }
}

/// A number of the read-out: `dimensions.<key>`.
fn dim(r: &Value, key: &str) -> Option<f32> {
    r["dimensions"][key]
        .as_f64()
        .map(|x| x as f32)
        .filter(|x| x.is_finite() && *x > 0.0)
}

/// A parameter of a kind made from parameters: `values.<key>`.
fn param(r: &Value, key: &str) -> Option<f32> {
    r["values"][key]
        .as_f64()
        .map(|x| x as f32)
        .filter(|x| x.is_finite() && *x > 0.0)
}

/// A number that follows from the parameters: `results.<key>.value`.
fn result(r: &Value, key: &str) -> Option<f32> {
    r["results"][key]["value"]
        .as_f64()
        .map(|x| x as f32)
        .filter(|x| x.is_finite() && *x > 0.0)
}

/// A length as the dimensions write it: `30`, `5.3`.
fn mm(x: f32) -> String {
    super::num((f64::from(x) * 100.0).round() / 100.0)
}

fn dia(x: f32) -> String {
    format!("\u{d8}{}", mm(x))
}

/// The views of the part a read-out describes, or none for a kind there is no schematic of.
pub fn views(k: &KindRow, r: &Value) -> Vec<View> {
    let out = if k.generator {
        match k.id.as_str() {
            "spur_gear" | "helical_gear" | "sprocket" => gear(k, r),
            "internal_gear" => internal_gear(r),
            "rack" => rack(r),
            "compression_spring" | "extension_spring" | "torsion_spring" => spring(&k.id, r),
            _ => None,
        }
    } else {
        match k.group.as_str() {
            "Bolts" | "Screws" if dim(r, "k").is_some() => headed(k, r),
            "Bolts" | "Screws" => headless(k, r),
            "Nuts" => nut(k, r),
            "Washers" => washer(r),
            "Bearings" => bearing(r),
            "Rings" => ring(k, r),
            "Seals" if k.id == "iso6194" => shaft_seal(r),
            "Seals" => o_ring(r),
            "Pins" => pin(r),
            "Keys" => key(r),
            "Profiles" => section(k, r),
            _ => None,
        }
    };
    out.unwrap_or_default()
}

/// The size a fastener's thread is named by (`M8`), or the diameter.
fn thread_words(r: &Value, d: f32) -> String {
    r["thread"].as_str().map_or_else(|| dia(d), str::to_owned)
}

/// The corners of a hexagon `e` across the corners about `c`, two corners up and down (its flats
/// stand upright, `e * cos 30` apart).
fn hexagon(c: Pos2, e: f32) -> Vec<Pos2> {
    (0..6)
        .map(|i| {
            let a = PI / 2.0 + i as f32 * PI / 3.0;
            c + vec2(a.cos(), a.sin()) * (e / 2.0)
        })
        .collect()
}

/// A threaded shank from `x0` to `x1`, `d` across, the chamfer `c` at the ends chosen, threaded
/// over `threads` (from, to) with its root lines at the minor diameter and the thread end lines.
fn shank(
    v: &mut View,
    x0: f32,
    x1: f32,
    d: f32,
    pitch: f32,
    chamfer: (bool, bool),
    threads: &[(f32, f32)],
) {
    let r = d / 2.0;
    let c = pitch.min(d * 0.15).min((x1 - x0) * 0.2);
    let (c0, c1) = (
        if chamfer.0 { c } else { 0.0 },
        if chamfer.1 { c } else { 0.0 },
    );
    let mut pts = vec![pos2(x0 + c0, -r), pos2(x1 - c1, -r)];
    if c1 > 0.0 {
        pts.push(pos2(x1, -r + c1));
        pts.push(pos2(x1, r - c1));
    }
    pts.push(pos2(x1 - c1, r));
    pts.push(pos2(x0 + c0, r));
    if c0 > 0.0 {
        pts.push(pos2(x0, r - c0));
        pts.push(pos2(x0, -r + c0));
    }
    v.poly(pts, true, Ink::Outline);
    if c0 > 0.0 {
        v.line(pos2(x0 + c0, -r), pos2(x0 + c0, r), Ink::Thin);
    }
    if c1 > 0.0 {
        v.line(pos2(x1 - c1, -r), pos2(x1 - c1, r), Ink::Thin);
    }
    let minor = (r - 0.6134 * pitch).max(r * 0.6);
    for &(a, b) in threads {
        let (a, b) = (a.max(x0), b.min(x1));
        if b - a <= 0.0 {
            continue;
        }
        for y in [-minor, minor] {
            v.line(pos2(a, y), pos2(b, y), Ink::Thin);
        }
        // the end of a thread that stops on the shank is a full line across it
        for e in [a, b] {
            if e > x0 + c0 + 1e-3 && e < x1 - c1 - 1e-3 {
                v.line(pos2(e, -r), pos2(e, r), Ink::Outline);
            }
        }
    }
}

/// A bolt or a screw with a head: the end view of the head and the side view (head at the left).
fn headed(k: &KindRow, r: &Value) -> Option<Vec<View>> {
    let d = dim(r, "d")?;
    let kh = dim(r, "k")?;
    let pitch = dim(r, "pitch").unwrap_or(d * 0.15);
    let len = r["length"].as_f64().map_or(4.0 * d, |l| l as f32).max(d);
    let tl = r["thread_length"]
        .as_f64()
        .map_or(len, |l| l as f32)
        .min(len);
    let hex = matches!(k.id.as_str(), "iso4017" | "iso4014") || dim(r, "e").is_some();
    let e = dim(r, "e").or_else(|| dim(r, "s").map(|s| s * 2.0 / 3f32.sqrt()));
    let head = if hex {
        e.unwrap_or(d * 1.8)
    } else {
        dim(r, "dk").unwrap_or(d * 1.6)
    };
    let (hr, socket, slot) = (head / 2.0, dim(r, "s"), dim(r, "n"));
    let depth = dim(r, "t").unwrap_or(kh * 0.5).min(kh * 0.9);

    // the end view of the head
    let mut end = View::default();
    let c = pos2(0.0, 0.0);
    if hex {
        end.poly(hexagon(c, head), true, Ink::Outline);
        if let Some(s) = socket {
            end.circle(c, s * 0.48, Ink::Thin);
            end.dim_x(-s / 2.0, s / 2.0, hr, 14.0, mm(s));
        }
    } else {
        end.circle(c, hr, Ink::Outline);
        if let Some(n) = slot {
            end.rect(
                Rect::from_center_size(c, vec2(head * 0.92, n)),
                Ink::Outline,
            );
        } else if let Some(s) = socket {
            end.poly(hexagon(c, s * 2.0 / 3f32.sqrt()), true, Ink::Outline);
        }
        end.dim_x(-hr, hr, hr, 14.0, dia(head));
    }
    end.cross(c, hr);

    // the side view: the head from -k to 0, the shank from 0 to the length
    let mut side = View::default();
    match k.id.as_str() {
        "iso10642" => {
            let r0 = d / 2.0;
            side.poly(
                vec![pos2(-kh, -hr), pos2(0.0, -r0), pos2(0.0, r0), pos2(-kh, hr)],
                true,
                Ink::Outline,
            );
        }
        "iso7380-1" | "iso1580" => {
            // a dome: the button head round, the pan head flatter on top
            let p = if k.id == "iso1580" { 0.35 } else { 0.8 };
            let pts: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = -PI / 2.0 + PI * i as f32 / 24.0;
                    pos2(-kh * a.cos().max(0.0).powf(p), hr * a.sin())
                })
                .collect();
            side.poly(pts, true, Ink::Outline);
        }
        _ => {
            side.rect(
                Rect::from_min_max(pos2(-kh, -hr), pos2(0.0, hr)),
                Ink::Outline,
            );
            if hex {
                for y in [-hr / 2.0, hr / 2.0] {
                    side.line(pos2(-kh, y), pos2(0.0, y), Ink::Outline);
                }
            }
        }
    }
    if let Some(n) = slot {
        side.rect(
            Rect::from_min_max(pos2(-kh, -n / 2.0), pos2(-kh + depth, n / 2.0)),
            Ink::Thin,
        );
    } else if !hex && let Some(s) = socket {
        let w = s / 2.0;
        let x0 = if k.id == "iso7380-1" { -kh * 0.75 } else { -kh };
        side.rect(
            Rect::from_min_max(pos2(x0, -w), pos2(x0 + depth, w)),
            Ink::Hidden,
        );
    }
    shank(
        &mut side,
        0.0,
        len,
        d,
        pitch,
        (false, true),
        &[(len - tl, len)],
    );
    side.axis_x(0.0, -kh, len);
    side.dim_x(-kh, 0.0, hr, 14.0, mm(kh));
    side.dim_x(0.0, len, hr, 14.0, mm(len));
    side.dim_y(-d / 2.0, d / 2.0, len, 16.0, thread_words(r, d));
    Some(vec![end, side])
}

/// A stud, a threaded rod or a set screw: the side view.
fn headless(k: &KindRow, r: &Value) -> Option<Vec<View>> {
    let d = dim(r, "d")?;
    let pitch = dim(r, "pitch").unwrap_or(d * 0.15);
    let len = r["length"].as_f64().map_or(4.0 * d, |l| l as f32).max(d);
    let mut v = View::default();
    let threads = match (dim(r, "bm"), r["thread_length"].as_f64()) {
        // a stud: the metal end at the left, the nut end at the right
        (Some(bm), Some(b)) => vec![(0.0, bm), (len - b as f32, len)],
        (Some(bm), None) => vec![(0.0, bm), (len - 2.0 * d, len)],
        _ => vec![(0.0, len)],
    };
    shank(&mut v, 0.0, len, d, pitch, (true, true), &threads);
    if let (Some(s), Some(t)) = (dim(r, "s"), dim(r, "t")) {
        // the hexagon socket of a set screw, behind its end
        v.rect(
            Rect::from_min_max(pos2(0.0, -s / 2.0), pos2(t.min(len * 0.6), s / 2.0)),
            Ink::Hidden,
        );
    }
    if let Some(dp) = dim(r, "dp") {
        // the point: flat, or the cup hollowed into it
        if k.id == "iso4029" {
            let cup = (dp * 0.35).min(len * 0.1);
            v.poly(
                vec![
                    pos2(len, -dp / 2.0),
                    pos2(len - cup, 0.0),
                    pos2(len, dp / 2.0),
                ],
                false,
                Ink::Hidden,
            );
        }
    }
    v.axis_x(0.0, 0.0, len);
    v.dim_x(0.0, len, d / 2.0, 14.0, mm(len));
    v.dim_y(-d / 2.0, d / 2.0, len, 16.0, thread_words(r, d));
    Some(vec![v])
}

/// The thread of a tapped hole seen end on: the minor diameter whole, the major as three
/// quarters of a thin circle.
fn tapped(v: &mut View, c: Pos2, d: f32, pitch: f32) {
    let minor = (d / 2.0 - 0.6134 * pitch).max(d * 0.3);
    v.circle(c, minor, Ink::Outline);
    v.arc(c, d / 2.0, 0.0, 1.5 * PI, Ink::Thin);
}

/// A nut: the end view (hexagon, the tapped hole) and the side view.
fn nut(k: &KindRow, r: &Value) -> Option<Vec<View>> {
    let d = dim(r, "d")?;
    let s = dim(r, "s")?;
    let m = dim(r, "m").unwrap_or(0.8 * d);
    let pitch = dim(r, "pitch").unwrap_or(d * 0.15);
    let e = dim(r, "e").unwrap_or(s * 2.0 / 3f32.sqrt());
    let flange = dim(r, "dc").zip(dim(r, "c"));
    let c = pos2(0.0, 0.0);
    let mut end = View::default();
    if let Some((dc, _)) = flange {
        end.circle(c, dc / 2.0, Ink::Outline);
    }
    end.poly(hexagon(c, e), true, Ink::Outline);
    tapped(&mut end, c, d, pitch);
    end.cross(c, e / 2.0);
    end.dim_x(
        -s / 2.0,
        s / 2.0,
        flange.map_or(e / 2.0, |(dc, _)| dc / 2.0),
        14.0,
        mm(s),
    );

    let mut side = View::default();
    let hex_w = flange.map_or(m, |(_, fc)| (m - fc).max(m * 0.5));
    let er = e / 2.0;
    side.rect(
        Rect::from_min_max(pos2(0.0, -er), pos2(hex_w, er)),
        Ink::Outline,
    );
    for y in [-er / 2.0, er / 2.0] {
        side.line(pos2(0.0, y), pos2(hex_w, y), Ink::Outline);
    }
    if let Some((dc, _)) = flange {
        side.rect(
            Rect::from_min_max(pos2(hex_w, -dc / 2.0), pos2(m, dc / 2.0)),
            Ink::Outline,
        );
    }
    if k.id == "iso7040" {
        // the ring of the insert at the top of the nut
        side.line(pos2(hex_w * 0.72, -er), pos2(hex_w * 0.72, er), Ink::Thin);
    }
    for y in [-d / 2.0, d / 2.0] {
        side.line(pos2(0.0, y), pos2(m, y), Ink::Hidden);
    }
    side.axis_x(0.0, 0.0, m);
    let low = flange.map_or(er, |(dc, _)| dc / 2.0);
    side.dim_x(0.0, m, low, 14.0, mm(m));
    side.dim_y(-d / 2.0, d / 2.0, m, 16.0, thread_words(r, d));
    Some(vec![end, side])
}

/// A washer: the end view (two circles) and the side view, cut across.
fn washer(r: &Value) -> Option<Vec<View>> {
    let d1 = dim(r, "d1")?;
    let d2 = dim(r, "d2")?;
    let h = dim(r, "h").unwrap_or(d2 * 0.1);
    let c = pos2(0.0, 0.0);
    let mut end = View::default();
    end.circle(c, d2 / 2.0, Ink::Outline);
    end.circle(c, d1 / 2.0, Ink::Outline);
    end.cross(c, d2 / 2.0);
    end.dim_x(-d2 / 2.0, d2 / 2.0, d2 / 2.0, 14.0, dia(d2));
    end.dim_x(-d1 / 2.0, d1 / 2.0, -d2 / 2.0, -14.0, dia(d1));
    let mut side = View::default();
    for (a, b) in [(-d2 / 2.0, -d1 / 2.0), (d1 / 2.0, d2 / 2.0)] {
        let cut = Rect::from_min_max(pos2(0.0, a), pos2(h, b));
        side.fill_rect(cut);
        side.rect(cut, Ink::Outline);
    }
    side.axis_x(0.0, 0.0, h);
    side.dim_x(0.0, h, d2 / 2.0, 14.0, mm(h));
    Some(vec![end, side])
}

/// A ball bearing: the end view (the rings and the balls) and the side view.
fn bearing(r: &Value) -> Option<Vec<View>> {
    let d = dim(r, "d")?;
    let big = dim(r, "D")?;
    let b = dim(r, "B")
        .or_else(|| dim(r, "T"))
        .unwrap_or((big - d) * 0.5);
    let c = pos2(0.0, 0.0);
    let gap = (big - d) / 2.0;
    let (inner, outer) = (d / 2.0 + gap * 0.3, big / 2.0 - gap * 0.3);
    let pitch_r = (big + d) / 4.0;
    let ball = gap * 0.28;
    let mut end = View::default();
    for (rr, ink) in [
        (big / 2.0, Ink::Outline),
        (outer, Ink::Thin),
        (inner, Ink::Thin),
        (d / 2.0, Ink::Outline),
    ] {
        end.circle(c, rr, ink);
    }
    let n = ((TAU * pitch_r) / (ball * 2.6)).floor().clamp(5.0, 24.0) as usize;
    for i in 0..n {
        let a = i as f32 * TAU / n as f32;
        end.circle(c + vec2(a.cos(), a.sin()) * pitch_r, ball, Ink::Outline);
    }
    end.cross(c, big / 2.0);
    end.dim_x(-d / 2.0, d / 2.0, big / 2.0, 14.0, dia(d));
    let mut side = View::default();
    side.rect(
        Rect::from_min_max(pos2(0.0, -big / 2.0), pos2(b, big / 2.0)),
        Ink::Outline,
    );
    for y in [-outer, -inner, inner, outer] {
        side.line(pos2(0.0, y), pos2(b, y), Ink::Thin);
    }
    for y in [-d / 2.0, d / 2.0] {
        side.line(pos2(0.0, y), pos2(b, y), Ink::Hidden);
    }
    side.axis_x(0.0, 0.0, b);
    side.dim_x(0.0, b, big / 2.0, 14.0, mm(b));
    side.dim_y(-big / 2.0, big / 2.0, b, 16.0, dia(big));
    Some(vec![end, side])
}

/// A retaining ring: open at the top, with its two lug holes; on a shaft (DIN 471) or in a bore
/// (DIN 472).
fn ring(k: &KindRow, r: &Value) -> Option<Vec<View>> {
    let d3 = dim(r, "d3").or_else(|| dim(r, "d1"))?;
    let b = dim(r, "b").unwrap_or(d3 * 0.1);
    let s = dim(r, "s").unwrap_or(b * 0.4);
    let (ri, ro) = if k.id == "din472" {
        (d3 / 2.0 - b, d3 / 2.0)
    } else {
        (d3 / 2.0, d3 / 2.0 + b)
    };
    let c = pos2(0.0, 0.0);
    let gap = 0.32;
    let (from, to) = (-PI / 2.0 + gap, -PI / 2.0 + TAU - gap);
    let steps = 48;
    let mut pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            c + vec2(a.cos(), a.sin()) * ro
        })
        .collect();
    pts.extend((0..=steps).rev().map(|i| {
        let a = from + (to - from) * i as f32 / steps as f32;
        c + vec2(a.cos(), a.sin()) * ri
    }));
    let mut end = View::default();
    end.poly(pts, true, Ink::Outline);
    for a in [from + 0.22, to - 0.22] {
        end.circle(
            c + vec2(a.cos(), a.sin()) * ((ri + ro) / 2.0),
            b * 0.22,
            Ink::Outline,
        );
    }
    end.cross(c, ro);
    end.dim_x(-d3 / 2.0, d3 / 2.0, ro, 14.0, dia(d3));
    let mut side = View::default();
    for (a, bb) in [(-ro, -ri), (ri, ro)] {
        let cut = Rect::from_min_max(pos2(0.0, a), pos2(s, bb));
        side.fill_rect(cut);
        side.rect(cut, Ink::Outline);
    }
    side.axis_x(0.0, 0.0, s);
    side.dim_x(0.0, s, ro, 14.0, mm(s));
    Some(vec![end, side])
}

/// An O-ring: the end view and its cross-section.
fn o_ring(r: &Value) -> Option<Vec<View>> {
    let d1 = dim(r, "d1")?;
    let cs = dim(r, "d2")?;
    let c = pos2(0.0, 0.0);
    let mut end = View::default();
    end.circle(c, d1 / 2.0 + cs, Ink::Outline);
    end.circle(c, d1 / 2.0, Ink::Outline);
    end.circle(c, d1 / 2.0 + cs / 2.0, Ink::Centre);
    end.cross(c, d1 / 2.0 + cs);
    end.dim_x(-d1 / 2.0, d1 / 2.0, d1 / 2.0 + cs, 14.0, dia(d1));
    let mut cut = View::default();
    let y = d1 / 2.0 + cs / 2.0;
    for yy in [-y, y] {
        cut.fill_circle(pos2(0.0, yy), cs / 2.0, false);
        cut.circle(pos2(0.0, yy), cs / 2.0, Ink::Outline);
    }
    cut.axis_x(0.0, -cs / 2.0, cs / 2.0);
    cut.dim_y(y - cs / 2.0, y + cs / 2.0, cs / 2.0, 16.0, dia(cs));
    Some(vec![end, cut])
}

/// A radial shaft seal: a ring from the shaft to the outside, with its width.
fn shaft_seal(r: &Value) -> Option<Vec<View>> {
    let d1 = dim(r, "d1")?;
    let d2 = dim(r, "d2")?;
    let b = dim(r, "b").unwrap_or((d2 - d1) * 0.4);
    let c = pos2(0.0, 0.0);
    let mut end = View::default();
    end.circle(c, d2 / 2.0, Ink::Outline);
    end.circle(c, d1 / 2.0, Ink::Outline);
    end.cross(c, d2 / 2.0);
    end.dim_x(-d1 / 2.0, d1 / 2.0, d2 / 2.0, 14.0, dia(d1));
    let mut side = View::default();
    for (lo, hi) in [(-d2 / 2.0, -d1 / 2.0), (d1 / 2.0, d2 / 2.0)] {
        let cut = Rect::from_min_max(pos2(0.0, lo), pos2(b, hi));
        side.fill_rect(cut);
        side.rect(cut, Ink::Outline);
    }
    side.axis_x(0.0, 0.0, b);
    side.dim_x(0.0, b, d2 / 2.0, 14.0, mm(b));
    side.dim_y(-d2 / 2.0, d2 / 2.0, b, 16.0, dia(d2));
    Some(vec![end, side])
}

/// A pin: the end view and the side view; a slotted spring pin with its wall.
fn pin(r: &Value) -> Option<Vec<View>> {
    let d = dim(r, "d")?;
    let len = r["length"]
        .as_f64()
        .map_or(4.0 * d, |l| l as f32)
        .max(d * 0.5);
    let wall = dim(r, "s");
    let c = pos2(0.0, 0.0);
    let mut end = View::default();
    end.circle(c, d / 2.0, Ink::Outline);
    if let Some(s) = wall {
        end.circle(c, d / 2.0 - s, Ink::Outline);
        let w = (d * 0.12).max(s * 0.6);
        end.rect(
            Rect::from_min_max(pos2(-w / 2.0, -d / 2.0), pos2(w / 2.0, -d / 2.0 + s)),
            Ink::Thin,
        );
    }
    end.cross(c, d / 2.0);
    end.dim_x(-d / 2.0, d / 2.0, d / 2.0, 14.0, dia(d));
    let mut side = View::default();
    let ch = (d * 0.12).min(len * 0.1);
    side.poly(
        vec![
            pos2(ch, -d / 2.0),
            pos2(len - ch, -d / 2.0),
            pos2(len, -d / 2.0 + ch),
            pos2(len, d / 2.0 - ch),
            pos2(len - ch, d / 2.0),
            pos2(ch, d / 2.0),
            pos2(0.0, d / 2.0 - ch),
            pos2(0.0, -d / 2.0 + ch),
        ],
        true,
        Ink::Outline,
    );
    if let Some(s) = wall {
        for y in [-(d / 2.0 - s), d / 2.0 - s] {
            side.line(pos2(0.0, y), pos2(len, y), Ink::Hidden);
        }
    }
    side.axis_x(0.0, 0.0, len);
    side.dim_x(0.0, len, d / 2.0, 14.0, mm(len));
    Some(vec![end, side])
}

/// A parallel key with round ends: the top view and the end view.
fn key(r: &Value) -> Option<Vec<View>> {
    let b = dim(r, "b")?;
    let h = dim(r, "h").unwrap_or(b);
    let len = r["length"].as_f64().map_or(4.0 * b, |l| l as f32).max(b);
    let rr = b / 2.0;
    let mut top = View::default();
    let mut pts = Vec::new();
    for i in 0..=16 {
        let a = PI / 2.0 + PI * i as f32 / 16.0;
        pts.push(pos2(rr, 0.0) + vec2(a.cos(), a.sin()) * rr);
    }
    for i in 0..=16 {
        let a = -PI / 2.0 + PI * i as f32 / 16.0;
        pts.push(pos2(len - rr, 0.0) + vec2(a.cos(), a.sin()) * rr);
    }
    top.poly(pts, true, Ink::Outline);
    top.axis_x(0.0, 0.0, len);
    top.dim_x(0.0, len, rr, 14.0, mm(len));
    top.dim_y(-rr, rr, len, 16.0, mm(b));
    let mut end = View::default();
    end.rect(
        Rect::from_min_max(pos2(-rr, -h / 2.0), pos2(rr, h / 2.0)),
        Ink::Outline,
    );
    end.axis_y(0.0, -h / 2.0, h / 2.0);
    end.dim_y(-h / 2.0, h / 2.0, rr, 16.0, mm(h));
    Some(vec![top, end])
}

/// The cross-section of a profile, cut (filled): an I-beam, a channel, a tube, an angle, a flat.
fn section(k: &KindRow, r: &Value) -> Option<Vec<View>> {
    let mut v = View::default();
    match k.id.as_str() {
        "ipe" | "hea" | "heb" | "upn" => {
            let h = dim(r, "h")?;
            let b = dim(r, "b")?;
            let tw = dim(r, "tw").unwrap_or(b * 0.08);
            let tf = dim(r, "tf").unwrap_or(h * 0.08);
            let (y0, y1) = (-h / 2.0, h / 2.0);
            let (wx0, wx1) = if k.id != "upn" {
                (-tw / 2.0, tw / 2.0)
            } else {
                (-b / 2.0, -b / 2.0 + tw)
            };
            for f in [
                Rect::from_min_max(pos2(-b / 2.0, y0), pos2(b / 2.0, y0 + tf)),
                Rect::from_min_max(pos2(-b / 2.0, y1 - tf), pos2(b / 2.0, y1)),
                Rect::from_min_max(pos2(wx0, y0 + tf), pos2(wx1, y1 - tf)),
            ] {
                v.fill_rect(f);
            }
            let pts = if k.id != "upn" {
                vec![
                    pos2(-b / 2.0, y0),
                    pos2(b / 2.0, y0),
                    pos2(b / 2.0, y0 + tf),
                    pos2(wx1, y0 + tf),
                    pos2(wx1, y1 - tf),
                    pos2(b / 2.0, y1 - tf),
                    pos2(b / 2.0, y1),
                    pos2(-b / 2.0, y1),
                    pos2(-b / 2.0, y1 - tf),
                    pos2(wx0, y1 - tf),
                    pos2(wx0, y0 + tf),
                    pos2(-b / 2.0, y0 + tf),
                ]
            } else {
                vec![
                    pos2(-b / 2.0, y0),
                    pos2(b / 2.0, y0),
                    pos2(b / 2.0, y0 + tf),
                    pos2(wx1, y0 + tf),
                    pos2(wx1, y1 - tf),
                    pos2(b / 2.0, y1 - tf),
                    pos2(b / 2.0, y1),
                    pos2(-b / 2.0, y1),
                ]
            };
            v.poly(pts, true, Ink::Outline);
            v.dim_y(y0, y1, -b / 2.0, -16.0, mm(h));
            v.dim_x(-b / 2.0, b / 2.0, y1, 14.0, mm(b));
        }
        "rhs" => {
            let h = dim(r, "h")?;
            let b = dim(r, "b")?;
            let t = dim(r, "t").unwrap_or(b * 0.08);
            let outer = Rect::from_center_size(Pos2::ZERO, vec2(b, h));
            let inner = outer.shrink(t);
            v.fill_rect(outer);
            v.hole_rect(inner);
            v.rect(outer, Ink::Outline);
            v.rect(inner, Ink::Outline);
            v.dim_y(-h / 2.0, h / 2.0, -b / 2.0, -16.0, mm(h));
            v.dim_x(-b / 2.0, b / 2.0, h / 2.0, 14.0, mm(b));
        }
        "chs" => {
            let big = dim(r, "D")?;
            let t = dim(r, "t").unwrap_or(big * 0.06);
            v.fill_circle(Pos2::ZERO, big / 2.0, false);
            v.fill_circle(Pos2::ZERO, big / 2.0 - t, true);
            v.circle(Pos2::ZERO, big / 2.0, Ink::Outline);
            v.circle(Pos2::ZERO, big / 2.0 - t, Ink::Outline);
            v.cross(Pos2::ZERO, big / 2.0);
            v.dim_x(-big / 2.0, big / 2.0, big / 2.0, 14.0, dia(big));
        }
        "en10056" | "angle_rolled" => {
            let a = dim(r, "a")?;
            let t = dim(r, "t").unwrap_or(a * 0.1);
            v.fill_rect(Rect::from_min_max(pos2(0.0, -a), pos2(t, 0.0)));
            v.fill_rect(Rect::from_min_max(pos2(t, -t), pos2(a, 0.0)));
            v.poly(
                vec![
                    pos2(0.0, -a),
                    pos2(t, -a),
                    pos2(t, -t),
                    pos2(a, -t),
                    pos2(a, 0.0),
                    pos2(0.0, 0.0),
                ],
                true,
                Ink::Outline,
            );
            v.dim_y(-a, 0.0, 0.0, -16.0, mm(a));
            v.dim_x(0.0, a, 0.0, 14.0, mm(a));
        }
        "en10058" => {
            let b = dim(r, "b")?;
            let t = dim(r, "t").unwrap_or(b * 0.1);
            let cut = Rect::from_center_size(Pos2::ZERO, vec2(b, t));
            v.fill_rect(cut);
            v.rect(cut, Ink::Outline);
            v.dim_y(-t / 2.0, t / 2.0, b / 2.0, 16.0, mm(t));
            v.dim_x(-b / 2.0, b / 2.0, t / 2.0, 14.0, mm(b));
        }
        "en10060" => {
            let d = dim(r, "d")?;
            v.fill_circle(Pos2::ZERO, d / 2.0, false);
            v.circle(Pos2::ZERO, d / 2.0, Ink::Outline);
            v.cross(Pos2::ZERO, d / 2.0);
            v.dim_x(-d / 2.0, d / 2.0, d / 2.0, 14.0, dia(d));
        }
        "en10059" => {
            let a = dim(r, "a")?;
            let cut = Rect::from_center_size(Pos2::ZERO, vec2(a, a));
            v.fill_rect(cut);
            v.rect(cut, Ink::Outline);
            v.dim_y(-a / 2.0, a / 2.0, a / 2.0, 16.0, mm(a));
            v.dim_x(-a / 2.0, a / 2.0, a / 2.0, 14.0, mm(a));
        }
        _ => return None,
    }
    Some(vec![v])
}

/// The outline of a toothed wheel: `z` teeth between the root radius `rf` and the tip radius
/// `ra` (an internal gear has its tips inside, `ra < rf`).
fn teeth(c: Pos2, z: usize, ra: f32, rf: f32) -> Vec<Pos2> {
    let p = PI / z as f32;
    let mut pts = Vec::with_capacity(4 * z);
    for i in 0..z {
        let m = i as f32 * 2.0 * p - PI / 2.0;
        for (a, rr) in [
            (m - 0.62 * p, rf),
            (m - 0.26 * p, ra),
            (m + 0.26 * p, ra),
            (m + 0.62 * p, rf),
        ] {
            pts.push(c + vec2(a.cos(), a.sin()) * rr);
        }
    }
    pts
}

/// A spur or helical gear, or a chain sprocket: the front view and the side view.
fn gear(k: &KindRow, r: &Value) -> Option<Vec<View>> {
    let z = param(r, "teeth")?.round().clamp(3.0, 400.0) as usize;
    let da = result(r, "tip_diameter").or_else(|| param(r, "tip_diameter"))?;
    let df = result(r, "root_diameter")?;
    let dp = result(r, "pitch_diameter").unwrap_or((da + df) / 2.0);
    let b = param(r, "face_width")
        .or_else(|| param(r, "tooth_width"))
        .unwrap_or(da * 0.2);
    let bore = param(r, "bore").filter(|x| *x < df * 0.9);
    let c = Pos2::ZERO;
    let mut front = View::default();
    front.poly(teeth(c, z, da / 2.0, df / 2.0), true, Ink::Outline);
    front.circle(c, dp / 2.0, Ink::Centre);
    if let Some(bore) = bore {
        front.circle(c, bore / 2.0, Ink::Outline);
    }
    front.cross(c, da / 2.0);
    front.dim_x(-dp / 2.0, dp / 2.0, da / 2.0, 14.0, dia(dp));
    let mut side = View::default();
    side.rect(
        Rect::from_min_max(pos2(0.0, -da / 2.0), pos2(b, da / 2.0)),
        Ink::Outline,
    );
    for y in [-df / 2.0, df / 2.0] {
        side.line(pos2(0.0, y), pos2(b, y), Ink::Thin);
    }
    for y in [-dp / 2.0, dp / 2.0] {
        side.items
            .push(Item::Line(pos2(0.0, y), pos2(b, y), Ink::Centre));
    }
    if let Some(bore) = bore {
        for y in [-bore / 2.0, bore / 2.0] {
            side.line(pos2(0.0, y), pos2(b, y), Ink::Hidden);
        }
    }
    if k.id == "helical_gear"
        && let Some(beta) = param(r, "helix_angle")
    {
        // three lines at the helix angle on the face
        let run = b * 0.35 * beta.to_radians().tan();
        for y in [-da * 0.28, 0.0, da * 0.28] {
            side.line(pos2(b * 0.15, y - run), pos2(b * 0.85, y + run), Ink::Thin);
        }
    }
    side.axis_x(0.0, 0.0, b);
    side.dim_x(0.0, b, da / 2.0, 14.0, mm(b));
    side.dim_y(-da / 2.0, da / 2.0, b, 16.0, dia(da));
    Some(vec![front, side])
}

/// An internal gear (a ring with the teeth inside): the front view and the side view.
fn internal_gear(r: &Value) -> Option<Vec<View>> {
    let z = param(r, "teeth")?.round().clamp(3.0, 400.0) as usize;
    let da = result(r, "tip_diameter")?;
    let df = result(r, "root_diameter")?;
    let rim = result(r, "rim_diameter")
        .or_else(|| param(r, "rim_diameter"))
        .unwrap_or(df * 1.2);
    let b = param(r, "face_width").unwrap_or(rim * 0.15);
    let c = Pos2::ZERO;
    let mut front = View::default();
    front.circle(c, rim / 2.0, Ink::Outline);
    front.poly(teeth(c, z, da / 2.0, df / 2.0), true, Ink::Outline);
    if let Some(dp) = result(r, "pitch_diameter") {
        front.circle(c, dp / 2.0, Ink::Centre);
    }
    front.cross(c, rim / 2.0);
    front.dim_x(-rim / 2.0, rim / 2.0, rim / 2.0, 14.0, dia(rim));
    let mut side = View::default();
    for (a, bb) in [(-rim / 2.0, -da / 2.0), (da / 2.0, rim / 2.0)] {
        let cut = Rect::from_min_max(pos2(0.0, a), pos2(b, bb));
        side.fill_rect(cut);
        side.rect(cut, Ink::Outline);
    }
    side.axis_x(0.0, 0.0, b);
    side.dim_x(0.0, b, rim / 2.0, 14.0, mm(b));
    Some(vec![front, side])
}

/// A gear rack: its side view, the teeth on top.
fn rack(r: &Value) -> Option<Vec<View>> {
    let m = param(r, "module")?;
    let z = param(r, "teeth")?.round().clamp(1.0, 400.0) as usize;
    let p = result(r, "pitch").unwrap_or(PI * m);
    let ha = result(r, "addendum").unwrap_or(m);
    let hf = result(r, "dedendum").unwrap_or(1.25 * m);
    let len = result(r, "length").unwrap_or(p * z as f32);
    let back = param(r, "back").filter(|b| *b > hf).unwrap_or(hf + 2.0 * m);
    let tan = param(r, "pressure_angle")
        .unwrap_or(20.0)
        .to_radians()
        .tan();
    let mut v = View::default();
    let mut pts = vec![pos2(0.0, back), pos2(0.0, hf)];
    for i in 0..z {
        let xc = (i as f32 + 0.5) * p;
        let (tw, rw) = (
            (p / 4.0 - ha * tan).max(p * 0.05),
            (p / 4.0 + hf * tan).min(p * 0.48),
        );
        pts.extend([
            pos2(xc - rw, hf),
            pos2(xc - tw, -ha),
            pos2(xc + tw, -ha),
            pos2(xc + rw, hf),
        ]);
    }
    pts.extend([pos2(len, hf), pos2(len, back)]);
    v.poly(pts, true, Ink::Outline);
    v.items
        .push(Item::Line(pos2(0.0, 0.0), pos2(len, 0.0), Ink::Centre));
    v.dim_x(0.0, len, back, 14.0, mm(len));
    v.dim_y(-ha, back, len, 16.0, mm(back + ha));
    Some(vec![v])
}

/// A spring, its side view: the coils as wires (the front strands whole, the back ones thin),
/// with the hooks of an extension spring or the legs of a torsion spring.
fn spring(id: &str, r: &Value) -> Option<Vec<View>> {
    let dw = param(r, "wire_diameter")?;
    let dm = param(r, "mean_diameter")?;
    let coils = param(r, "active_coils")
        .or_else(|| param(r, "body_coils"))
        .unwrap_or(8.0);
    let total = match (id, r["values"]["ends"].as_str()) {
        ("compression_spring", Some("open")) => coils,
        ("compression_spring", _) => coils + 2.0,
        _ => coils,
    }
    .clamp(1.0, 60.0);
    let len = match id {
        "compression_spring" => param(r, "free_length").unwrap_or(total * dw * 2.5),
        _ => result(r, "body_length").unwrap_or((total + 1.0) * dw),
    }
    .max(dw * (total + 1.0));
    let rr = dm / 2.0;
    let mut v = View::default();
    let n = total.round().max(1.0) as usize;
    let step = (len - dw) / n as f32;
    let x0 = dw / 2.0;
    for i in 0..n {
        let x = x0 + i as f32 * step;
        v.strand(pos2(x + step / 2.0, rr), pos2(x + step, -rr), dw, false);
        v.strand(pos2(x, -rr), pos2(x + step / 2.0, rr), dw, true);
    }
    let end = x0 + n as f32 * step;
    match id {
        "extension_spring" => {
            v.arc(pos2(x0 - rr, 0.0), rr, PI / 2.0, 1.5 * PI, Ink::Outline);
            v.arc(pos2(end + rr, 0.0), rr, -PI / 2.0, PI / 2.0, Ink::Outline);
        }
        "torsion_spring" => {
            // the legs, drawn no longer than the coil is wide (a long leg would make the coil
            // small in the picture)
            let l1 = param(r, "leg1").unwrap_or(dm).min(dm * 1.2);
            let l2 = param(r, "leg2").unwrap_or(dm).min(dm * 1.2);
            let dir = vec2(0.8, -0.6);
            v.strand(
                pos2(x0, -rr),
                pos2(x0, -rr) + vec2(-dir.x, dir.y) * l1,
                dw,
                true,
            );
            v.strand(pos2(end, -rr), pos2(end, -rr) + dir * l2, dw, true);
        }
        _ => {}
    }
    v.grow(pos2(0.0, -rr - dw / 2.0));
    v.grow(pos2(len, rr + dw / 2.0));
    v.axis_x(0.0, 0.0, len);
    v.dim_x(0.0, len, rr + dw / 2.0, 14.0, mm(len));
    v.dim_y(-rr - dw / 2.0, rr + dw / 2.0, len, 16.0, dia(dm + dw));
    Some(vec![v])
}

// ------------------------------------------------------------------ drawing

/// The room round the views (points): their dimensions are drawn in it.
const PAD: f32 = 26.0;
/// The room between two views (points).
const GAP: f32 = 36.0;

/// Where the views go in `room`: one scale for all (millimetres to points), the views side by
/// side, the whole centred. `None` when nothing has a size.
fn place(views: &[View], room: Rect) -> Option<(f32, Vec<Vec2>)> {
    let sizes: Vec<Vec2> = views
        .iter()
        .map(|v| v.bounds.map_or(Vec2::ZERO, |b| b.size()))
        .collect();
    let w: f32 = sizes.iter().map(|s| s.x).sum();
    let h = sizes.iter().map(|s| s.y).fold(0.0, f32::max);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let gaps = GAP * views.len().saturating_sub(1) as f32;
    let free = room.shrink(PAD);
    let scale = ((free.width() - gaps) / w).min(free.height() / h);
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let total = w * scale + gaps;
    let mut x = room.center().x - total / 2.0;
    let mut out = Vec::new();
    for (v, s) in views.iter().zip(&sizes) {
        let b = v.bounds.unwrap_or(Rect::NOTHING);
        // the view's bounds mapped so they start at x and are centred in height
        let left = pos2(x, room.center().y - s.y * scale / 2.0);
        out.push(left.to_vec2() - b.min.to_vec2() * scale);
        x += s.x * scale + GAP;
    }
    Some((scale, out))
}

/// A line along points in a pattern of dashes and gaps (points): the dashed hidden edges and the
/// chain lines.
fn patterned(pts: &[Pos2], pattern: &[f32], st: Stroke, out: &mut Vec<Shape>) {
    let mut k = 0;
    let mut left = pattern[0];
    let mut on = true;
    for w in pts.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut len = a.distance(b);
        while len > 0.0 {
            let step = left.min(len);
            let next = a + (b - a) * (step / len);
            if on {
                out.push(Shape::line_segment([a, next], st));
            }
            a = next;
            len -= step;
            left -= step;
            if left <= 1e-4 {
                k = (k + 1) % pattern.len();
                left = pattern[k];
                on = !on;
            }
        }
    }
}

fn arc_points(c: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = (((to - from).abs() * r).max(8.0) as usize).clamp(12, 160);
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

fn stroke_of(ink: Ink, t: &Tokens) -> Stroke {
    match ink {
        Ink::Outline => Stroke::new(1.5, t.text),
        Ink::Thin | Ink::Hidden => Stroke::new(stroke::HAIRLINE, t.text_muted),
        Ink::Centre => Stroke::new(stroke::HAIRLINE, t.accent.gamma_multiply(0.8)),
    }
}

fn draw_line(pts: Vec<Pos2>, ink: Ink, t: &Tokens, out: &mut Vec<Shape>) {
    let st = stroke_of(ink, t);
    match ink {
        Ink::Hidden => patterned(&pts, &[4.0, 3.0], st, out),
        Ink::Centre => patterned(&pts, &[10.0, 3.0, 2.0, 3.0], st, out),
        _ => out.push(Shape::line(pts, st)),
    }
}

/// The arrowhead at `tip`, pointing along `dir`.
fn arrow(tip: Pos2, dir: Vec2, colour: Color32, out: &mut Vec<Shape>) {
    let (len, half) = (6.0, 2.2);
    let back = tip - dir * len;
    let n = vec2(-dir.y, dir.x) * half;
    out.push(Shape::convex_polygon(
        vec![tip, back + n, back - n],
        colour,
        Stroke::NONE,
    ));
}

/// The text shapes of the dimension words, kept apart: they go over everything.
fn draw_dim(
    ui: &Ui,
    d: &Dim,
    scale: f32,
    at: Vec2,
    t: &Tokens,
    lines: &mut Vec<Shape>,
    words: &mut Vec<Shape>,
) {
    let map = |p: Pos2| (p.to_vec2() * scale + at).to_pos2();
    let (a, b) = (map(d.a), map(d.b));
    let ink = t.accent;
    let thin = Stroke::new(stroke::HAIRLINE, ink);
    // the line of the dimension and the extension lines up to it
    let (la, lb, dir) = if d.horizontal {
        let y = d.at * scale + at.y + d.off;
        (pos2(a.x, y), pos2(b.x, y), vec2(1.0, 0.0))
    } else {
        let x = d.at * scale + at.x + d.off;
        (pos2(x, a.y), pos2(x, b.y), vec2(0.0, 1.0))
    };
    let out = d.off.signum();
    for (p, q) in [(a, la), (b, lb)] {
        let along = q - p;
        if along.length() > 3.0 {
            let start = p + along.normalized() * 2.0;
            let end = q + along.normalized() * 3.0;
            lines.push(Shape::line_segment([start, end], thin));
        } else {
            let n = if d.horizontal {
                vec2(0.0, out)
            } else {
                vec2(out, 0.0)
            };
            lines.push(Shape::line_segment([q - n * 3.0, q + n * 3.0], thin));
        }
    }
    let font = FontId::proportional(text::CAPTION);
    let galley = ui.painter().layout_no_wrap(d.words.clone(), font, t.text);
    let size = galley.size();
    let span = la.distance(lb);
    let need = if d.horizontal { size.x } else { size.y } + 2.0 * 6.0 + 6.0;
    let mid = la + (lb - la) / 2.0;
    let text_at = if span >= need {
        lines.push(Shape::line_segment([la, lb], thin));
        arrow(la, -dir, ink, lines);
        arrow(lb, dir, ink, lines);
        mid
    } else {
        // too short for the words between the arrows: the arrows outside, pointing in, and the
        // words beyond the far end
        lines.push(Shape::line_segment([la - dir * 9.0, lb + dir * 9.0], thin));
        arrow(la, dir, ink, lines);
        arrow(lb, -dir, ink, lines);
        let beyond = if d.horizontal { size.x } else { size.y } / 2.0 + 12.0;
        lb + dir * beyond
    };
    let r = Rect::from_center_size(text_at, size).expand(space::XS);
    words.push(Shape::rect_filled(
        r,
        CornerRadius::same(radius::CHECK as u8),
        t.well,
    ));
    words.push(Shape::galley(
        Rect::from_center_size(text_at, size).min,
        galley,
        t.text,
    ));
}

/// The shapes of the views placed in `room`, in the tokens' colours.
fn shapes(ui: &Ui, views: &[View], room: Rect, t: &Tokens) -> Vec<Shape> {
    let Some((scale, offsets)) = place(views, room) else {
        return Vec::new();
    };
    let mut fills = Vec::new();
    let mut lines = Vec::new();
    let mut dims = Vec::new();
    let mut words = Vec::new();
    for (v, at) in views.iter().zip(offsets) {
        let map = |p: Pos2| (p.to_vec2() * scale + at).to_pos2();
        for item in &v.items {
            match item {
                Item::Line(a, b, ink) => draw_line(vec![map(*a), map(*b)], *ink, t, &mut lines),
                Item::Poly(pts, closed, ink) => {
                    let mut p: Vec<Pos2> = pts.iter().map(|p| map(*p)).collect();
                    if *closed && p.len() > 2 {
                        if *ink == Ink::Outline {
                            lines.push(Shape::closed_line(p, stroke_of(*ink, t)));
                            continue;
                        }
                        p.push(p[0]);
                    }
                    draw_line(p, *ink, t, &mut lines);
                }
                Item::Circle(c, r, ink) => {
                    let (c, r) = (map(*c), r * scale);
                    match ink {
                        Ink::Outline | Ink::Thin => {
                            lines.push(Shape::circle_stroke(c, r, stroke_of(*ink, t)));
                        }
                        _ => draw_line(arc_points(c, r, 0.0, TAU), *ink, t, &mut lines),
                    }
                }
                Item::Arc(c, r, from, to, ink) => {
                    draw_line(
                        arc_points(map(*c), r * scale, *from, *to),
                        *ink,
                        t,
                        &mut lines,
                    );
                }
                Item::FillRect(r, ground) => {
                    let r = Rect::from_min_max(map(r.min), map(r.max));
                    let fill = if *ground { t.well } else { t.accent_soft };
                    fills.push(Shape::rect_filled(r, CornerRadius::ZERO, fill));
                }
                Item::FillCircle(c, r, ground) => {
                    let fill = if *ground { t.well } else { t.accent_soft };
                    fills.push(Shape::circle_filled(map(*c), r * scale, fill));
                }
                Item::Strand(a, b, w, front) => {
                    let width = (w * scale).clamp(1.0, 3.0);
                    let st = if *front {
                        Stroke::new(width, t.text)
                    } else {
                        Stroke::new((width * 0.6).max(1.0), t.text_muted)
                    };
                    lines.push(Shape::line_segment([map(*a), map(*b)], st));
                }
                Item::Dim(d) => draw_dim(ui, d, scale, at, t, &mut dims, &mut words),
            }
        }
    }
    fills.extend(lines);
    fills.extend(dims);
    fills.extend(words);
    fills
}

/// The lowest plate a picture is drawn on: less, and it is left out.
pub const PLATE_MIN: f32 = 96.0;

/// How tall the plate of the picture is in a pane `width` wide with `room` to spare: about a
/// third of the room, never less than a picture can be read at.
pub fn plate_height(width: f32, room: f32) -> f32 {
    (room * 0.34).clamp(112.0, 170.0).min(width * 0.45)
}

/// The plate with the picture of the part, `height` tall across the pane; nothing when there is
/// no schematic of the kind. While the first numbers of a kind are read the plate is there but
/// empty, so the form under it does not jump down when they come. Named "Picture of <part>" to a
/// reader.
pub fn show(ui: &mut Ui, k: &KindRow, r: Option<&Value>, height: f32) -> Option<Response> {
    show_views(ui, k, r, height, false)
}

/// The same in a small plate beside the table of sizes: only the first view (the end view of a
/// bolt, the front of a gear), which reads at that size.
pub fn show_small(ui: &mut Ui, k: &KindRow, r: Option<&Value>, height: f32) -> Option<Response> {
    show_views(ui, k, r, height, true)
}

fn show_views(
    ui: &mut Ui,
    k: &KindRow,
    r: Option<&Value>,
    height: f32,
    first_only: bool,
) -> Option<Response> {
    let mut views = r.map(|r| views(k, r)).unwrap_or_default();
    if first_only {
        views.truncate(1);
    }
    if r.is_some() && views.is_empty() {
        return None;
    }
    let t = theme::tokens_of(ui);
    let size = vec2(ui.available_width(), height);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let name = format!("Picture of {}", k.name.to_lowercase());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, name.clone()));
    if ui.is_rect_visible(rect) {
        let p = ui.painter_at(rect);
        p.rect(
            rect,
            CornerRadius::same(radius::MD as u8),
            t.well,
            Stroke::new(stroke::HAIRLINE, t.border),
            StrokeKind::Inside,
        );
        p.extend(shapes(ui, &views, rect, &t));
    }
    Some(resp)
}

/// The rectangle the drawing of `views` covers in `room` (its outlines, not the dimensions), for
/// the tests.
pub fn drawn_rect(k: &KindRow, r: &Value, room: Rect) -> Option<Rect> {
    let views = views(k, r);
    let (scale, offsets) = place(&views, room)?;
    let mut out = Rect::NOTHING;
    for (v, at) in views.iter().zip(offsets) {
        if let Some(b) = v.bounds {
            out = out.union(Rect::from_min_max(
                (b.min.to_vec2() * scale + at).to_pos2(),
                (b.max.to_vec2() * scale + at).to_pos2(),
            ));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kind(id: &str, group: &str, generator: bool) -> KindRow {
        KindRow {
            id: id.to_owned(),
            name: "Part".to_owned(),
            standard: "X".to_owned(),
            group: group.to_owned(),
            has_length: true,
            sizes: Vec::new(),
            generator,
            params: Vec::new(),
        }
    }

    #[test]
    fn a_bolt_is_drawn_as_long_as_it_is_with_its_head() {
        let r = json!({"thread": "M8", "length": 30.0, "thread_length": 30.0,
            "dimensions": {"d": 8.0, "pitch": 1.25, "s": 13.0, "e": 14.38, "k": 5.3}});
        let v = views(&kind("iso4017", "Bolts", false), &r);
        assert_eq!(v.len(), 2, "the end view of the head and the side view");
        let side = v[1].bounds.unwrap();
        assert!((side.width() - 35.3).abs() < 0.01, "{side:?}");
        assert!((side.height() - 14.38).abs() < 0.01, "{side:?}");
        let longer = json!({"thread": "M8", "length": 60.0,
            "dimensions": {"d": 8.0, "pitch": 1.25, "s": 13.0, "e": 14.38, "k": 5.3}});
        let v2 = views(&kind("iso4017", "Bolts", false), &longer);
        assert!((v2[1].bounds.unwrap().width() - 65.3).abs() < 0.01);
    }

    #[test]
    fn a_gear_has_as_many_teeth_as_it_is_given() {
        let r = json!({"values": {"teeth": 24.0, "module": 2.0, "face_width": 20.0},
            "results": {"tip_diameter": {"value": 52.0}, "root_diameter": {"value": 43.0},
                "pitch_diameter": {"value": 48.0}}});
        let v = views(&kind("spur_gear", "Gears", true), &r);
        let Item::Poly(pts, true, Ink::Outline) = &v[0].items[0] else {
            panic!("the outline of the teeth first");
        };
        assert_eq!(pts.len(), 4 * 24);
    }

    #[test]
    fn every_family_has_a_picture_and_an_unknown_kind_none() {
        let fastener = json!({"thread": "M8", "length": 30.0, "dimensions": {
            "d": 8.0, "pitch": 1.25, "s": 13.0, "e": 14.38, "k": 5.3, "m": 6.8, "dk": 13.0,
            "t": 4.0, "d1": 8.4, "d2": 16.0, "h": 1.6, "bm": 8.0}});
        for (id, group) in [
            ("iso4017", "Bolts"),
            ("iso4762", "Screws"),
            ("iso10642", "Screws"),
            ("iso1580", "Screws"),
            ("din938", "Bolts"),
            ("iso4032", "Nuts"),
            ("iso7089", "Washers"),
        ] {
            assert!(
                !views(&kind(id, group, false), &fastener).is_empty(),
                "{id}"
            );
        }
        let part = json!({"length": 40.0, "dimensions": {"d": 10.0, "D": 30.0, "B": 9.0,
            "d1": 20.0, "d2": 2.0, "d3": 18.6, "b": 3.0, "s": 1.2, "h": 100.0, "tw": 4.1,
            "tf": 5.7, "t": 3.0, "a": 40.0}});
        for (id, group) in [
            ("iso15", "Bearings"),
            ("din471", "Rings"),
            ("iso3601", "Seals"),
            ("iso2338", "Pins"),
            ("din6885", "Keys"),
            ("ipe", "Profiles"),
            ("hea", "Profiles"),
            ("angle_rolled", "Profiles"),
            ("en10060", "Profiles"),
            ("en10059", "Profiles"),
            ("iso15_nu", "Bearings"),
            ("iso355", "Bearings"),
            ("iso6194", "Seals"),
            ("rhs", "Profiles"),
            ("chs", "Profiles"),
            ("en10056", "Profiles"),
            ("en10058", "Profiles"),
        ] {
            assert!(!views(&kind(id, group, false), &part).is_empty(), "{id}");
        }
        let spring = json!({"values": {"wire_diameter": 2.0, "mean_diameter": 20.0,
            "active_coils": 8.0, "free_length": 60.0}, "results": {}});
        assert!(!views(&kind("compression_spring", "Springs", true), &spring).is_empty());
        assert!(views(&kind("thing", "Others", false), &part).is_empty());
        // a read-out without numbers draws nothing rather than a wrong picture
        assert!(views(&kind("iso4017", "Bolts", false), &json!({})).is_empty());
    }

    #[test]
    fn the_drawing_fits_its_plate_with_room_for_the_dimensions() {
        let r = json!({"thread": "M8", "length": 200.0,
            "dimensions": {"d": 8.0, "pitch": 1.25, "s": 13.0, "e": 14.38, "k": 5.3}});
        let room = Rect::from_min_size(pos2(10.0, 10.0), vec2(480.0, 140.0));
        let drawn = drawn_rect(&kind("iso4017", "Bolts", false), &r, room).unwrap();
        assert!(
            room.shrink(PAD - 0.5).contains_rect(drawn),
            "{drawn:?} in {room:?}"
        );
        assert!(drawn.width() > room.width() * 0.6, "it is not drawn small");
    }
}
