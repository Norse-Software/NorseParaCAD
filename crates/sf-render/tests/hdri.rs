#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sky picture of F15.1b: the Radiance decoder against bytes made here, direction lookups
//! against the formula the module documents, and the tracer against the light of a constant
//! sky worked out in the test.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;

use sf_render::{
    Background, Camera, Hdri, Lights, Material, Projection, TraceOptions, TraceScene, render_trace,
};

/// RGBE bytes for a linear colour, by the standard recipe (a mantissa of 128..255).
fn rgbe(c: [f64; 3]) -> [u8; 4] {
    let m = c[0].max(c[1]).max(c[2]);
    if m < 1e-32 {
        return [0; 4];
    }
    let mut e = 0i32;
    let mut f = m;
    while f >= 1.0 {
        f /= 2.0;
        e += 1;
    }
    while f < 0.5 {
        f *= 2.0;
        e -= 1;
    }
    let s = f * 256.0 / m;
    [
        (c[0] * s) as u8,
        (c[1] * s) as u8,
        (c[2] * s) as u8,
        (e + 128) as u8,
    ]
}

fn header(w: usize, h: usize) -> Vec<u8> {
    format!("#?RADIANCE\n# made in a test\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes()
}

/// A flat file.
fn flat_file(w: usize, h: usize, px: &[[f64; 3]]) -> Vec<u8> {
    let mut b = header(w, h);
    for p in px {
        b.extend(rgbe(*p));
    }
    b
}

/// A run-length coded file: every channel of a row as runs and literal stretches.
fn rle_file(w: usize, h: usize, px: &[[f64; 3]], min_run: usize) -> Vec<u8> {
    let mut b = header(w, h);
    for row in px.chunks(w) {
        b.extend([2, 2, (w >> 8) as u8, (w & 255) as u8]);
        let enc: Vec<[u8; 4]> = row.iter().map(|p| rgbe(*p)).collect();
        for ch in 0..4 {
            let vals: Vec<u8> = enc.iter().map(|p| p[ch]).collect();
            let mut i = 0;
            while i < w {
                let mut run = 1;
                while i + run < w && vals[i + run] == vals[i] && run < 127 {
                    run += 1;
                }
                if run >= min_run {
                    b.extend([128 + run as u8, vals[i]]);
                    i += run;
                } else {
                    let n = (w - i).min(2);
                    b.push(n as u8);
                    b.extend(&vals[i..i + n]);
                    i += n;
                }
            }
        }
    }
    b
}

fn grid(w: usize, h: usize) -> Vec<[f64; 3]> {
    (0..w * h)
        .map(|i| {
            [
                0.25 * ((i % 7) + 1) as f64,
                0.5 * ((i % 5) + 1) as f64,
                2.0 * ((i % 3) as f64),
            ]
        })
        .collect()
}

#[test]
fn flat_and_run_length_files_decode_to_the_colours_they_were_made_from() {
    let (w, h) = (16, 6);
    let src = grid(w, h);
    for bytes in [
        flat_file(w, h, &src),
        rle_file(w, h, &src, 3),
        rle_file(w, h, &src, 1),
    ] {
        let img = Hdri::from_rgbe(&bytes).unwrap();
        assert_eq!((img.width(), img.height()), (w, h));
        for (i, c) in src.iter().enumerate() {
            let got = img.texel(i % w, i / w);
            // one mantissa step: the colour is cut to 8 bits under the largest channel
            let m = c[0].max(c[1]).max(c[2]);
            for k in 0..3 {
                assert!(
                    (f64::from(got[k]) - c[k]).abs() <= m / 128.0 + 1e-9,
                    "pixel {i} channel {k}: {} against {}",
                    got[k],
                    c[k]
                );
            }
        }
    }
    // powers of two come back exactly
    let exact = Hdri::from_rgbe(&flat_file(2, 2, &[[0.5, 0.25, 8.0]; 4])).unwrap();
    assert_eq!(exact.texel(1, 1), [0.5, 0.25, 8.0]);
}

#[test]
fn a_file_with_the_rows_from_the_bottom_is_turned_over() {
    let (w, h) = (4, 3);
    let src = grid(w, h);
    // the file lists the bottom row first: build it from the rows in reverse
    let mut rev = header(w, h);
    let at = rev.windows(9).position(|x| x == b"-Y 3 +X 4").unwrap();
    rev[at] = b'+';
    for row in src.chunks(w).rev() {
        for p in row {
            rev.extend(rgbe(*p));
        }
    }
    let upside = Hdri::from_rgbe(&rev).unwrap();
    let plain = Hdri::from_rgbe(&flat_file(w, h, &src)).unwrap();
    for y in 0..h {
        for x in 0..w {
            assert_eq!(upside.texel(x, y), plain.texel(x, y), "({x}, {y})");
        }
    }
}

#[test]
fn old_style_repeat_markers_count_in_steps_of_256() {
    // a row of 258 pixels: one pixel, a marker (1, 1, 1, 1) that repeats it once, and a second
    // marker that repeats it 1 << 8 = 256 times: 1 + 1 + 256
    let w = 258;
    let mut b = header(w, 2);
    for _ in 0..2 {
        b.extend(rgbe([0.5, 0.25, 0.125]));
        b.extend([1, 1, 1, 1]);
        b.extend([1, 1, 1, 1]);
    }
    let img = Hdri::from_rgbe(&b).unwrap();
    for x in [0, 1, 2, 100, 257] {
        assert_eq!(img.texel(x, 1), [0.5, 0.25, 0.125], "column {x}");
    }
}

#[test]
fn a_bad_file_is_refused_with_a_plain_message() {
    let ok = flat_file(4, 2, &[[1.0; 3]; 8]);
    let said = |b: &[u8]| Hdri::from_rgbe(b).unwrap_err().0;
    assert!(said(b"hello").contains("too short"), "{}", said(b"hello"));
    assert!(said(b"P6\n1 1\n255\n").contains("#?RADIANCE"));
    let mut xyz = ok.clone();
    let at = xyz.windows(7).position(|w| w == b"32-bit_").unwrap();
    xyz.splice(at + 11..at + 15, *b"xyze");
    assert!(
        said(&xyz).contains("only 32-bit_rle_rgbe"),
        "{}",
        said(&xyz)
    );
    let cut = &ok[..ok.len() - 5];
    assert!(
        said(cut).contains("ends in the middle of row"),
        "{}",
        said(cut)
    );
    let turned = String::from_utf8(header(4, 2))
        .unwrap()
        .replace("-Y 2 +X 4", "+X 4 -Y 2");
    assert!(said(turned.as_bytes()).contains("turns the picture"));
    let big = String::from_utf8(header(4, 2))
        .unwrap()
        .replace("-Y 2 +X 4", "-Y 20000 +X 40000");
    assert!(said(big.as_bytes()).contains("the most allowed"));
    let tiny = String::from_utf8(header(4, 2))
        .unwrap()
        .replace("-Y 2 +X 4", "-Y 1 +X 1");
    assert!(said(tiny.as_bytes()).contains("at least 2 x 2"));
}

#[test]
fn a_constant_sky_gives_its_colour_in_every_direction() {
    let c = [0.5, 0.25, 2.0];
    let img = Hdri::from_rgbe(&flat_file(32, 16, &[c; 512])).unwrap();
    for d in [
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [-0.6, 0.0, 0.8],
        [0.3, -0.5, -0.812_403_840_463_596],
    ] {
        let l = img.radiance(d);
        for k in 0..3 {
            assert!((l[k] - c[k]).abs() < 1e-6, "{d:?}: {l:?}");
        }
    }
    let lit = img.with_light(3.0, 33.0);
    assert!((lit.radiance([0.0, 1.0, 0.0])[2] - 6.0).abs() < 1e-6);
}

/// The direction at the middle of texel (x, y) of a w x h picture, by the module's mapping.
fn centre(x: usize, y: usize, w: usize, h: usize) -> [f64; 3] {
    let a = ((x as f64 + 0.5) / w as f64 - 0.5) * TAU;
    let polar = (y as f64 + 0.5) / h as f64 * PI;
    [polar.sin() * a.cos(), polar.sin() * a.sin(), polar.cos()]
}

#[test]
fn rotation_moves_a_bright_texel_by_the_angle() {
    let (w, h) = (64usize, 32usize);
    let mut px = vec![[0.0f32; 3]; w * h];
    let (bx, by) = (40usize, 10usize);
    px[by * w + bx] = [4.0, 4.0, 4.0];
    let img = Hdri::new(w, h, px).unwrap();
    // unrotated: the texel's own direction is bright, and a quarter turn away is dark
    let here = centre(bx, by, w, h);
    assert!((img.radiance(here)[0] - 4.0).abs() < 1e-6);
    // 90 degrees = a quarter of the width = 16 columns: the bright texel is seen where the
    // texel 16 columns further along lay
    let turned = img.clone().with_light(1.0, 90.0);
    let want = centre(bx + 16, by, w, h);
    assert!(
        (turned.radiance(want)[0] - 4.0).abs() < 1e-6,
        "{:?}",
        turned.radiance(want)
    );
    assert!(turned.radiance(here)[0] < 1e-6);
    // the same direction turned by the angle in the plane: rotate `here` by 90 degrees about Z
    let r = [-here[1], here[0], here[2]];
    assert!((turned.radiance(r)[0] - 4.0).abs() < 1e-6);
    // 360 degrees changes nothing; -90 goes the other way
    let full = img.clone().with_light(1.0, 360.0);
    assert!((full.radiance(here)[0] - 4.0).abs() < 1e-6);
    let back = img.with_light(1.0, -90.0);
    assert!((back.radiance(centre(bx - 16, by, w, h))[0] - 4.0).abs() < 1e-6);
}

fn top_camera() -> Camera {
    Camera {
        eye: [0.0, 0.0, 200.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Orthographic,
        ortho_height: 48.0,
        near: 0.0,
        far: 1.0,
    }
}

fn floor_scene() -> TraceScene {
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain([200; 3]));
    let pos = [
        -40.0, -40.0, 0.0, 40.0, -40.0, 0.0, 40.0, 40.0, 0.0, -40.0, 40.0, 0.0,
    ];
    s.add_mesh(&pos, &[0.0, 0.0, 1.0].repeat(4), &[0, 1, 2, 0, 2, 3], m);
    s
}

fn dark_lights() -> Lights {
    let mut l = Lights::default();
    l.key.colour = [0.0; 3];
    l.fill.colour = [0.0; 3];
    l.ambient = [0.0; 3];
    l
}

#[test]
fn a_constant_sky_lights_an_open_surface_with_its_own_colour_and_fills_the_background() {
    let sky = [0.5, 0.25, 0.125];
    let img = Hdri::from_rgbe(&flat_file(32, 16, &[sky; 512])).unwrap();
    let mut o = TraceOptions::new(64, 48);
    o.samples = 1;
    o.reflections = false;
    o.lights = dark_lights();
    o.hdri = Some(Arc::new(img));
    o.background = Background::Sky;
    // the floor (grey 200) under a sky of constant light L shows (200/255) L; beyond its
    // edge the camera sees L itself
    let image = render_trace(&floor_scene(), &top_camera(), &o).unwrap().0;
    let px = image.pixel(32, 24);
    for k in 0..3 {
        let want = 200.0 / 255.0 * sky[k] * 255.0;
        assert!(
            (f64::from(px[k]) - want).abs() <= 1.5,
            "{px:?} against {want}"
        );
    }
    // ao off: same, with no occlusion rays
    let mut o2 = o.clone();
    o2.ao_samples = 0;
    let p2 = render_trace(&floor_scene(), &top_camera(), &o2)
        .unwrap()
        .0
        .pixel(10, 10);
    assert!(
        (f64::from(p2[0]) - 200.0 / 255.0 * 0.5 * 255.0).abs() <= 1.5,
        "{p2:?}"
    );
    // the background: a camera that sees only the sky
    let empty = TraceScene::default();
    let b = render_trace(&empty, &top_camera(), &o)
        .unwrap()
        .0
        .pixel(5, 5);
    for k in 0..3 {
        assert!((f64::from(b[k]) - sky[k] * 255.0).abs() <= 1.0, "{b:?}");
    }
}

#[test]
fn the_sky_picture_scales_with_its_intensity_and_a_roof_blocks_it() {
    let sky = [0.4; 3];
    let base = Hdri::from_rgbe(&flat_file(32, 16, &[sky; 512])).unwrap();
    let mut o = TraceOptions::new(64, 48);
    o.samples = 1;
    o.reflections = false;
    o.lights = dark_lights();
    o.ground = None;
    o.hdri = Some(Arc::new(base.clone().with_light(0.5, 0.0)));
    let half = render_trace(&floor_scene(), &top_camera(), &o)
        .unwrap()
        .0
        .pixel(32, 24)[0];
    assert!(
        (f64::from(half) - 200.0 / 255.0 * 0.2 * 255.0).abs() <= 1.5,
        "{half}"
    );
    // a small roof 10 mm up over the middle shuts part of the sky out of the floor beside it
    let mut s = floor_scene();
    let m = s.add_material(Material::plain([0; 3]));
    let roof = [
        -15.0, -15.0, 10.0, 15.0, -15.0, 10.0, 15.0, 15.0, 10.0, -15.0, 15.0, 10.0,
    ];
    s.add_mesh(&roof, &[0.0, 0.0, 1.0].repeat(4), &[0, 1, 2, 0, 2, 3], m);
    o.hdri = Some(Arc::new(base));
    let at = |sc: &TraceScene, x: u32, y: u32| {
        f64::from(render_trace(sc, &top_camera(), &o).unwrap().0.pixel(x, y)[0])
    };
    // (17, 0) on the floor, 2 mm from the roof's edge, is pixel (49, 24); far from the roof (-30, 0) is pixel (2, 24)
    let (open, roofed) = (at(&floor_scene(), 49, 24), at(&s, 49, 24));
    assert!((open - 200.0 / 255.0 * 0.4 * 255.0).abs() <= 1.5, "{open}");
    assert!(roofed < 0.85 * open, "roofed {roofed}, open {open}");
    let far = at(&s, 2, 24);
    // 15 mm out the roof still takes a little, but much less than 2 mm out
    assert!(
        far > roofed + 10.0 && far <= open + 1.0,
        "far {far}, roofed {roofed}, open {open}"
    );
}

#[test]
fn the_light_on_a_floor_is_the_cosine_weighted_mean_of_the_sky() {
    // a sky whose light is cos(angle from straight up) above the horizon and 0 below: the
    // mean of cos(a) over cosine-weighted directions is the integral of cos^2 a sin a over
    // the hemisphere divided by the integral of cos a sin a = (1/3) / (1/2) = 2/3
    let (w, h) = (64usize, 32usize);
    let mut px = Vec::new();
    for y in 0..h {
        let polar = (y as f64 + 0.5) / h as f64 * PI;
        px.extend(std::iter::repeat_n([polar.cos().max(0.0) as f32; 3], w));
    }
    let mut o = TraceOptions::new(64, 48);
    o.samples = 1;
    o.reflections = false;
    o.ao_samples = 256;
    o.lights = dark_lights();
    o.hdri = Some(Arc::new(Hdri::new(w, h, px).unwrap()));
    let img = render_trace(&floor_scene(), &top_camera(), &o).unwrap().0;
    let mut sum = 0.0;
    for y in 14..34 {
        for x in 22..42 {
            sum += f64::from(img.pixel(x, y)[0]);
        }
    }
    let mean = sum / 400.0 / 255.0;
    let want = 200.0 / 255.0 * 2.0 / 3.0;
    assert!(
        (mean - want).abs() < 0.05 * want,
        "mean {mean}, wanted {want}"
    );
}

#[test]
fn a_mirror_shows_the_sky_picture_and_no_occlusion_rays_means_no_blocking() {
    let sky = [0.3, 0.6, 0.2];
    let img = Arc::new(Hdri::from_rgbe(&flat_file(32, 16, &[sky; 512])).unwrap());
    let mut o = TraceOptions::new(64, 48);
    o.samples = 1;
    o.lights = dark_lights();
    o.hdri = Some(Arc::clone(&img));
    let mut mirror = TraceScene::default();
    let mut m = Material::plain([200; 3]);
    m.gloss = 1.0;
    m.metallic = 1.0;
    let mi = mirror.add_material(m);
    let pos = [
        -40.0, -40.0, 0.0, 40.0, -40.0, 0.0, 40.0, 40.0, 0.0, -40.0, 40.0, 0.0,
    ];
    mirror.add_mesh(&pos, &[0.0, 0.0, 1.0].repeat(4), &[0, 1, 2, 0, 2, 3], mi);
    // straight down at the mirror: the reflected ray goes straight up and sees the sky
    let p = render_trace(&mirror, &top_camera(), &o)
        .unwrap()
        .0
        .pixel(32, 24);
    for k in 0..3 {
        let want = 200.0 / 255.0 * sky[k] * 255.0;
        assert!(
            (f64::from(p[k]) - want).abs() <= 2.0,
            "{p:?} against {want}"
        );
    }
    // without occlusion rays a roof does not shade the floor (ao_samples 0 is "off")
    let mut s = floor_scene();
    let m = s.add_material(Material::plain([0; 3]));
    let roof = [
        -15.0, -15.0, 10.0, 15.0, -15.0, 10.0, 15.0, 15.0, 10.0, -15.0, 15.0, 10.0,
    ];
    s.add_mesh(&roof, &[0.0, 0.0, 1.0].repeat(4), &[0, 1, 2, 0, 2, 3], m);
    o.ao_samples = 0;
    o.reflections = false;
    let p = render_trace(&s, &top_camera(), &o).unwrap().0.pixel(49, 24);
    let want = 200.0 / 255.0 * sky[1] * 255.0;
    assert!(
        (f64::from(p[1]) - want).abs() <= 2.0,
        "{p:?} against {want}"
    );
}
