#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A file with rules and code features (the stair railing example) opened in the window: after
//! the person presses "Allow the rules" the code runs and the view shows the stair at once, with
//! no closing and opening again. A real pointer click on the button; the oracle is the sizes the
//! example's own parameters say, computed here and not read from the program.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

#[test]
fn allowing_the_rules_of_the_stair_railing_shows_the_stair() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/railing/Stair Railing.sforge");
    let file = file.canonicalize().unwrap();
    let mut h = window();
    h.state_mut().shell.open_path(file.to_str().unwrap());
    settle(&mut h, "the question", |a| a.shell.trust.is_some());
    h.run_steps(3);
    // the status line and the warning signs speak to a person: no command names, no flags
    let status = h.state().shell.status.clone();
    assert!(
        status.contains("Allow the rules") && status.contains("allow"),
        "the status line says what to do: {status}"
    );
    for bad in [
        "script.allow",
        "--allow-scripts",
        "doc1",
        "document.open",
        "server",
    ] {
        assert!(
            !status.contains(bad),
            "developer words ({bad}) in: {status}"
        );
    }
    // the answer to the opening (which brings the question) and the session's picture of the
    // opened file (which brings the tree with its warning signs) come by two ways: on a busy
    // machine the picture is later, so wait for the opened document's features.
    // No mutation check: the wait only changes the outcome when the picture comes after the
    // frames that follow the answer, which depends on machine load; without the wait the test is
    // green on an idle machine, so no deterministic mutation turns it red.
    settle(&mut h, "the opened file in the tree", |a| {
        a.shell.docs.last().is_some_and(|d| {
            d.title.contains("Stair Railing") && d.features.iter().any(|f| f.error.is_some())
        })
    });
    h.run_steps(3);
    let signs: Vec<String> = h
        .get_all_by_label_contains("does not build")
        .map(|n| n.accesskit_node().label().unwrap_or_default().to_owned())
        .collect();
    assert!(!signs.is_empty(), "the stair carries a warning sign");
    for t in &signs {
        for bad in ["script.allow", "--allow-scripts", "this document"] {
            assert!(!t.contains(bad), "developer words ({bad}) in: {t}");
        }
        assert!(t.contains("Allow the rules"), "{t}");
    }
    // before the person says yes the code has not run: nothing to see
    let i = h.state().shell.docs.len() - 1;
    assert!(
        h.state().shell.docs[i].bodies.is_empty(),
        "the code does not run before it is allowed"
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Allow the rules")
        .click();
    settle(&mut h, "the allowing", |a| a.shell.trust.is_none());
    // the view follows without anything else being done
    settle(&mut h, "the stair in the view", |a| {
        !a.shell.docs[a.shell.docs.len() - 1].bodies.is_empty()
    });
    let doc = &h.state().shell.docs[i];
    let (lo, hi) = doc.bounds.expect("the view has a size");
    // a stair is taller than a metre and longer than a metre (the example is in millimetres)
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    assert!(
        size.iter().cloned().fold(0.0, f64::max) > 1000.0,
        "the stair fills the view: {size:?}"
    );
    // and the tree no longer carries warning signs on the code features
    assert!(
        !doc.features.is_empty() && doc.features.iter().all(|f| f.error.is_none()),
        "no warning sign is left on the stair or the railing"
    );
}

#[test]
fn other_messages_about_scripts_that_wait_are_in_plain_words() {
    use serde_json::json;
    for (name, text) in [
        (
            "rule.run",
            "doc2 came from a file, and its scripts do not run until it is allowed.",
        ),
        (
            "part.rebuild",
            "Stair is code, and code does not run until this document is allowed (script.allow, or start the server with --allow-scripts).",
        ),
    ] {
        let said =
            sf_gui::actions::said(name, &json!({"ok": true, "result": {}, "warnings": [text]}));
        for bad in [
            "script.allow",
            "--allow-scripts",
            "doc2",
            "scripts",
            "code does not run",
            "this document",
        ] {
            assert!(!said.contains(bad), "developer words ({bad}) in: {said}");
        }
        assert!(said.contains("Allow the rules"), "{said}");
    }
    // an ordinary warning is left as it is, after what was done in plain words (no command name)
    let said = sf_gui::actions::said(
        "part.rebuild",
        &json!({"ok": true, "result": {}, "warnings": ["The fillet is thin."]}),
    );
    assert!(said.contains("The fillet is thin."), "{said}");
    assert!(!said.contains("part.rebuild"), "{said}");
    assert!(
        !said.starts_with("Could not"),
        "a warning is not a failure: {said}"
    );
}
