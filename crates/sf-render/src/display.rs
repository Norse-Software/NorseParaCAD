//! How the view is dressed (wave 5, agent 5.5): a floor under the model, the model's shadow on
//! it, its reflection in it, the look of the sky behind it, and the camera's lens.
//!
//! Everything here is plain geometry that both drawers take: the CPU renderer of this crate and
//! the card's viewport are given extra triangles, so neither needs a new shader.
//!
//! # The maths
//!
//! * The light stands at compass angle `a` (0 towards +Y, 90 towards +X, seen from above) and
//!   height `e` above the horizon. The unit vector from the model towards the light is
//!   `L = (cos e sin a, cos e cos a, sin e)`.
//! * The floor is the plane z = `zf`. A point `P` throws its shadow where the ray from `P`
//!   away from the light, `P - s L`, reaches the floor: `s = (P.z - zf) / L.z`, so the
//!   shadow is `(P.x - s L.x, P.y - s L.y, zf)`. A light on the horizon (`L.z` not above zero)
//!   gives none. Triangles keep their shape under this map, so the shadow of a solid is the
//!   flattened copy of its triangles.
//! * The reflection is the mirror image about the floor: `(x, y, 2 zf - z)`; normals turn their
//!   z the other way, and two corners of each triangle change places so the front stays the
//!   front.
//! * A camera of vertical field of view `f` sees, at the distance `d` in front of it, a height
//!   of `2 d tan(f/2)`; a point `x` to the right of the axis lands at `x / (d tan(f/2) aspect)`
//!   of the half width (so 0 is the middle and 1 the right edge). A parallel view of height `h`
//!   puts it at `x / (h/2 aspect)`.
//! * The generated sky is an equirectangular picture as [`Hdri`] reads it (middle column
//!   towards +X, top row up). Above the horizon the colour is `horizon + (top - horizon) t`
//!   with `t = cos(angle from up)`; below it the colour of the floor. A sun adds
//!   `strength exp(-(g / w)^2)` where `g` is the angle to the sun and `w` its width.

use crate::camera::{Camera, Projection, dot};
use crate::hdri::Hdri;
use crate::raster::{Image, Options, RenderError, render};
use crate::scene::{Scene, Triangle, V3};

/// The sky behind the model and in the light that shines on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sky {
    /// The colours of the window's theme, as the view has always had.
    Theme,
    /// A soft grey studio backdrop, light at the horizon.
    Studio,
    /// A clear day: blue overhead, pale at the horizon.
    Day,
    /// Dusk: deep blue overhead, a warm glow at the horizon.
    Dusk,
}

impl Sky {
    pub const ALL: [Sky; 4] = [Sky::Theme, Sky::Studio, Sky::Day, Sky::Dusk];

    pub fn key(self) -> &'static str {
        match self {
            Sky::Theme => "theme",
            Sky::Studio => "studio",
            Sky::Day => "day",
            Sky::Dusk => "dusk",
        }
    }

    pub fn from_key(k: &str) -> Option<Sky> {
        Sky::ALL.into_iter().find(|s| s.key() == k)
    }

    pub fn label(self) -> &'static str {
        match self {
            Sky::Theme => "Window colours",
            Sky::Studio => "Studio grey",
            Sky::Day => "Clear day",
            Sky::Dusk => "Dusk",
        }
    }

    /// The colour straight up and at the horizon, in linear light (0 to 1 per channel).
    /// `None` for the theme: it has colours of its own.
    pub fn colours(self) -> Option<(V3, V3)> {
        match self {
            Sky::Theme => None,
            Sky::Studio => Some(([0.62, 0.64, 0.68], [0.86, 0.87, 0.89])),
            Sky::Day => Some(([0.52, 0.66, 0.86], [0.92, 0.93, 0.95])),
            Sky::Dusk => Some(([0.10, 0.14, 0.32], [0.95, 0.55, 0.35])),
        }
    }

    /// The ground of the view as (top, bottom) in sRGB bytes: the sky overhead at the top, the
    /// horizon at the bottom. `None` for the theme.
    pub fn backdrop(self) -> Option<([u8; 3], [u8; 3])> {
        let (top, horizon) = self.colours()?;
        let b = |c: V3| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        Some((b(top), b(horizon)))
    }
}

/// What the person chose about the dressing of the view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplaySettings {
    /// A shadow of the model on the floor.
    pub shadows: bool,
    /// How dark the shadow is, 0 to 1.
    pub shadow_strength: f64,
    /// Compass angle of the light, 0 to 360 (0 towards +Y, 90 towards +X).
    pub light_azimuth_deg: f64,
    /// Height of the light, 5 to 90 degrees.
    pub light_elevation_deg: f64,
    /// A floor under the model (the plane at the model's lowest point).
    pub floor: bool,
    pub floor_colour: [u8; 3],
    /// How much of the model shows in the floor, 0 (none) to 1 (a mirror).
    pub reflection: f64,
    pub sky: Sky,
    /// How strong the light of the generated sky is, 0 to 4.
    pub sky_strength: f64,
    /// Perspective (true) or a parallel view, for the pictures commands make.
    pub perspective: bool,
    /// The vertical field of view of a perspective view, 10 to 120 degrees.
    pub fov_deg: f64,
}

pub const MIN_FOV: f64 = 10.0;
pub const MAX_FOV: f64 = 120.0;
pub const MIN_ELEVATION: f64 = 5.0;
/// The most triangles the shadow and the reflection are made of; a model with more is shown
/// without them (the answer says so).
pub const MAX_TRIANGLES: usize = 400_000;

impl Default for DisplaySettings {
    fn default() -> Self {
        DisplaySettings {
            shadows: false,
            shadow_strength: 0.45,
            light_azimuth_deg: 200.0,
            light_elevation_deg: 50.0,
            floor: false,
            floor_colour: [205, 208, 214],
            reflection: 0.0,
            sky: Sky::Theme,
            sky_strength: 1.0,
            perspective: false,
            fov_deg: 35.0,
        }
    }
}

impl DisplaySettings {
    /// Whether anything here changes the picture (the camera aside).
    pub fn dresses(&self) -> bool {
        self.shadows || self.floor || self.reflection > 0.0 || self.sky != Sky::Theme
    }

    /// The first thing wrong with the numbers, in words.
    pub fn check(&self) -> Result<(), String> {
        let range = |name: &str, v: f64, lo: f64, hi: f64| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name} must be from {lo} to {hi}, not {v}."))
            }
        };
        range("shadow_strength", self.shadow_strength, 0.0, 1.0)?;
        range("light_azimuth_deg", self.light_azimuth_deg, 0.0, 360.0)?;
        range(
            "light_elevation_deg",
            self.light_elevation_deg,
            MIN_ELEVATION,
            90.0,
        )?;
        range("reflection", self.reflection, 0.0, 1.0)?;
        range("sky_strength", self.sky_strength, 0.0, 4.0)?;
        range("fov_deg", self.fov_deg, MIN_FOV, MAX_FOV)
    }
}

/// The unit vector from the model towards the light.
pub fn light_towards(azimuth_deg: f64, elevation_deg: f64) -> V3 {
    let (a, e) = (azimuth_deg.to_radians(), elevation_deg.to_radians());
    [e.cos() * a.sin(), e.cos() * a.cos(), e.sin()]
}

/// Where the shadow of `p` falls on the plane z = `floor_z`, for a light in direction
/// `towards_light`; `None` when the light is not above the horizon.
pub fn shadow_point(p: V3, towards_light: V3, floor_z: f64) -> Option<V3> {
    if towards_light[2] <= 1e-9 {
        return None;
    }
    let s = (p[2] - floor_z) / towards_light[2];
    Some([
        p[0] - s * towards_light[0],
        p[1] - s * towards_light[1],
        floor_z,
    ])
}

/// The mirror image of `p` in the plane z = `floor_z`.
pub fn mirror_point(p: V3, floor_z: f64) -> V3 {
    [p[0], p[1], 2.0 * floor_z - p[2]]
}

/// Where a point of the world lands on a picture of the shape `aspect` (width over height):
/// x and y from -1 to 1, x to the right and y up. `None` for a point behind the eye.
pub fn project(cam: &Camera, p: V3, aspect: f64) -> Option<[f64; 2]> {
    let (r, u, f) = cam.basis();
    let d = [p[0] - cam.eye[0], p[1] - cam.eye[1], p[2] - cam.eye[2]];
    let (x, y, depth) = (dot(d, r), dot(d, u), dot(d, f));
    match cam.projection {
        Projection::Orthographic => {
            let half_h = cam.ortho_height / 2.0;
            Some([x / (half_h * aspect), y / half_h])
        }
        Projection::Perspective { fov_deg } => {
            if depth <= 1e-12 {
                return None;
            }
            let t = (fov_deg.to_radians() / 2.0).tan();
            Some([x / (depth * t * aspect), y / (depth * t)])
        }
    }
}

/// The vertical field of view that shows a height of `extent` at `distance`.
pub fn fov_to_cover(extent: f64, distance: f64) -> f64 {
    (2.0 * (extent / 2.0 / distance).atan()).to_degrees()
}

/// The distance at which a field of view `fov_deg` shows a height of `extent`.
pub fn distance_to_cover(extent: f64, fov_deg: f64) -> f64 {
    extent / 2.0 / (fov_deg.to_radians() / 2.0).tan()
}

/// The extra triangles that dress a model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extras {
    /// The plane the floor lies in.
    pub floor_z: f64,
    /// The floor (two triangles), empty when there is none.
    pub floor: Vec<Triangle>,
    /// The shadow, lying a hair above the floor, in the darkened colour of the floor.
    pub shadow: Vec<Triangle>,
    /// The model's mirror image below the floor, in the model's own colours.
    pub mirror: Vec<Triangle>,
    /// Said when something asked for was left out.
    pub note: Option<String>,
}

fn lerp3(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    [0, 1, 2].map(|i| {
        (f64::from(a[i]) * (1.0 - t) + f64::from(b[i]) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    })
}

/// The floor, shadow and reflection of `triangles` (the model), in the plane at the lowest
/// point of the model. `bounds` is the box round them.
pub fn extras(triangles: &[Triangle], bounds: (V3, V3), s: &DisplaySettings) -> Extras {
    let (lo, hi) = bounds;
    let floor_z = lo[2];
    let diag = (0..3)
        .map(|k| (hi[k] - lo[k]).powi(2))
        .sum::<f64>()
        .sqrt()
        .max(1e-6);
    let mut out = Extras {
        floor_z,
        ..Extras::default()
    };
    let want_shadow = s.shadows && s.shadow_strength > 0.0;
    let want_mirror = s.reflection > 0.0;
    if !s.floor && !want_shadow && !want_mirror {
        return out;
    }
    let big = triangles.len() > MAX_TRIANGLES;
    if big {
        out.note = Some(format!(
            "The model has more than {MAX_TRIANGLES} triangles: the floor is shown without shadow or reflection."
        ));
    }
    let towards = light_towards(
        s.light_azimuth_deg,
        s.light_elevation_deg.max(MIN_ELEVATION),
    );
    let lift = diag * 5e-4;
    let dark = lerp3(s.floor_colour, [0, 0, 0], s.shadow_strength.clamp(0.0, 1.0));
    let up = [0.0, 0.0, 1.0];
    // the extent of the floor: the model and its shadow, with room round them
    let (mut xlo, mut ylo) = (lo[0], lo[1]);
    let (mut xhi, mut yhi) = (hi[0], hi[1]);
    if want_shadow && !big {
        for t in triangles {
            for p in &t.p {
                if let Some(q) = shadow_point(*p, towards, floor_z) {
                    xlo = xlo.min(q[0]);
                    xhi = xhi.max(q[0]);
                    ylo = ylo.min(q[1]);
                    yhi = yhi.max(q[1]);
                }
            }
        }
        for t in triangles {
            let mut corners = [[0.0; 3]; 3];
            let mut all = true;
            for (k, p) in t.p.iter().enumerate() {
                match shadow_point(*p, towards, floor_z) {
                    Some(q) => corners[k] = [q[0], q[1], floor_z + lift],
                    None => all = false,
                }
            }
            if all {
                out.shadow.push(Triangle {
                    p: corners,
                    n: [up; 3],
                    colour: dark,
                });
            }
        }
    }
    let margin = diag * 0.35;
    let (cx, cy) = ((xlo + xhi) / 2.0, (ylo + yhi) / 2.0);
    let half = ((xhi - xlo).max(yhi - ylo) / 2.0 + margin).max(1e-3);
    if s.floor || want_mirror {
        let c = |sx: f64, sy: f64| [cx + sx * half, cy + sy * half, floor_z];
        let corners = [c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)];
        for idx in [[0, 1, 2], [0, 2, 3]] {
            out.floor.push(Triangle {
                p: idx.map(|i| corners[i]),
                n: [up; 3],
                colour: s.floor_colour,
            });
        }
    }
    if want_mirror && !big {
        for t in triangles {
            let m = |p: V3| mirror_point(p, floor_z);
            let flip = |n: V3| [n[0], n[1], -n[2]];
            out.mirror.push(Triangle {
                p: [m(t.p[0]), m(t.p[2]), m(t.p[1])],
                n: [flip(t.n[0]), flip(t.n[2]), flip(t.n[1])],
                colour: t.colour,
            });
        }
    }
    out
}

/// The colour a pixel of the floor gets where the model shows in it: the floor's own colour
/// and the model's, mixed by the reflection.
pub fn reflected_colour(floor: [u8; 3], model: [u8; 3], reflection: f64) -> [u8; 3] {
    lerp3(floor, model, reflection.clamp(0.0, 1.0))
}

const SENTINEL: [u8; 3] = [255, 0, 255];

/// Draw `scene` with the floor, shadow and reflection of `s`. A model that is drawn with the
/// settings of a plain view (nothing on) comes out as `render` gives it.
///
/// The reflection is made by drawing three times: the scene with floor and shadow; the floor
/// and shadow alone; and the mirror image alone on a colour nothing else has. Where the floor
/// is seen unobscured in the first two alike and the mirror image is in the third, the pixel
/// is mixed by `s.reflection` (the mirror image is not smoothed at its edges).
pub fn render_dressed(
    scene: &Scene,
    camera: &Camera,
    options: &Options,
    s: &DisplaySettings,
) -> Result<(Image, Extras), RenderError> {
    let Some(bounds) = scene.bounds() else {
        return Ok((render(scene, camera, options)?, Extras::default()));
    };
    let e = extras(&scene.triangles, bounds, s);
    let mut main = scene.clone();
    main.triangles.extend(e.floor.iter().cloned());
    main.triangles.extend(e.shadow.iter().cloned());
    let mut image = render(&main, camera, options)?;
    if e.mirror.is_empty() || e.floor.is_empty() {
        return Ok((image, e));
    }
    let mut ground = Scene::default();
    ground.triangles.extend(e.floor.iter().cloned());
    ground.triangles.extend(e.shadow.iter().cloned());
    let floor_only = render(&ground, camera, options)?;
    let mirror_scene = Scene {
        triangles: e.mirror.clone(),
        ..Scene::default()
    };
    let flat = Options {
        background: SENTINEL,
        gradient: false,
        background_bottom: None,
        supersample: 1,
        ..*options
    };
    let mirrored = render(&mirror_scene, camera, &flat)?;
    for i in 0..(image.width as usize * image.height as usize) {
        let at = |img: &Image| [img.rgb[i * 3], img.rgb[i * 3 + 1], img.rgb[i * 3 + 2]];
        let (a, f, m) = (at(&image), at(&floor_only), at(&mirrored));
        if a == f && m != SENTINEL {
            let c = reflected_colour(a, m, s.reflection);
            image.rgb[i * 3..i * 3 + 3].copy_from_slice(&c);
        }
    }
    Ok((image, e))
}

/// The light of the sky `s` as a picture to light a model with (`width` is 2 x `height`): the
/// colours of [`Sky::colours`] above the horizon, `floor` below it, and a sun of the given
/// strength at the given place (`sun` is `(azimuth_deg, elevation_deg, strength)`).
pub fn generated_sky(
    sky: Sky,
    floor: [u8; 3],
    sun: Option<(f64, f64, f64)>,
    strength: f64,
    height: usize,
) -> Result<Hdri, RenderError> {
    let (top, horizon) = sky
        .colours()
        .unwrap_or(([0.52, 0.66, 0.86], [0.92, 0.93, 0.95]));
    let below = floor.map(|v| f64::from(v) / 255.0 * 0.6);
    let width = height * 2;
    let sun_dir = sun.map(|(a, e, k)| (light_towards(a, e), k));
    let mut pixels = Vec::with_capacity(width * height);
    for j in 0..height {
        let theta = std::f64::consts::PI * (j as f64 + 0.5) / height as f64;
        for i in 0..width {
            let phi = std::f64::consts::TAU * ((i as f64 + 0.5) / width as f64 - 0.5);
            let d = [
                theta.sin() * phi.cos(),
                theta.sin() * phi.sin(),
                theta.cos(),
            ];
            let mut c = if d[2] >= 0.0 {
                [0, 1, 2].map(|k| horizon[k] + (top[k] - horizon[k]) * d[2])
            } else {
                below
            };
            if let Some((sd, k)) = sun_dir {
                let g = dot(d, sd).clamp(-1.0, 1.0).acos();
                let glow = k * (-(g / SUN_WIDTH).powi(2)).exp();
                for ch in &mut c {
                    *ch += glow;
                }
            }
            pixels.push(c.map(|v| (v * strength) as f32));
        }
    }
    Hdri::new(width, height, pixels)
}

/// The width of the sun's glow in a generated sky, in radians (about 9 degrees).
pub const SUN_WIDTH: f64 = 0.16;
