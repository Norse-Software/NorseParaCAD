#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The shape-analysis windows of the Inspect tab done with the mouse: Draft Analysis, Curvature,
//! Min Radius and Wall Thickness. Each is opened from the ribbon, shows its legend and report,
//! paints the model, follows the controls (combo boxes, checkboxes, sliders clicked on their
//! rails) and changes nothing in the document: the undo history is the same afterwards and the
//! document is not marked as changed. Expected numbers are the textbook ones (draft = 90 - angle,
//! a 3 mm round has radius 3, a 10 mm plate is 10 thick), not read back from the code.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::inspectui::{Tool, draft_colour, linear_ramp, log_ramp, ramp};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// The index of the Inspect tab among the tabs of a part.
const INSPECT: usize = 2;

/// A part with a session; `shape` is run on it (commands that make the model) and the view is
/// fitted.
fn window(shape: &[(&str, Value)]) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-inspect-{}-{n}", std::process::id()));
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
    for (name, args) in shape {
        let r = call(&h, name, args.clone());
        assert_eq!(r["ok"], json!(true), "{name}: {r}");
    }
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}: last {:?}, busy {:?}, error {:?}, status {}",
            h.state().shell.inspect.last,
            h.state().shell.inspect.busy,
            h.state().shell.inspect.error,
            h.state().shell.status
        );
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

fn history(h: &Harness<'static, App>) -> Value {
    call(h, "session.history", json!({}))["result"].clone()
}

/// Open a tool from the Inspect tab and wait for its first answer.
fn open(h: &mut Harness<'static, App>, tool: Tool) {
    h.state_mut().shell.ribbon_tab = INSPECT;
    h.run_steps(3);
    let before = h.state().shell.inspect.answers;
    h.get_by_role_and_label(egui::accesskit::Role::Button, tool.title())
        .click();
    h.run_steps(3);
    settle(h, "the first answer", |a| a.shell.inspect.answers > before);
    h.run_steps(4);
}

fn answers(h: &Harness<'static, App>) -> u64 {
    h.state().shell.inspect.answers
}

/// Wait for one more answer.
fn next_answer(h: &mut Harness<'static, App>, before: u64) {
    settle(h, "an answer", |a| a.shell.inspect.answers > before);
    h.run_steps(4);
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

fn click_box(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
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
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

/// Click a slider's rail at a fraction of its length.
fn slide(h: &mut Harness<'static, App>, label: &str, fraction: f32) {
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, label)
        .rect();
    // the rail is the first SLIDER_WIDTH points of the widget (the number and the name follow);
    // the handle's centre runs a little in from its ends
    let (x0, x1) = (
        r.min.x + 8.0,
        r.min.x + sf_gui::inspectui::SLIDER_WIDTH - 8.0,
    );
    press(h, egui::pos2(x0 + (x1 - x0) * fraction, r.center().y));
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

/// The text of a label on screen that holds `text`.
fn label_with(h: &Harness<'static, App>, text: &str) -> Option<String> {
    h.query_all_by_role(egui::accesskit::Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .find(|v| v.contains(text))
}

fn box_part() -> Vec<(&'static str, Value)> {
    vec![(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    )]
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ------------------------------------------------------------------------------- the colours

#[test]
fn the_colour_scales_follow_their_definitions() {
    // draft: red under the required angle, green in the band, blue above, grey without a value
    let c = |d| draft_colour(d, 3.0, 45.0);
    assert_eq!(c(Some(-10.0)), c(Some(2.99)));
    assert_eq!(c(Some(3.0)), c(Some(45.0)));
    assert_ne!(c(Some(2.9)), c(Some(3.0)));
    assert_ne!(c(Some(45.0)), c(Some(45.5)));
    assert_ne!(c(None), c(Some(10.0)));
    // the ramp starts red and ends blue and passes green between
    let (a, b, g) = (ramp(0.0), ramp(1.0), ramp(2.0 / 3.0));
    assert!(a[0] > 200 && a[1] < 80 && a[2] < 80, "{a:?}");
    assert!(b[2] > 200 && b[0] < 100, "{b:?}");
    assert!(g[1] > g[0] && g[1] > g[2], "{g:?}");
    // the thickness scale: lo is the red end, hi the blue end, the middle between them
    assert_eq!(linear_ramp(1.0, 1.0, 5.0), ramp(0.0));
    assert_eq!(linear_ramp(5.0, 1.0, 5.0), ramp(1.0));
    assert_eq!(linear_ramp(3.0, 1.0, 5.0), ramp(0.5));
    // the radius scale is logarithmic: the geometric mean is the middle
    assert_eq!(log_ramp(2.0, 1.0, 4.0), ramp(0.5));
    assert_eq!(log_ramp(1.0, 1.0, 4.0), ramp(0.0));
    assert_eq!(log_ramp(0.0, 1.0, 4.0), draft_colour(None, 0.0, 1.0));
}

// ----------------------------------------------------------------------------------- draft

#[test]
fn the_draft_window_colours_the_faces_and_lists_those_under_the_required_angle() {
    let mut h = window(&box_part());
    let before = history(&h);
    let dirty = h.state().shell.docs[0].dirty;
    open(&mut h, Tool::Draft);
    assert_eq!(h.state().shell.inspect.tool, Some(Tool::Draft));
    // pull along +Z: top 90, four walls 0, bottom -90; one degree required: five are short
    assert!(label_with(&h, "Lowest draft -90.0 deg, highest 90.0 deg").is_some());
    assert!(label_with(&h, "Faces below 1.0 deg: 5").is_some());
    assert!(label_with(&h, "Below 1.0 deg").is_some(), "the legend");
    assert!(label_with(&h, "Above 90.0 deg").is_some());
    let rows: Vec<String> = h
        .query_all_by_role(egui::accesskit::Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .filter(|v| v.starts_with("Face ") && v.contains("deg"))
        .collect();
    assert_eq!(rows.len(), 5, "{rows:?}");
    assert!(rows[0].ends_with("-90.0 deg"), "worst first: {rows:?}");
    // the model is painted
    assert!(h.state().shell.inspect.painted > 0);
    let (name, args) = h.state().shell.inspect.last.clone().unwrap();
    assert_eq!(name, "inspect.draft");
    assert_eq!(args["axis"], "z");
    // pull both ways: the top and bottom are at 90, the walls still at 0, and four are short
    let a = answers(&h);
    click_box(&mut h, "Pull both ways");
    next_answer(&mut h, a);
    assert!(label_with(&h, "Lowest draft 0.0 deg, highest 90.0 deg").is_some());
    assert!(label_with(&h, "Faces below 1.0 deg: 4").is_some());
    assert_eq!(
        h.state().shell.inspect.last.clone().unwrap().1["two_sided"],
        true
    );
    click_box(&mut h, "Pull both ways");
    // another direction from the list: along +X the face that looks along +X is at 90
    let a = answers(&h);
    choose(&mut h, "Pull direction", "-X");
    next_answer(&mut h, a);
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert_eq!(r["pull"], json!([-1.0, 0.0, 0.0]));
    assert_eq!(r["highest_deg"].as_f64().unwrap().round(), 90.0);
    assert_eq!(r["lowest_deg"].as_f64().unwrap().round(), -90.0);
    // a slider clicked half way along its rail (0 to 45) puts the requirement near 22 degrees
    let a = answers(&h);
    slide(&mut h, "Required draft", 0.5);
    next_answer(&mut h, a);
    let req = h.state().shell.inspect.required;
    assert!(near(req, 22.5, 6.0), "{req}");
    // nothing in the document moved
    assert_eq!(history(&h), before);
    assert_eq!(h.state().shell.docs[0].dirty, dirty);
}

#[test]
fn drafted_walls_are_found_short_of_a_larger_requirement_with_the_pull_from_a_selected_face() {
    let sides: Vec<Value> = ["left", "right", "front", "back"]
        .iter()
        .map(|f| json!({"where": {"facing": f}}))
        .collect();
    let mut h = window(&[
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
        ),
        ("feature.add_draft", json!({"faces": sides, "angle_deg": 5})),
    ]);
    open(&mut h, Tool::Draft);
    // the walls have 5 degrees: only the bottom is short of 1
    assert!(label_with(&h, "Faces below 1.0 deg: 1").is_some());
    // required about 22: the walls and the bottom
    let a = answers(&h);
    slide(&mut h, "Required draft", 0.5);
    next_answer(&mut h, a);
    let req = h.state().shell.inspect.required;
    assert!(near(req, 22.5, 6.0), "{req}");
    assert!(label_with(&h, &format!("Faces below {req:.1} deg: 5")).is_some());
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert_eq!(r["count_below"], json!(5));
    let walls = r["faces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| near(f["lowest_deg"].as_f64().unwrap(), 5.0, 1e-6))
        .count();
    assert_eq!(walls, 4);
    // "Use selected face" is grey with nothing selected
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Use selected face")
            .accesskit_node()
            .is_disabled()
    );
    // click the top face: its normal is the pull
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(
            [18.0, 15.0, 20.0],
            f64::from(rect.width()),
            f64::from(rect.height()),
        )
        .unwrap();
    press(
        &mut h,
        egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32),
    );
    assert!(
        h.state().shell.docs[0].face_selected(),
        "the top face is picked"
    );
    let a = answers(&h);
    click(&mut h, "Use selected face");
    next_answer(&mut h, a);
    let (_, args) = h.state().shell.inspect.last.clone().unwrap();
    assert!(args["face"]["near"].is_array(), "{args}");
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert_eq!(
        r["pull_from"].as_str().unwrap().split(' ').next(),
        Some("normal")
    );
    let p = r["pull"].as_array().unwrap();
    assert!(
        near(p[2].as_f64().unwrap(), 1.0, 1e-9),
        "the top looks up: {p:?}"
    );
}

// ------------------------------------------------------------------------------- curvature

#[test]
fn the_curvature_window_shows_the_modes_and_the_zebra_stripes() {
    let mut h = window(&[("feature.add_primitive", json!({"kind": "sphere", "a": 15}))]);
    let before = history(&h);
    let dirty = h.state().shell.docs[0].dirty;
    open(&mut h, Tool::Curvature);
    // Gaussian K = 1 / R^2 = 1/225 on the whole sphere
    let r = h.state().shell.inspect.result.clone().unwrap();
    let g = &r["ranges"]["gaussian"];
    assert!(near(g["min"].as_f64().unwrap(), 1.0 / 225.0, 1e-6), "{g}");
    assert!(near(g["max"].as_f64().unwrap(), 1.0 / 225.0, 1e-6), "{g}");
    assert!(label_with(&h, "Gaussian curvature scale").is_some());
    assert!(h.state().shell.inspect.painted > 0);
    // mean H = 1 / R
    let a = answers(&h);
    choose(&mut h, "Curvature mode", "Mean");
    next_answer(&mut h, a);
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert_eq!(r["mode"], "mean");
    assert!(near(
        r["ranges"]["mean"]["min"].as_f64().unwrap(),
        1.0 / 15.0,
        1e-6
    ));
    assert!(label_with(&h, "Mean curvature scale").is_some());
    // radius
    let a = answers(&h);
    choose(&mut h, "Curvature mode", "Radius");
    next_answer(&mut h, a);
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert!(near(
        r["ranges"]["radius"]["min"].as_f64().unwrap(),
        15.0,
        1e-4
    ));
    assert!(label_with(&h, "Radius scale").is_some());
    // zebra: the stripe coordinate varies across the sphere as the view's reflections do, and
    // more stripes spread it wider in proportion
    let a = answers(&h);
    choose(&mut h, "Curvature mode", "Zebra stripes");
    next_answer(&mut h, a);
    h.run_steps(3);
    assert!(h.state().shell.inspect.painted > 0);
    let (lo, hi) = h
        .state()
        .shell
        .inspect
        .zebra_span
        .expect("stripes were painted");
    assert!(
        hi - lo > 1.0,
        "the stripes flow over the surface: {lo} .. {hi}"
    );
    // the zebra coordinate is stripes / 2 times a component of a unit vector: within +-6 for 12
    assert!(lo >= -6.0001 && hi <= 6.0001, "{lo} {hi}");
    let first = hi - lo;
    assert!(label_with(&h, "12 stripes along Z").is_some());
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Slider, "Stripes")
            .is_some()
    );
    // another direction of the stripes changes the stripe coordinate
    choose(&mut h, "Stripe direction", "X");
    assert!(label_with(&h, "12 stripes along X").is_some());
    h.run_steps(3);
    let (lo2, hi2) = h.state().shell.inspect.zebra_span.unwrap();
    assert!((hi2 - lo2 - first).abs() > 1e-3 || (lo2 - lo).abs() > 1e-3);
    // switching off the colours takes the stripes off
    click_box(&mut h, "Show colours");
    assert_eq!(h.state().shell.inspect.painted, 0);
    assert_eq!(history(&h), before);
    assert_eq!(h.state().shell.docs[0].dirty, dirty);
}

// -------------------------------------------------------------------------------- min radius

#[test]
fn the_min_radius_window_finds_a_three_millimetre_round_and_marks_where_it_is() {
    let mut h = window(&[
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
        ),
        (
            "feature.add_fillet",
            json!({"edges": [{"near": [20, 0, 20]}], "radius": 3}),
        ),
    ]);
    let before = history(&h);
    open(&mut h, Tool::Radius);
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert!(near(r["min_radius"].as_f64().unwrap(), 3.0, 1e-5), "{r}");
    assert!(label_with(&h, "Smallest radius 3.00 mm (convex)").is_some());
    assert!(label_with(&h, "Smallest concave: none").is_some());
    assert!(h.state().shell.inspect.painted > 0);
    // the marker at the place, with the radius in words
    assert_eq!(
        h.state().shell.inspect.marked,
        vec!["min radius 3.00 mm".to_owned()]
    );
    // list the faces below 10 mm: a click along the rail of the slider (0 to 50)
    let a = answers(&h);
    slide(&mut h, "List radii below", 0.5);
    next_answer(&mut h, a);
    let below = h.state().shell.inspect.below;
    assert!(below > 15.0 && below < 35.0, "{below}");
    assert!(label_with(&h, "Faces with a radius below").is_some());
    let row = label_with(&h, "(cylinder): 3.00 mm, convex").expect("the round is listed");
    assert!(row.starts_with("Face "), "{row}");
    assert_eq!(history(&h), before);
    // the same button closes the window and takes the marker away
    click(&mut h, "Min Radius");
    assert_eq!(h.state().shell.inspect.tool, None);
    assert_eq!(h.state().shell.inspect.painted, 0);
    assert!(h.state().shell.inspect.marked.is_empty());
}

#[test]
fn a_part_with_only_flat_faces_says_it_has_no_rounded_place() {
    let mut h = window(&box_part());
    open(&mut h, Tool::Radius);
    assert!(label_with(&h, "Every face is flat").is_some());
    assert!(h.state().shell.inspect.marked.is_empty());
}

// -------------------------------------------------------------------------------- thickness

#[test]
fn the_wall_thickness_window_measures_a_ten_millimetre_plate_and_lists_thin_faces() {
    let mut h = window(&[(
        "feature.add_primitive",
        json!({"kind": "box", "a": 100, "b": 100, "c": 10}),
    )]);
    let before = history(&h);
    let dirty = h.state().shell.docs[0].dirty;
    open(&mut h, Tool::Thickness);
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert!(
        near(r["min_thickness"].as_f64().unwrap(), 10.0, 1e-6),
        "{r}"
    );
    assert!(label_with(&h, "Thinnest 10.00 mm").is_some());
    // the default requirement is 2 mm: nothing is thinner
    assert!(label_with(&h, "Faces thinner than 2.0 mm: 0").is_some());
    assert!(h.state().shell.inspect.painted > 0);
    assert!(
        h.state()
            .shell
            .inspect
            .marked
            .iter()
            .any(|m| m == "thinnest 10.00 mm")
    );
    // a requirement about 25 mm (half way along 0 to 50): both big faces are thinner, 2 x 100 x 100
    slide(&mut h, "Minimum wall", 0.5);
    let wall = h.state().shell.inspect.min_wall;
    assert!(wall > 15.0 && wall < 35.0, "{wall}");
    let a = answers(&h);
    click(&mut h, "Run");
    next_answer(&mut h, a);
    let r = h.state().shell.inspect.result.clone().unwrap();
    let thin = r["thin"]["count_faces"].as_u64().unwrap();
    // the plate's walls read 100 along their normals (its width), the two big faces 10
    assert_eq!(thin, 2, "{r}");
    assert!(near(r["thin"]["area"].as_f64().unwrap(), 20000.0, 1e-3));
    assert!(label_with(&h, "Faces thinner than").is_some());
    assert!(label_with(&h, "Thickness scale").is_some());
    // nothing changed in the document
    assert_eq!(history(&h), before);
    assert_eq!(h.state().shell.docs[0].dirty, dirty);
}

#[test]
fn a_shell_reads_its_wall() {
    let mut h = window(&[
        (
            "feature.add_primitive",
            json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
        ),
        (
            "feature.add_shell",
            json!({"faces": [{"where": {"facing": "top"}}], "thickness": 2}),
        ),
    ]);
    open(&mut h, Tool::Thickness);
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert!(near(r["min_thickness"].as_f64().unwrap(), 2.0, 1e-6), "{r}");
    assert!(label_with(&h, "Thinnest 2.00 mm").is_some());
}

#[test]
fn a_document_that_is_not_a_part_greys_the_analysis_buttons() {
    let a = Doc::new("Assembly1.sforge", Kind::Assembly, vec![], vec![]);
    let shell = Shell::new(vec![a]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    // an assembly has the Inspect tab second
    h.state_mut().shell.ribbon_tab = 2;
    h.run_steps(3);
    for tool in Tool::ALL {
        let b = h.get_by_role_and_label(egui::accesskit::Role::Button, tool.title());
        assert!(b.accesskit_node().is_disabled(), "{}", tool.title());
    }
}

#[test]
fn the_colours_follow_the_model_when_it_changes_while_the_window_is_open() {
    let mut h = window(&box_part());
    open(&mut h, Tool::Radius);
    assert!(h.state().shell.inspect.result.as_ref().unwrap()["min_radius"].is_null());
    let a = answers(&h);
    // a round of 3 mm is added behind the window's back
    let r = call(
        &h,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 0, 20]}], "radius": 3}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the new answer", |app| {
        app.shell.inspect.answers > a
    });
    h.run_steps(4);
    let r = h.state().shell.inspect.result.clone().unwrap();
    assert!(near(r["min_radius"].as_f64().unwrap(), 3.0, 1e-5), "{r}");
    assert!(h.state().shell.inspect.painted > 0);
}

#[test]
fn closing_the_window_with_its_cross_takes_the_colours_off() {
    let mut h = window(&box_part());
    open(&mut h, Tool::Draft);
    assert!(h.state().shell.inspect.painted > 0);
    // the window's own close button
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close window")
        .click();
    h.run_steps(5);
    assert_eq!(h.state().shell.inspect.tool, None);
    assert_eq!(h.state().shell.inspect.painted, 0);
    assert!(h.state().shell.inspect.overlay.is_none());
}
