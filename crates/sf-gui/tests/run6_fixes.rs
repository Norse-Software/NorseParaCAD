#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Real-window run 6, checked without a session where the shell's own state is enough:
//!
//! * a dialog footer never lets its buttons run over its hint ("Esc cancels"): the
//!   over-constraining question and the quit prompt, at 1280 x 720 and at 1600 x 900.
//!
//! Oracles: what is really painted (the hint's text shape) and the buttons' rectangles in the
//! accessibility tree.

use eframe::egui::{self, Id, Rect, Shape, accesskit::Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::overconstrain::IfOver;
use sf_gui::shell::Shell;
use sf_gui::sketchui::SketchEdit;

fn window(shell: Shell, size: egui::Vec2) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

/// Every painted text with its rectangle.
fn texts(h: &Harness<'static, App>) -> Vec<(String, Rect)> {
    fn walk(s: &Shape, out: &mut Vec<(String, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            Shape::Text(t) => out.push((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// The hint of the window `area` lies inside it and clear of each of its `buttons`.
fn hint_clear_of_buttons(h: &Harness<'static, App>, area: Id, hint: &str, buttons: &[&str]) {
    let win = h
        .ctx
        .memory(|m| m.area_rect(area))
        .expect("the window is open");
    let (_, at) = texts(h)
        .into_iter()
        .find(|(s, r)| s == hint && win.intersects(*r))
        .unwrap_or_else(|| panic!("the hint {hint:?} in {win:?}"));
    assert!(
        win.contains_rect(at),
        "the hint inside the window: {at:?} {win:?}"
    );
    for b in buttons {
        let r = h
            .query_all_by_role_and_label(Role::Button, b)
            .map(|n| n.rect())
            .find(|r| win.contains(r.center()))
            .unwrap_or_else(|| panic!("the {b} button"));
        assert!(!r.intersects(at), "{b} {r:?} over the hint {at:?}");
    }
}

fn part(name: &str, unsaved: bool) -> Doc {
    let mut d = Doc::new(name, Kind::Part, vec![], vec![]);
    d.session = unsaved;
    d.modified = unsaved;
    d.id = Some(format!("{name}-id"));
    d
}

#[test]
fn the_over_constraining_question_keeps_its_buttons_off_esc_cancels() {
    for size in [vec2(1280.0, 720.0), vec2(1600.0, 900.0)] {
        let mut shell = Shell::new(vec![part("Part1", false)]);
        shell.docs[0].features.push(sf_bridge::FeatureRow {
            id: 7,
            kind: "sketch".into(),
            name: "Sketch1".into(),
            suppressed: false,
            error: None,
            on_face: false,
            plane: None,
            closed_regions: None,
            consumed: false,
            outline: None,
            group: None,
            notes: vec![],
        });
        let mut e = SketchEdit::new(0, 7);
        e.dirty = false;
        shell.sketch = Some(e);
        shell.sketch_if_over = IfOver::Ask;
        let mut h = window(shell, size);
        {
            let s = &mut h.state_mut().shell;
            let mut args =
                json!({"sketch": 7, "kind": "distance_x", "points": [1, 2], "value": 40});
            sf_gui::overconstrain::mark_args(&mut args, IfOver::Ask);
            s.sketch.as_mut().unwrap().dim.over_sent = Some(args);
            s.answered(
                "sketch.constrain",
                &json!({"ok": false, "error": {
                    "code": "would_over_constrain",
                    "message": "This dimension would over-constrain the sketch: it repeats or fights d2.",
                    "details": {"others": ["d2"]}
                }}),
            );
        }
        h.run_steps(6);
        hint_clear_of_buttons(
            &h,
            Id::new(sf_gui::overconstrain::WINDOW_ID),
            sf_gui::dialogshell::ESC_HINT,
            &["Cancel", "Keep it driving", "Make it a reference"],
        );
    }
}

#[test]
fn the_quit_prompt_keeps_its_buttons_off_esc_cancels() {
    for size in [vec2(1280.0, 720.0), vec2(1600.0, 900.0)] {
        let shell = Shell::new(vec![part("holes.sforge", true), part("Holes", true)]);
        let mut h = window(shell, size);
        h.state_mut().shell.quitting = Some(sf_gui::quitprompt::Quitting::default());
        h.run_steps(6);
        hint_clear_of_buttons(
            &h,
            Id::new("quit-save-changes"),
            sf_gui::dialogshell::ESC_HINT,
            &[
                sf_gui::quitprompt::CANCEL,
                sf_gui::quitprompt::DONT_SAVE_ANY,
                sf_gui::quitprompt::DONT_SAVE,
                sf_gui::quitprompt::SAVE,
            ],
        );
    }
}
