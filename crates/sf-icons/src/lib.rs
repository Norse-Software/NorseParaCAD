//! The icons: small vector pictures drawn on a 24 by 24 grid, in three tones of silver with amber
//! and green where an icon says something rather than shows something.
//!
//! An icon is a list of paths with the pen and brush each was drawn with, so it is crisp at any
//! size. The icons the old program had are read from `data/drawn-set.json`, which
//! `oracle/export_icons.py` makes by recording that program's own drawing code (its
//! rectangles, ellipses and arcs are Qt's own curves); the icons it did not have are drawn in
//! `new.rs`, in the same manner. Either kind is turned into pixels by [`render`], at whatever size
//! the screen asks for, in a palette for a dark or a light window.
//!
//! The house set ([`house`]) replaces these drawings group by group: SVG files in the family style,
//! rasterised by `resvg` as white masks the window tints. Its generator and its sources are adapted
//! from the interface icons of Norse Vecpixel (Copyright (c) 2026 Norse Software, MIT licence; see
//! `THIRD-PARTY-NOTICES.md`).

mod face_icons;
pub mod house;
mod inspect_icons;
mod new;
mod print_icons;
mod sketch_tools;
mod work_icons;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke as SkStroke, StrokeDash,
    Transform,
};

/// The side of the grid every icon is drawn on.
pub const GRID: f32 = 24.0;

pub type Rgba = [u8; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Flat,
    Square,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    Miter,
    Bevel,
    Round,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub color: Rgba,
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    pub dash: Option<Vec<f32>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
}

/// One thing drawn: a path, filled (even-odd) and stroked.
#[derive(Debug, Clone, PartialEq)]
pub struct Op {
    pub path: Vec<Cmd>,
    pub closed: bool,
    pub fill: Option<Rgba>,
    pub stroke: Option<Stroke>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Icon {
    pub ops: Vec<Op>,
}

/// Where an icon comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Drawn by the old program, taken as it was.
    Old,
    /// Drawn for this program, in the same manner.
    New,
}

pub struct Set {
    icons: BTreeMap<String, (Icon, Origin)>,
}

fn color(v: &serde_json::Value) -> Rgba {
    let a = v.as_array().expect("a colour is four numbers");
    let n = |i: usize| a[i].as_u64().expect("a colour part") as u8;
    [n(0), n(1), n(2), n(3)]
}

fn parse_stroke(v: &serde_json::Value) -> Option<Stroke> {
    if v.is_null() {
        return None;
    }
    let cap = match v["cap"].as_str().unwrap_or("square") {
        "flat" => Cap::Flat,
        "round" => Cap::Round,
        _ => Cap::Square,
    };
    let join = match v["join"].as_str().unwrap_or("bevel") {
        "miter" => Join::Miter,
        "round" => Join::Round,
        _ => Join::Bevel,
    };
    Some(Stroke {
        color: color(&v["color"]),
        width: v["width"].as_f64().expect("a width") as f32,
        cap,
        join,
        dash: v["dash"]
            .as_array()
            .map(|d| d.iter().map(|x| x.as_f64().unwrap_or(1.0) as f32).collect()),
    })
}

fn parse_old() -> BTreeMap<String, Icon> {
    let v: serde_json::Value = serde_json::from_str(include_str!("../data/drawn-set.json"))
        .expect("the drawn set is JSON");
    let f = |x: &serde_json::Value| x.as_f64().expect("a number") as f32;
    v["icons"]
        .as_object()
        .expect("icons")
        .iter()
        .map(|(name, icon)| {
            let ops = icon["ops"]
                .as_array()
                .expect("ops")
                .iter()
                .map(|op| Op {
                    path: op["path"]
                        .as_array()
                        .expect("path")
                        .iter()
                        .map(|c| {
                            let c = c.as_array().expect("a command");
                            match c[0].as_str().expect("a letter") {
                                "M" => Cmd::Move(f(&c[1]), f(&c[2])),
                                "L" => Cmd::Line(f(&c[1]), f(&c[2])),
                                _ => Cmd::Cubic(
                                    f(&c[1]),
                                    f(&c[2]),
                                    f(&c[3]),
                                    f(&c[4]),
                                    f(&c[5]),
                                    f(&c[6]),
                                ),
                            }
                        })
                        .collect(),
                    closed: op["closed"].as_bool().unwrap_or(false),
                    fill: (!op["fill"].is_null()).then(|| color(&op["fill"])),
                    stroke: parse_stroke(&op["stroke"]),
                })
                .collect();
            (name.clone(), Icon { ops })
        })
        .collect()
}

/// Every icon, old and new. A new icon of the same name as an old one replaces it.
pub fn set() -> &'static Set {
    static SET: OnceLock<Set> = OnceLock::new();
    SET.get_or_init(|| {
        let mut icons: BTreeMap<String, (Icon, Origin)> = parse_old()
            .into_iter()
            .map(|(n, i)| (n, (i, Origin::Old)))
            .collect();
        for (name, icon) in new::all()
            .into_iter()
            .chain(sketch_tools::all())
            .chain(face_icons::all())
            .chain(work_icons::all())
            .chain(inspect_icons::all())
            .chain(print_icons::all())
        {
            icons.insert(name.to_owned(), (icon, Origin::New));
        }
        Set { icons }
    })
}

impl Set {
    pub fn get(&self, name: &str) -> Option<&Icon> {
        self.icons.get(name).map(|(i, _)| i)
    }

    pub fn origin(&self, name: &str) -> Option<Origin> {
        self.icons.get(name).map(|(_, o)| *o)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.icons.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.icons.len()
    }

    pub fn is_empty(&self) -> bool {
        self.icons.is_empty()
    }
}

// ------------------------------------------------------------------ colours for a window

/// The tones of the set, so a palette can say what each becomes.
pub mod tone {
    use super::Rgba;
    pub const LINE: Rgba = [0xd5, 0xde, 0xe8, 255];
    pub const ACCENT: Rgba = [0x93, 0xa6, 0xbb, 255];
    pub const SOLID: Rgba = [0x67, 0x73, 0x7f, 255];
    pub const WARM: Rgba = [0xe0, 0xa3, 0x55, 255];
    pub const GREEN: Rgba = [0x69, 0xc2, 0x6b, 255];
    pub const RED: Rgba = [0xe0, 0x55, 0x61, 255];
}

/// The small highlight in the icons (the old program drew it orange): Mac blue, a step deeper
/// (`#006EF5` instead of `#007AFF`) on a light window so it keeps 3:1 against a hovered or selected button.
pub const HIGHLIGHT: [u8; 3] = [0x00, 0x6e, 0xf5];
/// The same blue lifted a step on a dark window, so it keeps 3:1 against a hovered or selected button.
pub const HIGHLIGHT_DARK: [u8; 3] = [0x4d, 0xa3, 0xff];

/// What colours turn into, and whether the icon is dimmed.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    map: Vec<([u8; 3], [u8; 3])>,
    pub disabled: bool,
}

impl Palette {
    /// For a dark window: the colours as drawn.
    pub fn dark() -> Palette {
        Palette {
            map: Vec::new(),
            disabled: false,
        }
    }

    /// For a dark window on the screen: the colours as drawn, with the two dimmest tones and the
    /// red lifted a step, so a stroke keeps 3:1 against a hovered or a selected button
    /// (`sf-gui/tests/ui_crisp.rs`). `dark()` stays the old program's own colours, which the
    /// oracle pictures in `oracle/icons` are compared against.
    pub fn dark_screen() -> Palette {
        Palette {
            map: vec![
                ([0x93, 0xa6, 0xbb], [0xa3, 0xb5, 0xc9]),
                ([0x67, 0x73, 0x7f], [0x84, 0x91, 0x9f]),
                ([0xe0, 0x55, 0x61], [0xf0, 0x6e, 0x78]),
                // the highlight tone: Mac blue instead of orange (Tux, 28 Oct 2026)
                ([0xe0, 0xa3, 0x55], HIGHLIGHT_DARK),
            ],
            disabled: false,
        }
    }

    /// For a light window: the silvers become slate, so they keep their steps on a pale ground.
    pub fn light() -> Palette {
        Palette {
            map: vec![
                ([0xd5, 0xde, 0xe8], [0x2c, 0x38, 0x47]),
                ([0x93, 0xa6, 0xbb], [0x4f, 0x66, 0x82]),
                ([0x67, 0x73, 0x7f], [0x6a, 0x77, 0x87]),
                ([0xe0, 0xa3, 0x55], HIGHLIGHT),
                ([0x69, 0xc2, 0x6b], [0x1f, 0x7a, 0x25]),
                ([0xe0, 0x55, 0x61], [0xc4, 0x2f, 0x3c]),
            ],
            disabled: false,
        }
    }

    pub fn dimmed(mut self) -> Palette {
        self.disabled = true;
        self
    }

    /// What a colour of the set becomes in this palette (mapped, then dimmed if disabled).
    pub fn apply(&self, c: Rgba) -> Rgba {
        let mut out = c;
        if let Some((_, to)) = self
            .map
            .iter()
            .find(|(from, _)| *from == [c[0], c[1], c[2]])
        {
            out = [to[0], to[1], to[2], c[3]];
        }
        if self.disabled {
            let grey = (0.35 * f32::from(out[0])
                + 0.45 * f32::from(out[1])
                + 0.2 * f32::from(out[2])) as u8;
            out = [grey, grey, grey, (f32::from(out[3]) * 0.45) as u8];
        }
        out
    }
}

// ------------------------------------------------------------------ pixels

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

/// The icon as a picture `size` pixels on a side, with straight (not premultiplied) RGBA bytes.
pub fn render(icon: &Icon, size: u32, palette: &Palette) -> Vec<u8> {
    let mut pixmap = Pixmap::new(size.max(1), size.max(1)).expect("a pixmap of a size");
    let scale = size as f32 / GRID;
    let transform = Transform::from_scale(scale, scale);
    for op in &icon.ops {
        let mut pb = PathBuilder::new();
        for c in &op.path {
            match *c {
                Cmd::Move(x, y) => pb.move_to(x, y),
                Cmd::Line(x, y) => pb.line_to(x, y),
                Cmd::Cubic(a, b, c2, d, x, y) => pb.cubic_to(a, b, c2, d, x, y),
            }
        }
        let Some(path) = pb.finish() else { continue };
        if let Some(f) = op.fill {
            pixmap.fill_path(
                &path,
                &paint(palette.apply(f)),
                FillRule::EvenOdd,
                transform,
                None,
            );
        }
        if let Some(s) = &op.stroke {
            let mut st = SkStroke {
                width: s.width,
                line_cap: match s.cap {
                    Cap::Flat => LineCap::Butt,
                    Cap::Square => LineCap::Square,
                    Cap::Round => LineCap::Round,
                },
                line_join: match s.join {
                    Join::Miter => LineJoin::Miter,
                    Join::Bevel => LineJoin::Bevel,
                    Join::Round => LineJoin::Round,
                },
                ..SkStroke::default()
            };
            if let Some(d) = &s.dash {
                st.dash = StrokeDash::new(d.clone(), 0.0);
            }
            pixmap.stroke_path(&path, &paint(palette.apply(s.color)), &st, transform, None);
        }
    }
    // tiny-skia keeps premultiplied bytes; hand out straight ones
    let mut out = pixmap.take();
    for px in out.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

pub use new::builder;
