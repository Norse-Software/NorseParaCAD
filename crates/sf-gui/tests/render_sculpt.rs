#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Render window on a part that has a sculpt and no solid body (the sculpt is drawn in the
//! view, so the picture must show it). The oracle is the sculpt's own size: a box 60 wide and 30
//! high seen from the front is twice as wide as high on the picture.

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

/// The index of the View tab among the tabs of a part.
const VIEW_TAB: usize = 4;

fn window(with_box: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-render-{}-{n}", std::process::id()));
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
    if with_box {
        call(
            &h,
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 40, "c": 30}),
        );
        settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    }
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

fn ribbon(h: &mut Harness<'static, App>, label: &str) {
    h.state_mut().shell.ribbon_tab = VIEW_TAB;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

/// A button of the window (the ribbon has a Render button too, at the top of the screen).
fn in_window<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the {label} button"))
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

/// Press Render and wait for the picture (or the error).
fn render(h: &mut Harness<'static, App>) {
    let before = h.state().shell.picture_ui.answers;
    in_window(h, "Render").click();
    h.run_steps(2);
    settle(h, "the picture", |a| a.shell.picture_ui.answers > before);
    h.run_steps(4);
}

/// Pixels of the picture in the window: width, height, RGBA.
fn pixels(h: &Harness<'static, App>) -> (usize, usize, Vec<u8>) {
    let p = h
        .state()
        .shell
        .picture_ui
        .picture
        .as_ref()
        .expect("a picture");
    let icon = eframe::icon_data::from_png_bytes(&p.png).expect("a PNG");
    (icon.width as usize, icon.height as usize, icon.rgba)
}

/// The box round the pixels that are not the colour of the corner, as (x0, y0, x1, y1).
fn silhouette(w: usize, h: usize, rgba: &[u8]) -> (usize, usize, usize, usize) {
    let at = |x: usize, y: usize| &rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
    let bg = at(2, 2).to_vec();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            let p = at(x, y);
            let d: i32 = (0..4)
                .map(|k| (i32::from(p[k]) - i32::from(bg[k])).abs())
                .sum();
            if d > 24 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0, y0, x1, y1)
}

#[test]
fn a_part_with_only_a_sculpt_is_rendered_with_the_sculpt_in_it() {
    let mut h = window(false);
    let r = call(
        &h,
        "sculpt.create",
        json!({"name": "block", "shape": "box", "width": 60, "depth": 40, "height": 30, "resolution": 12}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    // the view shows it (this is what the person sees), though the part has no solid body
    settle(&mut h, "the sculpt in the view", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    ribbon(&mut h, "Render");
    choose(&mut h, "Picture size", "800 x 600");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    choose(&mut h, "Picture view", "Front");
    choose(&mut h, "Picture background", "White");
    tick(&mut h, "Ground");
    tick(&mut h, "Shadows");
    render(&mut h);
    let e = h.state().shell.picture_ui.error.clone();
    assert!(e.is_none(), "no message expected: {e:?}");
    let (w, hh, rgba) = pixels(&h);
    let (x0, y0, x1, y1) = silhouette(w, hh, &rgba);
    let ratio = (x1 - x0 + 1) as f64 / (y1 - y0 + 1) as f64;
    assert!((1.8..2.4).contains(&ratio), "ratio {ratio}");
    assert!(x1 - x0 > 100, "the sculpt fills a fair part of the picture");
}
