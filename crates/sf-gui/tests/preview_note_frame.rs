#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A feature dialog's note "Computing preview..." (under its buttons) is whole on the very frame
//! it comes (run 3: in the Extrude dialog the first frame of the note was cut under the footer,
//! the window grew to hold it only on the next frame).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, epaint::Shape};
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::featureui::PREVIEW_NOTE;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window(size: egui::Vec2, scale: f32) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-note-frame-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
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
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 20}),
    );
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [40, 30], "radius": 10}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(4);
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
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

/// Where the note is painted and the rectangle it is clipped to.
fn note(h: &Harness<'static, App>) -> Option<(Rect, Rect)> {
    fn walk(s: &Shape, clip: Rect, out: &mut Option<(Rect, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            Shape::Text(t) if t.galley.text() == PREVIEW_NOTE => {
                *out = Some((t.visual_bounding_rect(), clip));
            }
            _ => {}
        }
    }
    let mut out = None;
    for c in &h.output().shapes {
        walk(&c.shape, c.clip_rect, &mut out);
    }
    out
}

#[test]
fn the_preview_note_is_whole_on_the_frame_it_comes() {
    for (w, hh, scale) in [
        (1600.0, 900.0, 1.0),
        (1280.0, 720.0, 1.0),
        (1280.0, 720.0, 1.5),
    ] {
        let mut h = window(egui::vec2(w, hh), scale);
        assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
        h.run_steps(3);
        for _ in 0..2 {
            settle(&mut h, "the preview", |a| {
                a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
            });
            h.run_steps(4);
        }
        assert!(note(&h).is_none(), "no note while nothing is computed");
        // a try that has been out for a while: the note comes now
        h.state_mut().shell.dialog.as_mut().unwrap().inflight_since =
            Some(Instant::now() - Duration::from_secs(1));
        h.step();
        let (text, clip) = note(&h).expect("the note on its first frame");
        assert!(
            clip.expand(0.5).contains_rect(text),
            "{w}x{hh} {scale}: the note {text:?} is cut by {clip:?}"
        );
        let win = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::featureui::DIALOG_WINDOW)))
            .unwrap();
        assert!(
            win.expand(0.5).contains_rect(text),
            "{w}x{hh} {scale}: the note {text:?} out of the window {win:?}"
        );
    }
}
