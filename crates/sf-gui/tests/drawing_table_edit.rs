#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A table already on a drawing, changed in the Edit Table window with the pointer. The table
//! stands with its lower left corner at (100, 100) with columns of 40 and 20 mm and rows of 7 mm,
//! so its sizes after each change are worked out by hand here.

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
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window_sized(size: egui::Vec2) -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-table-ui-{}-{n}", std::process::id()));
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
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(&h, "drawing.new", json!({"title": "Tables"}));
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
    (h, project)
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

fn table(h: &Harness<'static, App>) -> Value {
    call(h, "drawing.info", json!({}))["sheets"][0]["tables"][0].clone()
}

/// The table as the window has read it back, when `ok` holds for it.
fn wait_table(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        h.run_steps(2);
        let v = table(h);
        if ok(&v) {
            // and let the window catch up with it
            let want = v["rows"].as_array().unwrap().len();
            let wide = v["columns"].as_array().unwrap().len();
            settle(h, "the drawing in the window", |a| {
                a.shell.docs[a.shell.active]
                    .drawing
                    .as_ref()
                    .and_then(|i| i.sheet())
                    .and_then(|s| s.tables.first())
                    .is_some_and(|t| t.rows.len() == want && t.columns.len() == wide)
            });
            h.run_steps(3);
            return v;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}: {v}; status {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn add_table(h: &mut Harness<'static, App>) {
    call(
        h,
        "drawing.add_custom_table",
        json!({"columns": ["A", "B"], "rows": [["1", "2"], ["3", "4"]], "at": [100.0, 100.0],
               "widths": [40.0, 20.0], "row_height": 7.0}),
    );
    settle(h, "the table", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .and_then(|i| i.sheet())
            .is_some_and(|s| !s.tables.is_empty())
    });
    h.run_steps(3);
}

fn ribbon(h: &mut Harness<'static, App>, name: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    if h.query_by_role_and_label(egui::accesskit::Role::Button, name)
        .is_none()
    {
        h.get_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
            .click();
        h.run_steps(3);
    }
    press(h, name);
}

fn press(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, name)
        .click();
    h.run_steps(3);
}

/// Clicks a box, replaces its words and leaves it with Enter.
fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

/// Whether a vertical line of the sheet's drawing stands at `x`.
fn upright_at(h: &Harness<'static, App>, x: f64) -> bool {
    let i = h.state().shell.docs[h.state().shell.active]
        .drawing
        .clone()
        .unwrap();
    i.items.iter().any(|i| {
        matches!(i, Item::Line { a, b, .. }
            if (a.0 - x).abs() < 1e-6 && (b.0 - x).abs() < 1e-6 && (a.1 - b.1).abs() > 1.0)
    })
}

#[test]
fn with_no_table_on_the_sheet_the_button_says_so() {
    let (mut h, _) = window_sized(egui::vec2(1500.0, 900.0));
    ribbon(&mut h, "Edit Table");
    assert!(h.state().shell.status.contains("no table"));
    assert!(h.state().shell.markup.notes.edit.is_none());
}

#[test]
fn cells_rows_columns_widths_and_csv_are_changed_on_the_sheet() {
    let (mut h, dir) = window_sized(egui::vec2(1500.0, 900.0));
    add_table(&mut h);
    ribbon(&mut h, "Edit Table");
    assert!(h.state().shell.markup.notes.edit.is_some());

    // a cell and a heading
    type_into(&mut h, "Cell row 2 column 1", "M6 bolt");
    wait_table(&mut h, "the cell", |t| t["rows"][1][0] == json!("M6 bolt"));
    type_into(&mut h, "Heading of column 2", "Qty");
    wait_table(&mut h, "the heading", |t| t["columns"][1] == json!("Qty"));

    // 50 + 20 wide and 3 rows of 7: the line between the columns moves from x = 140 to 150
    type_into(&mut h, "Width of column 1", "50");
    let t = wait_table(&mut h, "the width", |t| t["widths"][0] == json!(50.0));
    assert_eq!(t["size"], json!([70.0, 21.0]));
    // (the sheet is drawn again a moment after the change)
    let t = Instant::now();
    while !upright_at(&h, 150.0) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "the column line at 150 never came"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    assert!(!upright_at(&h, 140.0));

    // a row more: 4 rows of 7, then rows of 10
    press(&mut h, "Add row");
    let t = wait_table(&mut h, "the new row", |t| {
        t["rows"].as_array().unwrap().len() == 3
    });
    assert_eq!(t["size"], json!([70.0, 28.0]));
    type_into(&mut h, "Edited row height", "10");
    let t = wait_table(&mut h, "the row height", |t| t["row_height"] == json!(10.0));
    assert_eq!(t["size"], json!([70.0, 40.0]));

    // the first data row goes; the others move up
    press(&mut h, "Remove row 1");
    let t = wait_table(&mut h, "one row less", |t| {
        t["rows"].as_array().unwrap().len() == 2
    });
    assert_eq!(t["rows"], json!([["M6 bolt", "4"], ["", ""]]));

    // a column more and the first one gone
    press(&mut h, "Add column");
    wait_table(&mut h, "three columns", |t| {
        t["columns"].as_array().unwrap().len() == 3
    });
    press(&mut h, "Remove column 1");
    let t = wait_table(&mut h, "two columns", |t| {
        t["columns"].as_array().unwrap().len() == 2
    });
    assert_eq!(t["columns"], json!(["Qty", "Column 3"]));
    assert_eq!(t["rows"], json!([["4", ""], ["", ""]]));

    // the title and the heading row: 1 title + 2 rows, no heading
    type_into(&mut h, "Edited table title", "BOLTS");
    wait_table(&mut h, "the title", |t| t["title"] == json!("BOLTS"));
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Heading row")
        .click();
    h.run_steps(3);
    let t = wait_table(&mut h, "no heading row", |t| t["heading"] == json!(false));
    assert_eq!(t["size"][1], json!(30.0));

    // a word that is no number is put back and said
    type_into(&mut h, "Width of column 2", "wide");
    let form = h.state().shell.markup.notes.edit.clone().unwrap();
    assert!(form.error.unwrap().contains("column width"));
    assert_ne!(form.now.widths[1], "wide");

    // the whole table from a file, at the same place and with the same title
    std::fs::write(dir.join("new.csv"), "Name;Qty\nNut;8\n").unwrap();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Replace from CSV")
        .click();
    h.run_steps(3);
    type_into(&mut h, "Replacement CSV file", "new.csv");
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Heading row")
        .click();
    h.run_steps(3);
    press(&mut h, "Replace the table");
    let t = wait_table(&mut h, "the file's rows", |t| {
        t["rows"] == json!([["Nut", "8"]])
    });
    assert_eq!(t["columns"], json!(["Name", "Qty"]));
    assert_eq!(t["title"], json!("BOLTS"));
    assert_eq!(t["at"], json!([100.0, 100.0]));
    assert_eq!(t["row_height"], json!(10.0));
    assert_eq!(
        call(&h, "drawing.info", json!({}))["sheets"][0]["tables"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // one undo step for the replacement
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.markup.notes.edit.is_none());
    call(&h, "session.undo", json!({}));
    assert_eq!(table(&h)["rows"], json!([["4", ""], ["", ""]]));
}

#[test]
fn a_word_still_in_its_box_is_put_on_the_sheet_when_the_window_is_closed() {
    let (mut h, _) = window_sized(egui::vec2(1500.0, 900.0));
    add_table(&mut h);
    ribbon(&mut h, "Edit Table");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Cell row 1 column 1")
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Cell row 1 column 1")
        .type_text("typed");
    h.run_steps(2);
    press(&mut h, "Close the table window");
    assert!(h.state().shell.markup.notes.edit.is_none());
    wait_table(&mut h, "the word", |t| t["rows"][0][0] == json!("typed"));
}

#[test]
fn the_window_fits_1280x720_at_150_percent() {
    let (mut h, _) = window_sized(egui::vec2(1280.0 / 1.5, 720.0 / 1.5));
    add_table(&mut h);
    // (the ribbon at this size is covered by `ribbon_fit`; the window is what is measured)
    h.state_mut().shell.run_command("Edit Table");
    h.run_steps(3);
    assert!(
        h.state().shell.markup.notes.edit.is_some(),
        "{}",
        h.state().shell.status
    );
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Replace from CSV")
        .click();
    h.run_steps(5);
    let screen = h.ctx.content_rect();
    for name in ["Close the table window", "Replace the table"] {
        let r = h
            .get_by_role_and_label(egui::accesskit::Role::Button, name)
            .rect();
        assert!(screen.contains_rect(r), "{name} at {r:?} in {screen:?}");
    }
}
