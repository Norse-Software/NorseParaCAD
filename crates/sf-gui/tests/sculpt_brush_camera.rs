#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Real-window run 8, Classic layout: after Create Sculpt, a click on a brush in the ribbon
//! framed the camera again (the brush bar came over the view and made it smaller, and a camera
//! the program framed follows the view's size), so the first drag, aimed where the skin had been,
//! missed it ("Draw: that is not on the sculpt"). The skin also changed colour under the pointer
//! (one face, all of it in the hover colour) and looked like another body. Drawn on the software
//! Vulkan device, so that the program's own framing runs. One test in this file: two software
//! devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::Layout;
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
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn strokes(h: &Harness<'static, App>) -> u64 {
    call(h, "sculpt.list", json!({}))["result"]["sculpts"][0]["layers"][0]["strokes"]
        .as_u64()
        .unwrap_or(0)
}

fn quiet(h: &mut Harness<'static, App>) {
    for _ in 0..2 {
        h.run_steps(4);
        settle(h, "the sculpt commands", |a| {
            !a.shell.sculpt.stroking && a.shell.sculpt.idle()
        });
    }
    h.run_steps(6);
}

/// A real click on the ribbon tab and then on a button of it (the one nearest the top).
fn ribbon(h: &mut Harness<'static, App>, tab: &str, label: &str) {
    if let Some(t) = h
        .get_all_by_label(tab)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
    {
        t.click();
    }
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(5);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

/// The colour drawn at `p` (points) in the 3D view.
fn colour_at(h: &mut Harness<'static, App>, p: egui::Pos2) -> [u8; 3] {
    let rect = h.state().shell.viewport_rects[&0];
    let ppp = h.ctx.pixels_per_point();
    let (w, _, px) = h.state_mut().shell.view_rgba(0).expect("the view");
    let x = ((p.x - rect.min.x) * ppp) as u32;
    let y = ((p.y - rect.min.y) * ppp) as u32;
    let k = ((y * w + x) * 4) as usize;
    [px[k], px[k + 1], px[k + 2]]
}

fn drag_through(h: &mut Harness<'static, App>, path: &[egui::Pos2]) {
    h.hover_at(path[0]);
    h.step();
    h.drag_at(path[0]);
    h.step();
    h.run_steps(2);
    for p in &path[1..path.len() - 1] {
        h.hover_at(*p);
        h.run_steps(2);
    }
    let last = *path.last().unwrap();
    h.hover_at(last);
    h.step();
    h.drop_at(last);
    h.run_steps(3);
}

#[test]
fn picking_a_brush_in_the_classic_layout_keeps_the_camera_and_the_first_drag_sculpts() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project =
        std::env::temp_dir().join(format!("sf-sculpt-brush-camera-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Plate.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.layout = Layout::Classic;
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        true,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| {
        a.shell.docs[0].id.is_some() && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(5);

    // Create Sculpt with the window; nobody moves the camera in this test
    ribbon(&mut h, "Sculpt", "Create Sculpt");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Create")
        .click();
    h.run_steps(3);
    settle(&mut h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
            && a.shell.sculpt.layer.is_some()
            && !a.shell.docs[0].sculpts.is_empty()
    });
    quiet(&mut h);
    // the skin is what is shown, in place of the frame body (a box of 6 faces) it hangs on
    let skins = {
        let doc = &h.state().shell.docs[0];
        sf_gui::sculptview::skin_ids(&doc.bodies, &doc.sculpts)
    };
    assert_eq!(skins.len(), 1, "one skin is drawn");
    {
        let doc = &h.state().shell.docs[0];
        let b = doc.bodies.iter().find(|b| b.id == skins[0]).unwrap();
        assert_eq!(b.faces.len(), 1, "the skin, not the frame body, is drawn");
        assert_eq!(b.revision, doc.sculpts[0].revision);
    }
    let cam0 = h.state().shell.docs[0].camera;
    let rect0 = h.state().shell.viewport_rects[&0];
    let top = [30.0, 20.0, 30.0];
    let c = on_screen(&h, top);

    // with no brush, the pointer over the skin does not light it up: it keeps its own colour
    h.hover_at(c);
    h.run_steps(5);
    assert_eq!(
        h.state().shell.docs[0].hovered,
        None,
        "the skin under the pointer is lit in the Sculpt tab"
    );
    let [r, g, b] = colour_at(&mut h, c);
    assert!(
        r > g && g > b,
        "the skin is not drawn in its own (gold) colour: {:?}",
        [r, g, b]
    );

    // a brush picked in the ribbon: the view keeps its size and the camera stays
    ribbon(&mut h, "Sculpt", "Draw");
    h.run_steps(10);
    assert!(h.state().shell.sculpt.brush.is_some());
    assert_eq!(
        h.state().shell.viewport_rects[&0],
        rect0,
        "the 3D view changed size when the brush was picked"
    );
    assert_eq!(
        h.state().shell.docs[0].camera,
        cam0,
        "the camera moved when the brush was picked"
    );
    assert_eq!(on_screen(&h, top), c, "the skin moved on the screen");

    // the first drag, where the skin was before the brush was picked, sculpts
    let before = (h.state().shell.sculpt.dabs, strokes(&h));
    drag_through(
        &mut h,
        &[c, c + egui::vec2(20.0, 5.0), c + egui::vec2(40.0, 8.0)],
    );
    quiet(&mut h);
    let st = &h.state().shell;
    assert!(
        !st.status.contains("not on the sculpt"),
        "the first drag missed the skin: {}",
        st.status
    );
    assert!(st.sculpt.dabs > before.0, "the first drag laid no touch");
    assert!(strokes(&h) > before.1, "the first drag sent no stroke");
    // the skin that grew with the stroke does not frame the view again under the brush
    h.run_steps(10);
    assert_eq!(
        h.state().shell.docs[0].camera,
        cam0,
        "the camera moved after the stroke"
    );

    // the brush put down again with the mouse: nothing moves either
    ribbon(&mut h, "Sculpt", "Draw");
    h.run_steps(10);
    assert!(h.state().shell.sculpt.brush.is_none());
    assert_eq!(h.state().shell.viewport_rects[&0], rect0);
    assert_eq!(
        h.state().shell.docs[0].camera,
        cam0,
        "the camera moved when the brush was put down"
    );
}
