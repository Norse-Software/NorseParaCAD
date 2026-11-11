#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A sheet-metal part in the 3D view, drawn on the software Vulkan device: the whole part is
//! inside the picture after Isometric and Fit All, and "Show unfolded" draws the flat blank with
//! its bend lines. One test in this file: two software devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(2);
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

struct Seen {
    drawn: usize,
    bbox: Option<[u32; 4]>,
    size: (u32, u32),
}

fn seen(h: &mut Harness<'static, App>) -> Seen {
    let bg = h.state().shell.view_background();
    let (w, hh, px) = h
        .state_mut()
        .shell
        .view_rgba(0)
        .expect("the view is on the card");
    let mut drawn = 0;
    let mut bbox: Option<[u32; 4]> = None;
    for y in 0..hh {
        for x in 0..w {
            let k = ((y * w + x) * 4) as usize;
            let d = (0..3)
                .map(|c| (i32::from(px[k + c]) - i32::from(bg[c])).abs())
                .max()
                .unwrap();
            if d <= 6 {
                continue;
            }
            drawn += 1;
            bbox = Some(match bbox {
                None => [x, y, x, y],
                Some([a, b, c, d2]) => [a.min(x), b.min(y), c.max(x), d2.max(y)],
            });
        }
    }
    Seen {
        drawn,
        bbox,
        size: (w, hh),
    }
}

#[test]
fn a_sheet_part_is_whole_in_the_view_folded_and_unfolded_with_its_bend_lines() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe)");
    };
    let project = std::env::temp_dir().join(format!("sf-sheet-view-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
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
        "feature.add_sheet_base",
        json!({"points": [[-30.0, -20.0], [30.0, -20.0], [30.0, 20.0], [-30.0, 20.0]], "thickness": 2, "radius": 2, "material": "steel"}),
    );
    call(
        &h,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 120}),
    );
    settle(&mut h, "the sheet", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_flange")
    });
    h.run_steps(5);
    use egui_kittest::kittest::Queryable;
    let click_at = |h: &mut Harness<'static, App>, at: egui::Pos2| {
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        h.run_steps(3);
    };
    // the cube's third round button opens the view options, as a person presses it
    let menu = |h: &mut Harness<'static, App>, entry: &str| {
        let rect = h.state().shell.viewport_rects[&0];
        let a = sf_nav::overlay::Button::Menu.anchor(f64::from(rect.width()));
        click_at(h, rect.min + egui::vec2(a[0] as f32, a[1] as f32));
        let at = h.get_by_label(entry).rect().center();
        click_at(h, at);
        h.run_steps(30);
    };
    // folded: Isometric, then Fit All, whole in the picture
    menu(&mut h, "Isometric");
    framed(&seen(&mut h), "folded, Isometric");
    menu(&mut h, "Fit All");
    framed(&seen(&mut h), "folded, Fit All");

    // unfolded: the flat blank, with a line at each bend
    h.state_mut().shell.sheet_unfold_open();
    settle(&mut h, "the pattern", |a| a.shell.sheet.pattern.is_some());
    let at = h.get_by_label("Show unfolded").rect().center();
    click_at(&mut h, at);
    h.run_steps(10);
    assert_eq!(
        h.state().shell.docs[0].preview.as_ref().map(|p| p.len()),
        Some(1),
        "the flat blank is the view"
    );
    framed(&seen(&mut h), "unfolded");
    assert_eq!(
        h.state()
            .shell
            .sheet
            .bend_lines_drawn
            .load(std::sync::atomic::Ordering::Relaxed),
        1,
        "one bend, one line on the blank"
    );
    menu(&mut h, "Isometric");
    framed(&seen(&mut h), "unfolded, Isometric");
    h.state_mut().shell.run_command("Top");
    h.run_steps(5);
    framed(&seen(&mut h), "unfolded, Top");
    menu(&mut h, "Fit All");
    framed(&seen(&mut h), "unfolded, Fit All");
    assert_eq!(
        h.state()
            .shell
            .sheet
            .bend_lines_drawn
            .load(std::sync::atomic::Ordering::Relaxed),
        1
    );
}

/// The part is drawn, not a speck, and all of it inside the view (not cut off at its border).
fn framed(s: &Seen, what: &str) {
    let (w, h) = s.size;
    assert!(
        s.drawn > (w * h / 50) as usize,
        "{what}: only {} pixels drawn of {w} x {h}",
        s.drawn
    );
    let [x0, y0, x1, y1] = s.bbox.unwrap();
    assert!(
        x0 > 2 && y0 > 2 && x1 < w - 3 && y1 < h - 3,
        "{what}: the part runs off the view: {:?} in {w} x {h}",
        s.bbox
    );
}

#[test]
fn the_planes_of_the_camera_hold_the_part_and_the_preview_that_stands_in_for_it() {
    sf_kernel::init();
    let part = sf_kernel::box_shape(10.0, 10.0, 10.0, [0.0; 3], false).unwrap();
    let blank = sf_kernel::box_shape(100.0, 10.0, 2.0, [0.0, -80.0, 0.0], false).unwrap();
    let body = |id, shape| sf_viewport::Body::from_shape(id, "b", [200; 3], 1, shape).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![body(1, &part)], vec![]);
    assert_eq!(d.clip_bounds(), d.bounds, "no preview: the part");
    assert_eq!(d.shown_bounds(), d.bounds);
    d.preview = Some(vec![body(2, &blank)]);
    let (lo, hi) = d.clip_bounds().unwrap();
    assert!(
        lo[1] <= -80.0 && hi[1] >= 10.0 && hi[0] >= 100.0,
        "{lo:?} {hi:?}"
    );
    let (lo, hi) = d.shown_bounds().unwrap();
    assert!(
        lo[1] >= -80.0 && hi[1] <= -70.0,
        "the view is of the preview: {lo:?} {hi:?}"
    );
}
