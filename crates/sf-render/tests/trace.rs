#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The ray tracer checked against the shading model its module documents, worked out here from
//! the formulas and the geometry: where a ray lands on a sphere or a plane, what the normal is
//! there, how much of each light reaches it. Nothing is copied from the tracer's own code.

use std::sync::Arc;

use sf_render::trace::Bvh;
use sf_render::{
    Background, Camera, Environment, Ground, Light, Lights, Mapping, Material, Projection, Texture,
    TraceOptions, TraceScene, encode_png_rgba, primary_ray, render_trace, render_trace_progress,
    tile_coord,
};

type V3 = [f64; 3];

fn unit(v: V3) -> V3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / n, v[1] / n, v[2] / n]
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

const W: u32 = 64;
const H: u32 = 48;

fn ortho(eye: V3, target: V3, up: V3, height: f64) -> Camera {
    Camera {
        eye,
        target,
        up,
        projection: Projection::Orthographic,
        ortho_height: height,
        near: 0.0,
        far: 1.0,
    }
}

/// The camera's right, up and forward, worked out here.
fn axes(cam: &Camera) -> (V3, V3, V3) {
    let f = unit([0, 1, 2].map(|k| cam.target[k] - cam.eye[k]));
    let r = unit(cross(f, cam.up));
    (r, cross(r, f), f)
}

/// Where a pixel centre's ray crosses the plane through the target square to the view, as
/// offsets along right and up (a parallel view).
fn pixel_offsets(cam: &Camera, x: u32, y: u32) -> (f64, f64) {
    let aspect = f64::from(W) / f64::from(H);
    let nx = ((f64::from(x) + 0.5) / f64::from(W) - 0.5) * aspect;
    let ny = 0.5 - (f64::from(y) + 0.5) / f64::from(H);
    (nx * cam.ortho_height, ny * cam.ortho_height)
}

/// The pixel a world point is in, for a parallel view.
fn pixel_of(cam: &Camera, p: V3) -> (u32, u32) {
    let (r, u, _) = axes(cam);
    let rel = [0, 1, 2].map(|k| p[k] - cam.target[k]);
    let aspect = f64::from(W) / f64::from(H);
    let px = (dot(rel, r) / (cam.ortho_height * aspect) + 0.5) * f64::from(W);
    let py = (0.5 - dot(rel, u) / cam.ortho_height) * f64::from(H);
    (px.floor() as u32, py.floor() as u32)
}

fn byte(v: f64) -> i32 {
    (v.clamp(0.0, 1.0) * 255.0).round() as i32
}

fn near(got: [u8; 4], want: [f64; 3], tol: i32, what: &str) {
    for k in 0..3 {
        assert!(
            (i32::from(got[k]) - byte(want[k])).abs() <= tol,
            "{what}: got {got:?}, want {:?}",
            want.map(byte)
        );
    }
}

/// A sphere of triangles with normals pointing out from the centre.
fn sphere(scene: &mut TraceScene, centre: V3, radius: f64, material: u32) {
    let (stacks, slices) = (48u32, 96u32);
    let mut pos = Vec::new();
    let mut nor = Vec::new();
    for i in 0..=stacks {
        let th = std::f64::consts::PI * f64::from(i) / f64::from(stacks);
        for j in 0..=slices {
            let ph = std::f64::consts::TAU * f64::from(j) / f64::from(slices);
            let n = [th.sin() * ph.cos(), th.sin() * ph.sin(), th.cos()];
            pos.extend((0..3).map(|k| centre[k] + radius * n[k]));
            nor.extend(n);
        }
    }
    let mut idx = Vec::new();
    for i in 0..stacks {
        for j in 0..slices {
            let a = i * (slices + 1) + j;
            let b = a + slices + 1;
            idx.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    scene.add_mesh(&pos, &nor, &idx, material);
}

/// A flat rectangle in the plane z = `z`, normal up.
fn rect(scene: &mut TraceScene, lo: [f64; 2], hi: [f64; 2], z: f64, material: u32) {
    let pos = [
        lo[0], lo[1], z, hi[0], lo[1], z, hi[0], hi[1], z, lo[0], hi[1], z,
    ];
    let nor = [0.0, 0.0, 1.0].repeat(4);
    scene.add_mesh(&pos, &nor, &[0, 1, 2, 0, 2, 3], material);
}

/// A box with flat faces (normals worked out from the winding).
fn cuboid(scene: &mut TraceScene, lo: V3, hi: V3, material: u32) {
    let c =
        |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
    let quads = [
        [c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)],
        [c(0, 1, 0), c(1, 1, 0), c(1, 0, 0), c(0, 0, 0)],
        [c(0, 0, 0), c(1, 0, 0), c(1, 0, 1), c(0, 0, 1)],
        [c(1, 1, 0), c(0, 1, 0), c(0, 1, 1), c(1, 1, 1)],
        [c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)],
        [c(0, 1, 0), c(0, 0, 0), c(0, 0, 1), c(0, 1, 1)],
    ];
    for q in quads {
        let pos: Vec<f64> = q.iter().flatten().copied().collect();
        // no normals: the tracer takes the triangle's own
        scene.add_mesh(&pos, &[], &[0, 1, 2, 0, 2, 3], material);
    }
}

fn lights(key: V3, e_key: f64, fill: V3, e_fill: f64, ambient: f64) -> Lights {
    Lights {
        key: Light {
            direction: key,
            colour: [e_key; 3],
            radius_deg: 0.0,
            shadows: true,
        },
        fill: Light {
            direction: fill,
            colour: [e_fill; 3],
            radius_deg: 0.0,
            shadows: false,
        },
        ambient: [ambient; 3],
    }
}

/// Exact options: one ray a pixel through its centre, hard shadows, no occlusion.
fn exact(l: Lights) -> TraceOptions {
    TraceOptions {
        samples: 1,
        shadow_samples: 1,
        ao_samples: 0,
        threads: 2,
        lights: l,
        background: Background::Colour([0, 0, 0]),
        ..TraceOptions::new(W, H)
    }
}

const WHITE: [u8; 3] = [255, 255, 255];

#[test]
fn a_sphere_is_lit_by_lambert_from_the_key_and_fill_lights() {
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain(WHITE));
    sphere(&mut s, [0.0; 3], 10.0, m);
    let key = unit([1.0, -1.0, 1.0]);
    let fill = unit([-1.0, -0.3, 0.2]);
    let (ek, ef, amb) = (0.6, 0.25, 0.15);
    let cam = ortho(key.map(|c| c * 100.0), [0.0; 3], [0.0, 0.0, 1.0], 30.0);
    let (img, _) = render_trace(&s, &cam, &exact(lights(key, ek, fill, ef, amb))).unwrap();
    let (r, u, f) = axes(&cam);
    let mut checked = 0;
    for y in 0..H {
        for x in 0..W {
            let (a, b) = pixel_offsets(&cam, x, y);
            let rr = a * a + b * b;
            if rr > (0.85f64 * 10.0).powi(2) {
                continue;
            }
            // the point of the sphere this ray meets, and its normal
            let depth = (100.0 - rr).sqrt();
            let n = [0, 1, 2].map(|k| (a * r[k] + b * u[k] - depth * f[k]) / 10.0);
            let k = amb + ek * dot(n, key).max(0.0) + ef * dot(n, fill).max(0.0);
            near(img.pixel(x, y), [k; 3], 3, &format!("pixel {x},{y}"));
            checked += 1;
        }
    }
    assert!(checked > 400, "only {checked} pixels on the sphere");
    // where the normal points at the key light: the centre of this view
    let (cx, cy) = pixel_of(&cam, key.map(|c| c * 10.0));
    let n_dot_fill = dot(key, fill).max(0.0);
    near(
        img.pixel(cx, cy),
        [amb + ek + ef * n_dot_fill; 3],
        3,
        "facing the key light",
    );
    // the corner sees the black background
    assert_eq!(img.pixel(0, 0), [0, 0, 0, 255]);
}

#[test]
fn a_glossy_sphere_has_a_blinn_phong_highlight() {
    let mut s = TraceScene::default();
    let g = 0.5;
    let m = s.add_material(Material {
        gloss: g,
        ..Material::plain(WHITE)
    });
    sphere(&mut s, [0.0; 3], 10.0, m);
    // the light comes from the eye, so the half vector is the view direction
    let cam = ortho([0.0, -100.0, 0.0], [0.0; 3], [0.0, 0.0, 1.0], 30.0);
    let v = [0.0, -1.0, 0.0];
    let (e, amb) = (0.4, 0.1);
    let (img, _) = render_trace(&s, &cam, &exact(lights(v, e, v, 0.0, amb))).unwrap();
    let (r, u, f) = axes(&cam);
    let ex = 8.0 + 120.0 * g;
    for (x, y) in [
        (32, 24),
        (31, 23),
        (33, 25),
        (30, 24),
        (34, 22),
        (36, 24),
        (40, 30),
    ] {
        let (a, b) = pixel_offsets(&cam, x, y);
        let depth = (100.0 - a * a - b * b).sqrt();
        let n = [0, 1, 2].map(|k| (a * r[k] + b * u[k] - depth * f[k]) / 10.0);
        let c = dot(n, v);
        let want = amb + e * c + e * g * c.powf(ex);
        near(img.pixel(x, y), [want; 3], 4, &format!("pixel {x},{y}"));
    }
}

#[test]
fn a_flat_surface_mixes_light_highlight_and_mirror_by_gloss_and_metal() {
    let env = Environment {
        sky_top: [0.1, 0.3, 0.8],
        horizon: [0.9, 0.9, 0.9],
    };
    let colour = [200u8, 120, 40];
    let c = colour.map(|v| f64::from(v) / 255.0);
    let (e, amb) = (0.5, 0.2);
    for (g, m, reflections) in [
        (0.0, 0.0, true),
        (0.6, 0.0, true),
        (0.6, 1.0, true),
        (1.0, 0.5, true),
        (0.8, 0.7, true),
        (0.8, 0.7, false),
    ] {
        let mut s = TraceScene::default();
        let mat = s.add_material(Material {
            gloss: g,
            metallic: m,
            ..Material::plain(colour)
        });
        rect(&mut s, [-50.0, -50.0], [50.0, 50.0], 0.0, mat);
        let cam = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], 20.0);
        let opts = TraceOptions {
            environment: env,
            reflections,
            ..exact(lights([0.0, 0.0, 1.0], e, [1.0, 0.0, 0.0], 0.0, amb))
        };
        let (img, _) = render_trace(&s, &cam, &opts).unwrap();
        // straight down: n . L = 1, n . h = 1, the mirror ray goes straight up
        let spec_colour = [0, 1, 2].map(|k| 1.0 - m + m * c[k]);
        let local = [0, 1, 2].map(|k| c[k] * (amb + e) + spec_colour[k] * e * g);
        let r = if reflections { g * m } else { 0.0 };
        let want = [0, 1, 2].map(|k| (1.0 - r) * local[k] + r * spec_colour[k] * env.sky_top[k]);
        near(
            img.pixel(20, 20),
            want,
            1,
            &format!("gloss {g} metal {m} reflections {reflections}"),
        );
    }
}

#[test]
fn a_mirror_sphere_shows_the_sky_along_the_mirrored_ray() {
    let env = Environment {
        sky_top: [0.15, 0.35, 0.95],
        horizon: [0.95, 0.9, 0.85],
    };
    for colour in [WHITE, [255, 200, 60]] {
        let mut s = TraceScene::default();
        let m = s.add_material(Material {
            gloss: 1.0,
            metallic: 1.0,
            ..Material::plain(colour)
        });
        sphere(&mut s, [0.0; 3], 10.0, m);
        let cam = ortho([0.0, -100.0, 0.0], [0.0; 3], [0.0, 0.0, 1.0], 30.0);
        let opts = TraceOptions {
            environment: env,
            ..exact(lights([0.0, -1.0, 0.3], 0.7, [1.0, 0.0, 0.0], 0.2, 0.3))
        };
        let (img, _) = render_trace(&s, &cam, &opts).unwrap();
        let (r, u, f) = axes(&cam);
        let tint = colour.map(|v| f64::from(v) / 255.0);
        let mut checked = 0;
        for y in 0..H {
            for x in 0..W {
                let (a, b) = pixel_offsets(&cam, x, y);
                if a * a + b * b > 49.0 {
                    continue;
                }
                let depth = (100.0 - a * a - b * b).sqrt();
                let n = [0, 1, 2].map(|k| (a * r[k] + b * u[k] - depth * f[k]) / 10.0);
                let d = f;
                let dn = dot(d, n);
                let refl = [0, 1, 2].map(|k| d[k] - 2.0 * dn * n[k]);
                let t = refl[2].clamp(0.0, 1.0);
                let sky = [0, 1, 2].map(|k| env.horizon[k] + (env.sky_top[k] - env.horizon[k]) * t);
                let want = [0, 1, 2].map(|k| tint[k] * sky[k]);
                near(img.pixel(x, y), want, 4, &format!("pixel {x},{y}"));
                checked += 1;
            }
        }
        assert!(checked > 100);
        // the middle looks level, at the horizon
        near(
            img.pixel(32, 24),
            [0, 1, 2].map(|k| tint[k] * env.horizon[k]),
            5,
            "middle",
        );
    }
}

/// Lights that make an upward face exactly as bright as its colour.
fn top_light() -> Lights {
    lights([0.0, 0.0, 1.0], 0.7, [1.0, 0.0, 0.0], 0.0, 0.3)
}

#[test]
fn a_box_casts_a_shadow_on_the_ground() {
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain([180, 180, 180]));
    cuboid(&mut s, [-5.0, -5.0, 0.0], [5.0, 5.0, 10.0], m);
    let key = unit([1.0, 0.0, 1.0]);
    let fill = unit([0.0, -1.0, 1.0]);
    let (ek, ef, amb) = (0.6, 0.2, 0.15);
    let gc = [200u8, 210, 220];
    let cam = ortho([0.0, 0.0, 100.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let opts = TraceOptions {
        background: Background::Sky,
        ground: Some(Ground { z: 0.0, colour: gc }),
        ..exact(lights(key, ek, fill, ef, amb))
    };
    let (img, _) = render_trace(&s, &cam, &opts).unwrap();
    let g = gc.map(|v| f64::from(v) / 255.0);
    let up = [0.0, 0.0, 1.0];
    let lit = amb + ek * dot(up, key) + ef * dot(up, fill);
    let dark = amb + ef * dot(up, fill);
    // a ground point is in shadow when the ray from it to the light meets the box: towards +x
    // at 45 degrees, so for |y| < 5 everything with x from -15 to 5 is covered
    for p in [[-10.0, 0.0], [-13.0, 3.0], [-7.0, -3.5]] {
        let (x, y) = pixel_of(&cam, [p[0], p[1], 0.0]);
        near(
            img.pixel(x, y),
            g.map(|v| v * dark),
            1,
            &format!("shadow at {p:?}"),
        );
    }
    for p in [[12.0, 0.0], [-18.0, 0.0], [0.0, 10.0], [-10.0, -8.0]] {
        let (x, y) = pixel_of(&cam, [p[0], p[1], 0.0]);
        near(
            img.pixel(x, y),
            g.map(|v| v * lit),
            1,
            &format!("lit at {p:?}"),
        );
    }
    // the box's top, square to the view: its own colour, lit fully
    let (x, y) = pixel_of(&cam, [0.0, 0.0, 10.0]);
    near(img.pixel(x, y), [180.0 / 255.0 * lit; 3], 1, "box top");

    // a disc light softens the edge at x = -15: pixels either side are part lit
    let soft = TraceOptions {
        shadow_samples: 64,
        lights: Lights {
            key: Light {
                radius_deg: 5.0,
                ..opts.lights.key
            },
            ..opts.lights
        },
        ..opts.clone()
    };
    let (img, _) = render_trace(&s, &cam, &soft).unwrap();
    for x_world in [-15.4, -14.6] {
        let (x, y) = pixel_of(&cam, [x_world, 0.0, 0.0]);
        let v = f64::from(img.pixel(x, y)[0]);
        let (lo, hi) = (g[0] * dark * 255.0, g[0] * lit * 255.0);
        assert!(
            v > lo + 3.0 && v < hi - 3.0,
            "at x {x_world} the soft edge is {v}, not between {lo} and {hi}"
        );
    }
    let (x, y) = pixel_of(&cam, [-10.0, 0.0, 0.0]);
    near(
        img.pixel(x, y),
        g.map(|v| v * dark),
        1,
        "deep in the soft shadow",
    );
    // and without shadows the ground is lit everywhere
    let (img, _) = render_trace(
        &s,
        &cam,
        &TraceOptions {
            shadows: false,
            ..opts
        },
    )
    .unwrap();
    let (x, y) = pixel_of(&cam, [-10.0, 0.0, 0.0]);
    near(img.pixel(x, y), g.map(|v| v * lit), 1, "shadows off");
}

#[test]
fn the_ground_only_catches_shadows_on_a_plain_or_transparent_background() {
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain([180, 180, 180]));
    cuboid(&mut s, [-5.0, -5.0, 0.0], [5.0, 5.0, 10.0], m);
    let key = unit([1.0, 0.0, 1.0]);
    let fill = unit([0.0, -1.0, 1.0]);
    let (ek, ef, amb) = (0.6, 0.2, 0.15);
    let cam = ortho([0.0, 0.0, 100.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let up = [0.0, 0.0, 1.0];
    let lit = amb + ek * dot(up, key) + ef * dot(up, fill);
    let dark = amb + ef * dot(up, fill);
    let k = dark / lit;
    let bg = [240u8, 230, 220];
    let base = TraceOptions {
        ground: Some(Ground {
            z: 0.0,
            colour: [10, 10, 10],
        }),
        ..exact(lights(key, ek, fill, ef, amb))
    };
    let shadow = pixel_of(&cam, [-10.0, 0.0, 0.0]);
    let open = pixel_of(&cam, [12.0, 0.0, 0.0]);
    let (img, _) = render_trace(
        &s,
        &cam,
        &TraceOptions {
            background: Background::Colour(bg),
            ..base.clone()
        },
    )
    .unwrap();
    let bgf = bg.map(|v| f64::from(v) / 255.0);
    near(
        img.pixel(shadow.0, shadow.1),
        bgf.map(|v| v * k),
        1,
        "shadow on colour",
    );
    near(
        img.pixel(open.0, open.1),
        bgf,
        0,
        "open ground is the background",
    );
    let (img, _) = render_trace(
        &s,
        &cam,
        &TraceOptions {
            background: Background::Transparent,
            ..base
        },
    )
    .unwrap();
    let p = img.pixel(shadow.0, shadow.1);
    assert_eq!(&p[..3], &[0, 0, 0]);
    assert!((i32::from(p[3]) - byte(1.0 - k)).abs() <= 1, "{p:?}");
    assert_eq!(img.pixel(open.0, open.1), [0, 0, 0, 0]);
}

fn checker() -> Arc<Texture> {
    // row 0 first: red green / blue yellow
    let px = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];
    Arc::new(Texture {
        width: 2,
        height: 2,
        rgba: px
            .iter()
            .flat_map(|c: &[u8; 3]| [c[0], c[1], c[2], 255])
            .collect(),
    })
}

const CHECKER: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0]];

/// Texel centres of the endless checker in the plane's (u, v): a tile is `scale` across, the
/// pattern is turned counter-clockwise by `rot` degrees about `offset` and moved there.
fn texel_centres(scale: f64, rot: f64, offset: [f64; 2]) -> Vec<([f64; 2], [u8; 3])> {
    let (s, c) = rot.to_radians().sin_cos();
    let mut out = Vec::new();
    for j in -6i32..6 {
        for i in -6i32..6 {
            let (px, py) = (
                (f64::from(i) + 0.5) * scale / 2.0,
                (f64::from(j) + 0.5) * scale / 2.0,
            );
            let uv = [offset[0] + c * px - s * py, offset[1] + s * px + c * py];
            out.push((
                uv,
                CHECKER[(j.rem_euclid(2) * 2 + i.rem_euclid(2)) as usize],
            ));
        }
    }
    out
}

fn textured(mapping: Mapping, scale: f64, rot: f64, offset: [f64; 2]) -> Material {
    Material {
        texture: Some(checker()),
        mapping,
        scale_mm: scale,
        rotation_deg: rot,
        offset_mm: offset,
        ..Material::plain(WHITE)
    }
}

fn rgb(c: [u8; 3]) -> [f64; 3] {
    c.map(|v| f64::from(v) / 255.0)
}

#[test]
fn texel_lookup_follows_the_viewport_convention_for_each_projection() {
    for (scale, rot, offset) in [
        (20.0, 0.0, [0.0, 0.0]),
        (16.0, 30.0, [3.0, -2.0]),
        (12.0, -75.0, [-7.5, 4.0]),
    ] {
        let centres = texel_centres(scale, rot, offset);
        let close = |got: [f64; 3], want: [u8; 3], what: &str| {
            for k in 0..3 {
                assert!(
                    (got[k] - f64::from(want[k]) / 255.0).abs() < 1e-9,
                    "{what}: got {got:?}, want {want:?}"
                );
            }
        };
        for (uv, colour) in &centres {
            let label = format!("scale {scale} rot {rot} at {uv:?}");
            // box: a face looking up uses (x, y), one along X uses (y, z), one along Y (x, z)
            let m = textured(Mapping::Box, scale, rot, offset);
            close(
                m.base_colour([uv[0], uv[1], 7.0], [0.0, 0.0, 1.0]),
                *colour,
                &label,
            );
            close(
                m.base_colour([3.0, uv[0], uv[1]], [-1.0, 0.2, 0.1]),
                *colour,
                &label,
            );
            close(
                m.base_colour([uv[0], -4.0, uv[1]], [0.3, 0.9, -0.2]),
                *colour,
                &label,
            );
            // planar: always (x, y), whatever the normal
            let m = textured(Mapping::Planar, scale, rot, offset);
            close(
                m.base_colour([uv[0], uv[1], -2.0], [1.0, 0.0, 0.0]),
                *colour,
                &label,
            );
            // cylindrical round Z at radius 25: the arc length along, z up
            let m = textured(Mapping::Cylindrical, scale, rot, offset);
            let radius = 25.0;
            let angle = uv[0] / radius;
            if angle.abs() < std::f64::consts::PI - 1e-6 {
                let p = [radius * angle.cos(), radius * angle.sin(), uv[1]];
                close(
                    m.base_colour(p, [angle.cos(), angle.sin(), 0.0]),
                    *colour,
                    &label,
                );
            }
            // and its end caps are laid planar
            close(
                m.base_colour([uv[0], uv[1], 5.0], [0.0, 0.1, -1.0]),
                *colour,
                &label,
            );
        }
    }
    // the tile coordinate itself: a point a whole tile along the turned pattern is (1, 0)
    let (s, c) = 30f64.to_radians().sin_cos();
    let uv = tile_coord(
        [2.0 + 8.0 * c, 1.0 + 8.0 * s, 0.0],
        [0.0, 0.0, 1.0],
        Mapping::Planar,
        8.0,
        30.0,
        [2.0, 1.0],
    );
    assert!((uv[0] - 1.0).abs() < 1e-12 && uv[1].abs() < 1e-12, "{uv:?}");
    // a colour tints a texture
    let m = Material {
        colour: [128, 255, 255],
        ..textured(Mapping::Planar, 20.0, 0.0, [0.0; 2])
    };
    let got = m.base_colour([5.0, 5.0, 0.0], [0.0, 0.0, 1.0]);
    assert!(
        (got[0] - 128.0 / 255.0).abs() < 1e-9 && got[1].abs() < 1e-9,
        "{got:?}"
    );
}

#[test]
fn a_textured_quad_shows_the_checker_at_texel_centres() {
    let (scale, rot, offset) = (16.0, 20.0, [2.0, -3.0]);
    let mut s = TraceScene::default();
    let m = s.add_material(textured(Mapping::Box, scale, rot, offset));
    rect(&mut s, [-30.0, -30.0], [30.0, 30.0], 0.0, m);
    let cam = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let (img, _) = render_trace(&s, &cam, &exact(top_light())).unwrap();
    let mut n = 0;
    for (uv, colour) in texel_centres(scale, rot, offset) {
        if uv[0].abs() > 24.0 || uv[1].abs() > 18.0 {
            continue;
        }
        let (x, y) = pixel_of(&cam, [uv[0], uv[1], 0.0]);
        // the pixel's own centre is within 0.6 mm of the texel's centre, and a texel here is
        // 8 mm: at most 7.5 % of a neighbour each way is mixed in, 1 - 0.925^2 = 14.4 % of a
        // channel both neighbours have (37 levels)
        near(
            img.pixel(x, y),
            rgb(colour),
            38,
            &format!("texel at {uv:?}"),
        );
        n += 1;
    }
    assert!(n >= 12, "only {n} texel centres in view");

    // unturned, 1 mm a pixel, with texel centres on pixel centres: exactly the texel
    let (scale, offset) = (16.0, [0.5, 0.5]);
    let mut s = TraceScene::default();
    let m = s.add_material(textured(Mapping::Box, scale, 0.0, offset));
    rect(&mut s, [-40.0, -30.0], [40.0, 30.0], 0.0, m);
    let cam = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], f64::from(H));
    let (img, _) = render_trace(&s, &cam, &exact(top_light())).unwrap();
    let mut n = 0;
    for (uv, colour) in texel_centres(scale, 0.0, offset) {
        if uv[0].abs() > 30.0 || uv[1].abs() > 22.0 {
            continue;
        }
        let (x, y) = pixel_of(&cam, [uv[0], uv[1], 0.0]);
        near(
            img.pixel(x, y),
            rgb(colour),
            1,
            &format!("aligned texel at {uv:?}"),
        );
        n += 1;
    }
    assert!(n >= 30, "only {n} aligned texel centres");
}

#[test]
fn half_opacity_blends_with_what_is_behind() {
    let cam = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let scene = |glass: [u8; 3], under: [u8; 3]| {
        let mut s = TraceScene::default();
        let g = s.add_material(Material {
            opacity: 0.5,
            ..Material::plain(glass)
        });
        let u = s.add_material(Material::plain(under));
        rect(&mut s, [-10.0, -10.0], [10.0, 10.0], 5.0, g);
        rect(&mut s, [-30.0, -30.0], [0.0, 30.0], 0.0, u);
        s
    };
    let over_quad = pixel_of(&cam, [-5.0, 0.0, 0.0]);
    let over_nothing = pixel_of(&cam, [5.0, 0.0, 0.0]);
    let opts = TraceOptions {
        shadows: false,
        background: Background::Colour([0, 0, 0]),
        ..exact(top_light())
    };
    // white glass over red: a = 0.5, the tint is white
    let (img, _) = render_trace(&scene(WHITE, [255, 0, 0]), &cam, &opts).unwrap();
    near(
        img.pixel(over_quad.0, over_quad.1),
        [1.0, 0.5, 0.5],
        1,
        "white over red",
    );
    near(
        img.pixel(over_nothing.0, over_nothing.1),
        [0.5; 3],
        1,
        "white over black",
    );
    // blue glass over white: 0.5 blue + 0.5 (tint (0.5, 0.5, 1)) white
    let (img, _) = render_trace(&scene([0, 0, 255], WHITE), &cam, &opts).unwrap();
    near(
        img.pixel(over_quad.0, over_quad.1),
        [0.25, 0.25, 1.0],
        1,
        "blue over white",
    );
    // at opacity 0.3 the tint is (1 - 0.3) white + 0.3 blue = (0.7, 0.7, 1):
    // 0.3 (0, 0, 1) + 0.7 (0.7, 0.7, 1) = (0.49, 0.49, 1)
    let mut thin = scene([0, 0, 255], WHITE);
    thin.materials[0].opacity = 0.3;
    let (img, _) = render_trace(&thin, &cam, &opts).unwrap();
    near(
        img.pixel(over_quad.0, over_quad.1),
        [0.49, 0.49, 1.0],
        1,
        "thin blue over white",
    );
    // with shadows the glass lets half the key light through to the red quad: 0.3 + 0.7 / 2
    let (img, _) = render_trace(
        &scene(WHITE, [255, 0, 0]),
        &cam,
        &TraceOptions {
            shadows: true,
            ..opts.clone()
        },
    )
    .unwrap();
    let red = 0.3 + 0.7 * 0.5;
    near(
        img.pixel(over_quad.0, over_quad.1),
        [0.5 + 0.5 * red, 0.5, 0.5],
        1,
        "white over shadowed red",
    );
    let open = pixel_of(&cam, [-20.0, 0.0, 0.0]);
    near(
        img.pixel(open.0, open.1),
        [1.0, 0.0, 0.0],
        1,
        "red in the open",
    );
    // on a transparent background the glass alone is half covered
    let (img, _) = render_trace(
        &scene(WHITE, [255, 0, 0]),
        &cam,
        &TraceOptions {
            background: Background::Transparent,
            ..opts
        },
    )
    .unwrap();
    assert_eq!(
        img.pixel(over_nothing.0, over_nothing.1),
        [255, 255, 255, 128]
    );
    assert_eq!(img.pixel(over_quad.0, over_quad.1)[3], 255);
    assert_eq!(img.pixel(63, 0), [0, 0, 0, 0]);
}

#[test]
fn ambient_occlusion_darkens_the_ground_beside_a_box_only() {
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain([180, 180, 180]));
    cuboid(&mut s, [-5.0, -5.0, 0.0], [5.0, 5.0, 10.0], m);
    let cam = ortho([0.0, 0.0, 100.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let gc = [200u8, 200, 200];
    let opts = TraceOptions {
        background: Background::Sky,
        ground: Some(Ground { z: 0.0, colour: gc }),
        shadows: false,
        ao_samples: 64,
        ao_distance: 4.0,
        ..exact(lights([0.0, 0.0, 1.0], 0.5, [1.0, 0.0, 0.0], 0.0, 0.5))
    };
    let (img, _) = render_trace(&s, &cam, &opts).unwrap();
    // far from the box nothing is within 4 mm: as bright as without occlusion
    let far = pixel_of(&cam, [-20.0, 15.0, 0.0]);
    near(img.pixel(far.0, far.1), rgb(gc), 0, "open ground");
    // right beside the box a good part of the sky is hidden
    let close = pixel_of(&cam, [5.5, 0.0, 0.0]);
    let v = f64::from(img.pixel(close.0, close.1)[0]);
    assert!(v < 200.0 - 15.0 && v > 200.0 * 0.5, "beside the box {v}");
}

fn lcg(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

#[test]
fn the_tree_finds_the_same_hits_as_trying_every_triangle() {
    let mut st = 7u64;
    let mut tris = Vec::new();
    for _ in 0..600 {
        let c = [0, 1, 2].map(|_| lcg(&mut st) * 100.0 - 50.0);
        let t: [V3; 3] =
            std::array::from_fn(|_| [0, 1, 2].map(|k| c[k] + lcg(&mut st) * 12.0 - 6.0));
        tris.push(t);
    }
    // and a grid of squares on axis planes, met by rays along the axes
    for i in 0..10 {
        for j in 0..10 {
            let (x, y) = (f64::from(i) * 5.0 - 25.0, f64::from(j) * 5.0 - 25.0);
            tris.push([[x, y, 60.0], [x + 5.0, y, 60.0], [x + 5.0, y + 5.0, 60.0]]);
            tris.push([[x, y, 60.0], [x + 5.0, y + 5.0, 60.0], [x, y + 5.0, 60.0]]);
        }
    }
    let bvh = Bvh::build(&tris);
    assert!(bvh.node_count() > 100, "{} nodes", bvh.node_count());
    let mut hits = 0;
    for n in 0..3000 {
        let o = [0, 1, 2].map(|_| lcg(&mut st) * 160.0 - 80.0);
        let d = if n % 5 == 0 {
            [0.0, 0.0, 1.0]
        } else {
            unit([0, 1, 2].map(|_| lcg(&mut st) * 2.0 - 1.0))
        };
        let a = bvh.intersect(o, d, 0.0, f64::INFINITY);
        let b = bvh.intersect_brute(o, d, 0.0, f64::INFINITY);
        match (a, b) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                assert!((a.t - b.t).abs() < 1e-9, "ray {n}: {a:?} vs {b:?}");
                hits += 1;
            }
            _ => panic!("ray {n} from {o:?} along {d:?}: tree {a:?}, every triangle {b:?}"),
        }
        // a limited reach finds nothing beyond it
        if let Some(b) = b {
            assert!(
                bvh.intersect(o, d, 0.0, b.t * 0.999)
                    .is_none_or(|h| h.t < b.t * 0.999)
            );
        }
    }
    assert!(hits > 300, "only {hits} rays hit");
    // every hit along a ray is found by each_hit
    let o = [0.0, 0.0, -100.0];
    let mut count = 0;
    bvh.each_hit(o, [0.0, 0.0, 1.0], 0.0, f64::INFINITY, |_| {
        count += 1;
        false
    });
    let brute = tris
        .iter()
        .filter(|t| {
            Bvh::build(&[**t])
                .intersect(o, [0.0, 0.0, 1.0], 0.0, f64::INFINITY)
                .is_some()
        })
        .count();
    assert_eq!(count, brute);
    assert!(count >= 1);
}

#[test]
fn parallel_and_perspective_views_give_the_sizes_their_formulas_give() {
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain(WHITE));
    rect(&mut s, [-5.0, -5.0], [5.0, 5.0], 0.0, m);
    let l = lights([0.0, 0.0, 1.0], 0.0, [1.0, 0.0, 0.0], 0.0, 1.0);
    let span = |cam: &Camera| {
        let (img, _) = render_trace(&s, cam, &exact(l)).unwrap();
        (0..W).filter(|x| img.pixel(*x, 24)[0] > 128).count() as f64
    };
    // parallel: 10 mm of a 40 mm high view in 48 rows
    let o = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let want = 10.0 / 40.0 * f64::from(H);
    assert!((span(&o) - want).abs() <= 1.0, "{} vs {want}", span(&o));
    // perspective: the picture is 2 d tan(fov / 2) high at distance d
    for (d, fov) in [(50.0, 30.0), (40.0, 45.0)] {
        let p = Camera {
            eye: [0.0, 0.0, d],
            projection: Projection::Perspective { fov_deg: fov },
            ..o
        };
        let want = 10.0 / (2.0 * d * (fov / 2.0_f64).to_radians().tan()) * f64::from(H);
        assert!((span(&p) - want).abs() <= 1.0, "{} vs {want}", span(&p));
    }
}

#[test]
fn the_primary_ray_is_the_viewport_cameras() {
    let cam = Camera {
        eye: [30.0, -40.0, 20.0],
        target: [1.0, 2.0, 3.0],
        up: [0.0, 0.0, 1.0],
        projection: Projection::Perspective { fov_deg: 40.0 },
        ortho_height: 25.0,
        near: 1.0,
        far: 2.0,
    };
    let (r, u, f) = axes(&cam);
    let (w, h) = (640.0, 480.0);
    for (px, py) in [(0.0, 0.0), (320.0, 240.0), (600.5, 33.25)] {
        let nx = (px / w - 0.5) * (w / h);
        let ny = 0.5 - py / h;
        let t2 = 2.0 * 20f64.to_radians().tan();
        let want = unit([0, 1, 2].map(|k| f[k] + r[k] * nx * t2 + u[k] * ny * t2));
        let (o, d) = primary_ray(&cam, px, py, w, h);
        assert_eq!(o, cam.eye);
        assert!(
            (0..3).all(|k| (d[k] - want[k]).abs() < 1e-12),
            "{d:?} vs {want:?}"
        );
        let par = Camera {
            projection: Projection::Orthographic,
            ..cam
        };
        let (o, d) = primary_ray(&par, px, py, w, h);
        let want_o = [0, 1, 2].map(|k| cam.eye[k] + r[k] * nx * 25.0 + u[k] * ny * 25.0);
        assert!((0..3).all(|k| (o[k] - want_o[k]).abs() < 1e-9 && (d[k] - f[k]).abs() < 1e-12));
    }
}

fn busy_scene() -> (TraceScene, Camera) {
    let mut s = TraceScene::default();
    let m = s.add_material(Material {
        gloss: 0.4,
        ..Material::plain([200, 100, 80])
    });
    sphere(&mut s, [0.0, 0.0, 8.0], 8.0, m);
    let cam = ortho([60.0, -80.0, 60.0], [0.0, 0.0, 6.0], [0.0, 0.0, 1.0], 40.0);
    (s, cam)
}

#[test]
fn the_same_seed_gives_the_same_bytes_and_another_differs_only_where_it_samples() {
    let (s, cam) = busy_scene();
    let opts = TraceOptions {
        samples: 2,
        shadow_samples: 8,
        ao_samples: 8,
        threads: 3,
        background: Background::Sky,
        ground: Some(Ground {
            z: 0.0,
            colour: [220, 220, 220],
        }),
        ..TraceOptions::new(W, H)
    };
    let (a, _) = render_trace(&s, &cam, &opts).unwrap();
    let (b, _) = render_trace(
        &s,
        &cam,
        &TraceOptions {
            threads: 1,
            ..opts.clone()
        },
    )
    .unwrap();
    assert_eq!(a, b, "the same seed on another number of threads");
    let (c, _) = render_trace(
        &s,
        &cam,
        &TraceOptions {
            seed: 99,
            ..opts.clone()
        },
    )
    .unwrap();
    assert_ne!(a, c, "another seed samples elsewhere");
    // open ground far from the sphere has nothing random in it: every sample sees all of it
    assert_eq!(a.pixel(0, H - 1), c.pixel(0, H - 1));
    // without any sampling the seed does not matter
    let still = TraceOptions {
        samples: 1,
        shadow_samples: 1,
        ao_samples: 0,
        ..opts
    };
    let (d, _) = render_trace(&s, &cam, &still).unwrap();
    let (e, _) = render_trace(
        &s,
        &cam,
        &TraceOptions {
            seed: 12345,
            ..still
        },
    )
    .unwrap();
    assert_eq!(d, e);
}

#[test]
fn rays_are_counted_and_progress_reaches_the_last_row() {
    let s = TraceScene::default();
    let cam = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let opts = TraceOptions {
        samples: 3,
        ..TraceOptions::new(W, H)
    };
    let last = std::sync::Mutex::new(Vec::new());
    let (img, stats) = render_trace_progress(&s, &cam, &opts, &|done, total| {
        last.lock().unwrap().push((done, total));
    })
    .unwrap();
    // nothing to meet: only the camera's rays
    assert_eq!(stats.rays, u64::from(W * H * 3));
    assert_eq!(stats.primary_rays, u64::from(W * H * 3));
    let seen = last.into_inner().unwrap();
    assert_eq!(seen.iter().map(|p| p.0).max(), Some(H));
    assert!(seen.iter().all(|p| p.1 == H));
    assert_eq!(seen.len(), H.div_ceil(4) as usize);
    // a straight-down view of the sky is the horizon colour
    let hz = Environment::default().horizon;
    near(img.pixel(10, 10), hz, 0, "sky");
    let (s, cam) = busy_scene();
    let (_, stats) = render_trace(&s, &cam, &TraceOptions::new(W, H)).unwrap();
    // every pixel on the sphere sends 8 shadow and 8 occlusion rays at least
    assert!(stats.rays > stats.primary_rays * 2, "{stats:?}");
    assert_eq!(stats.triangles, s.triangles.len());
}

#[test]
fn the_png_decodes_to_the_same_pixels() {
    let (s, cam) = busy_scene();
    let opts = TraceOptions {
        background: Background::Transparent,
        ..TraceOptions::preview(W, H)
    };
    let (img, _) = render_trace(&s, &cam, &opts).unwrap();
    let bytes = encode_png_rgba(&img).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (W, H));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(&buf[..info.buffer_size()], &img.rgba[..]);
    // some of it is the model, some see-through
    assert!(img.rgba.chunks(4).any(|p| p[3] == 255));
    assert!(img.rgba.chunks(4).any(|p| p[3] == 0));
}

#[test]
fn bad_requests_are_refused_in_plain_words() {
    let (s, cam) = busy_scene();
    let msg = |o: &TraceOptions, c: &Camera, sc: &TraceScene| {
        render_trace(sc, c, o).unwrap_err().to_string()
    };
    let base = TraceOptions::preview(W, H);
    assert!(
        msg(
            &TraceOptions {
                width: 0,
                ..base.clone()
            },
            &cam,
            &s
        )
        .contains("1 to 4096")
    );
    assert!(
        msg(
            &TraceOptions {
                height: 5000,
                ..base.clone()
            },
            &cam,
            &s
        )
        .contains("5000")
    );
    assert!(
        msg(
            &TraceOptions {
                samples: 0,
                ..base.clone()
            },
            &cam,
            &s
        )
        .contains("samples")
    );
    assert!(
        msg(
            &TraceOptions {
                shadow_samples: 0,
                ..base.clone()
            },
            &cam,
            &s
        )
        .contains("shadow_samples")
    );
    assert!(
        msg(
            &TraceOptions {
                ao_samples: 999,
                ..base.clone()
            },
            &cam,
            &s
        )
        .contains("ao_samples")
    );
    let flat = Camera {
        ortho_height: 0.0,
        ..cam
    };
    assert!(msg(&base, &flat, &s).contains("height above 0"));
    let same = Camera {
        eye: cam.target,
        ..cam
    };
    assert!(msg(&base, &same, &s).contains("same point"));
    let wide = Camera {
        projection: Projection::Perspective { fov_deg: 200.0 },
        ..cam
    };
    assert!(msg(&base, &wide, &s).contains("field of view"));
    let mut bad = s.clone();
    bad.triangles[0].material = 7;
    assert!(msg(&base, &cam, &bad).contains("material 7"));
    let mut nan = s.clone();
    nan.triangles[0].p[0][0] = f64::NAN;
    assert!(msg(&base, &cam, &nan).contains("not a number"));
    // the largest picture is allowed
    let big = TraceOptions {
        width: 4096,
        height: 1,
        ..base
    };
    assert!(render_trace(&s, &cam, &big).is_ok());
}

#[test]
fn studio_lights_come_from_above_and_turn_with_the_camera() {
    let cam = ortho([0.0, -100.0, 0.0], [0.0; 3], [0.0, 0.0, 1.0], 40.0);
    let l = Lights::studio(&cam);
    let k = unit(l.key.direction);
    // above, on the viewer's side, to the left
    assert!(k[2] > 0.5 && k[1] < 0.0 && k[0] < 0.0, "{k:?}");
    assert!(l.key.shadows && !l.fill.shadows);
    let f = unit(l.fill.direction);
    assert!(f[0] > 0.0, "the fill is on the right: {f:?}");
    // the camera from the right (+X): the key is still on the viewer's side, to the left (-Y)
    let side = ortho([100.0, 0.0, 0.0], [0.0; 3], [0.0, 0.0, 1.0], 40.0);
    let k = unit(Lights::studio(&side).key.direction);
    assert!(k[0] > 0.0 && k[1] < 0.0 && k[2] > 0.5, "{k:?}");
    // looking straight down works too
    let top = ortho([0.0, 0.0, 100.0], [0.0; 3], [0.0, 1.0, 0.0], 40.0);
    let k = unit(Lights::studio(&top).key.direction);
    assert!(k.iter().all(|c| c.is_finite()) && k[2] > 0.5, "{k:?}");
}

#[test]
fn a_parallel_view_sees_what_lies_behind_the_eyes_plane() {
    // as the window's parallel view does (its near plane may lie behind the eye), a face between
    // the eye's plane and the back of the scene is still seen
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain(WHITE));
    rect(&mut s, [-50.0, -50.0], [50.0, 50.0], 10.0, m);
    let cam = ortho([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], 40.0);
    let (img, _) = render_trace(&s, &cam, &exact(top_light())).unwrap();
    near(img.pixel(32, 24), [1.0; 3], 1, "the face above the eye");
}

#[test]
fn a_highlight_off_the_mirror_direction_falls_off_by_the_gloss_exponent() {
    // straight down on a flat white plane, the key light 20 degrees off the vertical: the half
    // vector is 10 degrees off the normal, so n . h = cos 10 exactly
    for g in [0.3, 0.5, 0.9] {
        let mut s = TraceScene::default();
        let m = s.add_material(Material {
            gloss: g,
            ..Material::plain(WHITE)
        });
        rect(&mut s, [-50.0, -50.0], [50.0, 50.0], 0.0, m);
        let cam = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], 20.0);
        let a = 20f64.to_radians();
        let (e, amb) = (0.5, 0.1);
        let opts = TraceOptions {
            reflections: false,
            ..exact(lights(
                [a.sin(), 0.0, a.cos()],
                e,
                [1.0, 0.0, 0.0],
                0.0,
                amb,
            ))
        };
        let (img, _) = render_trace(&s, &cam, &opts).unwrap();
        let ex = 8.0 + 120.0 * g;
        let want = amb + e * a.cos() + e * g * (a / 2.0).cos().powf(ex);
        near(img.pixel(30, 20), [want; 3], 1, &format!("gloss {g}"));
    }
}

#[test]
fn occlusion_rays_are_spread_by_the_cosine() {
    // a ground point under a ceiling at height 10 with a round hole of radius 10 above it: the
    // open directions are a cone of half angle 45 degrees, which holds sin^2 45 = one half of
    // cosine-weighted directions
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain(WHITE));
    let (inner, outer, h, n) = (10.0, 2000.0, 10.0, 96);
    let mut pos = Vec::new();
    for i in 0..n {
        let t = std::f64::consts::TAU * f64::from(i) / f64::from(n);
        pos.extend([
            inner * t.cos(),
            inner * t.sin(),
            h,
            outer * t.cos(),
            outer * t.sin(),
            h,
        ]);
    }
    let mut idx = Vec::new();
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        idx.extend([2 * i, 2 * i + 1, 2 * j + 1, 2 * i, 2 * j + 1, 2 * j]);
    }
    s.add_mesh(&pos, &[], &idx, m);
    let cam = ortho([0.0, 0.0, 50.0], [0.0; 3], [0.0, 1.0, 0.0], 4.0);
    let opts = TraceOptions {
        background: Background::Sky,
        ground: Some(Ground {
            z: 0.0,
            colour: WHITE,
        }),
        shadows: false,
        ao_samples: 256,
        ao_distance: 1.0e5,
        ..exact(lights([0.0, 0.0, 1.0], 0.0, [1.0, 0.0, 0.0], 0.0, 1.0))
    };
    let (img, _) = render_trace(&s, &cam, &opts).unwrap();
    // 256 samples: a standard error of about 0.03
    let v = f64::from(img.pixel(32, 24)[0]) / 255.0;
    assert!((v - 0.5).abs() < 0.1, "open share {v}, want 0.5");
}
