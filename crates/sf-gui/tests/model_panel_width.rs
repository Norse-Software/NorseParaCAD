//! The Model panel gives its place to the Print sidebar while the Print tab is in front and
//! comes back when the tab is left: at the width it had, not wider (run 3: after the Print tab
//! it was about 300 instead of 225 points, because it was put back at the root of the dock,
//! beside the agent panel's part too).
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::{Shell, Tab};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

/// A part with a box, in a window with the agent panel docked at the right, on the Design tab.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-model-width-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = true;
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
    let r = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(5);
    h
}

fn model_width(h: &Harness<'static, App>) -> f32 {
    let found = h
        .state()
        .dock
        .find_tab(&Tab::Model)
        .expect("the Model panel");
    h.state().dock.main_surface()[found.node]
        .rect()
        .expect("drawn")
        .width()
}

fn through_print(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 99;
    h.run_steps(5);
    settle(h, "the sidebar", |a| a.shell.print.side.view.is_some());
    assert!(h.state().dock.find_tab(&Tab::Model).is_none());
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(8);
}

#[test]
fn the_model_panel_comes_back_from_the_print_tab_at_the_width_it_had() {
    let mut h = window();
    assert!(
        h.state().dock.find_tab(&Tab::Agent).is_some(),
        "the agent panel is docked (it is what made the panel wider)"
    );
    let before = model_width(&h);
    through_print(&mut h);
    let after = model_width(&h);
    assert!(
        (after - before).abs() < 2.0,
        "the Model panel was {before} points wide and is {after} after the Print tab"
    );
    // twice in a row it stays the same
    through_print(&mut h);
    let again = model_width(&h);
    assert!((again - before).abs() < 2.0, "{before} then {again}");
}

#[test]
fn a_model_panel_made_wider_by_hand_keeps_that_width_after_the_print_tab() {
    let mut h = window();
    let before = model_width(&h);
    // as a drag of the panel's edge does: the share of the split it has with the 3D view
    {
        let found = h.state().dock.find_tab(&Tab::Model).unwrap();
        let p = found.node.parent().unwrap();
        let main = h.state_mut().dock.main_surface_mut();
        match &mut main[p] {
            egui_dock::Node::Horizontal(s) => s.fraction = 0.3,
            _ => panic!("the Model panel is the left of a split with the view"),
        }
    }
    h.run_steps(5);
    let wider = model_width(&h);
    assert!(wider > before + 40.0, "{before} -> {wider}");
    through_print(&mut h);
    let after = model_width(&h);
    assert!(
        (after - wider).abs() < 2.0,
        "made {wider} points wide, {after} after the Print tab"
    );
}
