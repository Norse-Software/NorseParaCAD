#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sheet metal done with the mouse and nothing else: a rectangle is sketched, made into a sheet
//! base, an edge is clicked in the 3D view and folded into a flange, the flat pattern window is
//! read (the bend table, the blank, the weight), the pattern is saved as a DXF through the file
//! dialog and read back, and the steps are taken back with undo. A bend is made about a line
//! drawn in a sketch. What is made is compared with volumes and lengths worked out here from the
//! bend geometry, not taken from the program. (F13.9.)

mod dialog_reach;
use dialog_reach::reach;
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
use sf_gui::sketchedit::V2;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Element;

static N: AtomicUsize = AtomicUsize::new(0);

fn window_in(confined: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sheet-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let project = confined.then_some(project);
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(project, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn window() -> Harness<'static, App> {
    window_in(true)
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

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap_or(0.0)
}

/// A ribbon button. A feature of the tree can have the same name (a Flange in the list), so the
/// one nearest the top of the window is the ribbon's.
fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

/// Wait until the window being filled in says something with `needle` in it.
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

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
    });
    h.run_steps(3);
}

fn sketch_screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn click_sketch(h: &mut Harness<'static, App>, p: V2) {
    let at = sketch_screen(h, p);
    click(h, at);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reach(h, Some(egui::accesskit::Role::TextInput), label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn finish_sketch(h: &mut Harness<'static, App>) {
    idle(h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    assert!(h.state().shell.sketch.is_none(), "the sketch is finished");
}

fn start_sketch(h: &mut Harness<'static, App>) {
    button(h, 1, "Start 2D Sketch");
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

fn features(h: &Harness<'static, App>, kind: &str) -> usize {
    h.state().shell.docs[0]
        .features
        .iter()
        .filter(|f| f.kind == kind)
        .count()
}

// the plate: 60 x 40 centred on the origin, 2 mm steel, r = 2, so r / t = 1 and the rules table
// gives K = 0.40 (a radius from the thickness up to three thicknesses)
const T: f64 = 2.0;
const R: f64 = 2.0;
const K: f64 = 0.4;
const W: f64 = 60.0;
const D: f64 = 40.0;
const LEG: f64 = 20.0;

/// The bend allowance worked out here: the neutral line is K thicknesses into the sheet from the
/// inner face, so it runs on the radius r + K t, and a bend of `angle` degrees is that arc long.
fn allowance(angle: f64, r: f64, k: f64, t: f64) -> f64 {
    angle.to_radians() * (r + k * t)
}

/// A rectangle sketched, made into a sheet base 2 mm thick, the near edge clicked in the view and
/// folded 90 degrees into a flange 20 mm high.
fn flanged_in(confined: bool) -> Harness<'static, App> {
    let mut h = window_in(confined);
    start_sketch(&mut h);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-W / 2.0, -D / 2.0]);
    click_sketch(&mut h, [W / 2.0, D / 2.0]);
    finish_sketch(&mut h);
    // the sheet base: only the thickness is typed; the material is steel, the radius the thickness
    // and the K-factor comes from the rules table
    button(&mut h, 1, "Sheet Base");
    type_in(&mut h, "Sheet thickness (mm)", "2");
    ok(&mut h);
    settle(&mut h, "the sheet base", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_base")
            && !a.shell.docs[0].bodies.is_empty()
    });
    // look from above and click the edge at the front of the plate (its top, at z = t)
    button(&mut h, 4, "Top");
    h.run_steps(30);
    fit(&mut h);
    let at = on_screen(&h, [0.0, -D / 2.0, T]);
    click(&mut h, at);
    let sel = h.state().shell.docs[0].selected;
    assert!(
        matches!(sel, Some((_, Some(Element::Edge(_))))),
        "a click on the edge selects it, got {sel:?}"
    );
    button(&mut h, 1, "Flange");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    type_in(&mut h, "Flange height (mm)", "20");
    ok(&mut h);
    settle(&mut h, "the flange", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_flange")
    });
    h.run_steps(3);
    h
}

fn flanged() -> Harness<'static, App> {
    flanged_in(true)
}

/// The volume of the plate, one bend of `angle` degrees across `width`, and a leg of `leg`, all
/// from the geometry: a box, a sector of a ring, and a box.
fn folded_volume(width: f64, leg: f64, angle: f64) -> f64 {
    let ring = angle / 360.0 * PI * ((R + T) * (R + T) - R * R) * width;
    W * D * T + ring + leg * T * width
}

fn open_unfold(h: &mut Harness<'static, App>) {
    button(h, 1, "Unfold");
    settle(h, "the pattern", |a| {
        a.shell.sheet.pattern.is_some() || a.shell.sheet.error.is_some()
    });
    h.run_steps(3);
}

fn pattern(h: &Harness<'static, App>) -> Value {
    h.state().shell.sheet.pattern.clone().expect("a pattern")
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn a_rectangle_becomes_a_sheet_and_a_clicked_edge_a_flange_of_the_volume_the_bend_geometry_gives() {
    let h = flanged();
    let want = folded_volume(W, LEG, 90.0);
    // by hand: 60 x 40 x 2 = 4800; the bend is a quarter of pi (4^2 - 2^2) = 3 pi across 60;
    // the leg is 20 x 2 x 60 = 2400
    assert!((want - (4800.0 + 180.0 * PI + 2400.0)).abs() < 1e-9);
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // the leg stands t + r + length above the underside of the plate
    let top = call(&h, "part.measure", json!({}))["result"]["bodies"][0]["bbox"]["max"][2]
        .as_f64()
        .unwrap();
    assert!((top - (T + R + LEG)).abs() < 1e-4, "{top}");
    // the features are in the tree under the names the window gave them
    let names: Vec<String> = h.state().shell.docs[0]
        .features
        .iter()
        .map(|f| f.name.clone())
        .collect();
    assert!(names.contains(&"Sheet Base".to_owned()) && names.contains(&"Flange".to_owned()));
    // the sheet the base made is the one typed and the table gave
    let flat = call(&h, "sheetmetal.flat_pattern", json!({}))["result"].clone();
    assert_eq!(f(&flat["sheet"]["thickness"]), T);
    assert_eq!(f(&flat["sheet"]["k_factor"]), K);
    assert_eq!(flat["sheet"]["material"], json!("steel"));
}

#[test]
fn the_flat_pattern_window_has_the_bend_table_the_size_and_the_weight_and_shows_the_blank_flat() {
    let mut h = flanged();
    open_unfold(&mut h);
    let p = pattern(&h);
    // the bend table: one bend, 90 degrees up on r = 2; the neutral line is on r + K t = 2.8
    let ba = allowance(90.0, R, K, T);
    assert!((ba - PI / 2.0 * 2.8).abs() < 1e-12);
    let bends = p["bend_table"].as_array().unwrap();
    assert_eq!(bends.len(), 1);
    assert_eq!(f(&bends[0]["angle"]), 90.0);
    assert_eq!(f(&bends[0]["radius"]), R);
    assert_eq!(bends[0]["direction"], json!("up"));
    assert!((f(&bends[0]["allowance"]) - ba).abs() < 1e-9);
    assert!((f(&bends[0]["length"]) - W).abs() < 1e-9);
    // developed length: the flat of the plate across the bend (40) + the allowance + the leg (20)
    let flat_height = D + ba + LEG;
    assert!((f(&p["blank"]["height"]) - flat_height).abs() < 1e-9);
    assert!((f(&p["blank"]["width"]) - W).abs() < 1e-9);
    // the area of the blank, and the weight of 7850 kg per cubic metre of steel
    let area = W * flat_height;
    assert!((f(&p["area"]) - area).abs() < 1e-6);
    let kg = area * T * 1e-9 * 7850.0;
    assert!((f(&p["weight"]) - kg).abs() < 1e-9, "{} {kg}", p["weight"]);
    // the window says it in words a person reads
    h.get_by_label_contains(&format!(
        "Blank size: 60 x {}",
        sf_gui::sheetui::nice(flat_height)
    ));
    h.get_by_label_contains(&format!("Weight: {}", sf_gui::sheetui::weight_text(kg)));
    h.get_by_label_contains("Sheet: 2 mm steel, inner radius 2 mm, K-factor 0.4");
    h.get_by_label("up");
    h.get_by_label(&sf_gui::sheetui::nice(ba));
    // the switch: the 3D view shows the flat blank, a plate 60 x 64.4 x 2 in place of the folded part
    assert!(h.state().shell.docs[0].preview.is_none());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Show unfolded")
        .click();
    h.run_steps(5);
    let shown = h.state().shell.docs[0]
        .preview
        .clone()
        .expect("the flat blank is shown");
    let (lo, hi) = sf_viewport::bounds_of(&shown).unwrap();
    assert!((hi[0] - lo[0] - W).abs() < 1e-4, "{lo:?} {hi:?}");
    assert!((hi[1] - lo[1] - flat_height).abs() < 1e-4, "{lo:?} {hi:?}");
    assert!((hi[2] - lo[2] - T).abs() < 1e-4, "{lo:?} {hi:?}");
    // the view is fitted to the blank: all four corners are in the picture
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    for x in [-W / 2.0, W / 2.0] {
        for y in [-D / 2.0 - ba - LEG, D / 2.0] {
            let (px, py, _) = cam
                .project(
                    [x, y, 0.0],
                    f64::from(rect.width()),
                    f64::from(rect.height()),
                )
                .expect("in front of the camera");
            assert!(
                px > 0.0
                    && py > 0.0
                    && px < f64::from(rect.width())
                    && py < f64::from(rect.height()),
                "the corner ({x}, {y}) is out of the picture at ({px}, {py})"
            );
        }
    }
    // and the button now says how to go back
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Show folded")
        .click();
    h.run_steps(5);
    assert!(h.state().shell.docs[0].preview.is_none());
    assert!((volume(&h) - folded_volume(W, LEG, 90.0)).abs() < 1e-2);
    // Close leaves the part folded even when it was shown flat
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Show unfolded")
        .click();
    h.run_steps(5);
    assert!(h.state().shell.docs[0].preview.is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .click();
    h.run_steps(5);
    assert!(h.state().shell.docs[0].preview.is_none());
    assert!(!h.state().shell.sheet.open && !h.state().shell.sheet.unfolded);
}

/// A reader of what the DXF says, written here: the vertices of the polylines and the lines.
/// A line of the DXF: its two ends and its layer.
type DxfLine = ([f64; 2], [f64; 2], String);

fn dxf_read(text: &str) -> (Vec<[f64; 2]>, Vec<DxfLine>) {
    let rows: Vec<(i32, String)> = text
        .lines()
        .collect::<Vec<_>>()
        .chunks(2)
        .filter_map(|c| Some((c[0].trim().parse().ok()?, c.get(1)?.trim().to_owned())))
        .collect();
    let mut vertices = Vec::new();
    let mut lines = Vec::new();
    let mut entity = String::new();
    let mut layer = String::new();
    let mut xy = [0.0f64; 4];
    for (code, v) in rows {
        match code {
            0 => {
                if entity == "LINE" {
                    lines.push(([xy[0], xy[1]], [xy[2], xy[3]], layer.clone()));
                }
                entity = v;
                xy = [0.0; 4];
            }
            8 => layer = v,
            10 => xy[0] = v.parse().unwrap(),
            20 => {
                xy[1] = v.parse().unwrap();
                if entity == "LWPOLYLINE" {
                    vertices.push([xy[0], xy[1]]);
                }
            }
            11 => xy[2] = v.parse().unwrap(),
            21 => xy[3] = v.parse().unwrap(),
            _ => {}
        }
    }
    if entity == "LINE" {
        lines.push(([xy[0], xy[1]], [xy[2], xy[3]], layer));
    }
    (vertices, lines)
}

fn name_box<'a>(h: &'a Harness<'static, App>) -> egui_kittest::Node<'a> {
    h.query_all_by_role(egui::accesskit::Role::TextInput)
        .last()
        .expect("a box for the name")
}

#[test]
fn the_flat_pattern_is_saved_as_a_dxf_through_the_file_dialog_and_read_back() {
    let mut h = flanged_in(false);
    let dir = std::env::temp_dir().join(format!("sf-sheet-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().shell.last_folder = Some(dir.clone());
    open_unfold(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save DXF")
        .click();
    h.run_steps(8);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportFlat)
    );
    name_box(&h).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    name_box(&h).type_text("flat.dxf");
    h.run_steps(2);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Save")
        .last()
        .unwrap()
        .click();
    h.run_steps(10);
    let file = dir.join("flat.dxf");
    settle(&mut h, "the file", |_| file.exists());
    assert!(h.state().shell.picking.is_none(), "the dialog closes");
    settle(&mut h, "the note", |a| a.shell.sheet.saved.is_some());
    h.run_steps(3);
    h.get_by_label_contains("Saved as");
    let text = std::fs::read_to_string(&file).unwrap();
    let (vertices, lines) = dxf_read(&text);
    // the outline is a rectangle: x from -30 to 30, y from the end of the flat leg to the back edge
    let ba = allowance(90.0, R, K, T);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for v in &vertices {
        for k in 0..2 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    assert_eq!(vertices.len(), 4, "{vertices:?}");
    assert!(
        (lo[0] + W / 2.0).abs() < 1e-5 && (hi[0] - W / 2.0).abs() < 1e-5,
        "{lo:?} {hi:?}"
    );
    assert!((hi[1] - D / 2.0).abs() < 1e-5, "{hi:?}");
    assert!((lo[1] - (-D / 2.0 - ba - LEG)).abs() < 1e-5, "{lo:?}");
    // the bend is one line in the middle of the bend zone, on its own layer
    assert_eq!(lines.len(), 1, "{lines:?}");
    let (a, b, layer) = &lines[0];
    assert_eq!(layer, "BEND");
    assert!((a[1] - (-D / 2.0 - ba / 2.0)).abs() < 1e-5 && (b[1] - a[1]).abs() < 1e-9);
    assert!((a[0].min(b[0]) + W / 2.0).abs() < 1e-5 && (a[0].max(b[0]) - W / 2.0).abs() < 1e-5);
    assert!(text.contains("CUT"));
    // writing over a file asks first and does not replace it behind the person's back
    let size = std::fs::metadata(&file).unwrap().len();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save DXF")
        .click();
    h.run_steps(8);
    name_box(&h).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    name_box(&h).type_text("flat.dxf");
    h.run_steps(2);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Save")
        .last()
        .unwrap()
        .click();
    h.run_steps(10);
    h.run_steps(20);
    // the file dialog is still there asking about the name that is taken, and nothing was sent
    assert!(h.state().shell.picking.is_some());
    assert_eq!(
        h.state().shell.sheet.saved.as_deref(),
        Some(file.to_str().unwrap())
    );
    h.state_mut().shell.picking = None;
    h.run_steps(3);
    assert_eq!(std::fs::metadata(&file).unwrap().len(), size);
}

#[test]
fn undo_takes_the_flange_back_and_the_open_window_follows_the_part() {
    let mut h = flanged();
    open_unfold(&mut h);
    assert_eq!(pattern(&h)["bend_table"].as_array().unwrap().len(), 1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut h, "the undo", |a| {
        !a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_flange")
    });
    // the plate alone: 60 x 40 x 2
    assert!((volume(&h) - W * D * T).abs() < 1e-3, "{}", volume(&h));
    // the window asked again and has no bends now
    settle(&mut h, "the new pattern", |a| {
        a.shell
            .sheet
            .pattern
            .as_ref()
            .is_some_and(|p| p["bend_table"].as_array().is_some_and(Vec::is_empty))
    });
    h.run_steps(3);
    h.get_by_label_contains("There are no bends");
    assert!((f(&pattern(&h)["blank"]["height"]) - D).abs() < 1e-9);
    // and redo brings the flange and its row back
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    );
    settle(&mut h, "the redo", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_flange")
    });
    settle(&mut h, "the pattern again", |a| {
        a.shell
            .sheet
            .pattern
            .as_ref()
            .is_some_and(|p| p["bend_table"].as_array().is_some_and(|l| l.len() == 1))
    });
    assert!((volume(&h) - folded_volume(W, LEG, 90.0)).abs() < 1e-2);
}

#[test]
fn wrong_numbers_are_answered_in_english_in_the_window_and_nothing_is_made() {
    let mut h = window();
    // Unfold on a part with no sheet metal says so in the window
    open_unfold(&mut h);
    h.get_by_label_contains("The part has no sheet-metal base");
    assert!(h.state().shell.sheet.pattern.is_none());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .click();
    h.run_steps(3);
    // a sheet base with a K-factor of 0.6, which is out of range
    start_sketch(&mut h);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-W / 2.0, -D / 2.0]);
    click_sketch(&mut h, [W / 2.0, D / 2.0]);
    finish_sketch(&mut h);
    button(&mut h, 1, "Sheet Base");
    type_in(
        &mut h,
        "K-factor (0 to 0.5, empty: from the rules table)",
        "0.6",
    );
    let e = wait_error(&mut h, "K-factor must be from 0 to 0.5");
    assert!(e.contains("K-factor must be from 0 to 0.5"), "{e}");
    h.get_by_label_contains("K-factor must be from 0 to 0.5");
    // OK cannot be pressed while the window says so; Escape closes it and nothing was made
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
    assert_eq!(features(&h, "sheet_base"), 0);
    // a thickness of nothing
    button(&mut h, 1, "Sheet Base");
    type_in(&mut h, "Sheet thickness (mm)", "0");
    let e = wait_error(&mut h, "thickness must be above 0");
    assert!(e.contains("thickness must be above 0"), "{e}");
    type_in(&mut h, "Sheet thickness (mm)", "2");
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.showing)
    });
    ok(&mut h);
    settle(&mut h, "the sheet base", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_base")
    });
    // a flange with nothing chosen says what is missing; with an angle over 180 the session says
    button(&mut h, 4, "Top");
    h.run_steps(30);
    fit(&mut h);
    button(&mut h, 1, "Flange");
    h.get_by_label_contains("Choose: Edge of the plate to fold");
    let at = on_screen(&h, [0.0, -D / 2.0, T]);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    click(&mut h, at);
    button(&mut h, 1, "Flange");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    type_in(&mut h, "Bend angle (degrees)", "200");
    let e = wait_error(&mut h, "at most 180");
    assert!(e.contains("at most 180"), "{e}");
    type_in(&mut h, "Bend angle (degrees)", "90");
    type_in(&mut h, "Flange height (mm)", "-5");
    let e = wait_error(&mut h, "flange length must be above 0");
    assert!(e.contains("flange length must be above 0"), "{e}");
    // text that is not a number is an error of the session, not a panic
    type_in(&mut h, "Flange height (mm)", "tall");
    settle(&mut h, "the answer", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| {
            d.error
                .as_deref()
                .is_some_and(|e| !e.contains("must be above 0"))
        })
    });
    let e = h
        .state()
        .shell
        .dialog
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap();
    assert!(
        e.is_ascii() && e.contains("height") || e.contains("length"),
        "{e}"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(features(&h, "sheet_flange"), 0);
    assert!((volume(&h) - W * D * T).abs() < 1e-3);
}

#[test]
fn the_allowance_in_the_table_follows_the_k_factor_the_radius_and_the_angle_at_their_limits() {
    // (K, radius, angle): the ends of K (0 and 0.5), a sharp bend (r = 0), a hairpin (180) and a
    // slight one (1 degree). The developed length of the blank across the bend is the flat of the
    // plate (40) plus the leg (20) plus the allowance, which is angle (r + K t) with the angle in
    // radians: the arc of the neutral line.
    let cases: [(f64, f64, f64); 7] = [
        (0.0, 2.0, 90.0),
        (0.5, 2.0, 90.0),
        (0.5, 0.0, 90.0),
        (0.0, 0.0, 90.0),
        (0.4, 2.0, 180.0),
        (0.4, 2.0, 1.0),
        (0.33, 1.0, 45.0),
    ];
    for (k, r, angle) in cases {
        let mut h = window();
        call(
            &h,
            "feature.add_sheet_base",
            json!({"points": [[-30.0, -20.0], [30.0, -20.0], [30.0, 20.0], [-30.0, 20.0]],
                   "thickness": 2, "radius": r, "k_factor": k, "material": "steel"}),
        );
        let out = call(
            &h,
            "feature.add_flange",
            json!({"edge": {"index": 0}, "length": 20, "angle": angle, "radius": r}),
        );
        // a hairpin comes back on itself: it may be refused for its blank running into the plate,
        // which is the window's English then
        if out["ok"] != json!(true) {
            panic!("{k} {r} {angle}: {out}");
        }
        settle(&mut h, "the part", |a| {
            a.shell.docs[0]
                .features
                .iter()
                .any(|f| f.kind == "sheet_flange")
        });
        open_unfold(&mut h);
        let p = pattern(&h);
        let ba = allowance(angle, r, k, 2.0);
        assert!(
            (f(&p["bend_table"][0]["allowance"]) - ba).abs() < 1e-9,
            "{k} {r} {angle}"
        );
        assert!(
            (f(&p["blank"]["height"]) - (40.0 + ba + 20.0)).abs() < 1e-9,
            "{k} {r} {angle}: {}",
            p["blank"]["height"]
        );
        // the table in the window has the number in it
        // (a zero is in several cells)
        assert!(
            h.query_all_by_label(&sf_gui::sheetui::nice(ba)).count() >= 1,
            "{k} {r} {angle}: the allowance is not in the table"
        );
    }
}

#[test]
fn a_k_factor_typed_in_the_window_beats_the_rules_table_and_the_table_follows_the_radius() {
    // the table: steel, a radius below the thickness, from it up to three, and three or more
    for (radius, want) in [("1", 0.33), ("2", 0.40), ("5.9", 0.40), ("6", 0.50)] {
        let mut h = window();
        start_sketch(&mut h);
        h.get_by_label("Rectangle").click();
        h.run_steps(2);
        click_sketch(&mut h, [-W / 2.0, -D / 2.0]);
        click_sketch(&mut h, [W / 2.0, D / 2.0]);
        finish_sketch(&mut h);
        button(&mut h, 1, "Sheet Base");
        type_in(&mut h, "Bend radius (mm, empty: the thickness)", radius);
        ok(&mut h);
        settle(&mut h, "the sheet base", |a| {
            a.shell.docs[0]
                .features
                .iter()
                .any(|f| f.kind == "sheet_base")
        });
        let flat = call(&h, "sheetmetal.flat_pattern", json!({}))["result"].clone();
        assert_eq!(f(&flat["sheet"]["k_factor"]), want, "r = {radius}");
    }
    // typed: 0.5 (the end) is kept as it is
    let mut h = window();
    start_sketch(&mut h);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-W / 2.0, -D / 2.0]);
    click_sketch(&mut h, [W / 2.0, D / 2.0]);
    finish_sketch(&mut h);
    button(&mut h, 1, "Sheet Base");
    type_in(
        &mut h,
        "K-factor (0 to 0.5, empty: from the rules table)",
        "0.5",
    );
    ok(&mut h);
    settle(&mut h, "the sheet base", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_base")
    });
    let flat = call(&h, "sheetmetal.flat_pattern", json!({}))["result"].clone();
    assert_eq!(f(&flat["sheet"]["k_factor"]), 0.5);
}

#[test]
fn a_bend_about_a_line_drawn_in_a_sketch_folds_the_strip_beyond_it() {
    let mut h = window();
    start_sketch(&mut h);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-W / 2.0, -D / 2.0]);
    click_sketch(&mut h, [W / 2.0, D / 2.0]);
    finish_sketch(&mut h);
    button(&mut h, 1, "Sheet Base");
    type_in(&mut h, "Sheet thickness (mm)", "2");
    ok(&mut h);
    settle(&mut h, "the sheet base", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_base")
    });
    // a second sketch with one line across the plate at x = 10, 20 from the right edge
    start_sketch(&mut h);
    h.get_by_label("Line").click();
    h.run_steps(2);
    click_sketch(&mut h, [10.0, -15.0]);
    click_sketch(&mut h, [10.0, 15.0]);
    finish_sketch(&mut h);
    button(&mut h, 1, "Bend");
    ok(&mut h);
    settle(&mut h, "the bend", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_bend")
    });
    h.run_steps(3);
    // by hand: the bend zone is centred on the line: half the allowance each side of x = 10
    let ba = allowance(90.0, R, K, T);
    let edge_x = W / 2.0 - (20.0 + ba / 2.0);
    let leg = 20.0 - ba / 2.0;
    let want = (edge_x + W / 2.0) * D * T + D * 0.25 * PI * (16.0 - 4.0) + leg * T * D;
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // the strip beyond the line (the right one, 20 from the line, not the left one, 40 from it)
    // is what folds: the plate still starts at x = -30 and the bend ends 4 past the new edge
    // (the volume is the same whichever strip folds, so the box tells them apart)
    let b = call(&h, "part.measure", json!({}))["result"]["bodies"][0]["bbox"].clone();
    assert!((f(&b["min"][0]) + W / 2.0).abs() < 1e-4, "{b}");
    assert!((f(&b["max"][0]) - (edge_x + R + T)).abs() < 1e-4, "{b}");
    // the flat pattern is as long as the plate was: the bend moved nothing in the blank
    open_unfold(&mut h);
    let p = pattern(&h);
    assert!(
        (f(&p["blank"]["width"]) - W).abs() < 1e-9,
        "{}",
        p["blank"]["width"]
    );
    assert!((f(&p["bend_table"][0]["allowance"]) - ba).abs() < 1e-9);
    // the bend line in the flat pattern is the line that was drawn
    assert!(
        (f(&p["bend_lines"][0]["from"][0]) - 10.0).abs() < 1e-5,
        "{}",
        p["bend_lines"][0]
    );
    // a line that is not parallel to an edge is refused in words
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .click();
    h.run_steps(3);
    start_sketch(&mut h);
    h.get_by_label("Line").click();
    h.run_steps(2);
    click_sketch(&mut h, [-20.0, -10.0]);
    click_sketch(&mut h, [20.0, 10.0]);
    finish_sketch(&mut h);
    button(&mut h, 1, "Bend");
    let e = wait_error(&mut h, "parallel to an edge of the plate");
    assert!(e.contains("parallel to an edge of the plate"), "{e}");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
}

#[test]
fn every_control_of_the_sheet_metal_windows_has_a_name_and_the_materials_are_in_the_table() {
    let mut h = flanged();
    for name in ["Sheet Base", "Flange", "Bend"] {
        button(&mut h, 1, name);
        assert!(h.state().shell.dialog.is_some(), "{name} opens a window");
        for role in [
            egui::accesskit::Role::ComboBox,
            egui::accesskit::Role::TextInput,
        ] {
            for n in h.query_all_by_role(role) {
                assert!(
                    n.accesskit_node().label().is_some_and(|l| !l.is_empty()),
                    "a control in {name} has no name"
                );
            }
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
    }
    open_unfold(&mut h);
    for label in ["Show unfolded", "Save DXF", "Close"] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, label);
    }
    // every material of the dialog is one the rules table has: the command takes it
    let spec = sf_gui::featuredlg::spec_for("Sheet Base").unwrap();
    let materials = spec
        .fields
        .iter()
        .find(|f| f.key == "material")
        .map(|f| match f.kind {
            sf_gui::featuredlg::FieldKind::Choice(o) => o,
            _ => panic!("a choice"),
        })
        .unwrap();
    assert!(materials.len() >= 5);
    for (value, label) in materials {
        assert!(!label.is_empty());
        let h2 = window();
        let out = call(
            &h2,
            "feature.add_sheet_base",
            json!({"points": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
                   "thickness": 1, "material": value}),
        );
        assert_eq!(out["ok"], json!(true), "{value}: {out}");
    }
}

#[test]
fn a_flange_is_changed_through_its_window_and_keeps_the_edge_it_sits_on() {
    let mut h = flanged();
    let id = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "sheet_flange")
        .map(|f| f.id)
        .unwrap();
    h.state_mut().shell.feature_edit_request(id);
    settle(&mut h, "the window of the flange", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| d.editing.is_some())
    });
    h.run_steps(3);
    // the fields are the flange's own, and the edge is "as it is now"
    h.get_by_label_contains("As it is now");
    let shown = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Flange height (mm)");
    assert_eq!(shown.accesskit_node().value().as_deref(), Some("20"));
    type_in(&mut h, "Flange height (mm)", "10");
    type_in(&mut h, "Bend angle (degrees)", "60");
    ok(&mut h);
    settle(&mut h, "the changed part", |a| {
        a.shell.dialog.is_none() && a.shell.docs[0].preview.is_none()
    });
    let want = folded_volume(W, 10.0, 60.0);
    let t = Instant::now();
    while (volume(&h) - want).abs() > 1e-2 && t.elapsed() < Duration::from_secs(20) {
        h.run_steps(2);
    }
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    assert_eq!(features(&h, "sheet_flange"), 1);
}

/// A part with a plain plate (no flange) of these sizes, made by commands, and its Unfold window.
fn plain_plate(w: f64, d: f64, extra: Value) -> Harness<'static, App> {
    let mut h = window();
    let mut args = json!({"points": [[-w / 2.0, -d / 2.0], [w / 2.0, -d / 2.0], [w / 2.0, d / 2.0], [-w / 2.0, d / 2.0]],
                          "thickness": 2, "radius": 2, "material": "steel"});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    let out = call(&h, "feature.add_sheet_base", args);
    assert_eq!(out["ok"], json!(true), "{out}");
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    h
}

#[test]
fn the_numbers_in_the_window_are_written_as_a_person_reads_them() {
    // a flange of 20 on the front edge of a 60 x 40 plate, K = 0.33: the neutral line is on
    // r + K t = 2 + 0.66 = 2.66, a quarter turn of it is 1.5708 x 2.66 = 4.178 (4.18), the blank
    // is 40 + 4.178 + 20 = 64.178 long (64.18) and 60 wide: 3850.70 mm2 of 2 mm steel, which is
    // 7701.4 mm3 at 7.85 g per cm3: 60.46 g
    let mut h = plain_plate(60.0, 40.0, json!({"k_factor": 0.33}));
    call(
        &h,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 20}),
    );
    settle(&mut h, "the flange", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_flange")
    });
    open_unfold(&mut h);
    h.get_by_label_contains("Blank size: 60 x 64.18 mm");
    h.get_by_label_contains("Blank area: 3850.7 mm2");
    h.get_by_label_contains("Weight: 60.46 g");
    h.get_by_label_contains("K-factor 0.33");
    assert_eq!(h.query_all_by_label("4.18").count(), 1);
    // the position of the bend: in the middle of its zone, 20 + 4.178 / 2 = 22.09 from the plate
    h.get_by_label_contains("-22.09)");
}

#[test]
fn a_heavy_blank_is_weighed_in_kilograms_and_an_unknown_material_says_so() {
    // 400 x 300 x 2 mm of steel: 240 000 mm3 = 240 cm3, 7.85 g each: 1884 g = 1.88 kg
    let mut h = plain_plate(400.0, 300.0, json!({}));
    open_unfold(&mut h);
    h.get_by_label_contains("Weight: 1.88 kg");
    h.get_by_label_contains("Blank area: 120000 mm2");
    h.get_by_label_contains("There are no bends");
    // a material the rules table does not know: given with its K-factor, it is weighed by no one
    let mut h = window();
    call(
        &h,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "unobtainium"}),
    );
    call(
        &h,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [50.0, 0.0], [50.0, 20.0], [0.0, 20.0]]}),
    );
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    open_unfold(&mut h);
    h.get_by_label_contains("Weight: not known");
}

#[test]
fn the_flat_blank_stands_where_the_plate_does_and_the_part_comes_back_after_a_window_took_the_view()
{
    let mut h = window();
    // a plate on a work plane 5 mm up
    call(
        &h,
        "feature.add_workplane",
        json!({"name": "Raised", "offset": 5}),
    );
    let sk = call(&h, "sketch.new", json!({"plane": "Raised"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [-30, -20], "corner2": [30, 20]}),
    );
    let out = call(
        &h,
        "feature.add_sheet_base",
        json!({"sketch_id": sk, "thickness": 2, "material": "steel"}),
    );
    assert_eq!(out["ok"], json!(true), "{out}");
    // a line in a second sketch, for a bend to try
    let line = call(&h, "sketch.new", json!({"plane": "Raised"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": line, "from": [10, -20], "to": [10, 20]}),
    );
    settle(&mut h, "the part", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_base")
            && a.shell.docs[0]
                .features
                .iter()
                .filter(|f| f.kind == "sketch")
                .count()
                == 2
    });
    open_unfold(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Show unfolded")
        .click();
    h.run_steps(5);
    let bounds = |h: &Harness<'static, App>| {
        sf_viewport::bounds_of(h.state().shell.docs[0].preview.as_ref().expect("a preview"))
            .unwrap()
    };
    let (lo, hi) = bounds(&h);
    assert!(
        (lo[2] - 5.0).abs() < 1e-4 && (hi[2] - 7.0).abs() < 1e-4,
        "{lo:?} {hi:?}"
    );
    // a window that makes a feature shows its own preview, and the blank is not drawn over it
    h.state_mut().shell.feature_dialog_open("Bend");
    settle(&mut h, "the preview of the bend", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.showing && !d.inflight)
    });
    h.run_steps(5);
    let (lo, hi) = bounds(&h);
    assert!(
        hi[2] - lo[2] > 10.0,
        "the bent plate is what is shown: {lo:?} {hi:?}"
    );
    // Cancel gives the view back to the blank, still flat
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(5);
    let (lo, hi) = bounds(&h);
    assert!(
        (hi[2] - lo[2] - 2.0).abs() < 1e-4,
        "flat again: {lo:?} {hi:?}"
    );
    assert!(h.state().shell.sheet.unfolded);
}

#[test]
fn when_the_pattern_cannot_be_made_any_more_the_part_is_folded_again_and_the_window_says_why() {
    let mut h = flanged();
    open_unfold(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Show unfolded")
        .click();
    h.run_steps(5);
    assert!(h.state().shell.docs[0].preview.is_some());
    // undo the flange and the base: no sheet metal is left
    for kind in ["sheet_flange", "sheet_base"] {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        settle(&mut h, "the undo", |a| {
            !a.shell.docs[0].features.iter().any(|f| f.kind == kind)
        });
    }
    settle(&mut h, "the answer", |a| a.shell.sheet.error.is_some());
    h.run_steps(5);
    h.get_by_label_contains("The part has no sheet-metal base");
    assert!(!h.state().shell.sheet.unfolded);
    assert!(h.state().shell.docs[0].preview.is_none());
    // and the switch is not there to press
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Show unfolded")
            .accesskit_node()
            .is_disabled()
    );
}

// ---------------------------------------------------------------------------------------------
// bend relief and hems (F13.9b): the same plate, the Flange and Hem windows with the mouse

/// The plate alone (60 x 40 x 2) seen from above, with nothing selected yet.
fn plated() -> Harness<'static, App> {
    let mut h = window();
    start_sketch(&mut h);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-W / 2.0, -D / 2.0]);
    click_sketch(&mut h, [W / 2.0, D / 2.0]);
    finish_sketch(&mut h);
    button(&mut h, 1, "Sheet Base");
    type_in(&mut h, "Sheet thickness (mm)", "2");
    ok(&mut h);
    settle(&mut h, "the sheet base", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "sheet_base")
            && !a.shell.docs[0].bodies.is_empty()
    });
    button(&mut h, 4, "Top");
    h.run_steps(30);
    fit(&mut h);
    h
}

/// Click the front edge of the plate in the 3D view and put it in the open window.
fn take_front_edge(h: &mut Harness<'static, App>) {
    let at = on_screen(h, [0.0, -D / 2.0, T]);
    click(h, at);
    assert!(matches!(
        h.state().shell.docs[0].selected,
        Some((_, Some(Element::Edge(_))))
    ));
}

fn use_edge(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
}

fn pick(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Some(egui::accesskit::Role::ComboBox), list);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn wait_feature(h: &mut Harness<'static, App>, kind: &'static str) {
    settle(h, kind, |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == kind)
    });
    h.run_steps(3);
}

const RW: &str = "Relief width (mm, empty: the thickness)";
const RD: &str = "Relief depth (mm, empty: the thickness)";

#[test]
fn a_flange_with_a_rectangular_relief_made_in_the_window_loses_the_notches_from_solid_and_blank() {
    let mut h = plated();
    take_front_edge(&mut h);
    button(&mut h, 1, "Flange");
    use_edge(&mut h);
    type_in(&mut h, "Flange height (mm)", "20");
    // 40 of the 60 mm edge, 10 from the start: 10 mm of plate is left beside it on both sides
    type_in(&mut h, "Start along the edge (mm)", "10");
    type_in(&mut h, "Width along the edge (mm, empty: the rest)", "40");
    // the relief sizes are asked for only once a relief is chosen
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, RW)
            .is_none()
    );
    pick(&mut h, "Bend relief", "Rectangular notch");
    type_in(&mut h, RW, "3");
    type_in(&mut h, RD, "5");
    // the preview shows the part with the notches before OK
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.showing)
    });
    ok(&mut h);
    wait_feature(&mut h, "sheet_flange");
    // by hand: the plate 60 x 40 x 2, a quarter ring across 40, a leg of 20, and two notches
    // of 3 x 5 x 2 taken out of the plate
    let want = W * D * T + 40.0 * PI / 4.0 * ((R + T) * (R + T) - R * R) + 20.0 * T * 40.0
        - 2.0 * 3.0 * 5.0 * T;
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // the flat blank: the plate and the flange's blank less the two notches
    open_unfold(&mut h);
    let p = pattern(&h);
    let want_area = W * D + 40.0 * (allowance(90.0, R, K, T) + 20.0) - 2.0 * 3.0 * 5.0;
    assert!((f(&p["area"]) - want_area).abs() < 1e-6, "{p}");
    assert_eq!(p["relief_cutouts"].as_array().unwrap().len(), 2);
    // the outline has 12 corners: the plate's 4, the 2 far corners of the flange's blank and 3 for
    // each notch; the notches are 3 wide (x from 20 to 23 mm out of the flange) and 5 deep
    let outline = p["outline"].as_array().unwrap();
    assert_eq!(outline.len(), 12, "{p}");
    for (x, y) in [(-23.0, -15.0), (-20.0, -15.0), (20.0, -15.0), (23.0, -15.0)] {
        assert!(
            outline
                .iter()
                .any(|c| (f(&c[0]) - x).abs() < 1e-9 && (f(&c[1]) - y).abs() < 1e-9),
            "({x}, {y}) in {p}"
        );
    }
}

#[test]
fn a_round_relief_is_chosen_in_the_window_and_one_that_is_too_shallow_is_explained() {
    let mut h = plated();
    take_front_edge(&mut h);
    button(&mut h, 1, "Flange");
    use_edge(&mut h);
    type_in(&mut h, "Flange height (mm)", "20");
    type_in(&mut h, "Start along the edge (mm)", "10");
    type_in(&mut h, "Width along the edge (mm, empty: the rest)", "40");
    pick(&mut h, "Bend relief", "Round-ended slot");
    type_in(&mut h, RW, "6");
    type_in(&mut h, RD, "2");
    let e = wait_error(&mut h, "at least half");
    assert!(e.contains("at least half"), "{e}");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    type_in(&mut h, RD, "5");
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.showing)
    });
    ok(&mut h);
    wait_feature(&mut h, "sheet_flange");
    // a slot 6 wide and 5 deep: a rectangle 6 x 2 and a half circle of radius 3, drawn with 24
    // straight pieces (a fan of 24 triangles of 1/2 rho^2 sin(pi / 24))
    let notch = 6.0 * 2.0 + 24.0 * 0.5 * 9.0 * (PI / 24.0).sin();
    let want = W * D * T + 40.0 * PI / 4.0 * ((R + T) * (R + T) - R * R) + 20.0 * T * 40.0
        - 2.0 * notch * T;
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // changing the feature back to no relief puts the plate whole again
    let id = h.state().shell.docs[0]
        .features
        .iter()
        .find(|x| x.kind == "sheet_flange")
        .unwrap()
        .id;
    let r = call(
        &h,
        "feature.update",
        json!({"feature": id, "set": {"relief": "none"}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let plain = W * D * T + 40.0 * PI / 4.0 * ((R + T) * (R + T) - R * R) + 20.0 * T * 40.0;
    assert!((volume(&h) - plain).abs() < 1e-2);
}

#[test]
fn a_closed_hem_made_in_the_window_folds_the_edge_back_and_the_blank_grows_by_the_developed_length()
{
    let mut h = plated();
    take_front_edge(&mut h);
    button(&mut h, 1, "Hem");
    use_edge(&mut h);
    // closed is the first choice: no gap angle is asked for
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Gap angle (degrees)")
            .is_none()
    );
    type_in(&mut h, "Return leg length (mm)", "15");
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.showing)
    });
    ok(&mut h);
    wait_feature(&mut h, "sheet_hem");
    // radius 0: the bend is half a disc of radius t across 60 and the leg lies on the plate
    let want = W * D * T + W * PI * T * T / 2.0 + 15.0 * T * W;
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // developed length of the return: the leg and the allowance of 180 degrees on r = 0
    open_unfold(&mut h);
    let p = pattern(&h);
    let dev = 15.0 + allowance(180.0, 0.0, K, T);
    assert!((dev - (15.0 + PI * 0.8)).abs() < 1e-12);
    assert!((f(&p["blank"]["height"]) - (D + dev)).abs() < 1e-9, "{p}");
    let bend = &p["bend_table"][0];
    assert_eq!(f(&bend["angle"]), 180.0);
    assert_eq!(f(&bend["radius"]), 0.0);
}

#[test]
fn an_open_hem_asks_for_the_gap_angle_and_bends_the_rest_of_the_half_turn() {
    let mut h = plated();
    take_front_edge(&mut h);
    button(&mut h, 1, "Hem");
    use_edge(&mut h);
    pick(&mut h, "Hem kind", "Open, with a gap angle");
    type_in(&mut h, "Gap angle (degrees)", "30");
    type_in(&mut h, "Return leg length (mm)", "12");
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.error.is_none() && d.showing)
    });
    ok(&mut h);
    wait_feature(&mut h, "sheet_hem");
    // 150 degrees on the sheet's radius 2: a sector of the ring 2 to 4, and the leg
    let want = W * D * T + 150.0 / 360.0 * PI * ((R + T) * (R + T) - R * R) * W + 12.0 * T * W;
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    open_unfold(&mut h);
    let p = pattern(&h);
    let ba = allowance(150.0, R, K, T);
    assert!(
        (f(&p["blank"]["height"]) - (D + ba + 12.0)).abs() < 1e-9,
        "{p}"
    );
    // a gap angle of 0 on an open hem is explained, not made
    let id = h.state().shell.docs[0]
        .features
        .iter()
        .find(|x| x.kind == "sheet_hem")
        .unwrap()
        .id;
    let r = call(
        &h,
        "feature.update",
        json!({"feature": id, "set": {"gap_angle": 0}}),
    );
    assert!(r.to_string().contains("gap angle"), "{r}");
}

#[test]
fn a_hem_is_changed_from_open_to_closed_through_its_window_and_keeps_its_edge() {
    let mut h = plain_plate(W, D, json!({}));
    let made = call(
        &h,
        "feature.add_hem",
        json!({"edge": {"index": 0}, "length": 12, "kind": "open", "gap_angle": 30}),
    );
    assert_eq!(made["ok"], json!(true), "{made}");
    wait_feature(&mut h, "sheet_hem");
    let open_volume =
        W * D * T + 150.0 / 360.0 * PI * ((R + T) * (R + T) - R * R) * W + 12.0 * T * W;
    settle(&mut h, "the open hem", |a| {
        a.shell.docs[0].bodies.len() == 1
    });
    assert!((volume(&h) - open_volume).abs() < 1e-2, "{}", volume(&h));
    let id = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "sheet_hem")
        .map(|f| f.id)
        .unwrap();
    h.state_mut().shell.feature_edit_request(id);
    settle(&mut h, "the window of the hem", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| d.editing.is_some())
    });
    h.run_steps(3);
    // the window shows what the hem has, and the edge as it is now
    h.get_by_label_contains("As it is now");
    let gap = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Gap angle (degrees)");
    assert_eq!(gap.accesskit_node().value().as_deref(), Some("30"));
    // closed: the gap angle is not asked for any more and the hem forgets it
    pick(&mut h, "Hem kind", "Closed, flat against the sheet");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Gap angle (degrees)")
            .is_none()
    );
    ok(&mut h);
    settle(&mut h, "the changed part", |a| {
        a.shell.dialog.is_none() && a.shell.docs[0].preview.is_none()
    });
    // closed with no radius given: radius 0, a half disc of radius t and the leg of 12 on the plate
    let want = W * D * T + W * PI * T * T / 2.0 + 12.0 * T * W;
    let t = Instant::now();
    while (volume(&h) - want).abs() > 1e-2 && t.elapsed() < Duration::from_secs(20) {
        h.run_steps(2);
    }
    assert!((volume(&h) - want).abs() < 1e-2, "{}", volume(&h));
    let hem = call(&h, "feature.get", json!({"feature": id}));
    assert!(hem["result"].to_string().contains("\"index\":0"), "{hem}");
    assert_eq!(features(&h, "sheet_hem"), 1);
}

#[test]
fn the_windows_start_with_the_values_the_tooltips_describe() {
    use sf_gui::featuredlg::{initial, spec_for};
    let hem = initial(spec_for("Hem").unwrap());
    assert_eq!(hem["kind"], json!("closed"));
    assert_eq!(hem["gap_angle"], json!("30"));
    assert_eq!(hem["length"], json!("10"));
    assert_eq!(hem["direction"], json!("up"));
    let flange = initial(spec_for("Flange").unwrap());
    assert_eq!(flange["relief"], json!("none"));
    // the relief sizes are not asked for with no relief
    let spec = spec_for("Flange").unwrap();
    let keys: Vec<&str> = sf_gui::featuredlg::visible(spec, &flange)
        .iter()
        .map(|x| x.key)
        .collect();
    assert!(!keys.contains(&"relief_width") && !keys.contains(&"relief_depth"));
    let mut round = flange.clone();
    round.insert("relief".into(), json!("round"));
    let keys: Vec<&str> = sf_gui::featuredlg::visible(spec, &round)
        .iter()
        .map(|x| x.key)
        .collect();
    assert!(keys.contains(&"relief_width") && keys.contains(&"relief_depth"));
}

#[test]
fn the_relief_and_hem_fields_have_a_short_tip_on_hover_and_a_longer_one_on_the_wheel() {
    use sf_gui::tips::{HINT, tip};
    let mut h = plated();
    button(&mut h, 1, "Flange");
    reach(&mut h, Some(egui::accesskit::Role::ComboBox), "Bend relief");
    let combo = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Bend relief")
        .rect()
        .center();
    h.hover_at(combo);
    h.run_steps(16);
    let (short, long) = tip("field:sheet_flange.relief").unwrap();
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(h.query_by_label(long).is_none());
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: combo,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(16);
    h.get_by_label(long);
    // the size fields come with a relief, with their own tips
    pick(&mut h, "Bend relief", "Rectangular notch");
    reach(&mut h, Some(egui::accesskit::Role::TextInput), RD);
    let depth = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, RD)
        .rect()
        .center();
    h.hover_at(depth);
    h.run_steps(16);
    h.get_by_label(tip("field:sheet_flange.relief_depth").unwrap().0);
    // and the hem's kind
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
    button(&mut h, 1, "Hem");
    reach(&mut h, Some(egui::accesskit::Role::ComboBox), "Hem kind");
    let kind = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Hem kind")
        .rect()
        .center();
    h.hover_at(kind);
    h.run_steps(16);
    h.get_by_label(tip("field:sheet_hem.kind").unwrap().0);
}

/// A click a few pixels beside a long edge of the thin plate takes the edge and not the big face
/// behind it, so the Flange window can use it: the edge goes into the window, a flange 20 high is
/// folded and the volume is the plate, the bend and the leg. Seen from the corner, the pointer
/// 5 pixels from the near top edge and over the top face (the way a hand misses).
#[test]
fn a_click_a_few_pixels_off_a_long_edge_of_a_thin_plate_takes_the_edge_for_the_flange_window() {
    let mut h = plated();
    button(&mut h, 4, "Iso");
    h.run_steps(30);
    fit(&mut h);
    let edge = on_screen(&h, [0.0, -D / 2.0, T]);
    let under = on_screen(&h, [0.0, -D / 2.0, 0.0]);
    // 5 pixels from the edge, away from the side face (up the screen, over the top face)
    let away = (edge - under).normalized();
    let off = edge + away * 5.0;
    let top_face_there = {
        // the point is on the top face of the plate, not on the edge
        let rect = h.state().shell.viewport_rects[&0];
        let d = &h.state().shell.docs[0];
        let (o, dir) = d.camera.ray(
            f64::from(off.x - rect.min.x),
            f64::from(off.y - rect.min.y),
            f64::from(rect.width()),
            f64::from(rect.height()),
        );
        d.bodies[0].ray_face(o, dir).is_some()
    };
    assert!(top_face_there, "the click is over the plate");
    button(&mut h, 1, "Flange");
    click(&mut h, off);
    let sel = h.state().shell.docs[0].selected;
    assert!(
        matches!(sel, Some((_, Some(Element::Edge(_))))),
        "a click 5 px off the edge takes the edge, got {sel:?}"
    );
    let add = h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge");
    assert!(
        !add.accesskit_node().is_disabled(),
        "Add selected edge is enabled"
    );
    add.click();
    h.run_steps(3);
    type_in(&mut h, "Flange height (mm)", "20");
    ok(&mut h);
    wait_feature(&mut h, "sheet_flange");
    let want = folded_volume(W, LEG, 90.0);
    let got = volume(&h);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
}

/// The flat pattern window opens inside the 3D view (clear of the document tabs, the ribbon and
/// the panels), at its bottom right.
#[test]
fn the_flat_pattern_window_opens_inside_the_view_and_not_over_the_document_tabs() {
    let mut h = plated();
    open_unfold(&mut h);
    let view = h.state().shell.viewport_rects[&0];
    let r = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::sheetui::WINDOW)))
        .expect("the window is open");
    assert!(
        view.expand(1.0).contains_rect(r),
        "window {r:?} is inside the view {view:?}"
    );
    // at the bottom right, not the top
    assert!(
        r.center().x > view.center().x && r.center().y > view.center().y,
        "{r:?}"
    );
    // the document tabs lie above the view and the window does not reach them
    assert!(r.top() >= view.top(), "{r:?} {view:?}");
}
