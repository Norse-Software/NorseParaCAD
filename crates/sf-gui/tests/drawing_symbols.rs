#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The symbols and the view options of a drawing in the window, with the pointer: surface texture,
//! welds, edge symbols, tolerance frames and datums (a click on an edge, then a window), and the
//! broken view, crop, broken-out section, shading and exploded view (windows that pick the view).
//! What is drawn is checked against numbers worked out here: the plate is 60 x 40 x 10, seen from
//! above at full size with its middle at (200, 150), so a point (x, y) of the plate is the sheet's
//! (x + 170, y + 130); the text is 3.5 high, a cell of a frame twice that.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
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
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-symbols-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1500.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    part(&h, "plate.sforge", json!({"a": 60, "b": 40, "c": 10}));
    part(&h, "bar.sforge", json!({"a": 200, "b": 10, "c": 10}));
    // a plate with a hole 10 across, 4 deep from the bottom, in the middle
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    let sk = call(&h, "sketch.new", json!({"doc": d, "plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_circle",
        json!({"doc": d, "sketch": sk, "center": [30.0, 20.0], "radius": 1.0}),
    );
    call(
        &h,
        "feature.add_hole",
        json!({"doc": d, "sketch_id": sk, "diameter": 10.0, "through": false, "depth": 4.0}),
    );
    save(&h, &d, "blind.sforge");
    part(&h, "block.sforge", json!({"a": 10, "b": 10, "c": 10}));
    // a plate with a block on it, and an exploded view that lifts the block 50
    let a = call(&h, "assembly.new", json!({}))["doc"].clone();
    call(
        &h,
        "assembly.place",
        json!({"doc": a, "path": "plate.sforge"}),
    );
    call(
        &h,
        "assembly.place",
        json!({"doc": a, "path": "block.sforge", "position": [5, 5, 10]}),
    );
    let e = call(&h, "explode.new", json!({"doc": a, "name": "Service"}))["explosion"].clone();
    call(
        &h,
        "explode.add_step",
        json!({"doc": a, "explosion": e, "components": ["block:1"],
               "direction": [0, 0, 1], "distance": 50}),
    );
    save(&h, &a, "stack.sforge");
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

fn views(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "drawing.info", json!({}))["sheets"][0]["views"]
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

/// Press an entry under the arrow of a large button.
fn menu_entry(h: &mut Harness<'static, App>, arrow: &str, entry: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, arrow)
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, entry)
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

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

/// OK in the window of a symbol tool.
fn add(h: &mut Harness<'static, App>, what: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("Add the {what}"))
        .click();
    h.run_steps(3);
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

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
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

fn has_outline(h: &Harness<'static, App>, corners: &[Pt]) -> bool {
    info(h).items.iter().any(|i| {
        let pts = match i {
            Item::Polygon { points, .. } | Item::Path { points, .. } => points,
            _ => return false,
        };
        pts.len() == corners.len()
            && (pts.iter().zip(corners).all(|(a, b)| same(*a, *b))
                || pts.iter().rev().zip(corners).all(|(a, b)| same(*a, *b)))
    })
}

fn has_text(h: &Harness<'static, App>, text: &str, at: Pt) -> bool {
    info(h)
        .items
        .iter()
        .any(|i| matches!(i, Item::Text { text: t, at: p, .. } if t == text && same(*p, at)))
}

fn leg_run(rise: f64) -> f64 {
    rise / 60.0_f64.to_radians().tan()
}

// ------------------------------------------------------------------ the tips

#[test]
fn every_new_button_shows_its_long_tip_when_the_wheel_is_pressed() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    // (key, the label a test finds it by): the three large buttons, their arrows and the entries
    let mut keys: Vec<(&str, &str)> = vec![
        ("Surface Texture", "Surface Texture"),
        ("Feature Frame", "Feature Frame"),
        ("Broken View", "Broken View"),
        ("Symbols menu", "Surface Texture menu"),
        ("Tolerance menu", "Feature Frame menu"),
        ("View options menu", "Broken View menu"),
    ];
    for (key, label) in keys.drain(..) {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .rect()
            .center();
        press_wheel(&mut h, at, key);
    }
    // the entries under the arrows: open the list, press the wheel on each, close the list
    for (arrow, list) in [
        ("Surface Texture menu", vec!["Weld Symbol", "Edge Symbol"]),
        ("Feature Frame menu", vec!["Datum Feature", "Datum Target"]),
        (
            "Broken View menu",
            vec![
                "Crop View",
                "Broken-out Section",
                "Shading",
                "Exploded View",
            ],
        ),
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, arrow)
            .click();
        h.run_steps(3);
        for entry in list {
            let at = h
                .get_by_role_and_label(egui::accesskit::Role::Button, entry)
                .rect()
                .center();
            press_wheel(&mut h, at, entry);
        }
        h.get_by_role_and_label(egui::accesskit::Role::Button, arrow)
            .click();
        h.run_steps(3);
    }
}

/// Hover a button, see the short tip with the reminder, press the wheel and see the long tip.
fn press_wheel(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    assert!(long.len() <= 330, "{key}: {}", long.len());
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(
        h.query_by_label(long).is_none(),
        "{key}: the long text waits for the wheel"
    );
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
fn the_fields_of_the_windows_have_tips_too() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    // a symbol window
    button(&mut h, "Surface Texture");
    click_sheet(&mut h, [200.0, 170.3]);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Roughness Ra (um)")
        .rect()
        .center();
    press_wheel(&mut h, at, "symbol:Roughness Ra (um)");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Lay")
        .rect()
        .center();
    press_wheel(&mut h, at, "symbol:Lay");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Other side of the edge")
        .rect()
        .center();
    press_wheel(&mut h, at, "symbol:Other side of the edge");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel the surface texture")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.markup.symbols.form.is_none());
    // a view-option window
    menu_entry(&mut h, "Broken View menu", "Crop View");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Keep")
        .rect()
        .center();
    press_wheel(&mut h, at, "field:view:crop.shape");
}

// ------------------------------------------------------------------ the symbols

#[test]
fn a_surface_texture_is_put_on_the_edge_clicked_and_drawn_from_the_window() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Surface Texture");
    assert!(h.state().shell.status.contains("click the edge"));
    // 0.3 mm past the top edge, in the middle: put on the edge, at (200, 170)
    click_sheet(&mut h, [200.0, 170.3]);
    type_into(&mut h, "Roughness Ra (um)", "1.6");
    choose(&mut h, "Lay", "Parallel (=)");
    add(&mut h, "surface texture");
    wait_notes(&mut h, 1);
    let n = annotations(&h);
    assert_eq!(n[0]["kind"], "surface_texture");
    assert_eq!(n[0]["caption"], "Machined Ra 1.6 lay =");
    assert!(
        near(n[0]["points"][0][0].as_f64().unwrap(), 0.0),
        "{}",
        n[0]
    );
    assert!(
        near(n[0]["points"][0][1].as_f64().unwrap(), 20.0),
        "{}",
        n[0]
    );
    // the triangle, standing on the edge, with its line carrying the words
    let long = 3.0 * H;
    let run = leg_run(long);
    assert!(has_line(&h, (200.0, 170.0), (200.0 - run, 170.0 + long)));
    assert!(has_line(&h, (200.0, 170.0), (200.0 + run, 170.0 + long)));
    assert!(has_line(
        &h,
        (200.0 - run, 170.0 + long),
        (200.0 + run, 170.0 + long)
    ));
    assert!(has_text(
        &h,
        "Ra 1.6",
        (200.0 + run + 0.5 * H, 170.0 + long + 0.4 * H)
    ));
    // the tool stays on: a second click makes another window; Escape closes it
    click_sheet(&mut h, [180.0, 170.2]);
    assert!(h.state().shell.markup.symbols.form.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.markup.symbols.form.is_none());
    assert_eq!(annotations(&h).len(), 1, "Escape added nothing");
}

/// The box round a drawn thing: a text by the width of its words from the font and a capital's
/// height up from its baseline, anything else by its corners.
fn drawn_box(i: &Item) -> Option<(f64, f64, f64, f64)> {
    let around = |pts: &[Pt]| {
        pts.iter().fold(None, |a: Option<(f64, f64, f64, f64)>, p| {
            Some(a.map_or((p.0, p.1, p.0, p.1), |a| {
                (a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1))
            }))
        })
    };
    match i {
        Item::Line { a, b, .. } => around(&[*a, *b]),
        Item::Path { points, .. } | Item::Polygon { points, .. } => around(points),
        Item::Text {
            text,
            at,
            height,
            align,
            ..
        } => {
            let w = tw(text) * height / H;
            let x0 = match align.as_str() {
                "centre" | "center" => at.0 - w / 2.0,
                "right" => at.0 - w,
                _ => at.0,
            };
            Some((x0, at.1, x0 + w, at.1 + height))
        }
        _ => None,
    }
}

#[test]
fn a_surface_texture_clicked_on_an_edge_under_a_dimension_number_is_put_beside_it() {
    let mut h = window();
    let view = view_of(&mut h, "plate.sforge", "top", 1.0);
    // the width of the plate, its number 10 mm over the middle of the top edge
    call(
        &h,
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-30.0, 20.0]}, {"at": [30.0, 20.0]}], "offset": [0.0, 10.0]}),
    );
    wait_notes(&mut h, 1);
    let before: Vec<String> = info(&h).items.iter().map(|i| format!("{i:?}")).collect();
    let number = info(&h)
        .items
        .iter()
        .find_map(|i| match i {
            Item::Text { text, .. } if text == "60" => drawn_box(i),
            _ => None,
        })
        .expect("the number of the dimension");
    // a click in the middle of the top edge, where the symbol and the number would meet
    button(&mut h, "Surface Texture");
    click_sheet(&mut h, [200.0, 170.2]);
    type_into(&mut h, "Roughness Ra (um)", "1.6");
    add(&mut h, "surface texture");
    wait_notes(&mut h, 2);
    let symbol = info(&h)
        .items
        .iter()
        .filter(|i| !before.contains(&format!("{i:?}")))
        .filter_map(drawn_box)
        .fold(None, |a: Option<(f64, f64, f64, f64)>, b| {
            Some(a.map_or(b, |a| {
                (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
            }))
        })
        .expect("the symbol is drawn");
    let meet =
        symbol.0 < number.2 && number.0 < symbol.2 && symbol.1 < number.3 && number.1 < symbol.3;
    assert!(!meet, "the symbol {symbol:?} is on the number {number:?}");
    // it is still on the top edge: the point has the same y and has moved along it
    let n = annotations(&h);
    let note = n.iter().find(|n| n["kind"] == "surface_texture").unwrap();
    assert!(near(note["points"][0][1].as_f64().unwrap(), 20.0), "{note}");
    assert!(note["points"][0][0].as_f64().unwrap().abs() > 1.0, "{note}");
}

#[test]
fn undo_redo_save_and_reopen_keep_the_symbol_and_the_svg_has_it() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Surface Texture");
    click_sheet(&mut h, [200.0, 170.3]);
    type_into(&mut h, "Roughness Ra (um)", "1.6");
    add(&mut h, "surface texture");
    wait_notes(&mut h, 1);
    let items = info(&h).items.clone();
    call(&h, "session.undo", json!({}));
    wait_notes(&mut h, 0);
    assert!(!has_text(
        &h,
        "Ra 1.6",
        (
            200.0 + leg_run(3.0 * H) + 0.5 * H,
            170.0 + 3.0 * H + 0.4 * H
        )
    ));
    call(&h, "session.redo", json!({}));
    wait_notes(&mut h, 1);
    assert_eq!(info(&h).items, items);
    let doc = h.state().shell.docs[h.state().shell.active]
        .id
        .clone()
        .unwrap();
    let saved = call(
        &h,
        "document.save",
        json!({"doc": doc, "path": "marked-drawing", "overwrite": true}),
    );
    call(
        &h,
        "drawing.export_svg",
        json!({"path": "marked.svg", "overwrite": true}),
    );
    let svg = std::fs::read_to_string(PROJECT.with(|p| p.borrow().join("marked.svg"))).unwrap();
    assert!(svg.contains(">Ra 1.6</text>"));
    let path = saved["path"].as_str().unwrap().to_owned();
    call(&h, "document.close", json!({"doc": doc}));
    call(&h, "document.open", json!({"path": path}));
    settle(&mut h, "the reopened drawing", |a| {
        a.shell.docs.iter().any(|d| {
            d.session_kind == Some(DocKind::Drawing)
                && d.drawing
                    .as_ref()
                    .is_some_and(|i| i.sheet().is_some_and(|s| s.notes.len() == 1))
        })
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| {
            d.session_kind == Some(DocKind::Drawing)
                && d.drawing
                    .as_ref()
                    .is_some_and(|i| i.sheet().is_some_and(|s| s.notes.len() == 1))
        })
        .unwrap();
    // (the drawing as the reopened document shows it)
    assert_eq!(
        h.state().shell.docs[at].drawing.as_ref().unwrap().items,
        items
    );
}

#[test]
fn a_weld_symbol_is_drawn_from_the_window_with_the_welds_on_both_sides() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    menu_entry(&mut h, "Surface Texture menu", "Weld Symbol");
    assert!(h.state().shell.status.contains("click the joint"));
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Arrow side weld", "Fillet");
    type_into(&mut h, "Arrow side size", "a5");
    type_into(&mut h, "Arrow side length", "100");
    choose(&mut h, "Other side weld", "V");
    tick(&mut h, "Made on site (field weld)");
    add(&mut h, "weld symbol");
    wait_notes(&mut h, 1);
    // the arrow runs from the joint (200, 170) to the start of the line, 14 across and 10 up
    let start = (214.0, 180.0);
    assert!(has_line(&h, (200.0, 170.0), start));
    // the line is as long as its rows: two text heights, the size, the symbol, the length, one more
    let arrow_row = tw("a5") + 0.5 * H + H + 0.5 * H + tw("100");
    let other_row = H;
    let rl = (2.0 * H + arrow_row.max(other_row) + H).max(8.0 * H);
    assert!(has_line(&h, start, (start.0 + rl, start.1)));
    let xs = start.0 + 2.0 * H + tw("a5") + 0.5 * H;
    assert!(
        has_outline(&h, &[(xs, 180.0), (xs, 180.0 - H), (xs + H, 180.0)]),
        "fillet below"
    );
    let xv = start.0 + 2.0 * H;
    assert!(
        has_outline(
            &h,
            &[(xv, 180.0), (xv + 0.5 * H, 180.0 + H), (xv + H, 180.0)]
        ),
        "V above"
    );
    // the flag of a field weld
    assert!(has_line(&h, start, (start.0, start.1 + 2.2 * H)));
}

#[test]
fn an_edge_symbol_and_the_rules_of_the_window_are_said_before_anything_is_made() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    menu_entry(&mut h, "Surface Texture menu", "Edge Symbol");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Edge condition", "Burr allowed (+)");
    type_into(&mut h, "Edge size (mm)", "0.3");
    add(&mut h, "edge symbol");
    wait_notes(&mut h, 1);
    let corner = (208.0, 178.0);
    assert!(has_outline(
        &h,
        &[
            (corner.0 + 2.0 * H, corner.1),
            corner,
            (corner.0, corner.1 + 2.0 * H)
        ]
    ));
    assert!(has_text(
        &h,
        "+0.3",
        (corner.0 + 2.0 * H + 0.4 * H, corner.1 - 0.35 * H)
    ));
    // a size of nothing: the command's own words in the status, and nothing added
    click_sheet(&mut h, [180.0, 170.2]);
    type_into(&mut h, "Edge size (mm)", "0");
    add(&mut h, "edge symbol");
    h.run_steps(5);
    settle(&mut h, "the answer", |a| {
        a.shell.status.contains("above zero")
    });
    assert_eq!(annotations(&h).len(), 1);
}

#[test]
fn datums_and_a_feature_frame_are_built_from_cells_as_wide_as_their_words() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    // datum A on the left edge, datum B on the bottom edge: the window offers the next free letter
    menu_entry(&mut h, "Feature Frame menu", "Datum Feature");
    click_sheet(&mut h, [170.2, 150.0]);
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Datum feature letter")
            .value()
            .as_deref(),
        Some("A")
    );
    add(&mut h, "datum feature");
    wait_notes(&mut h, 1);
    assert!(h.state().shell.sheet_tool.as_deref() == Some("Datum Feature"));
    click_sheet(&mut h, [200.0, 130.2]);
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Datum feature letter")
            .value()
            .as_deref(),
        Some("B")
    );
    add(&mut h, "datum feature");
    wait_notes(&mut h, 2);
    // the triangle of A: on the edge at (170, 150), one text height long to the box above it
    // (the default is 12 up): its box is two text heights square, centred 12 up
    assert!(has_outline(
        &h,
        &[
            (170.0 - 0.6 * H, 150.0),
            (170.0 + 0.6 * H, 150.0),
            (170.0, 150.0 + H)
        ]
    ));
    assert!(has_text(&h, "A", (170.0, 150.0 + 12.0 - 0.5 * H)));
    // the frame: position, a cylindrical zone of 0.1 at maximum material, datums A and B(M)
    button_from_menu_or_strip(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Position");
    type_into(&mut h, "Tolerance zone (mm)", "0.1");
    tick(&mut h, "Diameter zone");
    choose(&mut h, "Material condition", "Maximum material (M)");
    type_into(&mut h, "Primary datum", "A");
    type_into(&mut h, "Secondary datum", "B(M)");
    add(&mut h, "feature frame");
    wait_notes(&mut h, 3);
    // the cells: the symbol square 7, the zone's words with the sign, the circled M and a half
    // text height of room either side, the datums
    let room = 0.3 * H + 1.4 * H;
    let cell = 2.0 * H;
    let widths = [
        cell,
        (tw("\u{d8}0.1") + H + room).max(cell),
        (tw("A") + H).max(cell),
        (tw("B") + H + room).max(cell),
    ];
    let total: f64 = widths.iter().sum();
    let (x0, ym) = (210.0, 178.0);
    assert!(
        has_outline(
            &h,
            &[
                (x0, ym - cell / 2.0),
                (x0 + total, ym - cell / 2.0),
                (x0 + total, ym + cell / 2.0),
                (x0, ym + cell / 2.0)
            ]
        ),
        "the frame is {total} wide"
    );
    let mut x = x0;
    for w in &widths[..3] {
        x += w;
        assert!(has_line(&h, (x, ym - cell / 2.0), (x, ym + cell / 2.0)));
    }
    assert!(has_text(
        &h,
        "\u{d8}0.1",
        (x0 + widths[0] + 0.5 * H, ym - 0.5 * H)
    ));
    assert!(has_text(
        &h,
        "B",
        (
            x0 + widths[0] + widths[1] + widths[2] + 0.5 * H,
            ym - 0.5 * H
        )
    ));
    // the command knows it too
    let frame = annotations(&h)
        .into_iter()
        .find(|n| n["kind"] == "gdt_frame")
        .unwrap();
    assert!(
        frame["caption"]
            .as_str()
            .unwrap()
            .starts_with("Position \u{d8}0.1 (M) A B(M)"),
        "{frame}"
    );
}

fn button_from_menu_or_strip(h: &mut Harness<'static, App>, name: &str) {
    button(h, name);
}

#[test]
fn the_rules_of_a_frame_are_said_and_a_frame_can_hang_under_a_dimension() {
    let mut h = window();
    let view = view_of(&mut h, "plate.sforge", "top", 1.0);
    // a flatness frame with a datum is refused with the command's words
    button(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Flatness");
    type_into(&mut h, "Tolerance zone (mm)", "0.05");
    type_into(&mut h, "Primary datum", "A");
    add(&mut h, "feature frame");
    settle(&mut h, "the refusal", |a| {
        a.shell.status.contains("form tolerance")
    });
    assert!(annotations(&h).is_empty());
    // fix it: no datum, attached to a dimension made first
    let dim = call(
        &h,
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear",
               "points": [{"at": [-30.0, -20.0]}, {"at": [30.0, -20.0]}], "offset": [0.0, -10.0]}),
    )["annotation"]
        .as_i64()
        .unwrap();
    wait_notes(&mut h, 1);
    // the refused window is still open with the old values (it stays until the frame is made):
    // Escape closes it, a second Escape ends the tool, and then start again
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    button(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Flatness");
    type_into(&mut h, "Tolerance zone (mm)", "0.05");
    choose(&mut h, "Attach to", "Under the linear 60");
    add(&mut h, "feature frame");
    wait_notes(&mut h, 2);
    let width = (tw("0.05") + H).max(2.0 * H) + 2.0 * H;
    let cell = 2.0 * H;
    let left = 200.0 - width / 2.0;
    let mid = 120.0 - 1.0 - cell / 2.0 - 0.5 * H;
    assert!(has_outline(
        &h,
        &[
            (left, mid - cell / 2.0),
            (left + width, mid - cell / 2.0),
            (left + width, mid + cell / 2.0),
            (left, mid + cell / 2.0)
        ]
    ));
    let _ = dim;
}

#[test]
fn a_refused_feature_frame_stays_open_and_says_why_inside_the_window_until_it_is_fixed() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Straightness");
    type_into(&mut h, "Tolerance zone (mm)", "0.05");
    type_into(&mut h, "Primary datum", "A");
    add(&mut h, "feature frame");
    // the session's words are written inside the window, which is still there
    settle(&mut h, "the refusal", |a| {
        a.shell.status.contains("form tolerance")
    });
    h.run_steps(3);
    let combo = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Tolerance symbol")
        .rect();
    let words: Vec<_> = h
        .query_all_by_label_contains("Straightness is a form tolerance: it has no datum")
        .map(|n| n.rect())
        .collect();
    // (once in the status bar at the bottom, once in the window between its fields and OK)
    let ok_top = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Add the feature frame")
        .rect()
        .top();
    assert!(
        words
            .iter()
            .any(|r| r.top() > combo.top() && r.bottom() <= ok_top + 1.0),
        "the refusal is written in the window: {words:?} between {combo:?} and OK at {ok_top}"
    );
    assert!(annotations(&h).is_empty());
    // what was typed is still there; take the datum out and OK again
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Primary datum")
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run_steps(3);
    add(&mut h, "feature frame");
    wait_notes(&mut h, 1);
    h.run_steps(3);
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::ComboBox, "Tolerance symbol")
            .is_none(),
        "the window closes when the frame is made"
    );
    assert!(
        h.query_by_label_contains("form tolerance").is_none(),
        "the refusal is gone with it"
    );
    let n = &annotations(&h)[0];
    assert_eq!(n["kind"], "gdt_frame");
}

#[test]
fn a_datum_target_is_a_divided_circle_on_a_leader() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    menu_entry(&mut h, "Feature Frame menu", "Datum Target");
    click_sheet(&mut h, [200.0, 170.2]);
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Target number")
            .value()
            .as_deref(),
        Some("1")
    );
    type_into(&mut h, "Target area", "\u{d8}10");
    add(&mut h, "datum target");
    wait_notes(&mut h, 1);
    // the circle 10 across and 10 up from the target point (200, 170)
    let r = 1.3 * H;
    let c = (210.0, 180.0);
    assert!(info(&h).items.iter().any(
        |i| matches!(i, Item::Ellipse { centre, rx, .. } if same(*centre, c) && near(*rx, r))
    ));
    assert!(has_text(&h, "A1", (c.0, c.1 - 0.9 * H)));
}

// ------------------------------------------------------------------ the view options

#[test]
fn a_broken_view_is_made_from_the_window_and_the_dimension_across_it_keeps_the_true_length() {
    let mut h = window();
    view_of(&mut h, "bar.sforge", "top", 0.5);
    button(&mut h, "Broken View");
    // the view in front is picked already; a cut the wrong way round is refused in the window
    type_into(&mut h, "Cut out from (mm from the middle)", "10");
    type_into(&mut h, "Cut out to (mm from the middle)", "-10");
    settled_preview(&mut h);
    h.get_by_label_contains("must be less than");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    type_into(&mut h, "Cut out from (mm from the middle)", "-15");
    type_into(&mut h, "Cut out to (mm from the middle)", "15");
    type_into(&mut h, "Room left between the edges (blank: 3 mm)", "4");
    settled_preview(&mut h);
    // the preview is shorter by what is cut out less the gap: 100 - (30 - 4)
    let p = h.state().shell.docs[h.state().shell.active]
        .drawing_preview
        .clone()
        .expect("a preview");
    assert!(near(p.sheet().unwrap().views[0].size.unwrap()[0], 74.0));
    assert!(
        near(sheet_of(&h).views[0].size.unwrap()[0], 100.0),
        "not yet"
    );
    ok(&mut h);
    settle(&mut h, "the break", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| near(i.sheet().unwrap().views[0].size.unwrap()[0], 74.0))
    });
    // the pieces and the zigzag are on the sheet
    assert!(has_line(&h, (163.0, 152.5), (198.0, 152.5)) || info(&h).items.iter().any(|i| matches!(i, Item::Path { points, .. } if points.len() == 2 && same(points[0], (163.0, 152.5)) && same(points[1], (198.0, 152.5)))));
    // a dimension from end to end reads 200, not the 148 that is drawn
    call(
        &h,
        "drawing.add_dimension",
        json!({"view": views(&h)[0]["id"], "kind": "linear",
               "points": [{"at": [-37.0, 2.5]}, {"at": [37.0, 2.5]}]}),
    );
    wait_notes(&mut h, 1);
    assert_eq!(annotations(&h)[0]["caption"], "200");
    assert!(
        info(&h)
            .items
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text == "200"))
    );
    // taken off again from the same window
    button(&mut h, "Broken View");
    tick(&mut h, "Take the break off instead");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the whole view", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| near(i.sheet().unwrap().views[0].size.unwrap()[0], 100.0))
    });
}

#[test]
fn a_view_is_cropped_from_the_window_to_a_rectangle() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    menu_entry(&mut h, "Broken View menu", "Crop View");
    choose(&mut h, "Keep", "A rectangle");
    // the top left corner of the plate: x -35 to -10, y 10 to 25
    for (k, v) in ["-35", "10", "-10", "25"].iter().enumerate() {
        type_into(
            &mut h,
            &format!("Rectangle x0, y0, x1, y1 (mm from the middle) {}", k + 1),
            v,
        );
    }
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the crop", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| near(i.sheet().unwrap().views[0].size.unwrap()[0], 20.0))
    });
    let size = sheet_of(&h).views[0].size.unwrap();
    assert!(near(size[1], 10.0), "{size:?}");
    assert!(info(&h).items.iter().any(|i| matches!(i, Item::Path { points, .. } if points.len() == 2 && same(points[0], (170.0, 160.0)) && same(points[1], (170.0, 170.0)))));
    // a crop with nothing in it is refused in the window
    menu_entry(&mut h, "Broken View menu", "Crop View");
    choose(&mut h, "Keep", "A circle");
    type_into(
        &mut h,
        "Middle of the circle x, y (mm from the middle) 1",
        "0",
    );
    type_into(
        &mut h,
        "Middle of the circle x, y (mm from the middle) 2",
        "0",
    );
    type_into(&mut h, "Radius of the circle", "3");
    settled_preview(&mut h);
    h.get_by_label_contains("nothing inside the crop shape");
}

#[test]
fn a_broken_out_section_is_cut_from_the_window_and_covers_the_lines_under_it() {
    let mut h = window();
    let view = view_of(&mut h, "blind.sforge", "top", 1.0);
    call(
        &h,
        "drawing.set_view",
        json!({"view": view, "display": "hidden"}),
    );
    h.run_steps(5);
    let dashed = |h: &Harness<'static, App>| {
        info(h)
            .items
            .iter()
            .filter(|i| matches!(i, Item::Path { points, pen, .. } if !pen.dash.is_empty() && points.iter().all(|p| (p.0 - 200.0).hypot(p.1 - 150.0) < 6.0)))
            .count()
    };
    settle(&mut h, "the dashed hole", |a| {
        a.shell.docs[a.shell.active].drawing.as_ref().is_some_and(|i| {
            i.items.iter().any(|it| matches!(it, Item::Path { points, pen, .. } if !pen.dash.is_empty() && points.iter().all(|p| (p.0 - 200.0).hypot(p.1 - 150.0) < 6.0)))
        })
    });
    assert!(dashed(&h) > 0);
    menu_entry(&mut h, "Broken View menu", "Broken-out Section");
    for (k, v) in ["-10", "-10", "10", "10"].iter().enumerate() {
        type_into(
            &mut h,
            &format!("Rectangle x0, y0, x1, y1 (mm from the middle) {}", k + 1),
            v,
        );
    }
    type_into(
        &mut h,
        "Cut this deep (mm from the front, blank: half way)",
        "8",
    );
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 2);
    settle(&mut h, "the section", |a| {
        a.shell.docs[a.shell.active].drawing.as_ref().is_some_and(|i| {
            !i.items.iter().any(|it| matches!(it, Item::Path { points, pen, .. } if !pen.dash.is_empty() && points.iter().all(|p| (p.0 - 200.0).hypot(p.1 - 150.0) < 6.0)))
        })
    });
    assert_eq!(dashed(&h), 0, "the parent's hole is under the section");
    // the hole as it is cut: a ring of radius 5 drawn solid
    assert!(info(&h).items.iter().any(|i| matches!(i, Item::Path { points, pen, .. } if pen.dash.is_empty() && points.len() > 8 && points.iter().all(|p| (((p.0 - 200.0).hypot(p.1 - 150.0)) - 5.0).abs() < 0.05))));
    assert_eq!(views(&h)[1]["kind"], "broken_out");
}

#[test]
fn a_view_is_shaded_and_turned_to_an_isometric_one_from_the_window() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    menu_entry(&mut h, "Broken View menu", "Shading");
    choose(&mut h, "Look from", "A corner (isometric)");
    settled_preview(&mut h);
    ok(&mut h);
    let grey = |i: &Item| matches!(i, Item::Polygon { brush: Some(c), .. } if c.len() == 7 && c[1..3] == c[3..5] && c[3..5] == c[5..7]);
    settle(&mut h, "the shading", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.items.iter().filter(|it| grey(it)).count() == 6)
    });
    assert_eq!(views(&h)[0]["orientation"], "iso");
    // three faces of a box, two triangles each, in the greys the slope gives them: each of the
    // three greys is there twice
    let mut colours: Vec<String> = info(&h)
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Polygon { brush: Some(c), .. } if grey(i) => Some(c.clone()),
            _ => None,
        })
        .collect();
    colours.sort();
    colours.dedup();
    assert_eq!(colours.len(), 3, "{colours:?}");
    // and shaded off again
    menu_entry(&mut h, "Broken View menu", "Shading");
    tick(&mut h, "Paint the faces in greys");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "no shading", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| !i.items.iter().any(grey))
    });
}

#[test]
fn an_exploded_view_is_put_on_the_sheet_from_the_window_with_balloons_on_the_pulled_apart_parts() {
    let mut h = window();
    menu_entry(&mut h, "Broken View menu", "Exploded View");
    type_into(&mut h, "Assembly", "stack.sforge");
    type_into(&mut h, "Exploded view (its name)", "Nope");
    settled_preview(&mut h);
    h.get_by_label_contains("no exploded view called");
    type_into(&mut h, "Exploded view (its name)", "Service");
    choose(&mut h, "Seen from", "The front");
    type_into(&mut h, "Scale (blank: fits the sheet)", "1");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 1);
    wait_notes(&mut h, 2);
    // the plate (10 thick) and the block lifted 50 (60 to 70): 70 tall, 60 wide
    let size = sheet_of(&h).views[0].size.unwrap();
    assert!(near(size[1], 70.0) && near(size[0], 60.0), "{size:?}");
    // a balloon on the lifted block: the arrow on one of its corners, from the view's middle
    // (30, 35) of the model's x and z
    let notes = annotations(&h);
    let tips: Vec<Pt> = notes
        .iter()
        .filter(|n| n["kind"] == "balloon")
        .map(|n| {
            (
                n["points"][0][0].as_f64().unwrap(),
                n["points"][0][1].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(tips.len(), 2, "{notes:?}");
    let block: Vec<Pt> = [(5.0, 60.0), (15.0, 60.0), (5.0, 70.0), (15.0, 70.0)]
        .iter()
        .map(|(x, z)| (x - 30.0, z - 35.0))
        .collect();
    assert!(
        tips.iter().any(|t| block.iter().any(|c| same(*t, *c))),
        "{tips:?}"
    );
    // the parts list is on the sheet
    assert!(
        !call(&h, "drawing.info", json!({}))["sheets"][0]["parts_lists"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

// ------------------------------------------------------------------ wave 2C

#[test]
fn the_all_other_surfaces_form_is_made_from_the_window_and_stands_where_it_was_clicked() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Surface Texture");
    // inside the plate, away from every edge: the sheet's (200, 140)
    click_sheet(&mut h, [200.0, 140.0]);
    type_into(&mut h, "Roughness Ra (um)", "3.2");
    tick(&mut h, "All other surfaces");
    add(&mut h, "surface texture");
    wait_notes(&mut h, 1);
    let n = annotations(&h);
    assert_eq!(n[0]["caption"], "All other surfaces Ra 3.2", "{}", n[0]);
    let long = 3.0 * H;
    let run = leg_run(long);
    // the symbol, then the brackets and the basic symbol after its line
    assert!(has_line(&h, (200.0, 140.0), (200.0 + run, 140.0 + long)));
    let bar = (tw("Ra 3.2") + H).max(2.5 * H);
    let left = 200.0 + run + bar + H;
    let short_run = leg_run(1.5 * H);
    let apex = left + 0.6 * H + short_run;
    assert!(has_line(
        &h,
        (apex, 140.0),
        (apex - short_run, 140.0 + 1.5 * H)
    ));
    assert!(has_line(&h, (apex, 140.0), (apex + run, 140.0 + long)));
    let (bottom, top) = (140.0 - 0.2 * H, 140.0 + long + 0.2 * H);
    assert!(has_outline(
        &h,
        &[
            (left + 0.3 * H, top),
            (left, 0.5 * (bottom + top)),
            (left + 0.3 * H, bottom)
        ]
    ));
    // a second one is refused in the window, with the command's words
    click_sheet(&mut h, [180.0, 140.0]);
    tick(&mut h, "All other surfaces");
    add(&mut h, "surface texture");
    h.run_steps(10);
    assert!(h.query_all_by_label_contains("already has an").count() > 0);
    assert_eq!(annotations(&h).len(), 1);
}

#[test]
fn a_weld_finish_is_chosen_in_the_window_and_drawn_outside_the_weld() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    menu_entry(&mut h, "Surface Texture menu", "Weld Symbol");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Arrow side weld", "Fillet");
    type_into(&mut h, "Arrow side size", "a5");
    choose(&mut h, "Arrow side contour", "Convex");
    choose(&mut h, "Arrow side finish", "Grinding (G)");
    add(&mut h, "weld symbol");
    wait_notes(&mut h, 1);
    let n = annotations(&h);
    assert!(
        n[0]["caption"]
            .as_str()
            .unwrap()
            .contains("convex finish (G)"),
        "{}",
        n[0]
    );
    let xs = 214.0 + 2.0 * H + tw("a5") + 0.5 * H;
    let y = 180.0 - 1.3 * H;
    let sag = 0.25 * H;
    // the arc: 13 points from end to end of the glyph, its middle a quarter text height outside
    let arc = info(&h)
        .items
        .iter()
        .find_map(|i| match i {
            Item::Path { points, .. } if points.len() == 13 => Some(points.clone()),
            _ => None,
        })
        .expect("the contour arc");
    assert!(same(arc[0], (xs, y)) && same(arc[12], (xs + H, y)));
    assert!(same(arc[6], (xs + 0.5 * H, y - sag)), "{:?}", arc[6]);
    assert!(has_text(&h, "G", (xs + 0.5 * H, y - sag - 0.2 * H - H)));
}

#[test]
fn the_zone_modifiers_and_the_projected_height_are_written_in_the_frame_window() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Position");
    type_into(&mut h, "Tolerance zone (mm)", "0.1");
    tick(&mut h, "Diameter zone");
    choose(&mut h, "Material condition", "Maximum material (M)");
    choose(&mut h, "Other zone modifiers", "Projected zone (P)");
    type_into(&mut h, "Projected zone height (mm)", "12");
    type_into(&mut h, "Primary datum", "A");
    add(&mut h, "feature frame");
    wait_notes(&mut h, 1);
    let n = annotations(&h);
    assert_eq!(
        n[0]["caption"], "Position \u{d8}0.1 (M) (P) 12 A",
        "{}",
        n[0]
    );
    let room = 0.3 * H + 1.4 * H;
    let zone = tw("\u{d8}0.1");
    let first = 210.0 + 2.0 * H + 0.5 * H + zone + 0.3 * H + 0.7 * H;
    assert!(has_text(&h, "M", (first, 178.0 - 0.32 * H)));
    assert!(has_text(&h, "P", (first + room, 178.0 - 0.32 * H)));
    assert!(has_text(
        &h,
        "12",
        (
            210.0 + 2.0 * H + 0.5 * H + zone + 0.3 * H + 2.0 * room,
            178.0 - 0.5 * H
        )
    ));
    // P on a flatness frame is refused in the window with the command's words
    click_sheet(&mut h, [180.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Flatness");
    type_into(&mut h, "Tolerance zone (mm)", "0.05");
    choose(&mut h, "Other zone modifiers", "Projected zone (P)");
    add(&mut h, "feature frame");
    h.run_steps(10);
    assert!(
        h.query_all_by_label_contains("no projected tolerance zone")
            .count()
            > 0
    );
    assert_eq!(annotations(&h).len(), 1);
}

#[test]
fn the_new_fields_of_wave_2c_show_their_long_tips_for_a_real_middle_press() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Surface Texture");
    click_sheet(&mut h, [200.0, 170.3]);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, "All other surfaces")
        .rect()
        .center();
    press_wheel(&mut h, at, "symbol:All other surfaces");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    menu_entry(&mut h, "Surface Texture menu", "Weld Symbol");
    click_sheet(&mut h, [200.0, 170.2]);
    for (role, label, key) in [
        (
            egui::accesskit::Role::ComboBox,
            "Arrow side contour",
            "symbol:Arrow side contour",
        ),
        (
            egui::accesskit::Role::ComboBox,
            "Arrow side finish",
            "symbol:Arrow side finish",
        ),
        (
            egui::accesskit::Role::ComboBox,
            "Other side contour",
            "symbol:Other side contour",
        ),
        (
            egui::accesskit::Role::ComboBox,
            "Other side finish",
            "symbol:Other side finish",
        ),
    ] {
        let at = h.get_by_role_and_label(role, label).rect().center();
        press_wheel(&mut h, at, key);
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    button(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Other zone modifiers")
        .rect()
        .center();
    press_wheel(&mut h, at, "symbol:Other zone modifiers");
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Projected zone height (mm)",
        )
        .rect()
        .center();
    press_wheel(&mut h, at, "symbol:Projected zone height (mm)");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    // the tolerance panel of the Dimension tool
    button(&mut h, "Dimension");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "New tolerance kind")
        .rect()
        .center();
    press_wheel(&mut h, at, "drawing:Tolerance kind");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "New fit")
        .rect()
        .center();
    press_wheel(&mut h, at, "drawing:Fit");
}

// ------------------------------------------------------------------ wave 3C

#[test]
fn a_zone_form_and_a_lower_row_are_chosen_in_the_frame_window_and_drawn() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Profile of a surface");
    type_into(&mut h, "Tolerance zone (mm)", "0.2");
    choose(&mut h, "Zone form", "Unequally disposed zone (UZ)");
    type_into(&mut h, "Zone offset for UZ (mm, signed)", "0.05");
    type_into(&mut h, "Primary datum", "A");
    type_into(&mut h, "Lower row zone (mm)", "0.1");
    type_into(&mut h, "Lower row datums", "A");
    add(&mut h, "feature frame");
    wait_notes(&mut h, 1);
    let n = annotations(&h);
    assert_eq!(
        n[0]["caption"], "Profile of a surface 0.2 A UZ +0.05 | 0.1 A",
        "{}",
        n[0]
    );
    let s = 2.0 * H;
    // the form after the figure, half a height clear of it; the lower row one cell down
    assert!(has_text(
        &h,
        "UZ +0.05",
        (
            210.0 + s + 0.5 * H + tw("0.2") + 0.3 * H + 0.5 * H,
            178.0 - 0.5 * H
        )
    ));
    assert!(has_text(
        &h,
        "0.1",
        (210.0 + s + 0.5 * H, 178.0 - s - 0.5 * H)
    ));
    // a lower zone that is not finer is refused in the window with the command's words
    click_sheet(&mut h, [180.0, 170.2]);
    choose(&mut h, "Tolerance symbol", "Position");
    type_into(&mut h, "Tolerance zone (mm)", "0.1");
    type_into(&mut h, "Primary datum", "B(MP)");
    type_into(&mut h, "Lower row zone (mm)", "0.3");
    add(&mut h, "feature frame");
    h.run_steps(10);
    assert!(h.query_all_by_label_contains("finer zone").count() > 0);
    assert_eq!(annotations(&h).len(), 1);
    // with a finer lower row it is made, and the datum's circled letters are in the caption
    type_into(&mut h, "Lower row zone (mm)", "0.05");
    add(&mut h, "feature frame");
    wait_notes(&mut h, 2);
    assert_eq!(annotations(&h)[1]["caption"], "Position 0.1 B(MP) | 0.05");
}

#[test]
fn the_all_other_surfaces_ra_is_put_into_the_title_block_from_the_window() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    let label = |h: &Harness<'static, App>| {
        info(h)
            .items
            .iter()
            .any(|i| matches!(i, Item::Text { text, .. } if text == "OTHER SURFACES"))
    };
    assert!(!label(&h));
    button(&mut h, "Surface Texture");
    click_sheet(&mut h, [200.0, 140.0]);
    type_into(&mut h, "Roughness Ra (um)", "3.2");
    tick(&mut h, "All other surfaces");
    tick(&mut h, "Show it in the title block");
    add(&mut h, "surface texture");
    wait_notes(&mut h, 1);
    settle(&mut h, "the title block label", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| {
                i.items
                    .iter()
                    .any(|i| matches!(i, Item::Text { text, .. } if text == "OTHER SURFACES"))
            })
    });
    // its value stands beside the label, at the height of the title block's values
    let at = info(&h)
        .items
        .iter()
        .find_map(|i| match i {
            Item::Text { text, at, .. } if text == "OTHER SURFACES" => Some(*at),
            _ => None,
        })
        .unwrap();
    let x = at.0 + tw("OTHER SURFACES") * 2.5 / H + 2.0;
    assert!(has_text(&h, "Ra 3.2", (x, at.1)));
}

#[test]
fn the_exploded_view_window_draws_the_trails_unless_they_are_unticked() {
    let mut h = window();
    menu_entry(&mut h, "Broken View menu", "Exploded View");
    type_into(&mut h, "Assembly", "stack.sforge");
    type_into(&mut h, "Exploded view (its name)", "Service");
    choose(&mut h, "Seen from", "The front");
    type_into(&mut h, "Scale (blank: fits the sheet)", "1");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 1);
    // the block's centre goes 50 straight up: one dashed vertical line 50 long and a "1" past it
    let trails = |h: &Harness<'static, App>| -> Vec<(Pt, Pt)> {
        info(h)
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Line { a, b, pen } if !pen.dash.is_empty() && near(a.0, b.0) => {
                    Some((*a, *b))
                }
                _ => None,
            })
            .collect()
    };
    settle(&mut h, "the trail", |a| {
        a.shell.docs[a.shell.active].drawing.as_ref().is_some_and(|i| {
            i.items.iter().any(
                |it| matches!(it, Item::Line { a, b, pen } if !pen.dash.is_empty() && near((a.1 - b.1).abs(), 50.0)),
            )
        })
    });
    let t = trails(&h);
    assert_eq!(t.len(), 1, "{t:?}");
    let end = if t[0].0.1 > t[0].1.1 { t[0].0 } else { t[0].1 };
    assert!(has_text(&h, "1", (end.0, end.1 + 3.0 - 0.35 * 3.5)));
}

#[test]
fn unticking_the_trails_in_the_exploded_view_window_leaves_the_sheet_without_dashes() {
    let mut h = window();
    menu_entry(&mut h, "Broken View menu", "Exploded View");
    type_into(&mut h, "Assembly", "stack.sforge");
    type_into(&mut h, "Exploded view (its name)", "Service");
    choose(&mut h, "Seen from", "The front");
    type_into(&mut h, "Scale (blank: fits the sheet)", "1");
    tick(&mut h, "Dashed trails with the step numbers");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 1);
    h.run_steps(10);
    let dashes = info(&h)
        .items
        .iter()
        .filter(|i| matches!(i, Item::Line { pen, .. } if !pen.dash.is_empty()))
        .count();
    assert_eq!(dashes, 0);
    // (the view itself is there: 70 tall)
    let size = sheet_of(&h).views[0].size.unwrap();
    assert!(near(size[1], 70.0), "{size:?}");
}

#[test]
fn the_new_fields_of_wave_3c_show_their_long_tips_for_a_real_middle_press() {
    let mut h = window();
    view_of(&mut h, "plate.sforge", "top", 1.0);
    button(&mut h, "Surface Texture");
    click_sheet(&mut h, [200.0, 170.3]);
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::CheckBox,
            "Show it in the title block",
        )
        .rect()
        .center();
    press_wheel(&mut h, at, "symbol:Show it in the title block");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    button(&mut h, "Feature Frame");
    click_sheet(&mut h, [200.0, 170.2]);
    for (role, label) in [
        (egui::accesskit::Role::ComboBox, "Zone form"),
        (
            egui::accesskit::Role::TextInput,
            "Zone offset for UZ (mm, signed)",
        ),
        (egui::accesskit::Role::TextInput, "Lower row zone (mm)"),
        (egui::accesskit::Role::CheckBox, "Lower row diameter zone"),
        (egui::accesskit::Role::TextInput, "Lower row datums"),
        (egui::accesskit::Role::TextInput, "Primary datum"),
    ] {
        let at = h.get_by_role_and_label(role, label).rect().center();
        press_wheel(&mut h, at, &format!("symbol:{label}"));
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    menu_entry(&mut h, "Broken View menu", "Exploded View");
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::CheckBox,
            "Dashed trails with the step numbers",
        )
        .rect()
        .center();
    press_wheel(&mut h, at, "field:view:exploded.trails");
}
