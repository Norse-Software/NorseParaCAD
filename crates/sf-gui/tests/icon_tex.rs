#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The house icons as textures (`sf_gui::icon_tex`): drawn for the physical pixels they cover and
//! placed on whole pixels at 100, 125, 150 and 200 %, so the picture on the screen is the mask
//! pixel for pixel; tinted with the colour of the state; one texture shared by the tints, kept
//! between frames; a name without a house icon left to the old drawing.
mod crisp_common;

use crisp_common::CpuRenderer;
use eframe::egui::{self, Color32, Rect, Shape, TextureId, pos2, vec2};
use egui_kittest::Harness;
use sf_gui::icon_tex::{IconTextures, Look, State, Tint};
use sf_icons::house::{self, Strength, Style};

const GROUND: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1b);

struct Scene {
    tex: IconTextures,
    name: &'static str,
    rect: Rect,
    look: Look,
    state: State,
    tint: Tint,
    painted: bool,
}

fn scene(name: &'static str, rect: Rect, look: Look, state: State, tint: Tint) -> Scene {
    Scene {
        tex: IconTextures::default(),
        name,
        rect,
        look,
        state,
        tint,
        painted: false,
    }
}

fn harness(ppp: f32, s: Scene) -> Harness<'static, Scene> {
    let mut h = Harness::builder()
        .with_size(vec2(80.0, 60.0))
        .with_pixels_per_point(ppp)
        .renderer(CpuRenderer::default())
        .build_ui_state(
            |ui, s: &mut Scene| {
                ui.painter()
                    .rect_filled(ui.max_rect().expand(20.0), 0.0, GROUND);
                s.painted = s.tex.paint(ui, s.name, s.rect, s.look, s.state, &s.tint);
            },
            s,
        );
    h.run_steps(2);
    h
}

/// The icon meshes of the last frame: (texture, rectangle, colour of the corners).
fn icon_meshes(h: &Harness<'static, Scene>) -> Vec<(TextureId, Rect, Color32)> {
    fn walk(s: &Shape, out: &mut Vec<(TextureId, Rect, Color32)>) {
        match s {
            Shape::Mesh(m) if m.texture_id != TextureId::Managed(0) && m.vertices.len() == 4 => {
                out.push((m.texture_id, m.calc_bounds(), m.vertices[0].color));
            }
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

/// What a pixel of the ground becomes under a texel of alpha `a` tinted with `tint` (egui's own
/// blending: premultiplied colour in gamma space).
fn over(a: u8, tint: Color32) -> [f64; 3] {
    let t = [tint.r(), tint.g(), tint.b(), tint.a()].map(f64::from);
    let a = f64::from(a) / 255.0;
    let src = [t[0] * a, t[1] * a, t[2] * a, t[3] * a];
    let g = [GROUND.r(), GROUND.g(), GROUND.b()].map(f64::from);
    let k = 1.0 - src[3] / 255.0;
    [src[0] + g[0] * k, src[1] + g[1] * k, src[2] + g[2] * k]
}

#[test]
fn an_icon_is_on_whole_pixels_and_drawn_texel_for_pixel_at_100_125_150_and_200_percent() {
    // a 16 point icon at an awkward place: the corner on a fraction of a pixel at every scale
    let tint = Tint::fallback(true);
    for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
        let rect = Rect::from_min_size(pos2(10.3, 7.6), vec2(16.0, 16.0));
        let mut h = harness(ppp, scene("extrude", rect, Look::Mono, State::Normal, tint));
        assert!(h.state().painted);
        let meshes = icon_meshes(&h);
        assert_eq!(meshes.len(), 1, "at {ppp}");
        let (tex, r, _) = meshes[0];
        let whole = |v: f32| (v * ppp - (v * ppp).round()).abs() < 1e-3;
        assert!(
            whole(r.min.x) && whole(r.min.y) && whole(r.width()) && whole(r.height()),
            "{r:?} at {ppp}"
        );
        // the texture is drawn for exactly the pixels the rectangle covers
        let px = (16.0 * ppp).round() as u32;
        assert!((r.width() * ppp - px as f32).abs() < 1e-3, "{r:?} at {ppp}");
        let size = h.ctx.tex_manager().read().meta(tex).unwrap().size;
        assert_eq!(size, [px as usize, px as usize], "at {ppp}");
        // and the picture on the screen is the mask, pixel for pixel
        let img = h.render().unwrap();
        let mask = house::mask("extrude", Style::Mono, px, Strength::DARK).unwrap();
        let (x0, y0) = (
            (r.min.x * ppp).round() as u32,
            (r.min.y * ppp).round() as u32,
        );
        let mut worst = 0.0_f64;
        for y in 0..px {
            for x in 0..px {
                let a = mask.rgba[((y * px + x) * 4 + 3) as usize];
                let want = over(a, tint.ink);
                let got = img.get_pixel(x0 + x, y0 + y).0;
                for i in 0..3 {
                    worst = worst.max((f64::from(got[i]) - want[i]).abs());
                }
            }
        }
        assert!(
            worst <= 2.0,
            "at {ppp}: a pixel {worst} levels off the mask"
        );
        // the master follows the physical pixels: 16 points are the small master at 100 % only
        assert_eq!(
            mask.grid,
            if ppp <= 1.125 {
                house::Grid::G16
            } else {
                house::Grid::G24
            }
        );
    }
}

#[test]
fn the_tint_follows_the_colour_it_is_given() {
    let rect = Rect::from_min_size(pos2(8.0, 8.0), vec2(32.0, 32.0));
    for colour in [
        Color32::from_rgb(0xff, 0x80, 0x00),
        Color32::from_rgb(0x20, 0xc0, 0x60),
        Color32::from_rgb(0xd5, 0xde, 0xe8),
    ] {
        let tint = Tint {
            ink: colour,
            ..Tint::fallback(true)
        };
        let mut h = harness(1.0, scene("fillet", rect, Look::Mono, State::Normal, tint));
        let meshes = icon_meshes(&h);
        assert_eq!(meshes[0].2, colour);
        // the fully inked pixels are the colour itself
        let img = h.render().unwrap();
        let mask = house::mask("fillet", Style::Mono, 32, Strength::DARK).unwrap();
        let mut full = 0;
        for y in 0..32u32 {
            for x in 0..32u32 {
                if mask.rgba[((y * 32 + x) * 4 + 3) as usize] == 255 {
                    let got = img.get_pixel(8 + x, 8 + y).0;
                    let want = [colour.r(), colour.g(), colour.b()];
                    for i in 0..3 {
                        assert!(got[i].abs_diff(want[i]) <= 1, "{got:?} vs {want:?}");
                    }
                    full += 1;
                }
            }
        }
        assert!(full > 30, "{full} full pixels");
    }
}

#[test]
fn hovered_disabled_and_active_states_change_the_tint_or_the_master_not_the_rest() {
    let rect = Rect::from_min_size(pos2(4.0, 4.0), vec2(24.0, 24.0));
    let tint = Tint::fallback(true);
    let shot = |state: State| {
        let h = harness(1.0, scene("hole", rect, Look::Mono, state, tint));
        let m = icon_meshes(&h);
        assert_eq!(m.len(), 1, "{state:?}");
        (
            m[0].0,
            m[0].2,
            h.ctx
                .tex_manager()
                .read()
                .meta(m[0].0)
                .unwrap()
                .name
                .clone(),
        )
    };
    let (_, normal, normal_name) = shot(State::Normal);
    let (_, hovered, hovered_name) = shot(State::Hovered);
    let (_, disabled, disabled_name) = shot(State::Disabled);
    let (_, active, active_name) = shot(State::Active);
    assert_eq!(normal, tint.ink);
    assert_eq!(hovered, tint.hovered);
    assert_eq!(disabled, tint.disabled);
    assert_eq!(active, tint.ink);
    assert_ne!(normal, hovered);
    // the normal, hovered and disabled states share one picture; the active one has its own master
    assert_eq!(normal_name, hovered_name);
    assert_eq!(normal_name, disabled_name);
    assert_ne!(normal_name, active_name);
    assert!(active_name.contains("Active"), "{active_name}");
    // disabled is see-through
    assert!(disabled.a() < 128, "{disabled:?}");
}

#[test]
fn one_texture_serves_every_tint_and_is_kept_between_frames() {
    let ctx = egui::Context::default();
    let mut tex = IconTextures::default();
    let a = tex
        .texture(&ctx, "mate", Style::Mono, 24, Strength::DARK)
        .unwrap();
    let b = tex
        .texture(&ctx, "mate", Style::Mono, 24, Strength::DARK)
        .unwrap();
    assert_eq!(a, b);
    assert_eq!(tex.len(), 1);
    // a new size, a new style or a new strength is a new texture
    tex.texture(&ctx, "mate", Style::Mono, 30, Strength::DARK)
        .unwrap();
    tex.texture(&ctx, "mate", Style::Duo, 24, Strength::DARK)
        .unwrap();
    tex.texture(&ctx, "mate", Style::Mono, 24, Strength::LIGHT)
        .unwrap();
    assert_eq!(tex.len(), 4);
    assert!(
        tex.texture(&ctx, "no-such-icon", Style::Mono, 24, Strength::DARK)
            .is_none()
    );
    // the cache stays bounded when the scale keeps changing
    for px in 8..(8 + sf_gui::icon_tex::TEXTURE_LIMIT as u32 + 40) {
        tex.texture(&ctx, "mate", Style::Mono, px, Strength::DARK)
            .unwrap();
    }
    assert!(
        tex.len() <= sf_gui::icon_tex::TEXTURE_LIMIT,
        "{}",
        tex.len()
    );
}

#[test]
fn the_accent_look_paints_the_subject_in_the_highlight_and_the_rest_in_the_ink() {
    let rect = Rect::from_min_size(pos2(4.0, 4.0), vec2(32.0, 32.0));
    let tint = Tint::fallback(false);
    let h = harness(
        1.0,
        scene("extrude", rect, Look::Accent, State::Normal, tint),
    );
    let m = icon_meshes(&h);
    assert_eq!(m.len(), 2, "two layers");
    assert_eq!(m[0].2, tint.ink);
    assert_eq!(m[1].2, tint.highlight);
    // disabled: both layers in the disabled colour
    let h = harness(
        1.0,
        scene("extrude", rect, Look::Accent, State::Disabled, tint),
    );
    let m = icon_meshes(&h);
    assert!(m.iter().all(|(_, _, c)| *c == tint.disabled));
    // the duo look: the bodies (the active master) in the highlight, see-through, under its own
    // master in the ink
    let h = harness(1.0, scene("extrude", rect, Look::Duo, State::Normal, tint));
    let m = icon_meshes(&h);
    assert_eq!(m.len(), 2);
    let name = |i: usize| {
        h.ctx
            .tex_manager()
            .read()
            .meta(m[i].0)
            .unwrap()
            .name
            .clone()
    };
    assert!(name(0).contains("Active"), "{}", name(0));
    assert_eq!(
        m[0].2,
        tint.highlight.gamma_multiply(sf_gui::icon_tex::DUO_FILL)
    );
    assert!(name(1).contains("Duo"), "{}", name(1));
    assert_eq!(m[1].2, tint.ink);
    // disabled: one layer, no fill
    let h = harness(
        1.0,
        scene("extrude", rect, Look::Duo, State::Disabled, tint),
    );
    let m = icon_meshes(&h);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].2, tint.disabled);
}

#[test]
fn a_name_without_a_house_icon_is_left_to_the_old_drawing_and_an_alias_is_painted() {
    let rect = Rect::from_min_size(pos2(4.0, 4.0), vec2(24.0, 24.0));
    let tint = Tint::fallback(true);
    let h = harness(1.0, scene("box", rect, Look::Mono, State::Normal, tint));
    assert!(!h.state().painted);
    assert!(icon_meshes(&h).is_empty());
    let h = harness(
        1.0,
        scene("c3d_mate", rect, Look::Mono, State::Normal, tint),
    );
    assert!(h.state().painted);
    assert_eq!(icon_meshes(&h).len(), 1);
}

#[test]
fn every_icon_the_ribbon_asks_for_has_a_house_icon_or_an_old_drawing() {
    let mut names: Vec<&str> = Vec::new();
    for assembly in [false, true] {
        for tab in sf_gui::ribbon::tabs_for(assembly) {
            for g in sf_gui::ribbon::groups(tab) {
                names.extend(g.items.iter().map(|i| i.icon));
            }
        }
    }
    let missing: Vec<&&str> = names
        .iter()
        .filter(|n| house::source(n).is_none())
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    let house_count = names
        .iter()
        .filter(|n| matches!(house::source(n), Some(house::Source::House(_))))
        .count();
    println!(
        "{} ribbon icons, {house_count} with a house icon",
        names.len()
    );
    assert!(house_count > 20, "{house_count}");
}

#[test]
fn the_fallback_tints_keep_3_to_1_on_the_panels_for_the_ink_and_the_secondary_parts() {
    // the secondary parts are the ink at the theme's strength over the panel
    fn lum(c: [f64; 3]) -> f64 {
        let f = |v: f64| {
            let v = v / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    }
    fn ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
    for (dark, ground) in [(true, [0x1b, 0x1b, 0x1b]), (false, [0xf8, 0xf8, 0xf8])] {
        let t = Tint::fallback(dark);
        let g = ground.map(f64::from);
        let ink = [t.ink.r(), t.ink.g(), t.ink.b()].map(f64::from);
        let mix = |s: f32| {
            let s = f64::from(s);
            [0, 1, 2].map(|i| ink[i] * s + g[i] * (1.0 - s))
        };
        assert!(ratio(ink, g) >= 3.0, "dark {dark}: ink");
        let secondary = ratio(mix(t.strength.secondary), g);
        assert!(secondary >= 3.0, "dark {dark}: secondary {secondary:.2}");
    }
}
