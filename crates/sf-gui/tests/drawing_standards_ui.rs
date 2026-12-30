#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Drawing Standards window with the pointer: DIN put on the drawing, a style widened and
//! applied, the styles saved as one's own; an own title block made with a field bound to a
//! property of the model; the sheet saved as a template and a new drawing started from it; the
//! long tip under the wheel; and the window whole at 1280x720 at every interface size. What the
//! clicks did is read back from the session (`drawing.standard_list`, the painted sheet), and the
//! dash of a hidden line is checked against ISO 128-20 worked out here: at 0.35 wide a dash of
//! 12 widths is 4.2 mm and a gap of 3 widths 1.05 mm.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, accesskit::Role, epaint::Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::dwgstdui::{BUTTON, Page};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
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
    r["result"].clone()
}

/// A drawing in front with a front view of a part whose own property Finish is Anodised.
fn window(size: egui::Vec2) -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dwgstd-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
    // (the style sets and templates go into the test's folder, not the person's settings)
    shell.dwgstd.folder = Some(project.join("library"));
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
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
        "part.property_set",
        json!({"doc": d, "key": "Finish", "value": "Anodised"}),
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
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "front", "scale": 1, "at": [150, 150]}),
    );
    settle(&mut h, "the view", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.views.len() == 1))
    });
    h.run_steps(3);
    (h, project)
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    // (a control inside the window's scrolling part is brought into sight first, as a person
    // scrolls to it)
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(3);
}

fn pick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(3);
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(2);
}

/// Wait until the window has its answers.
fn quiet(h: &mut Harness<'static, App>, what: &str) {
    h.run_steps(2);
    settle(h, what, |a| {
        a.shell.dwgstd.pending == 0 && !a.shell.dwgstd.state.is_null()
    });
    h.run_steps(3);
}

fn open(h: &mut Harness<'static, App>) {
    press(h, BUTTON);
    assert!(h.state().shell.dwgstd.open);
    quiet(h, "the standards");
}

fn list(h: &Harness<'static, App>) -> Value {
    call(h, "drawing.standard_list", json!({}))
}

#[test]
fn a_standard_styles_a_title_block_and_a_template_are_made_with_the_pointer() {
    let (mut h, project) = window(egui::vec2(1400.0, 900.0));
    open(&mut h);

    // DIN, with the pointer: first angle, thick 0.5, a comma for decimals
    pick(&mut h, "Standard DIN");
    quiet(&mut h, "DIN");
    assert_eq!(h.state().shell.dwgstd.standard(), "DIN");
    assert_eq!(h.state().shell.dwgstd.row("visible").unwrap().width, "0.5");
    let l = list(&h);
    assert_eq!(l["drawing"]["angle"], json!("first"));
    assert_eq!(
        l["drawing"]["styles"]["dimension"]["decimal_separator"],
        json!(",")
    );

    // the hidden edges a step wider, applied: still dashed, 12 and 3 widths
    assert!(
        h.query_by_role_and_label(Role::Button, "Apply styles")
            .is_some()
    );
    type_in(&mut h, "Hidden edges width", "0.35");
    assert_eq!(h.state().shell.dwgstd.row("hidden").unwrap().width, "0.35");
    press(&mut h, "Apply styles");
    quiet(&mut h, "the wider hidden lines");
    assert_eq!(h.state().shell.dwgstd.error, None);
    assert_eq!(
        h.state().shell.dwgstd.row("hidden").unwrap().width,
        "0.35",
        "{}",
        h.state().shell.dwgstd.answers
    );
    let hidden = &list(&h)["drawing"]["styles"]["hidden"];
    assert_eq!(hidden["line_width"], json!(0.35));
    let dash: Vec<f64> = hidden["dash"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!((dash[0] * 0.35 - 4.2).abs() < 1e-9 && (dash[1] * 0.35 - 1.05).abs() < 1e-9);

    // saved as one's own: the file is there and the set is listed beside the standards
    type_in(&mut h, "Style set name", "Workshop");
    press(&mut h, "Save style set");
    quiet(&mut h, "the style set");
    assert!(
        project
            .join("library/drawing-styles/Workshop.npcstyle")
            .exists()
    );
    h.get_by_label("Style set Workshop");

    // the title block page: a new empty block on the sheet with a field showing Model.Finish
    pick(&mut h, &format!("Page {}", Page::TitleBlock.label()));
    type_in(&mut h, "New title block name", "Mine");
    h.get_by_role_and_label(Role::CheckBox, "Start empty")
        .click();
    h.run_steps(2);
    press(&mut h, "Make title block");
    quiet(&mut h, "the block");
    assert_eq!(list(&h)["drawing"]["sheet"]["title_block"], json!("Mine"));
    type_in(&mut h, "Field name", "finish");
    h.get_by_label("Field property").scroll_to_me();
    h.run_steps(3);
    h.get_by_label("Field property").click();
    h.run_steps(3);
    pick(&mut h, "Field property Model.Finish");
    press(&mut h, "Add field");
    quiet(&mut h, "the field");
    let block = &list(&h)["drawing"]["title_blocks"]["Mine"];
    assert_eq!(block["fields"][0]["text"], json!("Model.Finish"));
    // the sheet shows the part's own property in its corner
    let picture = call(&h, "drawing.render", json!({"width": 400}));
    assert!(picture["image"]["data_base64"].as_str().is_some());
    assert_eq!(
        list(&h)["drawing"]["values"]["Model.Finish"],
        json!("Anodised")
    );
    h.get_by_label("Field finish");

    // the templates page: the sheet saved, then a new drawing from it
    pick(&mut h, &format!("Page {}", Page::Templates.label()));
    type_in(&mut h, "Template name", "A3 mine");
    press(&mut h, "Save template");
    quiet(&mut h, "the template");
    assert!(
        project
            .join("library/drawing-templates/A3_mine.npcdwt")
            .exists()
    );
    let drawings = |a: &App| {
        a.shell
            .docs
            .iter()
            .filter(|d| d.session_kind == Some(DocKind::Drawing))
            .count()
    };
    assert_eq!(drawings(h.state()), 1);
    press(&mut h, "New drawing from A3 mine");
    quiet(&mut h, "the new drawing");
    settle(&mut h, "a second drawing", |a| drawings(a) == 2);
    let l = list(&h);
    assert_eq!(l["drawing"]["standard"], json!("DIN"));
    assert_eq!(l["drawing"]["sheet"]["title_block"], json!("A3 mine"));
    assert_eq!(l["drawing"]["style_name"], json!("Workshop"));

    // the long tip under the wheel
    let at = h
        .get_by_role_and_label(Role::Button, "Save template")
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(4);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(4);
    h.get_by_label(sf_gui::tips::tip("dwgstd:Save template").unwrap().1);

    // Escape closes the window
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.dwgstd.open);
}

/// The rectangle of the window and whether something of it is cut off (as `dialog_consistency`).
fn cut_off(h: &Harness<'static, App>, id: &str) -> Vec<String> {
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(id)))
        .or_else(|| {
            h.query_all_by_role_and_label(Role::Window, id)
                .next()
                .map(|n| n.rect())
        });
    let Some(win) = win else {
        return vec![format!("{id}: no window")];
    };
    let screen = h.ctx.content_rect();
    let mut out = Vec::new();
    if !screen.expand(0.5).contains_rect(win) {
        out.push(format!(
            "{id}: {win:?} reaches out of the screen {screen:?}"
        ));
    }
    fn frames(s: &Shape, clip: Rect, win: Rect, out: &mut Vec<Rect>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| frames(s, clip, win, out)),
            Shape::Rect(r)
                if (r.rect.min - win.min).length() < 3.0
                    && (r.rect.max - win.max).length() < 3.0 =>
            {
                out.push(clip);
            }
            _ => {}
        }
    }
    let mut clips = Vec::new();
    for c in &h.output().shapes {
        frames(&c.shape, c.clip_rect, win, &mut clips);
    }
    match clips.first() {
        None => out.push(format!("{id}: no frame painted for {win:?}")),
        Some(clip) if !clip.expand(0.5).contains_rect(win) => {
            out.push(format!("{id}: {win:?} is cut by the room {clip:?}"));
        }
        _ => {}
    }
    out
}

#[test]
fn the_window_stays_whole_at_1280_by_720_at_every_size_on_every_page() {
    let (mut h, _) = window(egui::vec2(1280.0, 720.0));
    let mut problems = Vec::new();
    for scale in [1.0, 1.25, 1.5] {
        h.state_mut().shell.ui_scale = scale;
        h.run_steps(3);
        for page in Page::ALL {
            h.state_mut().shell.dwgstd.page = page;
            h.state_mut().shell.run_command(BUTTON);
            quiet(&mut h, "the standards");
            h.run_steps(10);
            problems.extend(
                cut_off(&h, "drawing_standards")
                    .into_iter()
                    .map(|p| format!("{scale} {}: {p}", page.label())),
            );
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            h.state_mut().shell.dwgstd.open = false;
            h.run_steps(2);
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
