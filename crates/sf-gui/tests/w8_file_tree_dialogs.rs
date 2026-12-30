#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 8, file / tree / dialog items of the tester feedback: saving outside the project folder
//! from the window (BUG-38), a new part that is empty (6.1), the Extrude window (6.6).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-w8-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The window as the program starts, with a project folder (as a session started in one has).
fn window(project: Option<PathBuf>) -> Harness<'static, App> {
    window_with(project, false)
}

/// As [`window`]; `properties` opens the Properties panel (where the Parameters table is).
fn window_with(project: Option<PathBuf>, properties: bool) -> Harness<'static, App> {
    window_sized(project, properties, 1400.0)
}

fn window_sized(project: Option<PathBuf>, properties: bool, width: f32) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(project, None, WriteLevel::AskAlways, false));
    if properties {
        shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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
    r
}

/// BUG-38: a file chosen in the file dialog is written where the person chose, also when the
/// session has a project folder and the file is outside it; Save then writes the same file.
#[test]
fn save_as_outside_the_project_folder_writes_the_chosen_file() {
    let project = scratch("project");
    let elsewhere = scratch("elsewhere");
    let mut h = window(Some(project.clone()));
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    h.state_mut().shell.run_command("Save");
    assert!(h.state().shell.picking.is_some(), "the file dialog is open");
    h.run_steps(2);
    let file = elsewhere.join("Moss_Pole_Para.sforge");
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::SaveAs, file.clone());
    settle(&mut h, "the save", |a| a.shell.docs[0].path.is_some());
    assert!(file.is_file(), "the file the person chose is written");
    assert!(!h.state().shell.docs[0].modified);
    assert!(
        !h.state()
            .shell
            .status
            .contains("outside the project folder"),
        "{}",
        h.state().shell.status
    );
    assert!(
        std::fs::read_dir(&project).unwrap().next().is_none(),
        "nothing is written in the project folder"
    );
    // a second Save goes to the same file
    h.state_mut().shell.run_command("Sphere");
    settle(&mut h, "the change", |a| a.shell.docs[0].modified);
    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(30));
    h.state_mut().shell.run_command("Save");
    settle(&mut h, "the second save", |a| !a.shell.docs[0].modified);
    assert!(std::fs::metadata(&file).unwrap().modified().unwrap() > before);
}

fn row<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(label)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap_or_else(|| panic!("no row {label} in the tree"))
}

fn press(h: &mut Harness<'static, App>, button: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, button)
        .click();
    h.run_steps(4);
}

/// 6.1 and 6.18: a new part is empty (origin and the three planes, no feature, no body); the eyes
/// of the Model tree show and hide the planes one by one and all together.
#[test]
fn a_new_part_is_empty_and_the_eyes_of_the_origin_show_and_hide_its_planes() {
    let mut h = window(None);
    {
        let d = &h.state().shell.docs[0];
        assert!(d.features.is_empty() && d.bodies.is_empty() && d.params.is_empty());
        assert!(
            d.sketch3d.origin_shown,
            "an empty part is drawn with its planes"
        );
    }
    h.run_steps(3);
    row(&h, "XY Plane");
    row(&h, "XZ Plane");
    row(&h, "YZ Plane");
    // the eye of one plane: that plane goes, the other two stay
    press(&mut h, "Hide origin plane XY Plane");
    row(&h, "XY Plane (hidden)");
    row(&h, "XZ Plane");
    assert_eq!(
        h.state().shell.docs[0].sketch3d.origin_toggles,
        [Some(false), None, None]
    );
    assert!(
        h.state().shell.docs[0].sketch3d.origin_shown,
        "two planes are left"
    );
    // the eye of Origin: any plane shown, so all go
    press(&mut h, "Hide origin Origin");
    row(&h, "XZ Plane (hidden)");
    row(&h, "YZ Plane (hidden)");
    h.run_steps(2);
    assert!(
        !h.state().shell.docs[0].sketch3d.origin_shown,
        "nothing of the origin is drawn"
    );
    // and again: all come back
    press(&mut h, "Show origin Origin");
    row(&h, "XY Plane");
    row(&h, "XZ Plane");
    row(&h, "YZ Plane");
    h.run_steps(2);
    assert!(h.state().shell.docs[0].sketch3d.origin_shown);
}

/// 6.18: a part with a body has its planes hidden to start with, and an eye shows one.
#[test]
fn a_part_with_a_body_starts_with_the_planes_hidden_and_an_eye_shows_one() {
    let mut h = window(None);
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    row(&h, "YZ Plane (hidden)");
    assert!(!h.state().shell.docs[0].sketch3d.origin_shown);
    press(&mut h, "Show origin plane YZ Plane");
    row(&h, "YZ Plane");
    row(&h, "XY Plane (hidden)");
    assert!(h.state().shell.docs[0].sketch3d.origin_shown);
}

/// 6.18: `Sculpts` and each sculpt have an eye that hides the skin in the view.
#[test]
fn the_eyes_of_the_sculpts_hide_their_skins_in_the_view() {
    let mut h = window(None);
    for name in ["Ridge", "Dome"] {
        call(
            &h,
            "sculpt.create",
            json!({"name": name, "shape": "box", "width": 20, "depth": 20, "height": 20, "resolution": 6}),
        );
    }
    settle(&mut h, "the sculpts", |a| {
        a.shell.docs[0].sculpts.len() == 2
    });
    h.run_steps(4);
    let id = |h: &Harness<'static, App>, name: &str| {
        h.state().shell.docs[0]
            .bodies
            .iter()
            .find(|b| b.name == format!("Sculpt {name}"))
            .unwrap_or_else(|| panic!("a skin for {name}"))
            .id
    };
    let (ridge, dome) = (id(&h, "Ridge"), id(&h, "Dome"));
    assert!(h.state().shell.docs[0].hidden.is_empty());
    press(&mut h, "Hide sculpt Ridge");
    assert_eq!(
        h.state().shell.docs[0]
            .hidden
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        vec![ridge],
        "only Ridge is hidden"
    );
    // the group's eye: one is still shown, so all go
    press(&mut h, "Hide group of Sculpts");
    assert!(h.state().shell.docs[0].hidden.contains(&ridge));
    assert!(h.state().shell.docs[0].hidden.contains(&dome));
    // and all come back
    press(&mut h, "Show group of Sculpts");
    assert!(h.state().shell.docs[0].hidden.is_empty());
    press(&mut h, "Hide sculpt Dome");
    press(&mut h, "Show sculpt Dome");
    assert!(h.state().shell.docs[0].hidden.is_empty());
}

fn open(h: &mut Harness<'static, App>, button: &str) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    press(h, button);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
}

fn offset_text(h: &Harness<'static, App>) -> String {
    h.state().shell.dialog.as_ref().unwrap().values["offset"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

/// 6.15: the plane window's Distance has a slider; dragging it sets the number, and the number
/// typed sets the slider. The slider runs from -200 to 200, so three quarters along is 100.
#[test]
fn the_slider_of_the_plane_distance_and_its_number_follow_each_other() {
    let mut h = window(None);
    open(&mut h, "Plane");
    let slider = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, "Distance slider")
        .rect();
    // (the knob's own width takes a few points off the ends of the rail)
    let at = egui::pos2(slider.left() + 0.75 * slider.width(), slider.center().y);
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(4);
    let typed: f64 = offset_text(&h).parse().expect("a number in the field");
    assert!(
        (typed - 100.0).abs() < 12.0,
        "three quarters along: {typed}"
    );
    // the field is typed in: the slider shows it
    let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Distance (mm)");
    field.click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Distance (mm)")
        .type_text("-50");
    h.run_steps(4);
    let shown = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, "Distance slider")
        .accesskit_node()
        .numeric_value()
        .expect("a value");
    assert!((shown + 50.0).abs() < 1e-6, "{shown}");
    // a formula in the field: the slider is grey
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Distance (mm)")
        .click();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Distance (mm)")
        .type_text("width / 2");
    h.run_steps(4);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Slider, "Distance slider")
            .accesskit_node()
            .is_disabled()
    );
}

/// 6.6: the Extrude window opens with one way and a plain distance (not half each way), the
/// Operation and the direction are picture buttons (no drop-downs for them), and the window is not
/// over the view cube.
#[test]
fn the_extrude_window_starts_one_way_with_picture_buttons_and_clear_of_the_view_cube() {
    let mut h = window(None);
    let id = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": id, "corner1": [0, 0], "corner2": [20, 10]}),
    );
    settle(&mut h, "the sketch", |a| {
        !a.shell.docs[0].features.is_empty()
    });
    h.run_steps(3);
    open(&mut h, "Extrude");
    h.run_steps(6);
    let d = h.state().shell.dialog.as_ref().unwrap();
    let extent = d
        .values
        .get("extent")
        .and_then(Value::as_str)
        .unwrap_or("distance");
    assert_eq!(extent, "distance", "one way, a plain distance");
    assert_ne!(d.values.get("reversed"), Some(&json!(true)));
    let selected = |h: &Harness<'static, App>, name: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::Button, name)
            .accesskit_node()
            .toggled()
    };
    assert_eq!(
        selected(&h, "Direction: One way"),
        Some(egui::accesskit::Toggled::True)
    );
    assert_eq!(
        selected(&h, "Direction: Both ways"),
        Some(egui::accesskit::Toggled::False)
    );
    assert_eq!(
        selected(&h, "Operation: Add to the part"),
        Some(egui::accesskit::Toggled::True)
    );
    for name in [
        "Operation: Cut from the part",
        "Operation: Keep only where they overlap",
        "Operation: Make a separate body",
        "Reverse the direction",
        "Direction: Two distances",
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, name);
    }
    for list in ["Operation", "Direction"] {
        assert!(
            h.query_by_role_and_label(egui::accesskit::Role::ComboBox, list)
                .is_none(),
            "{list} is not a drop-down"
        );
    }
    // clear of the view cube: right of it is not possible, so under it or left of it
    let view = h.state().shell.viewport_rects[&0];
    let ok = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .rect();
    let corner = egui::Rect::from_min_size(
        egui::pos2(view.right() - sf_gui::dialogplace::CUBE_CORNER, view.top()),
        egui::vec2(
            sf_gui::dialogplace::CUBE_CORNER,
            sf_gui::dialogplace::UNDER_CUBE,
        ),
    );
    assert!(
        !corner.intersects(ok),
        "OK {ok:?} is over the cube corner {corner:?}"
    );
}

/// 6.3: the Parameters table has the headings Name, Expression, Value and Unit, and the fields
/// of a parameter and of a new one are wide enough to type in (not cut to `na...` and `ex...`).
#[test]
fn the_parameters_have_headings_and_fields_wide_enough_to_type_in() {
    parameters_fit(1400.0);
}

/// The same in a narrow window, where the panel is too narrow for four columns.
#[test]
fn the_parameters_are_still_wide_enough_to_type_in_when_the_panel_is_narrow() {
    parameters_fit(1000.0);
}

fn parameters_fit(width: f32) {
    let mut h = window_sized(None, true, width);
    call(&h, "param.set", json!({"name": "width", "expression": 40}));
    settle(&mut h, "the parameter", |a| {
        a.shell.docs[0].params.len() == 1
    });
    h.run_steps(6);
    for head in ["Name", "Expression", "Value", "Unit"] {
        assert!(
            h.get_all_by_label(head).next().is_some(),
            "heading {head} of the table"
        );
    }
    let wide = |h: &Harness<'static, App>, label: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
            .rect()
            .width()
    };
    for label in [
        "New parameter name",
        "New parameter expression",
        "width expression",
    ] {
        let w = wide(&h, label);
        assert!(w >= 100.0, "{label} is {w} points wide");
    }
}
