#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The leader note and the table from CSV text in the window, with the pointer. What is drawn is
//! checked against numbers worked out here: the plate is 60 x 40 x 10, seen from above at full size
//! with its middle at (200, 150), so a point (x, y) of the view is the sheet's (x + 200, y + 150);
//! the text is 3.5 high, its widths come from the advance units of the font file.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_bridge::Item;
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::tips::{HINT, tip};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The project folder of the window this test thread made.
    static PROJECT: std::cell::RefCell<std::path::PathBuf> = const { std::cell::RefCell::new(std::path::PathBuf::new()) };
}

const H: f64 = 3.5;
const REGULAR: &[u8] = include_bytes!("../../sf-drawing/fonts/LiberationSans-Regular.ttf");

/// How wide a text is, from the advance widths of the font itself.
fn tw(text: &str) -> f64 {
    let face = ttf_parser::Face::parse(REGULAR, 0).unwrap();
    let upm = f64::from(face.units_per_em());
    let cap = f64::from(face.capital_height().unwrap()) / upm;
    let em: f64 = text
        .chars()
        .map(|c| {
            let g = face.glyph_index(c).unwrap();
            f64::from(face.glyph_hor_advance(g).unwrap())
        })
        .sum::<f64>()
        / upm;
    em * (H / cap)
}

fn window() -> Harness<'static, App> {
    window_sized(egui::vec2(1500.0, 900.0))
}

fn window_sized(size: egui::Vec2) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-notes-ui-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    PROJECT.with(|p| *p.borrow_mut() = project.clone());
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
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    part(&h, "plate.sforge", json!({"a": 60, "b": 40, "c": 10}));
    call(&h, "drawing.new", json!({"title": "Symbols"}));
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

fn part(h: &Harness<'static, App>, file: &str, primitive: Value) {
    let d = call(h, "part.new", json!({}))["doc"].clone();
    let mut args = primitive;
    args["doc"] = d.clone();
    args["kind"] = json!("box");
    call(h, "feature.add_primitive", args);
    save(h, &d, file);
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
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}; the status says: {}",
            h.state().shell.status
        );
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

fn annotations(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "drawing.info", json!({}))["sheets"][0]["annotations"]
        .as_array()
        .unwrap()
        .clone()
}

/// A base view of a saved part, at (200, 150).
fn view_of(h: &mut Harness<'static, App>, file: &str, orientation: &str, scale: f64) -> i64 {
    let id = call(
        h,
        "drawing.add_view",
        json!({"kind": "base", "file": file, "orientation": orientation, "scale": scale,
               "at": [200.0, 150.0]}),
    )["view"]
        .as_i64()
        .unwrap();
    wait_views(h, 1);
    id
}

fn wait_views(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| {
                i.sheet()
                    .is_some_and(|s| s.views.len() == n && s.views.iter().all(|v| v.size.is_some()))
            })
    });
    h.run_steps(3);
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

/// Press a button of the Manage tab (in the menu "More buttons" if the window has no room).
fn button(h: &mut Harness<'static, App>, name: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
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

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

type Pt = (f64, f64);

fn same(a: Pt, b: Pt) -> bool {
    near(a.0, b.0) && near(a.1, b.1)
}

fn has_line(h: &Harness<'static, App>, a: Pt, b: Pt) -> bool {
    info(h).items.iter().any(|i| match i {
        Item::Line { a: p, b: q, .. } => {
            (same(*p, a) && same(*q, b)) || (same(*p, b) && same(*q, a))
        }
        _ => false,
    })
}

fn has_text(h: &Harness<'static, App>, text: &str, at: Pt) -> bool {
    info(h)
        .items
        .iter()
        .any(|i| matches!(i, Item::Text { text: t, at: p, .. } if t == text && same(*p, at)))
}

// ------------------------------------------------------------------ the tips

// ------------------------------------------------------------------ the leader note

/// The Leader Note tool, armed (it stays armed after a note: pressing it again would end it).
fn arm(h: &mut Harness<'static, App>) {
    if h.state().shell.sheet_tool.as_deref() != Some("Leader Note") {
        button(h, "Leader Note");
    }
}

fn press(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, name)
        .click();
    h.run_steps(3);
}

fn note_form_text(h: &Harness<'static, App>) -> String {
    h.state()
        .shell
        .markup
        .notes
        .note
        .as_ref()
        .unwrap()
        .text
        .clone()
}

/// A leader note made with three clicks, Enter and the window: a leader from (210, 150) round a
/// bend at (210, 160) to the words at (230, 165) with a dot at the tip.
fn make_note(h: &mut Harness<'static, App>) {
    button(h, "Leader Note");
    assert!(h.state().shell.status.contains("click the point"));
    click_sheet(h, [210.0, 150.0]);
    assert!(h.state().shell.status.contains("bends"));
    click_sheet(h, [210.0, 160.0]);
    click_sheet(h, [230.0, 165.0]);
    // nothing is made until Enter
    assert!(h.state().shell.markup.notes.note.is_none());
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(h.state().shell.markup.notes.note.is_some());
    type_into(h, "Leader note words", "Hole ");
    press(h, "Bold");
    assert_eq!(note_form_text(h), "Hole <b></b>");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Leader note words")
        .type_text("AB");
    h.run_steps(3);
    assert_eq!(note_form_text(h), "Hole <b>AB</b>");
}

#[test]
fn a_leader_note_with_a_bend_a_dot_and_bold_words_is_drawn_where_the_clicks_were() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    make_note(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Dot at the tip")
        .click();
    h.run_steps(3);
    press(&mut h, "Add the leader note");
    wait_notes(&mut h, 1);
    // the leader runs (210,150) (210,160) (230,165); the words start 1.2 over the last point
    let leader = info(&h).items.iter().find_map(|i| match i {
        Item::Path { points, .. } if points.len() == 3 => Some(points.clone()),
        _ => None,
    });
    let leader = leader.expect("the leader as a path of three points");
    assert!(same(leader[0], (210.0, 150.0)));
    assert!(same(leader[1], (210.0, 160.0)));
    assert!(same(leader[2], (230.0, 165.0)));
    // a dot of 0.3 of the 4.2 mm arrow on the tip
    assert!(info(&h).items.iter().any(|i| matches!(i,
        Item::Ellipse { centre, rx, brush: Some(_), .. } if same(*centre, (210.0, 150.0)) && near(*rx, 1.26))));
    // "Hole " regular, then "AB" bold after it
    assert!(has_text(&h, "Hole ", (230.0, 166.2)));
    assert!(info(&h).items.iter().any(|i| matches!(i,
        Item::Text { text, at, bold: true, .. } if text == "AB" && same(*at, (230.0 + tw("Hole "), 166.2)))));
    let notes = annotations(&h);
    assert_eq!(notes[0]["kind"], json!("leader"));
    // undo takes it off, redo brings it back
    call(&h, "session.undo", json!({}));
    wait_notes(&mut h, 0);
    assert!(!has_text(&h, "Hole ", (230.0, 166.2)));
    call(&h, "session.redo", json!({}));
    wait_notes(&mut h, 1);
    assert!(has_text(&h, "Hole ", (230.0, 166.2)));
}

#[test]
fn the_format_buttons_put_tags_round_the_selection_and_the_signs_and_fields_after_it() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Leader Note");
    click_sheet(&mut h, [210.0, 150.0]);
    click_sheet(&mut h, [230.0, 165.0]);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    type_into(&mut h, "Leader note words", "12");
    press(&mut h, "Diameter sign");
    press(&mut h, "Plus-minus sign");
    assert_eq!(note_form_text(&h), "12%%c%%p");
    // a field from the list lands at the cursor, written in curly brackets
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Insert a field")
        .click();
    h.run_steps(3);
    h.get_all_by_label("Sheet.Scale").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(note_form_text(&h), "12%%c%%p{Sheet.Scale}");
    // it is filled in on the sheet, and the signs are drawn
    h.state_mut().shell.markup.notes.note.as_mut().unwrap().text =
        "%%c12 {Sheet.Scale} <sup>2</sup>".into();
    h.run_steps(2);
    press(&mut h, "Add the leader note");
    wait_notes(&mut h, 1);
    assert!(has_text(&h, "\u{2300}12 1:1 ", (230.0, 166.2)));
    // the superscript is 0.7 of the size and 0.6 of it higher
    assert!(info(&h).items.iter().any(|i| matches!(i,
        Item::Text { text, at, height, .. } if text == "2" && near(*height, 2.45)
            && near(at.1, 166.2 + 2.1))));
    // no arrow is wanted with "none": a second note
    arm(&mut h);
    click_sheet(&mut h, [180.0, 140.0]);
    click_sheet(&mut h, [185.0, 135.0]);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(
        h.state().shell.markup.notes.note.is_some(),
        "{} / {:?}",
        h.state().shell.status,
        h.state().shell.sheet_clicks
    );
    type_into(&mut h, "Leader note words", "x");
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Nothing at the tip")
        .click();
    h.run_steps(3);
    press(&mut h, "Add the leader note");
    wait_notes(&mut h, 2);
    assert!(has_line(&h, (180.0, 140.0), (185.0, 135.0)));
    assert!(!info(&h).items.iter().any(|i| matches!(i,
        Item::Polygon { points, .. } if points.len() == 3 && same(points[0], (180.0, 140.0)))));
}

#[test]
fn an_empty_note_is_refused_in_the_window_and_cancel_and_escape_make_nothing() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Leader Note");
    click_sheet(&mut h, [210.0, 150.0]);
    click_sheet(&mut h, [230.0, 165.0]);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    // OK with nothing written: the window stays and says why
    press(&mut h, "Add the leader note");
    assert!(h.state().shell.markup.notes.note.is_some());
    assert!(
        h.state()
            .shell
            .markup
            .notes
            .note
            .as_ref()
            .unwrap()
            .error
            .as_deref()
            .is_some_and(|e| e.contains("Write the words"))
    );
    press(&mut h, "Cancel the leader note");
    assert!(h.state().shell.markup.notes.note.is_none());
    h.run_steps(3);
    assert!(sheet_of(&h).notes.is_empty());
    // Escape closes it too
    arm(&mut h);
    click_sheet(&mut h, [210.0, 150.0]);
    click_sheet(&mut h, [230.0, 165.0]);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert!(h.state().shell.markup.notes.note.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.markup.notes.note.is_none());
    h.run_steps(5);
    assert!(sheet_of(&h).notes.is_empty());
}

// ------------------------------------------------------------------ the table from CSV

fn tables(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "drawing.info", json!({}))["sheets"][0]["tables"]
        .as_array()
        .unwrap()
        .clone()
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

#[test]
fn a_csv_file_becomes_a_table_from_the_window_and_the_headings_can_be_switched_off() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    let dir = PROJECT.with(|p| p.borrow().clone());
    std::fs::write(dir.join("parts.csv"), "Name;Qty\n\"Bolt, M6\";4\nNut;8\n").unwrap();
    button(&mut h, "Import Table");
    // nothing given: refused inside the window
    press(&mut h, "Add the CSV table");
    assert!(
        h.state()
            .shell
            .markup
            .notes
            .table
            .as_ref()
            .unwrap()
            .error
            .as_deref()
            .is_some_and(|e| e.contains("Paste the CSV text"))
    );
    type_into(&mut h, "Table CSV file", "parts.csv");
    type_into(&mut h, "Table title", "PARTS");
    press(&mut h, "Add the CSV table");
    wait_tables(&mut h, 1);
    let t = tables(&h)[0].clone();
    assert_eq!(t["title"], "PARTS");
    assert_eq!(t["columns"], json!(["Name", "Qty"]));
    assert_eq!(t["rows"], json!([["Bolt, M6", "4"], ["Nut", "8"]]));
    assert!(has_any_text(&h, "Bolt, M6") && has_any_text(&h, "Qty"));
    assert!(h.state().shell.markup.notes.table.is_none());
    // a pasted text with the first row as data: the columns are named, no heading row is drawn
    button(&mut h, "Import Table");
    h.state_mut().shell.markup.notes.table.as_mut().unwrap().csv = "1,2\n3,4\n".into();
    h.run_steps(2);
    tick(&mut h, "First row is the headings");
    press(&mut h, "Add the CSV table");
    wait_tables(&mut h, 2);
    let t = tables(&h)[1].clone();
    assert_eq!(t["columns"], json!(["Column 1", "Column 2"]));
    assert_eq!(t["rows"], json!([["1", "2"], ["3", "4"]]));
    assert_eq!(t["heading"], json!(false));
    assert!(!has_any_text(&h, "Column 1"));
    // both a file and a text: refused
    button(&mut h, "Import Table");
    h.state_mut().shell.markup.notes.table.as_mut().unwrap().csv = "a,b".into();
    type_into(&mut h, "Table CSV file", "parts.csv");
    press(&mut h, "Add the CSV table");
    assert!(
        h.state()
            .shell
            .markup
            .notes
            .table
            .as_ref()
            .unwrap()
            .error
            .as_deref()
            .is_some_and(|e| e.contains("not both"))
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.markup.notes.table.is_none());
    assert_eq!(tables(&h).len(), 2);
}

fn has_any_text(h: &Harness<'static, App>, text: &str) -> bool {
    info(h)
        .items
        .iter()
        .any(|i| matches!(i, Item::Text { text: t, .. } if t == text))
}

// ------------------------------------------------------------------ tips and fit

/// Hover a button, see the short tip with the reminder, press the wheel and see the long tip.
fn press_wheel(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    assert!(short.len() <= 60 && long.len() <= 330, "{key}");
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    h.get_by_label(HINT);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
    h.get_by_label(long);
}

#[test]
fn the_buttons_and_the_fields_of_the_note_and_table_windows_show_their_long_tips() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    for name in ["Leader Note", "Import Table"] {
        if h.query_by_role_and_label(egui::accesskit::Role::Button, name)
            .is_none()
        {
            h.get_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
                .click();
            h.run_steps(3);
        }
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, name)
            .rect()
            .center();
        press_wheel(&mut h, at, name);
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    button(&mut h, "Leader Note");
    click_sheet(&mut h, [210.0, 150.0]);
    click_sheet(&mut h, [230.0, 165.0]);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    for (role, label, key) in [
        (egui::accesskit::Role::Button, "Bold", "notes:Bold"),
        (egui::accesskit::Role::Button, "Italic", "notes:Italic"),
        (
            egui::accesskit::Role::Button,
            "Underline",
            "notes:Underline",
        ),
        (
            egui::accesskit::Role::Button,
            "Superscript",
            "notes:Superscript",
        ),
        (egui::accesskit::Role::Button, "Fraction", "notes:Fraction"),
        (
            egui::accesskit::Role::Button,
            "Degree sign",
            "notes:Degree sign",
        ),
        (
            egui::accesskit::Role::TextInput,
            "Leader note words",
            "notes:Words",
        ),
        (
            egui::accesskit::Role::ComboBox,
            "Insert a field",
            "notes:Field",
        ),
        (
            egui::accesskit::Role::TextInput,
            "Leader note text height",
            "notes:Text height",
        ),
    ] {
        let at = h.get_by_role_and_label(role, label).rect().center();
        press_wheel(&mut h, at, key);
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    button(&mut h, "Import Table");
    for (role, label, key) in [
        (
            egui::accesskit::Role::TextInput,
            "Table title",
            "table:Title",
        ),
        (
            egui::accesskit::Role::TextInput,
            "Table CSV text",
            "table:CSV text",
        ),
        (
            egui::accesskit::Role::TextInput,
            "Table CSV file",
            "table:File",
        ),
        (
            egui::accesskit::Role::CheckBox,
            "First row is the headings",
            "table:Header row",
        ),
        (
            egui::accesskit::Role::TextInput,
            "Table row height",
            "table:Row height",
        ),
        (
            egui::accesskit::Role::TextInput,
            "Table text height",
            "table:Text height",
        ),
    ] {
        let at = h.get_by_role_and_label(role, label).rect().center();
        press_wheel(&mut h, at, key);
    }
}

#[test]
fn the_note_and_table_windows_fit_the_screen_at_every_interface_size() {
    let mut h = window_sized(egui::vec2(1280.0, 720.0));
    view_of(&mut h, "plate.sforge", "top", 1.0);
    for scale in [1.0_f32, 1.25, 1.5] {
        h.state_mut().shell.ui_scale = scale;
        // (a window keeps the place it had; a new interface size starts them afresh)
        h.ctx.memory_mut(|m| m.reset_areas());
        h.run_steps(10);
        if h.state().shell.sheet_tool.as_deref() != Some("Leader Note") {
            h.state_mut().shell.run_command("Leader Note");
            h.run_steps(3);
        }
        click_sheet(&mut h, [210.0, 150.0]);
        click_sheet(&mut h, [230.0, 165.0]);
        h.key_press(egui::Key::Enter);
        h.run_steps(6);
        let win = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::drawingnotes::NOTE_WINDOW)))
            .expect("the note window");
        assert!(
            h.ctx.content_rect().expand(0.5).contains_rect(win),
            "{scale}: {win:?}"
        );
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(
            h.state().shell.markup.notes.note.is_none(),
            "{scale}: escape"
        );
        // (by the command: at the larger sizes the ribbon puts buttons in its overflow menu)
        h.state_mut().shell.run_command("Import Table");
        h.run_steps(4);
        assert!(
            h.state().shell.markup.notes.table.is_some(),
            "{scale}: {}",
            h.state().shell.status
        );
        let win = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::drawingnotes::TABLE_WINDOW)))
            .expect("the table window");
        assert!(
            h.ctx.content_rect().expand(0.5).contains_rect(win),
            "{scale}: {win:?}"
        );
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
    }
}
