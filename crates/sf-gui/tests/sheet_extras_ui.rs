#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The second round of sheet-metal windows, done with the pointer: a flange on a flange, a contour
//! flange along a clicked edge, a corner, a cut-out across a bend, a stamped form, the conversion of
//! a box, and the window of the sheet styles. The part is made by commands where that is not what is
//! being tried; what the windows make is compared with volumes, areas and lengths worked out here
//! from the geometry (ring sectors, boxes, the bend-allowance formula), not taken from the program.

use std::f64::consts::PI;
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
use sf_viewport::Element;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sheetx-{}-{n}", std::process::id()));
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
    h.run_steps(3);
    h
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

fn body(h: &Harness<'static, App>) -> Value {
    call(h, "part.measure", json!({}))["result"]["bodies"][0].clone()
}

fn volume(h: &Harness<'static, App>) -> f64 {
    body(h)["volume"].as_f64().unwrap_or(0.0)
}

/// The volume once it has come to `want` (a rebuild after OK takes a moment).
fn volume_is(h: &mut Harness<'static, App>, want: f64) -> f64 {
    let t = Instant::now();
    while (volume(h) - want).abs() > 1e-2 && t.elapsed() < Duration::from_secs(20) {
        h.run_steps(2);
    }
    volume(h)
}

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

/// An entry of the drop-down under a ribbon button.
fn menu(h: &mut Harness<'static, App>, button: &str, entry: &str) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("{button} menu"))
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, entry)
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

fn pick(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    // the entry in the open list, at the window (which opens at either side of the view)
    let window = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    let from = h
        .ctx
        .memory(|m| m.area_rect(window))
        .map_or(300.0, |r| r.left().min(300.0));
    h.get_all_by_label(entry)
        .rfind(|n| n.rect().left() >= from)
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn ok_is_off(h: &Harness<'static, App>) -> bool {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .accesskit_node()
        .is_disabled()
}

fn wait_error(h: &mut Harness<'static, App>, needle: &str) -> String {
    settle(h, needle, |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.as_deref().is_some_and(|e| e.contains(needle)))
    });
    h.run_steps(3);
    h.state()
        .shell
        .dialog
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap()
}

fn wait_preview(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.showing)
    });
}

fn wait_count(h: &mut Harness<'static, App>, kind: &'static str, n: usize) {
    settle(h, kind, |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == kind)
            .count()
            == n
            && a.shell.dialog.is_none()
    });
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

// the plate: 60 x 40 centred on the origin, 2 mm steel, r = 2, K = 0.4
const T: f64 = 2.0;
const W: f64 = 60.0;
const D: f64 = 40.0;

fn ba90() -> f64 {
    PI / 2.0 * (2.0 + 0.4 * T)
}

/// area of one millimetre of a 90 degree bend (a quarter of a ring of radii 2 and 4)
fn bend_section() -> f64 {
    PI / 4.0 * 12.0
}

fn plate() -> Harness<'static, App> {
    let h = window();
    call(
        &h,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    let r = call(
        &h,
        "feature.add_sheet_base",
        json!({"points": [[-30, -20], [30, -20], [30, 20], [-30, 20]]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let mut h = h;
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    h
}

fn flange(h: &mut Harness<'static, App>, name: &str, edge: usize, length: f64) -> i64 {
    let r = call(
        h,
        "feature.add_flange",
        json!({"name": name, "edge": {"index": edge}, "length": length}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let n = h.state().shell.docs[0].features.len();
    settle(h, "the flange", |a| a.shell.docs[0].features.len() > n);
    h.run_steps(3);
    r["result"]["feature"].as_i64().unwrap()
}

fn names_of(h: &Harness<'static, App>, kind: &str) -> Vec<String> {
    h.state().shell.docs[0]
        .features
        .iter()
        .filter(|f| f.kind == kind)
        .map(|f| f.name.clone())
        .collect()
}

fn flat(h: &Harness<'static, App>) -> Value {
    call(h, "sheetmetal.flat_pattern", json!({}))["result"].clone()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

// ------------------------------------------------------------------ flange on flange

#[test]
fn a_flange_is_put_on_the_end_of_another_in_its_window_without_picking_an_edge() {
    let mut h = plate();
    flange(&mut h, "Wall", 0, 20.0);
    button(&mut h, 1, "Flange");
    // with no flange chosen, the edge of the plate is asked for
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
            .is_some()
    );
    pick(&mut h, "Flange it sits on", "Wall");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
            .is_none(),
        "a flange on a flange needs no edge"
    );
    type_in(&mut h, "Flange height (mm)", "10");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_flange", 2);
    // two bends of 90 degrees (the second turns back over the plate) and legs of 20 and 10
    let want = W * D * T + W * (2.0 * bend_section() + 30.0 * T);
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // the blank is the plate plus the developed lengths of both
    let p = flat(&h);
    assert!(
        (f(&p["blank"]["height"]) - (D + 2.0 * ba90() + 30.0)).abs() < 1e-9,
        "{p}"
    );
    assert_eq!(p["bend_count"], json!(2));
    // one step of undo takes the second flange away
    call(&h, "session.undo", json!({}));
    let want1 = W * D * T + W * (bend_section() + 20.0 * T);
    assert!((volume_is(&mut h, want1) - want1).abs() < 1e-2);
}

#[test]
fn a_flange_on_a_flange_is_changed_through_its_window_and_keeps_its_parent() {
    let mut h = plate();
    let first = flange(&mut h, "Wall", 0, 20.0);
    let r = call(
        &h,
        "feature.add_flange",
        json!({"parent": first, "length": 10}),
    );
    let second = r["result"]["feature"].as_i64().unwrap();
    h.run_steps(5);
    h.state_mut().shell.feature_edit_request(second);
    settle(&mut h, "the window", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| d.editing.is_some())
    });
    h.run_steps(3);
    // the parent is shown by name; no edge is asked for
    h.get_by_label_contains("Wall");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
            .is_none()
    );
    type_in(&mut h, "Flange height (mm)", "15");
    ok(&mut h);
    settle(&mut h, "the change", |a| a.shell.dialog.is_none());
    let want = W * D * T + W * (2.0 * bend_section() + 35.0 * T);
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    let g = call(&h, "feature.get", json!({"feature": second}));
    assert_eq!(g["result"]["feature"]["parent"], json!(first));
}

// ------------------------------------------------------------------ contour flange

#[test]
fn a_contour_flange_is_swept_along_a_clicked_edge_and_unfolds_to_legs_plus_allowances() {
    let mut h = plate();
    // the profile, drawn in a plane square to the front edge (y = -20): up 20, then out 10
    let sk = call(&h, "sketch.new", json!({"plane": "YZ"}))["result"]["sketch"].clone();
    call(
        &h,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[-20, 2], [-20, 22], [-30, 22]]}),
    );
    h.run_steps(5);
    // look from above and click the front edge, away from the sketch
    button(&mut h, 4, "Top");
    h.run_steps(30);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    let at = on_screen(&h, [10.0, -D / 2.0, T]);
    click(&mut h, at);
    assert!(matches!(
        h.state().shell.docs[0].selected,
        Some((_, Some(Element::Edge(_))))
    ));
    menu(&mut h, "Flange", "Contour Flange");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    let sketch_name = names_of(&h, "sketch")[0].clone();
    pick(&mut h, "Sketch of the profile", &sketch_name);
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_contour", 1);
    let want = W * D * T + W * (2.0 * bend_section() + 30.0 * T);
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    let p = flat(&h);
    let developed = 2.0 * ba90() + 30.0;
    assert!(
        (f(&p["blank"]["height"]) - (D + developed)).abs() < 1e-9,
        "{p}"
    );
    assert!(
        (f(&p["area"]) - (W * D + W * developed)).abs() < 1e-6,
        "{p}"
    );
    // undo, redo
    call(&h, "session.undo", json!({}));
    assert!((volume_is(&mut h, W * D * T) - W * D * T).abs() < 1e-2);
    call(&h, "session.redo", json!({}));
    assert!((volume_is(&mut h, want) - want).abs() < 1e-2);
    // save and open again
    let saved = call(&h, "document.save", json!({"path": "contour"}));
    assert_eq!(saved["ok"], json!(true), "{saved}");
    let opened = call(&h, "document.open", json!({"path": "contour.sforge"}));
    assert_eq!(opened["ok"], json!(true), "{opened}");
    let id = opened["result"]["doc"].as_str().unwrap().to_owned();
    let m = call(&h, "part.measure", json!({"doc": id}));
    assert!(
        (f(&m["result"]["bodies"][0]["volume"]) - want).abs() < 1e-2,
        "{m}"
    );
}

// ------------------------------------------------------------------ corner

#[test]
fn a_corner_between_two_flanges_is_opened_in_its_window_and_each_loses_half_the_seam() {
    let mut h = plate();
    flange(&mut h, "Wall A", 0, 10.0);
    flange(&mut h, "Wall B", 1, 10.0);
    let names = ["Wall A".to_owned(), "Wall B".to_owned()];
    let cross = bend_section() + 10.0 * T;
    let full = W * D * T + (W + D) * cross;
    assert!((volume(&h) - full).abs() < 1e-2);
    menu(&mut h, "Flange", "Corner");
    pick(&mut h, "First flange", &names[0]);
    pick(&mut h, "Second flange", &names[1]);
    // the seam is asked for only when the corner is open
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Seam width (mm)")
            .is_none()
    );
    pick(&mut h, "Corner kind", "Open, with a seam");
    type_in(&mut h, "Seam width (mm)", "0");
    let e = wait_error(&mut h, "needs a gap above 0").to_string();
    assert!(e.contains("Corner"), "{e}");
    assert!(ok_is_off(&h));
    type_in(&mut h, "Seam width (mm)", "4");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_corner", 1);
    // 2 mm leaves each flange: 4 mm of the cross-section in all
    let want = full - 4.0 * cross;
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    let p = flat(&h);
    assert!(
        (f(&p["area"]) - (W * D + (W - 2.0) * (ba90() + 10.0) + (D - 2.0) * (ba90() + 10.0))).abs()
            < 1e-6,
        "{p}"
    );
}

// ------------------------------------------------------------------ cut-out

#[test]
fn a_cutout_across_the_bend_is_typed_in_its_window_and_a_hole_that_does_not_fit_is_explained() {
    let mut h = plate();
    flange(&mut h, "Wall", 0, 20.0);
    let before = volume(&h);
    menu(&mut h, "Flange", "Cut-out");
    let name = "Wall".to_owned();
    pick(&mut h, "Flange whose flat blank it is measured in", &name);
    type_in(&mut h, "Start along the flange (mm)", "20");
    type_in(
        &mut h,
        "Start across the bend (mm, negative: into the plate)",
        "-5",
    );
    // 30 long reaches past the end of the 4.4 + 20 mm blank
    type_in(&mut h, "Length across the flat blank (mm)", "30");
    let e = wait_error(&mut h, "runs past the end of the flange").to_string();
    assert!(e.contains("mm"), "{e}");
    assert!(ok_is_off(&h));
    type_in(&mut h, "Length across the flat blank (mm)", "17");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_cutout", 1);
    // 10 wide: 5 of the plate, the whole bend zone and (12 - ba) of the leg
    let removed = 10.0 * 5.0 * T + 10.0 * bend_section() + 10.0 * (12.0 - ba90()) * T;
    let got = volume_is(&mut h, before - removed);
    assert!(
        (before - got - removed).abs() < 1e-2,
        "{} want {removed}",
        before - got
    );
    let p = flat(&h);
    assert!(
        (f(&p["area"]) - (W * D + W * (ba90() + 20.0) - 170.0)).abs() < 1e-6,
        "{p}"
    );
}

// ------------------------------------------------------------------ forms

#[test]
fn a_dimple_is_stamped_in_its_window_and_one_off_the_plate_is_explained() {
    let mut h = plate();
    menu(&mut h, "Flange", "Form");
    // the starting place is off this plate
    let e = wait_error(&mut h, "does not lie wholly on the plate").to_string();
    assert!(e.contains("dimple"), "{e}");
    assert!(ok_is_off(&h));
    // the tab angle is asked for only by a louvre
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Tab angle (degrees)")
            .is_none()
    );
    type_in(&mut h, "Position x (mm)", "10");
    type_in(&mut h, "Position y (mm)", "5");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_form", 1);
    // pressed in from below: the volume stays, the top rises by the height (default 3)
    assert!((volume_is(&mut h, W * D * T) - W * D * T).abs() < 1e-2);
    assert!((f(&body(&h)["bbox"]["max"][2]) - (T + 3.0)).abs() < 1e-3);
    let p = flat(&h);
    assert_eq!(p["form_marks"].as_array().unwrap().len(), 1);
}

#[test]
fn a_louvre_is_chosen_in_the_form_window_and_stands_its_tab_up_by_the_angle() {
    let mut h = plate();
    menu(&mut h, "Flange", "Form");
    pick(&mut h, "Form", "Louvre");
    type_in(&mut h, "Position x (mm)", "0");
    type_in(&mut h, "Position y (mm)", "0");
    type_in(&mut h, "Size across (mm)", "20");
    type_in(&mut h, "Length (mm)", "15");
    type_in(&mut h, "Tab angle (degrees)", "30");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_form", 1);
    // the tab leaves the plate and comes back turned about its hinge on the underside: the part of
    // it that lies in the plate beside the hinge counts once: polygon (0,0) (-t sin a, t cos a)
    // (-t tan(a/2), t) (0, t) in the (y, z) section
    let a = 30.0_f64.to_radians();
    let poly = [
        [0.0, 0.0],
        [-T * a.sin(), T * a.cos()],
        [-T * (a / 2.0).tan(), T],
        [0.0, T],
    ];
    let mut area = 0.0;
    for i in 0..4 {
        let (p, q) = (poly[i], poly[(i + 1) % 4]);
        area += p[0] * q[1] - q[0] * p[1];
    }
    let want = W * D * T - (area.abs() / 2.0) * 20.0;
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    assert!((f(&body(&h)["bbox"]["max"][2]) - (15.0 * a.sin() + T * a.cos())).abs() < 1e-3);
}

// ------------------------------------------------------------------ convert a box

#[test]
fn a_box_is_converted_to_a_tray_in_its_window_with_the_same_outer_size() {
    let mut h = window();
    let r = call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 80, "b": 60, "c": 30, "origin": [10, 20, 5]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    menu(&mut h, "Sheet Base", "Convert to Sheet Metal");
    type_in(&mut h, "Sheet thickness (mm)", "2");
    type_in(&mut h, "Bend radius (mm, empty: the thickness)", "2");
    wait_preview(&mut h);
    ok(&mut h);
    wait_count(&mut h, "sheet_base", 1);
    let (w, d, leg) = (72.0, 52.0, 26.0);
    let want = w * d * T + 2.0 * (w + d) * (bend_section() + leg * T);
    let got = volume_is(&mut h, want);
    assert!((got - want).abs() < 1e-1, "{got} want {want}");
    let b = body(&h);
    for (i, (lo, hi)) in [(10.0, 90.0), (20.0, 80.0), (5.0, 35.0)].iter().enumerate() {
        assert!((f(&b["bbox"]["min"][i]) - lo).abs() < 1e-3, "{b}");
        assert!((f(&b["bbox"]["max"][i]) - hi).abs() < 1e-3, "{b}");
    }
    assert_eq!(flat(&h)["bend_count"], json!(4));
}

#[test]
fn a_solid_that_is_not_a_box_is_refused_in_the_convert_window_with_what_is_supported() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 20}),
    );
    settle(&mut h, "the cylinder", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    menu(&mut h, "Sheet Base", "Convert to Sheet Metal");
    let e = wait_error(&mut h, "not a plain box").to_string();
    assert!(e.contains("faces"), "{e}");
    assert!(ok_is_off(&h));
}

// ------------------------------------------------------------------ styles

#[test]
fn the_styles_window_changes_what_a_material_gives_new_flanges_and_resets_it() {
    let mut h = plate();
    menu(&mut h, "Sheet Base", "Sheet Styles");
    settle(&mut h, "the styles", |a| {
        !a.shell.sheet.styles.styles.is_empty()
    });
    h.run_steps(3);
    // steel is the default: its numbers are the table's
    let shown = h.get_by_role_and_label(
        egui::accesskit::Role::TextInput,
        "K-factor, radius up to 3 thicknesses",
    );
    assert_eq!(shown.accesskit_node().value().as_deref(), Some("0.4"));
    type_in(&mut h, "Smallest bend radius (x thickness)", "1.5");
    type_in(&mut h, "Relief width (x thickness)", "2");
    type_in(&mut h, "Relief depth (x thickness)", "3");
    type_in(&mut h, "K-factor, radius up to 3 thicknesses", "x");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply")
        .click();
    h.run_steps(3);
    h.get_by_label_contains("needs a number");
    type_in(&mut h, "K-factor, radius up to 3 thicknesses", "0.4");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply")
        .click();
    let n = h.state().shell.sheet.styles.answers;
    settle(&mut h, "the changed style", |a| {
        a.shell.sheet.styles.answers > n
            && a.shell
                .sheet
                .styles
                .styles
                .iter()
                .any(|s| s["material"] == "steel" && s["changed"] == json!(true))
    });
    // each number went into its own place in the style
    let steel = h
        .state()
        .shell
        .sheet
        .styles
        .styles
        .iter()
        .find(|s| s["material"] == "steel")
        .unwrap()
        .clone();
    assert_eq!(steel["min_radius"], json!(1.5));
    assert_eq!(steel["k_small"], json!(0.33));
    assert_eq!(steel["k_middle"], json!(0.4));
    assert_eq!(steel["k_large"], json!(0.5));
    assert_eq!(steel["relief_width"], json!(2.0));
    assert_eq!(steel["relief_depth"], json!(3.0));
    // a new flange asking for the style's relief has notches 4 wide and 6 deep
    let r = call(
        &h,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 10, "offset": 15, "width": 30, "relief": "style"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    h.run_steps(5);
    let with = W * D * T + 30.0 * (bend_section() + 10.0 * T) - 2.0 * 4.0 * 6.0 * T;
    assert!((volume_is(&mut h, with) - with).abs() < 1e-2);
    // another material has its own numbers, and a reset puts the factory ones back
    pick(&mut h, "Style material", "aluminium");
    let k = h.get_by_role_and_label(
        egui::accesskit::Role::TextInput,
        "K-factor, radius below the thickness",
    );
    assert_eq!(k.accesskit_node().value().as_deref(), Some("0.3"));
    pick(&mut h, "Style material", "steel");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Reset to factory")
        .click();
    let n = h.state().shell.sheet.styles.answers;
    settle(&mut h, "the reset", |a| {
        a.shell.sheet.styles.answers > n
            && a.shell
                .sheet
                .styles
                .styles
                .iter()
                .all(|s| s["changed"] == json!(false))
    });
    let w = h.get_by_role_and_label(
        egui::accesskit::Role::TextInput,
        "Relief width (x thickness)",
    );
    assert_eq!(w.accesskit_node().value().as_deref(), Some("1"));
}

#[test]
fn the_new_buttons_sit_in_the_sheet_metal_group_under_the_arrows_and_have_names() {
    let mut h = plate();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    for arrow in ["Flange menu", "Sheet Base menu"] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, arrow);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Flange menu")
        .click();
    h.run_steps(3);
    for e in ["Contour Flange", "Corner", "Cut-out", "Form"] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, e);
    }
}

// ------------------------------------------------------------------ tooltips

/// Hover the control and the short tip with the reminder shows; the wheel shows the longer one.
fn tip_of(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    use sf_gui::tips::{HINT, tip};
    h.hover_at(at);
    h.run_steps(16);
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(h.query_by_label(long).is_none());
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(16);
    h.get_by_label(long);
    // away again, so the next one starts clean
    h.hover_at(egui::pos2(5.0, 5.0));
    h.run_steps(4);
}

#[test]
fn the_new_sheet_metal_fields_have_a_short_tip_on_hover_and_a_longer_one_on_the_wheel() {
    let mut h = plate();
    flange(&mut h, "Wall", 0, 20.0);
    // the parent of a flange
    button(&mut h, 1, "Flange");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Flange it sits on")
        .rect()
        .center();
    tip_of(&mut h, at, "field:sheet_flange.parent");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
    // the cut-out and the form
    menu(&mut h, "Flange", "Cut-out");
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Start across the bend (mm, negative: into the plate)",
        )
        .rect()
        .center();
    tip_of(&mut h, at, "field:sheet_cutout.y_start");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
    menu(&mut h, "Flange", "Form");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Form")
        .rect()
        .center();
    tip_of(&mut h, at, "field:sheet_form.kind");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
    // the window of the styles
    menu(&mut h, "Sheet Base", "Sheet Styles");
    settle(&mut h, "the styles", |a| {
        !a.shell.sheet.styles.styles.is_empty()
    });
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Smallest bend radius (x thickness)",
        )
        .rect()
        .center();
    tip_of(&mut h, at, "styles:Smallest radius");
}
