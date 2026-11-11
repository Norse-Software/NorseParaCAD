//! What a surface is made of, and where a texture's tile lies on the world: the same rules as
//! the GPU viewport's (`sf-viewport`'s `Surface` and its shader), so a texture lands on the same
//! place in both pictures.

use std::sync::Arc;

use crate::scene::V3;

/// A picture a surface can be covered with: RGBA bytes, row 0 first, 8 bits per channel.
#[derive(Clone, PartialEq, Eq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Texture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Texture {{ {}x{} }}", self.width, self.height)
    }
}

impl Texture {
    /// Whether the bytes are as many as the size says (an image that is not is not used).
    pub fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.rgba.len() as u64 == u64::from(self.width) * u64::from(self.height) * 4
    }

    /// The texel in column `x`, row `y`, with the tile repeating both ways, as 0 to 1.
    pub fn texel(&self, x: i64, y: i64) -> [f64; 4] {
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let (x, y) = (x.rem_euclid(w) as usize, y.rem_euclid(h) as usize);
        let i = (y * self.width as usize + x) * 4;
        [0, 1, 2, 3].map(|k| f64::from(self.rgba[i + k]) / 255.0)
    }

    /// The colour at a tile coordinate (x along the row, y down the column, the tile is 0 to 1
    /// both ways and repeats), mixed between the four nearest texel centres (bilinear, as the
    /// viewport's sampler does). At a texel's centre it is exactly that texel.
    pub fn sample(&self, uv: [f64; 2]) -> [f64; 4] {
        let fx = uv[0] * f64::from(self.width) - 0.5;
        let fy = uv[1] * f64::from(self.height) - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let a = self.texel(x0, y0);
        let b = self.texel(x0 + 1, y0);
        let c = self.texel(x0, y0 + 1);
        let d = self.texel(x0 + 1, y0 + 1);
        [0, 1, 2, 3].map(|k| {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bottom = c[k] + (d[k] - c[k]) * tx;
            top + (bottom - top) * ty
        })
    }
}

/// How a texture is laid on a surface. Lengths are in millimetres of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mapping {
    /// Straight down the world Z axis: the point (x, y) of the world is the point of the pattern.
    #[default]
    Planar,
    /// Along the axis the normal points along most (Z, then X, then Y when equal): Z gives
    /// (x, y), X gives (y, z), Y gives (x, z).
    Box,
    /// Round the world Z axis: along the circle is the arc length (the angle from the X axis in
    /// radians times the distance from the axis), up is z. Where the normal points along Z
    /// most (the end of a cylinder) it is laid planar.
    Cylindrical,
}

/// Where a point of the world lies on the tile. The projection gives a point (u, v) in
/// millimetres; the pattern is moved by `offset_mm` and turned counter-clockwise by
/// `rotation_deg` about that offset, so with r = (u, v) - offset, c = cos(rotation),
/// s = sin(rotation) the tile coordinate is (c r.x + s r.y, c r.y - s r.x) / scale_mm.
pub fn tile_coord(
    p: V3,
    normal: V3,
    mapping: Mapping,
    scale_mm: f64,
    rotation_deg: f64,
    offset_mm: [f64; 2],
) -> [f64; 2] {
    let a = normal.map(f64::abs);
    let uv = match mapping {
        Mapping::Planar => [p[0], p[1]],
        Mapping::Box => {
            if a[2] >= a[0] && a[2] >= a[1] {
                [p[0], p[1]]
            } else if a[0] >= a[1] {
                [p[1], p[2]]
            } else {
                [p[0], p[2]]
            }
        }
        Mapping::Cylindrical => {
            if a[2] < a[0].max(a[1]) {
                [p[1].atan2(p[0]) * p[0].hypot(p[1]), p[2]]
            } else {
                [p[0], p[1]]
            }
        }
    };
    let scale = if scale_mm.is_finite() && scale_mm > 1e-9 {
        scale_mm
    } else {
        10.0
    };
    let r = [uv[0] - offset_mm[0], uv[1] - offset_mm[1]];
    let (s, c) = rotation_deg.to_radians().sin_cos();
    [(c * r[0] + s * r[1]) / scale, (c * r[1] - s * r[0]) / scale]
}

/// What a face is made of.
///
/// `colour` is the colour, or the tint a texture is multiplied by (white for none). The rest go
/// from 0 to 1: `gloss` is how sharp and strong the highlight is, `metallic` turns the highlight
/// and the mirror reflection from white to the surface's own colour, `opacity` is how much of
/// what is behind is hidden.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub colour: [u8; 3],
    pub texture: Option<Arc<Texture>>,
    pub mapping: Mapping,
    pub scale_mm: f64,
    pub rotation_deg: f64,
    pub offset_mm: [f64; 2],
    pub gloss: f64,
    pub metallic: f64,
    pub opacity: f64,
}

impl Default for Material {
    fn default() -> Self {
        Material::plain([200, 200, 200])
    }
}

fn unit(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl Material {
    /// A matt, solid colour.
    pub fn plain(colour: [u8; 3]) -> Material {
        Material {
            colour,
            texture: None,
            mapping: Mapping::Planar,
            scale_mm: 10.0,
            rotation_deg: 0.0,
            offset_mm: [0.0; 2],
            gloss: 0.0,
            metallic: 0.0,
            opacity: 1.0,
        }
    }

    pub(crate) fn gloss(&self) -> f64 {
        unit(self.gloss)
    }

    pub(crate) fn metallic(&self) -> f64 {
        unit(self.metallic)
    }

    pub(crate) fn opacity(&self) -> f64 {
        unit(self.opacity)
    }

    /// The colour at a point of the world on a face with the given normal, 0 to 1 per channel:
    /// `colour` times the texel there (when there is a usable texture).
    pub fn base_colour(&self, p: V3, normal: V3) -> [f64; 3] {
        let c = self.colour.map(|v| f64::from(v) / 255.0);
        match self.texture.as_deref().filter(|t| t.is_valid()) {
            None => c,
            Some(t) => {
                let uv = tile_coord(
                    p,
                    normal,
                    self.mapping,
                    self.scale_mm,
                    self.rotation_deg,
                    self.offset_mm,
                );
                let s = t.sample(uv);
                [c[0] * s[0], c[1] * s[1], c[2] * s[2]]
            }
        }
    }
}
