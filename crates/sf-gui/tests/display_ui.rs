#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Display window (wave 5, agent 5.5), opened and used with the mouse: the menu under the
//! cube's third button, a checkbox for the shadow and the floor, the choice of projection, the
//! middle click that shows the longer tip, and the same settings read back from the session's
//! `view.display` (and set by `view.set_display` and shown in the window). The window stays
//! whole at 1280 x 720 at every interface size.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_nav::overlay::Button;

static N: AtomicUsize = AtomicUsize::new(0);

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

fn part(size: egui::Vec2) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-display-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    h
}

/// Open the window the way a person does: the cube's third button, then the entry.
fn open_window(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(Role::Button, Button::Menu.tip())
        .click();
    h.run_steps(5);
    h.get_by_label("Display...").click();
    h.run_steps(5);
    assert!(h.state().shell.display.open, "the window is open");
}

fn read(h: &Harness<'static, App>) -> Value {
    let v = call(h, "view.display", json!({}));
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

fn wait_for(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&Value) -> bool) {
    let t = Instant::now();
    loop {
        h.run_steps(2);
        if ok(&read(h)) {
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_window_sets_the_floor_shadow_and_projection_and_the_session_says_the_same() {
    let mut h = part(egui::vec2(1400.0, 900.0));
    assert_eq!(read(&h)["shadows"], json!(false));
    open_window(&mut h);
    // the shadow's checkbox, clicked with the mouse
    h.get_by_role_and_label(Role::CheckBox, "Shadow").click();
    h.run_steps(5);
    wait_for(&mut h, "the shadow in the session", |v| {
        v["shadows"] == json!(true)
    });
    h.get_by_role_and_label(Role::CheckBox, "Floor").click();
    h.run_steps(5);
    wait_for(&mut h, "the floor in the session", |v| {
        v["floor"] == json!(true)
    });
    // the projection: the window's Orthographic (the last one drawn) turns the view's camera
    assert!(h.state().shell.docs[0].camera.perspective);
    h.get_all_by_label("Orthographic").last().unwrap().click();
    h.run_steps(5);
    assert!(!h.state().shell.docs[0].camera.perspective);
    assert_eq!(read(&h)["perspective"], json!(false));
    h.get_all_by_label("Perspective").last().unwrap().click();
    h.run_steps(5);
    assert!(h.state().shell.docs[0].camera.perspective);
    assert_eq!(read(&h)["perspective"], json!(true));
    // the agent sets more, and the window shows it: the sky's name is on the choice
    let v = call(
        &h,
        "view.set_display",
        json!({"sky": "dusk", "reflection": 0.5, "fov_deg": 70}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    h.run_steps(5);
    assert_eq!(
        h.state().shell.display.link.get().sky,
        sf_render::display::Sky::Dusk
    );
    assert_eq!(
        h.get_by_role_and_label(Role::ComboBox, "Sky")
            .value()
            .as_deref(),
        Some("Dusk")
    );
    // the window's close button
    h.get_by_role_and_label(Role::Button, "Close").click();
    h.run_steps(3);
    assert!(!h.state().shell.display.open);
    // the settings stay when the window is shut
    assert_eq!(read(&h)["shadows"], json!(true));
}

#[test]
fn a_middle_click_on_a_control_shows_the_longer_tip() {
    let mut h = part(egui::vec2(1400.0, 900.0));
    open_window(&mut h);
    let at = h
        .get_by_role_and_label(Role::CheckBox, "Floor")
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(4);
    let (short, long) = sf_gui::tips::tip("display:Floor").unwrap();
    h.get_by_label(short);
    assert!(
        h.query_by_label(long).is_none(),
        "the long text waits for the wheel"
    );
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(4);
    h.get_by_label(long);
    // the wheel does not tick the box
    assert_eq!(read(&h)["floor"], json!(false));
}

#[test]
fn the_window_stays_whole_at_1280_by_720_at_every_interface_size() {
    let mut h = part(egui::vec2(1280.0, 720.0));
    for scale in [1.0_f32, 1.25, 1.5] {
        h.state_mut().shell.ui_scale = scale;
        h.state_mut().shell.display.open = true;
        h.run_steps(10);
        let win = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new("display_window")))
            .expect("the window");
        let screen = h.ctx.content_rect();
        assert!(
            screen.expand(0.5).contains_rect(win),
            "{scale}: {win:?} reaches out of {screen:?}"
        );
        // its last control, the close button, is inside the window
        let close = h.get_by_role_and_label(Role::Button, "Close").rect();
        assert!(win.expand(0.5).contains_rect(close), "{scale}: {close:?}");
        h.state_mut().shell.display.open = false;
        h.run_steps(3);
    }
}
