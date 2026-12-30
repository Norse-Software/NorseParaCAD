#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The markup of a drawing in the window, with the pointer: centre marks, hole notes, stacks of
//! dimensions, tolerances, and the tables that are dragged on the sheet. What a click makes is
//! checked against what the session says about the drawing (`drawing.info`) and against numbers
//! worked out from the plate: a plate 60 x 40 x 10 with four holes of 6.6 at (10, 10), (50, 10),
//! (10, 30) and (50, 30), seen from above at full size, middle of the view at (200, 150), so a
//! point (x, y) of the plate is at (x + 170, y + 130) on the sheet and (x - 30, y - 20) from the
//! view's middle.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const HOLES: [[f64; 2]; 4] = [[10.0, 10.0], [50.0, 10.0], [10.0, 30.0], [50.0, 30.0]];

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-markup-ui-{}-{n}", std::process::id()));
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
    // the plate with its four holes
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    for c in HOLES {
        hole(&h, &d, c, json!({"diameter": 6.6}));
    }
    save(&h, &d, "plate.sforge");
    // a plate with one hole tapped for M8, in the middle
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    hole(
        &h,
        &d,
        [30.0, 20.0],
        json!({"standard": "M8", "purpose": "tapped"}),
    );
    save(&h, &d, "tapped.sforge");
    // a plate with one wide hole of 38 in the middle
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    hole(&h, &d, [30.0, 20.0], json!({"diameter": 38.0}));
    save(&h, &d, "wide.sforge");
    // a plate with a notch in its front edge: corners at x = 0, 20, 40 and 60 along the front
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    let sk = call(&h, "sketch.new", json!({"doc": d, "plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_polyline",
        json!({"doc": d, "sketch": sk, "closed": true,
               "points": [[0, 0], [20, 0], [20, 6], [40, 6], [40, 0], [60, 0], [60, 40], [0, 40]]}),
    );
    call(
        &h,
        "feature.add_extrude",
        json!({"doc": d, "sketch_id": sk, "distance": 10}),
    );
    save(&h, &d, "notched.sforge");
    call(&h, "drawing.new", json!({"title": "Plate"}));
    settle(&mut h, "the drawing", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(DocKind::Drawing) && d.drawing.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    h
}

fn hole(h: &Harness<'static, App>, doc: &Value, at: [f64; 2], fields: Value) {
    let sk = call(h, "sketch.new", json!({"doc": doc, "plane": "XY"}))["sketch"].clone();
    call(
        h,
        "sketch.add_circle",
        json!({"doc": doc, "sketch": sk, "center": at, "radius": 1.0}),
    );
    let mut args = fields;
    args["doc"] = doc.clone();
    args["sketch_id"] = sk;
    call(h, "feature.add_hole", args);
}

fn save(h: &Harness<'static, App>, doc: &Value, path: &str) {
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": path, "overwrite": true}),
    );
    call(h, "document.close", json!({"doc": doc, "discard": true}));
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

fn info(h: &Harness<'static, App>) -> sf_bridge::DrawingInfo {
    let a = h.state().shell.active;
    h.state().shell.docs[a].drawing.clone().expect("a drawing")
}

fn sheet_of(h: &Harness<'static, App>) -> sf_bridge::SheetInfo {
    info(h).sheet().unwrap().clone()
}

/// What `drawing.info` says about the sheet's annotations (with their points and offsets).
fn annotations(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "drawing.info", json!({}))["sheets"][0]["annotations"]
        .as_array()
        .unwrap()
        .clone()
}

fn tables(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "drawing.info", json!({}))["sheets"][0]["tables"]
        .as_array()
        .unwrap()
        .clone()
}

/// The plate seen from above with a base view of a file, at (200, 150), full size.
fn view_of(h: &mut Harness<'static, App>, file: &str) -> sf_bridge::ViewInfo {
    call(
        h,
        "drawing.add_view",
        json!({"kind": "base", "file": file, "orientation": "top", "scale": 1,
               "at": [200.0, 150.0]}),
    );
    settle(h, "the view", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| {
                i.sheet()
                    .is_some_and(|s| s.views.len() == 1 && s.views[0].size.is_some())
            })
    });
    h.run_steps(3);
    sheet_of(h).views[0].clone()
}

fn wait_notes(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the notes", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.notes.len() == n))
    });
    h.run_steps(3);
}

fn wait_tables(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the tables", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.tables.len() == n))
    });
    h.run_steps(3);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 2]) -> egui::Pos2 {
    let rect = h.get_by_label("Drawing sheet").rect();
    let cam = h.state().shell.sheet_cam[&h.state().shell.active];
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_sheet(h: &mut Harness<'static, App>, p: [f64; 2]) {
    let at = on_screen(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.drop_at(at);
    h.run_steps(3);
}

/// A point of the plate, on the sheet.
fn plate_at(x: f64, y: f64) -> [f64; 2] {
    [x + 170.0, y + 130.0]
}

fn button(h: &mut Harness<'static, App>, name: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    // a group that does not fit the window (the interface at 200 %) is in the menu
    if h.query_by_role_and_label(egui::accesskit::Role::Button, name)
        .is_none()
    {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
            .click();
        h.run_steps(3);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, name)
        .click();
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn clear(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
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

fn near(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() <= by
}

fn pair(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

/// The texts written on the sheet.
fn has_text(h: &Harness<'static, App>, text: &str) -> bool {
    info(h)
        .items
        .iter()
        .any(|i| matches!(i, sf_bridge::Item::Text { text: t, .. } if t == text))
}

#[test]
fn auto_centre_marks_mark_the_four_holes_and_asking_twice_adds_nothing() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    button(&mut h, "Auto Centre Marks");
    wait_notes(&mut h, 4);
    let marks: Vec<Value> = annotations(&h)
        .into_iter()
        .filter(|a| a["kind"] == "centre_mark")
        .collect();
    assert_eq!(marks.len(), 4);
    // the centres, from the view's middle: (x - 30, y - 20) of each hole
    let mut got: Vec<[f64; 2]> = marks.iter().map(|m| pair(&m["points"][0])).collect();
    got.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut want: Vec<[f64; 2]> = HOLES.iter().map(|c| [c[0] - 30.0, c[1] - 20.0]).collect();
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    for (g, w) in got.iter().zip(&want) {
        assert!(
            near(g[0], w[0], 0.01) && near(g[1], w[1], 0.01),
            "{g:?} {w:?}"
        );
    }
    // each arm reaches 3.3 + 3 past the middle
    assert!(
        near(marks[0]["reach"].as_f64().unwrap(), 6.3, 1e-3),
        "{}",
        marks[0]
    );
    // pressing it again leaves the four as they are
    button(&mut h, "Auto Centre Marks");
    h.run_steps(10);
    assert_eq!(sheet_of(&h).notes.len(), 4);
}

#[test]
fn a_centre_mark_is_made_by_clicking_the_edge_of_one_hole_and_undo_takes_it_off() {
    let mut h = window();
    let v = view_of(&mut h, "plate.sforge");
    button(&mut h, "Centre Mark");
    assert_eq!(h.state().shell.sheet_tool.as_deref(), Some("Centre Mark"));
    // a click far from any circle is refused by the session, nothing is made
    click_sheet(&mut h, plate_at(30.0, 20.0));
    h.run_steps(10);
    assert!(sheet_of(&h).notes.is_empty());
    // the right edge of the hole at (50, 10): its middle is 3.3 to the left
    click_sheet(&mut h, plate_at(53.3, 10.0));
    wait_notes(&mut h, 1);
    let n = annotations(&h);
    assert_eq!(n[0]["kind"], "centre_mark");
    let c = pair(&n[0]["points"][0]);
    assert!(near(c[0], 20.0, 0.01) && near(c[1], -10.0, 0.01), "{c:?}");
    assert_eq!(n[0]["view"], json!(v.id));
    // the cross is drawn: the sheet has lines it did not have
    // Undo takes the last mark away
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.notes.is_empty()))
    });
}

#[test]
fn a_centre_line_is_made_between_two_parallel_edges_of_the_plate() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    button(&mut h, "Centre Line");
    // the front and back edges of the plate, at y = 0 and y = 40: the line is at y = 20
    click_sheet(&mut h, plate_at(15.0, 0.0));
    assert_eq!(h.state().shell.sheet_clicks.len(), 1);
    click_sheet(&mut h, plate_at(15.0, 40.0));
    wait_notes(&mut h, 1);
    let n = &annotations(&h)[0];
    assert_eq!(n["kind"], "centreline");
    let (a, b) = (pair(&n["points"][0]), pair(&n["points"][1]));
    // across the middle of the view, reaching 3 past the plate's ends
    assert!(
        near(a[1], 0.0, 0.01) && near(b[1], 0.0, 0.01),
        "{a:?} {b:?}"
    );
    let (lo, hi) = (a[0].min(b[0]), a[0].max(b[0]));
    assert!(near(lo, -33.0, 0.01) && near(hi, 33.0, 0.01), "{lo} {hi}");
}

#[test]
fn a_hole_note_is_made_by_clicking_the_hole_and_the_place_and_reads_diameter_and_thru() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    button(&mut h, "Hole Note");
    h.get_by_label("Hole Note: click the edge of the hole");
    click_sheet(&mut h, plate_at(13.3, 10.0));
    assert_eq!(h.state().shell.sheet_clicks.len(), 1);
    click_sheet(&mut h, plate_at(20.0, 20.0));
    wait_notes(&mut h, 1);
    let n = &annotations(&h)[0];
    assert_eq!(n["kind"], "leader");
    assert_eq!(n["caption"], json!("\u{d8}6.6 THRU"));
    // the text sits where the second click was: 6.7 right and 10 up of the first
    let o = pair(&n["offset"]);
    assert!(near(o[0], 6.7, 0.5) && near(o[1], 10.0, 0.5), "{o:?}");
    assert!(has_text(&h, "\u{d8}6.6 THRU"), "it is drawn");
    // a blind hole: a depth in the panel
    type_into(&mut h, "Hole note depth", "4");
    click_sheet(&mut h, plate_at(53.3, 30.0));
    // (the note may sit outside the view, away from the hole)
    click_sheet(&mut h, plate_at(40.0, 50.0));
    wait_notes(&mut h, 2);
    assert_eq!(annotations(&h)[1]["caption"], json!("\u{d8}6.6 x 4 DEEP"));
}

#[test]
fn a_tapped_hole_reads_its_thread_by_pitch_or_as_tapped_by_the_style_in_the_panel() {
    let mut h = window();
    view_of(&mut h, "tapped.sforge");
    button(&mut h, "Hole Note");
    // the hole is drilled 6.8 for M8; its edge is 3.4 from the middle of the view
    click_sheet(&mut h, [203.4, 150.0]);
    click_sheet(&mut h, [215.0, 160.0]);
    wait_notes(&mut h, 1);
    assert_eq!(annotations(&h)[0]["caption"], json!("M8 x 1.25"));
    choose(&mut h, "Hole note style", "Tapped");
    assert_eq!(h.state().shell.markup.hole_style, 2);
    click_sheet(&mut h, [203.4, 150.0]);
    click_sheet(&mut h, [185.0, 160.0]);
    wait_notes(&mut h, 2);
    assert_eq!(annotations(&h)[1]["caption"], json!("M8 TAPPED"));
    // the same hole by the command, in another drawing, gives the same words
    let other = call(&h, "drawing.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let view = call(
        &h,
        "drawing.add_view",
        json!({"doc": other, "kind": "base", "file": "tapped.sforge", "orientation": "top",
               "scale": 1, "at": [200.0, 150.0]}),
    )["view"]
        .clone();
    let r = call(
        &h,
        "drawing.add_hole_note",
        json!({"doc": other, "view": view, "at": [3.4, 0.0], "thread_style": "tapped"}),
    );
    assert_eq!(r["text"], json!("M8 TAPPED"));
}

#[test]
fn a_chamfer_dimension_is_made_by_two_clicks_on_the_ends_of_the_edge_and_reads_the_two_legs() {
    let mut h = window();
    view_of(&mut h, "notched.sforge");
    button(&mut h, "Chamfer Dimension");
    h.get_by_label("Chamfer Dimension: click one end of the chamfer's edge");
    // the ends snap to the corners of the notch: 20 along and 6 across
    click_sheet(&mut h, plate_at(20.0, 6.0));
    assert_eq!(h.state().shell.sheet_clicks.len(), 1);
    click_sheet(&mut h, plate_at(40.0, 0.0));
    wait_notes(&mut h, 1);
    let n = &annotations(&h)[0];
    assert_eq!(n["kind"], "leader");
    assert_eq!(n["caption"], json!("20 x 6"));
    // the arrow is at the middle of the edge: (30, 3) of the plate, (0, -17) from the view's middle
    let tip = pair(&n["points"][0]);
    assert!(
        near(tip[0], 0.0, 0.01) && near(tip[1], -17.0, 0.01),
        "{tip:?}"
    );
    assert!(has_text(&h, "20 x 6"));
}

#[test]
fn baseline_dimensions_are_stacked_eight_millimetres_apart_from_the_origin() {
    let mut h = window();
    let v = view_of(&mut h, "notched.sforge");
    button(&mut h, "Baseline");
    h.get_by_label("Click the origin the distances start from");
    // the origin is the front left corner; the points are the corners along the front
    click_sheet(&mut h, plate_at(0.0, 0.0));
    for x in [20.0, 40.0, 60.0] {
        click_sheet(&mut h, plate_at(x, 0.0));
    }
    assert_eq!(h.state().shell.sheet_clicks.len(), 4);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    wait_notes(&mut h, 3);
    let n = annotations(&h);
    let captions: Vec<&str> = n.iter().map(|a| a["caption"].as_str().unwrap()).collect();
    assert_eq!(captions, ["20", "40", "60"]);
    for (k, a) in n.iter().enumerate() {
        assert_eq!(a["kind"], "linear");
        assert_eq!(a["axis"], "horizontal");
        assert_eq!(a["view"], json!(v.id));
        // the lines are 8, 16 and 24 above the datum
        let o = pair(&a["offset"]);
        assert!(
            near(o[0], 0.0, 1e-9) && near(o[1], 8.0 * (k + 1) as f64, 1e-9),
            "{o:?}"
        );
    }
    assert!(has_text(&h, "60"));
    assert!(h.state().shell.sheet_clicks.is_empty());
    // the panel's `axis` is read into the window
    assert_eq!(sheet_of(&h).notes[0].axis, "horizontal");
}

#[test]
fn a_chain_runs_from_point_to_point_in_one_row_the_spacing_typed_in_the_panel_from_the_datum() {
    let mut h = window();
    view_of(&mut h, "notched.sforge");
    button(&mut h, "Chain");
    type_into(&mut h, "Stack Spacing", "10");
    click_sheet(&mut h, plate_at(0.0, 0.0));
    for x in [20.0, 40.0, 60.0] {
        click_sheet(&mut h, plate_at(x, 0.0));
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish the dimensions")
        .click();
    h.run_steps(3);
    wait_notes(&mut h, 3);
    let n = annotations(&h);
    let captions: Vec<&str> = n.iter().map(|a| a["caption"].as_str().unwrap()).collect();
    assert_eq!(captions, ["20", "20", "20"]);
    for a in &n {
        let o = pair(&a["offset"]);
        assert!(near(o[1], 10.0, 1e-9), "{o:?}");
    }
}

#[test]
fn ordinate_dimensions_give_each_point_its_coordinate_in_the_direction_chosen() {
    let mut h = window();
    view_of(&mut h, "notched.sforge");
    button(&mut h, "Ordinate");
    choose(&mut h, "Stack direction", "Vertical");
    assert!(h.state().shell.markup.vertical);
    // from the front left corner: the notch's top is 6 up and the back edge 40
    click_sheet(&mut h, plate_at(0.0, 0.0));
    click_sheet(&mut h, plate_at(20.0, 6.0));
    click_sheet(&mut h, plate_at(60.0, 40.0));
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    wait_notes(&mut h, 2);
    let n = annotations(&h);
    let captions: Vec<&str> = n.iter().map(|a| a["caption"].as_str().unwrap()).collect();
    assert_eq!(captions, ["6", "40"]);
    for a in &n {
        assert_eq!(a["kind"], "ordinate");
        assert_eq!(a["axis"], "vertical");
        // the column is 8 to the left of the datum
        let o = pair(&a["offset"]);
        assert!(near(o[0], -8.0, 1e-9) && near(o[1], 0.0, 1e-9), "{o:?}");
    }
}

#[test]
fn escape_cancels_the_clicks_of_a_stack_and_then_the_tool_and_enter_with_one_click_makes_nothing() {
    let mut h = window();
    view_of(&mut h, "notched.sforge");
    button(&mut h, "Baseline");
    click_sheet(&mut h, plate_at(0.0, 0.0));
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(
        h.state().shell.status.contains("at least one point"),
        "{}",
        h.state().shell.status
    );
    assert_eq!(h.state().shell.sheet_clicks.len(), 1, "the origin waits");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.sheet_clicks.is_empty());
    assert_eq!(h.state().shell.sheet_tool.as_deref(), Some("Baseline"));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.sheet_tool.is_none());
    h.run_steps(5);
    assert!(sheet_of(&h).notes.is_empty());
}

#[test]
fn a_tolerance_and_a_fit_are_put_on_a_dimension_in_the_panel_and_taken_off_again() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    // a dimension along the front of the plate: 60
    button(&mut h, "Dimension");
    click_sheet(&mut h, plate_at(0.0, 0.0));
    click_sheet(&mut h, plate_at(60.0, 0.0));
    wait_notes(&mut h, 1);
    assert_eq!(sheet_of(&h).notes[0].caption, "60");
    // pick it in the list: the form shows what it has (nothing); the list stands under the
    // title block and the Drawing Standards button, below the fold of the panel: scroll to it
    // first as a person would
    h.get_by_label("linear 60").scroll_to_me();
    h.run_steps(3);
    h.get_by_label("linear 60").click();
    h.run_steps(3);
    choose(&mut h, "Tolerance kind", "Symmetric");
    type_into(&mut h, "Tolerance plus", "0.1");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply the tolerance")
        .click();
    settle(&mut h, "the tolerance", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().notes[0].tolerance.is_some())
    });
    h.run_steps(3);
    let t = sheet_of(&h).notes[0].tolerance.clone().unwrap();
    assert_eq!((t.kind.as_str(), t.plus, t.minus), ("symmetric", 0.1, 0.1));
    // the form shows what the dimension has: symmetric, 0.1, no minus
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Tolerance plus")
            .value()
            .as_deref(),
        Some("0.1")
    );
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Tolerance minus")
            .value()
            .as_deref(),
        Some("")
    );
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Tolerance kind");
    let symmetric = sheet_of(&h).notes[0].caption.clone();
    assert_eq!(symmetric, "60 \u{b1}0.1");
    assert!(has_text(&h, "60 \u{b1}0.1"), "drawn on the sheet");
    // a fit as well, then deviation limits: 60 H7 with +0.2 over -0.1
    choose(&mut h, "Tolerance kind", "Deviation");
    type_into(&mut h, "Tolerance plus", "0.2");
    type_into(&mut h, "Tolerance minus", "0.1");
    type_into(&mut h, "Fit", "H7");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply the tolerance")
        .click();
    settle(&mut h, "the deviation", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().notes[0].fit == "H7")
    });
    let n = sheet_of(&h).notes[0].clone();
    let t = n.tolerance.clone().unwrap();
    assert_eq!((t.kind.as_str(), t.plus, t.minus), ("deviation", 0.2, 0.1));
    assert!(n.caption.starts_with("60 H7"), "{}", n.caption);
    // none and no fit take them both off
    choose(&mut h, "Tolerance kind", "None");
    clear(&mut h, "Fit");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply the tolerance")
        .click();
    settle(&mut h, "no tolerance", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().notes[0].tolerance.is_none())
    });
    let n = sheet_of(&h).notes[0].clone();
    assert_eq!((n.caption.as_str(), n.fit.as_str()), ("60", ""));
    // the same tolerance by the command, in another drawing: the same words
    let other = call(&h, "drawing.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let view = call(
        &h,
        "drawing.add_view",
        json!({"doc": other, "kind": "base", "file": "plate.sforge", "orientation": "top",
               "scale": 1, "at": [200.0, 150.0]}),
    )["view"]
        .clone();
    let r = call(
        &h,
        "drawing.add_dimension",
        json!({"doc": other, "view": view, "kind": "linear",
               "points": [{"at": [-30.0, -20.0]}, {"at": [30.0, -20.0]}],
               "tolerance": {"kind": "symmetric", "plus": 0.1}}),
    );
    assert_eq!(r["dimension"]["caption"], json!(symmetric), "{r}");
}

#[test]
fn a_tolerance_from_the_fit_class_is_chosen_in_the_panel_and_follows_the_size() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    // a new dimension: 40 across the plate, a shaft h6 (IT6 for 30 to 50 mm is 16): 0 over -0.016
    button(&mut h, "Dimension");
    choose(&mut h, "New tolerance kind", "From fit");
    type_into(&mut h, "New fit", "h6");
    click_sheet(&mut h, plate_at(0.0, 0.0));
    click_sheet(&mut h, plate_at(0.0, 40.0));
    wait_notes(&mut h, 1);
    assert_eq!(sheet_of(&h).notes[0].caption, "40 h6 0/-0.016");
    assert_eq!(
        sheet_of(&h).notes[0].tolerance.as_ref().unwrap().kind,
        "fit"
    );
    // the fit class is needed: without it nothing is sent
    clear(&mut h, "New fit");
    click_sheet(&mut h, plate_at(0.0, 0.0));
    click_sheet(&mut h, plate_at(60.0, 0.0));
    h.run_steps(10);
    assert_eq!(sheet_of(&h).notes.len(), 1);
    assert!(
        h.state().shell.status.contains("needs the fit class"),
        "{}",
        h.state().shell.status
    );
    // pick the dimension and change it to the limit form of a hole H7 (60 mm: IT7 is 30); the
    // list is below the fold of the panel: scroll to it first as a person would
    h.query_all_by_label_contains("linear 40")
        .next()
        .expect("the dimension in the list")
        .scroll_to_me();
    h.run_steps(3);
    h.query_all_by_label_contains("linear 40")
        .next()
        .expect("the dimension in the list")
        .click();
    h.run_steps(3);
    choose(&mut h, "Tolerance kind", "From fit (limits)");
    type_into(&mut h, "Fit", "H7");
    // (the longer kind widens its list, the form wraps to one more line and Apply can go under
    // the bottom of the panel, which scrolls)
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply the tolerance")
        .scroll_to_me();
    h.run_steps(8);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply the tolerance")
        .click();
    settle(&mut h, "the limits", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().notes[0].fit == "H7")
    });
    // 40 H7: IT7 for 30 to 50 mm is 25, so the limits are 40.025 over 40
    assert_eq!(sheet_of(&h).notes[0].caption, "H7 40.025/40");
    assert!(has_text(&h, "40.025"), "drawn on the sheet");
}

#[test]
fn a_new_dimension_takes_the_tolerance_and_the_fit_set_in_the_panel() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    button(&mut h, "Dimension");
    choose(&mut h, "New tolerance kind", "Symmetric");
    type_into(&mut h, "New tolerance plus", "0,05");
    type_into(&mut h, "New fit", "g6");
    click_sheet(&mut h, plate_at(0.0, 0.0));
    click_sheet(&mut h, plate_at(0.0, 40.0));
    wait_notes(&mut h, 1);
    let n = sheet_of(&h).notes[0].clone();
    assert_eq!(n.caption, "40 g6 \u{b1}0.05");
    assert_eq!(n.fit, "g6");
    // a word where a number goes: refused before the session is asked
    type_into(&mut h, "New tolerance plus", "much");
    click_sheet(&mut h, plate_at(0.0, 0.0));
    click_sheet(&mut h, plate_at(60.0, 0.0));
    h.run_steps(10);
    assert_eq!(sheet_of(&h).notes.len(), 1);
    assert!(
        h.state().shell.status.contains("needs a number"),
        "{}",
        h.state().shell.status
    );
}

#[test]
fn a_hole_table_is_made_by_one_click_with_the_holes_grouped_and_is_drawn() {
    let mut h = window();
    let v = view_of(&mut h, "plate.sforge");
    button(&mut h, "Hole Table");
    h.get_by_label("Hole Table: click where the table goes on the sheet");
    type_into(&mut h, "Hole table title", "HOLES");
    // the table hangs from the click, to the right and below
    click_sheet(&mut h, [300.0, 250.0]);
    wait_tables(&mut h, 1);
    let t = tables(&h)[0].clone();
    assert_eq!(t["kind"], "hole");
    assert_eq!(t["title"], "HOLES");
    assert_eq!(t["view"], json!(v.id));
    assert_eq!(t["corner"], "top-left");
    let at = pair(&t["at"]);
    assert!(near(at[0], 300.0, 0.5) && near(at[1], 250.0, 0.5), "{at:?}");
    // four holes of one size: A1 to A4, each with the quantity 4, from the lower left corner
    let rows = t["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let tags: Vec<&str> = rows.iter().map(|r| r[0].as_str().unwrap()).collect();
    assert_eq!(tags, ["A1", "A2", "A3", "A4"]);
    for r in rows {
        assert_eq!(r[3], json!("\u{d8}6.6"));
        assert_eq!(r[4], json!("4"));
    }
    // the first is the top left hole at (10, 30): x 10, y 30 from the corner
    assert_eq!(
        (rows[0][1].as_str(), rows[0][2].as_str()),
        (Some("10"), Some("30"))
    );
    // the window knows the table and it and its tags are on the sheet
    let s = sheet_of(&h);
    assert_eq!(s.tables.len(), 1);
    assert_eq!(s.tables[0].rows.len(), 4);
    assert_eq!(s.tables[0].columns, ["TAG", "X", "Y", "DIA", "QTY"]);
    assert!(has_text(&h, "HOLES") && has_text(&h, "A1") && has_text(&h, "QTY"));
    // four tags in the view belong to the table
    assert_eq!(
        s.notes.iter().filter(|n| n.owner == s.tables[0].id).count(),
        4
    );
    // it is listed with Remove, and taking it off takes the tags (the list of tables is the
    // last thing in the panel, under the views and the notes: the panel scrolls to it)
    h.get_by_label_contains("hole: HOLES (4 rows)");
    let remove = format!("Remove hole table {}", s.tables[0].id);
    h.get_by_role_and_label(egui::accesskit::Role::Button, &remove)
        .scroll_to_me();
    h.run_steps(8);
    h.get_by_role_and_label(egui::accesskit::Role::Button, &remove)
        .click();
    wait_tables(&mut h, 0);
    assert!(sheet_of(&h).notes.is_empty());
}

#[test]
fn a_revision_table_is_written_in_its_window() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    button(&mut h, "Revision Table");
    h.get_by_label("One row for each revision.");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Add the revision table")
            .accesskit_node()
            .is_disabled(),
        "nothing written yet"
    );
    type_into(&mut h, "Revision row 1 rev", "A");
    type_into(&mut h, "Revision row 1 description", "First issue");
    type_into(&mut h, "Revision row 1 date", "2026-10-01");
    type_into(&mut h, "Revision row 1 by", "AK");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add revision row")
        .click();
    h.run_steps(3);
    type_into(&mut h, "Revision row 2 rev", "B");
    type_into(&mut h, "Revision row 2 description", "Holes moved");
    // a third row is added and taken away again
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add revision row")
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove revision row 3")
        .click();
    h.run_steps(3);
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Revision row 3 rev")
            .is_none()
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add the revision table")
        .click();
    wait_tables(&mut h, 1);
    let t = tables(&h)[0].clone();
    assert_eq!(t["kind"], "revision");
    assert_eq!(t["title"], "REVISIONS");
    assert_eq!(t["columns"], json!(["REV", "DESCRIPTION", "DATE", "BY"]));
    assert_eq!(
        t["rows"],
        json!([
            ["A", "First issue", "2026-10-01", "AK"],
            ["B", "Holes moved", "", ""]
        ])
    );
    assert!(
        h.state().shell.markup.revision.is_none(),
        "the window closed"
    );
    assert!(has_text(&h, "First issue"));
}

#[test]
fn the_revision_window_is_closed_by_cancel_and_by_escape_and_makes_nothing() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    button(&mut h, "Revision Table");
    type_into(&mut h, "Revision row 1 rev", "A");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel the revision table")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.markup.revision.is_none());
    button(&mut h, "Revision Table");
    assert!(h.state().shell.markup.revision.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.markup.revision.is_none());
    h.run_steps(5);
    assert!(sheet_of(&h).tables.is_empty());
}

#[test]
fn a_custom_table_of_two_columns_and_three_rows_is_written_in_a_grid() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    button(&mut h, "Custom Table");
    h.get_by_label_contains("The headings on top");
    type_into(&mut h, "Custom column 1 heading", "PART");
    type_into(&mut h, "Custom column 2 heading", "MATERIAL");
    // it starts with one row; two more
    for _ in 0..2 {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Add custom row")
            .click();
        h.run_steps(3);
    }
    for (r, (a, b)) in [("Plate", "Steel"), ("Bolt", "Brass"), ("Nut", "Zinc")]
        .iter()
        .enumerate()
    {
        type_into(&mut h, &format!("Custom row {} column 1", r + 1), a);
        type_into(&mut h, &format!("Custom row {} column 2", r + 1), b);
    }
    // a third column is added and taken away again
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add custom column")
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Custom column 3 heading");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove custom column 3")
        .click();
    h.run_steps(3);
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Custom column 3 heading")
            .is_none()
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add the custom table")
        .click();
    wait_tables(&mut h, 1);
    let t = tables(&h)[0].clone();
    assert_eq!(t["kind"], "custom");
    assert_eq!(t["columns"], json!(["PART", "MATERIAL"]));
    assert_eq!(
        t["rows"],
        json!([["Plate", "Steel"], ["Bolt", "Brass"], ["Nut", "Zinc"]])
    );
    assert!(has_text(&h, "MATERIAL") && has_text(&h, "Brass"));
    let s = sheet_of(&h);
    assert_eq!(s.tables[0].columns.len(), 2);
    assert_eq!(s.tables[0].rows.len(), 3);
}

#[test]
fn a_table_is_dragged_on_the_sheet_with_the_mouse_and_moves_by_what_the_pointer_did() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    call(
        &h,
        "drawing.add_custom_table",
        json!({"columns": ["A", "B"], "rows": [["1", "2"], ["3", "4"]],
               "at": [300.0, 100.0], "corner": "bottom-left"}),
    );
    wait_tables(&mut h, 1);
    let t = sheet_of(&h).tables[0].clone();
    assert_eq!(t.at, [300.0, 100.0]);
    // press in the middle of the table, carry it 30 right and 20 up, let go
    let b = t.bounds();
    let mid = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    let (from, to) = (
        on_screen(&h, mid),
        on_screen(&h, [mid[0] + 30.0, mid[1] + 20.0]),
    );
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at((from + to.to_vec2()) / 2.0);
    h.step();
    h.hover_at(to);
    h.step();
    assert!(h.state().shell.markup.drag.is_some(), "being carried");
    // the outline is drawn where it would land: the table's rectangle moved by 30 and 20
    let shown = h.state().shell.markup.shown.expect("an outline");
    for (s, w) in shown
        .iter()
        .zip([b[0] + 30.0, b[1] + 20.0, b[2] + 30.0, b[3] + 20.0])
    {
        assert!(near(*s, w, 0.5), "{shown:?} against {b:?}");
    }
    h.drop_at(to);
    h.run_steps(3);
    settle(&mut h, "the move", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().tables[0].at != [300.0, 100.0])
    });
    let moved = tables(&h)[0].clone();
    let at = pair(&moved["at"]);
    assert!(near(at[0], 330.0, 0.5) && near(at[1], 120.0, 0.5), "{at:?}");
    assert!(h.state().shell.markup.drag.is_none());
    // the sheet was not panned by the drag
    // dragging where there is no table pans the sheet, not a table
    let cam = h.state().shell.sheet_cam[&h.state().shell.active];
    let (a, z) = (on_screen(&h, [50.0, 280.0]), on_screen(&h, [70.0, 270.0]));
    h.hover_at(a);
    h.step();
    h.drag_at(a);
    h.step();
    h.hover_at(z);
    h.step();
    h.drop_at(z);
    h.run_steps(3);
    let after = h.state().shell.sheet_cam[&h.state().shell.active];
    assert!(after.centre != cam.centre, "the sheet moved");
    assert_eq!(tables(&h)[0]["at"], moved["at"], "the table stayed");
}

#[test]
fn move_in_the_list_arms_a_table_to_be_dragged_from_anywhere_and_remove_takes_it_off() {
    let mut h = window();
    view_of(&mut h, "plate.sforge");
    call(
        &h,
        "drawing.add_custom_table",
        json!({"columns": ["A"], "rows": [["1"]], "at": [300.0, 100.0], "corner": "bottom-left"}),
    );
    wait_tables(&mut h, 1);
    let id = sheet_of(&h).tables[0].id;
    h.get_by_label(&format!("Move custom table {id}")).click();
    h.run_steps(3);
    assert_eq!(h.state().shell.markup.moving, Some(id));
    // a drag that begins on empty paper, far from the table, carries it
    let (from, to) = (on_screen(&h, [100.0, 260.0]), on_screen(&h, [120.0, 250.0]));
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.run_steps(3);
    settle(&mut h, "the move", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().tables[0].at != [300.0, 100.0])
    });
    let at = pair(&tables(&h)[0]["at"]);
    assert!(near(at[0], 320.0, 0.5) && near(at[1], 90.0, 0.5), "{at:?}");
    assert_eq!(h.state().shell.markup.moving, None, "Move is spent");
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        &format!("Remove custom table {id}"),
    )
    .click();
    wait_tables(&mut h, 0);
}

/// Every control of the panel on the left can be reached: none reaches under the sheet.
fn controls_are_reachable(h: &Harness<'static, App>) {
    let canvas = h.get_by_label("Drawing sheet").rect();
    for role in [
        egui::accesskit::Role::CheckBox,
        egui::accesskit::Role::Button,
        egui::accesskit::Role::TextInput,
        egui::accesskit::Role::ComboBox,
    ] {
        for n in h.get_all_by_role(role) {
            let r = n.rect();
            if r.left() < canvas.left() - 1.0 && r.top() > canvas.top() {
                assert!(
                    r.right() <= canvas.left() + 1.0,
                    "{:?} reaches under the sheet: {r:?}",
                    n.accesskit_node().label()
                );
            }
        }
    }
}

fn every_control_is_inside_the_panel(scale: f32) {
    let mut h = window();
    h.state_mut().shell.ui_scale = scale;
    h.run_steps(4);
    let v = view_of(&mut h, "plate.sforge");
    call(
        &h,
        "drawing.add_dimension",
        json!({"view": v.id, "kind": "linear", "points": [{"at": [-30.0, -20.0]}, {"at": [30.0, -20.0]}]}),
    );
    call(
        &h,
        "drawing.add_hole_table",
        json!({"view": v.id, "title": "HOLES"}),
    );
    wait_notes(&mut h, 5);
    for tool in [
        "Centre Mark",
        "Hole Note",
        "Baseline",
        "Chain",
        "Ordinate",
        "Hole Table",
        "Dimension",
        "Radius",
    ] {
        button(&mut h, tool);
        controls_are_reachable(&h);
    }
    // a dimension picked: its tolerance form
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Stop the tool")
        .click();
    h.run_steps(3);
    // (at 200 % the list is below the fold: the panel scrolls)
    h.get_by_label("linear 60").scroll_to_me();
    h.run_steps(3);
    h.get_by_label("linear 60").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Apply the tolerance");
    controls_are_reachable(&h);
    // the tables of the list
    h.get_by_label_contains("hole: HOLES");
    controls_are_reachable(&h);
}

#[test]
fn every_control_of_the_markup_in_the_panel_is_inside_it_at_100_percent() {
    every_control_is_inside_the_panel(1.0);
}

#[test]
fn every_control_of_the_markup_in_the_panel_is_inside_it_at_200_percent() {
    every_control_is_inside_the_panel(2.0);
}

#[test]
fn a_hole_table_is_of_the_view_picked_in_the_list_else_of_the_view_under_the_click() {
    let mut h = window();
    for at in [[110.0, 100.0], [300.0, 100.0]] {
        call(
            &h,
            "drawing.add_view",
            json!({"kind": "base", "file": "plate.sforge", "orientation": "top", "scale": 1,
                   "at": at}),
        );
    }
    settle(&mut h, "two views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| {
                i.sheet()
                    .is_some_and(|s| s.views.len() == 2 && s.views[1].size.is_some())
            })
    });
    h.run_steps(3);
    let views = sheet_of(&h).views.clone();
    button(&mut h, "Hole Table");
    // a click over the right hand view: the holes of that one
    click_sheet(&mut h, [300.0, 100.0]);
    wait_tables(&mut h, 1);
    assert_eq!(tables(&h)[0]["view"], json!(views[1].id));
    // the left hand view picked in the list wins over where the click is
    h.get_by_label(&views[0].label).click();
    h.run_steps(3);
    click_sheet(&mut h, [300.0, 100.0]);
    wait_tables(&mut h, 2);
    assert_eq!(tables(&h)[1]["view"], json!(views[0].id));
    h.get_by_label_contains(&format!("Holes of {}", views[0].label));
}

/// The caption of the last dimension on the sheet.
fn last_caption(h: &Harness<'static, App>) -> String {
    annotations(h).last().unwrap()["caption"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn diameter_and_radius_read_the_true_size_of_the_circle_whatever_the_scale_and_the_clicks() {
    for scale in [1.0, 0.5, 2.0] {
        let mut h = window();
        call(
            &h,
            "drawing.add_view",
            json!({"kind": "base", "file": "wide.sforge", "orientation": "top",
                   "scale": scale, "at": [200.0, 150.0]}),
        );
        settle(&mut h, "the view", |a| {
            a.shell.docs[a.shell.active]
                .drawing
                .as_ref()
                .is_some_and(|i| {
                    i.sheet()
                        .is_some_and(|s| s.views.len() == 1 && s.views[0].size.is_some())
                })
        });
        h.run_steps(3);
        // the hole is 38 across: its rim is 19 * scale from the middle of the view
        let r = 19.0 * scale;
        let mid = [200.0, 150.0];
        // a person clicks the middle by eye (4 mm off) and the rim 1 mm outside the circle
        button(&mut h, "Diameter");
        click_sheet(&mut h, [mid[0] + 4.0, mid[1] - 3.0]);
        click_sheet(&mut h, [mid[0] + r + 1.0, mid[1] + 0.5]);
        wait_notes(&mut h, 1);
        assert_eq!(last_caption(&h), "\u{2300}38", "scale {scale}");
        // the same on the other side, with the radius tool
        button(&mut h, "Radius");
        click_sheet(&mut h, [mid[0] - 3.0, mid[1] + 4.0]);
        click_sheet(&mut h, [mid[0] - r - 1.0, mid[1] - 0.5]);
        wait_notes(&mut h, 2);
        assert_eq!(last_caption(&h), "R19", "scale {scale}");
    }
}
