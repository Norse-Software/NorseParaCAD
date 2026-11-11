//! A realistic still picture, traced on the processor: for reports, sales pictures and the
//! frames of an animation. A ray tracer (Whitted style) over triangles in a bounding volume
//! hierarchy, with soft shadows from a disc light, a mirror bounce, see-through surfaces,
//! ambient occlusion by sampling, a sky and an optional ground that catches shadows.
//!
//! # The shading model
//!
//! Colours are display values from 0 to 1 (a byte divided by 255), the same space the viewport
//! lights in; there is no gamma step. A ray that meets a face at point P:
//!
//! - n is the corner normals mixed by the hit's barycentric weights, made unit length and turned
//!   to face the ray (n . d < 0); v = -d.
//! - C is the material's colour times the texel at P ([`Material::base_colour`]); g, m and a are
//!   gloss, metallic and opacity, each clamped to 0..1.
//! - S = (1 - m) white + m C is the colour of highlights and reflections; e = 8 + 120 g.
//! - For each light (key and fill) with unit direction L towards it, intensity E (per channel)
//!   and visibility V (the share of shadow rays that reach it, times what see-through surfaces
//!   let pass; 1 without shadows): when n . L > 0,
//!   diffuse += E V (n . L) and spec += E V g max(n . h, 0)^e with h = unit(L + v).
//! - ao is the share of `ao_samples` cosine-weighted rays from P, `ao_distance` long, that meet
//!   nothing (1 without them); `ambient` is a colour.
//! - local = C (ambient ao + diffuse) + S spec.
//! - With reflections, r = g m: surface = (1 - r) local + r S reflected, where reflected is what
//!   the mirror ray d - 2 (d . n) n sees.
//! - With a < 1 the ray goes on through unbent: result = a surface + (1 - a) T behind with the
//!   tint T = (1 - a) white + a C. A shadow ray through such a surface is multiplied by
//!   (1 - a) T.
//!
//! A ray that meets nothing sees the sky: horizon + (sky_top - horizon) clamp(d.z, 0, 1). What
//! the camera sees there is the [`Background`]. The ground is the plane z = `ground.z` seen from
//! above. With the sky as background it is a matt surface of its colour G lit as above
//! (G (ambient ao + diffuse), normal +Z, no highlight). With another background it only catches
//! shadows: with k = mean(lit) / mean(lit with nothing in the way), a colour background is
//! drawn times k and a transparent one becomes black with alpha 1 - k.
//!
//! More light (F15.1a): `suns` are further lights far away, shading exactly like the key
//! (with their own softness and shadows). A [`PointLight`] sits at a place: for a point P and
//! a unit direction L to its middle at distance r, a surface with normal n gets
//! E (n . L) f / r^2 per channel, where E is the light's colour (the light at 1 unit away) and
//! f the spot factor (1 for a point light; for a spot, 1 inside 80 % of the half angle, falling
//! smoothly to 0 at the half angle). Its shadow rays go to points of the disc of its `radius`
//! across the direction (a hard shadow at radius 0). The result of the lights is multiplied
//! by 2^`exposure` at the end, before the colour is cut to 0..1 and made bytes.
//!
//! A sky picture (F15.1b, [`Hdri`]): with `hdri` set, what a ray that meets nothing sees (and
//! what a mirror shows) is the picture's light along d, and `ambient ao` is replaced by
//! A = mean over m cosine-weighted rays (m = max(`ao_samples`, 4)) of L(dir) T(dir), L the
//! light of the picture in that direction and T what the geometry lets through (1 when
//! `ao_samples` is 0). A constant sky of light L therefore lights an open surface with L. The
//! key, fill and further lights stay as the options say.
//!
//! Each pixel takes `samples` rays: the first through its centre, the others at random places
//! in it. All random numbers come from the seed and the pixel, so a picture is
//! the same however many threads draw it.

mod bvh;
mod material;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub use bvh::{Bvh, RayHit};
pub use material::{Mapping, Material, Texture, tile_coord};

use crate::camera::{Camera, Projection};
use crate::hdri::Hdri;
use crate::raster::RenderError;
use crate::scene::V3;

/// The largest side of a traced picture, in pixels.
pub const MAX_TRACE_SIDE: u32 = 4096;

/// A triangle with a normal at each corner and the number of its material.
#[derive(Debug, Clone, PartialEq)]
pub struct TraceTriangle {
    pub p: [V3; 3],
    pub n: [V3; 3],
    pub material: u32,
}

/// What is traced: triangles and the materials they name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TraceScene {
    pub triangles: Vec<TraceTriangle>,
    pub materials: Vec<Material>,
}

impl TraceScene {
    /// Add a material and give its number.
    pub fn add_material(&mut self, m: Material) -> u32 {
        self.materials.push(m);
        (self.materials.len() - 1) as u32
    }

    /// Add a mesh given as flat lists (three numbers a position, three a normal, three indices
    /// a triangle), all of one material.
    pub fn add_mesh(&mut self, positions: &[f64], normals: &[f64], indices: &[u32], material: u32) {
        let at = |list: &[f64], i: u32| {
            let k = i as usize * 3;
            [list[k], list[k + 1], list[k + 2]]
        };
        for t in indices.as_chunks::<3>().0 {
            let p = [
                at(positions, t[0]),
                at(positions, t[1]),
                at(positions, t[2]),
            ];
            let n = if normals.len() == positions.len() {
                [at(normals, t[0]), at(normals, t[1]), at(normals, t[2])]
            } else {
                [flat_normal(&p); 3]
            };
            self.triangles.push(TraceTriangle { p, n, material });
        }
    }

    /// The box round the triangles, or `None` when there are none.
    pub fn bounds(&self) -> Option<(V3, V3)> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in self.triangles.iter().flat_map(|t| t.p.iter()) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (!self.triangles.is_empty()).then_some((lo, hi))
    }
}

/// A light far away (like the sun): it shines along `-direction`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    /// Towards the light (made unit length when used).
    pub direction: V3,
    /// How strong, per channel.
    pub colour: [f64; 3],
    /// The angle from the middle of the light's disc to its edge, in degrees: 0 gives hard
    /// shadows.
    pub radius_deg: f64,
    /// Whether things cast shadows from it.
    pub shadows: bool,
}

/// A light with a place: it shines on everything round it, the weaker the further away
/// (the square of the distance), and a spot only inside a cone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointLight {
    pub position: V3,
    /// The colour times the strength it has 1 unit away (scene units, per channel).
    pub colour: [f64; 3],
    /// The radius of the lamp, in scene units: 0 gives hard shadows, more gives soft ones.
    pub radius: f64,
    /// `Some((direction, cone_deg))` makes it a spot that shines along `direction` (made unit
    /// length when used) inside a cone of `cone_deg` degrees across; `None` shines all round.
    pub spot: Option<(V3, f64)>,
    /// Whether things cast shadows from it.
    pub shadows: bool,
}

/// The most point lights a picture can have.
pub const MAX_POINT_LIGHTS: usize = 16;
/// The most further far-away lights a picture can have.
pub const MAX_SUNS: usize = 8;

/// The key light, the fill light and the ambient colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lights {
    pub key: Light,
    pub fill: Light,
    pub ambient: [f64; 3],
}

impl Lights {
    /// A studio set-up that turns with the camera: the key light above, to the left of and
    /// behind the viewer (casting soft shadows), a weaker fill from the right without shadows.
    pub fn studio(cam: &Camera) -> Lights {
        let (r, u, f) = cam.basis();
        // the camera's own right and back, flattened onto the ground (or its up, looking down)
        let flat = |v: V3| unit([v[0], v[1], 0.0]);
        let back = if f[2].abs() > 0.95 {
            flat(scale(u, -f[2].signum()))
        } else {
            flat(scale(f, -1.0))
        };
        let right = unit(cross(back, [0.0, 0.0, 1.0]));
        let right = if dot(right, r) < 0.0 {
            scale(right, -1.0)
        } else {
            right
        };
        let key = unit(add(
            add(scale(back, 0.55), scale(right, -0.45)),
            [0.0, 0.0, 1.0],
        ));
        let fill = unit(add(
            add(scale(back, 0.6), scale(right, 0.8)),
            [0.0, 0.0, 0.35],
        ));
        Lights {
            key: Light {
                direction: key,
                colour: [0.78, 0.76, 0.72],
                radius_deg: 3.0,
                shadows: true,
            },
            fill: Light {
                direction: fill,
                colour: [0.22, 0.24, 0.27],
                radius_deg: 0.0,
                shadows: false,
            },
            ambient: [0.26, 0.27, 0.29],
        }
    }
}

impl Default for Lights {
    /// Lights fixed in the world: the key from front left above, the fill from the right.
    fn default() -> Self {
        Lights {
            key: Light {
                direction: unit([-0.5, -0.8, 1.2]),
                colour: [0.78, 0.76, 0.72],
                radius_deg: 3.0,
                shadows: true,
            },
            fill: Light {
                direction: unit([0.9, -0.4, 0.35]),
                colour: [0.22, 0.24, 0.27],
                radius_deg: 0.0,
                shadows: false,
            },
            ambient: [0.26, 0.27, 0.29],
        }
    }
}

/// What a ray that meets nothing sees: a sky that goes from `horizon` (level and below) to
/// `sky_top` (straight up), 0 to 1 per channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Environment {
    pub sky_top: [f64; 3],
    pub horizon: [f64; 3],
}

impl Default for Environment {
    fn default() -> Self {
        Environment {
            sky_top: [0.52, 0.66, 0.86],
            horizon: [0.92, 0.93, 0.95],
        }
    }
}

impl Environment {
    /// The sky along a unit direction.
    pub fn sky(&self, d: V3) -> [f64; 3] {
        let t = d[2].clamp(0.0, 1.0);
        [0, 1, 2].map(|k| self.horizon[k] + (self.sky_top[k] - self.horizon[k]) * t)
    }
}

/// What the camera sees where there is nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Background {
    /// The sky of the environment.
    Sky,
    /// One colour.
    Colour([u8; 3]),
    /// Nothing: alpha 0.
    Transparent,
}

/// A floor under the model: the plane z = `z`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ground {
    pub z: f64,
    pub colour: [u8; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct TraceOptions {
    pub width: u32,
    pub height: u32,
    /// Rays per pixel (anti-aliasing), 1 to 1024.
    pub samples: u32,
    /// Where every random number comes from.
    pub seed: u64,
    /// Shadow rays to the key light per hit, 1 to 256 (1 gives a hard shadow along its middle).
    pub shadow_samples: u32,
    /// Ambient occlusion rays per hit, 0 (off) to 256.
    pub ao_samples: u32,
    /// How far an ambient occlusion ray looks, in millimetres; 0 or less is a fifth of the
    /// scene's size.
    pub ao_distance: f64,
    pub shadows: bool,
    pub reflections: bool,
    /// How many times a ray may bounce or pass through a surface.
    pub max_depth: u32,
    pub background: Background,
    pub environment: Environment,
    /// A picture of the sky (F15.1b): when set it replaces the sky of `environment` for what
    /// rays see and gives the diffuse light in place of `lights.ambient` (None: the plain sky).
    pub hdri: Option<Arc<Hdri>>,
    pub ground: Option<Ground>,
    pub lights: Lights,
    /// Further lights far away, besides the key and the fill (none: [`TraceOptions::new`]).
    pub suns: Vec<Light>,
    /// Lights with a place (none: [`TraceOptions::new`]).
    pub point_lights: Vec<PointLight>,
    /// Stops: the light is multiplied by 2^exposure at the end (0: unchanged).
    pub exposure: f64,
    /// Threads to draw with; 0 is as many as the machine has.
    pub threads: usize,
}

impl TraceOptions {
    /// Final quality at the given size: 4 rays a pixel, soft shadows, reflections, ambient
    /// occlusion, the sky, no ground, lights fixed in the world.
    pub fn new(width: u32, height: u32) -> TraceOptions {
        TraceOptions {
            width,
            height,
            samples: 4,
            seed: 1,
            shadow_samples: 8,
            ao_samples: 8,
            ao_distance: 0.0,
            shadows: true,
            reflections: true,
            max_depth: 4,
            background: Background::Sky,
            environment: Environment::default(),
            hdri: None,
            ground: None,
            lights: Lights::default(),
            suns: Vec::new(),
            point_lights: Vec::new(),
            exposure: 0.0,
            threads: 0,
        }
    }

    /// A quick look: one ray a pixel, hard shadows, no reflections, no ambient occlusion.
    pub fn preview(width: u32, height: u32) -> TraceOptions {
        TraceOptions {
            samples: 1,
            shadow_samples: 1,
            ao_samples: 0,
            reflections: false,
            ..TraceOptions::new(width, height)
        }
    }
}

/// A finished picture: four bytes per pixel (RGBA, not premultiplied), rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RgbaImage {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

/// How the picture went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceStats {
    pub seconds: f64,
    /// Every ray traced: from the camera, to the lights, for occlusion, mirrored and through.
    pub rays: u64,
    pub primary_rays: u64,
    pub triangles: usize,
    pub bvh_nodes: usize,
    pub threads: usize,
}

/// The ray through a point of the picture (pixels, y down) of a camera: its start and unit
/// direction. The same as the viewport camera's `ray`: a parallel view starts the ray on the
/// eye's plane, a perspective one at the eye.
pub fn primary_ray(cam: &Camera, px: f64, py: f64, width: f64, height: f64) -> (V3, V3) {
    let (r, u, f) = cam.basis();
    let aspect = width / height;
    let nx = (px / width - 0.5) * aspect;
    let ny = 0.5 - py / height;
    match cam.projection {
        Projection::Orthographic => {
            let h = cam.ortho_height;
            let o = [0, 1, 2].map(|i| cam.eye[i] + r[i] * nx * h + u[i] * ny * h);
            (o, f)
        }
        Projection::Perspective { fov_deg } => {
            let t2 = 2.0 * (fov_deg.to_radians() / 2.0).tan();
            let d = [0, 1, 2].map(|i| f[i] + r[i] * nx * t2 + u[i] * ny * t2);
            (cam.eye, unit(d))
        }
    }
}

/// The picture as PNG bytes (RGBA).
pub fn encode_png_rgba(image: &RgbaImage) -> Result<Vec<u8>, RenderError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| RenderError(e.to_string()))?;
    writer
        .write_image_data(&image.rgba)
        .map_err(|e| RenderError(e.to_string()))?;
    writer.finish().map_err(|e| RenderError(e.to_string()))?;
    Ok(out)
}

// ------------------------------------------------------------------ vectors

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: V3) -> V3 {
    let n = dot(v, v).sqrt();
    if n < 1e-300 || !n.is_finite() {
        [0.0, 0.0, 1.0]
    } else {
        scale(v, 1.0 / n)
    }
}

/// How much of a spot reaches a direction `cos_a` (the cosine of the angle from its axis) away
/// from the axis: 1 inside 80 % of the half angle, 0 outside the half angle, a smooth step
/// between.
fn spot_factor(cos_a: f64, cone_deg: f64) -> f64 {
    let half = (cone_deg / 2.0).to_radians();
    let (outer, inner) = (half.cos(), (half * 0.8).cos());
    let t = ((cos_a - outer) / (inner - outer)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn flat_normal(p: &[V3; 3]) -> V3 {
    unit(cross(sub(p[1], p[0]), sub(p[2], p[0])))
}

fn mul(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn mean(a: [f64; 3]) -> f64 {
    (a[0] + a[1] + a[2]) / 3.0
}

const WHITE: [f64; 3] = [1.0; 3];

/// Two unit vectors square to `n` and to each other.
fn basis_round(n: V3) -> (V3, V3) {
    let a = if n[0].abs() > 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let t = unit(cross(n, a));
    (t, cross(n, t))
}

// ------------------------------------------------------------------ random numbers

/// SplitMix64: small, fast and good enough for sampling.
struct Rng(u64);

impl Rng {
    fn for_pixel(seed: u64, x: u32, y: u32) -> Rng {
        let mut r =
            Rng(seed ^ (u64::from(x) << 32 | u64::from(y)).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        r.next();
        r.next();
        r
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 to 1, never 1.
    fn float(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A point in the unit disc, spread evenly.
    fn disc(&mut self) -> (f64, f64) {
        let r = self.float().sqrt();
        let a = std::f64::consts::TAU * self.float();
        (r * a.cos(), r * a.sin())
    }
}

// ------------------------------------------------------------------ the tracer

struct Ctx<'a> {
    scene: &'a TraceScene,
    bvh: Bvh,
    o: &'a TraceOptions,
    key: V3,
    fill: V3,
    /// The directions to the further far-away lights, unit length.
    suns: Vec<V3>,
    /// The directions the spots shine along, unit length (zero for the others).
    spot_axes: Vec<V3>,
    eps: f64,
    ao_distance: f64,
    /// The ground is a surface every ray sees (with the sky), not only a shadow catcher.
    solid_ground: bool,
}

struct Worker {
    rng: Rng,
    rays: u64,
}

impl Ctx<'_> {
    /// The sky along a unit direction: the sky picture when there is one.
    fn sky(&self, d: V3) -> [f64; 3] {
        match &self.o.hdri {
            Some(h) => h.radiance(d),
            None => self.o.environment.sky(d),
        }
    }

    /// The light from the sky on a surface with unit normal `n` at `p`, divided by pi (what
    /// `ambient * ao` is without a sky picture), and the same with nothing in the way.
    fn ambient(&self, w: &mut Worker, p: V3, n: V3) -> ([f64; 3], [f64; 3]) {
        let Some(h) = &self.o.hdri else {
            let ao = self.occlusion(w, p, n);
            let amb = self.o.lights.ambient;
            return (scale(amb, ao), amb);
        };
        // cosine-weighted rays: the mean of the light they bring is the light on the surface
        // over pi
        let k = self.o.ao_samples.max(4);
        let test = self.o.ao_samples > 0;
        let (t1, t2) = basis_round(n);
        let (mut lit, mut open) = ([0.0; 3], [0.0; 3]);
        for _ in 0..k {
            let (a, b) = w.rng.disc();
            let z = (1.0 - a * a - b * b).max(0.0).sqrt();
            let dir = unit(add(add(scale(t1, a), scale(t2, b)), scale(n, z)));
            let l = h.radiance(dir);
            open = add(open, l);
            lit = add(
                lit,
                if test {
                    mul(l, self.transmittance(w, p, dir, f64::INFINITY))
                } else {
                    l
                },
            );
        }
        let inv = 1.0 / f64::from(k);
        (scale(lit, inv), scale(open, inv))
    }

    fn background(&self, d: V3) -> ([f64; 3], f64) {
        match self.o.background {
            Background::Sky => (self.sky(d), 1.0),
            Background::Colour(c) => (c.map(|v| f64::from(v) / 255.0), 1.0),
            Background::Transparent => ([0.0; 3], 0.0),
        }
    }

    fn ground_hit(&self, o: V3, d: V3, camera: bool) -> Option<f64> {
        let g = self.o.ground?;
        if !(self.solid_ground || camera) || d[2] >= -1e-12 || o[2] <= g.z {
            return None;
        }
        Some((g.z - o[2]) / d[2])
    }

    /// The colour and alpha a ray brings back. `camera` is true for the camera's rays and their
    /// continuations through see-through surfaces.
    fn radiance(&self, w: &mut Worker, o: V3, d: V3, depth: u32, camera: bool) -> ([f64; 3], f64) {
        w.rays += 1;
        let tg = self.ground_hit(o, d, camera);
        let tm = self.bvh.intersect(o, d, 0.0, tg.unwrap_or(f64::INFINITY));
        match (tm, tg) {
            (Some(h), _) => self.surface(w, o, d, &h, depth, camera),
            (None, Some(t)) => self.ground(w, add(o, scale(d, t)), d),
            (None, None) => {
                if camera {
                    self.background(d)
                } else {
                    (self.sky(d), 1.0)
                }
            }
        }
    }

    /// The colour of a surface's material at a hit, and its opacity.
    fn look(&self, h: &RayHit, p: V3) -> ([f64; 3], f64, &Material) {
        let t = &self.scene.triangles[h.triangle as usize];
        let m = &self.scene.materials[t.material as usize];
        let n = self.smooth_normal(t, h);
        (m.base_colour(p, n), m.opacity(), m)
    }

    fn smooth_normal(&self, t: &TraceTriangle, h: &RayHit) -> V3 {
        let w0 = 1.0 - h.u - h.v;
        let n = [0, 1, 2].map(|k| w0 * t.n[0][k] + h.u * t.n[1][k] + h.v * t.n[2][k]);
        if dot(n, n) < 1e-24 || !n.iter().all(|c| c.is_finite()) {
            flat_normal(&t.p)
        } else {
            unit(n)
        }
    }

    /// How much of a light comes along a ray from `o` (per channel): see-through surfaces let
    /// (1 - a) T through, solid ones nothing, and the ground blocks what comes from below it.
    fn transmittance(&self, w: &mut Worker, o: V3, d: V3, reach: f64) -> [f64; 3] {
        w.rays += 1;
        if let Some(g) = self.o.ground
            && d[2] < 0.0
            && (o[2] - g.z) < -d[2] * reach
        {
            return [0.0; 3];
        }
        let mut pass = WHITE;
        self.bvh.each_hit(o, d, 0.0, reach, |h| {
            let p = add(o, scale(d, h.t));
            let (c, a, _) = self.look(&h, p);
            pass = mul(pass, scale(mix(WHITE, c, a), 1.0 - a));
            pass.iter().all(|v| *v < 1e-4)
        });
        pass
    }

    /// The light from one light that reaches a point (shadows sampled over its disc).
    fn visibility(&self, w: &mut Worker, p: V3, l: V3, light: &Light) -> [f64; 3] {
        if !(self.o.shadows && light.shadows) {
            return WHITE;
        }
        let n = self.o.shadow_samples.max(1);
        let radius = light.radius_deg.to_radians().tan().max(0.0);
        if n == 1 || radius == 0.0 {
            return self.transmittance(w, p, l, f64::INFINITY);
        }
        let (t1, t2) = basis_round(l);
        let mut sum = [0.0; 3];
        for _ in 0..n {
            let (a, b) = w.rng.disc();
            let dir = unit(add(l, add(scale(t1, a * radius), scale(t2, b * radius))));
            let v = self.transmittance(w, p, dir, f64::INFINITY);
            sum = add(sum, v);
        }
        scale(sum, 1.0 / f64::from(n))
    }

    /// The share of a point light that reaches `p`: shadow rays go to points of the lamp's disc.
    fn point_visibility(&self, w: &mut Worker, p: V3, light: &PointLight) -> [f64; 3] {
        if !(self.o.shadows && light.shadows) {
            return WHITE;
        }
        let n = self.o.shadow_samples.max(1);
        let to = sub(light.position, p);
        let l = unit(to);
        if n == 1 || light.radius <= 0.0 {
            return self.transmittance(w, p, l, dot(to, to).sqrt());
        }
        let (t1, t2) = basis_round(l);
        let mut sum = [0.0; 3];
        for _ in 0..n {
            let (a, b) = w.rng.disc();
            let target = add(
                light.position,
                add(scale(t1, a * light.radius), scale(t2, b * light.radius)),
            );
            let d = sub(target, p);
            let reach = dot(d, d).sqrt();
            sum = add(sum, self.transmittance(w, p, unit(d), reach));
        }
        scale(sum, 1.0 / f64::from(n))
    }

    /// The share of the hemisphere round `n` that is open.
    fn occlusion(&self, w: &mut Worker, p: V3, n: V3) -> f64 {
        let k = self.o.ao_samples;
        if k == 0 {
            return 1.0;
        }
        let (t1, t2) = basis_round(n);
        let mut open = 0.0;
        for _ in 0..k {
            let (a, b) = w.rng.disc();
            let z = (1.0 - a * a - b * b).max(0.0).sqrt();
            let dir = unit(add(add(scale(t1, a), scale(t2, b)), scale(n, z)));
            open += mean(self.transmittance(w, p, dir, self.ao_distance));
        }
        open / f64::from(k)
    }

    /// Diffuse and highlight light at a point with normal `n` seen along `-v`, and the light as
    /// it would be with nothing in the way.
    fn lights(
        &self,
        w: &mut Worker,
        p: V3,
        n: V3,
        v: V3,
        gloss: f64,
    ) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let (mut diffuse, mut spec, mut open) = ([0.0; 3], [0.0; 3], [0.0; 3]);
        let e = 8.0 + 120.0 * gloss;
        for (l, light) in [
            (self.key, &self.o.lights.key),
            (self.fill, &self.o.lights.fill),
        ] {
            let c = dot(n, l);
            if c <= 0.0 {
                continue;
            }
            let vis = self.visibility(w, p, l, light);
            let lit = mul(light.colour, vis);
            diffuse = add(diffuse, scale(lit, c));
            open = add(open, scale(light.colour, c));
            if gloss > 0.0 {
                let h = unit(add(l, v));
                spec = add(spec, scale(lit, gloss * dot(n, h).max(0.0).powf(e)));
            }
        }
        for (l, light) in self.suns.iter().zip(&self.o.suns) {
            let c = dot(n, *l);
            if c <= 0.0 {
                continue;
            }
            let vis = self.visibility(w, p, *l, light);
            let lit = mul(light.colour, vis);
            diffuse = add(diffuse, scale(lit, c));
            open = add(open, scale(light.colour, c));
            if gloss > 0.0 {
                let h = unit(add(*l, v));
                spec = add(spec, scale(lit, gloss * dot(n, h).max(0.0).powf(e)));
            }
        }
        for (k, light) in self.o.point_lights.iter().enumerate() {
            let to = sub(light.position, p);
            let r2 = dot(to, to);
            if r2 < 1e-24 {
                continue;
            }
            let l = scale(to, 1.0 / r2.sqrt());
            let c = dot(n, l);
            if c <= 0.0 {
                continue;
            }
            let f = match light.spot {
                None => 1.0,
                Some((_, cone)) => spot_factor(dot(self.spot_axes[k], scale(l, -1.0)), cone),
            };
            if f <= 0.0 {
                continue;
            }
            let full = scale(light.colour, f / r2);
            let vis = self.point_visibility(w, p, light);
            let lit = mul(full, vis);
            diffuse = add(diffuse, scale(lit, c));
            open = add(open, scale(full, c));
            if gloss > 0.0 {
                let h = unit(add(l, v));
                spec = add(spec, scale(lit, gloss * dot(n, h).max(0.0).powf(e)));
            }
        }
        (diffuse, spec, open)
    }

    fn ground(&self, w: &mut Worker, p: V3, d: V3) -> ([f64; 3], f64) {
        let n = [0.0, 0.0, 1.0];
        let p = add(p, scale(n, self.eps));
        let (diffuse, _, open) = self.lights(w, p, n, scale(d, -1.0), 0.0);
        let (ambient, amb) = self.ambient(w, p, n);
        let lit = add(ambient, diffuse);
        if self.solid_ground {
            let g = self
                .o
                .ground
                .map_or([0.8; 3], |g| g.colour.map(|v| f64::from(v) / 255.0));
            return (mul(g, lit), 1.0);
        }
        let full = mean(add(amb, open));
        let k = if full > 0.0 {
            (mean(lit) / full).clamp(0.0, 1.0)
        } else {
            1.0
        };
        match self.o.background {
            Background::Transparent => ([0.0; 3], 1.0 - k),
            _ => {
                let (bg, a) = self.background(d);
                (scale(bg, k), a)
            }
        }
    }

    fn surface(
        &self,
        w: &mut Worker,
        o: V3,
        d: V3,
        h: &RayHit,
        depth: u32,
        camera: bool,
    ) -> ([f64; 3], f64) {
        let t = &self.scene.triangles[h.triangle as usize];
        let p = add(o, scale(d, h.t));
        let mut ng = flat_normal(&t.p);
        if dot(ng, d) > 0.0 {
            ng = scale(ng, -1.0);
        }
        let (c, alpha, m) = self.look(h, p);
        let mut n = self.smooth_normal(t, h);
        if dot(n, d) > 0.0 {
            n = scale(n, -1.0);
        }
        let v = scale(d, -1.0);
        let (gloss, metal) = (m.gloss(), m.metallic());
        let s = mix(WHITE, c, metal);
        let out = add(p, scale(ng, self.eps));
        let (diffuse, spec, _) = self.lights(w, out, n, v, gloss);
        let (ambient, _) = self.ambient(w, out, n);
        let local = add(mul(c, add(ambient, diffuse)), mul(s, spec));
        let r = gloss * metal;
        let mut colour = local;
        if self.o.reflections && r > 0.0 && depth < self.o.max_depth {
            let dir = unit(sub(d, scale(n, 2.0 * dot(d, n))));
            let (seen, _) = self.radiance(w, out, dir, depth + 1, false);
            colour = add(scale(local, 1.0 - r), scale(mul(s, seen), r));
        }
        if alpha < 1.0 && depth < self.o.max_depth {
            let through = sub(p, scale(ng, self.eps));
            let (behind, ba) = self.radiance(w, through, d, depth + 1, camera);
            let tint = mix(WHITE, c, alpha);
            let a_out = alpha + (1.0 - alpha) * ba;
            let premul = add(
                scale(colour, alpha),
                scale(mul(tint, behind), (1.0 - alpha) * ba),
            );
            let rgb = if a_out > 0.0 {
                scale(premul, 1.0 / a_out)
            } else {
                [0.0; 3]
            };
            return (rgb, a_out);
        }
        (colour, 1.0)
    }
}

fn check(scene: &TraceScene, cam: &Camera, o: &TraceOptions) -> Result<(), RenderError> {
    let err = |m: String| Err(RenderError(m));
    let (w, h) = (o.width, o.height);
    if w == 0 || h == 0 || w > MAX_TRACE_SIDE || h > MAX_TRACE_SIDE {
        return err(format!(
            "the image must be from 1 to {MAX_TRACE_SIDE} pixels each way, not {w} x {h}"
        ));
    }
    if !(1..=1024).contains(&o.samples) {
        return err(format!("samples must be from 1 to 1024, not {}", o.samples));
    }
    if !(1..=256).contains(&o.shadow_samples) {
        return err(format!(
            "shadow_samples must be from 1 to 256, not {}",
            o.shadow_samples
        ));
    }
    if o.ao_samples > 256 {
        return err(format!(
            "ao_samples must be from 0 to 256, not {}",
            o.ao_samples
        ));
    }
    if o.max_depth > 16 {
        return err(format!("max_depth must be at most 16, not {}", o.max_depth));
    }
    if o.threads > 1024 {
        return err(format!("threads must be at most 1024, not {}", o.threads));
    }
    let finite = |v: &[f64]| v.iter().all(|c| c.is_finite());
    if !finite(&cam.eye) || !finite(&cam.target) || !finite(&cam.up) {
        return err("the camera's eye, target and up must be numbers".to_owned());
    }
    if dot(sub(cam.target, cam.eye), sub(cam.target, cam.eye)) < 1e-24 {
        return err("the camera's eye and target must not be the same point".to_owned());
    }
    match cam.projection {
        Projection::Orthographic => {
            if !(cam.ortho_height.is_finite() && cam.ortho_height > 0.0) {
                return err(format!(
                    "a parallel view needs a height above 0, not {}",
                    cam.ortho_height
                ));
            }
        }
        Projection::Perspective { fov_deg } => {
            if !(fov_deg.is_finite() && fov_deg > 0.0 && fov_deg < 179.0) {
                return err(format!(
                    "the field of view must be between 0 and 179 degrees, not {fov_deg}"
                ));
            }
        }
    }
    if !(o.exposure.is_finite() && o.exposure.abs() <= 16.0) {
        return err(format!(
            "exposure must be from -16 to 16 stops, not {}",
            o.exposure
        ));
    }
    if o.suns.len() > MAX_SUNS {
        return err(format!(
            "at most {MAX_SUNS} further far-away lights, not {}",
            o.suns.len()
        ));
    }
    if o.point_lights.len() > MAX_POINT_LIGHTS {
        return err(format!(
            "at most {MAX_POINT_LIGHTS} point lights, not {}",
            o.point_lights.len()
        ));
    }
    let good_colour = |c: &[f64; 3]| c.iter().all(|v| v.is_finite() && *v >= 0.0);
    for (i, s) in o.suns.iter().enumerate() {
        if !(finite(&s.direction) && good_colour(&s.colour) && s.radius_deg.is_finite()) {
            return err(format!(
                "far-away light {i} needs a direction, a colour from 0 up and a radius that are numbers"
            ));
        }
    }
    for (i, l) in o.point_lights.iter().enumerate() {
        if !(finite(&l.position)
            && good_colour(&l.colour)
            && l.radius.is_finite()
            && l.radius >= 0.0)
        {
            return err(format!(
                "point light {i} needs a position, a colour from 0 up and a radius from 0 that are numbers"
            ));
        }
        if let Some((d, cone)) = l.spot
            && !(finite(&d) && dot(d, d) > 1e-24 && cone.is_finite() && cone > 0.0 && cone <= 180.0)
        {
            return err(format!(
                "the spot {i} needs a direction and a cone from above 0 to 180 degrees"
            ));
        }
    }
    if let Some(g) = o.ground
        && !g.z.is_finite()
    {
        return err("the ground's height must be a number".to_owned());
    }
    for (i, t) in scene.triangles.iter().enumerate() {
        if t.material as usize >= scene.materials.len() {
            return err(format!(
                "triangle {i} names material {}, but there are only {}",
                t.material,
                scene.materials.len()
            ));
        }
        if !t.p.iter().all(|p| finite(p)) {
            return err(format!("triangle {i} has a corner that is not a number"));
        }
    }
    Ok(())
}

/// Trace a picture.
pub fn render_trace(
    scene: &TraceScene,
    cam: &Camera,
    options: &TraceOptions,
) -> Result<(RgbaImage, TraceStats), RenderError> {
    render_trace_progress(scene, cam, options, &|_, _| {})
}

/// Trace a picture, saying after each band of rows how many rows of how many are done.
pub fn render_trace_progress(
    scene: &TraceScene,
    cam: &Camera,
    options: &TraceOptions,
    progress: &(dyn Fn(u32, u32) + Sync),
) -> Result<(RgbaImage, TraceStats), RenderError> {
    check(scene, cam, options)?;
    let started = Instant::now();
    let tris: Vec<[V3; 3]> = scene.triangles.iter().map(|t| t.p).collect();
    let bvh = Bvh::build(&tris);
    let (lo, hi) = scene.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let size = dot(sub(hi, lo), sub(hi, lo)).sqrt().max(1e-3);
    let centre = scale(add(lo, hi), 0.5);
    let ctx = Ctx {
        scene,
        bvh,
        o: options,
        key: unit(options.lights.key.direction),
        fill: unit(options.lights.fill.direction),
        suns: options.suns.iter().map(|s| unit(s.direction)).collect(),
        spot_axes: options
            .point_lights
            .iter()
            .map(|l| l.spot.map_or([0.0; 3], |(d, _)| unit(d)))
            .collect(),
        eps: size * 1e-6,
        ao_distance: if options.ao_distance > 0.0 && options.ao_distance.is_finite() {
            options.ao_distance
        } else {
            size * 0.2
        },
        solid_ground: options.background == Background::Sky,
    };
    // a parallel view's rays start far enough back that nothing is behind them
    let (_, _, f) = cam.basis();
    let back = match cam.projection {
        Projection::Orthographic => {
            2.0 * (size + dot(sub(cam.eye, centre), sub(cam.eye, centre)).sqrt())
        }
        Projection::Perspective { .. } => 0.0,
    };
    let (w, h) = (options.width, options.height);
    let threads = if options.threads == 0 {
        std::thread::available_parallelism().map_or(1, |n| n.get())
    } else {
        options.threads
    }
    .clamp(1, h as usize);
    const BAND: u32 = 4;
    let bands = h.div_ceil(BAND) as usize;
    let next = AtomicUsize::new(0);
    let done_rows = AtomicUsize::new(0);
    let finished: Mutex<Vec<(usize, Vec<u8>)>> = Mutex::new(Vec::with_capacity(bands));
    let rays = std::sync::atomic::AtomicU64::new(0);
    let samples = options.samples;
    let gain = 2f64.powf(options.exposure);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut own_rays = 0;
                loop {
                    let band = next.fetch_add(1, Ordering::Relaxed);
                    if band >= bands {
                        break;
                    }
                    let y0 = band as u32 * BAND;
                    let y1 = (y0 + BAND).min(h);
                    let mut bytes = Vec::with_capacity(((y1 - y0) * w * 4) as usize);
                    for y in y0..y1 {
                        for x in 0..w {
                            let mut wk = Worker {
                                rng: Rng::for_pixel(options.seed, x, y),
                                rays: 0,
                            };
                            let (mut sum, mut alpha) = ([0.0; 3], 0.0);
                            for k in 0..samples {
                                let (jx, jy) = if samples == 1 || k == 0 {
                                    (0.5, 0.5)
                                } else {
                                    (wk.rng.float(), wk.rng.float())
                                };
                                let (mut o, d) = primary_ray(
                                    cam,
                                    f64::from(x) + jx,
                                    f64::from(y) + jy,
                                    f64::from(w),
                                    f64::from(h),
                                );
                                o = sub(o, scale(f, back));
                                let (c, a) = ctx.radiance(&mut wk, o, d, 0, true);
                                sum = add(sum, scale(c, a));
                                alpha += a;
                            }
                            own_rays += wk.rays;
                            let rgb = if alpha > 0.0 {
                                scale(sum, 1.0 / alpha)
                            } else {
                                [0.0; 3]
                            };
                            let rgb = scale(rgb, gain);
                            let a = alpha / f64::from(samples);
                            let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                            bytes.extend_from_slice(&[
                                byte(rgb[0]),
                                byte(rgb[1]),
                                byte(rgb[2]),
                                byte(a),
                            ]);
                        }
                    }
                    let rows = done_rows.fetch_add((y1 - y0) as usize, Ordering::Relaxed)
                        + (y1 - y0) as usize;
                    progress(rows as u32, h);
                    if let Ok(mut f) = finished.lock() {
                        f.push((band, bytes));
                    }
                }
                rays.fetch_add(own_rays, Ordering::Relaxed);
            });
        }
    });
    let mut parts = finished
        .into_inner()
        .map_err(|_| RenderError("a drawing thread failed".to_owned()))?;
    parts.sort_by_key(|(b, _)| *b);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for (_, p) in parts {
        rgba.extend_from_slice(&p);
    }
    if rgba.len() != (w as usize) * (h as usize) * 4 {
        return Err(RenderError("a drawing thread failed".to_owned()));
    }
    let stats = TraceStats {
        seconds: started.elapsed().as_secs_f64(),
        rays: rays.into_inner(),
        primary_rays: u64::from(w) * u64::from(h) * u64::from(samples),
        triangles: scene.triangles.len(),
        bvh_nodes: ctx.bvh.node_count(),
        threads,
    };
    Ok((
        RgbaImage {
            width: w,
            height: h,
            rgba,
        },
        stats,
    ))
}
