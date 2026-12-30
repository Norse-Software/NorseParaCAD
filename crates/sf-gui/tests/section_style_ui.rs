#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The section view with more planes and the Visual Style window (wave 5, agent 5.3), used with
//! the mouse: the View tab's Section, Add plane, the quarter cut, hatched caps, a body left whole;
//! the View tab's Visual Style and a style picked from it; the same read back from the session's
//! `view.section` and `view.style`, and set by them and shown in the window. A middle click shows
//! the longer tip; the window stays whole at 1280 x 720 at every interface size.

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
use sf_viewport::{Caps, Combine, VisualStyle};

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
    let project = std::env::temp_dir().join(format!("sf-section-ui-{}-{n}", std::process::id()));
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
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    h
}

fn read(h: &Harness<'static, App>, name: &str) -> Value {
    let v = call(h, name, json!({}));
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

fn wait_for(h: &mut Harness<'static, App>, name: &str, ok: impl Fn(&Value) -> bool) {
    let t = Instant::now();
    loop {
        h.run_steps(2);
        let v = read(h, name);
        if ok(&v) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {name}: {v}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn view_tab(h: &mut Harness<'static, App>) {
    h.get_by_label("View").click();
    h.run_steps(3);
}

#[test]
fn more_planes_a_quarter_cut_and_hatched_caps_with_the_mouse() {
    let mut h = part(egui::vec2(1400.0, 900.0));
    view_tab(&mut h);
    h.get_by_role_and_label(Role::Button, "Section").click();
    h.run_steps(4);
    assert!(h.state().shell.section_open);
    h.get_by_label("Cut the model open").click();
    h.run_steps(4);
    assert!(h.state().shell.docs[0].section.is_some());
    // the caps are filled to begin with
    assert_eq!(h.state().shell.docs[0].cut_more.caps, Caps::Colour);
    h.get_by_role_and_label(Role::Button, "Add plane").click();
    h.run_steps(4);
    assert_eq!(h.state().shell.docs[0].cut_more.extra.len(), 1);
    // the second plane is square to the next axis (y after x), through the middle (y 0 to 30)
    let second = h.state().shell.docs[0].cut_more.extra[0];
    assert_eq!(second.axis, 1);
    assert!((second.position - 15.0).abs() < 1e-6, "{second:?}");
    h.get_by_role_and_label(Role::CheckBox, "Cut only where all planes cut")
        .click();
    h.run_steps(4);
    assert_eq!(h.state().shell.docs[0].cut_more.combine, Combine::All);
    h.get_by_label("Hatched").click();
    h.run_steps(4);
    assert_eq!(h.state().shell.docs[0].cut_more.caps, Caps::Hatch);
    // the session says the same, and the kernel's cap areas: the box is 40 x 30 x 20 from the
    // origin, cut at x 20 and y 15, a quarter taken away; the cap on x is y 15 to 30 by z 0 to 20
    wait_for(&mut h, "view.section", |v| {
        v["section"]["planes"]
            .as_array()
            .is_some_and(|p| p.len() == 2)
            && v["section"]["combine"] == "all"
            && v["section"]["caps"] == "hatch"
    });
    let out = call(
        &h,
        "view.section",
        json!({"planes": [{"axis": "x", "position": 20}, {"axis": "y", "position": 15}],
            "combine": "all", "caps": "hatch"}),
    );
    let b = &out["result"]["bodies"][0];
    assert!(
        (b["caps"][0]["area"].as_f64().unwrap() - 15.0 * 20.0).abs() < 1e-6,
        "{out}"
    );
    assert!((b["kept_volume"].as_f64().unwrap() - (24000.0 - 20.0 * 15.0 * 20.0)).abs() < 1e-3);
    // leave the body whole: select it in the view first
    let id = h.state().shell.docs[0].bodies[0].id;
    h.state_mut().shell.docs[0].selected = Some((id, None));
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Leave the selected one whole")
        .click();
    h.run_steps(4);
    let name = h.state().shell.docs[0].bodies[0].name.clone();
    assert_eq!(h.state().shell.docs[0].cut_more.uncut, vec![name.clone()]);
    wait_for(&mut h, "view.section", |v| {
        v["section"]["uncut"] == json!([name])
    });
    // and Remove takes the second plane away
    h.get_by_role_and_label(Role::Button, "Remove").click();
    h.run_steps(4);
    assert!(h.state().shell.docs[0].cut_more.extra.is_empty());
}

#[test]
fn the_agent_cuts_with_three_planes_and_the_window_shows_them() {
    let mut h = part(egui::vec2(1400.0, 900.0));
    let v = call(
        &h,
        "view.section",
        json!({"planes": [{"axis": "x", "position": 10}, {"axis": "y", "position": 10},
            {"axis": "z", "position": 5, "keep": "above"}], "combine": "all", "caps": "off"}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    settle(&mut h, "the cut in the window", |a| {
        a.shell.docs[0].section.is_some() && a.shell.docs[0].cut_more.extra.len() == 2
    });
    let d = &h.state().shell.docs[0];
    assert!(h.state().shell.section_open, "the Section window opens");
    assert_eq!(d.cut_more.combine, Combine::All);
    assert_eq!(d.cut_more.caps, Caps::Off);
    assert!(!d.cut_more.extra[1].keep_below);
    // the window lists the planes
    h.run_steps(3);
    h.get_by_label("Plane 3");
    let v = call(&h, "view.section", json!({"off": true}));
    assert_eq!(v["ok"], json!(true));
    settle(&mut h, "the cut gone", |a| {
        a.shell.docs[0].section.is_none()
    });
}

#[test]
fn a_style_is_picked_with_the_mouse_and_set_by_the_agent() {
    let mut h = part(egui::vec2(1400.0, 900.0));
    assert_eq!(read(&h, "view.style")["style"], "shaded_edges");
    view_tab(&mut h);
    h.get_by_role_and_label(Role::Button, "Visual Style")
        .click();
    h.run_steps(4);
    assert!(h.state().shell.view_look.open);
    h.get_by_label("Hidden lines removed").click();
    h.run_steps(4);
    assert_eq!(h.state().shell.view_look.style, VisualStyle::HiddenLine);
    wait_for(&mut h, "view.style", |v| v["style"] == "hidden_line");
    // Shaded turns the edges off, as the Show edges switch does
    h.get_by_label("Shaded").click();
    h.run_steps(4);
    assert!(!h.state().shell.show_edges);
    wait_for(&mut h, "view.style", |v| v["style"] == "shaded");
    h.get_by_role_and_label(Role::CheckBox, "Outline").click();
    h.run_steps(4);
    assert!(h.state().shell.view_look.outline);
    // the agent sets x-ray and the window shows it
    let v = call(
        &h,
        "view.style",
        json!({"style": "xray", "xray_opacity": 0.4}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    settle(&mut h, "x-ray in the window", |a| {
        a.shell.view_look.style == VisualStyle::XRay
    });
    assert!((h.state().shell.view_look.xray_opacity - 0.4).abs() < 1e-6);
    // the close cross shuts the window; the style stays
    h.key_press(egui::Key::Escape);
    h.state_mut().shell.view_look.open = false;
    h.run_steps(3);
    assert_eq!(read(&h, "view.style")["style"], "xray");
}

#[test]
fn a_middle_click_on_a_style_shows_the_longer_tip() {
    let mut h = part(egui::vec2(1400.0, 900.0));
    h.state_mut().shell.view_look.open = true;
    h.run_steps(4);
    let at = h.get_by_label("Wireframe, hidden dashed").rect().center();
    h.hover_at(at);
    h.run_steps(4);
    let (short, long) = sf_gui::tips::tip("style:Wireframe, hidden dashed").unwrap();
    h.get_by_label(short);
    assert!(h.query_by_label(long).is_none());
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
    // the wheel does not pick the style
    assert_ne!(
        h.state().shell.view_look.style,
        VisualStyle::WireframeHidden
    );
}

#[test]
fn the_style_keys_of_the_session_and_the_view_are_the_same() {
    let session: Vec<&str> = sf_part::commands::VIEW_STYLES
        .iter()
        .map(|(k, _)| *k)
        .collect();
    let view: Vec<&str> = VisualStyle::ALL.iter().map(|s| s.key()).collect();
    assert_eq!(session, view);
}

#[test]
fn the_windows_stay_whole_at_1280_by_720_at_every_interface_size() {
    let mut h = part(egui::vec2(1280.0, 720.0));
    // the Section window with all four planes
    h.state_mut().shell.section_open = true;
    h.run_steps(3);
    h.get_by_label("Cut the model open").click();
    h.run_steps(3);
    for _ in 0..3 {
        h.get_by_role_and_label(Role::Button, "Add plane").click();
        h.run_steps(3);
    }
    assert_eq!(h.state().shell.docs[0].cut_more.extra.len(), 3);
    for scale in [1.0_f32, 1.25, 1.5] {
        h.state_mut().shell.ui_scale = scale;
        for (id, last) in [("Section", "Hatched"), ("Visual Style", "X-ray faces")] {
            // each window opened afresh at this size, as a person would (a window keeps where it
            // was put)
            if id == "Visual Style" {
                h.state_mut().shell.view_look.open = true;
            } else {
                h.state_mut().shell.section_open = true;
            }
            h.run_steps(10);
            let win = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new(id)))
                .unwrap_or_else(|| panic!("the {id} window"));
            let screen = h.ctx.content_rect();
            assert!(
                screen.expand(0.5).contains_rect(win),
                "{scale} {id}: {win:?} reaches out of {screen:?}"
            );
            let r = h.get_all_by_label(last).last().unwrap().rect();
            assert!(
                screen.expand(0.5).contains_rect(r),
                "{scale} {id}: {last} {r:?}"
            );
            h.state_mut().shell.view_look.open = false;
            h.state_mut().shell.section_open = false;
            h.ctx.memory_mut(|m| m.reset_areas());
            h.run_steps(3);
        }
    }
}
