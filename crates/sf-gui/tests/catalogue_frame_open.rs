#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A part made from the catalogue while the catalogue window stays open over the view (the real
//! window, 1600 x 900: Spur gear, module 3, 24 teeth, Make a part, then the window is closed with
//! its close button) is in the picture with room round it once the window is closed, without Fit.
//! What is checked is the picture egui really paints (the view's texture read back from the
//! software Vulkan device), not one drawn again for the test. One test in this file: two software
//! devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(90), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn listed(h: &mut Harness<'static, App>) {
    settle(h, "the list", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
    });
    h.run_steps(3);
}

fn read_out(h: &mut Harness<'static, App>) {
    settle(h, "the read-out", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.dims_asking.is_none() && !c.dims.is_empty())
    });
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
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

/// The box round what is drawn in the picture egui shows, in pixels, with the picture's size.
fn shown_box(h: &Harness<'static, App>, ground: &[[u8; 3]]) -> (Option<[u32; 4]>, (u32, u32)) {
    let s = &h.state().shell;
    let (w, hh, px) = s
        .view_shown_rgba(s.active)
        .expect("the view is on the card");
    let mut bbox: Option<[u32; 4]> = None;
    for y in 0..hh {
        for x in 0..w {
            let k = ((y * w + x) * 4) as usize;
            if not_ground(ground, y, hh, &px[k..k + 3]) {
                bbox = Some(match bbox {
                    None => [x, y, x, y],
                    Some([a, b, c, e]) => [a.min(x), b.min(y), c.max(x), e.max(y)],
                });
            }
        }
    }
    (bbox, (w, hh))
}

/// The box round what is drawn when the view is drawn again now with the document's camera.
fn drawn_again_box(h: &mut Harness<'static, App>, ground: &[[u8; 3]]) -> Option<[u32; 4]> {
    let a = h.state().shell.active;
    let (w, hh, px) = h.state_mut().shell.view_rgba(a)?;
    let mut bbox: Option<[u32; 4]> = None;
    for y in 0..hh {
        for x in 0..w {
            let k = ((y * w + x) * 4) as usize;
            if not_ground(ground, y, hh, &px[k..k + 3]) {
                bbox = Some(match bbox {
                    None => [x, y, x, y],
                    Some([a, b, c, e]) => [a.min(x), b.min(y), c.max(x), e.max(y)],
                });
            }
        }
    }
    bbox
}

#[test]
fn a_gear_made_while_the_catalogue_stays_open_is_framed_when_the_window_is_closed() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-catalogue-open-{}", std::process::id()));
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
        .with_size(egui::vec2(1600.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    // the ground, from the empty part's view (the gear's tab has a view of the same size)
    let ground = ground_of(&h);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Catalogue")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the Catalogue button")
        .click();
    h.run_steps(3);
    listed(&mut h);
    press(&mut h, "Gears");
    listed(&mut h);
    h.get_by_label("ISO 53 Spur gear").click();
    h.run_steps(3);
    read_out(&mut h);
    type_in(&mut h, "Module", "3");
    type_in(&mut h, "Teeth", "24");
    read_out(&mut h);
    press(&mut h, "Make a part");
    // the part arrives while the window stands over the view
    settle(&mut h, "the gear in front", |a| {
        let s = &a.shell;
        s.docs
            .get(s.active)
            .is_some_and(|d| d.title == "Spur gear m3 z24" && !d.bodies.is_empty() && !s.home)
    });
    h.run_steps(20);
    assert!(
        h.state().shell.catalogue.as_ref().is_some_and(|c| c.open),
        "the catalogue is still open"
    );
    // the catalogue closed with its own close button
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
        .expect("the catalogue window");
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Close window")
        .find(|n| win.contains_rect(n.rect()))
        .expect("the close button of the catalogue")
        .click();
    h.run_steps(10);
    assert!(
        !h.state().shell.catalogue.as_ref().is_some_and(|c| c.open),
        "the catalogue is closed"
    );
    let (bbox, (w, hh)) = shown_box(&h, &ground);
    let [x0, y0, x1, y1] = bbox.expect("something is drawn");
    // all of the gear is in the picture with room round it (a twentieth of the view at each
    // side), and it is not a speck
    let (mx, my) = (w / 20, hh / 20);
    if !(x0 > mx && y0 > my && x1 < w - mx && y1 < hh - my) {
        let a = h.state().shell.active;
        let again = drawn_again_box(&mut h, &ground);
        let s = &h.state().shell;
        let d = &s.docs[a];
        panic!(
            "the gear runs off the view: {bbox:?} in {w} x {hh}; drawn again now: {again:?}; \
             dirty {}, fitted {}, camera {:?}, auto_fit {:?}, bounds {:?}, rect {:?}",
            d.dirty,
            d.fitted,
            d.camera,
            d.auto_fit,
            d.bounds,
            s.viewport_rects.get(&a)
        );
    }
    assert!(
        (x1 - x0) * 2 > w || (y1 - y0) * 2 > hh,
        "the gear is a speck: {bbox:?} in {w} x {hh}"
    );

    // the part grows a little after it was framed (here an agent adds a lug at the gear's rim;
    // a part whose full scene arrives after the first one is the same case), less than the
    // 15 per cent of size that frames a scene again, and to one side: nobody has moved the
    // camera, so the view follows and all of it is in the picture
    let a = h.state().shell.active;
    let doc = h.state().shell.docs[a].id.clone().unwrap();
    let scenes = h.state().shell.docs[a].scene_gen;
    let v = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "feature.add_primitive",
        serde_json::json!({"doc": doc, "kind": "box", "a": 20, "b": 10, "c": 10,
                               "operation": "new", "body_name": "Lug", "origin": [38, -5, 0]}),
    );
    assert_eq!(v["ok"], serde_json::json!(true), "{v}");
    settle(&mut h, "the lug", |a| {
        let d = &a.shell.docs[a.shell.active];
        d.scene_gen > scenes && d.bodies.iter().any(|b| b.name == "Lug")
    });
    h.run_steps(10);
    let (bbox, (w, hh)) = shown_box(&h, &ground);
    let [x0, y0, x1, y1] = bbox.expect("something is drawn");
    assert!(
        x0 > mx && y0 > my && x1 < w - mx && y1 < hh - my,
        "the gear with its lug runs off the view: {bbox:?} in {w} x {hh}"
    );
}
