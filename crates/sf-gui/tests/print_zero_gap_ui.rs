#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The zero-gap box of each support in the Supports window, done with the mouse (Tux, 26 Oct
//! 2026): one box per support, the switch "Zero-gap interface" as the "all" shortcut, greyed for
//! a support that lies beside the model. The part is the T of `print_bottom_ui.rs` (a column
//! 10 x 10 x 20 and a shelf 40 x 10 x 4 on it from x = -15) at (100, 100).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::reach;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-zero-gap-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
    );
    settle(&mut h, "the T", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(_, hi)| (hi[2] - 24.0).abs() < 1e-6)
    });
    call(
        &h,
        "print.place",
        json!({"body": "Solid1", "at": [100, 100]}),
    );
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(&mut h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    reach(&mut h, Role::Button, "Supports").click();
    h.run_steps(3);
    settle(&mut h, "the supports window", |a| {
        a.shell.print.support.list.is_some() && a.shell.print.state.is_some()
    });
    h.run_steps(3);
    h
}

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

fn tops(h: &Harness<'static, App>) -> Vec<f64> {
    h.state()
        .shell
        .print
        .support
        .supports()
        .iter()
        .map(|s| s["top"].as_f64().unwrap_or(f64::NAN))
        .collect()
}

fn ticked(h: &Harness<'static, App>, name: &str) -> bool {
    h.get_by_role_and_label(Role::CheckBox, name)
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

#[test]
fn each_support_has_its_own_zero_gap_box_and_the_switch_ticks_them_all() {
    let mut h = window();
    for at in [87.5, 112.5] {
        call(
            &h,
            "print.support_add",
            json!({"type": "thumbtack", "at": [at, 100]}),
        );
    }
    call(&h, "print.support_add", json!({"type": "brim"}));
    settle(&mut h, "three supports", |a| {
        a.shell.print.support.supports().len() == 3
    });
    h.run_steps(5);
    assert!(!ticked(&h, "Zero gap of support 1") && !ticked(&h, "Zero gap of support 2"));
    // the brim lies beside the model: its box is greyed
    assert!(
        h.get_by_role_and_label(Role::CheckBox, "Zero gap of support 3")
            .accesskit_node()
            .is_disabled()
    );
    // pressing it does nothing (no command is sent, so no error comes back)
    reach(&mut h, Role::CheckBox, "Zero gap of support 3").click();
    h.run_steps(10);
    assert!(h.state().shell.print.support.error.is_none());
    assert!(!ticked(&h, "Zero gap of support 3"));
    // support 1 only
    let before = h.state().shell.print.support.answers;
    reach(&mut h, Role::CheckBox, "Zero gap of support 1").click();
    h.run_steps(3);
    settle(&mut h, "support 1 at zero gap", |a| {
        a.shell.print.support.answers > before
            && a.shell
                .print
                .support
                .supports()
                .first()
                .is_some_and(|s| s["top"].as_f64().is_some_and(|t| (t - 20.0).abs() < 2e-5))
    });
    h.run_steps(3);
    let t = tops(&h);
    assert!(
        (t[0] - 20.0).abs() < 2e-5 && (t[1] - 19.8).abs() < 1e-9,
        "{t:?}"
    );
    assert!(ticked(&h, "Zero gap of support 1") && !ticked(&h, "Zero gap of support 2"));
    // not every support is ticked, so the "all" switch is off
    assert!(!ticked(&h, "Zero-gap interface on the supports"));
    // the "all" switch ticks the rest (not the brim)
    let before = h.state().shell.print.support.answers;
    reach(&mut h, Role::CheckBox, "Zero-gap interface on the supports").click();
    h.run_steps(3);
    settle(&mut h, "all at zero gap", |a| {
        a.shell.print.support.answers > before
            && a.shell
                .print
                .support
                .supports()
                .get(1)
                .is_some_and(|s| s["top"].as_f64().is_some_and(|t| (t - 20.0).abs() < 2e-5))
    });
    h.run_steps(3);
    assert!(
        ticked(&h, "Zero gap of support 2") && ticked(&h, "Zero-gap interface on the supports")
    );
    let s = h.state().shell.print.support.supports();
    assert_eq!(s[2]["zero_gap"], json!(false), "{}", s[2]);
    // taking one back switches "all" off again and leaves the other
    let before = h.state().shell.print.support.answers;
    reach(&mut h, Role::CheckBox, "Zero gap of support 2").click();
    h.run_steps(3);
    settle(&mut h, "support 2 back", |a| {
        a.shell.print.support.answers > before
            && a.shell
                .print
                .support
                .supports()
                .get(1)
                .is_some_and(|s| s["top"].as_f64().is_some_and(|t| (t - 19.8).abs() < 1e-6))
    });
    h.run_steps(3);
    assert!(ticked(&h, "Zero gap of support 1") && !ticked(&h, "Zero gap of support 2"));
    assert!(!ticked(&h, "Zero-gap interface on the supports"));
}
