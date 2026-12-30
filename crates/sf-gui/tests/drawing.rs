#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A drawing in the window: the sheet drawn, the lists beside it, and the windows that make views.
//! What is shown is checked against what the session says; what the windows make is checked
//! against the command an agent would give.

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

/// A window on a session with a block saved as a part and an empty drawing in front.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-drawing-ui-{}-{n}", std::process::id()));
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
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "block.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    call(&h, "drawing.new", json!({"title": "Block"}));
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
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn info(h: &Harness<'static, App>) -> sf_bridge::DrawingInfo {
    let a = h.state().shell.active;
    h.state().shell.docs[a].drawing.clone().expect("a drawing")
}

fn wait_views(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.views.len() == n))
    });
    h.run_steps(3);
}

fn open(h: &mut Harness<'static, App>, button: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, button)
        .click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
}

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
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

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

#[test]
fn an_empty_drawing_shows_its_sheet_and_the_words_of_its_title_block() {
    let h = window();
    h.get_by_label("Drawing sheet");
    h.get_by_label("None yet. Use Base View.");
    let i = info(&h);
    assert_eq!((i.width, i.height), (420.0, 297.0));
    assert!(!i.items.is_empty(), "the frame and the title block");
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Title block Title")
            .value()
            .as_deref(),
        Some("Block")
    );
    h.get_by_label_contains("A3 landscape");
}

#[test]
fn the_base_view_window_previews_the_view_and_makes_what_the_command_makes() {
    let mut h = window();
    open(&mut h, "Base View");
    // the status line speaks of the sheet, where the preview is drawn (run 5: "the part shows
    // the result" on a drawing)
    let status = h.state().shell.status.clone();
    assert_eq!(
        status, "Base View: fill in the fields; the sheet shows the result",
        "{status}"
    );
    // nothing chosen: it says what
    h.get_by_label("Choose: Part or assembly.");
    type_into(&mut h, "Part or assembly", "block.sforge");
    settled_preview(&mut h);
    // the preview has the view; the drawing has none yet
    let p = h.state().shell.docs[h.state().shell.active]
        .drawing_preview
        .clone()
        .expect("a preview");
    assert_eq!(p.sheet().unwrap().views.len(), 1);
    assert_eq!(info(&h).sheet().unwrap().views.len(), 0);
    ok(&mut h);
    wait_views(&mut h, 1);
    let v = info(&h).sheet().unwrap().views[0].clone();
    assert_eq!(
        (v.kind.as_str(), v.file.as_deref()),
        ("base", Some("block.sforge"))
    );
    // the same by the command, in another drawing
    let other = call(&h, "drawing.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = call(
        &h,
        "drawing.add_view",
        json!({"doc": other, "kind": "base", "file": "block.sforge"}),
    );
    let _ = r;
    let theirs = call(&h, "drawing.info", json!({"doc": other}))["sheets"][0]["views"][0].clone();
    for (k, mine) in [
        ("kind", json!(v.kind)),
        ("scale", json!(v.scale)),
        ("display", json!(v.display)),
        ("orientation", json!(v.orientation)),
    ] {
        assert_eq!(theirs[k], mine, "{k}");
    }
}

#[test]
fn projected_section_detail_and_auxiliary_views_come_from_the_view_picked() {
    let mut h = window();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "front"}),
    );
    wait_views(&mut h, 1);
    let base = info(&h).sheet().unwrap().views[0].clone();
    // projected below
    open(&mut h, "Projected");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["parent"],
        json!(base.id),
        "the view there is"
    );
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 2);
    let below = info(&h).sheet().unwrap().views[1].clone();
    assert_eq!((below.kind.as_str(), below.parent), ("projected", base.id));
    assert!(
        below.at[1] < base.at[1],
        "below it on the sheet: {:?} {:?}",
        below.at,
        base.at
    );
    // a section across the middle
    open(&mut h, "Section View");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 3);
    assert_eq!(info(&h).sheet().unwrap().views[2].kind, "section");
    // a detail: a circle with nothing in it is said to be empty; at the corner there are lines
    open(&mut h, "Detail View");
    type_into(&mut h, "Radius of the circle (blank: found)", "8");
    settled_preview(&mut h);
    h.get_by_label_contains("nothing inside the detail circle");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    type_into(&mut h, "Middle of the circle x, y (blank: found) 1", "-20");
    type_into(&mut h, "Middle of the circle x, y (blank: found) 2", "-10");
    settled_preview(&mut h);
    assert!(
        h.state().shell.dialog.as_ref().unwrap().error.is_none(),
        "{:?}",
        h.state().shell.dialog.as_ref().unwrap().error
    );
    ok(&mut h);
    wait_views(&mut h, 4);
    let d = info(&h).sheet().unwrap().views[3].clone();
    assert_eq!(d.kind, "detail");
    // an auxiliary view needs an angle; the window starts with 45 degrees
    open(&mut h, "Auxiliary View");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 5);
    assert_eq!(info(&h).sheet().unwrap().views[4].kind, "auxiliary");
}

#[test]
fn the_standard_views_come_in_one_go_and_a_view_with_no_file_is_refused_in_the_window() {
    let mut h = window();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Standard views")
        .click();
    h.run_steps(3);
    type_into(&mut h, "Part or assembly", "block.sforge");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 4);
    // a file that is not there: the session says so
    open(&mut h, "Base View");
    type_into(&mut h, "Part or assembly", "nothing-here.sforge");
    settled_preview(&mut h);
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert!(d.error.is_some(), "{:?}", d.error);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn the_lists_change_a_views_scale_and_lines_and_remove_it_and_the_title_block_is_written() {
    let mut h = window();
    call(
        &h,
        "drawing.add_standard_views",
        json!({"file": "block.sforge"}),
    );
    wait_views(&mut h, 4);
    let base = info(&h).sheet().unwrap().views[0].clone();
    // the scale, with Enter
    type_into(&mut h, &format!("{} scale", base.label), "0.5");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    settle(&mut h, "the scale", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| (i.sheet().unwrap().views[0].scale - 0.5).abs() < 1e-9)
    });
    // the lines
    let before = base.display == "hidden";
    h.get_by_role_and_label(
        egui::accesskit::Role::CheckBox,
        &format!("{} hidden lines", base.label),
    )
    .click();
    settle(&mut h, "the lines", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| (i.sheet().unwrap().views[0].display == "hidden") != before)
    });
    // the title block: the words are on the sheet
    type_into(&mut h, "Title block Title", "Bracket");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    settle(&mut h, "the title", |a| {
        a.shell.docs[a.shell.active].drawing.as_ref().is_some_and(|i| {
            i.items.iter().any(|it| matches!(it, sf_bridge::Item::Text { text, .. } if text.contains("Bracket")))
        })
    });
    // the second sheet, and gone again
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add a sheet")
        .click();
    settle(&mut h, "two sheets", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheets.len() == 2)
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove Sheet2")
        .click();
    settle(&mut h, "one sheet", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheets.len() == 1)
    });
    // a view and those that come from it go
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        &format!("Remove {}", base.label),
    )
    .click();
    settle(&mut h, "no views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().views.is_empty())
    });
}

/// Where a place on the sheet (millimetres, y up) is on the screen, by the canvas.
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

fn tool(h: &mut Harness<'static, App>, name: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, name)
        .click();
    h.run_steps(3);
}

fn notes(h: &Harness<'static, App>) -> Vec<sf_bridge::NoteInfo> {
    info(h).sheet().unwrap().notes.clone()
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

fn corners(v: &sf_bridge::ViewInfo) -> [[f64; 2]; 4] {
    let s = v.size.unwrap();
    let (x0, x1, y0, y1) = (
        v.at[0] - s[0] / 2.0,
        v.at[0] + s[0] / 2.0,
        v.at[1] - s[1] / 2.0,
        v.at[1] + s[1] / 2.0,
    );
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

#[test]
fn a_dimension_is_made_by_two_clicks_on_the_corners_of_a_view_and_reads_the_size_of_the_part() {
    let mut h = window();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "top"}),
    );
    wait_views(&mut h, 1);
    let v = info(&h).sheet().unwrap().views[0].clone();
    let c = corners(&v);
    tool(&mut h, "Dimension");
    assert_eq!(h.state().shell.sheet_tool.as_deref(), Some("Dimension"));
    // a click off any view is refused
    click_sheet(&mut h, [5.0, 5.0]);
    assert!(
        h.state().shell.status.contains("click on a view"),
        "{}",
        h.state().shell.status
    );
    // along the bottom: the 40 of the block
    click_sheet(&mut h, c[0]);
    assert_eq!(h.state().shell.sheet_clicks.len(), 1);
    click_sheet(&mut h, c[1]);
    wait_notes(&mut h, 1);
    let n = notes(&h)[0].clone();
    assert_eq!(
        (n.kind.as_str(), n.view, n.caption.as_str()),
        ("linear", v.id, "40")
    );
    assert!(n.anchored, "the corners were found, so it follows the part");
    // up the side: the 30
    click_sheet(&mut h, c[1]);
    click_sheet(&mut h, c[2]);
    wait_notes(&mut h, 2);
    assert_eq!(notes(&h)[1].caption, "30");
    // straight between opposite corners: 50 (3-4-5 times ten)
    h.get_by_role_and_label(
        egui::accesskit::Role::CheckBox,
        "Straight between the points",
    )
    .click();
    h.run_steps(2);
    h.run_steps(2);
    assert!(h.state().shell.sheet_aligned);
    click_sheet(&mut h, c[0]);
    click_sheet(&mut h, c[2]);
    wait_notes(&mut h, 3);
    assert_eq!(
        (notes(&h)[2].kind.as_str(), notes(&h)[2].caption.as_str()),
        ("aligned", "50")
    );
    // the dimensions are drawn: their text is on the sheet
    assert!(
        info(&h)
            .items
            .iter()
            .any(|i| matches!(i, sf_bridge::Item::Text { text, .. } if text == "50"))
    );
    // Esc takes the clicks back, then the tool
    click_sheet(&mut h, c[0]);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.sheet_clicks.is_empty() && h.state().shell.sheet_tool.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.sheet_tool.is_none());
}

#[test]
fn angular_radius_and_diameter_dimensions_and_a_note() {
    let mut h = window();
    // a post of radius 10 seen from above is a circle
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "cylinder", "a": 10, "b": 30}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "pin.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "pin.sforge", "orientation": "top"}),
    );
    wait_views(&mut h, 1);
    let v = info(&h).sheet().unwrap().views[0].clone();
    let mid = v.at;
    let r = v.scale * 10.0;
    tool(&mut h, "Radius");
    click_sheet(&mut h, mid);
    click_sheet(&mut h, [mid[0] + r, mid[1]]);
    wait_notes(&mut h, 1);
    assert_eq!(
        (notes(&h)[0].kind.as_str(), notes(&h)[0].caption.as_str()),
        ("radius", "R10")
    );
    tool(&mut h, "Diameter");
    click_sheet(&mut h, mid);
    click_sheet(&mut h, [mid[0], mid[1] + r]);
    wait_notes(&mut h, 2);
    assert_eq!(notes(&h)[1].caption, "⌀20");
    // a note: a click, then its words
    tool(&mut h, "Note");
    click_sheet(&mut h, [mid[0] + 5.0, mid[1] + 5.0]);
    // (the Note window, in the dialog shell: its question is the purpose line under the title)
    h.get_by_role_and_label(egui::accesskit::Role::Window, "Note");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Add the note")
            .accesskit_node()
            .is_disabled()
    );
    type_into(&mut h, "Note text", "Break all edges");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add the note")
        .click();
    wait_notes(&mut h, 3);
    assert_eq!(
        (notes(&h)[2].kind.as_str(), notes(&h)[2].caption.as_str()),
        ("note", "Break all edges")
    );
    // an angle on the block: three corners of the front view make 90 degrees
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "front", "at": [330.0, 200.0], "scale": 1}),
    );
    wait_views(&mut h, 2);
    let b = info(&h).sheet().unwrap().views[1].clone();
    let c = corners(&b);
    tool(&mut h, "Angular");
    click_sheet(&mut h, c[1]);
    click_sheet(&mut h, c[0]);
    click_sheet(&mut h, c[3]);
    wait_notes(&mut h, 4);
    assert_eq!(
        (notes(&h)[3].kind.as_str(), notes(&h)[3].caption.as_str()),
        ("angular", "90.0°")
    );
}

#[test]
fn a_balloon_is_made_in_its_window_from_a_drawing_of_an_assembly() {
    let mut h = window();
    // an assembly of the block
    let drawing = h.state().shell.docs[h.state().shell.active]
        .id
        .clone()
        .unwrap();
    let a = call(&h, "assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &h,
        "assembly.place",
        json!({"doc": a, "path": "block.sforge"}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": a, "path": "asm.sforge", "overwrite": true}),
    );
    call(&h, "document.activate", json!({"doc": drawing}));
    h.run_steps(5);
    call(
        &h,
        "drawing.add_view",
        json!({"doc": drawing, "kind": "base", "file": "asm.sforge", "orientation": "front"}),
    );
    wait_views(&mut h, 1);
    open(&mut h, "Balloon");
    type_into(
        &mut h,
        "The part's file, as in the parts list",
        "block.sforge",
    );
    settled_preview(&mut h);
    ok(&mut h);
    wait_notes(&mut h, 1);
    assert_eq!(notes(&h)[0].kind, "balloon");
    // and the list of parts beside it
    open(&mut h, "Parts List");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the list", |s| {
        s.shell.docs[s.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| !i.sheet().unwrap().parts_lists.is_empty())
    });
}

/// Every control of the panel on the left can be reached: none reaches under the sheet.
fn controls_are_reachable(h: &Harness<'static, App>) {
    let canvas = h.get_by_label("Drawing sheet").rect();
    for role in [
        egui::accesskit::Role::CheckBox,
        egui::accesskit::Role::Button,
        egui::accesskit::Role::TextInput,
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

#[test]
fn every_control_of_the_drawing_panel_is_inside_it() {
    let mut h = window();
    call(
        &h,
        "drawing.add_standard_views",
        json!({"file": "block.sforge"}),
    );
    wait_views(&mut h, 4);
    call(
        &h,
        "drawing.add_dimension",
        json!({"view": info(&h).sheet().unwrap().views[0].id, "kind": "linear",
        "points": [{"model": [0, 0, 0]}, {"model": [40, 0, 0]}]}),
    );
    wait_notes(&mut h, 1);
    controls_are_reachable(&h);
    tool(&mut h, "Dimension");
    controls_are_reachable(&h);
    h.get_by_label("Straight between the points");
}

#[test]
fn a_view_that_was_bad_already_does_not_stop_a_good_one_and_a_word_is_not_a_scale() {
    let mut h = window();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "front"}),
    );
    // a detail of an empty place: it cannot be drawn
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "detail", "parent": 2, "radius": 8}),
    );
    wait_views(&mut h, 2);
    assert!(info(&h).sheet().unwrap().views[1].error.is_some());
    open(&mut h, "Projected");
    settled_preview(&mut h);
    assert!(
        h.state().shell.dialog.as_ref().unwrap().error.is_none(),
        "{:?}",
        h.state().shell.dialog.as_ref().unwrap().error
    );
    assert!(
        !h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    // a word where a number goes: the window says so before the session is asked
    type_into(&mut h, "Scale (blank: the same)", "big");
    assert!(
        h.state()
            .shell
            .dialog
            .as_ref()
            .unwrap()
            .missing
            .as_deref()
            .is_some_and(|m| m.contains("needs a number"))
    );
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn the_points_of_a_dimension_are_all_on_one_view() {
    let mut h = window();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "front", "at": [110.0, 200.0], "scale": 1}),
    );
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "top", "at": [300.0, 200.0], "scale": 1}),
    );
    wait_views(&mut h, 2);
    let views = info(&h).sheet().unwrap().views.clone();
    tool(&mut h, "Dimension");
    click_sheet(&mut h, corners(&views[0])[0]);
    assert_eq!(h.state().shell.sheet_clicks.len(), 1);
    click_sheet(&mut h, corners(&views[1])[1]);
    assert_eq!(
        h.state().shell.sheet_clicks.len(),
        1,
        "the second point is on another view: not taken"
    );
    assert!(
        h.state().shell.status.contains("one view"),
        "{}",
        h.state().shell.status
    );
    assert!(notes(&h).is_empty());
}

#[test]
fn the_base_view_list_offers_an_open_part_nobody_has_saved_and_draws_it() {
    let mut h = window();
    // a part that is only open: it has a session id and no file
    let id = call(&h, "part.new", json!({"title": "Loose"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": id, "kind": "box", "a": 70, "b": 30, "c": 20}),
    );
    settle(&mut h, "the open part", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.as_deref() == Some(id.as_str()) && d.path.is_none())
    });
    // (the drawing was in front; making the part brought it forward: go back to the drawing)
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    open(&mut h, "Base View");
    h.get_by_role_and_label(
        egui::accesskit::Role::ComboBox,
        "Part or assembly: an open document",
    )
    .click();
    h.run_steps(3);
    let title = h
        .state()
        .shell
        .docs
        .iter()
        .find(|d| d.id.as_deref() == Some(id.as_str()))
        .unwrap()
        .title
        .clone();
    h.get_all_by_label(&format!("{title} (not saved)"))
        .last()
        .unwrap()
        .click();
    h.run_steps(3);
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 1);
    let v = info(&h).sheet().unwrap().views[0].clone();
    assert_eq!(v.kind, "base");
    assert!(
        v.file.as_deref().unwrap().ends_with(".sforge"),
        "{:?}",
        v.file
    );
    assert!(v.error.is_none(), "{:?}", v.error);
}

/// The middle of the bottom edge of a view and of its right edge.
fn mid_bottom(v: &sf_bridge::ViewInfo) -> [f64; 2] {
    let c = corners(v);
    [(c[0][0] + c[1][0]) / 2.0, c[0][1]]
}

fn mid_right(v: &sf_bridge::ViewInfo) -> [f64; 2] {
    let c = corners(v);
    [c[1][0], (c[1][1] + c[2][1]) / 2.0]
}

#[test]
fn an_edge_clicked_is_lit_and_dimension_pressed_next_measures_that_edge() {
    let mut h = window();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "top"}),
    );
    wait_views(&mut h, 1);
    let v = info(&h).sheet().unwrap().views[0].clone();
    // a click in the middle of the view, away from every edge, picks nothing
    click_sheet(&mut h, v.at);
    assert!(h.state().shell.sheet_edge.is_none());
    assert!(h.query_by_label_contains("Picked edge").is_none());
    // a click on the bottom edge: it is lit, and the screen reader hears its length (the 40)
    click_sheet(&mut h, mid_bottom(&v));
    let e = h.state().shell.sheet_edge.expect("the edge is picked");
    assert!(((e.a[0] - e.b[0]).abs() - 40.0).abs() < 1e-9 && (e.a[1] - e.b[1]).abs() < 1e-9);
    h.get_by_label("Picked edge, 40 mm");
    assert!(h.state().shell.sheet_tool.is_none());
    // another edge replaces it: the side is 30
    click_sheet(&mut h, mid_right(&v));
    h.get_by_label("Picked edge, 30 mm");
    assert!(h.query_by_label("Picked edge, 40 mm").is_none());
    click_sheet(&mut h, mid_bottom(&v));
    h.get_by_label("Picked edge, 40 mm");
    // Dimension pressed with the edge picked: the dimension is made at once, of that edge
    tool(&mut h, "Dimension");
    wait_notes(&mut h, 1);
    let n = notes(&h)[0].clone();
    assert_eq!(
        (n.kind.as_str(), n.view, n.caption.as_str()),
        ("linear", v.id, "40")
    );
    assert!(n.anchored, "the ends of the edge are corners of the part");
    // the tool is not left on and the pick is spent
    assert!(h.state().shell.sheet_tool.is_none());
    assert!(h.state().shell.sheet_edge.is_none());
    assert!(h.query_by_label_contains("Picked edge").is_none());
    // the side edge gives the 30 the same way
    click_sheet(&mut h, mid_right(&v));
    tool(&mut h, "Dimension");
    wait_notes(&mut h, 2);
    assert_eq!(notes(&h)[1].caption, "30");
    // with nothing picked, Dimension still turns the two-click tool on, and again turns it off
    tool(&mut h, "Dimension");
    assert_eq!(h.state().shell.sheet_tool.as_deref(), Some("Dimension"));
    tool(&mut h, "Dimension");
    assert!(h.state().shell.sheet_tool.is_none());
    assert!(
        h.state().shell.status.contains("Dimension is off"),
        "{}",
        h.state().shell.status
    );
}
