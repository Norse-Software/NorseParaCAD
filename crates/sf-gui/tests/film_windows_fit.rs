#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The windows of the film work (the Film editor in each of its parts, Publish, Timeline) stay
//! whole in a window of 1280 x 720 at 100, 125 and 150 % interface size: nothing of them reaches
//! out of the screen or is cut off by the room it is kept in. They are filled with a few clips,
//! overlays, sounds and keys first, so they are as tall as they get.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, accesskit::Role, epaint::Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::filmedit::{ClipUi, OverlayUi, SoundUi, TrackUi};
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
    let project = std::env::temp_dir().join(format!("sf-filmfit-{}-{n}", std::process::id()));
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
    shell.show_print = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "anim.create",
        json!({"name": "A", "fps": 10, "duration": 4}),
    );
    for (i, name) in ["Crane", "Wide", "Close"].iter().enumerate() {
        let cam = json!({"eye": [i as f64 * 10.0, -100.0, 50.0], "target": [0, 0, 0], "up": [0, 0, 1], "fov_deg": 40});
        for t in [0.0, 1.0, 2.0] {
            call(
                &h,
                "anim.key_set",
                json!({"target": {"kind": "named_camera", "name": name}, "time": t, "value": cam}),
            );
        }
    }
    call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "light_sun"}, "time": 1.0, "value": {"azimuth_deg": 10, "elevation_deg": 40, "intensity": 1}}),
    );
    call(
        &h,
        "anim.key_set",
        json!({"target": {"kind": "exposure"}, "time": 1.0, "value": 0.5}),
    );
    h.state_mut().shell.animate_open();
    settle(&mut h, "the animation", |a| a.shell.anim.anim.is_some());
    h.state_mut().shell.anim.open = false;
    let e = &mut h.state_mut().shell.video.edit;
    let mut main = TrackUi::default();
    for p in ["a.mp4", "b.mp4", "c.mp4"] {
        main.clips.push(ClipUi::new(p));
    }
    main.clips[1].transition = 1;
    e.tracks = vec![
        main,
        TrackUi {
            clips: vec![ClipUi::new("l.mp4")],
            ..TrackUi::default()
        },
    ];
    e.sel_track = 0;
    e.sel_clip = 1;
    e.overlays = vec![
        OverlayUi::new(0),
        OverlayUi::new(1),
        OverlayUi::new(2),
        OverlayUi::new(3),
    ];
    e.sounds = vec![SoundUi::new("music.wav"), SoundUi::new("voice.wav")];
    let p = &mut h.state_mut().shell.video;
    p.publish.description = Some("Title\n\nSummary\n\n0:00 Start\n".repeat(3));
    h.run_steps(3);
    h
}

fn area(h: &Harness<'static, App>, id: &str) -> Option<Rect> {
    h.ctx
        .memory(|m| m.area_rect(egui::Id::new(id)))
        .or_else(|| {
            h.query_all_by_role_and_label(Role::Window, id)
                .next()
                .map(|n| n.rect())
        })
}

fn cut_off(h: &Harness<'static, App>, id: &str) -> Vec<String> {
    let Some(win) = area(h, id) else {
        return vec![format!("{id}: no window")];
    };
    let screen = h.ctx.content_rect();
    let mut out = Vec::new();
    if !screen.expand(0.5).contains_rect(win) {
        out.push(format!(
            "{id}: {win:?} reaches out of the screen {screen:?}"
        ));
    }
    fn frames(s: &Shape, clip: Rect, win: Rect, out: &mut Vec<Rect>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| frames(s, clip, win, out)),
            Shape::Rect(r)
                if (r.rect.min - win.min).length() < 3.0
                    && (r.rect.max - win.max).length() < 3.0 =>
            {
                out.push(clip);
            }
            _ => {}
        }
    }
    let mut clips = Vec::new();
    for c in &h.output().shapes {
        frames(&c.shape, c.clip_rect, win, &mut clips);
    }
    match clips.first() {
        None => out.push(format!("{id}: no frame painted for {win:?}")),
        Some(clip) if !clip.expand(0.5).contains_rect(win) => {
            out.push(format!("{id}: {win:?} is cut by the room {clip:?}"));
        }
        _ => {}
    }
    out
}

#[test]
fn the_film_windows_stay_whole_at_1280_by_720_at_every_size() {
    let mut h = window();
    let mut problems = Vec::new();
    for scale in [1.0, 1.25, 1.5] {
        h.state_mut().shell.ui_scale = scale;
        // the Film editor, each part of it
        for tab in 0..sf_gui::filmedit::TABS.len() {
            let s = &mut h.state_mut().shell;
            s.video.edit.open = true;
            s.video.edit.tab = tab;
            h.run_steps(10);
            problems.extend(
                cut_off(&h, sf_gui::filmedit::WINDOW)
                    .into_iter()
                    .map(|p| format!("{scale} editor tab {tab}: {p}")),
            );
        }
        h.state_mut().shell.video.edit.open = false;
        h.state_mut().shell.video.publish.open = true;
        h.run_steps(10);
        problems.extend(
            cut_off(&h, sf_gui::filmpublish::WINDOW)
                .into_iter()
                .map(|p| format!("{scale} publish: {p}")),
        );
        h.state_mut().shell.video.publish.open = false;
        let s = &mut h.state_mut().shell;
        s.anim.tl.open = true;
        s.anim.tl.asked = false;
        s.anim.tl.sel = None;
        h.run_steps(4);
        settle(&mut h, "the timeline", |a| a.shell.anim.tl.model.is_some());
        h.run_steps(10);
        problems.extend(
            cut_off(&h, sf_gui::animtimeline::WINDOW)
                .into_iter()
                .map(|p| format!("{scale} timeline: {p}")),
        );
        h.state_mut().shell.anim.tl.open = false;
        h.run_steps(3);
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn the_film_windows_have_their_ids() {
    let mut h = window();
    h.state_mut().shell.video.edit.open = true;
    h.run_steps(5);
    assert!(area(&h, sf_gui::filmedit::WINDOW).is_some());
}
