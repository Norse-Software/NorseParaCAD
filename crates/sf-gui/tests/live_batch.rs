#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An agent's batch at the person's window: one request that shows every step, that cannot be
//! allowed for good, and that the log tells what held.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::{CommandInfo, WriteLevel};

fn window() -> Harness<'static, App> {
    // a socket's path must be short
    let run = std::path::PathBuf::from(format!("/tmp/sfrun-ba-{}", std::process::id()));
    let project = std::env::temp_dir().join(format!("sf-live-batch-{}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut plate = Doc::new("Plate.pdat", Kind::Part, vec![], vec![]);
    plate.session = true;
    let mut shell = Shell::new(vec![plate]);
    shell.live = Some(Live::start(
        Some(project),
        Some(run),
        WriteLevel::AskAlways,
        true,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(10), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn step(name: &str, destructive: bool, input: Value) -> (CommandInfo, Value) {
    let info = CommandInfo {
        name: name.into(),
        kind: "write".into(),
        destructive,
        writes_files: false,
    };
    (info, input)
}

/// The agent asks for a batch, and the window shows it.
fn the_agent_asks(
    h: &mut Harness<'static, App>,
    steps: Vec<(CommandInfo, Value)>,
) -> std::sync::mpsc::Receiver<Result<(), String>> {
    let gate = h.state().shell.live.as_ref().unwrap().gate.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let r = rt.block_on(gate.admit_batch("agent#9", "Tidy up", &steps));
        let _ = tx.send(
            r.map(|p| p.finish(true))
                .map_err(|e| e["error"]["code"].as_str().unwrap().to_owned()),
        );
    });
    settle(h, "the request to show", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    rx
}

#[test]
fn the_person_sees_every_step_and_answers_once_for_this_batch_only() {
    let mut h = window();
    let set = |n: u32| {
        step(
            "param.set",
            false,
            json!({"name": "width", "expression": n}),
        )
    };
    let answer = the_agent_asks(
        &mut h,
        vec![
            set(61),
            set(62),
            step("param.remove", true, json!({"name": "height"})),
        ],
    );
    h.get_by_label("agent#9 wants to run commands.batch");
    h.get_by_label_contains("Agent is writing: waiting for you to allow commands.batch");
    let shown = h
        .get_by_label_contains("\"Tidy up\": 3 steps, one undo step")
        .accesskit_node()
        .value()
        .or_else(|| {
            h.get_by_label_contains("\"Tidy up\": 3 steps, one undo step")
                .accesskit_node()
                .label()
        })
        .unwrap();
    for line in [
        "0. param.set {\"name\":\"width\",\"expression\":61}",
        "1. param.set {\"name\":\"width\",\"expression\":62}",
        "2. param.remove (takes something away) {\"name\":\"height\"}",
    ] {
        assert!(shown.contains(line), "{shown}");
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Allow commands.batch")
        .click();
    h.run_steps(4);
    assert_eq!(answer.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(()));
    h.run_steps(4);
    h.get_by_label("agent#9  commands.batch  done");
    h.get_by_label("param.set x2, param.remove");

    // one that removes nothing cannot be allowed for good either: the button takes no click
    let answer = the_agent_asks(&mut h, vec![set(63)]);
    let always = egui::accesskit::Role::Button;
    let button = h.get_by_role_and_label(always, "Always allow commands.batch");
    assert!(button.accesskit_node().is_disabled());
    button.click();
    h.run_steps(4);
    assert!(answer.try_recv().is_err(), "it still waits");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Refuse commands.batch")
        .click();
    h.run_steps(4);
    assert_eq!(
        answer.recv_timeout(Duration::from_secs(5)).unwrap(),
        Err("refused_by_person".to_owned())
    );
    let gate = h.state().shell.live.as_ref().unwrap().gate.clone();
    assert!(gate.view().always.is_empty());
}
