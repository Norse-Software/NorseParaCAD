#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Messages with a severity (P1 "Error feedback"): the status line's mark, the toast cards and
//! the Messages list, in the classic and the floating layout at 1280x720 and 1600x900.
//! Oracles: the accessibility tree (marks are named after their severity), egui's area rectangles,
//! the floating cards' rectangles, and the theme's own colours.

use eframe::egui::{self, Id, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::{App, visuals_for};
use sf_gui::crisp::contrast;
use sf_gui::docs::{Doc, Kind};
use sf_gui::floating;
use sf_gui::messages::{Severity, TIP_KEYS};
use sf_gui::shell::Shell;
use sf_gui::theme::{Layout, Look, Tokens};

const SIZES: [(f32, f32); 2] = [(1280.0, 720.0), (1600.0, 900.0)];

fn window(layout: Layout, w: f32, h: f32) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    let mut h = Harness::builder()
        .with_size(vec2(w, h))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn toast_area(h: &Harness<'static, App>) -> Option<Rect> {
    h.ctx.memory(|m| m.area_rect(Id::new("norse-toasts")))
}

/// The lowest node of that name (the status bar's, below any toast).
fn lowest(h: &Harness<'static, App>, name: &str) -> Option<Rect> {
    h.query_all_by_label(name)
        .map(|n| n.rect())
        .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
}

#[test]
fn the_status_line_shows_the_severity_mark_of_the_latest_message() {
    for layout in [Layout::Classic, Layout::Floating] {
        for (w, hh) in SIZES {
            let mut h = window(layout, w, hh);
            for (sev, word) in [
                (Severity::Info, "Info"),
                (Severity::Success, "Done"),
                (Severity::Warning, "Warning"),
                (Severity::Error, "Error"),
            ] {
                h.state_mut().shell.notify(sev, format!("Say {word}"));
                h.run_steps(3);
                let r =
                    lowest(&h, word).unwrap_or_else(|| panic!("{layout:?} {w}: no {word} mark"));
                assert!(
                    r.bottom() > hh - 40.0 && r.left() < 60.0,
                    "{layout:?} {w}x{hh}: the {word} mark is in the status bar, at its left ({r:?})"
                );
                assert!(h.state().shell.status.contains(word));
            }
        }
    }
}

#[test]
fn a_plain_status_string_is_read_for_its_severity() {
    let mut h = window(Layout::Classic, 1280.0, 720.0);
    h.state_mut().shell.status = "Could not open the release page: no browser".into();
    h.run_steps(3);
    let m = h.state().shell.msgs.latest().unwrap();
    assert_eq!(m.severity, Severity::Error);
    assert!(toast_area(&h).is_some());
    h.state_mut().shell.status = "Selected 2 faces".into();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.msgs.latest().unwrap().severity,
        Severity::Info
    );
}

#[test]
fn toasts_stand_bottom_right_clear_of_the_cards_the_tray_and_the_cube() {
    for layout in [Layout::Classic, Layout::Floating] {
        for (w, hh) in SIZES {
            let mut h = window(layout, w, hh);
            for i in 0..4 {
                h.state_mut().shell.notify(
                    Severity::Error,
                    format!("Could not save: disk full (/tmp/part{i}.sforge)"),
                );
                h.run_steps(2);
            }
            h.run_steps(4);
            let t = toast_area(&h).expect("toast stack");
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, hh));
            let shell = &h.state().shell;
            assert!(
                screen.contains_rect(t),
                "{layout:?} {w}: {t:?} inside the window"
            );
            assert!(
                t.right() > w - 60.0 || layout == Layout::Floating,
                "{layout:?} {w}: at the right ({t:?})"
            );
            assert!(
                t.bottom() <= shell.central.bottom() + 0.5,
                "above the status bar"
            );
            // at most three cards: three Close buttons
            let closes = h
                .query_all_by_role_and_label(egui::accesskit::Role::Button, "Close")
                .count();
            assert_eq!(closes, 3, "{layout:?} {w}: three cards at most");
            if layout == Layout::Floating {
                for c in floating::over_view_rects(&shell.cards) {
                    assert!(!c.intersects(t), "{w}: toast {t:?} over a card/pill {c:?}");
                }
                let side = (2.0 * sf_nav::cube::CORNER_OFFSET) as f32;
                let cube = Rect::from_min_size(
                    pos2(shell.central.right() - side, shell.central.top()),
                    vec2(side, side),
                );
                assert!(
                    !cube.intersects(t),
                    "{w}: toast {t:?} over the cube {cube:?}"
                );
            }
        }
    }
}

#[test]
fn a_warning_goes_by_itself_an_error_stays_until_closed() {
    let mut h = window(Layout::Classic, 1280.0, 720.0);
    h.state_mut()
        .shell
        .notify(Severity::Warning, "Mirror: the sketch is over-constrained");
    h.run_steps(3);
    assert!(toast_area(&h).is_some());
    h.run_steps(160); // 8 s at 0.05 s a step (a warning stays 7 s)
    assert!(
        h.state().shell.msgs.toasts().is_empty(),
        "the warning ran out"
    );
    assert_eq!(h.state().shell.msgs.len(), 2, "still in the list");

    h.state_mut()
        .shell
        .notify(Severity::Error, "Could not save: disk full (/tmp/a.sforge)");
    h.run_steps(300);
    assert_eq!(h.state().shell.msgs.toasts().len(), 1, "an error stays");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .click();
    h.run_steps(4);
    assert!(h.state().shell.msgs.toasts().is_empty());
    assert!(h.state().shell.msgs.len() >= 2);
}

#[test]
fn a_click_on_the_status_line_opens_the_messages_list_newest_first_and_clear_empties_it() {
    let mut h = window(Layout::Classic, 1280.0, 720.0);
    {
        let s = &mut h.state_mut().shell;
        s.notify(Severity::Info, "First thing");
        s.notify(Severity::Error, "Could not open: no such file (/x.sforge)");
        s.notify(Severity::Info, "Last thing");
    }
    h.run_steps(4);
    let at = lowest(&h, "Last thing").expect("status text").center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(5);
    assert!(h.state().shell.msgs.open, "the list is open");
    let order: Vec<_> = h
        .state()
        .shell
        .msgs
        .history()
        .map(|m| m.text.clone())
        .collect();
    assert_eq!(order[0], "Last thing");
    assert_eq!(order.last().unwrap(), "Ready");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Clear")
        .click();
    h.run_steps(4);
    assert!(h.state().shell.msgs.is_empty());
}

#[test]
fn severity_marks_have_enough_contrast_against_the_ground_in_every_look() {
    for look in Look::ALL {
        for dark in [false, true] {
            let t = Tokens::of_dark(look, dark);
            for sev in [
                Severity::Info,
                Severity::Success,
                Severity::Warning,
                Severity::Error,
            ] {
                let c = sev.colour(&t);
                for (ground, name) in [
                    (visuals_for(look, dark).panel_fill, "panel"),
                    (t.overlay, "overlay"),
                ] {
                    let r = contrast(c, ground);
                    assert!(r >= 3.0, "{look:?} dark={dark} {sev:?} on {name}: {r:.2}:1");
                }
            }
        }
    }
}

#[test]
fn the_tip_keys_have_words() {
    for k in TIP_KEYS {
        assert!(sf_gui::tips::tip(k).is_some(), "{k}");
    }
}
