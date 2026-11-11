#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the Print tab draws over the 3D view stays on the Print tab (seen in a real window: the
//! layer slider and the cut picture of Layer preview stayed after a switch to the File tab). With
//! Layer preview on: the slider, the cut picture, the bed and the plate tabs are there on the
//! Print tab, none of them after a real click on another tab's heading, and all of them again
//! (the switch kept) after a click on Print.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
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

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

/// A box on the plate, the Print tab in front, Layer preview on.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-overlays-{}-{n}", std::process::id()));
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
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    tab(&mut h, "Print");
    h.state_mut().shell.print_focus("Layers", None);
    h.run_steps(4);
    h.get_by_role_and_label(Role::CheckBox, "Layer preview")
        .click();
    settle(&mut h, "the layer table", |a| {
        a.shell.print_layers().is_some_and(|l| l.count() > 0)
    });
    h.run_steps(5);
    h
}

/// A real click on a tab's heading.
fn tab(h: &mut Harness<'static, App>, name: &str) {
    // the heading in the ribbon's tab strip (other controls may have the same name lower down)
    let at = h
        .query_all_by_label(name)
        .map(|n| n.rect())
        .filter(|r| r.top() < 90.0)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap_or_else(|| panic!("the {name} tab"))
        .center();
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(5);
}

/// What of the Print tab's drawing over the view is there now.
fn overlays(h: &Harness<'static, App>) -> [bool; 4] {
    let d = &h.state().shell.docs[0];
    [
        h.query_by_label("Layer slider").is_some(),
        d.plate.layer_view.is_some(),
        d.plate.bed_on,
        h.query_by_role_and_label(Role::Button, "Add plate")
            .is_some(),
    ]
}

#[test]
fn the_layer_slider_the_cut_the_bed_and_the_plate_tabs_go_with_the_print_tab() {
    let mut h = window();
    assert_eq!(overlays(&h), [true; 4], "on the Print tab");
    for other in ["File", "3D Model", "View"] {
        tab(&mut h, other);
        assert_eq!(overlays(&h), [false; 4], "on the {other} tab");
        tab(&mut h, "Print");
        assert_eq!(
            overlays(&h),
            [true; 4],
            "back on the Print tab after {other}"
        );
    }
    assert!(
        h.state().shell.docs[0].plate.layers_ui.on,
        "the switch is kept"
    );
}
