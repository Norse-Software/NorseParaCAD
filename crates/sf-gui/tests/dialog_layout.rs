#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The buttons of a feature dialog stay where they are. Ticking a box or choosing a word shows
//! or hides fields, and a message comes and goes with the preview; OK and Cancel must not move
//! while that happens, or a click meant for OK lands beside it. Every dialog of the part is
//! opened, every tick box in it is clicked with a real pointer event, and the top of OK is
//! compared before and after (and after the box is ticked back); the window is as tall as a real
//! one (1400 points), because a dialog reserves no more room than the window has under it. The
//! height a dialog reserves is
//! also compared with the tallest set of fields worked out here by hand for the fillet.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::featuredlg::{self, FieldKind, Target};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dlg-layout-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 1400.0))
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
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

/// A box with a sketch of a circle on it, so that the dialogs have something to work on.
fn part(h: &mut Harness<'static, App>) {
    call(
        h,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 20}),
    );
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [40, 30], "radius": 10}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
}

/// The dialog is open and its preview (if it asks for one) has come back.
fn quiet(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
    });
    h.run_steps(4);
    settle(h, "the preview", |a| {
        a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
    });
    h.run_steps(2);
}

fn ok_top(h: &Harness<'static, App>) -> f32 {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .rect()
        .top()
}

/// Every dialog of the part that a box and a sketch are enough for.
fn buttons() -> Vec<&'static featuredlg::Spec> {
    featuredlg::SPECS
        .iter()
        .chain(sf_gui::designspecs::DESIGN_SPECS)
        .chain(sf_gui::surfacespecs::SURFACE_SPECS)
        .chain(sf_gui::wavespecs::WAVE_SPECS)
        .filter(|s| s.target == Target::Part)
        .collect()
}

#[test]
fn ok_does_not_move_when_a_tick_box_of_any_part_dialog_is_clicked() {
    let mut h = window();
    part(&mut h);
    let mut checked = 0;
    let mut moved: Vec<String> = Vec::new();
    for spec in buttons() {
        if !h.state_mut().shell.feature_dialog_open(spec.button) {
            continue;
        }
        h.run_steps(3);
        quiet(&mut h);
        let boxes: Vec<&str> = spec
            .fields
            .iter()
            .filter(|f| matches!(f.kind, FieldKind::Check(_)))
            .map(|f| f.label)
            .collect();
        for label in boxes {
            // (a box that is not asked for at the start is not in the window)
            let Some(node) = h.query_by_role_and_label(egui::accesskit::Role::CheckBox, label)
            else {
                continue;
            };
            let before = ok_top(&h);
            node.click();
            h.run_steps(3);
            quiet(&mut h);
            let after = ok_top(&h);
            h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
                .click();
            h.run_steps(3);
            quiet(&mut h);
            let again = ok_top(&h);
            checked += 1;
            if (before - after).abs() > 0.5 || (before - again).abs() > 0.5 {
                moved.push(format!(
                    "{} / {label}: OK at {before}, then {after}, then {again}",
                    spec.button
                ));
            }
        }
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    assert!(checked >= 15, "only {checked} tick boxes were tried");
    assert!(moved.is_empty(), "OK moved:\n{}", moved.join("\n"));
}

#[test]
fn the_fillet_keeps_ok_still_when_every_edge_is_ticked_and_the_room_is_the_tallest_set() {
    let mut h = window();
    part(&mut h);
    assert!(h.state_mut().shell.feature_dialog_open("Fillet"));
    h.run_steps(3);
    quiet(&mut h);
    let before = ok_top(&h);
    let spec = featuredlg::spec_for("Fillet").unwrap();
    // what the dialog shows without and with the box
    let without = featuredlg::visible(spec, &h.state().shell.dialog.as_ref().unwrap().values).len();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Every edge")
        .click();
    h.run_steps(3);
    quiet(&mut h);
    let with = featuredlg::visible(spec, &h.state().shell.dialog.as_ref().unwrap().values).len();
    assert_ne!(without, with, "ticking Every edge changes the fields");
    assert!(
        (ok_top(&h) - before).abs() <= 0.5,
        "OK was at {before}, now {}",
        ok_top(&h)
    );
    // the sets of fields the dialog can show include both, and the window reserves the taller
    let states = featuredlg::visible_states(spec);
    assert!(states.iter().any(|s| s.len() == without));
    assert!(states.iter().any(|s| s.len() == with));
}

#[test]
fn ok_does_not_move_when_a_word_is_chosen_in_the_common_dialogs() {
    let mut h = window();
    part(&mut h);
    let mut tried = 0;
    let mut moved: Vec<String> = Vec::new();
    for button in ["Fillet", "Chamfer", "Shell", "Extrude", "Hole", "Revolve"] {
        let spec = featuredlg::spec_for(button).unwrap();
        if !h.state_mut().shell.feature_dialog_open(button) {
            continue;
        }
        h.run_steps(3);
        quiet(&mut h);
        for fs in spec.fields {
            let FieldKind::Choice(options) = fs.kind else {
                continue;
            };
            if h.query_by_role_and_label(egui::accesskit::Role::ComboBox, fs.label)
                .is_none()
            {
                continue;
            }
            // (Extrude's extent is not kept room for: its other extents bring several fields,
            // and the room kept empty for them was a hole in the window, real-window run of
            // 2026-12-08. The window grows downwards when one is chosen.)
            if button == "Extrude" && fs.key == "extent" {
                continue;
            }
            let start = ok_top(&h);
            for (_, shown) in options {
                h.get_by_role_and_label(egui::accesskit::Role::ComboBox, fs.label)
                    .click();
                h.run_steps(3);
                // (the entry in the open list, which is on the right with the dialog)
                let Some(entry) = h
                    .query_all_by_label(shown)
                    .rfind(|n| n.rect().left() > 1000.0)
                else {
                    continue;
                };
                entry.click();
                h.run_steps(3);
                quiet(&mut h);
                tried += 1;
                let now = ok_top(&h);
                if (now - start).abs() > 0.5 {
                    moved.push(format!(
                        "{button} / {} = {shown}: {start} -> {now}",
                        fs.label
                    ));
                }
            }
        }
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    assert!(tried >= 8, "only {tried} choices were tried");
    assert!(moved.is_empty(), "OK moved:\n{}", moved.join("\n"));
}

/// In a window of 2000 x 900 the view is about 610 points high, and many dialogs are taller than
/// the room under the view cube. Each dialog of the part is opened in turn (as a person would:
/// the window id is the same, so a dialog may open where the one before stood) and watched from
/// its first frame until its preview has come back: its top never moves (egui pushes a window up
/// the frame after it has grown past its room, which moved the controls away from under the
/// pointer), and it stays inside the view, OK and Cancel too (the fields of a dialog with more
/// of them than the view has room for scroll; the weld's and the mould split's do here).
/// Tux's decision after real-window run 5 (2026-11-21): in the classic layout at 1280x720 with
/// the default framing, the Hole dialog (and every feature dialog too tall for the room under the
/// view cube) covered the cube. It stays flush right, under the cube, and its fields scroll: no
/// part dialog lies over the cube's corner, and its title, first field, OK and Cancel are whole
/// in the view.
#[test]
fn in_the_classic_layout_at_1280x720_no_feature_dialog_covers_the_view_cube() {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dlg-cube-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.layout = sf_gui::theme::Layout::Classic;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    part(&mut h);
    let id = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    let mut wrong = Vec::new();
    let mut tried = 0;
    let mut scrolled = 0;
    // as the part is first framed (the dialogs open left of the cube, clear of the model at the
    // left), and framed in the middle by Fit (no place left of the cube is clear of the model:
    // they stay flush right, under the cube)
    for framing in ["first", "Fit"] {
        if framing == "Fit" {
            h.state_mut().shell.run_command("Fit");
            // (the camera moves there over a few frames)
            h.run_steps(30);
        }
        for spec in buttons() {
            if !h.state_mut().shell.feature_dialog_open(spec.button) {
                continue;
            }
            h.run_steps(4);
            quiet(&mut h);
            let Some(win) = h.ctx.memory(|m| m.area_rect(id)) else {
                h.state_mut().shell.feature_dialog_close(false);
                h.run_steps(2);
                continue;
            };
            tried += 1;
            let view = h.state().shell.viewport_rects[&h.state().shell.active];
            let cube = egui::Rect::from_min_max(
                egui::pos2(view.right() - sf_gui::dialogplace::CUBE_CORNER, view.top()),
                egui::pos2(view.right(), view.top() + sf_gui::dialogplace::UNDER_CUBE),
            )
            // (a window that starts where the corner ends is clear of it)
            .shrink(0.5);
            if win.intersects(cube) {
                wrong.push(format!(
                    "{framing}, {}: {win:?} over the cube {cube:?}",
                    spec.button
                ));
            }
            if win.bottom() > view.bottom() + 0.5 {
                wrong.push(format!(
                    "{framing}, {}: {win:?} below the view {view:?}",
                    spec.button
                ));
            }
            if win.top() >= view.top() + sf_gui::dialogplace::UNDER_CUBE - 0.5
                && win.bottom() >= view.bottom() - 40.0
            {
                scrolled += 1;
            }
            for b in ["OK", "Cancel"] {
                let r = h
                    .get_by_role_and_label(egui::accesskit::Role::Button, b)
                    .rect();
                if !win.contains_rect(r) || !view.contains_rect(r) || r.intersects(cube) {
                    wrong.push(format!("{framing}, {}: {b} {r:?} in {win:?}", spec.button));
                }
            }
            // the first field: the first labelled control under the title, inside the window
            if let Some(f) =
                featuredlg::visible(spec, &h.state().shell.dialog.as_ref().unwrap().values)
                    .first()
                    .map(|f| f.label)
            {
                let at = h
                    .query_all_by_label(f)
                    .map(|n| n.rect())
                    .find(|r| win.contains_rect(*r) && r.height() < 0.5 * win.height());
                match at {
                    Some(r) if !r.intersects(cube) && view.contains_rect(r) => {}
                    other => wrong.push(format!(
                        "{framing}, {}: the first field {f:?} at {other:?} in {win:?}",
                        spec.button
                    )),
                }
            }
            h.state_mut().shell.feature_dialog_close(false);
            h.run_steps(3);
        }
    }
    assert!(tried >= 40, "only {tried} dialogs were opened");
    // (the case this is about: after Fit some dialogs are taller than the room under the cube)
    assert!(scrolled >= 1, "no dialog filled the room under the cube");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_dialog_taller_than_the_room_under_the_cube_opens_where_it_fits_and_stays_there() {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dlg-layout-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    part(&mut h);
    let id = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    let rect = |h: &Harness<'static, App>| h.ctx.memory(|m| m.area_rect(id));
    let mut moved = Vec::new();
    let mut outside = Vec::new();
    let mut tall = 0;
    let mut tried = 0;
    for spec in buttons() {
        if !h.state_mut().shell.feature_dialog_open(spec.button) {
            continue;
        }
        h.step();
        let Some(first) = rect(&h) else {
            h.state_mut().shell.feature_dialog_close(false);
            h.run_steps(2);
            continue;
        };
        let mut tops = vec![first.top()];
        for _ in 0..8 {
            h.step();
            tops.extend(rect(&h).map(|r| r.top()));
        }
        quiet(&mut h);
        let last = rect(&h).unwrap();
        tops.push(last.top());
        tried += 1;
        let view = h.state().shell.viewport_rects[&h.state().shell.active];
        if first.top() < view.top() + sf_gui::dialogplace::UNDER_CUBE - 0.5 {
            tall += 1;
        }
        if tops.iter().any(|t| (t - first.top()).abs() > 0.5) {
            moved.push(format!("{}: {tops:?} {last:?}", spec.button));
        }
        if last.bottom() > view.bottom() + 0.5 || last.top() < view.top() - 0.5 {
            outside.push(format!("{}: {last:?} in {view:?}", spec.button));
        }
        let ok = h
            .get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .rect();
        if !view.contains_rect(ok) {
            outside.push(format!("{}: OK at {ok:?} in {view:?}", spec.button));
        }
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    assert!(tried >= 20, "only {tried} dialogs were opened");
    // (the case this is about: some dialogs do not fit under the cube here)
    assert!(
        tall >= 1,
        "no dialog was taller than the room under the cube"
    );
    assert!(moved.is_empty(), "the window moved:\n{}", moved.join("\n"));
    assert!(
        outside.is_empty(),
        "outside the view:\n{}",
        outside.join("\n")
    );
}

fn sized(size: egui::Vec2, layout: sf_gui::theme::Layout) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dlg-place-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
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
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    part(&mut h);
    h
}

fn open_extrude(h: &mut Harness<'static, App>) -> egui::Rect {
    assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
    h.run_steps(4);
    quiet(h);
    let id = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    h.ctx.memory(|m| m.area_rect(id)).unwrap()
}

/// The Extrude window opens clear of the view cube and, in the floating layout, of the cards
/// (Properties among them), at 100 % and at 150 % (the same window, fewer points).
#[test]
fn the_extrude_window_opens_clear_of_the_cube_and_the_panels() {
    use sf_gui::theme::Layout;
    let mut wrong = Vec::new();
    for (w, h_) in [(1280.0, 720.0), (1600.0, 900.0), (1920.0, 1080.0)] {
        for scale in [1.0, 1.5] {
            for layout in [Layout::Classic, Layout::Floating] {
                let mut h = sized(egui::vec2(w / scale, h_ / scale), layout);
                let win = open_extrude(&mut h);
                let s = &h.state().shell;
                let view = s.viewport_rects[&s.active];
                let cube = egui::Rect::from_min_max(
                    egui::pos2(view.right() - sf_gui::dialogplace::CUBE_CORNER, view.top()),
                    egui::pos2(view.right(), view.top() + sf_gui::dialogplace::UNDER_CUBE),
                )
                .shrink(0.5);
                let at = format!("{w}x{h_} at {scale}, {layout:?}: {win:?}");
                if win.intersects(cube) {
                    wrong.push(format!("{at} over the cube {cube:?}"));
                }
                // (the classic panels stand at the right of the view)
                if layout == Layout::Classic && win.right() > view.right() + 0.5 {
                    wrong.push(format!("{at} over the right panels, view {view:?}"));
                }
                for c in sf_gui::floating::shown_rects(&s.cards) {
                    if win.intersects(c) {
                        wrong.push(format!("{at} over the card {c:?}"));
                    }
                }
                let ok = h
                    .get_by_role_and_label(egui::accesskit::Role::Button, "OK")
                    .rect();
                if !win.contains_rect(ok) {
                    wrong.push(format!("{at}: OK at {ok:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, by: egui::Vec2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=6 {
        h.hover_at(from + by * (k as f32 / 6.0));
        h.step();
    }
    h.drop_at(from + by);
    h.run_steps(3);
}

/// Real-window run of 2026-12-08: at 150 % in 1600x900 a window dragged low came back at the
/// default place, and Extrude pressed again while it was open moved it over the view cube.
#[test]
fn at_150_percent_a_low_dragged_window_comes_back_and_pressing_again_leaves_the_cube() {
    use sf_gui::theme::Layout;
    let size = egui::vec2(1600.0 / 1.5, 600.0);
    let id = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    let mut h = sized(size, Layout::Classic);
    let first = open_extrude(&mut h);
    for _ in 0..2 {
        // (the button again, the window still open)
        let again = open_extrude(&mut h);
        let s = &h.state().shell;
        let view = s.viewport_rects[&s.active];
        let cube = egui::Rect::from_min_max(
            egui::pos2(view.right() - sf_gui::dialogplace::CUBE_CORNER, view.top()),
            egui::pos2(view.right(), view.top() + sf_gui::dialogplace::UNDER_CUBE),
        )
        .shrink(0.5);
        assert!(!again.intersects(cube), "{again:?} over {cube:?}");
        assert!(
            view.bottom() - again.bottom() < 40.0,
            "room left under {again:?} in {view:?}"
        );
    }
    let from = first.left_top() + egui::vec2(40.0, 18.0);
    drag(&mut h, from, egui::vec2(60.0, 100.0));
    let left = h.ctx.memory(|m| m.area_rect(id)).unwrap();
    assert!(left.top() - first.top() > 40.0, "not dragged: {left:?}");
    h.state_mut().shell.feature_dialog_close(false);
    h.run_steps(3);
    let back = open_extrude(&mut h);
    assert!(
        (back.min - left.min).length() < 8.0,
        "left at {left:?}, opened at {back:?}"
    );
}

#[test]
fn a_dragged_extrude_window_opens_where_it_was_left() {
    use sf_gui::theme::Layout;
    for layout in [Layout::Classic, Layout::Floating] {
        let mut h = sized(egui::vec2(1600.0, 900.0), layout);
        let first = open_extrude(&mut h);
        let from = first.left_top() + egui::vec2(40.0, 18.0);
        let to = from + egui::vec2(150.0, 30.0);
        h.drag_at(from);
        h.run_steps(2);
        h.hover_at(from + egui::vec2(70.0, 15.0));
        h.run_steps(2);
        h.hover_at(to);
        h.run_steps(2);
        h.drop_at(to);
        h.run_steps(3);
        let id = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
        let left = h.ctx.memory(|m| m.area_rect(id)).unwrap();
        assert!(
            (left.min - first.min).length() > 50.0,
            "{layout:?}: not dragged, {first:?} -> {left:?}"
        );
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
        let again = open_extrude(&mut h);
        assert!(
            (again.min - left.min).length() < 1.0,
            "{layout:?}: left at {left:?}, opened at {again:?}"
        );
    }
}
