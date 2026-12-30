#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A picture under the sketch, through the window: the Image button and its window (file, place,
//! opacity, shown, set scale from a known distance, remove), two clicks on the canvas, Undo and
//! Redo, and that the picture is drawn before the grid and takes no part in a profile. The clicks
//! are real pointer events; the expected sizes are worked out here from the picture's pixels.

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
use sf_gui::sketchedit::{SketchView, Tool, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-skimage-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2100.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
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

fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

fn view(h: &Harness<'static, App>) -> SketchView {
    h.state()
        .shell
        .sketch
        .as_ref()
        .unwrap()
        .view
        .clone()
        .unwrap()
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
    });
    h.run_steps(3);
}

fn screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_at(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn tool(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(2);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn feature(h: &Harness<'static, App>) -> i64 {
    h.state().shell.sketch.as_ref().unwrap().feature
}

fn info(h: &Harness<'static, App>, feature: i64) -> Value {
    call(h, "sketch.info", json!({"sketch": feature}))["result"].clone()
}

fn tool_is(h: &Harness<'static, App>) -> Tool {
    h.state().shell.sketch.as_ref().unwrap().tool
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn edit<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

// --------------------------------------------------------------------------------- the Point tool

/// A picture of 40 x 20 pixels in the project folder.
fn write_picture(project: &std::path::Path) {
    let path = project.join("plan.png");
    let mut enc = png::Encoder::new(std::fs::File::create(path).unwrap(), 40, 20);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    let data: Vec<u8> = (0..40 * 20 * 3).map(|i| (i % 251) as u8).collect();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
}

fn underlay(h: &Harness<'static, App>) -> Value {
    info(h, feature(h))["underlays"][0].clone()
}

fn type_in_window(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(label).type_text(text);
    h.run_steps(3);
}

#[test]
fn a_picture_is_placed_with_two_clicks_scaled_by_a_distance_and_drawn_before_the_grid() {
    let (mut h, project) = window();
    write_picture(&project);
    start(&mut h);
    tool(&mut h, "Image");
    assert_eq!(tool_is(&h), Tool::Image);
    assert!(edit(&h).image.open, "the button opens the window");
    // without a file the click says so
    click_at(&mut h, [10.0, 10.0]);
    assert!(
        h.state().shell.status.contains("Choose a picture"),
        "{}",
        h.state().shell.status
    );
    type_in_window(&mut h, "Picture file", "plan.png");
    press(&mut h, "Place picture");
    // two corners of a box 100 wide and 50 high: the picture is 2 to 1, so it fills it
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [110.0, 60.0]);
    idle(&mut h);
    settle(&mut h, "the pixels", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.pictures.pixels.is_empty())
    });
    idle(&mut h);
    let u = underlay(&h);
    assert_eq!(u["pixels"], json!([40, 20]));
    assert!(
        near(u["width"].as_f64().unwrap(), 100.0) && near(u["height"].as_f64().unwrap(), 50.0),
        "{u}"
    );
    assert_eq!(u["corner"], json!([10.0, 10.0]));
    let (rev, img) = edit(&h).pictures.pixels.values().next().unwrap().clone();
    assert_eq!(img.size, [40, 20]);
    // the picture is a mesh with its own texture, painted before the first line of the grid
    let key = egui::Id::new(("sketch-picture", feature(&h), 1_u64, rev));
    let tex: egui::TextureHandle = h
        .ctx
        .data_mut(|d| d.get_temp(key))
        .expect("the picture has a texture");
    let shapes = &h.output().shapes;
    let picture = shapes
        .iter()
        .position(|s| matches!(&s.shape, egui::epaint::Shape::Mesh(m) if m.texture_id == tex.id()));
    // (the grid lines are the thin lines in the look's grid colour, `view_grid`)
    let grid = sf_gui::theme::Tokens::of_dark(h.state().shell.look, h.state().shell.dark).view_grid;
    let first_line = shapes.iter().position(|s| {
        matches!(&s.shape, egui::epaint::Shape::LineSegment { stroke, .. }
            if stroke.color == grid && stroke.width == 1.0)
    });
    assert!(first_line.is_some(), "the grid is drawn");
    assert!(picture.is_some(), "the picture is drawn");
    assert!(picture < first_line, "{picture:?} {first_line:?}");
    // it takes no part in a profile
    assert_eq!(view(&h).regions.unwrap_or(0), 0);
    // set the scale: two places 50 apart on the screen are really 25 mm
    press(&mut h, "Picture set scale");
    click_at(&mut h, [30.0, 30.0]);
    click_at(&mut h, [80.0, 30.0]);
    type_in_window(&mut h, "Real distance", "25");
    press(&mut h, "Apply picture scale");
    idle(&mut h);
    let u = underlay(&h);
    // scaled by a half about the first place: the corner (10, 10) comes to 30 + (10 - 30) / 2
    assert!(
        near(u["width"].as_f64().unwrap(), 50.0) && near(u["height"].as_f64().unwrap(), 25.0),
        "{u}"
    );
    assert!(
        near(u["corner"][0].as_f64().unwrap(), 20.0)
            && near(u["corner"][1].as_f64().unwrap(), 20.0),
        "{u}"
    );
    // hide it, undo brings it back, redo hides it again
    h.get_by_label("Picture shown").click();
    idle(&mut h);
    assert_eq!(underlay(&h)["visible"], json!(false));
    h.state_mut().shell.run_command("Undo");
    idle(&mut h);
    assert_eq!(underlay(&h)["visible"], json!(true));
    h.state_mut().shell.run_command("Redo");
    idle(&mut h);
    assert_eq!(underlay(&h)["visible"], json!(false));
    // remove it
    press(&mut h, "Picture remove");
    idle(&mut h);
    assert!(
        info(&h, feature(&h))["underlays"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    h.state_mut().shell.run_command("Undo");
    idle(&mut h);
    assert_eq!(
        info(&h, feature(&h))["underlays"].as_array().unwrap().len(),
        1
    );
}
