#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The gate's finer hand: a level for one document, "always" for a command of an agent, names for
//! agents, and that stop shuts all of it.

use std::time::Duration;

use serde_json::json;
use sf_mcp::gate::{CommandInfo, Gate, Outcome, WriteLevel};

fn change(name: &str, destructive: bool) -> CommandInfo {
    CommandInfo {
        name: name.to_owned(),
        kind: "write".to_owned(),
        destructive,
        writes_files: false,
    }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// Ask, and let the person (this thread) answer when something waits; true if it went through.
fn ask(
    gate: &Gate,
    who: &str,
    info: &CommandInfo,
    input: serde_json::Value,
    answer: Option<bool>,
) -> bool {
    let g = gate.clone();
    let who2 = who.to_owned();
    let info2 = CommandInfo {
        name: info.name.clone(),
        kind: info.kind.clone(),
        destructive: info.destructive,
        writes_files: info.writes_files,
    };
    let handle = std::thread::spawn(move || {
        rt().block_on(async move { g.admit(&who2, &info2, &input).await.is_ok() })
    });
    // the person answers a request that waits
    let t = std::time::Instant::now();
    while !handle.is_finished() && t.elapsed() < Duration::from_secs(5) {
        if let Some(p) = gate.view().pending.first() {
            match answer {
                Some(true) => {
                    gate.approve(p.id);
                }
                Some(false) => {
                    gate.deny(p.id);
                }
                None => {}
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    handle.join().unwrap()
}

/// Ask, and answer "always" when it waits; true if it went through.
fn ask_and_say_always(gate: &Gate, who: &str, info: &CommandInfo) -> bool {
    let g = gate.clone();
    let (who2, i2) = (
        who.to_owned(),
        CommandInfo {
            name: info.name.clone(),
            kind: info.kind.clone(),
            destructive: info.destructive,
            writes_files: info.writes_files,
        },
    );
    let h = std::thread::spawn(move || {
        rt().block_on(async move { g.admit(&who2, &i2, &json!({})).await.is_ok() })
    });
    let t = std::time::Instant::now();
    let id = loop {
        if let Some(p) = gate.view().pending.first() {
            break p.id;
        }
        assert!(t.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(gate.approve_always(id));
    h.join().unwrap()
}

#[test]
fn a_document_can_have_a_level_of_its_own_above_or_below_the_general_one() {
    let gate = Gate::new(WriteLevel::AskAlways);
    gate.set_timeout(Duration::from_millis(300));
    let c = change("feature.add_primitive", false);
    // the general level asks, and nobody answers: refused in time
    assert!(!ask(&gate, "agent#1", &c, json!({"doc": "doc1"}), None));
    // doc1 is the agent's to change; doc2 stays shut
    gate.set_doc_level("doc1", Some(WriteLevel::AskDestructive));
    gate.set_doc_level("doc2", Some(WriteLevel::Never));
    assert!(
        ask(&gate, "agent#1", &c, json!({"doc": "doc1"}), None),
        "let through at once"
    );
    assert!(!ask(&gate, "agent#1", &c, json!({"doc": "doc2"}), None));
    assert!(
        gate.view()
            .log
            .iter()
            .any(|e| e.outcome == Outcome::Blocked)
    );
    // a command with no doc acts on the one in front
    gate.set_active_doc(Some("doc1"));
    assert!(ask(&gate, "agent#1", &c, json!({}), None));
    gate.set_active_doc(Some("doc2"));
    assert!(!ask(&gate, "agent#1", &c, json!({}), None));
    // back to following the general level
    gate.set_doc_level("doc2", None);
    assert_eq!(gate.doc_level("doc2"), None);
    assert!(
        ask(&gate, "agent#1", &c, json!({"doc": "doc2"}), Some(true)),
        "asked, and allowed"
    );
    // what removes something still asks where the level lets the rest through
    let rm = change("feature.remove", true);
    assert!(!ask(&gate, "agent#1", &rm, json!({"doc": "doc1"}), None));
    assert!(ask(
        &gate,
        "agent#1",
        &rm,
        json!({"doc": "doc1"}),
        Some(true)
    ));
}

#[test]
fn always_lets_one_command_of_one_agent_through_but_never_what_removes_something() {
    let gate = Gate::new(WriteLevel::AskAlways);
    gate.set_timeout(Duration::from_millis(300));
    let c = change("feature.add_primitive", false);
    // the first time it asks, and the person says "always"
    assert!(ask_and_say_always(&gate, "agent#1", &c));
    assert_eq!(
        gate.view().always,
        vec![("agent#1".to_owned(), "feature.add_primitive".to_owned())]
    );
    // the same command by the same agent goes straight through; another agent, another command, ask
    assert!(ask(&gate, "agent#1", &c, json!({}), None));
    assert!(!ask(&gate, "agent#2", &c, json!({}), None));
    assert!(!ask(
        &gate,
        "agent#1",
        &change("feature.suppress", false),
        json!({}),
        None
    ));
    // a command that removes something is never remembered
    let rm = change("feature.remove", true);
    assert!(ask_and_say_always(&gate, "agent#1", &rm));
    assert_eq!(gate.view().always.len(), 1, "removals are not remembered");
    assert!(!ask(&gate, "agent#1", &rm, json!({}), None));
    // nor is one that writes a file somewhere: it may be said, but it always asks again
    let save = CommandInfo {
        writes_files: true,
        ..change("file.export", false)
    };
    assert!(ask_and_say_always(&gate, "agent#1", &save));
    assert!(!ask(&gate, "agent#1", &save, json!({}), None));
    gate.forget_always("agent#1", "file.export");
    // taken back
    gate.forget_always("agent#1", "feature.add_primitive");
    assert!(gate.view().always.is_empty());
    assert!(!ask(&gate, "agent#1", &c, json!({}), None));
}

#[test]
fn an_agent_has_the_name_the_person_gave_it_and_stop_shuts_every_door() {
    let gate = Gate::new(WriteLevel::AskAlways);
    gate.set_timeout(Duration::from_millis(300));
    let id = gate.register(|| {});
    let who = format!("agent#{id}");
    assert_eq!(gate.view().agents.len(), 1);
    assert_eq!(
        (
            gate.view().agents[0].who.clone(),
            gate.view().agents[0].name.clone()
        ),
        (who.clone(), String::new())
    );
    gate.set_agent_name(&who, "  Claude  ");
    assert_eq!(gate.view().agents[0].name, "Claude");
    let c = change("feature.add_primitive", false);
    assert!(ask(&gate, &who, &c, json!({}), Some(true)));
    assert!(
        gate.view().log.iter().any(|e| e.who == "Claude"),
        "the log says the name"
    );
    gate.set_agent_name(&who, "");
    assert_eq!(gate.view().agents[0].name, "");
    // a level of its own and an "always" do not outlive stop
    gate.set_doc_level("doc1", Some(WriteLevel::AskDestructive));
    assert!(ask_and_say_always(
        &gate,
        &who,
        &change("feature.suppress", false)
    ));
    assert_eq!(gate.view().always.len(), 1);
    gate.stop();
    let v = gate.view();
    assert_eq!(v.level, WriteLevel::Never);
    assert!(v.doc_levels.iter().all(|(_, l)| *l == WriteLevel::Never));
    assert!(v.always.is_empty());
    assert!(!ask(&gate, &who, &c, json!({"doc": "doc1"}), None));
}
