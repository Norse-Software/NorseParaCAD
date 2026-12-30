#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The call sites on the house icon set (`sf_gui::icons::Icons::paint`): a name with a house icon
//! is painted from it, tinted with the theme's tokens of the look and mode in front; a name
//! without one keeps its old drawing. On whole pixels at 100, 125, 150 and 200 %, 3:1 for the ink
//! in every look (`Look::ALL`: Frost, Navy and Rose), dark and light, and every icon of the
//! ribbon painted by one or the other.
mod crisp_common;

use crisp_common::CpuRenderer;
use eframe::egui::{Color32, Rect, Shape, TextureId, pos2, vec2};
use egui_kittest::Harness;
use sf_gui::icons::{Drawn, Icons, Place, State, look_for, state_of, tint};
use sf_gui::theme::{self, Look, Mode, Tokens};
use sf_icons::house::{self, Strength, Style};

const LOOKS: [(Look, Mode); 6] = [
    (Look::Frost, Mode::Dark),
    (Look::Frost, Mode::Light),
    (Look::Navy, Mode::Dark),
    (Look::Navy, Mode::Light),
    (Look::Rose, Mode::Dark),
    (Look::Rose, Mode::Light),
];

/// Whether a look paints its small icons as the duotone (bodies in the accent under the ink).
fn duo(look: Look) -> bool {
    match look {
        Look::Frost => false,
        Look::Navy | Look::Rose => true,
    }
}

#[test]
fn every_look_is_in_the_list_in_both_modes() {
    for look in Look::ALL {
        for mode in [Mode::Dark, Mode::Light] {
            assert!(LOOKS.contains(&(look, mode)), "{look:?} {mode:?}");
        }
    }
}

struct Scene {
    icons: Icons,
    tokens: Tokens,
    calls: Vec<(&'static str, Rect, Place, State)>,
    drawn: Vec<Drawn>,
}

fn scene(tokens: Tokens, calls: Vec<(&'static str, Rect, Place, State)>) -> Scene {
    Scene {
        icons: Icons::default(),
        tokens,
        calls,
        drawn: Vec::new(),
    }
}

fn harness(ppp: f32, s: Scene) -> Harness<'static, Scene> {
    let mut h = Harness::builder()
        .with_size(vec2(120.0, 80.0))
        .with_pixels_per_point(ppp)
        .renderer(CpuRenderer::default())
        .build_ui_state(
            |ui, s: &mut Scene| {
                theme::install(ui.ctx(), &s.tokens, false);
                ui.painter()
                    .rect_filled(ui.max_rect().expand(20.0), 0.0, s.tokens.surface);
                s.drawn.clear();
                for (name, rect, place, state) in s.calls.clone() {
                    let d = s.icons.paint(ui, name, rect, place, state);
                    s.drawn.push(d);
                }
            },
            s,
        );
    h.run_steps(3);
    h
}

/// The textured meshes of the last frame: (texture, rectangle, colour of the corners).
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

fn tex_name(h: &Harness<'static, Scene>, id: TextureId) -> String {
    h.ctx.tex_manager().read().meta(id).unwrap().name.clone()
}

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

fn rgb(c: Color32) -> [f64; 3] {
    [c.r(), c.g(), c.b()].map(f64::from)
}

fn ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn a_house_icon_from_every_place_is_on_whole_pixels_and_drawn_texel_for_pixel() {
    // the sizes of the call sites, at a corner on a fraction of a pixel
    let places = [
        (Place::Large, 26.0),
        (Place::Small, 17.0),
        (Place::Quick, 16.0),
        (Place::Tab, 17.0),
        (Place::Tree, 16.0),
        (Place::Tool, 22.0),
        (Place::Home, 26.0),
    ];
    for (look, mode) in LOOKS {
        let t = Tokens::of(look, mode);
        for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
            for (place, side) in places {
                let rect = Rect::from_min_size(pos2(10.3, 7.6), vec2(side, side));
                let mut h = harness(ppp, scene(t, vec![("extrude", rect, place, State::Normal)]));
                assert_eq!(h.state().drawn, vec![Drawn::House]);
                let meshes = icon_meshes(&h);
                assert!(!meshes.is_empty(), "{place:?} at {ppp}");
                // the ink layer (the duotone has its see-through fill in the accent under it)
                let (tex, r, colour) = *meshes.iter().find(|m| m.2 == t.text).unwrap_or(&meshes[0]);
                let whole = |v: f32| (v * ppp - (v * ppp).round()).abs() < 1e-3;
                assert!(
                    whole(r.min.x) && whole(r.min.y) && whole(r.width()) && whole(r.height()),
                    "{place:?}: {r:?} at {ppp}"
                );
                let px = (side * ppp).round() as u32;
                let size = h.ctx.tex_manager().read().meta(tex).unwrap().size;
                assert_eq!(size, [px as usize, px as usize], "{place:?} at {ppp}");
                assert_eq!(colour, t.text, "{place:?}: the ink is the text token");
                // the first layer on the screen is its mask over the ground, pixel for pixel
                // (only checked where the second, accented layer cannot be)
                if meshes.len() > 1 {
                    // (Frost's accent mark is a second layer too; only the duotone is checked here)
                    if look_for(&t, place) == sf_gui::icon_tex::Look::Duo {
                        duo_layers_match_their_masks(
                            &mut h, &t, &meshes, place, ppp, px, look, mode,
                        );
                    }
                    continue;
                }
                let style = match look_for(&t, place) {
                    sf_gui::icon_tex::Look::Duo => Style::Duo,
                    _ => Style::Mono,
                };
                let strength = if t.dark() {
                    Strength::DARK
                } else {
                    Strength::LIGHT
                };
                let mask = house::mask("extrude", style, px, strength).unwrap();
                let img = h.render().unwrap();
                let (x0, y0) = (
                    (r.min.x * ppp).round() as u32,
                    (r.min.y * ppp).round() as u32,
                );
                let g = rgb(t.surface);
                let ink = rgb(t.text);
                let mut worst = 0.0_f64;
                for y in 0..px {
                    for x in 0..px {
                        let a = f64::from(mask.rgba[((y * px + x) * 4 + 3) as usize]) / 255.0;
                        let got = img.get_pixel(x0 + x, y0 + y).0;
                        for i in 0..3 {
                            let want = ink[i] * a + g[i] * (1.0 - a);
                            worst = worst.max((f64::from(got[i]) - want).abs());
                        }
                    }
                }
                assert!(
                    worst <= 2.0,
                    "{look:?} {mode:?} {place:?} at {ppp}: a pixel {worst} levels off the mask"
                );
            }
        }
    }
}

#[test]
fn an_old_drawing_is_on_whole_pixels_too() {
    let t = Tokens::of(Look::Frost, Mode::Dark);
    for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
        let rect = Rect::from_min_size(pos2(10.3, 7.6), vec2(26.0, 26.0));
        let h = harness(
            ppp,
            scene(t, vec![("box", rect, Place::Large, State::Normal)]),
        );
        assert_eq!(h.state().drawn, vec![Drawn::Old]);
        let m = icon_meshes(&h);
        assert_eq!(m.len(), 1);
        let r = m[0].1;
        let whole = |v: f32| (v * ppp - (v * ppp).round()).abs() < 1e-3;
        assert!(
            whole(r.min.x) && whole(r.min.y) && whole(r.width()) && whole(r.height()),
            "{r:?} at {ppp}"
        );
        assert!(tex_name(&h, m[0].0).starts_with("icon-box-"));
    }
    // a disabled old drawing is its dimmed picture, a picture of its own
    let rect = Rect::from_min_size(pos2(4.0, 4.0), vec2(26.0, 26.0));
    let h = harness(
        1.0,
        scene(
            t,
            vec![
                ("box", rect, Place::Large, State::Normal),
                ("box", rect, Place::Large, State::Disabled),
            ],
        ),
    );
    let m = icon_meshes(&h);
    assert_eq!(m.len(), 2);
    assert_ne!(m[0].0, m[1].0, "the disabled drawing is the same picture");
}

#[test]
fn the_tint_and_the_look_come_from_the_tokens_in_every_look_and_mode() {
    let rect = Rect::from_min_size(pos2(4.0, 4.0), vec2(26.0, 26.0));
    for (look, mode) in LOOKS {
        let t = Tokens::of(look, mode);
        let state_colour = |state: State, place: Place| {
            let h = harness(1.0, scene(t, vec![("hole", rect, place, state)]));
            let m = icon_meshes(&h);
            // the ink is the top layer (the duotone's fill is under it)
            let ink = *m.last().unwrap();
            (ink.2, tex_name(&h, ink.0), m.len())
        };
        let (normal, normal_name, _) = state_colour(State::Normal, Place::Small);
        assert_eq!(normal, t.text, "{look:?} {mode:?}");
        assert_eq!(
            state_colour(State::Hovered, Place::Small).0,
            t.text_strong,
            "{look:?} {mode:?}"
        );
        assert_eq!(
            state_colour(State::Disabled, Place::Small).0,
            t.text_disabled,
            "{look:?} {mode:?}"
        );
        let (active, active_name, _) = state_colour(State::Active, Place::Small);
        assert_eq!(active, t.text);
        assert!(active_name.contains("Active"), "{active_name}");
        // Frost draws outlines, Navy the duotone, off the large buttons: in Navy the bodies are
        // filled in the accent, see-through, under the ink (run 4: the 22 % fill in the ink alone
        // could not be told from Frost's outlines at 16 or 17 points), at rest and under the
        // pointer; a disabled icon has no fill
        // (Rose as Navy: in the outlines alone it would be pink only in the marks)
        if duo(look) {
            assert!(normal_name.contains("Duo"), "{look:?}: {normal_name}");
        } else {
            assert!(normal_name.contains("Mono"), "{look:?}: {normal_name}");
        }
        for state in [State::Normal, State::Hovered, State::Disabled] {
            let h = harness(1.0, scene(t, vec![("hole", rect, Place::Small, state)]));
            let m = icon_meshes(&h);
            let filled = duo(look) && state != State::Disabled;
            assert_eq!(
                m.len(),
                if filled { 2 } else { 1 },
                "{look:?} {mode:?} {state:?}"
            );
            if filled {
                assert_eq!(
                    m[0].2,
                    t.accent.gamma_multiply(sf_gui::icon_tex::DUO_FILL),
                    "{look:?} {mode:?} {state:?}: the fill"
                );
                assert!(
                    tex_name(&h, m[0].0).contains("Active"),
                    "the bodies' shapes"
                );
            }
        }
        // the large buttons and the start screen: the subject of the command in the accent
        for place in [Place::Large, Place::Home] {
            let h = harness(1.0, scene(t, vec![("extrude", rect, place, State::Normal)]));
            let m = icon_meshes(&h);
            assert_eq!(m.len(), 2, "{look:?} {mode:?} {place:?}: ink and accent");
            assert_eq!(m[0].2, t.text);
            assert_eq!(m[1].2, t.accent);
        }
        assert_eq!(tint(&t).highlight, t.accent);
    }
}

#[test]
fn the_ink_keeps_3_to_1_on_every_ground_an_icon_sits_on_in_every_look() {
    let mut low = Vec::new();
    for (look, mode) in LOOKS {
        let t = Tokens::of(look, mode);
        let tn = tint(&t);
        let grounds = [
            ("surface", t.surface),
            ("raised", t.raised),
            ("base", t.base),
            ("well", t.well),
            ("hover", t.hover),
            ("selected", t.selected),
            ("accent_soft", t.accent_soft),
        ];
        for (gname, g) in grounds {
            let g = rgb(g);
            let ink = rgb(tn.ink);
            let mix = |s: f32| {
                let s = f64::from(s);
                [0, 1, 2].map(|i| ink[i] * s + g[i] * (1.0 - s))
            };
            let checks = [
                ("ink", ratio(ink, g)),
                ("hovered", ratio(rgb(tn.hovered), g)),
                ("secondary", ratio(mix(tn.strength.secondary), g)),
            ];
            for (what, r) in checks {
                if r < 3.0 {
                    low.push(format!("{look:?} {mode:?} {what} on {gname}: {r:.2}"));
                }
            }
        }
        // the duotone: the ink over the bodies' fill (the accent, see-through, on the ground)
        if duo(look) {
            for (gname, g) in [("surface", t.surface), ("raised", t.raised)] {
                let a = f64::from(sf_gui::icon_tex::DUO_FILL);
                let (acc, g) = (rgb(tn.highlight), rgb(g));
                let fill = [0, 1, 2].map(|i| acc[i] * a + g[i] * (1.0 - a));
                let r = ratio(rgb(tn.ink), fill);
                if r < 3.0 {
                    low.push(format!(
                        "{look:?} {mode:?} ink on the duo fill on {gname}: {r:.2}"
                    ));
                }
            }
        }
        // the accented parts are drawn where the large buttons and the tiles are
        for (gname, g) in [
            ("surface", t.surface),
            ("raised", t.raised),
            ("well", t.well),
        ] {
            let r = ratio(rgb(tn.highlight), rgb(g));
            if r < 3.0 {
                low.push(format!("{look:?} {mode:?} accent on {gname}: {r:.2}"));
            }
        }
    }
    assert!(low.is_empty(), "too little contrast:\n{}", low.join("\n"));
}

#[test]
fn every_icon_of_the_ribbon_is_painted_from_the_house_set_or_its_old_drawing() {
    let mut names: Vec<&'static str> = Vec::new();
    for assembly in [false, true] {
        for tab in sf_gui::ribbon::tabs_for(assembly) {
            for g in sf_gui::ribbon::groups(tab) {
                names.extend(g.items.iter().map(|i| i.icon));
            }
        }
    }
    names.extend(["new", "open", "save", "undo", "redo", "fit", "iso", "home"]);
    names.sort_unstable();
    names.dedup();
    let t = Tokens::of(Look::Frost, Mode::Light);
    let calls: Vec<_> = names
        .iter()
        .enumerate()
        .flat_map(|(i, n)| {
            let x = (i % 4) as f32 * 28.0;
            let y = ((i / 4) % 2) as f32 * 28.0;
            [
                (
                    *n,
                    Rect::from_min_size(pos2(x, y), vec2(26.0, 26.0)),
                    Place::Large,
                    State::Normal,
                ),
                (
                    *n,
                    Rect::from_min_size(pos2(x, y), vec2(17.0, 17.0)),
                    Place::Small,
                    State::Disabled,
                ),
            ]
        })
        .collect();
    let h = harness(1.0, scene(t, calls));
    let drawn = &h.state().drawn;
    assert_eq!(drawn.len(), names.len() * 2);
    let mut house_count = 0;
    for (i, n) in names.iter().enumerate() {
        let want = if house::house_id(n).is_some() {
            house_count += 1;
            Drawn::House
        } else {
            assert!(
                sf_icons::set().get(n).is_some(),
                "{n}: neither a house icon nor an old drawing"
            );
            Drawn::Old
        };
        assert_eq!(drawn[2 * i], want, "{n} large");
        assert_eq!(drawn[2 * i + 1], want, "{n} small");
    }
    // every call painted at least one picture
    assert!(icon_meshes(&h).len() >= names.len() * 2);
    assert!(house_count > 20, "{house_count} of {}", names.len());
}

#[test]
fn the_state_of_a_control_is_disabled_first_then_active_then_hovered() {
    assert_eq!(state_of(false, true, true), State::Disabled);
    assert_eq!(state_of(true, true, true), State::Active);
    assert_eq!(state_of(true, true, false), State::Active);
    assert_eq!(state_of(true, false, true), State::Hovered);
    assert_eq!(state_of(true, false, false), State::Normal);
}

#[test]
fn the_window_paints_its_ribbon_and_tree_from_the_house_set_on_whole_pixels() {
    use sf_gui::app::App;
    use sf_gui::docs::{Doc, Kind};
    use sf_gui::shell::Shell;
    for ppp in [1.0_f32, 1.25, 1.5, 2.0] {
        let shell = Shell::new(vec![Doc::new("Doc1.sforge", Kind::Part, vec![], vec![])]);
        let mut h = Harness::builder()
            .with_size(vec2(1600.0, 900.0))
            .with_pixels_per_point(ppp)
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
        h.run_steps(4);
        let mut house = 0;
        let mut old = 0;
        let whole = |v: f32| (v * ppp - (v * ppp).round()).abs() < 1e-3;
        fn walk(s: &Shape, out: &mut Vec<(TextureId, Rect, Color32)>) {
            match s {
                Shape::Mesh(m) if m.texture_id != TextureId::Managed(0) => {
                    out.push((m.texture_id, m.calc_bounds(), m.vertices[0].color));
                }
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut meshes = Vec::new();
        for cs in &h.output().shapes {
            walk(&cs.shape, &mut meshes);
        }
        let tm = h.ctx.tex_manager();
        let tm = tm.read();
        let t = theme::tokens(&h.ctx);
        let mut tints = std::collections::HashSet::new();
        for (id, r, colour) in meshes {
            let Some(meta) = tm.meta(id) else { continue };
            let is_house = meta.name.starts_with("house-");
            if !is_house && !meta.name.starts_with("icon-") {
                continue;
            }
            if is_house {
                tints.insert(colour);
                house += 1;
            } else {
                old += 1;
            }
            assert!(
                whole(r.min.x) && whole(r.min.y) && whole(r.width()) && whole(r.height()),
                "{} at {r:?} at {ppp}",
                meta.name
            );
            let px = (r.width() * ppp).round() as usize;
            assert_eq!(meta.size, [px, px], "{} at {ppp}", meta.name);
        }
        assert!(house > 10, "{house} house icons at {ppp}");
        // the buttons that can act and the ones that cannot (nothing is selected yet) are told
        // apart by the tokens' ink, through the call sites' states
        assert!(tints.contains(&t.text), "no icon in the ink at {ppp}");
        assert!(
            tints.contains(&t.text_disabled),
            "no icon in the disabled ink at {ppp}: {tints:?}"
        );
        println!("at {ppp}: {house} house icons, {old} old drawings");
    }
}

#[test]
fn the_ribbon_buttons_pass_their_state_to_the_icon() {
    use sf_gui::ribbon::{self, Item, Look as ButtonLook};
    // (kind, enabled, selected) -> the ink and whether the active master is drawn
    let item = || Item {
        label: "Extrude",
        icon: "extrude",
        large: true,
        key: "Extrude",
    };
    let t = Tokens::of(Look::Frost, Mode::Dark);
    for kind in 0..3 {
        for (enabled, selected) in [(true, false), (false, false), (true, true)] {
            if kind == 2 && selected {
                continue; // the quick-access bar has no pressed-in state
            }
            let mut h = Harness::builder()
                .with_size(vec2(200.0, 100.0))
                .build_ui_state(
                    move |ui, icons: &mut Icons| {
                        theme::install(ui.ctx(), &t, false);
                        let look = ButtonLook {
                            enabled,
                            selected,
                            why_not: None,
                        };
                        match kind {
                            0 => drop(ribbon::large_button(ui, icons, &item(), &look)),
                            1 => drop(ribbon::small_button(ui, icons, &item(), 120.0, &look)),
                            _ => drop(ribbon::icon_button(
                                ui, icons, "extrude", "Extrude", enabled,
                            )),
                        }
                    },
                    Icons::default(),
                );
            h.run_steps(3);
            let mut meshes = Vec::new();
            fn walk(s: &Shape, out: &mut Vec<(TextureId, Color32)>) {
                match s {
                    Shape::Mesh(m) if m.texture_id != TextureId::Managed(0) => {
                        out.push((m.texture_id, m.vertices[0].color));
                    }
                    Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            for cs in &h.output().shapes {
                walk(&cs.shape, &mut meshes);
            }
            let tm = h.ctx.tex_manager();
            let tm = tm.read();
            let icons: Vec<_> = meshes
                .iter()
                .filter(|(id, _)| tm.meta(*id).is_some_and(|m| m.name.starts_with("house-")))
                .collect();
            assert!(!icons.is_empty(), "kind {kind}: no house icon");
            let (id, colour) = *icons[0];
            let want = if enabled { t.text } else { t.text_disabled };
            assert_eq!(
                colour, want,
                "kind {kind}, enabled {enabled}, selected {selected}"
            );
            let name = &tm.meta(id).unwrap().name;
            assert_eq!(
                name.contains("Active"),
                selected,
                "kind {kind}, selected {selected}: {name}"
            );
        }
    }
}

/// A two-layer (Navy duotone) icon: the see-through fill (the bodies, in the accent at
/// `DUO_FILL`) under the ink. Checks the layers on the screen, pixel for pixel, against the masks
/// of the icon set (the ink is the Duo mask, the fill the Active master's), and that the fill
/// keeps inside the ink's outline: every pixel of fill is within one pixel of the ink's extent.
#[allow(clippy::too_many_arguments)]
fn duo_layers_match_their_masks(
    h: &mut Harness<'static, Scene>,
    t: &Tokens,
    meshes: &[(TextureId, Rect, Color32)],
    place: Place,
    ppp: f32,
    px: u32,
    look: Look,
    mode: Mode,
) {
    assert_eq!(meshes.len(), 2, "{look:?} {mode:?} {place:?} at {ppp}");
    let strength = if t.dark() {
        Strength::DARK
    } else {
        Strength::LIGHT
    };
    let ink_mask = house::mask("extrude", Style::Duo, px, strength).unwrap();
    let fill_mask = house::mask("extrude", Style::Active, px, strength).unwrap();
    let at = |m: &house::Mask, x: u32, y: u32| -> f64 {
        f64::from(m.rgba[((y * px + x) * 4 + 3) as usize]) / 255.0
    };
    // the fill keeps inside the extent of the ink (rows and columns with ink, one pixel over)
    let mut ink_box = (u32::MAX, u32::MAX, 0_u32, 0_u32);
    let mut fill_box = ink_box;
    for y in 0..px {
        for x in 0..px {
            if at(&ink_mask, x, y) > 0.15 {
                ink_box = (
                    ink_box.0.min(x),
                    ink_box.1.min(y),
                    ink_box.2.max(x),
                    ink_box.3.max(y),
                );
            }
            if at(&fill_mask, x, y) > 0.15 {
                fill_box = (
                    fill_box.0.min(x),
                    fill_box.1.min(y),
                    fill_box.2.max(x),
                    fill_box.3.max(y),
                );
            }
        }
    }
    assert!(ink_box.2 > ink_box.0, "the ink layer has ink");
    assert!(
        fill_box.2 == 0
            || (fill_box.0 + 1 >= ink_box.0
                && fill_box.1 + 1 >= ink_box.1
                && fill_box.2 <= ink_box.2 + 1
                && fill_box.3 <= ink_box.3 + 1),
        "{look:?} {mode:?} {place:?} at {ppp}: fill {fill_box:?} outside ink {ink_box:?}"
    );
    // the ink is the first-class layer: the text token on the top mesh, the fill under it
    let (_, r, ink_colour) = meshes[1];
    assert_eq!(ink_colour, t.text, "{place:?}: the top layer is the ink");
    assert_eq!(meshes[0].1, r, "the two layers lie on the same pixels");
    let img = h.render().unwrap();
    let (x0, y0) = (
        (r.min.x * ppp).round() as u32,
        (r.min.y * ppp).round() as u32,
    );
    let g = rgb(t.surface);
    let ink = rgb(t.text);
    let hl = rgb(t.accent);
    let k = f64::from(t.accent.a()) / 255.0 * f64::from(sf_gui::icon_tex::DUO_FILL);
    let mut worst = 0.0_f64;
    for y in 0..px {
        for x in 0..px {
            let af = at(&fill_mask, x, y) * k;
            let ai = at(&ink_mask, x, y);
            let got = img.get_pixel(x0 + x, y0 + y).0;
            for i in 0..3 {
                let under = hl[i] * af + g[i] * (1.0 - af);
                let want = ink[i] * ai + under * (1.0 - ai);
                worst = worst.max((f64::from(got[i]) - want).abs());
            }
        }
    }
    assert!(
        worst <= 3.0,
        "{look:?} {mode:?} {place:?} at {ppp}: a pixel {worst} levels off the two masks"
    );
}
