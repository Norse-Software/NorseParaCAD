#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Standard views are orthographic, dialogs and floating windows open inside the 3D view and not
//! over the ribbon or the panels, modal dialogs do not stack, Esc closes the one on top, the trail
//! of an exploded view stays in its own document and closing the Section window ends the cut.

use eframe::egui;
use egui_kittest::Harness;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Section;

type Opener = Box<dyn Fn(&mut Shell)>;

fn part(title: &str) -> Doc {
    let mut d = Doc::new(title, Kind::Part, vec![], vec![]);
    d.session = true;
    d.id = Some(title.to_owned());
    d.bounds = Some(([0.0, 0.0, 0.0], [40.0, 30.0, 20.0]));
    d
}

fn window(docs: Vec<Doc>, width: f32) -> Harness<'static, App> {
    window_with(docs, width, true)
}

fn window_with(docs: Vec<Doc>, width: f32, live: bool) -> Harness<'static, App> {
    let mut shell = Shell::new(docs);
    if live {
        shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn one(width: f32) -> Harness<'static, App> {
    window(vec![part("Part1.sforge")], width)
}

fn screen_dir(h: &Harness<'static, App>, a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let cam = h.state().shell.docs[0].camera;
    let pa = cam.project(a, 800.0, 600.0).unwrap();
    let pb = cam.project(b, 800.0, 600.0).unwrap();
    (pb.0 - pa.0, pb.1 - pa.1)
}

#[test]
fn standard_views_are_orthographic_and_parallel_edges_stay_parallel() {
    for name in ["Front", "Top", "Right", "Iso"] {
        let mut h = one(1400.0);
        assert!(
            h.state().shell.docs[0].camera.perspective,
            "starts in perspective"
        );
        h.state_mut().shell.run_command(name);
        h.run_steps(2);
        assert!(
            !h.state().shell.docs[0].camera.perspective,
            "{name} is orthographic"
        );
        // two edges along Y, one near the middle of the model and one at the far corner
        let e1 = screen_dir(&h, [0.0, 0.0, 0.0], [0.0, 30.0, 0.0]);
        let e2 = screen_dir(&h, [40.0, 0.0, 20.0], [40.0, 30.0, 20.0]);
        let cross = e1.0 * e2.1 - e1.1 * e2.0;
        assert!(
            cross.abs() < 1e-6,
            "{name}: parallel edges stay parallel ({e1:?} {e2:?})"
        );
        assert!(
            (e1.0 - e2.0).abs() < 1e-6 && (e1.1 - e2.1).abs() < 1e-6,
            "{name}: same length"
        );
    }
}

/// The rectangles of the windows that stand open now, apart from `before`.
fn windows(
    h: &Harness<'static, App>,
    before: &[egui::LayerId],
) -> Vec<(egui::LayerId, egui::Rect)> {
    let sw = h.ctx.content_rect().width();
    h.ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| l.order == egui::Order::Middle && !before.contains(l))
            .filter_map(|l| m.area_rect(l.id).map(|r| (l, r)))
            // (a file dialog puts a screen-sized layer behind itself to block the rest)
            .filter(|(_, r)| r.width() < 0.99 * sw)
            .collect()
    })
}

fn layers(h: &Harness<'static, App>) -> Vec<egui::LayerId> {
    h.ctx
        .memory(|m| m.areas().visible_layer_ids().into_iter().collect())
}

fn inside_view(h: &Harness<'static, App>, what: &str, before: &[egui::LayerId], file: bool) {
    // a file dialog may be wider than a narrow view: it then stays below the ribbon
    let view = if file || what.starts_with("Settings") {
        h.state().shell.central
    } else {
        h.state().shell.viewport_rects[&0]
    };
    let ws = windows(h, before);
    assert!(!ws.is_empty(), "{what}: a window opened");
    for (_, r) in ws {
        let r = r.expand(-0.5);
        assert!(
            view.expand(1.0).contains_rect(r),
            "{what}: window {r:?} is inside the view {view:?}"
        );
    }
}

#[test]
fn dialogs_and_floating_windows_open_inside_the_view_at_both_widths() {
    for width in [1000.0, 1400.0] {
        let opens: Vec<(&str, Opener)> = vec![
            ("Section", Box::new(|s| s.run_command("Section"))),
            ("BOM", Box::new(|s| s.bom = Some(vec![]))),
            ("Interference", Box::new(|s| s.overlaps = Some((0, vec![])))),
            ("Settings", Box::new(|s| s.settings_open = true)),
            ("Material", Box::new(|s| s.material_open = true)),
            ("New", Box::new(|s| s.new_open = true)),
            ("Open", Box::new(|s| s.ask_file(Purpose::Open))),
            ("Save as", Box::new(|s| s.ask_file(Purpose::SaveAs))),
            ("Hole", Box::new(|s| s.run_command("Hole"))),
            ("Shell", Box::new(|s| s.run_command("Shell"))),
            ("Fillet", Box::new(|s| s.run_command("Fillet"))),
        ];
        for (what, open) in opens {
            let mut h = one(width);
            let before = layers(&h);
            open(&mut h.state_mut().shell);
            h.run_steps(5);
            inside_view(
                &h,
                &format!("{what} at {width}"),
                &before,
                what.contains("Open") || what.contains("Save"),
            );
        }
    }
}

#[test]
fn a_file_dialog_is_about_60_percent_of_the_window_and_at_least_520_by_380() {
    let mut h = one(1400.0);
    let before = layers(&h);
    h.state_mut().shell.ask_file(Purpose::Open);
    h.run_steps(5);
    let r = windows(&h, &before)[0].1;
    assert!(
        r.width() >= 520.0 - 1.0 && r.height() >= 380.0 - 1.0,
        "{r:?}"
    );
    assert!(r.width() <= 1400.0 * 0.6 + 2.0, "{r:?}");
    let sz = sf_gui::dialogplace::file_dialog_size(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(400.0, 300.0),
    ));
    assert!(
        sz.x <= 400.0 && sz.y <= 300.0,
        "clamped to a small window: {sz:?}"
    );
}

#[test]
fn a_new_modal_dialog_closes_the_others_and_esc_closes_the_top_one() {
    let mut h = one(1400.0);
    h.state_mut().shell.new_open = true;
    h.run_steps(3);
    h.state_mut().shell.material_open = true;
    h.run_steps(3);
    assert!(!h.state().shell.new_open && h.state().shell.material_open);
    h.state_mut().shell.ask_file(Purpose::Open);
    h.run_steps(3);
    assert!(h.state().shell.picking.is_some() && !h.state().shell.material_open);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(
        h.state().shell.picking.is_none(),
        "Esc closed the file dialog"
    );
    h.state_mut().shell.new_open = true;
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.new_open, "Esc closed New");
}

#[test]
fn hotkeys_that_start_other_dialogs_are_ignored_while_a_file_dialog_is_open() {
    let mut h = one(1400.0);
    h.state_mut().shell.ask_file(Purpose::Open);
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run_steps(3);
    assert!(!h.state().shell.new_open, "ctrl+N did nothing");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::O);
    h.run_steps(3);
    assert!(h.state().shell.picking.is_some());
    h.state_mut().shell.picking = None;
    h.run_steps(3);
    // the same with the Material dialog up
    h.state_mut().shell.material_open = true;
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::O);
    h.run_steps(3);
    assert!(h.state().shell.picking.is_none() && h.state().shell.material_open);
    h.state_mut().shell.material_open = false;
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    h.run_steps(3);
    assert!(h.state().shell.new_open, "ctrl+N works with no dialog open");
}

#[test]
fn the_trail_of_an_exploded_view_is_drawn_only_in_its_own_document() {
    let mut a = part("Asm1.sforge");
    a.assembly = Some(Default::default());
    let mut b = part("Asm2.sforge");
    b.assembly = Some(Default::default());
    let mut h = window_with(vec![a, b], 1400.0, false);
    let s = &mut h.state_mut().shell;
    s.active = 0;
    s.explo.trails = vec![sf_gui::explodeui::Trail {
        start: [0.0; 3],
        end: [10.0, 0.0, 0.0],
        full_end: [10.0, 0.0, 0.0],
        step_no: 1,
    }];
    s.explo.trails_doc = Some("Asm1.sforge".to_owned());
    assert!(s.explo_trail_shown(0));
    s.active = 1;
    assert!(!s.explo_trail_shown(1), "not in the other document");
}

#[test]
fn closing_the_section_window_ends_the_cut() {
    let mut h = one(1400.0);
    h.state_mut().shell.run_command("Section");
    h.state_mut().shell.docs[0].section = Some(Section {
        axis: 0,
        position: 10.0,
        keep_below: true,
    });
    h.run_steps(3);
    h.state_mut().shell.run_command("Section");
    h.run_steps(2);
    assert!(h.state().shell.docs[0].section.is_none());
    // and Esc does it too
    h.state_mut().shell.run_command("Section");
    h.state_mut().shell.docs[0].section = Some(Section {
        axis: 1,
        position: 5.0,
        keep_below: false,
    });
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.section_open && h.state().shell.docs[0].section.is_none());
}
