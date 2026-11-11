#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Print tab shows the part where it stands on the plate. A work plane (or axis, point,
//! coordinate system) and the dashed sketches are drawn at the part's own coordinates, so on the
//! Print tab they floated outside the bed. They are drawn on the 3D Model tab and not on the Print
//! tab; back on the 3D Model tab they are there again. Real clicks on the tab headings.

use std::sync::atomic::{AtomicUsize, Ordering};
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

/// A box with a work plane and a sketch on it, on the 3D Model tab.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-print-workgeo-{}-{n}", std::process::id()));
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
    let r = call(
        &h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 35, "name": "High plane"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the plane", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.name == "High plane")
    });
    h.run_steps(5);
    h
}

fn tab(h: &mut Harness<'static, App>, name: &str) {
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

/// Whether the plane was painted in the last frame.
fn painted(h: &Harness<'static, App>) -> bool {
    let d = &h.state().shell.docs[0];
    let id = d
        .features
        .iter()
        .find(|f| f.name == "High plane")
        .map(|f| f.id)
        .expect("the plane");
    d.sketch3d.work_painted.iter().any(|p| p.feature == id)
}

#[test]
fn a_work_plane_is_drawn_on_the_model_tab_and_not_on_the_print_tab() {
    let mut h = window();
    tab(&mut h, "3D Model");
    assert!(painted(&h), "on the 3D Model tab");
    tab(&mut h, "Print");
    assert!(h.state().shell.on_print_tab(), "the Print tab is in front");
    assert!(
        !painted(&h),
        "on the Print tab the plane floats off the bed"
    );
    tab(&mut h, "3D Model");
    assert!(painted(&h), "back on the 3D Model tab");
}
