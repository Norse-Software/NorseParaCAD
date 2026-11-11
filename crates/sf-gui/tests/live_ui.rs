#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The window's side of a shared session, through the test harness and the accessibility tree:
//! a request that waits for the person with its buttons and its banner, stop, the level, and a
//! history that says who did what and that the person can undo from.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::{CommandInfo, WriteLevel};

static N: AtomicUsize = AtomicUsize::new(0);

fn window(level: WriteLevel) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    // a socket's path must be short
    let run = std::path::PathBuf::from(format!("/tmp/sfrun-ui-{}-{n}", std::process::id()));
    let project = std::env::temp_dir().join(format!("sf-live-ui-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut plate = Doc::new("Plate.pdat", Kind::Part, vec![], vec![]);
    plate.session = true;
    let mut shell = Shell::new(vec![plate]);
    shell.live = Some(Live::start(Some(project), Some(run), level, true));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // the first scene comes from another thread
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    h
}

/// Step the window until `ok`, giving the session's threads time between steps.
fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(10), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn the_agent_asks(
    h: &Harness<'static, App>,
    who: &str,
    command: &str,
    destructive: bool,
) -> std::sync::mpsc::Receiver<Result<(), String>> {
    let gate = h.state().shell.live.as_ref().unwrap().gate.clone();
    let (who, command) = (who.to_owned(), command.to_owned());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let info = CommandInfo {
            name: command,
            kind: "write".into(),
            destructive,
            writes_files: false,
        };
        let r = rt.block_on(gate.admit(&who, &info, &json!({"name": "height"})));
        let _ = tx.send(
            r.map(|p| p.finish(true))
                .map_err(|e| e["error"]["code"].as_str().unwrap().to_owned()),
        );
    });
    rx
}

#[test]
fn a_request_waits_for_the_person_with_a_banner_and_two_buttons() {
    let mut h = window(WriteLevel::AskAlways);
    h.run_steps(4);
    assert!(
        h.query_by_label_contains("Agent is writing").is_none(),
        "no banner while nothing happens"
    );
    let answer = the_agent_asks(&h, "agent#9", "param.remove", true);
    settle(&mut h, "the request to show", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    h.get_by_label("agent#9 wants to run param.remove");
    h.get_by_label_contains("Agent is writing: waiting for you to allow param.remove");
    assert!(answer.try_recv().is_err(), "the agent waits");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Allow param.remove")
        .click();
    h.run_steps(4);
    assert_eq!(answer.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(()));
    settle(&mut h, "the banner to go", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .gate
            .view()
            .pending
            .is_empty()
    });
    h.run_steps(4);
    assert!(
        h.query_by_label_contains("Agent is writing: waiting")
            .is_none(),
        "the banner goes when nothing waits"
    );

    // and the other button
    let answer = the_agent_asks(&h, "agent#9", "param.remove", true);
    settle(&mut h, "the request to show", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Refuse param.remove")
        .click();
    h.run_steps(4);
    assert_eq!(
        answer.recv_timeout(Duration::from_secs(5)).unwrap(),
        Err("refused_by_person".to_owned())
    );
}

#[test]
fn the_allow_button_lets_the_request_through() {
    let mut h = window(WriteLevel::AskAlways);
    let answer = the_agent_asks(&h, "agent#9", "param.remove", true);
    settle(&mut h, "the request to show", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Allow param.remove")
        .click();
    h.run_steps(4);
    assert_eq!(answer.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(()));
}

#[test]
fn stop_in_the_banner_refuses_what_waits_and_shuts_the_level_and_the_radio_opens_it_again() {
    let mut h = window(WriteLevel::AskAlways);
    let answer = the_agent_asks(&h, "agent#9", "param.set", false);
    settle(&mut h, "the request to show", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    h.get_by_label("Stop agent now").click();
    h.run_steps(4);
    assert_eq!(
        answer.recv_timeout(Duration::from_secs(5)).unwrap(),
        Err("refused_by_person".to_owned())
    );
    h.run_steps(4);
    let level = |h: &Harness<'static, App>| h.state().shell.live.as_ref().unwrap().gate.level();
    assert_eq!(level(&h), WriteLevel::Never);
    // the panel shows the level, and the person can change it back
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Ask for removals")
        .click();
    h.run_steps(4);
    assert_eq!(level(&h), WriteLevel::AskDestructive);
    // the same stop button in the panel
    h.get_by_label("Stop agent").click();
    h.run_steps(4);
    assert_eq!(level(&h), WriteLevel::Never);
}

#[test]
fn the_history_says_who_made_each_step_and_the_person_undoes_the_agents_step_with_the_button() {
    let mut h = window(WriteLevel::AskDestructive);
    let host = h.state().shell.live.as_ref().unwrap().host.clone();
    let width = |h: &Harness<'static, App>| {
        h.state()
            .shell
            .live
            .as_ref()
            .unwrap()
            .params
            .iter()
            .find(|p| p.name == "width")
            .map(|p| p.value)
    };
    assert_eq!(width(&h), Some(60.0));
    // the agent changes the width (as it would over the socket), and the window follows
    host.call_as(
        "agent#7",
        "param.set",
        json!({"name": "width", "expression": 90}),
    );
    settle(&mut h, "the new width", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 90.0)
    });
    h.run_steps(4);
    h.get_by_label_contains("agent#7: param.set");
    assert!(
        h.query_all_by_label_contains("gui: ").count() >= 3,
        "the person's own steps are there too"
    );
    // the parameter grid shows it
    assert!(h.state().shell.docs[0].bodies.len() == 1);
    // the person undoes it with the button, and the window follows again
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo last step")
        .click();
    settle(&mut h, "the old width", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 60.0)
    });
    h.run_steps(4);
    // the redo button is alive now, and takes it forward again
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Redo step")
        .click();
    settle(&mut h, "the width again", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 90.0)
    });
    // the agent's rule shows in the log of what rules said
    host.call_as("agent#7", "rule.add", json!({"name": "Proportions", "source": "params.height = params.width * 0.5;", "on_rebuild": true}));
    host.call_as(
        "agent#7",
        "param.set",
        json!({"name": "width", "expression": 100}),
    );
    settle(&mut h, "the rule's note", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .rule_log
            .iter()
            .any(|l| l.contains("rule Proportions set height"))
    });
    h.run_steps(4);
    h.get_by_label_contains("rule Proportions set height");
    // the quick-access arrow does the same as the panel's button
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the width before the rule", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 90.0)
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Redo")
        .click();
    settle(&mut h, "the width after the rule", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 100.0)
    });
    // the keyboard does the same as the buttons
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut h, "the width before the rule", |a| {
        a.shell
            .live
            .as_ref()
            .unwrap()
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 90.0)
    });
}

#[test]
fn an_agent_is_given_a_name_and_the_document_in_front_a_level_of_its_own() {
    let mut h = window(WriteLevel::AskAlways);
    let gate = h.state().shell.live.as_ref().unwrap().gate.clone();
    let id = gate.register(|| {});
    let who = format!("agent#{id}");
    h.run_steps(4);
    h.get_by_label(&who);
    // the name, with Enter
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, &format!("Name of {who}"))
        .click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, &format!("Name of {who}"))
        .type_text("Claude");
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
    assert_eq!(gate.view().agents[0].name, "Claude");
    // what it asks is asked in that name
    let answer = the_agent_asks(&h, &who, "param.set", false);
    settle(&mut h, "the request", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    h.get_by_label("Claude wants to run param.set");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Allow param.set")
        .click();
    h.run_steps(4);
    assert_eq!(answer.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(()));
    // the document in front: a level of its own, and back to the same
    let doc = h.state().shell.docs[0].id.clone().expect("a document");
    h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "This document: nothing")
        .click();
    h.run_steps(4);
    assert_eq!(gate.doc_level(&doc), Some(WriteLevel::Never));
    let blocked = the_agent_asks(&h, &who, "param.set", false);
    assert_eq!(
        blocked.recv_timeout(Duration::from_secs(5)).unwrap(),
        Err("agent_writes_off".to_owned())
    );
    h.get_by_role_and_label(
        egui::accesskit::Role::RadioButton,
        "This document follows the general level",
    )
    .click();
    h.run_steps(4);
    assert_eq!(gate.doc_level(&doc), None);
}

#[test]
fn always_allow_lets_the_same_command_through_next_time_and_the_list_takes_it_back() {
    let mut h = window(WriteLevel::AskAlways);
    let gate = h.state().shell.live.as_ref().unwrap().gate.clone();
    let answer = the_agent_asks(&h, "agent#9", "param.set", false);
    settle(&mut h, "the request", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Always allow param.set")
        .click();
    h.run_steps(4);
    assert_eq!(answer.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(()));
    h.run_steps(4);
    h.get_by_label("agent#9: param.set");
    // the same again goes through without asking
    let again = the_agent_asks(&h, "agent#9", "param.set", false);
    assert_eq!(again.recv_timeout(Duration::from_secs(5)).unwrap(), Ok(()));
    assert!(gate.view().pending.is_empty());
    // taken back from the list
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        "Stop allowing param.set for agent#9",
    )
    .click();
    h.run_steps(4);
    assert!(gate.view().always.is_empty());
    // what removes something cannot be allowed for good
    let rm = the_agent_asks(&h, "agent#9", "param.remove", true);
    settle(&mut h, "the request", |a| {
        a.shell.live.as_ref().unwrap().gate.view().pending.len() == 1
    });
    h.run_steps(4);
    use egui_kittest::kittest::NodeT;
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Always allow param.remove")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Refuse param.remove")
        .click();
    h.run_steps(4);
    assert_eq!(
        rm.recv_timeout(Duration::from_secs(5)).unwrap(),
        Err("refused_by_person".to_owned())
    );
}

#[test]
fn without_the_agent_socket_the_panel_says_so_instead_of_counting_nobody() {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-live-ui-nosock-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Plate.pdat", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        true,
    ));
    shell.want_panel = Some(sf_gui::shell::Tab::Agent);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    h.state_mut().shell.run_command("Agent panel");
    h.run_steps(5);
    h.get_by_label("No agent can connect: the program was started without the agent socket.");
    assert!(h.query_by_label_contains("connected").is_none());
}
