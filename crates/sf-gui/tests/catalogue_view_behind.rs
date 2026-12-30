#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The 3D view behind the parts catalogue (1280 x 720): the catalogue window is opened with a
//! real click over a view that shows a part, and the picture egui paints under it (the view's
//! texture as it stands, read back from the software Vulkan device, not drawn again for the
//! test) still shows the part, in every frame while the window stands, and the view's image is
//! still painted where the view is. One test in this file: two software devices in one process
//! can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let v = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

/// The ground of the view, row by row, as an empty part shows it (the ground can be a gradient
/// from top to bottom): the middle colour of each row of the shown picture.
fn ground_of(h: &Harness<'static, App>) -> Vec<[u8; 3]> {
    let s = &h.state().shell;
    let (w, hh, px) = s
        .view_shown_rgba(s.active)
        .expect("the view is on the card");
    (0..hh)
        .map(|y| {
            let mut row: Vec<[u8; 3]> = (0..w)
                .map(|x| {
                    let k = ((y * w + x) * 4) as usize;
                    [px[k], px[k + 1], px[k + 2]]
                })
                .collect();
            row.sort_unstable();
            row[row.len() / 2]
        })
        .collect()
}

/// A pixel of row `y` of a picture `hh` high is not the ground.
fn not_ground(ground: &[[u8; 3]], y: u32, hh: u32, p: &[u8]) -> bool {
    let g = ground[(y as usize * ground.len() / hh as usize).min(ground.len() - 1)];
    (0..3)
        .map(|c| (i32::from(p[c]) - i32::from(g[c])).abs())
        .max()
        .unwrap()
        > 6
}

/// The share of the pixels of the shown picture that are not the view's ground.
fn model_share(h: &Harness<'static, App>, ground: &[[u8; 3]]) -> f64 {
    let s = &h.state().shell;
    let (w, hh, px) = s
        .view_shown_rgba(s.active)
        .expect("the view is on the card");
    let mut n = 0usize;
    for k in 0..(w * hh) as usize {
        if not_ground(ground, k as u32 / w, hh, &px[k * 4..k * 4 + 3]) {
            n += 1;
        }
    }
    n as f64 / f64::from(w * hh)
}

/// The view's image is painted this frame, over the view's rectangle.
fn painted(h: &Harness<'static, App>) -> bool {
    let s = &h.state().shell;
    let id = s.views[&s.active].texture_id();
    let rect = s.viewport_rects[&s.active];
    fn find(shape: &egui::Shape, id: egui::TextureId, rect: egui::Rect) -> bool {
        match shape {
            egui::Shape::Vec(v) => v.iter().any(|s| find(s, id, rect)),
            egui::Shape::Mesh(m) => {
                m.texture_id == id && m.calc_bounds().contains_rect(rect.shrink(1.0))
            }
            egui::Shape::Rect(r) => {
                r.fill_texture_id() == id && r.rect.contains_rect(rect.shrink(1.0))
            }
            _ => false,
        }
    }
    h.output().shapes.iter().any(|c| find(&c.shape, id, rect))
}

#[test]
fn the_view_behind_the_catalogue_window_still_shows_the_part() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    // 1280 x 720 points at 100 %, and on a 1920 x 1080 screen at 150 % (the same points)
    for ppp in [1.0, 1.5] {
        behind(render.clone(), ppp);
    }
}

fn behind(render: eframe::egui_wgpu::RenderState, ppp: f32) {
    let project =
        std::env::temp_dir().join(format!("sf-catalogue-behind-{}-{ppp}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .with_pixels_per_point(ppp)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    // the ground, from the empty part's view
    let ground = ground_of(&h);
    // a housing: a box with a pocket
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 120, "b": 80, "c": 40, "operation": "new", "body_name": "Housing"}),
    );
    settle(&mut h, "the housing", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(10);
    let before = model_share(&h, &ground);
    assert!(before > 0.05, "the housing is drawn before: {before}");

    // the catalogue, opened from the ribbon with a click
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Catalogue")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the Catalogue button")
        .click();
    // every frame while the window opens, fills its list and stands
    for step in 0..60 {
        h.step();
        // a picture that is wanted (the document is marked to be drawn again) is drawn in a
        // frame that comes: the real window paints only when asked
        let s = &h.state().shell;
        assert!(
            !s.docs[s.active].dirty || h.ctx.has_requested_repaint(),
            "{ppp}: step {step}: the view is to be drawn again and no frame is asked for"
        );
        if step % 6 == 5 {
            assert!(
                h.state().shell.catalogue.as_ref().is_some_and(|c| c.open),
                "the catalogue is open"
            );
            let now = model_share(&h, &ground);
            assert!(
                now > before * 0.8,
                "{ppp}: step {step}: the view behind the catalogue is empty ({now:.3} of the pixels are the part, {before:.3} before)"
            );
            assert!(
                painted(&h),
                "{ppp}: step {step}: the view's image is not painted"
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(&mut h, "the list", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && c.in_flight == 0)
    });
    h.run_steps(5);
    let now = model_share(&h, &ground);
    assert!(
        now > before * 0.8,
        "with the list in: the view is empty ({now:.3}, {before:.3} before)"
    );
    assert!(painted(&h), "the view's image is not painted");
}
