#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The navigation cube as it is painted: its axis letters are never under an arrow (a sweep of
//! orientations, measured on the shapes), and pictures drawn on the processor
//! (`crisp_common::CpuRenderer`) in every look (`Look::ALL`), dark and light, at 100, 125, 150
//! and 200 %, in which every axis letter is seen in its own colour. The pictures are written to the folder
//! `SF_CUBE_SHOTS` names, to be looked at by eye.
mod crisp_common;

use crisp_common::CpuRenderer;
use eframe::egui::{self, Color32, Pos2, Rect, vec2};
use egui_kittest::Harness;
use sf_gui::theme::{Look, Tokens};
use sf_gui::viewcube::{self, CubeStyle};
use sf_nav::nav::{Hover, Nav};
use sf_viewport::OrbitCamera;

type V3 = [f64; 3];

fn unit(v: V3) -> V3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / l)
}

/// A camera looking from `dir` (target to eye) with `up` as near up as it can be.
fn cam_from(dir: V3, up: V3) -> OrbitCamera {
    let towards = unit(dir);
    let a = up[0] * towards[0] + up[1] * towards[1] + up[2] * towards[2];
    let mut sq = [0, 1, 2].map(|i| up[i] - a * towards[i]);
    if sq.iter().map(|c| c * c).sum::<f64>() < 1e-6 {
        sq = [0.0, 1.0, 0.0];
    }
    OrbitCamera {
        towards,
        up: unit(sq),
        ..OrbitCamera::default()
    }
}

/// Orientations from all round the sphere, with a roll now and then: the standard views, the
/// eight corners, and a spiral between them.
fn orientations() -> Vec<OrbitCamera> {
    let mut v = Vec::new();
    for x in -1i8..=1 {
        for y in -1i8..=1 {
            for z in -1i8..=1 {
                if (x, y, z) == (0, 0, 0) {
                    continue;
                }
                let d = [f64::from(x), f64::from(y), f64::from(z)];
                v.push(cam_from(d, [0.0, 0.0, 1.0]));
                v.push(cam_from(d, [1.0, 0.0, 0.0]));
            }
        }
    }
    let n = 400;
    for i in 0..n {
        // a Fibonacci spiral, each with its own roll
        let f = (f64::from(i) + 0.5) / f64::from(n);
        let z = 1.0 - 2.0 * f;
        let r = (1.0 - z * z).sqrt();
        let a = f64::from(i) * 2.399_963;
        let d = [r * a.cos(), r * a.sin(), z];
        let roll = f64::from(i) * 0.7;
        let up = [roll.cos() * 0.3, roll.sin() * 0.3, 1.0];
        v.push(cam_from(d, up));
    }
    v
}

fn view() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(420.0, 320.0))
}

fn all_tokens() -> Vec<Tokens> {
    let mut v = Vec::new();
    for look in Look::ALL {
        for dark in [true, false] {
            v.push(Tokens::of_dark(look, dark));
        }
    }
    v
}

/// Whether the closed triangle `t` and the rectangle `r` share a point.
fn tri_meets_rect(t: [Pos2; 3], r: Rect) -> bool {
    if t.iter().any(|p| r.contains(*p)) {
        return true;
    }
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    if corners.iter().any(|c| in_tri(t, *c)) {
        return true;
    }
    (0..3).any(|i| segment_meets_rect(t[i], t[(i + 1) % 3], r, 0.0))
}

fn in_tri(t: [Pos2; 3], p: Pos2) -> bool {
    let s = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let (d1, d2, d3) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// The distance from `p` to the segment `a b`.
fn to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 < 1e-9 {
        0.0
    } else {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    };
    (a + ab * t - p).length()
}

/// Whether the segment `a b`, `half` wide on each side, meets the rectangle `r`.
fn segment_meets_rect(a: Pos2, b: Pos2, r: Rect, half: f32) -> bool {
    let grown = r.expand(half);
    if grown.contains(a) || grown.contains(b) {
        return true;
    }
    // sample along the segment: finer than the smallest letter
    let n = ((b - a).length() / 0.5).ceil().max(1.0) as usize;
    (0..=n).any(|i| {
        let p = a + (b - a) * (i as f32 / n as f32);
        let q = p.clamp(r.min, r.max);
        (p - q).length() <= half
    }) || {
        let c = r.center();
        to_segment(c, a, b) <= half
    }
}

#[test]
fn no_axis_letter_of_the_cube_is_ever_under_an_arrow() {
    let nav = Nav::default();
    let mut bad = Vec::new();
    let cams = orientations();
    assert!(cams.len() > 400);
    for cam in &cams {
        let marks = viewcube::cube_axes(view(), cam, &nav);
        for m in &marks {
            for o in &marks {
                // the shaft as painted (its stroke's half width), and the head
                if segment_meets_rect(o.shaft[0], o.shaft[1], m.letter, o.half_width) {
                    bad.push(format!(
                        "{} under the shaft of {} from {:?} up {:?}",
                        m.name, o.name, cam.towards, cam.up
                    ));
                }
                // (an axis seen end-on has no head: its three points are at the tip)
                if o.head[0] != o.head[1] && tri_meets_rect(o.head, m.letter) {
                    bad.push(format!(
                        "{} under the head of {} from {:?} up {:?}",
                        m.name, o.name, cam.towards, cam.up
                    ));
                }
                if o.name != m.name && o.letter.intersects(m.letter) {
                    bad.push(format!(
                        "{} on {} from {:?} up {:?}",
                        m.name, o.name, cam.towards, cam.up
                    ));
                }
            }
            // and the letter stays in the picture
            assert!(view().contains_rect(m.letter), "{} out of the view", m.name);
        }
    }
    bad.truncate(30);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn no_axis_letter_of_the_corner_triad_is_ever_under_a_line_or_another_letter() {
    let mut bad = Vec::new();
    for cam in &orientations() {
        let marks = viewcube::triad_axes(view(), cam);
        for m in &marks {
            for o in &marks {
                if segment_meets_rect(o.shaft[0], o.shaft[1], m.letter, o.half_width) {
                    bad.push(format!(
                        "{} under the line of {} from {:?}",
                        m.name, o.name, cam.towards
                    ));
                }
                if o.name != m.name && o.letter.intersects(m.letter) {
                    bad.push(format!("{} on {} from {:?}", m.name, o.name, cam.towards));
                }
            }
        }
    }
    bad.truncate(30);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn the_letters_are_painted_after_every_arrow_and_every_face() {
    // whatever the cube's parts are sorted by, a letter is the last thing laid on its place
    let ctx = egui::Context::default();
    let nav = Nav::default();
    let idle = Hover {
        facet: None,
        button: None,
    };
    for t in all_tokens() {
        for cam in orientations().iter().step_by(37) {
            let mut out: Option<egui::FullOutput> = None;
            for _ in 0..2 {
                if let Some(o) = out.as_mut() {
                    o.textures_delta.clear();
                }
                out = Some(ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(view()),
                        ..Default::default()
                    },
                    |ui| {
                        sf_gui::theme::install(ui.ctx(), &t, false);
                        viewcube::paint_nav(
                            ui,
                            &viewcube::NavLook {
                                view: view(),
                                cam,
                                nav: &nav,
                                hover: idle,
                                down: None,
                                style: CubeStyle::MatchLook,
                            },
                        );
                    },
                ));
            }
            let mut out = out.unwrap();
            out.textures_delta.clear();
            let mut shapes = Vec::new();
            for c in &out.shapes {
                flatten(&c.shape, &mut shapes);
            }
            let last_other = shapes
                .iter()
                .rposition(|s| !matches!(s, egui::Shape::Text(_)) && !is_badge(s))
                .unwrap();
            let letters: Vec<usize> = shapes
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    matches!(s, egui::Shape::Text(tx) if ["X", "Y", "Z"].contains(&tx.galley.text()))
                })
                .map(|(i, _)| i)
                .collect();
            assert_eq!(letters.len(), 3, "three letters");
            // only the buttons' widgets (no shapes) and the badges come after the arrows
            let first_badge = shapes.iter().position(is_badge).unwrap_or(letters[0]);
            assert!(
                letters.iter().all(|i| *i > last_other) && first_badge > last_other,
                "a letter is painted before an arrow or a face: {letters:?} last other {last_other}"
            );
        }
    }
}

fn flatten(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|x| flatten(x, out)),
        egui::Shape::Noop => {}
        x => out.push(x.clone()),
    }
}

/// The small round ground under an axis letter.
fn is_badge(s: &egui::Shape) -> bool {
    matches!(s, egui::Shape::Circle(c) if c.radius > 5.0 && c.radius < 12.0 && c.fill.a() > 200 && c.stroke.width > 0.0 && c.stroke.width < 1.5)
}

// ------------------------------------------------------------------ pictures

struct Scene {
    t: Tokens,
    cam: OrbitCamera,
    nav: Nav,
    hover: Hover,
    style: CubeStyle,
}

fn harness(ppp: f32, s: Scene) -> Harness<'static, Scene> {
    let mut h = Harness::builder()
        .with_size(view().size())
        .with_pixels_per_point(ppp)
        .renderer(CpuRenderer::default())
        .build_ui_state(
            |ui, s: &mut Scene| {
                sf_gui::fonts::install_once(ui.ctx());
                sf_gui::theme::install(ui.ctx(), &s.t, false);
                let r = ui.max_rect();
                ui.painter().rect_filled(r.expand(10.0), 0.0, s.t.view_bg);
                viewcube::triad(ui, r, &s.cam, s.style);
                viewcube::paint_nav(
                    ui,
                    &viewcube::NavLook {
                        view: r,
                        cam: &s.cam,
                        nav: &s.nav,
                        hover: s.hover,
                        down: None,
                        style: s.style,
                    },
                );
            },
            s,
        );
    h.run_steps(3);
    h
}

/// The cube's corner of the picture (170 points square, as the cube's own square).
fn cube_crop(img: &image::RgbaImage, ppp: f32) -> image::RgbaImage {
    let (w, h) = ((210.0 * ppp) as u32, (240.0 * ppp) as u32);
    let x = img.width() - w;
    image::imageops::crop_imm(img, x, 0, w, h.min(img.height())).to_image()
}

fn triad_crop(img: &image::RgbaImage, ppp: f32) -> image::RgbaImage {
    let side = (90.0 * ppp) as u32;
    let y = img.height() - side;
    image::imageops::crop_imm(img, 0, y, side, side).to_image()
}

/// Pictures side by side on the view's ground.
fn sheet(parts: &[image::RgbaImage], ground: Color32) -> image::RgbaImage {
    let w: u32 = parts.iter().map(|p| p.width() + 4).sum();
    let h = parts.iter().map(|p| p.height()).max().unwrap_or(1);
    let mut out =
        image::RgbaImage::from_pixel(w, h, image::Rgba([ground.r(), ground.g(), ground.b(), 255]));
    let mut x = 0;
    for p in parts {
        image::imageops::overlay(&mut out, p, i64::from(x), 0);
        x += p.width() + 4;
    }
    out
}

/// How many pixels within `r` (points) are mostly the ink `c` over the card `card`: on the line
/// from the card's colour to the ink, at least 60 % of the way, and close to it (the
/// edges of a small letter are blends of the two).
fn inked(img: &image::RgbaImage, ppp: f32, r: Rect, c: Color32, card: Color32) -> usize {
    let mut n = 0;
    let (x0, y0) = (
        (r.min.x * ppp).floor() as u32,
        (r.min.y * ppp).floor() as u32,
    );
    let (x1, y1) = (
        ((r.max.x * ppp).ceil() as u32).min(img.width()),
        ((r.max.y * ppp).ceil() as u32).min(img.height()),
    );
    let f = |c: Color32| [f32::from(c.r()), f32::from(c.g()), f32::from(c.b())];
    let (a, b) = (f(card), f(c));
    let ab: Vec<f32> = (0..3).map(|i| b[i] - a[i]).collect();
    let l2: f32 = ab.iter().map(|v| v * v).sum::<f32>().max(1.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = img.get_pixel(x, y);
            let q = [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])];
            let t = (0..3).map(|i| (q[i] - a[i]) * ab[i]).sum::<f32>() / l2;
            let off: f32 = (0..3)
                .map(|i| (a[i] + ab[i] * t - q[i]).powi(2))
                .sum::<f32>()
                .sqrt();
            if t > 0.6 && off < 30.0 {
                n += 1;
            }
        }
    }
    n
}

fn picture_cams() -> Vec<(&'static str, OrbitCamera)> {
    vec![
        ("iso", OrbitCamera::default()),
        ("top", cam_from([0.0, 0.0, 1.0], [0.0, 1.0, 0.0])),
        ("front", cam_from([0.0, -1.0, 0.0], [0.0, 0.0, 1.0])),
        ("high", cam_from([0.3, -0.4, 1.0], [0.0, 0.0, 1.0])),
        ("corner", cam_from([-1.0, -1.0, 1.0], [0.0, 0.0, 1.0])),
        ("under", cam_from([1.0, 1.0, -1.0], [0.0, 0.0, 1.0])),
        ("rolled", cam_from([1.0, -0.6, 0.5], [0.6, 0.2, 1.0])),
    ]
}

#[test]
fn pictures_of_the_cube_in_every_look_show_every_axis_letter_in_its_colour() {
    let dir = std::env::var_os("SF_CUBE_SHOTS").map(std::path::PathBuf::from);
    if let Some(d) = &dir {
        std::fs::create_dir_all(d).unwrap();
    }
    let idle = Hover {
        facet: None,
        button: None,
    };
    let nav = Nav::default();
    let mut bad = Vec::new();
    for t in all_tokens() {
        let name = format!(
            "{}-{}",
            format!("{:?}", t.look).to_lowercase(),
            if t.dark() { "dark" } else { "light" }
        );
        // the orientations at 100 %, and the iso view (with a face under the pointer) at every scale
        let mut cubes = Vec::new();
        let mut triads = Vec::new();
        for (cn, cam) in picture_cams() {
            let mut h = harness(
                1.0,
                Scene {
                    t,
                    cam,
                    nav: Nav::default(),
                    hover: idle,
                    style: CubeStyle::MatchLook,
                },
            );
            let img = h.render().unwrap();
            for m in viewcube::cube_axes(view(), &cam, &nav) {
                // the letter's own colour is seen inside its box: nothing lies over it
                let ink = viewcube::axis_letter_colour(&t, CubeStyle::MatchLook, m.k);
                let card = viewcube::axis_card_colour(&t, CubeStyle::MatchLook);
                if inked(&img, 1.0, m.letter, ink, card) < 4 {
                    bad.push(format!("{name} {cn}: {} not seen", m.name));
                }
            }
            cubes.push(cube_crop(&img, 1.0));
            triads.push(triad_crop(&img, 1.0));
        }
        let mut scales = Vec::new();
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let cam = OrbitCamera::default();
            let w = f64::from(view().width());
            let hover = Hover {
                facet: nav.hover(&cam, w, w - 85.0, 85.0 - 20.0).facet,
                button: None,
            };
            let mut h = harness(
                ppp,
                Scene {
                    t,
                    cam,
                    nav: Nav::default(),
                    hover,
                    style: CubeStyle::MatchLook,
                },
            );
            let img = h.render().unwrap();
            for m in viewcube::cube_axes(view(), &cam, &nav) {
                let ink = viewcube::axis_letter_colour(&t, CubeStyle::MatchLook, m.k);
                let card = viewcube::axis_card_colour(&t, CubeStyle::MatchLook);
                if inked(&img, ppp, m.letter, ink, card) < 4 {
                    bad.push(format!("{name} {ppp}: {} not seen", m.name));
                }
            }
            scales.push(cube_crop(&img, ppp));
        }
        if let Some(d) = &dir {
            sheet(&cubes, t.view_bg)
                .save(d.join(format!("{name}-orientations.png")))
                .unwrap();
            sheet(&triads, t.view_bg)
                .save(d.join(format!("{name}-triads.png")))
                .unwrap();
            sheet(&scales, t.view_bg)
                .save(d.join(format!("{name}-scales.png")))
                .unwrap();
        }
    }
    // the other styles still paint (one picture each, Frost dark and light)
    for style in CubeStyle::ALL {
        for dark in [true, false] {
            let t = Tokens::of_dark(Look::Frost, dark);
            let mut h = harness(
                1.0,
                Scene {
                    t,
                    cam: OrbitCamera::default(),
                    nav: Nav::default(),
                    hover: idle,
                    style,
                },
            );
            let img = h.render().unwrap();
            if let Some(d) = &dir {
                cube_crop(&img, 1.0)
                    .save(d.join(format!(
                        "style-{}-{}.png",
                        style.key(),
                        if dark { "dark" } else { "light" }
                    )))
                    .unwrap();
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
