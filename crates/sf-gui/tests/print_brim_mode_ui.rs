#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Brim switch's mode (Ring / Mouse ears / Single pad) in the Supports window, done with the
//! mouse (Tux, 26 Oct 2026): the combo chooses how the next brim is made and changes one that
//! exists. The part is the T of `print_bottom_ui.rs` (a column 10 x 10 x 20 and a shelf
//! 40 x 10 x 4 on it from x = -15) at (100, 100): its footprint is the column, 10 x 10.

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

mod print_side;
use print_side::reach;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-brim-mode-ui-{}-{n}", std::process::id()));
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

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Role::ComboBox, list).click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn brims(a: &App) -> Vec<Value> {
    a.shell
        .print
        .support
        .supports()
        .into_iter()
        .filter(|s| s["type"] == json!("brim"))
        .collect()
}

#[test]
fn the_brim_mode_chooses_the_shape_of_the_brim_and_changes_the_one_that_exists() {
    let mut h = window();
    // the mode is chosen first: a single pad
    choose(&mut h, "Brim mode", "Single pad");
    assert_eq!(h.state().shell.print.support.brim_mode, "single_pad");
    let before = h.state().shell.print.support.answers;
    reach(&mut h, Role::CheckBox, "Brim round the bodies").click();
    h.run_steps(3);
    settle(&mut h, "the pad", |a| {
        a.shell.print.support.answers > before && !brims(a).is_empty()
    });
    let b = brims(h.state())[0].clone();
    assert_eq!(b["mode"], json!("single_pad"), "{b}");
    assert_eq!(b["status"], json!("built"), "{b}");
    assert!(b["detail"].as_str().unwrap().contains("Remove"), "{b}");
    // the pad round the 10 x 10 column: 2 x 5 x 20 and the 48-gon of 5, less the word
    let ngon = 0.5 * 48.0 * 25.0 * (std::f64::consts::TAU / 48.0).sin();
    let area = 200.0 + ngon;
    let v = b["volume_mm3"].as_f64().unwrap();
    assert!(
        v < area * 0.2 && v > area * 0.2 - 8.0,
        "{v} vs {}",
        area * 0.2
    );
    // changing the mode with a brim there changes that brim: mouse ears (two fit: the corners
    // of a 10 mm column are closer than an ear's width)
    let before = h.state().shell.print.support.answers;
    choose(&mut h, "Brim mode", "Mouse ears");
    settle(&mut h, "the ears", |a| {
        a.shell.print.support.answers > before
            && brims(a)
                .first()
                .is_some_and(|s| s["mode"] == json!("mouse_ears"))
    });
    let b = brims(h.state())[0].clone();
    assert_eq!(b["pieces"], json!(2), "{b}");
    // and back to the ring: the area of the ring formula
    let before = h.state().shell.print.support.answers;
    choose(&mut h, "Brim mode", "Ring");
    settle(&mut h, "the ring", |a| {
        a.shell.print.support.answers > before
            && brims(a).first().is_some_and(|s| s["mode"] == json!("ring"))
    });
    let b = brims(h.state())[0].clone();
    assert!(
        (b["volume_mm3"].as_f64().unwrap() - area * 0.2).abs() < 1e-3,
        "{b}"
    );
}
