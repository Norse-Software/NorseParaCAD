#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The dashed trails of an exploded view in the 3D window: the dash geometry, the step numbers
//! and the two switches (with their tips and a real middle press).

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::explodeui::{dashes, step_number};
use sf_gui::shell::Shell;

fn len(p: ([f32; 2], [f32; 2])) -> f32 {
    ((p.1[0] - p.0[0]).powi(2) + (p.1[1] - p.0[1]).powi(2)).sqrt()
}

#[test]
fn dashes_lie_on_the_line_in_order_with_the_gaps_between_and_the_last_one_cut() {
    // 3-4-5: a 25 long line from (10, 20) to (25, 40), 7 on and 4 off
    let d = dashes([10.0, 20.0], [25.0, 40.0], 7.0, 4.0);
    // dashes start at 0, 11, 22 along the line; the last one is cut at 25
    assert_eq!(d.len(), 3);
    let (ux, uy) = (0.6_f32, 0.8_f32);
    for (k, start) in [0.0_f32, 11.0, 22.0].iter().enumerate() {
        let want = [10.0 + ux * start, 20.0 + uy * start];
        assert!((d[k].0[0] - want[0]).abs() < 1e-4 && (d[k].0[1] - want[1]).abs() < 1e-4);
    }
    assert!((len(d[0]) - 7.0).abs() < 1e-4);
    assert!((len(d[1]) - 7.0).abs() < 1e-4);
    assert!(
        (len(d[2]) - 3.0).abs() < 1e-4,
        "cut at the end: {}",
        len(d[2])
    );
    assert!((d[2].1[0] - 25.0).abs() < 1e-4 && (d[2].1[1] - 40.0).abs() < 1e-4);
    // a point has no dashes
    assert!(dashes([1.0, 1.0], [1.0, 1.0], 7.0, 4.0).is_empty());
}

#[test]
fn a_trail_is_numbered_by_the_place_of_its_step_in_the_play_order() {
    let steps = json!([{"id": 9, "index": 0}, {"id": 4, "index": 1}]);
    assert_eq!(step_number(&steps, 9), 1);
    assert_eq!(step_number(&steps, 4), 2);
    assert_eq!(step_number(&steps, 77), 0);
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = std::time::Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "waited for {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(15));
        h.step();
    }
}

fn press_middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn the_trail_switches_have_tips_and_a_middle_press_opens_the_long_one() {
    let project = std::env::temp_dir().join(format!("sf-trails-{}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(sf_gui::live::Live::start(
        Some(project),
        None,
        sf_mcp::gate::WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "assembly.new",
        serde_json::json!({}),
    );
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    settle(&mut h, "its panel", |a| {
        a.shell.docs[a.shell.active].assembly.is_some()
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New exploded view")
        .click();
    settle(&mut h, "the view", |a| a.shell.explo.views.len() == 1);
    h.run_steps(4);
    for (label, key) in [
        ("Draw a trail", "explode:Draw a trail"),
        ("Show trails in the view", "explode:Show trails"),
    ] {
        let node = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label);
        node.scroll_to_me();
        h.run_steps(3);
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
            .rect()
            .center();
        let before = h.state().shell.explo.show_trails;
        h.hover_at(at);
        h.run_steps(4);
        let (short, long) = sf_gui::tips::tip(key).unwrap();
        assert!(long.len() <= 330);
        h.get_by_label(short);
        press_middle(&mut h, at);
        h.run_steps(4);
        h.get_by_label(long);
        assert_eq!(
            h.state().shell.explo.show_trails,
            before,
            "the wheel is no click"
        );
    }
    // a left click turns the display switch off
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show trails in the view")
        .click();
    h.run_steps(3);
    assert!(!h.state().shell.explo.show_trails);
}
