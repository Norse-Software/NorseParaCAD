//! How the cube and its buttons look. The geometry, the picking and the hiding of the cube in a
//! small view are shared (`viewcube.rs`); a style only decides colours and shapes. A new style is
//! one variant of `CubeStyle`, one file with a `Skin`, and one line in `CubeStyle::skin`.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Shape, Vec2, pos2};

use super::cement::GreyCement;
use super::obsidian::ObsidianIce;
use super::timber::DarkTimber;

/// The looks to choose from in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CubeStyle {
    /// Black glass with ice-blue engraving.
    #[default]
    ObsidianIce,
    /// Matte concrete with engraved words and dark grey glass buttons.
    GreyCement,
    /// Walnut boards with old-gold engraving (provisional until a proposal is chosen).
    DarkTimber,
}

impl CubeStyle {
    /// All of them, in the order of the list in Settings.
    pub const ALL: [CubeStyle; 3] = [
        CubeStyle::ObsidianIce,
        CubeStyle::GreyCement,
        CubeStyle::DarkTimber,
    ];

    /// The name shown to the person.
    pub fn name(self) -> &'static str {
        match self {
            CubeStyle::ObsidianIce => "Obsidian Ice",
            CubeStyle::GreyCement => "Grey cement",
            CubeStyle::DarkTimber => "Dark timber",
        }
    }

    /// The word kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            CubeStyle::ObsidianIce => "obsidian_ice",
            CubeStyle::GreyCement => "grey_cement",
            CubeStyle::DarkTimber => "dark_timber",
        }
    }

    pub fn from_key(key: &str) -> Option<CubeStyle> {
        CubeStyle::ALL.into_iter().find(|s| s.key() == key)
    }

    /// The painter of this style.
    pub fn skin(self) -> &'static dyn Skin {
        match self {
            CubeStyle::ObsidianIce => &ObsidianIce,
            CubeStyle::GreyCement => &GreyCement,
            CubeStyle::DarkTimber => &DarkTimber,
        }
    }

    /// Every colour the style paints with (the shades between them are mixes of these).
    pub fn palette(self) -> Vec<Color32> {
        self.skin().palette()
    }

    /// The pairs of ink and ground a person has to read, with the contrast each needs.
    pub fn contrast_pairs(self) -> Vec<(&'static str, Color32, Color32, f64)> {
        self.skin().contrast_pairs()
    }
}

/// Which facet is painted: the same number every frame, so a style can give each face its own
/// fixed texture. `label` is set on the six faces only.
#[derive(Debug, Clone, Copy)]
pub struct FacetInfo {
    pub id: usize,
    pub label: Option<&'static str>,
}

/// What a style paints. Everything is drawn from egui's own shapes.
pub trait Skin {
    /// Every colour used, for the test that none is too bright.
    fn palette(&self) -> Vec<Color32>;
    /// Pairs the eye has to tell apart: (what, the ink, what it lies on, the least contrast
    /// ratio it needs). A test measures them.
    fn contrast_pairs(&self) -> Vec<(&'static str, Color32, Color32, f64)> {
        Vec::new()
    }
    /// A facet (face, edge or corner) of the cube; `lighting` is 0 to 1 from the light up left,
    /// `hot` when the pointer is over it, `info` says which one it is.
    fn facet(&self, p: &Painter, pts: &[Pos2], lighting: f32, hot: bool, info: FacetInfo);
    /// The layers of a word on a face, from the bottom: how far each is moved and its colour.
    fn engraving(&self, hot: bool) -> Vec<(Vec2, Color32)>;
    /// The colour of an axis (0 x, 1 y, 2 z), for the cube's axes and the corner triad.
    fn axis(&self, k: usize) -> Color32;
    /// The small ball where the axes meet.
    fn sphere(&self, p: &Painter, c: Pos2, r: f32);
    /// The dot at the foot of the corner triad.
    fn dot(&self) -> Color32;
    fn round_button(&self, p: &Painter, c: Pos2, r: f32, hot: bool);
    fn arrow_button(&self, p: &Painter, pts: &[Pos2], tris: &[[usize; 3]], hot: bool);
    /// The strokes on a round button.
    fn glyph(&self, p: &Painter, lines: &[Vec<Pos2>], hot: bool);
}

/// `a` towards `b` by `t` (0 to 1), channel by channel.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

/// A convex polygon filled with a colour that depends on where in it you look.
pub fn gradient_fan(p: &Painter, pts: &[Pos2], colour_at: impl Fn(Pos2) -> Color32) {
    if pts.len() < 3 {
        return;
    }
    let sum = pts.iter().fold(Vec2::ZERO, |s, q| s + q.to_vec2());
    let mid = (sum / pts.len() as f32).to_pos2();
    let mut mesh = Mesh::default();
    mesh.colored_vertex(mid, colour_at(mid));
    for q in pts {
        mesh.colored_vertex(*q, colour_at(*q));
    }
    for i in 0..pts.len() {
        mesh.add_triangle(0, 1 + i as u32, 1 + ((i + 1) % pts.len()) as u32);
    }
    p.add(Shape::mesh(mesh));
}

/// A polygon given as points and triangles over them, with a colour by place.
pub fn gradient_tris(
    p: &Painter,
    pts: &[Pos2],
    tris: &[[usize; 3]],
    colour_at: impl Fn(Pos2) -> Color32,
) {
    let mut mesh = Mesh::default();
    for q in pts {
        mesh.colored_vertex(*q, colour_at(*q));
    }
    for t in tris {
        mesh.add_triangle(t[0] as u32, t[1] as u32, t[2] as u32);
    }
    p.add(Shape::mesh(mesh));
}

/// The points of a circle.
pub fn circle_points(c: Pos2, r: f32, n: usize) -> Vec<Pos2> {
    (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            pos2(c.x + r * a.cos(), c.y + r * a.sin())
        })
        .collect()
}
