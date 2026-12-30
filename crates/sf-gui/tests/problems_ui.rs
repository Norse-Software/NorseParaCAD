#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The P1 error UX in the window (`docs/RESEARCH-ERROR-UX.md` section 4): the error and warning
//! count in the status bar, the Problems and History views of the Messages window, the card that
//! points to its problems (Show, no fix that cannot work, the live region), the flicker guard,
//! and the sketch's problems list behind the badge, in the classic and the floating layout at
//! 1280x720 and 1600x900 and at 100, 125 and 150 %.
//! Oracles: the accessibility tree (names, roles, the live property), egui's area rectangles and
//! the shell's own state (what is selected, which view is open). No session: a feature that
//! does not build is a row of the document's feature list, a sketch is a `sketch.info` answer.

use eframe::egui::{self, Id, Rect, accesskit::Role, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::messages::{View, WINDOW_ID};
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{Pick, SketchView};
use sf_gui::sketchui::SketchEdit;
use sf_gui::theme::Layout;

const SIZES: [(f32, f32); 2] = [(1280.0, 720.0), (1600.0, 900.0)];
const SCALES: [f32; 3] = [1.0, 1.25, 1.5];

fn feature(id: i64, name: &str, error: Option<&str>) -> sf_bridge::FeatureRow {
    sf_bridge::FeatureRow {
        id,
        kind: "extrude".into(),
        name: name.into(),
        suppressed: false,
        error: error.map(str::to_owned),
        on_face: false,
        plane: None,
        closed_regions: None,
        consumed: false,
        outline: None,
        group: None,
        notes: vec![],
    }
}

fn window(layout: Layout, w: f32, h: f32, scale: f32) -> Harness<'static, App> {
    let mut d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    d.features = vec![
        feature(1, "Extrude1", None),
        feature(2, "Fillet1", None),
        feature(3, "Shell1", None),
    ];
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    shell.ui_scale = scale;
    let mut h = Harness::builder()
        .with_size(vec2(w, h))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn set_error(h: &mut Harness<'static, App>, id: i64, error: Option<&str>) {
    let d = &mut h.state_mut().shell.docs[0];
    if let Some(f) = d.features.iter_mut().find(|f| f.id == id) {
        f.error = error.map(str::to_owned);
    }
}

fn toast_area(h: &Harness<'static, App>) -> Option<Rect> {
    h.ctx.memory(|m| m.area_rect(Id::new("norse-toasts")))
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
}

const FILLET: &str = "Fillet: fillet failed - radius 15.000 is probably too large";

#[test]
fn the_status_bar_counts_errors_and_warnings_with_a_mark_and_a_number_and_opens_problems() {
    for layout in [Layout::Classic, Layout::Floating] {
        for (w, hh) in SIZES {
            for scale in SCALES {
                let tag = format!("{layout:?} {w}x{hh} x{scale}");
                let mut h = window(layout, w, hh, scale);
                assert!(
                    h.query_by_label("1 error").is_none(),
                    "{tag}: no count while nothing is wrong"
                );
                set_error(&mut h, 2, Some(FILLET));
                h.run_steps(10);
                let count = h
                    .query_by_label("1 error")
                    .unwrap_or_else(|| panic!("{tag}: no error count"));
                let r = count.rect();
                assert_eq!(count.accesskit_node().role(), Role::Button);
                // (at 125 and 150 % the window is smaller in points)
                let screen = h.ctx.content_rect();
                assert!(
                    r.bottom() > screen.bottom() - 44.0 && r.left() < 80.0,
                    "{tag}: the count is in the status bar at the left ({r:?})"
                );
                click(&mut h, r.center());
                let s = &h.state().shell;
                assert!(s.msgs.open, "{tag}: the count opens the window");
                assert_eq!(s.msgs.view, View::Problems, "{tag}: on Problems");
                // the window: the problem, its words, inside the window and above the status bar
                let area = h
                    .ctx
                    .memory(|m| m.area_rect(Id::new(WINDOW_ID)))
                    .expect("the Messages window");
                assert!(
                    screen.contains_rect(area),
                    "{tag}: window {area:?} inside the screen"
                );
                assert!(
                    area.bottom() <= r.top() + 0.5,
                    "{tag}: window {area:?} above the status bar (count at {r:?})"
                );
                let row = h
                    .query_all_by_label_contains("Fillet1 does not build")
                    .map(|n| n.rect())
                    .find(|r| area.contains(r.center()));
                assert!(row.is_some(), "{tag}: the row in the window");
                assert!(
                    h.query_all_by_label_contains("The radius (15 mm) is probably larger")
                        .any(|n| area.contains(n.rect().center())),
                    "{tag}: the tree's words in the row"
                );
            }
        }
    }
}

#[test]
fn problems_go_by_themselves_when_put_right_and_are_listed_errors_first_in_tree_order() {
    let mut h = window(Layout::Classic, 1600.0, 900.0, 1.0);
    set_error(&mut h, 3, Some("Shell: the wall is too thick"));
    set_error(&mut h, 1, Some("Extrude: distance must be positive"));
    h.run_steps(10);
    let titles: Vec<String> = h
        .state()
        .shell
        .msgs
        .problems()
        .iter()
        .map(|p| p.report.title.clone())
        .collect();
    assert_eq!(titles, ["Extrude1 does not build", "Shell1 does not build"]);
    assert!(h.query_by_label("2 errors").is_some());
    assert_eq!(
        h.state().shell.msgs.toasts().len(),
        1,
        "one card for one change"
    );
    // put right: the count, the list and the card go (no one closes anything)
    set_error(&mut h, 3, None);
    set_error(&mut h, 1, None);
    h.run_steps(12);
    assert!(h.state().shell.msgs.problems().is_empty());
    assert!(h.query_by_label("2 errors").is_none() && h.query_by_label("1 error").is_none());
    assert!(h.state().shell.msgs.toasts().is_empty(), "the card went");
    // the history still says it, as solved
    let first = h
        .state()
        .shell
        .msgs
        .history()
        .find(|m| !m.problems.is_empty());
    assert!(first.is_some_and(|m| m.solved.is_some()));
    // a suppressed feature is not built: no problem
    set_error(&mut h, 2, Some(FILLET));
    h.state_mut().shell.docs[0].features[1].suppressed = true;
    h.run_steps(10);
    assert!(h.state().shell.msgs.problems().is_empty());
}

#[test]
fn the_card_shows_a_show_link_offers_no_fix_that_cannot_work_and_closing_it_keeps_the_problem() {
    for layout in [Layout::Classic, Layout::Floating] {
        for (w, hh) in SIZES {
            let mut h = window(layout, w, hh, 1.0);
            set_error(&mut h, 2, Some(FILLET));
            h.run_steps(10);
            let t = toast_area(&h).expect("a card");
            let show = h
                .query_all_by_role_and_label(Role::Link, "Show")
                .map(|n| n.rect())
                .find(|r| t.contains(r.center()))
                .expect("a Show link on the card");
            // no session: Edit feature cannot work, so it is not there
            assert!(
                h.query_by_label("Edit feature").is_none(),
                "{layout:?} {w}: no fix that cannot work"
            );
            click(&mut h, show.center());
            assert_eq!(
                h.state().shell.docs[0].selected_feature,
                Some(2),
                "{layout:?} {w}: Show chose the feature in the tree"
            );
            // closing the card loses nothing
            let close = h
                .query_all_by_role_and_label(Role::Button, "Close")
                .map(|n| n.rect())
                .find(|r| t.contains(r.center()))
                .unwrap();
            click(&mut h, close.center());
            assert!(h.state().shell.msgs.toasts().is_empty());
            assert_eq!(h.state().shell.msgs.counts(), (1, 0));
            assert!(h.query_by_label("1 error").is_some());
        }
    }
}

#[test]
fn an_error_card_is_an_assertive_live_region_and_the_status_line_a_polite_one() {
    use egui::accesskit::Live;
    let mut h = window(Layout::Classic, 1280.0, 720.0, 1.0);
    set_error(&mut h, 2, Some(FILLET));
    h.run_steps(10);
    let card = h
        .query_all_by_label_contains("Error: Fillet1 does not build")
        .next()
        .expect("the card's node");
    assert_eq!(card.accesskit_node().live(), Live::Assertive);
    let status = h.state().shell.status.clone();
    let line = h
        .query_all_by_label(&status)
        .max_by(|a, b| a.rect().bottom().total_cmp(&b.rect().bottom()))
        .expect("the status line");
    assert_eq!(line.accesskit_node().live(), Live::Polite);
    // a warning card is polite
    h.state_mut().shell.notify(
        sf_gui::messages::Severity::Warning,
        "Mirror: nothing was mirrored",
    );
    h.run_steps(3);
    let w = h
        .query_all_by_label_contains("Warning: Mirror: nothing was mirrored")
        .next()
        .expect("the warning card");
    assert_eq!(w.accesskit_node().live(), Live::Polite);
}

#[test]
fn a_problem_that_flickers_during_a_drag_never_flashes_a_card_or_a_count() {
    let mut h = window(Layout::Classic, 1280.0, 720.0, 1.0);
    for i in 0..60 {
        let on = i % 4 < 2; // on for 0.1 s, off for 0.1 s
        set_error(&mut h, 2, on.then_some(FILLET));
        h.step();
        assert!(toast_area(&h).is_none(), "step {i}: no card");
        assert!(h.query_by_label("1 error").is_none(), "step {i}: no count");
    }
    // while the pointer is held down nothing comes up, and one card after the release
    let mid = h.state().shell.central.center();
    h.hover_at(mid);
    h.step();
    h.drag_at(mid);
    set_error(&mut h, 2, Some(FILLET));
    for _ in 0..20 {
        h.step();
        assert!(h.state().shell.msgs.toasts().is_empty(), "held: no card");
    }
    assert!(h.query_by_label("1 error").is_some(), "counted while held");
    h.drop_at(mid);
    h.run_steps(4);
    assert_eq!(h.state().shell.msgs.toasts().len(), 1, "one card after it");
}

#[test]
fn the_tree_menu_shows_the_problem_and_history_keeps_what_was_said() {
    let mut h = window(Layout::Classic, 1600.0, 900.0, 1.0);
    set_error(&mut h, 2, Some(FILLET));
    h.run_steps(10);
    h.state_mut().shell.show_feature_problem(0, 2);
    h.run_steps(3);
    let s = &h.state().shell;
    assert!(s.msgs.open && s.msgs.view == View::Problems);
    let id = s.msgs.problems()[0].id;
    assert_eq!(s.msgs.focus, Some(id), "the row is the chosen one");
    // History: what the card said, newest first, with Copy and Clear
    let hist = h
        .query_by_role_and_label(Role::RadioButton, "History")
        .unwrap()
        .rect();
    click(&mut h, hist.center());
    assert_eq!(h.state().shell.msgs.view, View::History);
    assert!(h.query_by_role_and_label(Role::Button, "Copy").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Clear").is_some());
    assert!(
        h.query_all_by_label_contains("Fillet1 does not build")
            .next()
            .is_some()
    );
}

// --------------------------------------------------------------------- the sketch's list

/// A sketch of two lines (an open corner) with two lengths on the first line that cannot both
/// hold, as `sketch.info` would say it.
fn conflicting_sketch() -> SketchView {
    SketchView::from_info(&json!({
        "sketch": 7, "name": "Sketch1",
        "plane": {"name": "XY", "origin": [0, 0, 0], "normal": [0, 0, 1], "x_direction": [1, 0, 0]},
        "points": [
            {"id": 1, "at": [0.0, 0.0]}, {"id": 2, "at": [10.0, 0.0]}, {"id": 3, "at": [10.0, 5.0]},
        ],
        "entities": [
            {"id": 4, "kind": "line", "points": [1, 2]}, {"id": 5, "kind": "line", "points": [2, 3]},
        ],
        "constraints": [
            {"id": 6, "kind": "distance", "points": [1, 2], "entities": [], "name": "d1", "value": 12.0,
             "conflicting": true, "description": "d1: distance 12 mm (point 1 and point 2)"},
            {"id": 8, "kind": "distance", "points": [1, 2], "entities": [], "name": "d2", "value": 20.0,
             "conflicting": true, "description": "d2: distance 20 mm (point 1 and point 2)"},
        ],
        "status": {
            "degrees_of_freedom": 2, "fully_constrained": false, "solved": false,
            "message": "over-constrained or inconsistent", "conflicting_constraints": [6, 8],
            "conflicts": [
                {"constraint": 6, "name": "d1", "description": "d1: distance 12 mm (point 1 and point 2)"},
                {"constraint": 8, "name": "d2", "description": "d2: distance 20 mm (point 1 and point 2)"},
            ],
            "redundant": [], "free_points": [], "free_radii": [],
        },
        "open_ends": [
            {"point": 1, "curve": 4, "at": [0.0, 0.0], "nearest": 3, "gap": 11.180339887},
            {"point": 3, "curve": 5, "at": [10.0, 5.0], "nearest": 1, "gap": 11.180339887},
        ],
    }))
    .expect("a sketch view")
}

fn sketching(layout: Layout, w: f32, hh: f32) -> Harness<'static, App> {
    let mut h = window(layout, w, hh, 1.0);
    {
        let s = &mut h.state_mut().shell;
        s.docs[0].features.push(sf_bridge::FeatureRow {
            kind: "sketch".into(),
            ..feature(7, "Sketch1", None)
        });
        let mut e = SketchEdit::new(0, 7);
        e.view = Some(conflicting_sketch());
        e.dirty = false;
        s.sketch = Some(e);
        s.ribbon_tab = sf_gui::ribbon::tabs_now(false, true)
            .iter()
            .position(|t| *t == "Sketch")
            .unwrap_or(0);
    }
    h.run_steps(10);
    h
}

#[test]
fn the_sketch_lists_its_conflicts_and_loose_ends_and_a_click_selects_them() {
    let rows = sf_gui::sketchproblems::items(&conflicting_sketch());
    let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "d1 conflicts with the others",
            "d2 conflicts with the others",
            "Loose end at (0, 0)",
            "Loose end at (10, 5)",
        ]
    );
    assert!(
        rows[2].text.contains("11.18 mm away, at (10, 5)"),
        "{}",
        rows[2].text
    );
    for layout in [Layout::Classic, Layout::Floating] {
        for (w, hh) in SIZES {
            let tag = format!("{layout:?} {w}x{hh}");
            let mut h = sketching(layout, w, hh);
            // the sketch's own problem: counted, one card, named by its dimensions
            let p = h.state().shell.msgs.problems();
            assert_eq!(p.len(), 1, "{tag}");
            assert_eq!(p[0].report.title, "Sketch1 not solved");
            assert!(
                p[0].report
                    .text
                    .starts_with("d1 and d2 conflict with the others")
            );
            assert!(h.query_by_label("1 warning").is_some(), "{tag}");
            // the badge's button opens the list
            let b = h
                .query_by_label("Sketch problems")
                .unwrap_or_else(|| panic!("{tag}: the badge button"))
                .rect();
            click(&mut h, b.center());
            assert_eq!(h.state().shell.msgs.sketch_list, Some(7), "{tag}");
            let area = h
                .ctx
                .memory(|m| m.area_rect(Id::new(sf_gui::sketchproblems::WINDOW_ID)))
                .expect("the list window");
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, hh));
            assert!(screen.contains_rect(area), "{tag}: {area:?}");
            // a click on the loose end selects its point and brings it to the middle
            let row = h
                .query_all_by_label_contains("Loose end at (10, 5)")
                .map(|n| n.rect())
                .find(|r| area.contains(r.center()))
                .unwrap_or_else(|| {
                    let all: Vec<Rect> = h
                        .query_all_by_label_contains("Loose end at (10, 5)")
                        .map(|n| n.rect())
                        .collect();
                    panic!("{tag}: the row in the window {area:?}: {all:?}")
                });
            click(&mut h, row.center());
            let e = h.state().shell.sketch.as_ref().unwrap();
            assert_eq!(e.selection, vec![Pick::Point(3)], "{tag}");
            assert_eq!(e.cam.centre, [10.0, 5.0]);
            // Next goes round to the first; Previous back to the last
            let next = h
                .query_by_role_and_label(Role::Button, "Next")
                .unwrap()
                .rect();
            click(&mut h, next.center());
            assert_eq!(
                h.state().shell.msgs.sketch_at,
                0,
                "{tag}: round to the first"
            );
            let e = h.state().shell.sketch.as_ref().unwrap();
            assert_eq!(
                e.selection,
                vec![Pick::Point(1), Pick::Point(2)],
                "{tag}: d1's points"
            );
            let prev = h
                .query_by_role_and_label(Role::Button, "Previous")
                .unwrap()
                .rect();
            click(&mut h, prev.center());
            assert_eq!(h.state().shell.msgs.sketch_at, 3);
            // solved: the problem, its card and the conflict rows go by themselves
            {
                let e = h.state_mut().shell.sketch.as_mut().unwrap();
                let v = e.view.as_mut().unwrap();
                v.conflicts.clear();
                v.conflicting.clear();
                v.solved = true;
            }
            h.run_steps(12);
            assert!(h.state().shell.msgs.problems().is_empty(), "{tag}");
            assert!(h.state().shell.msgs.toasts().is_empty(), "{tag}: card gone");
            assert!(
                h.query_all_by_label_contains("conflicts with the others")
                    .next()
                    .is_none()
            );
            assert!(
                h.query_all_by_label_contains("Loose end at (0, 0)")
                    .next()
                    .is_some(),
                "{tag}: the loose ends stay"
            );
        }
    }
}

#[test]
fn the_sketch_cards_show_opens_the_sketch_list() {
    let mut h = sketching(Layout::Classic, 1280.0, 720.0);
    let t = toast_area(&h).expect("a card for the sketch");
    let show = h
        .query_all_by_role_and_label(Role::Link, "Show")
        .map(|n| n.rect())
        .find(|r| t.contains(r.center()))
        .unwrap();
    // no session: nothing to undo, so no Undo button
    assert!(
        h.query_all_by_role_and_label(Role::Button, "Undo")
            .all(|n| !t.contains(n.rect().center()))
    );
    click(&mut h, show.center());
    assert_eq!(h.state().shell.msgs.sketch_list, Some(7));
}

#[test]
fn the_fix_button_and_the_chosen_row_keep_their_text_readable_in_every_look() {
    use sf_gui::crisp::{contrast, over};
    use sf_gui::theme::{Look, Tokens};
    for look in Look::ALL {
        for dark in [false, true] {
            let t = Tokens::of_dark(look, dark);
            // the fix button and a chosen row: the text colour on accent_soft over the card
            let ground = over(t.accent_soft, t.overlay);
            let r = contrast(t.text, ground);
            assert!(
                r >= 4.5,
                "{look:?} dark={dark}: text on accent_soft {r:.2}:1"
            );
        }
    }
}
