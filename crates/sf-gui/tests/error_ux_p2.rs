#![allow(clippy::unwrap_used, clippy::expect_used)]
//! P2 error UX in the window (`docs/RESEARCH-ERROR-UX.md` section 4 items 9 and 10,
//! `docs/STUDY-MODELLING-ERRORS.md` section 5): the problems of a feature with their catalogue
//! words (a fillet that does not fit, a reference the rebuild guessed, a change that stopped a
//! later feature), a command that crashed with a report to copy, the pop-up setting, "Ignore"
//! with Stop ignoring, and the question about a dimension that would over-constrain the sketch.
//! No session: features are rows of the document's list, answers are given to `Shell::answered`
//! as the session would send them. Oracles: the accessibility tree, the shell's own state.

use eframe::egui::{self, Id, accesskit::Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::messages::{Popup, Severity, Subject, View, WINDOW_ID};
use sf_gui::overconstrain::IfOver;
use sf_gui::shell::Shell;
use sf_gui::sketchui::SketchEdit;
use sf_gui::theme::Layout;
use sf_part::problems;

fn feature(id: i64, name: &str, error: Option<&str>) -> sf_bridge::FeatureRow {
    sf_bridge::FeatureRow {
        id,
        kind: "fillet".into(),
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

fn window(layout: Layout) -> Harness<'static, App> {
    let mut d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    d.features = vec![
        feature(1, "Box1", None),
        feature(2, "Fillet1", None),
        feature(3, "Plane1", None),
    ];
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 720.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
}

/// Click the button `label` that lies inside the area `area` (the Messages window, the cards).
fn click_in(h: &mut Harness<'static, App>, area: &str, label: &str) {
    let a = h
        .ctx
        .memory(|m| m.area_rect(Id::new(area)))
        .unwrap_or_else(|| panic!("the area {area}"));
    let r = h
        .query_all_by_role_and_label(Role::Button, label)
        .map(|n| n.rect())
        .find(|r| a.contains(r.center()))
        .unwrap_or_else(|| panic!("a {label} button in {area}"));
    click(h, r.center());
}

const FILLET: &str = "Fillet: fillet failed - radius 15.000 is probably too large";

#[test]
fn a_fillet_that_does_not_fit_is_listed_with_its_code_and_plain_words() {
    let mut h = window(Layout::Classic);
    h.state_mut().shell.docs[0].features[1].error = Some(FILLET.into());
    h.run_steps(10);
    let s = &h.state().shell;
    let p = s.msgs.problems();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].report.key.code, problems::FILLET_TOO_LARGE);
    assert_eq!(p[0].report.title, "Fillet1 does not build");
    assert!(
        p[0].report
            .text
            .starts_with("The radius (15 mm) is probably larger"),
        "{}",
        p[0].report.text
    );
    // the card says the same words
    assert!(
        h.query_all_by_label_contains("Error: Fillet1 does not build. The radius (15 mm)")
            .next()
            .is_some()
    );
    // (the tree row's tip uses the same `error_words`: tests/tree.rs reads it with a session)
}

#[test]
fn a_guessed_reference_is_a_warning_that_can_be_ignored_and_brought_back() {
    let mut h = window(Layout::Classic);
    h.state_mut().shell.docs[0].features[2].notes = vec![problems::Note {
        code: problems::REFS_FALLBACK,
        text: "It could not find its original face and used another one. Check the result, or \
               pick the face again."
            .into(),
    }];
    h.run_steps(10);
    assert_eq!(h.state().shell.msgs.counts(), (0, 1));
    let p = h.state().shell.msgs.problems()[0].report.clone();
    assert_eq!(p.key.code, problems::REFS_FALLBACK);
    assert_eq!(p.title, "Plane1 guessed a reference");
    assert!(h.query_by_label("1 warning").is_some());
    // open Problems and ignore it
    {
        let s = &mut h.state_mut().shell;
        s.msgs.open = true;
        s.msgs.view = View::Problems;
    }
    h.run_steps(4);
    click_in(&mut h, WINDOW_ID, "Ignore");
    let s = &h.state().shell;
    assert_eq!(s.msgs.counts(), (0, 0), "not counted");
    assert!(
        s.msgs
            .toasts()
            .iter()
            .all(|t| s.msgs.card_problems(t).is_empty())
    );
    assert_eq!(s.msgs.ignored().len(), 1);
    assert!(h.query_by_label("1 warning").is_none());
    assert!(
        h.query_all_by_label_contains("Ignored (1)")
            .next()
            .is_some(),
        "listed under Ignored"
    );
    // the way back
    click_in(&mut h, WINDOW_ID, "Stop ignoring");
    h.run_steps(4);
    assert_eq!(h.state().shell.msgs.counts(), (0, 1));
    assert!(h.state().shell.msgs.ignored().is_empty());
}

#[test]
fn the_popup_setting_keeps_cards_back_but_not_the_count() {
    for (popup, carded) in [
        (Popup::ErrorsAndWarnings, true),
        (Popup::ErrorsOnly, true),
        (Popup::Quiet, false),
    ] {
        let mut h = window(Layout::Floating);
        h.state_mut().shell.msgs.popup = popup;
        h.state_mut().shell.docs[0].features[1].error = Some(FILLET.into());
        h.run_steps(10);
        let s = &h.state().shell;
        assert_eq!(s.msgs.counts(), (1, 0), "{popup:?}: counted");
        assert_eq!(!s.msgs.toasts().is_empty(), carded, "{popup:?}: error card");
        let area = h.ctx.memory(|m| m.area_rect(Id::new("norse-toasts")));
        assert_eq!(area.is_some(), carded, "{popup:?}: cards drawn");
    }
    // a warning with "errors only": counted, no card
    let mut h = window(Layout::Classic);
    h.state_mut().shell.msgs.popup = Popup::ErrorsOnly;
    h.state_mut().shell.docs[0].features[2].notes = vec![problems::Note {
        code: problems::REFS_PARTIAL,
        text: "2 edge(s) could not be found and were left out.".into(),
    }];
    h.run_steps(10);
    assert_eq!(h.state().shell.msgs.counts(), (0, 1));
    assert!(h.state().shell.msgs.toasts().is_empty());
    // the setting is in Settings > Messages, kept in the settings file
    let s = h.state().shell.settings();
    assert_eq!(s.popup, Popup::ErrorsOnly);
    assert!(sf_gui::settings::SECTIONS.contains(&"Messages"));
}

#[test]
fn a_crash_is_an_error_card_with_copy_details_and_a_dismiss_in_problems() {
    let mut h = window(Layout::Classic);
    h.state_mut().shell.answered(
        "feature.add_fillet",
        &json!({"ok": false, "error": {
            "code": "internal_error",
            "message": "`feature.add_fillet` crashed.",
            "hint": "This is a bug in Norse ParaCAD. The document is as it was before the command.",
            "details": {"command": "feature.add_fillet", "args": {"radius": 3}, "panic": "boom"}
        }}),
    );
    h.run_steps(10);
    let s = &h.state().shell;
    let p = s.msgs.problems();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].report.key.code, problems::INTERNAL_CRASH);
    assert!(matches!(p[0].report.key.subject, Subject::Command(_)));
    assert_eq!(p[0].report.severity, Severity::Error);
    let details = s
        .msgs
        .details
        .get(&p[0].report.key)
        .expect("a report to copy");
    assert!(
        details.contains("Command: feature.add_fillet")
            && details.contains("\"radius\":3")
            && details.contains("Panic: boom"),
        "{details}"
    );
    // the card offers Copy details (it always works: no session needed)
    assert!(
        h.query_all_by_role_and_label(Role::Button, "Copy details")
            .next()
            .is_some(),
        "Copy details on the card"
    );
    click_in(&mut h, "norse-toasts", "Copy details");
    assert_eq!(h.state().shell.status, "Copied the details of the problem");
    // Problems: Dismiss takes it away
    {
        let s = &mut h.state_mut().shell;
        s.msgs.open = true;
        s.msgs.view = View::Problems;
    }
    h.run_steps(4);
    click_in(&mut h, WINDOW_ID, "Dismiss");
    h.run_steps(10);
    assert_eq!(h.state().shell.msgs.counts(), (0, 0));
}

#[test]
fn a_feature_a_change_stopped_from_building_says_which_change() {
    let mut h = window(Layout::Classic);
    let doc = sf_gui::messages::problem_doc(&h.state().shell.docs[0]);
    h.state_mut().shell.answered(
        "feature.update",
        &json!({"ok": true, "warnings": ["The change to Box1 stopped Fillet1 from building: ..."],
                "result": {"feature": 1, "built": true, "broke_later": [{
                    "feature": 2, "name": "Fillet1", "doc": doc, "changed": "Box1",
                    "code": problems::FILLET_TOO_LARGE, "message": FILLET}]}}),
    );
    h.state_mut().shell.docs[0].features[1].error = Some(FILLET.into());
    h.run_steps(10);
    let s = &h.state().shell;
    let p = s.msgs.problems();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].report.key.code, problems::BROKE_LATER);
    assert_eq!(p[0].report.title, "Fillet1 no longer builds");
    assert!(
        p[0].report
            .text
            .starts_with("The change to Box1 stopped it from building. The radius (15 mm)"),
        "{}",
        p[0].report.text
    );
    // one card for the change: the command's card took the problem
    assert_eq!(s.msgs.toasts().len(), 1);
    assert_eq!(s.msgs.card_problems(s.msgs.toasts()[0]).len(), 1);
    // it builds again: the problem goes, and the change is forgotten
    h.state_mut().shell.docs[0].features[1].error = None;
    h.run_steps(20);
    assert_eq!(h.state().shell.msgs.counts(), (0, 0));
    assert!(h.state().shell.msgs.broke_later.is_empty());
}

/// A sketch open in the editor (the sketch is feature 7 of the document).
fn with_sketch(h: &mut Harness<'static, App>) {
    let s = &mut h.state_mut().shell;
    s.docs[0].features.push(sf_bridge::FeatureRow {
        kind: "sketch".into(),
        ..feature(7, "Sketch1", None)
    });
    let mut e = SketchEdit::new(0, 7);
    e.dirty = false;
    s.sketch = Some(e);
}

fn over_answer() -> serde_json::Value {
    json!({"ok": false, "error": {
        "code": "would_over_constrain",
        "message": "This dimension would over-constrain the sketch: it repeats or fights d1.",
        "details": {"others": ["d1"]}
    }})
}

#[test]
fn an_over_constraining_dimension_asks_what_it_becomes() {
    for (button, sent) in [
        ("Make it a reference", Some("reference")),
        ("Keep it driving", Some("replace")),
        ("Cancel", None),
    ] {
        let mut h = window(Layout::Classic);
        with_sketch(&mut h);
        {
            let s = &mut h.state_mut().shell;
            s.sketch_if_over = IfOver::Ask;
            let mut args = json!({"sketch": 7, "kind": "distance", "points": [1, 2], "value": 70});
            sf_gui::overconstrain::mark_args(&mut args, s.sketch_if_over);
            assert_eq!(args["if_over"], "ask");
            let e = s.sketch.as_mut().unwrap();
            e.dim.over_sent = Some(args);
            s.answered("sketch.constrain", &over_answer());
        }
        h.run_steps(6);
        let s = &h.state().shell;
        assert!(
            s.sketch.as_ref().unwrap().dim.over_ask.is_some(),
            "the question is open"
        );
        assert_ne!(
            s.msgs.latest().map(|m| m.severity),
            Some(Severity::Error),
            "it is a question, not an error"
        );
        let area = h
            .ctx
            .memory(|m| m.area_rect(Id::new(sf_gui::overconstrain::WINDOW_ID)))
            .expect("the window");
        assert!(h.ctx.content_rect().contains_rect(area));
        assert!(
            h.query_all_by_label_contains("repeats or fights d1")
                .next()
                .is_some()
        );
        click_in(&mut h, sf_gui::overconstrain::WINDOW_ID, button);
        let e = h.state().shell.sketch.as_ref().unwrap();
        assert!(e.dim.over_ask.is_none(), "{button}: the question closed");
        let queued: Vec<_> = e
            .queue
            .iter()
            .filter(|(n, _)| n == "sketch.constrain")
            .collect();
        match sent {
            Some(word) => {
                assert_eq!(queued.len(), 1, "{button}: sent again");
                assert_eq!(queued[0].1["if_over"], word, "{button}");
                assert_eq!(queued[0].1["value"], json!(70));
            }
            None => assert!(queued.is_empty(), "{button}: nothing sent"),
        }
    }
}

#[test]
fn the_default_makes_it_a_reference_without_asking_and_keep_driving_says_what_it_replaced() {
    let mut args = json!({"reference_if_over": true});
    sf_gui::overconstrain::mark_args(&mut args, IfOver::default());
    assert_eq!(args["if_over"], "reference");
    assert!(args.get("reference_if_over").is_none());
    let said = sf_gui::actions::said(
        "sketch.constrain",
        &json!({"ok": true, "result": {"name": "d3", "driving": true, "replaced": ["d1"]}}),
    );
    assert_eq!(
        said,
        "d3 drives the sketch; it took the place of d1 (Undo brings it back)."
    );
    // an answer that is not a question is said as before
    let mut h = window(Layout::Classic);
    with_sketch(&mut h);
    h.state_mut()
        .shell
        .answered("sketch.constrain", &over_answer());
    assert!(
        h.state()
            .shell
            .sketch
            .as_ref()
            .unwrap()
            .dim
            .over_ask
            .is_none(),
        "no question for a dimension that was not sent to be asked about"
    );
}
