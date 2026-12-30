#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The 3D views and the view rectangles are kept per tab. When a tab is closed, the tabs after it
//! move one place to the left in the strip; each must keep its own view (the drawing card, its
//! size and what it last showed) and its own camera, and not be handed those of the tab that was
//! closed. Three parts are opened, each is shown once (so each has a view), the middle one is
//! closed with a real click on its close button, and the third part still has the view it had.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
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
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

#[test]
fn a_closed_tab_does_not_hand_its_view_and_camera_to_the_tab_that_takes_its_place() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    for n in 2..=3 {
        h.state_mut().shell.run_command("New");
        h.run_steps(4);
        h.get_by_role_and_label(Role::Button, "New part").click();
        settle(&mut h, "the next part", |a| {
            a.shell.docs.len() == n && a.shell.docs[n - 1].id.is_some()
        });
        h.run_steps(4);
    }
    // each part is shown once, so that each has a view, and gets a camera of its own
    let mut seen = Vec::new();
    for i in 0..3 {
        h.state_mut().shell.show_document(i);
        h.run_steps(6);
        let id = h.state().shell.docs[i].id.clone().unwrap();
        let tex = h.state().shell.views[&i].texture_id();
        let rect = h.state().shell.viewport_rects[&i];
        seen.push((id, tex, rect));
    }
    assert!(
        seen[0].1 != seen[1].1 && seen[1].1 != seen[2].1,
        "three views"
    );
    let third = seen[2].clone();
    // (set after the views are made: the first drawing of a view frames the part)
    for i in 0..3 {
        // a direction of its own (the distance is framed again when the scene changes)
        let a = 0.5 + 0.4 * i as f64;
        h.state_mut().shell.docs[i].camera.towards = [a.cos(), a.sin(), 0.3];
    }
    // the third tab is in front; close the middle one with a click
    h.state_mut().shell.show_document(2);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Close Part2").click();
    settle(&mut h, "the close", |a| a.shell.docs.len() == 2);
    h.run_steps(6);
    let s = &h.state().shell;
    assert_eq!(s.docs[1].id.as_deref(), Some(third.0.as_str()));
    assert_eq!(
        s.views[&1].texture_id(),
        third.1,
        "the third part is drawn on its own view"
    );
    assert!(
        !s.views.contains_key(&2),
        "nothing left under the old place"
    );
    let slope = |i: usize| {
        let t = s.docs[i].camera.towards;
        t[1] / t[0]
    };
    assert!((slope(1) - 1.3_f64.tan()).abs() < 1e-6, "its own camera");
    assert!((slope(0) - 0.5_f64.tan()).abs() < 1e-6);
    assert_eq!(s.viewport_rects[&1], third.2, "and its own view rectangle");
}
