#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Sculpt tab done with the mouse: a sculpt is made of the part in front, layers are added
//! and given a stretch mode, the frame is resized, the health is checked and the shape is
//! exported. The numbers are worked out here from the sizes and the brush, not taken from the
//! program. (F14.2.)

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::sculptui::StretchMode;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// The index of the Sculpt tab among the tabs of a part.
const SCULPT_TAB: usize = 5;

/// A part with a plate (60 wide, 40 deep, 30 high; the width and the height are parameters) and
/// the parameter table in the side panel.
fn plate_in(confined: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sculpt-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let project = confined.then_some(project);
    let mut d = Doc::new("Plate.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(project, None, WriteLevel::AskAlways, true));
    shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| {
        a.shell.docs[0].id.is_some() && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    h
}

fn plate() -> Harness<'static, App> {
    plate_in(true)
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
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

/// A button of the ribbon: the one nearest the top of the window.
fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

/// A button of a window.
fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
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

/// Wait for the sculpt commands to be done and the lists to be read again.
fn quiet(h: &mut Harness<'static, App>) {
    h.run_steps(4);
    settle(h, "the sculpt commands", |a| a.shell.sculpt.idle());
    h.run_steps(4);
    settle(h, "the sculpt commands", |a| a.shell.sculpt.idle());
    h.run_steps(2);
}

fn list(h: &Harness<'static, App>) -> Value {
    call(h, "sculpt.list", json!({}))["result"]["sculpts"][0].clone()
}

/// A sculpt made with the ribbon button and the window it opens.
fn made(h: &mut Harness<'static, App>) {
    button(h, SCULPT_TAB, "Create Sculpt");
    press(h, "Create");
    settle(h, "the sculpt", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| !s.layers.is_empty())
    });
    quiet(h);
}

#[test]
fn a_sculpt_is_made_from_the_ribbon_and_a_layer_gets_its_stretch_mode_from_the_list() {
    let mut h = plate();
    // nothing yet: the brush says to make a sculpt first
    button(&mut h, SCULPT_TAB, "Draw");
    assert!(
        h.state().shell.status.contains("make a sculpt first"),
        "{}",
        h.state().shell.status
    );
    assert!(h.state().shell.sculpt.brush.is_none());
    made(&mut h);
    assert_eq!(h.state().shell.sculpt.sculpts.len(), 1);
    assert_eq!(h.state().shell.sculpt.sculpts[0].name, "Sculpt1");
    // the first layer is made with the sculpt; another is added in the layers window
    settle(&mut h, "the first layer", |a| {
        a.shell.sculpt.sculpt().is_some_and(|s| s.layers.len() == 1)
    });
    button(&mut h, SCULPT_TAB, "Layers");
    h.get_by_label("Layer Layer 1");
    type_in(&mut h, "New layer name", "dents");
    press(&mut h, "Add layer");
    settle(&mut h, "the layer", |a| {
        a.shell.sculpt.sculpt().is_some_and(|s| s.layers.len() == 2)
    });
    quiet(&mut h);
    h.get_by_label("Layer dents");
    assert_eq!(list(&h)["layers"][1]["mode"], "keep_depth");
    // the mode is chosen from the drop-down list of the layer
    choose(&mut h, "Stretch mode of dents", "Keep proportions");
    settle(&mut h, "the mode", |a| {
        a.shell
            .sculpt
            .layer_row()
            .is_some_and(|l| l.mode == StretchMode::KeepProportions)
    });
    assert_eq!(list(&h)["layers"][1]["mode"], "keep_proportions");
    choose(&mut h, "Stretch mode of dents", "Free");
    settle(&mut h, "the mode", |a| {
        a.shell
            .sculpt
            .layer_row()
            .is_some_and(|l| l.mode == StretchMode::Free)
    });
    h.run_steps(3);
    assert_eq!(list(&h)["layers"][1]["mode"], "free");
    // the plain words under the layer say what Free does
    h.get_by_label_contains("left as it is");
}

// ------------------------------------------------------------------ the brush

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

/// Where a place of the model is on the screen.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

/// The left button goes down at the first place, moves through the others and goes up at the
/// last, each move seen by the program (a few steps each).
fn drag_through(h: &mut Harness<'static, App>, path: &[egui::Pos2]) {
    h.hover_at(path[0]);
    h.step();
    h.drag_at(path[0]);
    h.step();
    h.run_steps(2);
    for p in &path[1..path.len() - 1] {
        h.hover_at(*p);
        h.run_steps(2);
    }
    let last = *path.last().unwrap();
    h.hover_at(last);
    h.step();
    h.drop_at(last);
    h.run_steps(3);
}

/// A straight drag over the model from one place to another, in `n` moves.
fn drag_over(h: &mut Harness<'static, App>, from: [f64; 3], to: [f64; 3], n: usize) {
    let path: Vec<egui::Pos2> = (0..=n)
        .map(|i| {
            let f = i as f64 / n as f64;
            on_screen(h, [0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * f))
        })
        .collect();
    drag_through(h, &path);
}

/// Pull a slider (found by its name) to a place along its length: 0 is the left end, 1 the right.
fn pull_slider(h: &mut Harness<'static, App>, label: &str, fraction: f32) {
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, label)
        .rect();
    let from = r.left_center() + egui::vec2(4.0, 0.0);
    let to = egui::pos2(r.left() + 4.0 + (r.width() - 8.0) * fraction, r.center().y);
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.run_steps(3);
}

/// The evaluated shape: its volume and its vertices.
fn mesh(h: &Harness<'static, App>) -> (f64, Vec<[f64; 3]>) {
    let m = call(h, "sculpt.mesh", json!({"include_mesh": true}))["result"].clone();
    let pts = m["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [0, 1, 2].map(|k| p[k].as_f64().unwrap()))
        .collect();
    (m["volume"].as_f64().unwrap(), pts)
}

/// Something is said on the screen (the status bar may say it too).
fn said(h: &Harness<'static, App>, needle: &str) {
    assert!(
        h.query_all_by_label_contains(needle).count() >= 1,
        "nothing on the screen says `{needle}`"
    );
}

fn strokes(h: &Harness<'static, App>, layer: usize) -> u64 {
    list(h)["layers"][layer]["strokes"].as_u64().unwrap()
}

/// Wait until the commands of the drag are all done and the picture shows them.
fn drag_done(h: &mut Harness<'static, App>) {
    settle(h, "the drag", |a| {
        !a.shell.sculpt.stroking && a.shell.sculpt.idle()
    });
    h.run_steps(5);
    settle(h, "the skin", |a| a.shell.sculpt.idle());
    h.run_steps(5);
}

#[test]
fn a_drag_with_the_draw_brush_builds_up_the_top_and_one_undo_takes_all_of_it_back() {
    let mut h = plate();
    // a fine skin: the volume of a bump is then near what the formula gives
    h.state_mut().shell.sculpt.new_resolution = 48;
    made(&mut h);
    fit(&mut h);
    let v0 = list(&h)["volume"].as_f64().unwrap();
    // the plate is 60 x 40 x 30 (the skin is the plate)
    assert!((v0 - 60.0 * 40.0 * 30.0).abs() < 1.0, "{v0}");
    button(&mut h, SCULPT_TAB, "Draw");
    assert_eq!(
        h.state().shell.sculpt.brush,
        Some(sf_gui::sculptui::Brush::Draw)
    );
    // the brush panel: a radius and a depth, pulled on their sliders
    pull_slider(&mut h, "Radius", 0.15);
    pull_slider(&mut h, "Depth", 0.08);
    let (r, d) = (
        f64::from(h.state().shell.sculpt.radius),
        f64::from(h.state().shell.sculpt.depth),
    );
    assert!(r > 5.0 && r < 14.0 && d > 0.8, "{r} {d}");
    // from one side of the top to the other, along its middle
    drag_over(&mut h, [15.0, 20.0, 30.0], [45.0, 20.0, 30.0], 12);
    drag_done(&mut h);
    let n = strokes(&h, 0);
    assert!(n >= 3, "touches: {n}");
    // the first touch has the whole depth, the others a share of it (BUG-58: closer touches give
    // less each, so the build-up per millimetre is what touches 0.3 r apart with the whole depth
    // gave): the depths sent add up to d (1 + path / 0.3 r), less up to one touch of the end
    let depths: Vec<f64> = strokes_sent(&h)
        .iter()
        .map(|s| s["depth"].as_f64().unwrap())
        .collect();
    assert_eq!(depths.len() as u64, n);
    assert!((depths[0] - d).abs() < 1e-6, "{depths:?}");
    let total: f64 = depths.iter().sum();
    let path = on_top_path_mm();
    let most = d * (1.0 + path / (0.3 * r));
    // (the places picked climb over the bumps already made, so the way is a little longer)
    assert!(
        total <= 1.05 * most && total > most - 1.01 * d,
        "{total} of {most}: {depths:?}"
    );
    // each touch adds its depth * pi * r^2 / 3 on a flat top (the integral of (1 - (x/r)^2)^2 over
    // the disc)
    let want = total * std::f64::consts::PI * r * r / 3.0;
    let v1 = list(&h)["volume"].as_f64().unwrap();
    assert!(
        ((v1 - v0) - want).abs() < 0.04 * want,
        "added {} but the formula says {want} ({n} touches, {total} mm in all, radius {r})",
        v1 - v0
    );
    // the highest point is above the top by at least one touch and at most all of them
    let (_, pts) = mesh(&h);
    let top = pts.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    assert!(
        top > 30.0 + 0.9 * d && top < 30.0 + n as f64 * d + 1e-6,
        "{top}"
    );
    // and it is along the drag: y near 20, x between the ends
    let at = pts.iter().find(|p| p[2] == top).unwrap();
    assert!(
        (at[1] - 20.0).abs() < 4.0 && at[0] > 12.0 && at[0] < 48.0,
        "{at:?}"
    );
    // one Undo takes the whole drag back (it was one step)
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| a.shell.status == "Undone");
    quiet(&mut h);
    assert_eq!(strokes(&h, 0), 0);
    assert!((list(&h)["volume"].as_f64().unwrap() - v0).abs() < 1e-6);
}

/// The way the pointer goes over the top in the first drag test, along the skin: from x 15 to 45.
/// (The touches are laid along the places picked under the pointer, which are on the top.)
fn on_top_path_mm() -> f64 {
    30.0
}

/// One touch of the brush: the button goes down and up on the same place.
fn dab(h: &mut Harness<'static, App>, at: [f64; 3]) {
    let p = on_screen(h, at);
    h.hover_at(p);
    h.step();
    h.drag_at(p);
    h.step();
    // up again in the next frame: a held button over a skin that was rebuilt in the meantime picks
    // a new point (the floor of the dent just dug) and lays more touches towards it, so frames held
    // still made the number of touches depend on how fast the session answered (seen under load:
    // twice the dug volume). One dab is one touch.
    h.drop_at(p);
    h.run_steps(3);
    drag_done(h);
    // a touch of the brush is not a click on a face: nothing is picked
    assert!(
        h.state().shell.docs[0].selected.is_none(),
        "{:?}",
        h.state().shell.docs[0].selected
    );
}

fn parameter(h: &mut Harness<'static, App>, name: &str, value: f64) {
    type_in(h, &format!("{name} expression"), &format!("{value}"));
    h.key_press(egui::Key::Enter);
    settle(h, "the parameter", |a| {
        a.shell.docs[0]
            .params
            .iter()
            .any(|p| p.name == name && (p.value - value).abs() < 1e-9)
    });
    // the sculpt in the scene is of the new part
    settle(h, "the new skin", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.error.is_none())
    });
    h.run_steps(5);
    settle(h, "quiet", |a| a.shell.sculpt.idle());
    h.run_steps(5);
}

/// The highest vertices of the skin: their height, and the place of the highest.
fn peak(h: &Harness<'static, App>) -> (f64, [f64; 3]) {
    let (_, pts) = mesh(h);
    let top = pts
        .iter()
        .copied()
        .max_by(|a, b| a[2].total_cmp(&b[2]))
        .unwrap();
    (top[2], top)
}

/// A brush with a radius and a depth set the way the panel keeps them (state), to be exact.
fn brush(h: &mut Harness<'static, App>, label: &str, radius: f32, depth: f32) {
    button(h, SCULPT_TAB, label);
    h.state_mut().shell.sculpt.radius = radius;
    h.state_mut().shell.sculpt.depth = depth;
    h.run_steps(2);
}

#[test]
fn a_bump_follows_its_place_when_the_width_is_changed_in_the_parameter_table() {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 48;
    made(&mut h);
    fit(&mut h);
    brush(&mut h, "Draw", 8.0, 2.0);
    // one touch at x = 15 on the top (a quarter of the width)
    dab(&mut h, [15.0, 20.0, 30.0]);
    assert_eq!(strokes(&h, 0), 1);
    let (z0, at0) = peak(&h);
    let v0 = list(&h)["volume"].as_f64().unwrap() - 60.0 * 40.0 * 30.0;
    assert!(
        (at0[0] - 15.0).abs() < 1.5 && (at0[1] - 20.0).abs() < 1.5,
        "{at0:?}"
    );
    assert!(z0 > 31.9 && z0 < 32.001, "{z0}");
    // the bump is d pi r^2 / 3
    let want = 2.0 * std::f64::consts::PI * 64.0 / 3.0;
    assert!((v0 - want).abs() < 0.04 * want, "{v0} vs {want}");
    // the plate is made 90 wide in the table; the bump stays a quarter of the way along
    parameter(&mut h, "width", 90.0);
    let (z1, at1) = peak(&h);
    let new_x = 15.0 * 90.0 / 60.0;
    assert!(
        (at1[0] - new_x).abs() < 2.6 && (at1[1] - 20.0).abs() < 2.6,
        "{at1:?} should be near x = {new_x}"
    );
    // it keeps its depth, as the layer is set to Keep depth
    assert!((z1 - 32.0).abs() < 0.12, "{z1}");
    // and it is stretched along with the face: the bump is now 1.5 times as big
    let v1 = list(&h)["volume"].as_f64().unwrap() - 90.0 * 40.0 * 30.0;
    assert!(
        (v1 - 1.5 * v0).abs() < 0.06 * 1.5 * v0,
        "{v1} vs {}",
        1.5 * v0
    );
}

/// A bump of 2 mm on the top of the plate; the layer is put in a stretch mode (by the list in
/// the layers window, or left as it is) and the plate is made 45 high in the table. How high is
/// the bump above the new top?
fn bump_above_the_new_top(mode: Option<&str>) -> f64 {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 48;
    made(&mut h);
    fit(&mut h);
    brush(&mut h, "Draw", 8.0, 2.0);
    dab(&mut h, [30.0, 20.0, 30.0]);
    if let Some(m) = mode {
        button(&mut h, SCULPT_TAB, "Layers");
        choose(&mut h, "Stretch mode of Layer 1", m);
        settle(&mut h, "the mode", |a| {
            a.shell
                .sculpt
                .layer_row()
                .is_some_and(|l| l.mode.label() == m)
        });
        h.run_steps(5);
        // the shape does not jump when the mode is changed
        let (z, _) = peak(&h);
        assert!((z - 32.0).abs() < 0.01, "{m}: {z}");
    }
    parameter(&mut h, "height", 45.0);
    let (z, at) = peak(&h);
    assert!(
        (at[0] - 30.0).abs() < 2.0 && (at[1] - 20.0).abs() < 2.0,
        "{at:?}"
    );
    z - 45.0
}

#[test]
fn the_stretch_mode_of_a_layer_decides_how_high_the_bump_is_after_the_plate_gets_higher() {
    // Keep depth (the start): the bump is 2 mm above the new top
    let kept = bump_above_the_new_top(None);
    assert!((kept - 2.0).abs() < 0.05, "{kept}");
    // Keep proportions: it grows with the height, 45 / 30 times 2 mm
    let grown = bump_above_the_new_top(Some("Keep proportions"));
    assert!((grown - 2.0 * 45.0 / 30.0).abs() < 0.06, "{grown}");
    // Free: it is left as it was made, 2 mm
    let frozen = bump_above_the_new_top(Some("Free"));
    assert!((frozen - 2.0).abs() < 0.05, "{frozen}");
}

#[test]
fn the_heat_map_is_hot_on_the_sides_that_were_stretched_and_cold_on_the_top() {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 24;
    made(&mut h);
    fit(&mut h);
    // before anything is stretched the whole skin is cold
    {
        let v = &h.state().shell.docs[0].sculpts[0];
        assert!(
            v.heat.iter().all(|x| (*x - 1.0).abs() < 1e-3),
            "cold at the start"
        );
    }
    // the heat map is switched on from the ribbon
    button(&mut h, SCULPT_TAB, "Heat map");
    assert!(h.state().shell.sculpt.heat);
    // the plate gets 45 high (from 30): its sides are stretched by 45 / 30 along Z
    parameter(&mut h, "height", 45.0);
    h.run_steps(5);
    let ratio = 45.0 / 30.0;
    let v = h.state().shell.docs[0].sculpts[0].clone();
    let mut top = Vec::new();
    let mut side = Vec::new();
    for (k, p) in v.positions.iter().enumerate() {
        let z = f64::from(p[2]);
        let (x, y) = (f64::from(p[0]), f64::from(p[1]));
        let inside_xy = x > 1.0 && x < 59.0 && y > 1.0 && y < 39.0;
        if (z - 45.0).abs() < 1e-3 && inside_xy {
            top.push(f64::from(v.heat[k]));
        }
        // the middle of the front face (y = 0), clear of the edges
        if y.abs() < 1e-3 && z > 5.0 && z < 40.0 && x > 5.0 && x < 55.0 {
            side.push(f64::from(v.heat[k]));
        }
    }
    assert!(
        top.len() > 50 && side.len() > 50,
        "{} {}",
        top.len(),
        side.len()
    );
    for t in &top {
        assert!((t - 1.0).abs() < 1e-3, "top is cold: {t}");
    }
    for s in &side {
        assert!(
            (s - ratio).abs() < 0.02,
            "a side is stretched {ratio} times: {s}"
        );
    }
    // the colours: cold blue, hot red, from the one function the view paints with
    let cold = sf_gui::sculptview::heat_colour(1.0, 2.0);
    let hot = sf_gui::sculptview::heat_colour(ratio, ratio);
    assert!(cold[2] > cold[0] && hot[0] > hot[2], "{cold:?} {hot:?}");
    // the view paints triangles (those that face the eye), and has a legend a reader can find
    assert!(
        h.state().shell.sculpt.painted_heat > 100,
        "{}",
        h.state().shell.sculpt.painted_heat
    );
    h.get_by_label_contains("Heat map legend");
    // every painted triangle is one flat colour, and only the two colours of the plate occur
    // (cold on the top and ends, 1.5 times on the stretched sides; the scale ends at 2): no
    // blend between them across a triangle
    {
        fn walk(s: &egui::Shape, out: &mut Vec<egui::Mesh>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                egui::Shape::Mesh(m) => out.push((**m).clone()),
                _ => {}
            }
        }
        let paint = |r: u8, g: u8, b: u8| egui::Color32::from_rgba_unmultiplied(r, g, b, 170);
        let [cr, cg, cb] = sf_gui::sculptview::heat_colour(1.0, 2.0);
        let [sr, sg, sb] = sf_gui::sculptview::heat_colour(1.5, 2.0);
        let (cold, warm) = (paint(cr, cg, cb), paint(sr, sg, sb));
        let mut meshes = Vec::new();
        for c in &h.output().shapes {
            walk(&c.shape, &mut meshes);
        }
        let heat_meshes: Vec<_> = meshes
            .iter()
            .filter(|m| {
                m.vertices
                    .iter()
                    .any(|v| v.color == cold || v.color == warm)
            })
            .collect();
        assert!(!heat_meshes.is_empty(), "the heat map is painted");
        let (mut n_cold, mut n_warm) = (0, 0);
        for m in heat_meshes {
            for t in m.indices.chunks(3) {
                let c = m.vertices[t[0] as usize].color;
                assert!(
                    t.iter().all(|i| m.vertices[*i as usize].color == c),
                    "a triangle is one colour"
                );
                assert!(
                    c == cold || c == warm,
                    "only the two colours of the plate: {c:?}"
                );
                if c == cold {
                    n_cold += 1;
                } else {
                    n_warm += 1;
                }
            }
        }
        assert!(n_cold > 10 && n_warm > 10, "{n_cold} cold, {n_warm} warm");
    }
    // the legend ends at 2 times (the top of the scale is never below 2)
    h.get_by_label_contains("stretched 2.0 times or more");
    // the skin is shown in place of the body it hangs on: still one body, with the skin's triangles
    let doc = &h.state().shell.docs[0];
    assert_eq!(doc.bodies.len(), 1);
    let drawn: usize = doc.bodies[0]
        .faces
        .iter()
        .flatten()
        .map(|f| f.triangle_count())
        .sum();
    assert_eq!(drawn, doc.sculpts[0].triangles.len());
    // switched off again, nothing is painted
    button(&mut h, SCULPT_TAB, "Heat map");
    h.run_steps(3);
    assert!(!h.state().shell.sculpt.heat);
    assert_eq!(h.state().shell.sculpt.painted_heat, 0);
}

/// How rough the top is inside a rectangle: the variance of the height of the skin there.
fn roughness(h: &Harness<'static, App>, x: (f64, f64), y: (f64, f64)) -> f64 {
    let (_, pts) = mesh(h);
    let zs: Vec<f64> = pts
        .iter()
        .filter(|p| p[2] > 29.5 && p[0] > x.0 && p[0] < x.1 && p[1] > y.0 && p[1] < y.1)
        .map(|p| p[2])
        .collect();
    assert!(zs.len() > 100, "{}", zs.len());
    let mean = zs.iter().sum::<f64>() / zs.len() as f64;
    zs.iter().map(|z| (z - mean).powi(2)).sum::<f64>() / zs.len() as f64
}

#[test]
fn the_smooth_brush_takes_the_roughness_out_of_a_rough_top_and_keeps_its_volume_near() {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 48;
    made(&mut h);
    fit(&mut h);
    brush(&mut h, "Draw", 3.0, 1.5);
    // a handful of touches that make a rough patch
    for p in [
        [22.0, 14.0],
        [27.0, 18.0],
        [32.0, 14.0],
        [37.0, 19.0],
        [30.0, 24.0],
        [24.0, 23.0],
    ] {
        dab(&mut h, [p[0], p[1], 30.0]);
    }
    let region = ((16.0, 44.0), (8.0, 30.0));
    let rough = roughness(&h, region.0, region.1);
    let v_rough = list(&h)["volume"].as_f64().unwrap();
    // smooth over the patch, across and back, with a wide soft brush
    brush(&mut h, "Smooth", 10.0, 1.0);
    // Smooth has no depth to set (Draw and Inflate have)
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Slider, "Depth")
            .is_none()
    );
    for _ in 0..2 {
        drag_over(&mut h, [20.0, 16.0, 30.0], [40.0, 22.0, 30.0], 8);
        drag_done(&mut h);
        drag_over(&mut h, [40.0, 16.0, 30.0], [20.0, 22.0, 30.0], 8);
        drag_done(&mut h);
    }
    let smooth = roughness(&h, region.0, region.1);
    assert!(
        smooth < 0.6 * rough,
        "rougher than wanted: {smooth} against {rough}"
    );
    // smoothing moves material about; it does not add or take much away
    let bumps = v_rough - 60.0 * 40.0 * 30.0;
    let v_smooth = list(&h)["volume"].as_f64().unwrap();
    assert!(
        (v_smooth - v_rough).abs() < 0.15 * bumps,
        "{v_smooth} vs {v_rough}"
    );
}

#[test]
fn symmetry_and_the_radial_count_repeat_a_touch_at_the_mirror_places() {
    let d = 2.0_f64;
    let r = 8.0_f64;
    let one = d * std::f64::consts::PI * r * r / 3.0;
    let bump_at = |h: &Harness<'static, App>, x: f64, y: f64| -> f64 {
        // the highest vertex within a few mm of the place
        let (_, pts) = mesh(h);
        pts.iter()
            .filter(|p| (p[0] - x).hypot(p[1] - y) < 2.5)
            .map(|p| p[2])
            .fold(f64::MIN, f64::max)
            - 30.0
    };
    // the mirror about x = 30 (the middle of the plate)
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 48;
    made(&mut h);
    fit(&mut h);
    brush(&mut h, "Draw", r as f32, d as f32);
    h.get_by_label("Symmetry X").click();
    h.run_steps(3);
    assert!(h.state().shell.sculpt.symmetry[0]);
    dab(&mut h, [15.0, 12.0, 30.0]);
    assert!(bump_at(&h, 15.0, 12.0) > 0.97 * d, "the touched place");
    assert!(bump_at(&h, 45.0, 12.0) > 0.97 * d, "the mirror place");
    assert!(bump_at(&h, 15.0, 28.0) < 1e-6 && bump_at(&h, 30.0, 12.0) < 1e-6);
    let added = list(&h)["volume"].as_f64().unwrap() - 72000.0;
    assert!(
        (added - 2.0 * one).abs() < 0.04 * 2.0 * one,
        "{added} vs {}",
        2.0 * one
    );
    // x and y together: four places
    h.get_by_label("Symmetry Y").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.sculpt.symmetry, [true, true, false]);
    // (the second touch lands on the bump of the first, which is a little nearer the eye, so
    // it is a little off the place aimed at: the places are looked at with that much room)
    dab(&mut h, [15.0, 12.0, 30.0]);
    for (x, y) in [(15.0, 28.0), (45.0, 28.0)] {
        assert!(bump_at(&h, x, y) > 0.7 * d, "({x}, {y})");
    }
    // a radial count of two turns the touch half a turn about the vertical axis of the middle
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 48;
    made(&mut h);
    fit(&mut h);
    brush(&mut h, "Draw", r as f32, d as f32);
    h.state_mut().shell.sculpt.radial = 2;
    dab(&mut h, [15.0, 12.0, 30.0]);
    assert!(
        bump_at(&h, 45.0, 28.0) > 0.97 * d,
        "half a turn about (30, 20)"
    );
    assert!(bump_at(&h, 45.0, 12.0) < 1e-6, "not the mirror place");
    let added = list(&h)["volume"].as_f64().unwrap() - 72000.0;
    assert!((added - 2.0 * one).abs() < 0.04 * 2.0 * one, "{added}");
}

#[test]
fn offsets_on_a_face_that_goes_away_are_loose_and_the_window_reattaches_or_deletes_them() {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 40;
    // a hole through the plate, and then the sculpt; a touch on the wall of the hole
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 40, "origin": ["width / 2", 20, 0], "operation": "cut"}),
    );
    settle(&mut h, "the hole", |a| a.shell.docs[0].features.len() == 2);
    made(&mut h);
    let r = call(
        &h,
        "sculpt.stroke",
        json!({"layer": "Layer 1", "at_point": [35, 20, 15], "radius": 3, "depth": 1}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the touch", |a| {
        a.shell.docs[0].sculpts[0]
            .layers
            .first()
            .is_some_and(|l| l.strokes == 1)
    });
    assert!(h.state().shell.docs[0].sculpts[0].loose.is_empty());
    // the hole is taken out again: its wall is gone, and the offsets on it are loose
    call(&h, "feature.suppress", json!({"feature": 2}));
    settle(&mut h, "the loose offsets", |a| {
        !a.shell.docs[0].sculpts[0].loose.is_empty()
    });
    let n = h.state().shell.docs[0].sculpts[0].loose.len();
    assert!(n >= 3, "{n}");
    button(&mut h, SCULPT_TAB, "Loose anchors");
    h.get_by_label_contains(&format!("{n} loose anchor"));
    h.get_by_label("Loose anchor 1");
    // one is picked and moved onto the part: one less is loose, and the rest is
    h.get_by_label("Loose anchor 1").click();
    h.run_steps(3);
    press(&mut h, "Reattach");
    settle(&mut h, "one less", |a| {
        a.shell.docs[0].sculpts[0].loose.len() < n
    });
    quiet(&mut h);
    let left = h.state().shell.docs[0].sculpts[0].loose.len();
    assert_eq!(left, n - 1, "one anchor was moved");
    // the rest is deleted with the button; the list is empty and the shape is the plate again
    press(&mut h, "Delete anchors");
    settle(&mut h, "none loose", |a| {
        a.shell.docs[0].sculpts[0].loose.is_empty()
    });
    quiet(&mut h);
    h.get_by_label("No loose anchors.");
    assert_eq!(list(&h)["layers"][0]["loose"], 0);
    // undo brings the loose anchors back (deleting was one step)
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the anchors are back", |a| {
        a.shell.docs[0].sculpts[0].loose.len() == left
    });
}

// ------------------------------------------------------------------ health and export

/// The box for the name in the file dialog: the one that holds the name it offers (the windows
/// of the tab have boxes of their own, which come after it).
fn name_box<'a>(h: &'a Harness<'static, App>) -> egui_kittest::Node<'a> {
    h.query_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| {
            n.accesskit_node()
                .value()
                .is_some_and(|v| v.starts_with("Plate."))
        })
        .expect("a box for the name")
}

/// Save through the file dialog under this name.
fn save_as(h: &mut Harness<'static, App>, file: &str) {
    h.run_steps(8);
    // the dialog offers a name with the ending of the format
    let want = format!("Plate.{}", file.rsplit('.').next().unwrap());
    assert_eq!(
        name_box(h).accesskit_node().value().as_deref(),
        Some(want.as_str())
    );
    name_box(h).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    name_box(h).type_text(file);
    h.run_steps(2);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Save")
        .last()
        .unwrap()
        .click();
    h.run_steps(10);
}

/// The triangles of a binary STL, read here: 80 bytes of header, a count, then 50 bytes each.
fn stl_triangles(bytes: &[u8]) -> Vec<[[f64; 3]; 3]> {
    let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), 84 + 50 * n, "the size of a binary STL");
    let f = |o: usize| f64::from(f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()));
    (0..n)
        .map(|t| {
            let base = 84 + 50 * t + 12;
            [0, 1, 2].map(|v| [0, 1, 2].map(|c| f(base + 12 * v + 4 * c)))
        })
        .collect()
}

fn signed_volume(tris: &[[[f64; 3]; 3]]) -> f64 {
    tris.iter()
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

#[test]
fn the_health_check_is_a_table_and_the_shape_is_exported_as_stl_through_the_file_dialog_and_read_back()
 {
    let mut h = plate_in(false);
    h.state_mut().shell.sculpt.new_resolution = 24;
    made(&mut h);
    fit(&mut h);
    brush(&mut h, "Draw", 8.0, 2.0);
    dab(&mut h, [30.0, 20.0, 30.0]);
    let dir = std::env::temp_dir().join(format!("sf-sculpt-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().shell.last_folder = Some(dir.clone());
    // the check
    button(&mut h, SCULPT_TAB, "Health & Export");
    press(&mut h, "Run check");
    settle(&mut h, "the check", |a| a.shell.sculpt.health.is_some());
    h.run_steps(3);
    h.get_by_label("Watertight");
    h.get_by_label("Thinnest wall (mm)");
    let hl = h.state().shell.sculpt.health.clone().unwrap();
    // the limits typed in the window (1.2 and 45) are the ones the check used
    assert_eq!(hl["wall_thickness"]["limit"], json!(1.2));
    assert_eq!(hl["overhang"]["max_angle_deg"], json!(45.0));
    assert_eq!(hl["health"]["watertight"], json!(true));
    assert_eq!(hl["printable"], json!(true));
    // the thinnest wall is the plate's 30 mm... or its 40 mm: well above 1.2 mm
    assert!(hl["wall_thickness"]["min"].as_f64().unwrap() > 20.0, "{hl}");
    // a flat ceiling is an overhang at 45 degrees: the underside of the plate lies on the bed,
    // so only the faces that lean out count (here none do on the plate itself, the bump leans in)
    assert_eq!(hl["overhang"]["triangles"], json!(0));
    // export as STL
    press(&mut h, "Export STL");
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportStl)
    );
    save_as(&mut h, "skin.stl");
    let file = dir.join("skin.stl");
    settle(&mut h, "the file", |_| file.exists());
    assert!(h.state().shell.picking.is_none(), "the dialog closes");
    settle(&mut h, "the note", |a| a.shell.sculpt.exported.is_some());
    h.run_steps(3);
    assert!(
        h.state().shell.status.starts_with("Wrote"),
        "{}",
        h.state().shell.status
    );
    assert!(h.query_all_by_label_contains("Wrote").count() >= 1);
    // read back: the volume of the triangles is the volume the program says, the box is the plate's
    let tris = stl_triangles(&std::fs::read(&file).unwrap());
    let want = list(&h)["volume"].as_f64().unwrap();
    let got = signed_volume(&tris);
    assert!((got - want).abs() < 1e-3 * want, "{got} vs {want}");
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for t in &tris {
        for v in t {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
    }
    for k in 0..3 {
        assert!(lo[k].abs() < 1e-3, "{lo:?}");
    }
    assert!(
        (hi[0] - 60.0).abs() < 1e-3 && (hi[1] - 40.0).abs() < 1e-3,
        "{hi:?}"
    );
    assert!((hi[2] - 32.0).abs() < 0.1, "the top of the bump: {hi:?}");
    // the other formats are written too
    for (label, name, magic) in [
        ("Export 3MF", "skin.3mf", &b"PK"[..]),
        ("Export GLB", "skin.glb", &b"glTF"[..]),
        ("Export OBJ", "skin.obj", &b"#"[..]),
    ] {
        h.run_steps(10);
        press(&mut h, label);
        save_as(&mut h, name);
        let f = dir.join(name);
        settle(&mut h, name, |_| f.exists());
        let bytes = std::fs::read(&f).unwrap();
        assert!(bytes.starts_with(magic), "{name}");
        settle(&mut h, "quiet", |a| a.shell.sculpt.idle());
    }
}

// ------------------------------------------------------------------ the frame and the trouble

#[test]
fn a_box_frame_is_made_in_the_window_and_resized_and_the_stretch_is_told() {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 32;
    // a box frame of 40 x 30 x 20 in place of the plate
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    choose(&mut h, "Skin frame", "A box");
    type_in(&mut h, "Frame Width (X)", "40");
    type_in(&mut h, "Frame Depth (Y)", "30");
    type_in(&mut h, "Frame Height (Z)", "20");
    press(&mut h, "Create");
    settle(&mut h, "the sculpt", |a| !a.shell.sculpt.sculpts.is_empty());
    quiet(&mut h);
    let s = &h.state().shell.sculpt.sculpts[0];
    assert_eq!(s.shape(), "box");
    let v0 = list(&h)["volume"].as_f64().unwrap();
    assert!((v0 - 40.0 * 30.0 * 20.0).abs() < 1e-6, "{v0}");
    // a bump on the layer made with the sculpt
    call(
        &h,
        "sculpt.stroke",
        json!({"layer": "Layer 1", "centre": [0.5, 0.5, 1.0], "radius": 6, "depth": 2}),
    );
    // resize in the window: the width goes from 40 to 100
    button(&mut h, SCULPT_TAB, "Resize frame");
    // the window asks for the sizes of the frame and shows them
    settle(&mut h, "the sizes", |a| {
        a.shell
            .sculpt
            .frames
            .values()
            .any(|f| f["width"] == json!(40.0))
    });
    h.run_steps(3);
    assert_eq!(
        h.state()
            .shell
            .sculpt
            .sizes
            .get("height")
            .map(String::as_str),
        Some("20")
    );
    type_in(&mut h, "Width (X)", "100");
    press(&mut h, "Apply sizes");
    settle(&mut h, "the stretch", |a| {
        a.shell.sculpt.last_stretch.is_some()
    });
    quiet(&mut h);
    let (max, above, total) = h.state().shell.sculpt.last_stretch.unwrap();
    // edges along X are 100 / 40 times as long
    assert!((max - 2.5).abs() < 0.05, "{max}");
    assert!(above > 0 && above <= total);
    said(&h, "stretched up to 2.50x");
    let (_, pts) = mesh(&h);
    let xs = pts.iter().map(|p| p[0]);
    let width = xs.clone().fold(f64::MIN, f64::max) - xs.fold(f64::MAX, f64::min);
    assert!((width - 100.0).abs() < 1e-6, "{width}");
    // the other sizes are what they were
    assert_eq!(list(&h)["frame"]["depth"], json!(30.0));
    // the limit of the stretch is the one in the window: above 2.5 nothing counts as stretched
    h.state_mut().shell.sculpt.threshold = 2.6;
    type_in(&mut h, "Width (X)", "250");
    press(&mut h, "Apply sizes");
    settle(&mut h, "the second stretch", |a| {
        a.shell
            .sculpt
            .last_stretch
            .is_some_and(|(m, _, _)| m > 2.4 && m < 2.6)
    });
    quiet(&mut h);
    let (_, above, _) = h.state().shell.sculpt.last_stretch.unwrap();
    assert_eq!(above, 0, "no place is stretched past 2.6 times");
    // a size that is not a number is told at once, one below zero is refused by the command
    type_in(&mut h, "Width (X)", "wide");
    press(&mut h, "Apply sizes");
    said(&h, "type a number");
    type_in(&mut h, "Width (X)", "-5");
    press(&mut h, "Apply sizes");
    settle(&mut h, "the trouble", |a| {
        a.shell
            .sculpt
            .errors
            .contains_key(&sf_gui::sculptui::Where::Frame)
    });
    h.run_steps(3);
    said(&h, "above zero");
    assert_eq!(
        list(&h)["frame"]["width"],
        json!(250.0),
        "nothing was changed"
    );
}

#[test]
fn wrong_input_in_the_windows_is_answered_in_english_in_the_window() {
    let mut h = plate();
    made(&mut h);
    // a sculpt with the same name
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    press(&mut h, "Create");
    settle(&mut h, "the trouble", |a| {
        a.shell
            .sculpt
            .errors
            .contains_key(&sf_gui::sculptui::Where::Create)
    });
    h.run_steps(3);
    said(&h, "already exists");
    // a size that is not a number
    choose(&mut h, "Skin frame", "A sphere");
    type_in(&mut h, "Frame Radius", "wide");
    press(&mut h, "Create");
    said(&h, "type a number");
    press(&mut h, "Cancel");
    // layers: a name that is taken
    button(&mut h, SCULPT_TAB, "Layers");
    type_in(&mut h, "New layer name", "ridges");
    press(&mut h, "Add layer");
    settle(&mut h, "the layer", |a| {
        a.shell.sculpt.sculpt().is_some_and(|s| s.layers.len() == 2)
    });
    quiet(&mut h);
    type_in(&mut h, "Layer new name", "Layer 1");
    press(&mut h, "Rename layer");
    settle(&mut h, "the trouble", |a| {
        a.shell
            .sculpt
            .errors
            .contains_key(&sf_gui::sculptui::Where::Layers)
    });
    h.run_steps(3);
    let e = h.state().shell.sculpt.errors[&sf_gui::sculptui::Where::Layers].clone();
    assert!(e.contains("Layer 1"), "{e}");
    said(&h, &e);
    // the health limits that are not numbers
    button(&mut h, SCULPT_TAB, "Health & Export");
    type_in(&mut h, "Wall limit", "thin");
    press(&mut h, "Run check");
    said(&h, "must be numbers");
    // a limit that is wrong for the command (an overhang of 120 degrees) is told by the command
    type_in(&mut h, "Wall limit", "1.2");
    type_in(&mut h, "Overhang limit", "120");
    press(&mut h, "Run check");
    settle(&mut h, "the answer", |a| {
        a.shell
            .sculpt
            .errors
            .contains_key(&sf_gui::sculptui::Where::Health)
    });
    h.run_steps(3);
    said(&h, "from 0 to 90");
}

// ------------------------------------------------------------------ layers

#[test]
fn a_layer_is_hidden_weighted_renamed_and_deleted_from_the_window_and_the_shape_follows() {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 48;
    made(&mut h);
    fit(&mut h);
    brush(&mut h, "Draw", 8.0, 2.0);
    dab(&mut h, [30.0, 20.0, 30.0]);
    let base = 60.0 * 40.0 * 30.0;
    let bump = list(&h)["volume"].as_f64().unwrap() - base;
    assert!(bump > 100.0, "{bump}");
    button(&mut h, SCULPT_TAB, "Layers");
    // the eye: hidden, the shape is the plate; shown, the bump is back
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show layer Layer 1")
        .click();
    settle(&mut h, "hidden", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| s.layers.first().is_some_and(|l| !l.visible))
    });
    quiet(&mut h);
    assert!((list(&h)["volume"].as_f64().unwrap() - base).abs() < 1e-6);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show layer Layer 1")
        .click();
    settle(&mut h, "shown", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| s.layers.first().is_some_and(|l| l.visible))
    });
    quiet(&mut h);
    assert!((list(&h)["volume"].as_f64().unwrap() - base - bump).abs() < 1e-6);
    // the weight slider: pulled to a place along its length; the bump is that part of itself
    pull_slider(&mut h, "Weight of Layer 1", 0.5);
    settle(&mut h, "the weight", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| s.layers.first().is_some_and(|l| l.weight < 0.99))
    });
    quiet(&mut h);
    let w = h.state().shell.sculpt.sculpt().unwrap().layers[0].weight;
    assert!(w > 0.35 && w < 0.65, "{w}");
    let weighted = list(&h)["volume"].as_f64().unwrap() - base;
    assert!(
        (weighted - w * bump).abs() < 0.01 * bump,
        "{weighted} vs {}",
        w * bump
    );
    // a name, and a layer more
    type_in(&mut h, "Layer new name", "dents");
    press(&mut h, "Rename layer");
    settle(&mut h, "renamed", |a| {
        a.shell
            .sculpt
            .sculpt()
            .is_some_and(|s| s.layers.first().is_some_and(|l| l.name == "dents"))
    });
    quiet(&mut h);
    h.get_by_label("Layer dents");
    assert_eq!(h.state().shell.sculpt.layer.as_deref(), Some("dents"));
    // two layers more; each new one is the one strokes go on
    for (name, count) in [("ridges", 2), ("folds", 3)] {
        type_in(&mut h, "New layer name", name);
        press(&mut h, "Add layer");
        settle(&mut h, name, |a| {
            a.shell.sculpt.layer.as_deref() == Some(name)
                && a.shell
                    .sculpt
                    .sculpt()
                    .is_some_and(|s| s.layers.len() == count)
        });
        quiet(&mut h);
    }
    assert_eq!(h.state().shell.sculpt.sculpt().unwrap().layers.len(), 3);
    // deleting the picked layer takes the bump away; the top layer left is picked; Undo gives it back
    h.get_by_label("Layer dents").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.sculpt.layer.as_deref(), Some("dents"));
    press(&mut h, "Delete layer");
    settle(&mut h, "deleted", |a| {
        a.shell.sculpt.sculpt().is_some_and(|s| s.layers.len() == 2)
    });
    quiet(&mut h);
    assert!((list(&h)["volume"].as_f64().unwrap() - base).abs() < 1e-6);
    assert_eq!(h.state().shell.sculpt.layer.as_deref(), Some("folds"));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "back", |a| {
        a.shell.sculpt.sculpt().is_some_and(|s| s.layers.len() == 3)
    });
    quiet(&mut h);
    assert!((list(&h)["volume"].as_f64().unwrap() - base - weighted).abs() < 1e-6);
    // the last layer of all: deleting it leaves the window saying there are none
    for (k, name) in ["dents", "ridges", "folds"].into_iter().enumerate() {
        h.get_by_label(&format!("Layer {name}")).click();
        h.run_steps(3);
        press(&mut h, "Delete layer");
        // wait for this deletion before the next click: a press that comes while the window is
        // still showing the old list can be lost, and the test then waits for a layer for ever
        let left = 2 - k;
        settle(&mut h, "one layer fewer", |a| {
            a.shell
                .sculpt
                .sculpt()
                .is_some_and(|s| s.layers.len() == left)
        });
        quiet(&mut h);
    }
    settle(&mut h, "none left", |a| {
        a.shell.sculpt.sculpt().is_some_and(|s| s.layers.is_empty())
    });
    h.get_by_label_contains("No layers yet");
}

// ------------------------------------------------------------------ the other brushes

fn plate_with_sculpt(res: u32) -> Harness<'static, App> {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = res;
    made(&mut h);
    fit(&mut h);
    h
}

const BASE: f64 = 60.0 * 40.0 * 30.0;

fn extra_volume(h: &Harness<'static, App>) -> f64 {
    list(h)["volume"].as_f64().unwrap() - BASE
}

#[test]
fn cut_in_digs_and_inflate_swells_by_the_same_formula_as_draw() {
    let (d, r) = (2.0_f64, 8.0_f64);
    let one = d * std::f64::consts::PI * r * r / 3.0;
    // Cut in: the tick box makes the depth negative
    let mut h = plate_with_sculpt(48);
    brush(&mut h, "Draw", r as f32, d as f32);
    h.get_by_label("Cut in").click();
    h.run_steps(3);
    assert!(h.state().shell.sculpt.cut_in);
    dab(&mut h, [30.0, 20.0, 30.0]);
    let dug = extra_volume(&h);
    assert!(
        (dug + one).abs() < 0.04 * one,
        "dug {dug}, the formula says {}",
        -one
    );
    let (_, pts) = mesh(&h);
    let low = pts.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    assert!(
        low < 0.0 && low > -1e-9 || (low - 0.0).abs() < 1e-9,
        "the bottom is untouched: {low}"
    );
    let top_low = pts
        .iter()
        .filter(|p| p[2] > 25.0 && p[0] > 20.0 && p[0] < 40.0 && p[1] > 10.0 && p[1] < 30.0)
        .map(|p| p[2])
        .fold(f64::MAX, f64::min);
    assert!(
        (top_low - (30.0 - d)).abs() < 0.05,
        "the dent is {d} deep: {top_low}"
    );
    // Inflate: along the normals of the skin; on a flat top that is the same bump as Draw
    let mut h = plate_with_sculpt(48);
    brush(&mut h, "Inflate", r as f32, d as f32);
    // Inflate has a depth like Draw; Smooth has none
    h.get_by_role_and_label(egui::accesskit::Role::Slider, "Depth");
    dab(&mut h, [30.0, 20.0, 30.0]);
    let swollen = extra_volume(&h);
    assert!(
        (swollen - one).abs() < 0.06 * one,
        "swollen {swollen}, the formula says {one}"
    );
}

#[test]
fn grab_pulls_the_bump_along_and_flatten_levels_it() {
    let (d, r) = (3.0_f64, 8.0_f64);
    let mut h = plate_with_sculpt(48);
    brush(&mut h, "Draw", r as f32, d as f32);
    dab(&mut h, [22.0, 20.0, 30.0]);
    let (z0, at0) = peak(&h);
    assert!((at0[0] - 22.0).abs() < 1.5 && z0 > 32.9, "{at0:?} {z0}");
    let v_bump = extra_volume(&h);
    // Grab: from the bump to the right; the top of it follows the mouse part of the way. A grab
    // moves in the plane of the view (BUG-54), so the plate is seen from straight above: that
    // plane is then the plate's, and the drag is along it
    {
        let cam = &mut h.state_mut().shell.docs[0].camera;
        cam.towards = [0.0, 0.0, 1.0];
        cam.up = [0.0, 1.0, 0.0];
    }
    h.run_steps(3);
    brush(&mut h, "Grab", 10.0, 1.0);
    drag_over(&mut h, [22.0, 20.0, 33.0], [38.0, 20.0, 30.0], 10);
    drag_done(&mut h);
    let (_, at1) = peak(&h);
    assert!(
        at1[0] > at0[0] + 1.0,
        "the top moved from x = {} to {}",
        at0[0],
        at1[0]
    );
    assert!(
        (at1[1] - at0[1]).abs() < 3.0,
        "and not sideways: {at0:?} {at1:?}"
    );
    // the drag is along the plate, so the bump is not dug into the plate or pushed far above it
    let after_grab = extra_volume(&h);
    assert!(
        after_grab > 0.4 * v_bump && after_grab < 2.5 * v_bump,
        "{after_grab} vs {v_bump}"
    );
    // Flatten over where it ended up takes the top down
    let z_before = peak(&h).0;
    brush(&mut h, "Flatten", 14.0, 1.0);
    // (aimed over the top of the bump, as a person does: points at the plate's height under
    // the bump land where the ray from the eye meets the bump, which hangs on the camera)
    drag_over(
        &mut h,
        [at1[0] - 8.0, at1[1], z_before],
        [at1[0] + 8.0, at1[1], z_before],
        8,
    );
    drag_done(&mut h);
    let z_after = peak(&h).0;
    assert!(
        z_after < z_before - 0.3,
        "levelled: {z_before} to {z_after}"
    );
    assert!(
        extra_volume(&h) < after_grab,
        "levelling takes material off"
    );
}

#[test]
fn a_mask_protects_and_the_brush_leaves_it_alone_until_the_mask_is_cleared() {
    let (d, r) = (2.0_f64, 8.0_f64);
    let one = d * std::f64::consts::PI * r * r / 3.0;
    let mut h = plate_with_sculpt(48);
    // paint the mask on the middle of the top
    brush(&mut h, "Mask", 10.0, 1.0);
    dab(&mut h, [30.0, 20.0, 30.0]);
    settle(&mut h, "the mask", |a| {
        a.shell.docs[0].sculpts[0]
            .layers
            .first()
            .is_some_and(|l| l.masked > 20)
    });
    h.run_steps(3);
    let masked = h.state().shell.docs[0].sculpts[0].layers[0].masked;
    assert!(
        h.state().shell.sculpt.painted_mask > 20,
        "the mask is painted dark"
    );
    assert!(masked < 1000, "only a circle of the top: {masked}");
    // a Draw touch in the middle of the masked circle does nothing
    brush(&mut h, "Draw", r as f32, d as f32);
    dab(&mut h, [30.0, 20.0, 30.0]);
    assert!(extra_volume(&h).abs() < 0.02 * one, "{}", extra_volume(&h));
    // clear the mask (the button of the Mask brush) and the same touch builds the bump
    button(&mut h, SCULPT_TAB, "Mask");
    press(&mut h, "Clear mask");
    quiet(&mut h);
    settle(&mut h, "cleared", |a| {
        a.shell.docs[0].sculpts[0]
            .layers
            .first()
            .is_some_and(|l| l.masked == 0)
    });
    brush(&mut h, "Draw", r as f32, d as f32);
    dab(&mut h, [30.0, 20.0, 30.0]);
    assert!(
        (extra_volume(&h) - one).abs() < 0.04 * one,
        "{}",
        extra_volume(&h)
    );
    // Cut in with the Mask brush frees places again: protect, then free with the same circle
    brush(&mut h, "Mask", 10.0, 1.0);
    dab(&mut h, [30.0, 20.0, 30.0]);
    settle(&mut h, "the mask", |a| {
        a.shell.docs[0].sculpts[0]
            .layers
            .first()
            .is_some_and(|l| l.masked > 20)
    });
    h.get_by_label("Cut in").click();
    h.run_steps(3);
    dab(&mut h, [30.0, 20.0, 30.0]);
    settle(&mut h, "freed", |a| {
        a.shell.docs[0].sculpts[0]
            .layers
            .first()
            .is_some_and(|l| l.masked == 0)
    });
}

#[test]
fn pinch_gathers_a_bump_towards_the_middle_of_the_brush() {
    let mut h = plate_with_sculpt(48);
    brush(&mut h, "Draw", 10.0, 2.0);
    dab(&mut h, [30.0, 20.0, 30.0]);
    // how far from the middle of the bump its raised vertices are, on average
    let spread = |h: &Harness<'static, App>| -> f64 {
        let up: Vec<[f64; 3]> = mesh(h).1.into_iter().filter(|p| p[2] > 30.3).collect();
        assert!(up.len() > 50);
        up.iter()
            .map(|p| (p[0] - 30.0).hypot(p[1] - 20.0))
            .sum::<f64>()
            / up.len() as f64
    };
    let before = spread(&h);
    let v0 = extra_volume(&h);
    brush(&mut h, "Pinch", 14.0, 1.0);
    dab(&mut h, [30.0, 20.0, 32.0]);
    let after = spread(&h);
    // the raised vertices are drawn in towards the middle: the bump is as high as before, on a
    // smaller patch, so there is less of it
    assert!(after < before - 0.1, "{after} against {before}");
    assert!((peak(&h).0 - 32.0).abs() < 0.1, "{}", peak(&h).0);
    assert!(extra_volume(&h) < 0.9 * v0, "{} vs {v0}", extra_volume(&h));
}

// ------------------------------------------------------------------ stretch, re-bake, retarget

#[test]
fn stretched_areas_are_listed_with_a_limit_and_re_bake_all_makes_the_new_size_the_truth() {
    let mut h = plate_with_sculpt(24);
    parameter(&mut h, "height", 45.0);
    let v = h.state().shell.docs[0].sculpts[0].clone();
    let hot_points = v.heat.iter().filter(|x| **x > 1.2).count();
    assert!(hot_points > 100, "{hot_points}");
    button(&mut h, SCULPT_TAB, "Stretched areas");
    // the sides are one area (they meet at the edges); the top and the bottom are cold
    h.get_by_label_contains(&format!("1 area(s), {hot_points} point(s) above 1.20"));
    h.get_by_label("Stretched area 1");
    // a limit above the stretch (1.5) leaves nothing to list
    pull_slider(&mut h, "Stretch limit", 1.0);
    h.run_steps(3);
    assert!(h.state().shell.sculpt.threshold > 2.9);
    h.get_by_label_contains("0 area(s)");
    pull_slider(&mut h, "Stretch limit", 0.0);
    h.run_steps(3);
    assert!(h.state().shell.sculpt.threshold < 1.1);
    // an area is picked and re-baked: the shape is as it was
    let v0 = list(&h)["volume"].as_f64().unwrap();
    h.get_by_label("Stretched area 1").click();
    h.run_steps(3);
    press(&mut h, "Re-bake area");
    quiet(&mut h);
    assert!((list(&h)["volume"].as_f64().unwrap() - v0).abs() < 1e-6);
    // the area it was given: a ball round the hot points, worked out here from the scene
    let hot: Vec<[f64; 3]> = v
        .positions
        .iter()
        .zip(&v.heat)
        .filter(|(_, x)| **x > 1.2)
        .map(|(p, _)| p.map(f64::from))
        .collect();
    let mid = [0, 1, 2].map(|k| hot.iter().map(|p| p[k]).sum::<f64>() / hot.len() as f64);
    let reach = hot
        .iter()
        .map(|p| (0..3).map(|k| (p[k] - mid[k]).powi(2)).sum::<f64>().sqrt())
        .fold(0.0, f64::max);
    let (name, args) = h
        .state()
        .shell
        .sculpt
        .sent
        .iter()
        .rev()
        .find(|(n, _)| n == "sculpt.rebake")
        .cloned()
        .unwrap();
    assert_eq!(name, "sculpt.rebake");
    for k in 0..3 {
        assert!(
            (args["point"][k].as_f64().unwrap() - mid[k]).abs() < 1e-3,
            "{args}"
        );
    }
    assert!(
        args["radius"].as_f64().unwrap() >= reach,
        "{args} against {reach}"
    );
    // Retarget area gives the same ball to the other command
    press(&mut h, "Retarget area");
    quiet(&mut h);
    let (_, rargs) = h
        .state()
        .shell
        .sculpt
        .sent
        .iter()
        .rev()
        .find(|(n, _)| n == "sculpt.retarget")
        .cloned()
        .unwrap();
    assert_eq!(rargs["point"], args["point"]);
    assert_eq!(rargs["radius"], args["radius"]);
    // Re-bake all: the shape is as it was and nothing is stretched any more
    press(&mut h, "Re-bake all");
    settle(&mut h, "cold", |a| {
        a.shell.docs[0].sculpts[0]
            .heat
            .iter()
            .all(|x| (*x - 1.0).abs() < 1e-3)
    });
    quiet(&mut h);
    assert!((list(&h)["volume"].as_f64().unwrap() - v0).abs() < 1e-6);
    h.get_by_label_contains("0 area(s)");
}

#[test]
fn retarget_plays_the_brush_again_on_the_new_size_so_the_bump_is_round_again() {
    let (d, r) = (2.0_f64, 8.0_f64);
    let one = d * std::f64::consts::PI * r * r / 3.0;
    let mut h = plate_with_sculpt(48);
    brush(&mut h, "Draw", r as f32, d as f32);
    dab(&mut h, [15.0, 20.0, 30.0]);
    // the plate is 90 wide: the bump, kept as it was made, is 1.5 times as big
    parameter(&mut h, "width", 90.0);
    let stretched = list(&h)["volume"].as_f64().unwrap() - 90.0 * 40.0 * 30.0;
    assert!(
        (stretched - 1.5 * one).abs() < 0.06 * 1.5 * one,
        "{stretched}"
    );
    button(&mut h, SCULPT_TAB, "Retarget");
    settle(&mut h, "the replay", |a| {
        a.shell.docs[0].sculpts[0]
            .heat
            .iter()
            .all(|x| (*x - 1.0).abs() < 1e-3)
    });
    quiet(&mut h);
    // a brush of 8 mm is a brush of 8 mm again, where the bump is on the face (a quarter along)
    let round = list(&h)["volume"].as_f64().unwrap() - 90.0 * 40.0 * 30.0;
    assert!((round - one).abs() < 0.06 * one, "{round} vs {one}");
    let (_, at) = peak(&h);
    assert!((at[0] - 22.5).abs() < 2.6, "{at:?}");
}

#[test]
fn overhangs_are_counted_by_the_check_and_painted_in_the_view_where_the_skin_leans_out() {
    let mut h = plate_with_sculpt(20);
    // a bump out of the front of the plate (y = 0) leans out over the bed on its underside: 10 mm
    // high on a radius of 8 the sides of it are steeper than 45 degrees
    brush(&mut h, "Draw", 8.0, 10.0);
    let front = [30.0, 0.0, 15.0];
    dab(&mut h, front);
    assert!(extra_volume(&h) > 100.0, "{}", extra_volume(&h));
    button(&mut h, SCULPT_TAB, "Health & Export");
    press(&mut h, "Run check");
    settle(&mut h, "the check", |a| a.shell.sculpt.health.is_some());
    let n = h.state().shell.sculpt.health.as_ref().unwrap()["overhang"]["triangles"]
        .as_u64()
        .unwrap() as usize;
    assert!(n > 0, "the underside of the bump leans out");
    // the triangles the view paints are those the check counted
    let v = h.state().shell.docs[0].sculpts[0].clone();
    let tris = sf_gui::sculptview::overhang_triangles(&v, 45.0);
    assert_eq!(tris.len(), n);
    // and they are what the plain rule says: the normal points down more than 45 degrees below
    // the horizontal (worked out here from the corners), and the triangle is not on the bed
    for &t in &tris {
        let [a, b, c] = v.triangles[t].map(|i| v.positions[i as usize].map(f64::from));
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nz = u[0] * w[1] - u[1] * w[0];
        let len = ((u[1] * w[2] - u[2] * w[1]).powi(2)
            + (u[2] * w[0] - u[0] * w[2]).powi(2)
            + nz.powi(2))
        .sqrt();
        assert!(
            -nz / len > std::f64::consts::FRAC_1_SQRT_2,
            "normal z {}",
            nz / len
        );
    }
    // the plate's own sides and top are not among them: none above the middle of the bump's
    // height plus its radius
    for &t in &tris {
        let z: f64 = v.triangles[t]
            .iter()
            .map(|&i| f64::from(v.positions[i as usize][2]))
            .sum::<f64>()
            / 3.0;
        assert!(z < 15.0 + 1e-6 || z <= 0.1, "centre height {z}");
    }
    // a stricter limit counts more; the overlay follows the limit in the box
    type_in(&mut h, "Overhang limit", "20");
    press(&mut h, "Run check");
    settle(&mut h, "the strict check", |a| {
        a.shell
            .sculpt
            .health
            .as_ref()
            .is_some_and(|x| x["overhang"]["max_angle_deg"] == json!(20.0))
    });
    let strict = h.state().shell.sculpt.health.as_ref().unwrap()["overhang"]["triangles"]
        .as_u64()
        .unwrap() as usize;
    assert!(strict > n, "{strict} against {n}");
    assert_eq!(
        sf_gui::sculptview::overhang_triangles(&v, 20.0).len(),
        strict
    );
    type_in(&mut h, "Overhang limit", "45");
    // the view paints the triangles the last check listed (F14.5a; before, it worked them out
    // again from the box), so the check is run again for 45 degrees
    press(&mut h, "Run check");
    settle(&mut h, "the check at 45", |a| {
        a.shell
            .sculpt
            .health
            .as_ref()
            .is_some_and(|x| x["overhang"]["max_angle_deg"] == json!(45.0))
    });
    // switched on, the view paints some of them; switched off, none
    assert_eq!(h.state().shell.sculpt.painted_overhang, 0);
    // seen from the front, the leaning triangles face the eye
    button(&mut h, 4, "Front");
    h.run_steps(40);
    // leaving the Sculpt tab closed its windows (changed on purpose 3 Nov 2026, tester
    // feedback): back on the tab, Health & Export opens again with the check that was run
    button(&mut h, SCULPT_TAB, "Health & Export");
    assert!(h.state().shell.sculpt.health.is_some(), "the check is kept");
    h.get_by_label("Show overhangs in the view").click();
    h.run_steps(5);
    assert!(h.state().shell.sculpt.show_overhangs);
    let painted = h.state().shell.sculpt.painted_overhang;
    assert!(painted > 0 && painted <= n, "{painted} of {n}");
    h.get_by_label("Show overhangs in the view").click();
    h.run_steps(5);
    assert_eq!(h.state().shell.sculpt.painted_overhang, 0);
}

// ------------------------------------------------------------------ the camera and the brush

fn right_drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for k in 1..=5 {
        h.hover_at(from + (to - from) * (k as f32 / 5.0));
        h.run_steps(2);
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
}

#[test]
fn with_a_brush_the_left_button_sculpts_the_right_button_and_the_wheel_move_the_view_and_esc_puts_it_down()
 {
    let mut h = plate_with_sculpt(24);
    brush(&mut h, "Draw", 8.0, 2.0);
    let rect = h.state().shell.viewport_rects[&0];
    let c = on_screen(&h, [30.0, 20.0, 30.0]);
    assert!(rect.contains(c));
    // the pointer over the model: the brush circle is on the skin under it
    h.hover_at(c);
    h.run_steps(3);
    let hit = h
        .state()
        .shell
        .sculpt
        .hover
        .clone()
        .expect("the skin under the pointer");
    assert!((hit.point[2] - 30.0).abs() < 0.01, "{:?}", hit.point);
    assert!((hit.point[0] - 30.0).abs() < 0.5 && (hit.point[1] - 20.0).abs() < 0.5);
    // the pointer over nothing: no circle
    h.hover_at(rect.min + egui::vec2(8.0, 8.0));
    h.run_steps(3);
    assert!(h.state().shell.sculpt.hover.is_none());
    // the left button does not turn the view
    let start = h.state().shell.docs[0].camera;
    drag_through(
        &mut h,
        &[c, c + egui::vec2(30.0, 10.0), c + egui::vec2(40.0, 12.0)],
    );
    drag_done(&mut h);
    let same = h.state().shell.docs[0].camera;
    assert_eq!((same.yaw(), same.pitch()), (start.yaw(), start.pitch()));
    assert!(h.state().shell.sculpt.drags >= 1 && strokes(&h, 0) >= 1);
    // a click with a brush does not pick a face
    assert!(h.state().shell.docs[0].selected.is_none());
    // Shift and the left button pan the view, as they always have, and do not sculpt
    let n_before = strokes(&h, 0);
    let target_before = h.state().shell.docs[0].camera.target;
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    h.step();
    drag_through(
        &mut h,
        &[c, c + egui::vec2(25.0, 5.0), c + egui::vec2(40.0, 8.0)],
    );
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(3);
    quiet(&mut h);
    assert_eq!(strokes(&h, 0), n_before, "shift and a drag did not sculpt");
    assert_ne!(
        h.state().shell.docs[0].camera.target,
        target_before,
        "the view was panned"
    );
    // the right button turns it, as it always has
    right_drag(&mut h, c, c + egui::vec2(50.0, 20.0));
    let turned = h.state().shell.docs[0].camera;
    assert!(
        turned.yaw() != start.yaw() || turned.pitch() != start.pitch(),
        "the right button turns the view"
    );
    let n = strokes(&h, 0);
    assert_eq!(
        h.state().shell.sculpt.drags,
        1,
        "the right button did not sculpt"
    );
    // the wheel zooms
    let c = h.state().shell.viewport_rects[&0].center();
    h.hover_at(c);
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 120.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    assert!((h.state().shell.docs[0].camera.distance - turned.distance).abs() > 1e-6);
    // Esc puts the brush down: the left button turns the view again and strokes nothing more
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.sculpt.brush.is_none());
    let before = h.state().shell.docs[0].camera;
    let c = on_screen(&h, [30.0, 20.0, 30.0]);
    drag_through(
        &mut h,
        &[c, c + egui::vec2(30.0, 10.0), c + egui::vec2(40.0, 12.0)],
    );
    let after = h.state().shell.docs[0].camera;
    assert!(after.yaw() != before.yaw() || after.pitch() != before.pitch());
    quiet(&mut h);
    assert_eq!(strokes(&h, 0), n);
    // pressing the brush button twice also puts it down
    button(&mut h, SCULPT_TAB, "Draw");
    assert!(h.state().shell.sculpt.brush.is_some());
    button(&mut h, SCULPT_TAB, "Draw");
    assert!(h.state().shell.sculpt.brush.is_none());
}

#[test]
fn the_sculpt_tab_sits_after_3d_model_and_its_buttons_need_a_part() {
    let mut h = plate();
    h.run_steps(3);
    // the tab strip: the order of the names on the screen
    let x = |name: &str| {
        h.query_all_by_label(name)
            .filter(|n| n.rect().min.y < 200.0)
            .map(|n| n.rect().min.x)
            .fold(f32::MAX, f32::min)
    };
    assert!(x("3D Model") < x("Sculpt"), "Sculpt comes after 3D Model");
    assert!(x("Sculpt") < x("Inspect"), "and before Inspect");
    // the tabs of a part are the old five, Sculpt, Surface, Design and Look (listed last, so
    // their numbers stay); they are drawn together right after 3D Model
    let tabs = sf_gui::ribbon::tabs_for(false);
    assert_eq!(tabs.last(), Some(&"Look"));
    assert_eq!(
        sf_gui::ribbon::tab_order(&tabs),
        vec![0, 1, 5, 8, 6, 7, 2, 3, 4]
    );
    // an assembly has no Sculpt tab
    assert!(!sf_gui::ribbon::tabs_for(true).contains(&"Sculpt"));
    // the groups and the buttons
    h.state_mut().shell.ribbon_tab = SCULPT_TAB;
    h.run_steps(3);
    for g in ["Create", "Brushes", "Layers", "Stretch", "Frame", "Output"] {
        h.get_all_by_label(g)
            .next()
            .unwrap_or_else(|| panic!("{g}"));
    }
    for b in [
        "Create Sculpt",
        "Draw",
        "Smooth",
        "Pinch",
        "Inflate",
        "Flatten",
        "Grab",
        "Mask",
        "Layers",
        "Heat map",
        "Stretched areas",
        "Re-bake",
        "Retarget",
        "Loose anchors",
        "Resize frame",
        "Health & Export",
    ] {
        h.get_all_by_role_and_label(egui::accesskit::Role::Button, b)
            .next()
            .unwrap_or_else(|| panic!("{b}"));
    }
}

// ------------------------------------------------------------------ names and tips

/// How many controls of the window have no name a screen reader could read.
fn unnamed(h: &Harness<'static, App>) -> Vec<String> {
    use egui::accesskit::Role;
    let mut out = Vec::new();
    for role in [
        Role::Button,
        Role::CheckBox,
        Role::Slider,
        Role::ComboBox,
        Role::TextInput,
        Role::SpinButton,
    ] {
        for n in h.query_all_by_role(role) {
            if n.accesskit_node()
                .label()
                .is_none_or(|l| l.trim().is_empty())
            {
                out.push(format!("{role:?} at {:?}", n.rect()));
            }
        }
    }
    out
}

#[test]
fn every_control_of_the_windows_of_the_tab_has_a_name_and_the_buttons_have_tips() {
    let mut h = plate_with_sculpt(16);
    h.run_steps(5);
    let before = unnamed(&h);
    // every window open at once, with a brush
    for b in [
        "Layers",
        "Stretched areas",
        "Loose anchors",
        "Resize frame",
        "Health & Export",
    ] {
        button(&mut h, SCULPT_TAB, b);
    }
    button(&mut h, SCULPT_TAB, "Mask");
    h.run_steps(5);
    // the windows are all there
    for w in [
        "Sculpt layers",
        "Stretched areas",
        "Loose anchors",
        "Resize frame",
        "Health & Export",
    ] {
        assert!(h.query_all_by_label(w).count() >= 1, "{w}");
    }
    let after = unnamed(&h);
    assert_eq!(
        before.len(),
        after.len(),
        "new controls without a name: {after:?}"
    );
    // every button of the tab has a tip: hovering shows the name, the short line and the reminder
    for b in ["Create Sculpt", "Heat map", "Re-bake", "Health & Export"] {
        let r = h
            .get_all_by_role_and_label(egui::accesskit::Role::Button, b)
            .min_by(|a, c| a.rect().min.y.total_cmp(&c.rect().min.y))
            .unwrap()
            .rect();
        h.hover_at(r.center());
        h.run_steps(15);
        let (short, _) = sf_gui::tips::tip(b).expect("a tip");
        assert!(h.query_all_by_label(short).count() >= 1, "{b}: {short}");
        assert!(h.query_all_by_label(sf_gui::tips::HINT).count() >= 1, "{b}");
    }
}

#[test]
fn remesh_makes_the_skin_finer_and_keeps_the_bump_and_a_wrong_number_is_told() {
    let (d, r) = (2.0_f64, 10.0_f64);
    let one = d * std::f64::consts::PI * r * r / 3.0;
    let mut h = plate_with_sculpt(24);
    brush(&mut h, "Draw", r as f32, d as f32);
    dab(&mut h, [30.0, 20.0, 30.0]);
    let tris0 = list(&h)["triangles"].as_u64().unwrap();
    assert_eq!(list(&h)["resolution"], json!(24));
    button(&mut h, SCULPT_TAB, "Stretched areas");
    type_in(&mut h, "Remesh resolution", "200");
    press(&mut h, "Remesh");
    said(&h, "whole number from 1 to 96");
    type_in(&mut h, "Remesh resolution", "48");
    press(&mut h, "Remesh");
    settle(&mut h, "the remesh", |a| {
        a.shell.docs[0].sculpts[0].triangles.len() as u64 > tris0 * 2
    });
    quiet(&mut h);
    assert_eq!(list(&h)["resolution"], json!(48));
    // about four times the triangles for twice the cells along an edge
    let tris1 = list(&h)["triangles"].as_u64().unwrap();
    let ratio = tris1 as f64 / tris0 as f64;
    assert!(ratio > 3.0 && ratio < 5.0, "{ratio}");
    // the bump is where it was, as big as the formula says (the finer skin shows it better)
    assert!(
        (extra_volume(&h) - one).abs() < 0.04 * one,
        "{} vs {one}",
        extra_volume(&h)
    );
    let (z, at) = peak(&h);
    assert!(
        (z - 32.0).abs() < 0.05 && (at[0] - 30.0).abs() < 1.5,
        "{z} {at:?}"
    );
}

#[test]
fn with_two_bodies_the_window_asks_which_one_the_skin_hangs_on() {
    let mut h = plate();
    // a second, separate body beside the plate
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 10, "origin": [100, 0, 0], "operation": "new"}),
    );
    settle(&mut h, "two bodies", |a| a.shell.docs[0].bodies.len() == 2);
    let names: Vec<String> = h.state().shell.docs[0]
        .bodies
        .iter()
        .map(|b| b.name.clone())
        .collect();
    assert_ne!(names[0], names[1]);
    button(&mut h, SCULPT_TAB, "Create Sculpt");
    // the list of bodies, the first is chosen to start with; the second is picked
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Skin body");
    choose(&mut h, "Skin body", &names[1]);
    press(&mut h, "Create");
    settle(&mut h, "the sculpt", |a| {
        !a.shell.docs[0].sculpts.is_empty()
    });
    quiet(&mut h);
    let v = &h.state().shell.docs[0].sculpts[0];
    assert_eq!(v.body.as_deref(), Some(names[1].as_str()));
    // the skin is the little box (20 x 20 x 10): its volume, not the plate's
    assert!((v.volume - 4000.0).abs() < 1.0, "{}", v.volume);
    // and it is shown in place of that body only: both bodies are still there, the plate whole
    let doc = &h.state().shell.docs[0];
    assert_eq!(doc.bodies.len(), 2);
}

// ------------------------------------------------------------------ F14.5a: joined touches, thin walls

/// The strokes of the `sculpt.stroke` and `sculpt.strokes` commands the tab has given, in order.
fn strokes_sent(h: &Harness<'static, App>) -> Vec<Value> {
    let mut out = Vec::new();
    for (name, args) in &h.state().shell.sculpt.sent {
        match name.as_str() {
            "sculpt.stroke" => {
                let mut one = args.clone();
                one.as_object_mut().unwrap().remove("doc");
                one.as_object_mut().unwrap().remove("sculpt");
                out.push(one);
            }
            "sculpt.strokes" => out.extend(args["strokes"].as_array().unwrap().iter().cloned()),
            _ => {}
        }
    }
    out
}

fn undo_lines(h: &Harness<'static, App>) -> Vec<String> {
    let live = h.state().shell.live.as_ref().unwrap();
    live.undo.iter().map(|i| i.label.clone()).collect()
}

#[test]
fn a_long_fast_drag_is_few_commands_and_one_undo_line_and_gives_what_the_strokes_one_by_one_give() {
    let mut h = plate_with_sculpt(48);
    let (r, d) = (3.0_f64, 0.5_f64);
    brush(&mut h, "Draw", r as f32, d as f32);
    let v0 = list(&h)["volume"].as_f64().unwrap();
    let (_, before) = mesh(&h);
    let lines_before = undo_lines(&h);
    let commands_before = h.state().shell.sculpt.stroke_commands;
    // a diagonal over the top of 58.3 mm; a touch every 0.3 x 3 = 0.9 mm: about 64 touches, which
    // the pointer lays in 16 moves
    drag_over(&mut h, [5.0, 5.0, 30.0], [55.0, 35.0, 30.0], 16);
    drag_done(&mut h);
    let touches = h.state().shell.sculpt.dabs;
    assert!(touches > 50, "{touches} touches");
    // touches 0.1 r apart, or 0.3 r while the session is behind (BUG-58): between the two counts
    let (fewest, most) = (
        (58.3_f64 / (0.3 * r)).floor(),
        (58.3_f64 / (0.1 * r)).floor(),
    );
    assert!(
        touches as f64 >= fewest - 3.0 && touches as f64 <= most + 3.0,
        "{touches} touches, the path says {fewest} to {most}"
    );
    // every touch reached the engine (none was let go), as strokes of one layer
    let sent = strokes_sent(&h);
    assert_eq!(sent.len() as u64, touches);
    assert_eq!(strokes(&h, 0), touches);
    // far fewer commands than touches: the touches that waited were joined
    let commands = h.state().shell.sculpt.stroke_commands - commands_before;
    assert!((1..=20).contains(&commands), "{commands} commands");
    assert!(
        commands * 3 < touches,
        "{commands} commands for {touches} touches"
    );
    let joined = h
        .state()
        .shell
        .sculpt
        .sent
        .iter()
        .filter(|(n, a)| n == "sculpt.strokes" && a["strokes"].as_array().unwrap().len() > 1)
        .count();
    assert!(joined >= 1);
    // one undo line for the whole drag (the list comes to the window from the bridge's thread,
    // after the answers: wait until it has a line more, then count them)
    let n_before = lines_before.len();
    settle(&mut h, "the undo line of the drag", |a| {
        a.shell.live.as_ref().unwrap().undo.len() > n_before
    });
    let lines = undo_lines(&h);
    assert_eq!(lines.len(), lines_before.len() + 1, "{lines:?}");
    assert_eq!(lines.last().unwrap(), "Draw stroke");
    // the depths add up to d (1 + path / 0.3 r), less up to one touch of the end, whatever the
    // spacing was: the build-up per millimetre is that of touches 0.3 r apart with the whole depth
    let total: f64 = sent.iter().map(|s| s["depth"].as_f64().unwrap()).sum();
    let most = d * (1.0 + 58.3 / (0.3 * r));
    assert!(
        total <= 1.05 * most && total > most - 1.05 * d,
        "{total} of {most}"
    );
    // the volume is what the formula gives for those touches: each adds its depth pi r^2 / 3 on a
    // flat top (the skin is 1.25 mm, so within 8 %)
    let v1 = list(&h)["volume"].as_f64().unwrap();
    let want = total * std::f64::consts::PI * r * r / 3.0;
    assert!(
        ((v1 - v0) - want).abs() < 0.08 * want,
        "added {} against {want}",
        v1 - v0
    );
    let (_, joined_mesh) = mesh(&h);
    // one Undo takes the whole drag
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| a.shell.status == "Undone");
    quiet(&mut h);
    assert_eq!(strokes(&h, 0), 0);
    assert!((list(&h)["volume"].as_f64().unwrap() - v0).abs() < 1e-9);
    let (_, back) = mesh(&h);
    assert!(
        before
            .iter()
            .zip(&back)
            .all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)),
        "the skin is as it was"
    );
    // the same strokes one by one through `sculpt.stroke` give the same skin and volume
    for s in &sent {
        let r = call(&h, "sculpt.stroke", s.clone());
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    quiet(&mut h);
    let (_, one_by_one) = mesh(&h);
    assert_eq!(one_by_one.len(), joined_mesh.len());
    let worst = joined_mesh
        .iter()
        .zip(&one_by_one)
        .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max))
        .fold(0.0, f64::max);
    assert!(worst < 1e-9, "the skins differ by {worst}");
    assert!((list(&h)["volume"].as_f64().unwrap() - v1).abs() < 1e-9);
}

#[test]
fn a_drag_of_two_touches_still_works_and_a_single_touch_stays_one_plain_stroke() {
    let mut h = plate_with_sculpt(24);
    brush(&mut h, "Draw", 8.0, 2.0);
    let before = h.state().shell.sculpt.stroke_commands;
    dab(&mut h, [30.0, 20.0, 30.0]);
    assert_eq!(h.state().shell.sculpt.stroke_commands - before, 1);
    assert_eq!(strokes(&h, 0), 1);
    let last = h
        .state()
        .shell
        .sculpt
        .sent
        .iter()
        .rev()
        .find(|(n, _)| n.starts_with("sculpt.stroke"));
    assert_eq!(last.unwrap().0, "sculpt.stroke");
}

/// The triangles of the meshes of the last picture that are painted one colour: the number of
/// triangles by colour (premultiplied RGBA), over every mesh whose corners all have that colour.
fn painted_triangles(h: &Harness<'static, App>, colour: egui::Color32) -> usize {
    fn walk(s: &egui::Shape, colour: egui::Color32, n: &mut usize) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, colour, n)),
            egui::Shape::Mesh(m)
                if !m.vertices.is_empty() && m.vertices.iter().all(|v| v.color == colour) =>
            {
                *n += m.indices.len() / 3;
            }
            _ => {}
        }
    }
    let mut n = 0;
    for c in &h.output().shapes {
        walk(&c.shape, colour, &mut n);
    }
    n
}

/// The corners of the triangle `t` of the skin and the z of its normal (not unit).
fn corners_and_nz(v: &sf_bridge::sculpt::SculptView, t: usize) -> ([[f64; 3]; 3], f64) {
    let [a, b, c] = v.triangles[t].map(|i| v.positions[i as usize].map(f64::from));
    let nz = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    ([a, b, c], nz)
}

fn indices(v: &Value) -> Vec<usize> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as usize)
        .collect()
}

#[test]
fn thin_walls_and_overhangs_are_painted_in_the_view_from_the_lists_the_check_returned() {
    // the plate (60 x 40 x 30) with a closed cavity 50 x 30 x 28.4 at (5, 5, 0.8): the top and the
    // bottom are 0.8 mm thick over the cavity, the sides 5 mm
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 24;
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 50, "b": 30, "c": 28.4, "origin": [5, 5, 0.8], "operation": "cut"}),
    );
    settle(&mut h, "the cavity", |a| {
        a.shell.docs[0].features.len() == 2
    });
    made(&mut h);
    fit(&mut h);
    button(&mut h, SCULPT_TAB, "Health & Export");
    press(&mut h, "Run check");
    settle(&mut h, "the check", |a| a.shell.sculpt.health.is_some());
    let health = h.state().shell.sculpt.health.clone().unwrap();
    let thin = indices(&health["thin_triangles"]);
    let over = indices(&health["overhang_triangles"]);
    assert_eq!(
        health["wall_thickness"]["thin_triangles"].as_u64().unwrap() as usize,
        thin.len()
    );
    assert!(thin.len() > 20, "{} thin triangles", thin.len());
    let v = h.state().shell.docs[0].sculpts[0].clone();
    // worked out here: a triangle is thin when it lies in one of the four flat faces over or under
    // the cavity (z = 0, 0.8, 29.2, 30) and its middle is inside the footprint of the cavity
    // (x 5..55, y 5..35); the overhangs are the triangles of the ceiling of the cavity (z = 29.2,
    // facing down); the bottom of the plate lies on the bed
    let (mut want_thin, mut want_over, mut edge) = (Vec::new(), Vec::new(), Vec::new());
    for t in 0..v.triangles.len() {
        let (c, nz) = corners_and_nz(&v, t);
        let z = c[0][2];
        if c.iter().any(|p| (p[2] - z).abs() > 1e-6) {
            continue;
        }
        let mid = [0, 1].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
        // the middle of a triangle can lie exactly on the line of the cavity's wall; its ray then
        // grazes the edge and may go either way: such triangles are left out of the comparison
        let on_edge = |x: f64, lo: f64, hi: f64| (x - lo).abs() < 1e-6 || (x - hi).abs() < 1e-6;
        if on_edge(mid[0], 5.0, 55.0) || on_edge(mid[1], 5.0, 35.0) {
            edge.push(t);
            continue;
        }
        let footprint = mid[0] > 5.0 && mid[0] < 55.0 && mid[1] > 5.0 && mid[1] < 35.0;
        if footprint && [0.0, 0.8, 29.2, 30.0].iter().any(|p| (z - p).abs() < 1e-6) {
            want_thin.push(t);
        }
        if (z - 29.2).abs() < 1e-6 && nz < 0.0 {
            want_over.push(t);
        }
    }
    assert!(
        edge.len() * 4 < want_thin.len(),
        "{} on edges of {}",
        edge.len(),
        want_thin.len()
    );
    let without_edges = |mut list: Vec<usize>| {
        list.retain(|t| !edge.contains(t));
        list.sort_unstable();
        list
    };
    assert_eq!(without_edges(thin.clone()), want_thin);
    assert_eq!(without_edges(over.clone()), want_over);
    // the colours: thin walls orange, overhangs purple (80 % of (255, 150, 30) and (160, 70, 220))
    let orange = egui::Color32::from_rgba_premultiplied(204, 120, 24, 204);
    let purple = egui::Color32::from_rgba_premultiplied(128, 56, 176, 204);
    // nothing is painted until the boxes are ticked
    h.state_mut().shell.docs[0]
        .camera
        .look_from(sf_render::StandardView::Top);
    h.run_steps(5);
    assert_eq!(h.state().shell.sculpt.painted_thin, 0);
    assert_eq!(painted_triangles(&h, orange), 0);
    h.get_by_label("Show thin walls in the view").click();
    h.run_steps(5);
    assert!(h.state().shell.sculpt.show_thin);
    // from above the triangles that face up are painted: those listed with a normal up
    let up = thin
        .iter()
        .filter(|t| corners_and_nz(&v, **t).1 > 0.0)
        .count();
    let down = thin.len() - up;
    assert!(up > 0 && down > 0);
    assert_eq!(h.state().shell.sculpt.painted_thin, up);
    assert_eq!(painted_triangles(&h, orange), up);
    assert_eq!(painted_triangles(&h, purple), 0);
    // from below, those that face down: together they are all the triangles of the list
    h.state_mut().shell.docs[0]
        .camera
        .look_from(sf_render::StandardView::Bottom);
    h.run_steps(5);
    assert_eq!(h.state().shell.sculpt.painted_thin, down);
    assert_eq!(painted_triangles(&h, orange), down);
    assert_eq!(up + down, thin.len());
    // the overhangs, purple, from below: every triangle of the list faces down
    h.get_by_label("Show overhangs in the view").click();
    h.run_steps(5);
    assert!(!over.is_empty());
    assert_eq!(h.state().shell.sculpt.painted_overhang, over.len());
    assert_eq!(painted_triangles(&h, purple), over.len());
    // and from above none of them faces the eye
    h.state_mut().shell.docs[0]
        .camera
        .look_from(sf_render::StandardView::Top);
    h.run_steps(5);
    assert_eq!(h.state().shell.sculpt.painted_overhang, 0);
    // the boxes switch it off again
    h.get_by_label("Show thin walls in the view").click();
    h.get_by_label("Show overhangs in the view").click();
    h.run_steps(5);
    assert_eq!(painted_triangles(&h, orange), 0);
    assert_eq!(painted_triangles(&h, purple), 0);
    assert_eq!(h.state().shell.sculpt.painted_thin, 0);
    assert_eq!(h.state().shell.sculpt.painted_overhang, 0);
}

#[test]
fn the_colours_of_a_check_are_not_painted_on_a_shape_that_has_changed_since_the_check() {
    let mut h = plate();
    h.state_mut().shell.sculpt.new_resolution = 24;
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 50, "b": 30, "c": 28.4, "origin": [5, 5, 0.8], "operation": "cut"}),
    );
    settle(&mut h, "the cavity", |a| {
        a.shell.docs[0].features.len() == 2
    });
    made(&mut h);
    fit(&mut h);
    button(&mut h, SCULPT_TAB, "Health & Export");
    h.state_mut().shell.docs[0]
        .camera
        .look_from(sf_render::StandardView::Top);
    h.get_by_label("Show thin walls in the view").click();
    h.run_steps(5);
    // ticked before any check: nothing to paint, and the window says why
    assert_eq!(h.state().shell.sculpt.painted_thin, 0);
    said(&h, "Run the check to colour");
    press(&mut h, "Run check");
    settle(&mut h, "the check", |a| a.shell.sculpt.health.is_some());
    h.run_steps(5);
    assert!(h.state().shell.sculpt.painted_thin > 0);
    assert!(
        h.query_all_by_label_contains("Run the check to colour")
            .count()
            == 0
    );
    // a touch changes the skin: the old numbers mean nothing for it
    let rev = h.state().shell.docs[0].sculpts[0].revision;
    let r = call(
        &h,
        "sculpt.stroke",
        json!({"layer": "Layer 1", "at_point": [30, 20, 30], "radius": 5, "depth": 1}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the new skin", |a| {
        a.shell.docs[0].sculpts[0].revision != rev
    });
    h.run_steps(5);
    assert_eq!(h.state().shell.sculpt.painted_thin, 0);
    said(&h, "Run the check to colour");
    // run again: painted again
    press(&mut h, "Run check");
    settle(&mut h, "the second check", |a| {
        a.shell
            .sculpt
            .health_mark
            .as_ref()
            .is_some_and(|m| m.1 != rev)
    });
    h.run_steps(5);
    assert!(h.state().shell.sculpt.painted_thin > 0);
}

/// The lowest point of the skin and the number of crossing triangle pairs the health check finds.
fn lowest_and_crossings(h: &Harness<'static, App>) -> (f64, u64) {
    let (_, pts) = mesh(h);
    let low = pts.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    let health = call(h, "sculpt.health", json!({}))["result"].clone();
    (
        low,
        health["health"]["self_intersections"].as_u64().unwrap(),
    )
}

#[test]
fn stop_at_surfaces_holds_back_deep_dabs_and_unticked_lets_them_through() {
    // three narrow dabs 20 deep in one place: the second and third run into the walls of the
    // dent (the view looks in at a slant), and the guard holds them back
    let one = |r: f64, d: f64| d * std::f64::consts::PI * r * r / 3.0;
    let mut h = plate_with_sculpt(24);
    brush(&mut h, "Draw", 6.0, 20.0);
    h.get_by_label("Cut in").click();
    h.run_steps(3);
    assert!(h.state().shell.sculpt.collide, "on unless unticked");
    for _ in 0..3 {
        dab(&mut h, [30.0, 20.0, 30.0]);
    }
    assert_eq!(h.state().shell.sculpt.dabs, 3, "one touch per dab");
    let dug = extra_volume(&h);
    let (low, crossings) = lowest_and_crossings(&h);
    assert!(low > -1e-6, "nothing went out through the bottom: {low}");
    assert_eq!(crossings, 0);
    // more than one full dab was dug, and less than the three would have
    assert!(
        dug < -1.5 * one(6.0, 20.0) && dug > -2.5 * one(6.0, 20.0),
        "dug {dug}"
    );
    // unticked, the same three dabs on a new plate are not held back
    let mut h = plate_with_sculpt(24);
    brush(&mut h, "Draw", 6.0, 20.0);
    h.get_by_label("Cut in").click();
    h.get_by_label("Stop at surfaces").click();
    h.run_steps(3);
    assert!(!h.state().shell.sculpt.collide);
    for _ in 0..3 {
        dab(&mut h, [30.0, 20.0, 30.0]);
    }
    assert_eq!(h.state().shell.sculpt.dabs, 3, "one touch per dab");
    let dug_through = extra_volume(&h);
    // nothing is held back: three full dabs
    assert!(
        (dug_through + 3.0 * one(6.0, 20.0)).abs() < 0.03 * one(6.0, 20.0),
        "ticked {dug}, unticked {dug_through}"
    );
}
