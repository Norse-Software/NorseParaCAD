#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The right-hand panel of the Print tab (tester feedback 6.19, 6.20): in the Print tab it holds
//! print controls, not the CAD Properties and Parameters, and the **Preview Slice** button turns
//! on the layer preview at 0.2 mm. Real pointer events on a box 40 x 30 x 20 at (128, 128): a
//! box 20 mm tall at 0.2 mm is 20 / 0.2 = 100 layers (worked out here, not read from the code).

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

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-layers-ui-{}-{n}", std::process::id()));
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
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [128, 128]}),
    );
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off
    h.get_by_role_and_label(Role::CheckBox, "Show Print (preview)")
        .click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    h.run_steps(4);
    h
}

fn has(h: &Harness<'static, App>, role: Role, label: &str) -> bool {
    h.query_all_by_role_and_label(role, label).next().is_some()
}

#[test]
fn the_print_tab_has_print_controls_on_the_right_instead_of_the_cad_properties() {
    let mut h = window();
    // the panel is the print one: its title, the button, the layer switch, the support hint
    assert!(has(&h, Role::Button, "Preview Slice"));
    assert!(has(&h, Role::CheckBox, "Layer preview"));
    assert!(h.query_all_by_label("Print options").next().is_some());
    // no CAD properties or parameters in this tab
    assert!(h.query_all_by_label("Parameters").next().is_none());
    assert!(h.query_all_by_label("New parameter").next().is_none());
    assert!(h.query_all_by_label("Comment").next().is_none());
    // another ribbon tab: the panel the Print tab opened goes again (it was closed before), and
    // when the Properties panel is open there it shows the properties as before
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(5);
    assert!(h.query_all_by_label("Print options").next().is_none());
    assert!(!has(&h, Role::Button, "Preview Slice"));
    h.state_mut().shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    h.run_steps(5);
    assert!(h.query_all_by_label("Comment").next().is_some());
    assert!(h.query_all_by_label("Print options").next().is_none());
}

#[test]
fn preview_slice_turns_the_layer_preview_on_at_a_fifth_of_a_millimetre_and_off_again() {
    let mut h = window();
    assert!(h.state().shell.print_layers().is_none_or(|l| !l.on));
    h.get_by_role_and_label(Role::Button, "Preview Slice")
        .click();
    settle(&mut h, "the layer table", |a| {
        a.shell.print_layers().is_some_and(|l| l.count() > 0)
    });
    h.run_steps(5);
    let l = h.state().shell.print_layers().unwrap().clone();
    assert!(l.on);
    // 20 mm tall at 0.2 mm
    assert_eq!(l.count(), 100);
    assert!((l.height - 20.0).abs() < 1e-6, "{}", l.height);
    assert!((l.layer_height - 0.2).abs() < 1e-9, "{}", l.layer_height);
    // a second press puts it away
    h.get_by_role_and_label(Role::Button, "Preview Slice")
        .click();
    h.run_steps(5);
    assert!(!h.state().shell.print_layers().unwrap().on);
}
