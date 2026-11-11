#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Render window done with the mouse: it is opened from the ribbon, the size, quality, view
//! and background are chosen from the lists, the picture is asked for and shown, and it is saved
//! as a PNG through the file dialog. What comes back is compared with what the choices say: the
//! size of the picture, the colour of the background, the proportions of a box seen from the
//! front, what is left out. (F14.3.)

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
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

fn name_box<'a>(h: &'a Harness<'static, App>) -> egui_kittest::Node<'a> {
    // the last box on the screen that has no name: the boxes of the window all have one, the
    // name box of the file dialog has none (the dialog is drawn over the window)
    h.query_all_by_role(egui::accesskit::Role::TextInput)
        .rfind(|n| n.accesskit_node().label().is_none_or(|l| l.is_empty()))
        .expect("a box for the name")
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
fn the_render_window_opens_from_the_ribbon_and_makes_a_picture_of_the_size_asked_for() {
    let mut h = window(true);
    ribbon(&mut h, "Render");
    assert!(h.state().shell.picture_ui.open);
    h.get_by_label("Render picture");
    choose(&mut h, "Picture size", "640 x 480");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    // pressed once: the button says it is working, and cannot be pressed again
    in_window(&h, "Render").click();
    h.run_steps(2);
    assert!(h.state().shell.picture_ui.busy.is_some());
    assert!(h.query_by_label("Tracing...").is_some());
    settle(&mut h, "the picture", |a| a.shell.picture_ui.answers == 1);
    h.run_steps(4);
    assert!(h.state().shell.picture_ui.busy.is_none());
    let (w, hh, rgba) = pixels(&h);
    assert_eq!((w, hh), (640, 480));
    assert_eq!(rgba.len(), 640 * 480 * 4);
    // the words under the picture say what it is
    h.get_by_label_contains("640 x 480 px");
    h.get_by_label("Rendered picture");
    // what was sent is what the window says
    let args = h.state().shell.picture_ui.last_args.clone().unwrap();
    assert_eq!(args["width"], json!(640));
    assert_eq!(args["height"], json!(480));
    assert_eq!(args["samples"], json!(1));
    assert_eq!(args["background"], json!("sky"));
    // the view is the window's camera, given in full
    assert!(args["view"]["eye"].is_array() && args["view"]["target"].is_array());
    // the picture has the box in it: not every pixel is the colour of the corner
    let (x0, y0, x1, y1) = silhouette(w, hh, &rgba);
    assert!(x1 > x0 + 50 && y1 > y0 + 50, "{x0} {y0} {x1} {y1}");
}

#[test]
fn a_box_seen_from_the_front_has_the_proportions_of_its_front() {
    let mut h = window(true);
    ribbon(&mut h, "Render");
    choose(&mut h, "Picture size", "800 x 600");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    choose(&mut h, "Picture view", "Front");
    choose(&mut h, "Picture background", "White");
    // no floor and no shadows, so only the box is left on a white picture
    tick(&mut h, "Ground");
    tick(&mut h, "Shadows");
    render(&mut h);
    let (w, hh, rgba) = pixels(&h);
    assert_eq!((w, hh), (800, 600));
    let corner = &rgba[(2 * w + 2) * 4..(2 * w + 2) * 4 + 3];
    assert_eq!(corner, [255, 255, 255], "the background is white");
    let (x0, y0, x1, y1) = silhouette(w, hh, &rgba);
    // the front of a box 60 wide and 30 high is twice as wide as high (the near face of a
    // perspective view is a little larger than the far one, so a little over)
    let ratio = (x1 - x0 + 1) as f64 / (y1 - y0 + 1) as f64;
    assert!((1.9..2.3).contains(&ratio), "ratio {ratio}");
    let args = h.state().shell.picture_ui.last_args.clone().unwrap();
    assert_eq!(args["view"], json!("front"));
    assert_eq!(args["ground"], json!(false));
    assert_eq!(args["shadows"], json!(false));
    assert_eq!(args["reflections"], json!(true));
}

#[test]
fn a_transparent_background_has_no_colour_in_the_corners_and_the_top_view_is_the_top() {
    let mut h = window(true);
    ribbon(&mut h, "Render");
    choose(&mut h, "Picture size", "640 x 480");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    choose(&mut h, "Picture view", "Top");
    choose(&mut h, "Picture background", "Transparent");
    tick(&mut h, "Ground");
    render(&mut h);
    let (w, hh, rgba) = pixels(&h);
    assert_eq!(rgba[(2 * w + 2) * 4 + 3], 0, "the corner is see-through");
    // the middle is the box: solid
    assert_eq!(rgba[((hh / 2) * w + w / 2) * 4 + 3], 255);
    // from above the box is 60 by 40: 1.5 times as wide as high
    let (x0, y0, x1, y1) = silhouette(w, hh, &rgba);
    let ratio = (x1 - x0 + 1) as f64 / (y1 - y0 + 1) as f64;
    assert!((1.4..1.8).contains(&ratio), "ratio {ratio}");
}

#[test]
fn an_empty_part_gives_a_clear_message_and_no_picture() {
    let mut h = window(false);
    ribbon(&mut h, "Render");
    render(&mut h);
    assert!(h.state().shell.picture_ui.picture.is_none());
    let e = h.state().shell.picture_ui.error.clone().unwrap();
    assert!(e.contains("nothing to draw"), "{e}");
    h.get_by_label_contains("nothing to draw");
    // the button can be pressed again
    assert!(h.state().shell.picture_ui.busy.is_none());
}

#[test]
fn the_picture_is_saved_as_a_png_through_the_file_dialog() {
    let mut h = window(true);
    let dir = std::env::temp_dir().join(format!("sf-render-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().shell.last_folder = Some(dir.clone());
    ribbon(&mut h, "Render");
    // nothing to save before there is a picture
    let save = h.get_by_role_and_label(egui::accesskit::Role::Button, "Save PNG");
    assert!(save.accesskit_node().is_disabled());
    choose(&mut h, "Picture size", "640 x 480");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    render(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save PNG")
        .click();
    h.run_steps(8);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportRender)
    );
    name_box(&h).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    name_box(&h).type_text("picture.png");
    h.run_steps(2);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Save")
        .last()
        .unwrap()
        .click();
    h.run_steps(10);
    let file = dir.join("picture.png");
    settle(&mut h, "the file", |_| file.exists());
    settle(&mut h, "the note", |a| a.shell.picture_ui.saved.is_some());
    h.run_steps(3);
    h.get_by_label_contains("Saved as");
    // the file is the picture in the window, byte for byte, and a PNG
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        bytes,
        h.state().shell.picture_ui.picture.as_ref().unwrap().png
    );
}

#[test]
fn the_choices_stay_when_the_window_is_closed_and_opened_again() {
    let mut h = window(true);
    ribbon(&mut h, "Render");
    choose(&mut h, "Picture size", "1280 x 720 (HD)");
    choose(&mut h, "Picture quality", "Best (16 rays a pixel)");
    in_window(&h, "Close").click();
    h.run_steps(3);
    assert!(!h.state().shell.picture_ui.open);
    assert!(h.query_by_label("Render picture").is_none());
    ribbon(&mut h, "Render");
    assert!(h.state().shell.picture_ui.open);
    assert_eq!(h.state().shell.picture_ui.size, 2);
    assert_eq!(h.state().shell.picture_ui.quality, 2);
}

#[test]
fn each_tick_box_and_the_quality_reach_the_command_as_they_are_set() {
    let mut h = window(true);
    ribbon(&mut h, "Render");
    choose(&mut h, "Picture size", "640 x 480");
    // only reflections are taken away: the other three keep their value
    tick(&mut h, "Reflections");
    choose(&mut h, "Picture quality", "Best (16 rays a pixel)");
    render(&mut h);
    let a = h.state().shell.picture_ui.last_args.clone().unwrap();
    assert_eq!(a["samples"], json!(16));
    assert_eq!(a["reflections"], json!(false));
    assert_eq!(a["ambient_occlusion"], json!(true));
    assert_eq!(a["ground"], json!(true));
    assert_eq!(a["shadows"], json!(true));
    // and only the dark corners
    tick(&mut h, "Reflections");
    tick(&mut h, "Dark corners");
    choose(&mut h, "Picture quality", "Good (4 rays a pixel)");
    render(&mut h);
    let a = h.state().shell.picture_ui.last_args.clone().unwrap();
    assert_eq!(a["samples"], json!(4));
    assert_eq!(a["reflections"], json!(true));
    assert_eq!(a["ambient_occlusion"], json!(false));
}

#[test]
fn a_parallel_view_in_the_window_is_a_parallel_view_in_the_picture() {
    let mut h = window(true);
    h.state_mut().shell.docs[0].camera.perspective = false;
    let height = h.state().shell.docs[0].camera.view_height();
    ribbon(&mut h, "Render");
    choose(&mut h, "Picture size", "640 x 480");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    render(&mut h);
    let a = h.state().shell.picture_ui.last_args.clone().unwrap();
    // the picture shows as much of the world, top to bottom, as the window does
    assert!((a["view"]["ortho_height"].as_f64().unwrap() - height).abs() < 1e-9);
    assert!(a["view"]["fov_deg"].is_null());
}

#[test]
fn a_picture_saved_under_another_ending_is_a_png_all_the_same() {
    let mut h = window(true);
    let dir = std::env::temp_dir().join(format!("sf-render-ending-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    ribbon(&mut h, "Render");
    choose(&mut h, "Picture size", "640 x 480");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    render(&mut h);
    h.state_mut().shell.render_picked(&dir.join("snap.jpg"));
    assert!(dir.join("snap.png").exists());
    assert!(!dir.join("snap.jpg").exists());
    // nothing in the window to save: no file, and a word about it
    h.state_mut().shell.picture_ui.picture = None;
    h.state_mut().shell.render_picked(&dir.join("none.png"));
    assert!(!dir.join("none.png").exists());
}

#[test]
fn the_render_window_keeps_its_place_and_shows_the_whole_picture_on_a_900_point_screen() {
    let mut h = window(true);
    let screen = h.ctx.content_rect();
    assert_eq!(screen.height(), 900.0);
    let rect = |h: &Harness<'static, App>| {
        h.ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::renderui::WINDOW)))
            .expect("the window")
    };
    ribbon(&mut h, "Render");
    h.run_steps(5);
    let before = rect(&h);
    assert!(screen.contains_rect(before), "{before:?} in {screen:?}");
    // a longer list of settings does not move it, nor does the picture arriving
    choose(&mut h, "Picture size", "640 x 480");
    choose(&mut h, "Picture quality", "Draft (1 rays a pixel)");
    h.run_steps(5);
    assert_eq!(rect(&h), before, "the choices moved the window");
    render(&mut h);
    h.run_steps(5);
    assert_eq!(rect(&h), before, "the picture moved the window");
    // all of the picture is on the screen and inside the window
    let pic = h.get_by_label("Rendered picture").rect();
    let window = rect(&h);
    assert!(
        screen.contains_rect(pic) && window.contains_rect(pic),
        "the picture {pic:?} is cut off by the window {window:?} or the screen {screen:?}"
    );
    // a taller picture (16:9 and a square) keeps the window where it is as well
    for size in ["1280 x 720 (HD)", "800 x 600"] {
        choose(&mut h, "Picture size", size);
        render(&mut h);
        h.run_steps(3);
        let pic = h.get_by_label("Rendered picture").rect();
        assert_eq!(rect(&h), before, "{size} moved the window");
        assert!(
            screen.contains_rect(pic) && rect(&h).contains_rect(pic),
            "{size}: {pic:?}"
        );
    }
}
