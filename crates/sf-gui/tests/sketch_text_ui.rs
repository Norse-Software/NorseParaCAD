#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Text in the sketch, through the window: the Text tool, its window (string, height, font), a
//! double click that changes a text, Undo and Redo, and the engraving of the letters into a part.
//! The clicks are real pointer events; the expected numbers are worked out here from the font's
//! own advance widths and from the shoelace formula over the loops the sketch reports.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{SketchView, Tool, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sktext-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2100.0, 900.0))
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
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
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

fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

fn view(h: &Harness<'static, App>) -> SketchView {
    h.state()
        .shell
        .sketch
        .as_ref()
        .unwrap()
        .view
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

fn screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_at(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn tool(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(2);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn feature(h: &Harness<'static, App>) -> i64 {
    h.state().shell.sketch.as_ref().unwrap().feature
}

fn info(h: &Harness<'static, App>, feature: i64) -> Value {
    call(h, "sketch.info", json!({"sketch": feature}))["result"].clone()
}

fn tool_is(h: &Harness<'static, App>) -> Tool {
    h.state().shell.sketch.as_ref().unwrap().tool
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn edit<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

fn entities_of(h: &Harness<'static, App>, kind: &str) -> Vec<Value> {
    info(h, feature(h))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == json!(kind))
        .cloned()
        .collect()
}

// --------------------------------------------------------------------------------- the Point tool

fn dialog_open(h: &Harness<'static, App>) -> bool {
    edit(h).text.open
}

fn text_entity(h: &Harness<'static, App>) -> Value {
    entities_of(h, "text").pop().expect("a text")
}

fn loops(e: &Value) -> Vec<Vec<[f64; 2]>> {
    e["loops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            l.as_array()
                .unwrap()
                .iter()
                .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
                .collect()
        })
        .collect()
}

fn shoelace(l: &[[f64; 2]]) -> f64 {
    let n = l.len();
    (0..n)
        .map(|i| l[i][0] * l[(i + 1) % n][1] - l[(i + 1) % n][0] * l[i][1])
        .sum::<f64>()
        / 2.0
}

fn inside(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
    }
    c
}

/// Loops inside an even number of others add their area, the holes take theirs away.
fn ink(ls: &[Vec<[f64; 2]>]) -> f64 {
    ls.iter()
        .enumerate()
        .map(|(i, l)| {
            let depth = ls
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && inside(l[l.len() / 3], o))
                .count();
            let a = shoelace(l).abs();
            if depth % 2 == 0 { a } else { -a }
        })
        .sum()
}

fn type_in_dialog(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(label).type_text(text);
    h.run_steps(3);
}

const LIBERATION: &[u8] = include_bytes!("../../sf-drawing/fonts/LiberationSans-Regular.ttf");

#[test]
fn the_text_tool_sets_rf_five_tall_and_a_double_click_makes_it_ten_tall() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Text");
    assert_eq!(tool_is(&h), Tool::Text);
    click_at(&mut h, [10.0, 5.0]);
    assert!(dialog_open(&h), "the click opens the window");
    type_in_dialog(&mut h, "Text string", "RF");
    type_in_dialog(&mut h, "Text height", "5");
    press(&mut h, "Text OK");
    idle(&mut h);
    assert!(!dialog_open(&h));
    let t = text_entity(&h);
    let from = [
        t["from"][0].as_f64().unwrap(),
        t["from"][1].as_f64().unwrap(),
    ];
    assert!(near(t["height"].as_f64().unwrap(), 5.0));
    let ls = loops(&t);
    assert_eq!(ls.len(), 3, "R with its hole, and F");
    // both letters stand on the baseline and reach a capital's height
    let y0 = ls.iter().flatten().map(|p| p[1]).fold(f64::MAX, f64::min);
    let y1 = ls.iter().flatten().map(|p| p[1]).fold(f64::MIN, f64::max);
    assert!(
        (y0 - from[1]).abs() < 1e-6 && (y1 - y0 - 5.0).abs() < 1e-6,
        "{y0} {y1}"
    );
    // the width is the sum of the advances of R and F, scaled so that a capital is 5 mm
    let face = ttf_parser::Face::parse(LIBERATION, 0).unwrap();
    let adv: f64 = "RF"
        .chars()
        .map(|c| {
            f64::from(
                face.glyph_hor_advance(face.glyph_index(c).unwrap())
                    .unwrap(),
            )
        })
        .sum();
    let cap = f64::from(face.capital_height().unwrap());
    assert!(near(t["width"].as_f64().unwrap(), adv * 5.0 / cap));
    let area5 = ink(&ls);
    // the selection is drawn and picked: a double click on the edge of a letter opens it again
    tool(&mut h, "Select");
    let edge = ls[2][0];
    let at = screen(&h, [edge[0], edge[1]]);
    h.hover_at(at);
    h.step();
    // a double click: two clicks within three tenths of a second (a frame is a twentieth here)
    for _ in 0..2 {
        h.drag_at(at);
        h.drop_at(at);
        h.step();
    }
    h.run_steps(3);
    assert!(dialog_open(&h), "a double click changes the text");
    assert_eq!(edit(&h).text.string, "RF");
    type_in_dialog(&mut h, "Text height", "10");
    press(&mut h, "Text OK");
    idle(&mut h);
    let big = text_entity(&h);
    assert!(near(big["height"].as_f64().unwrap(), 10.0));
    assert!(
        near(ink(&loops(&big)), 4.0 * area5),
        "twice as tall, four times the ink"
    );
    // the handle stays one text height from the start of the baseline
    let d = (big["to"][0].as_f64().unwrap() - big["from"][0].as_f64().unwrap())
        .hypot(big["to"][1].as_f64().unwrap() - big["from"][1].as_f64().unwrap());
    assert!(near(d, 10.0));
    // Undo takes the height back, Redo makes it ten again
    h.state_mut().shell.run_command("Undo");
    idle(&mut h);
    assert!(near(text_entity(&h)["height"].as_f64().unwrap(), 5.0));
    h.state_mut().shell.run_command("Redo");
    idle(&mut h);
    assert!(near(text_entity(&h)["height"].as_f64().unwrap(), 10.0));
    // the sketch draws the letters: the view holds them
    assert_eq!(
        view(&h)
            .entities
            .iter()
            .find(|e| e.text.is_some())
            .unwrap()
            .text
            .as_ref()
            .unwrap()
            .loops
            .len(),
        3
    );
}

#[test]
fn a_cancelled_or_empty_text_makes_nothing_and_the_text_is_engraved_into_a_part() {
    let mut h = window();
    // a block to engrave: 40 x 30 x 20
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    );
    h.run_steps(3);
    start(&mut h);
    tool(&mut h, "Text");
    click_at(&mut h, [10.0, 5.0]);
    // nothing typed: refused, the window stays and says why
    press(&mut h, "Text OK");
    assert!(dialog_open(&h));
    assert!(!edit(&h).text.error.is_empty());
    press(&mut h, "Text Cancel");
    assert!(!dialog_open(&h));
    assert!(entities_of(&h, "text").is_empty());
    click_at(&mut h, [12.0, 12.0]);
    type_in_dialog(&mut h, "Text string", "RF");
    type_in_dialog(&mut h, "Text height", "5");
    press(&mut h, "Text OK");
    idle(&mut h);
    let ls = loops(&text_entity(&h));
    let sk = feature(&h);
    press(&mut h, "Finish Sketch");
    h.run_steps(5);
    let before = 40.0 * 30.0 * 20.0;
    let r = call(
        &h,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": [20, 15, 20]}, "depth": 0.5, "mode": "engrave"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let m = call(&h, "part.measure", json!({}));
    let v: f64 = m["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum();
    let removed = before - v;
    assert!(
        removed > 0.0 && (removed - ink(&ls) * 0.5).abs() < 1e-6 * before,
        "{removed} {}",
        ink(&ls) * 0.5
    );
}

#[test]
fn the_text_button_changes_the_selected_text_and_noto_sans_has_no_bold() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Text");
    click_at(&mut h, [0.0, 0.0]);
    type_in_dialog(&mut h, "Text string", "Hi");
    press(&mut h, "Text OK");
    idle(&mut h);
    let plain = text_entity(&h)["width"].as_f64().unwrap();
    // select the text with the Select tool (a click on the edge of a letter), then press Text
    tool(&mut h, "Select");
    let e = text_entity(&h);
    // the top of a letter: well away from the two points that hold the text
    let p = loops(&e)
        .into_iter()
        .flatten()
        .max_by(|a, b| a[1].total_cmp(&b[1]))
        .unwrap();
    click_at(&mut h, p);
    assert!(edit(&h).selected_text().is_some());
    press(&mut h, "Text");
    assert!(dialog_open(&h) && edit(&h).text.editing.is_some());
    assert_eq!(edit(&h).text.string, "Hi");
    // bold in Liberation Sans is wider
    h.get_by_label("Text bold").click();
    h.run_steps(2);
    press(&mut h, "Text OK");
    idle(&mut h);
    assert!(text_entity(&h)["width"].as_f64().unwrap() > plain);
    assert_eq!(text_entity(&h)["bold"], json!(true));
    // Noto Sans has no bold: the window says so and the text stays
    let top = loops(&text_entity(&h))
        .into_iter()
        .flatten()
        .max_by(|a, b| a[1].total_cmp(&b[1]))
        .unwrap();
    tool(&mut h, "Select");
    click_at(&mut h, top);
    press(&mut h, "Text");
    assert!(dialog_open(&h));
    h.get_by_label("Text font").click();
    h.run_steps(2);
    h.get_by_label("Noto Sans").click();
    h.run_steps(2);
    press(&mut h, "Text OK");
    assert!(dialog_open(&h));
    assert!(edit(&h).text.error.contains("bold"));
    assert_eq!(text_entity(&h)["font"], json!("Liberation Sans"));
    h.get_by_label("Text bold").click();
    h.run_steps(2);
    press(&mut h, "Text OK");
    idle(&mut h);
    assert_eq!(text_entity(&h)["font"], json!("Noto Sans"));
    assert_eq!(text_entity(&h)["bold"], json!(false));
}
