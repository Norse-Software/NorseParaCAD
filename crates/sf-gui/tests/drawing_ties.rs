#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A note whose hole is taken away, in the window: the panel says that it no longer follows the
//! model and why, and it is tied to another hole with a click on the sheet, or kept as it stands.
//! The plate is 60 x 40 x 10 with a hole of 9 at (10, 20) and one of 6 at (50, 20), seen from above
//! at full size with the middle of the view at (200, 150): the point (x, y) of the plate is at
//! (x + 170, y + 130) on the sheet.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// The window with the drawing in front, a hole note on each hole, and the smaller hole taken away
/// from the saved part. Gives the ids of the two notes.
fn window() -> (Harness<'static, App>, i64, i64) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-ties-ui-{}-{n}", std::process::id()));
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
    let part = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": part, "kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    let mut last = Value::Null;
    for (x, d) in [(10.0, 9.0), (50.0, 6.0)] {
        let sk = call(&h, "sketch.new", json!({"doc": part, "plane": "XY"}))["sketch"].clone();
        call(
            &h,
            "sketch.add_circle",
            json!({"doc": part, "sketch": sk, "center": [x, 20.0], "radius": 1.0}),
        );
        last = call(
            &h,
            "feature.add_hole",
            json!({"doc": part, "sketch_id": sk, "diameter": d}),
        )["feature"]
            .clone();
    }
    let save = json!({"doc": part, "path": "plate.sforge", "overwrite": true});
    call(&h, "document.save", save.clone());
    let doc = call(&h, "drawing.new", json!({"title": "Plate"}))["doc"].clone();
    let view = call(
        &h,
        "drawing.add_view",
        json!({"doc": doc, "kind": "base", "file": "plate.sforge", "orientation": "top",
               "scale": 1, "at": [200.0, 150.0]}),
    )["view"]
        .clone();
    let [big, small] = [-20.0, 20.0].map(|x| {
        call(
            &h,
            "drawing.add_hole_note",
            json!({"doc": doc, "view": view, "at": [x, 0.0]}),
        )["annotation"]
            .as_i64()
            .unwrap()
    });
    call(&h, "feature.remove", json!({"doc": part, "feature": last}));
    call(&h, "document.save", save);
    settle(&mut h, "the drawing", |a| {
        a.shell.docs.iter().any(|d| {
            d.session_kind == Some(DocKind::Drawing)
                && d.drawing
                    .as_ref()
                    .and_then(|i| i.sheet())
                    .is_some_and(|s| s.notes.len() == 2)
        })
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(5);
    call(&h, "drawing.update", json!({"doc": doc}));
    settle(&mut h, "the mark", |a| sick(a) == 1);
    h.run_steps(5);
    (h, big, small)
}

fn sick(a: &App) -> usize {
    a.shell.docs[a.shell.active]
        .drawing
        .as_ref()
        .map_or(0, |i| i.report.sick.len())
}

fn caption(h: &Harness<'static, App>, id: i64) -> String {
    info(h)
        .sheet()
        .unwrap()
        .notes
        .iter()
        .find(|n| n.id == id)
        .unwrap()
        .caption
        .clone()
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
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn info(h: &Harness<'static, App>) -> sf_bridge::DrawingInfo {
    let a = h.state().shell.active;
    h.state().shell.docs[a].drawing.clone().expect("a drawing")
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 2]) -> egui::Pos2 {
    let rect = h.get_by_label("Drawing sheet").rect();
    let cam = h.state().shell.sheet_cam[&h.state().shell.active];
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_sheet(h: &mut Harness<'static, App>, p: [f64; 2]) {
    let at = on_screen(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.drop_at(at);
    h.run_steps(3);
}

#[test]
fn a_note_that_lost_its_hole_is_tied_to_another_with_one_click() {
    let (mut h, big, small) = window();
    h.get_by_label("1 note no longer follows the model");
    h.get_by_label_contains("what it was made on is no longer on the model");
    assert_eq!(caption(&h, small), "\u{d8}6 THRU");
    h.get_by_label(&format!("Tie leader {small} again")).click();
    h.run_steps(3);
    assert_eq!(h.state().shell.sheet_tool.as_deref(), Some("Tie Again"));
    // the right edge of the hole that is left: 4.5 from its middle at (10, 20)
    click_sheet(&mut h, [14.5 + 170.0, 20.0 + 130.0]);
    settle(&mut h, "the tie", |a| sick(a) == 0);
    h.run_steps(5);
    assert_eq!(caption(&h, small), "\u{d8}9 THRU");
    assert_eq!(caption(&h, big), "\u{d8}9 THRU");
    assert_eq!(
        h.state().shell.sheet_tool,
        None,
        "one click is all it takes"
    );
    assert!(
        h.query_by_label("1 note no longer follows the model")
            .is_none()
    );
    // undo brings the mark back
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| sick(a) == 1);
}

#[test]
fn a_marked_note_can_be_kept_as_it_stands() {
    let (mut h, _, small) = window();
    h.get_by_label(&format!("Keep leader {small}")).click();
    settle(&mut h, "the note to be kept", |a| sick(a) == 0);
    assert_eq!(caption(&h, small), "\u{d8}6 THRU");
}
