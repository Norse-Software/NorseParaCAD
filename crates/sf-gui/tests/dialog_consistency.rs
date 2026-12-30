#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Dialog consistency (wave 3): the windows that open in the middle of the view stay whole in a
//! low window (1280x720 at 100, 125 and 150 % interface size: nothing of them is cut off by the
//! edge they are kept in), the sketch's windows (Sketch plane, the dimension box, Text, Import
//! DXF, Image) and the drawing's Note window are in the dialog shell (its hint, one primary,
//! Esc closes them), and the drawing panel has no lone "x" buttons and keeps a view's scale field
//! on the row of its label. Pictures of some of them, drawn on the processor, are written when
//! `SF_DIALOG_SHOTS` names a folder.
mod crisp_common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, accesskit::Role, epaint::Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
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
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn shell_with(kind: Kind, name: &str) -> Shell {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dialog-cons-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new(name, kind, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    shell
}

/// A session part with a box, in a window of `size` (drawn on the processor when `cpu`).
fn part(size: egui::Vec2, cpu: bool) -> Harness<'static, App> {
    let shell = shell_with(Kind::Part, "Part1.sforge");
    let b = Harness::builder().with_size(size).with_step_dt(0.05);
    let mut h = if cpu {
        b.renderer(crisp_common::CpuRenderer::default())
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell))
    } else {
        b.build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell))
    };
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 100, "c": 5}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    h
}

/// Every painted text: (text, rectangle, clip rectangle).
fn texts(h: &Harness<'static, App>) -> Vec<(String, Rect, Rect)> {
    fn walk(s: &Shape, clip: Rect, out: &mut Vec<(String, Rect, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), t.visual_bounding_rect(), clip))
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, c.clip_rect, &mut out);
    }
    out
}

/// The rectangle of the window `id`: the area of that id, else the window of that name in the
/// accessibility tree (egui's own id of a window is not the plain id of its title).
fn area(h: &Harness<'static, App>, id: &str) -> Option<Rect> {
    h.ctx
        .memory(|m| m.area_rect(egui::Id::new(id)))
        .or_else(|| {
            h.query_all_by_role_and_label(Role::Window, id)
                .next()
                .map(|n| n.rect())
        })
}

/// What of the window `id` is cut off: the window reaching out of the screen, or its frame
/// reaching past the edge egui clips it to (the room it is kept in); either way its end (or its
/// top) is not seen.
fn cut_off(h: &Harness<'static, App>, id: &str) -> Vec<String> {
    let Some(win) = area(h, id) else {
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

const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

/// The windows a flag opens, each at 1280x720 and every interface size, stay whole.
#[test]
fn the_centred_windows_stay_whole_at_1280_by_720_at_every_size() {
    type Open = fn(&mut Shell);
    let windows: [(&str, Open); 7] = [
        ("Settings", |s| s.settings_open = true),
        ("About Norse ParaCAD", |s| s.about_open = true),
        ("New", |s| s.new_open = true),
        ("Material", |s| s.material_open = true),
        ("Sketch plane", |s| s.plane_open = true),
        ("Section", |s| s.section_open = true),
        ("SpaceMouse", |s| s.sm.open = true),
    ];
    let mut h = part(egui::vec2(1280.0, 720.0), false);
    let mut problems = Vec::new();
    for scale in SCALES {
        for (id, open) in windows {
            h.state_mut().shell.ui_scale = scale;
            open(&mut h.state_mut().shell);
            // (a window that has grown is kept whole the frame after: let it settle)
            h.run_steps(10);
            problems.extend(cut_off(&h, id).into_iter().map(|p| format!("{scale}: {p}")));
            h.key_press(egui::Key::Escape);
            let s = &mut h.state_mut().shell;
            s.new_open = false;
            s.material_open = false;
            s.plane_open = false;
            s.section_open = false;
            s.sm.open = false;
            s.settings_open = false;
            s.about_open = false;
            h.run_steps(3);
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The window `id` is in the dialog shell: `hint` is painted in it, and so many primary buttons
/// (the accent under the button's middle) as `primaries` names, each by its accessibility name.
fn in_shell(h: &Harness<'static, App>, id: &str, hint: &str, primaries: &[&str]) {
    let win = area(h, id).unwrap_or_else(|| panic!("the {id} window"));
    assert!(
        texts(h)
            .iter()
            .any(|(s, r, _)| s == hint && win.contains_rect(*r)),
        "{id}: the hint {hint:?} in the footer"
    );
    let t = sf_gui::theme::tokens(&h.ctx);
    let mut accents = Vec::new();
    for c in &h.output().shapes {
        if let Shape::Rect(r) = &c.shape
            && r.fill == t.accent
            && win.contains_rect(r.rect)
            // (a button, not a line tab's underline of the ribbon under the window)
            && r.rect.height() >= 12.0
        {
            accents.push(r.rect);
        }
    }
    assert_eq!(
        accents.len(),
        primaries.len(),
        "{id}: one primary button ({accents:?})"
    );
    for p in primaries {
        let b = h.get_by_role_and_label(Role::Button, p).rect();
        assert!(
            accents.iter().any(|a| a.contains(b.center())),
            "{id}: {p} is the primary"
        );
    }
}

fn start_sketch(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    // the Sketch plane window is in the shell: its hint, no primary (the planes are the choice)
    in_shell(h, "Sketch plane", sf_gui::dialogshell::ESC_HINT, &[]);
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

/// Text, Import DXF and Image of the sketch: in the shell, one primary, Esc closes them, and they
/// stay whole at 150 % in 1280x720.
#[test]
fn the_sketch_windows_are_in_the_dialog_shell_and_esc_closes_them() {
    type Flag = fn(&mut sf_gui::sketchui::SketchEdit) -> &mut bool;
    let windows: [(&str, Flag, &str, &str); 3] = [
        (
            sf_gui::sketchtext::TEXT_WINDOW,
            |e| &mut e.text.open,
            sf_gui::dialogshell::ESC_HINT,
            "Text OK",
        ),
        (
            sf_gui::sketchimport::IMPORT_WINDOW,
            |e| &mut e.dxf_in.open,
            sf_gui::dialogshell::ESC_HINT,
            "Import DXF OK",
        ),
        (
            sf_gui::sketchimage::IMAGE_WINDOW,
            |e| &mut e.image.open,
            sf_gui::sketchimage::ESC_CLOSES,
            "Place picture",
        ),
    ];
    for scale in SCALES {
        // (the size chosen before the sketch starts: the sketch keeps the place of the view it
        // replaced)
        let mut h = part(egui::vec2(1280.0, 720.0), false);
        h.state_mut().shell.ui_scale = scale;
        h.run_steps(4);
        start_sketch(&mut h);
        for (id, flag, hint, primary) in windows {
            *flag(h.state_mut().shell.sketch.as_mut().unwrap()) = true;
            h.run_steps(10);
            in_shell(&h, id, hint, &[primary]);
            let cut = cut_off(&h, id);
            assert!(cut.is_empty(), "{scale}: {cut:#?}");
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            assert!(
                !*flag(h.state_mut().shell.sketch.as_mut().unwrap()),
                "{scale}: Esc closed {id}"
            );
            assert!(
                h.state().shell.sketch.is_some(),
                "Esc did not end the sketch"
            );
        }
    }
}

/// A drawing of a block with its standard views, in a window of `size`.
fn drawing(size: egui::Vec2, cpu: bool) -> Harness<'static, App> {
    let shell = shell_with(Kind::Part, "Part1.sforge");
    let b = Harness::builder().with_size(size).with_step_dt(0.05);
    let mut h = if cpu {
        b.renderer(crisp_common::CpuRenderer::default())
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell))
    } else {
        b.build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell))
    };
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
        a.shell.docs.iter().any(|d| {
            d.session_kind == Some(sf_core::model::DocKind::Drawing) && d.drawing.is_some()
        })
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(sf_core::model::DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    call(
        &h,
        "drawing.add_standard_views",
        json!({"file": "block.sforge"}),
    );
    settle(&mut h, "the views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .and_then(|i| i.sheet().map(|s| s.views.len()))
            .unwrap_or(0)
            >= 4
    });
    let view = h.state().shell.docs[h.state().shell.active]
        .drawing
        .as_ref()
        .unwrap()
        .sheet()
        .unwrap()
        .views[0]
        .id;
    call(
        &h,
        "drawing.add_dimension",
        json!({"view": view, "kind": "linear",
        "points": [{"model": [0, 0, 0]}, {"model": [40, 0, 0]}]}),
    );
    call(&h, "drawing.add_sheet", json!({}));
    settle(&mut h, "the dimension and the sheet", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheets.len() == 2 && i.sheet().is_some_and(|s| !s.notes.is_empty()))
    });
    h.run_steps(4);
    h
}

/// The drawing panel at 1280x720: no "x" text buttons (the removing crosses are painted, with
/// their names and tips), and each view's scale field stands on the row of its "Scale" label,
/// at every interface size.
#[test]
fn the_drawing_panel_has_no_lone_x_and_the_scale_field_keeps_its_row() {
    let mut h = drawing(egui::vec2(1280.0, 720.0), false);
    for scale in SCALES {
        h.state_mut().shell.ui_scale = scale;
        h.run_steps(8);
        let sheet = h.get_by_label("Drawing sheet").rect();
        let panel_x = sheet.left();
        let lone: Vec<_> = texts(&h)
            .into_iter()
            .filter(|(s, r, _)| s.trim() == "x" && r.right() <= panel_x)
            .collect();
        assert!(lone.is_empty(), "{scale}: lone x buttons {lone:?}");
        let views = h.state().shell.docs[h.state().shell.active]
            .drawing
            .as_ref()
            .unwrap()
            .sheet()
            .unwrap()
            .views
            .clone();
        let labels: Vec<Rect> = texts(&h)
            .into_iter()
            .filter(|(s, r, _)| s == "Scale" && r.right() <= panel_x)
            .map(|(_, r, _)| r)
            .collect();
        for v in &views {
            let Some(field) = h
                .query_all_by_role_and_label(Role::TextInput, &format!("{} scale", v.label))
                .next()
                .map(|n| n.rect())
            else {
                continue;
            };
            // (a row the panel has scrolled out of sight)
            if field.bottom() > sheet.bottom() || field.top() < sheet.top() {
                continue;
            }
            assert!(
                labels
                    .iter()
                    .any(|l| (l.center().y - field.center().y).abs() < 6.0
                        && l.right() <= field.left()),
                "{scale}: the scale field of {} is beside its label: {field:?} {labels:?}",
                v.label
            );
            if let Some(x) = h
                .query_all_by_role_and_label(Role::Button, &format!("Remove {}", v.label))
                .next()
            {
                let x = x.rect();
                assert!(
                    x.width() <= x.height() + 0.5,
                    "{scale}: the cross is square"
                );
            }
        }
        h.get_by_role_and_label(Role::Button, "Remove Sheet2");
    }
}

/// The Note window: in the shell (the hint, OK the primary), it stays whole at 150 %, and Esc
/// closes it.
#[test]
fn the_note_window_is_in_the_shell_and_esc_closes_it() {
    let mut h = drawing(egui::vec2(1280.0, 720.0), false);
    for scale in SCALES {
        h.state_mut().shell.ui_scale = scale;
        let view = h.state().shell.docs[h.state().shell.active]
            .drawing
            .as_ref()
            .unwrap()
            .sheet()
            .unwrap()
            .views[0]
            .id;
        h.state_mut().shell.note_edit = Some((view, [0.0, 0.0], "Deburr".into()));
        h.run_steps(8);
        in_shell(
            &h,
            sf_gui::drawingui::NOTE_WINDOW,
            sf_gui::dialogshell::ESC_HINT,
            &["Add the note"],
        );
        let cut = cut_off(&h, sf_gui::drawingui::NOTE_WINDOW);
        assert!(cut.is_empty(), "{scale}: {cut:#?}");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(
            h.state().shell.note_edit.is_none(),
            "{scale}: Esc closed it"
        );
    }
}

/// Pictures of the windows of this wave, drawn on the processor, when `SF_DIALOG_SHOTS` names a
/// folder (to be looked at by eye).
#[test]
fn pictures_of_the_dialogs_when_asked_for() {
    let Some(dir) = std::env::var_os("SF_DIALOG_SHOTS") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let shot = |h: &mut Harness<'static, App>, name: &str| {
        h.run_steps(8);
        h.render()
            .unwrap()
            .save(dir.join(format!("{name}.png")))
            .unwrap();
    };
    for (scale, sn) in [(1.0, "100"), (1.5, "150")] {
        let mut h = drawing(egui::vec2(1280.0, 720.0), true);
        h.state_mut().shell.ui_scale = scale;
        shot(&mut h, &format!("drawing-panel-{sn}"));
        let view = h.state().shell.docs[h.state().shell.active]
            .drawing
            .as_ref()
            .unwrap()
            .sheet()
            .unwrap()
            .views[0]
            .id;
        h.state_mut().shell.note_edit = Some((view, [0.0, 0.0], "Deburr".into()));
        shot(&mut h, &format!("note-{sn}"));
        drop(h);
        let mut h = part(egui::vec2(1280.0, 720.0), true);
        h.state_mut().shell.ui_scale = scale;
        h.state_mut().shell.material_open = true;
        shot(&mut h, &format!("material-{sn}"));
        h.state_mut().shell.material_open = false;
        h.state_mut().shell.sm.open = true;
        shot(&mut h, &format!("spacemouse-{sn}"));
        h.state_mut().shell.sm.open = false;
        h.run_steps(3);
        start_sketch(&mut h);
        h.state_mut().shell.sketch.as_mut().unwrap().text.open = true;
        shot(&mut h, &format!("sketch-text-{sn}"));
        h.state_mut().shell.sketch.as_mut().unwrap().text.open = false;
        h.state_mut().shell.sketch.as_mut().unwrap().dxf_in.open = true;
        shot(&mut h, &format!("sketch-dxf-{sn}"));
        h.state_mut().shell.sketch.as_mut().unwrap().dxf_in.open = false;
        h.state_mut().shell.sketch.as_mut().unwrap().image.open = true;
        shot(&mut h, &format!("sketch-image-{sn}"));
    }
}

/// The drawing's table windows (Revision table, Custom table) stay whole at 1280x720 at every
/// interface size.
#[test]
fn the_drawing_table_windows_stay_whole_at_every_size() {
    let mut h = drawing(egui::vec2(1280.0, 720.0), false);
    let mut problems = Vec::new();
    for scale in SCALES {
        h.state_mut().shell.ui_scale = scale;
        for (command, id) in [
            ("Revision Table", "Revision table"),
            ("Custom Table", "Custom table"),
        ] {
            h.state_mut().shell.run_command(command);
            h.run_steps(10);
            problems.extend(cut_off(&h, id).into_iter().map(|p| format!("{scale}: {p}")));
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            let s = &mut h.state_mut().shell;
            s.markup.revision = None;
            s.markup.custom = None;
            h.run_steps(2);
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
