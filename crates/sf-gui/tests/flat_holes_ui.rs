#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Unfold window with ordinary holes in the part, done with the pointer: the window counts the
//! hole and shows the area less it, shows the blank with the hole in it, and lists a cut that
//! cannot be laid flat under "Check before cutting" until it is undone. The areas are worked out
//! here by hand.

use std::f64::consts::PI;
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

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-flatholes-{}-{n}", std::process::id()));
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
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let v = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

fn cut(h: &Harness<'static, App>, centre: [f64; 2], radius: f64, name: &str) {
    let sk = call(h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": sk, "center": centre, "radius": radius}),
    );
    call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 100, "extent": "symmetric", "operation": "cut", "name": name}),
    );
}

fn area(a: &App) -> f64 {
    a.shell
        .sheet
        .pattern
        .as_ref()
        .and_then(|p| p["area"].as_f64())
        .unwrap_or(0.0)
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(5);
}

#[test]
fn the_unfold_window_shows_the_hole_and_lists_the_cut_it_cannot_lay_flat() {
    let mut h = window();
    call(
        &h,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    call(
        &h,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
    );
    call(
        &h,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 30}),
    );
    cut(&h, [40.0, 20.0], 6.0, "Port");
    settle(&mut h, "the features", |a| {
        a.shell.docs[0].features.iter().any(|f| f.name == "Port")
    });
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Unfold")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap()
        .click();
    let want = 50.0 * (100.0 + PI / 2.0 * 2.8 + 30.0) - PI * 36.0;
    settle(&mut h, "the pattern", |a| (area(a) - want).abs() < 1e-6);
    h.run_steps(4);
    h.get_by_label_contains("Cut-outs: 1");
    h.get_by_label_contains(&format!("Blank area: {want:.2}"));
    assert!(h.query_by_label("Check before cutting").is_none());

    // the blank in the view has the hole: outline 4 sides, top, bottom and one round wall
    click(&mut h, "Show unfolded");
    let shown = h.state().shell.docs[0].preview.as_ref().unwrap().len();
    assert_eq!(shown, 1, "the flat blank is the preview");
    assert!(h.state().shell.sheet.error.is_none());
    click(&mut h, "Show folded");

    // a cut over the bend: the area stays, and the window says why
    cut(&h, [101.0, 25.0], 4.0, "Over");
    settle(&mut h, "the note", |a| {
        a.shell
            .sheet
            .pattern
            .as_ref()
            .is_some_and(|p| p["notes"].as_array().is_some_and(|n| n.len() == 1))
    });
    h.run_steps(4);
    assert!((area(h.state()) - want).abs() < 1e-6);
    h.get_by_label("Check before cutting");
    let note = h.get_by_label_contains("Over crosses the bend of Flange");
    // the note is inside the window and the window inside the screen
    let r = note.rect();
    assert!(
        r.min.x >= 0.0 && r.max.x <= 1400.0 && r.max.y <= 900.0,
        "{r:?}"
    );
    assert!(r.width() < 700.0, "the text is wrapped: {r:?}");

    // undone (the two sketch steps stay): the note goes
    call(&h, "session.undo", json!({}));
    settle(&mut h, "no note", |a| {
        a.shell
            .sheet
            .pattern
            .as_ref()
            .is_some_and(|p| p["notes"] == json!([]))
    });
    h.run_steps(4);
    assert!(h.query_by_label("Check before cutting").is_none());
    h.get_by_label_contains("Cut-outs: 1");
}
