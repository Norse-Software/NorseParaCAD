#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A host shared by more than one front end: who made each step, what a subscriber is told
//! after a command, and that one front end's open group cannot swallow another's work.

use std::time::Duration;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandKind, CommandRegistry, Output, register_core};
use sf_core::host::{Change, SessionHost};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    key: String,
    value: Value,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetInput {
    key: String,
}

fn host() -> SessionHost {
    SessionHost::spawn(|| {
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        r.add(
            "test",
            "test.set",
            CommandKind::Write,
            "Set a key in the model.",
            |s: &mut Session, i: SetInput| {
                s.document_mut(None)?.model.insert(i.key, i.value);
                Ok(Output::new(json!({})))
            },
        );
        r.add(
            "test",
            "test.fail",
            CommandKind::Write,
            "Changes, then fails.",
            |s: &mut Session, i: SetInput| {
                s.document_mut(None)?.model.insert(i.key, i.value);
                Err(sf_core::command::CommandError::new("nope", "failed"))
            },
        );
        r.add(
            "test",
            "test.get",
            CommandKind::Read,
            "Read a key.",
            |s: &mut Session, i: GetInput| {
                let (_, e) = s.entry(None)?;
                Ok(Output::new(json!({"value": e.doc.model.get(&i.key)})))
            },
        );
        let mut s = Session::new();
        s.add_document(Document::new(DocKind::Part), None);
        (r, s)
    })
}

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn a_subscriber_is_told_what_each_command_changed_and_who_ran_it() {
    let h = host();
    let rx = h.subscribe();
    h.call_as("gui", "test.set", json!({"key": "a", "value": 1}));
    let e = rx.recv_timeout(WAIT).unwrap();
    assert_eq!(
        (e.seq, e.origin.as_str(), e.command.as_str()),
        (1, "gui", "test.set")
    );
    assert!(e.ok);
    assert_eq!(e.kind, CommandKind::Write);
    assert_eq!(e.docs.len(), 1);
    assert_eq!(
        (e.docs[0].doc.as_str(), e.docs[0].change),
        ("doc1", Change::Changed)
    );
    let first_generation = e.docs[0].generation;
    assert_eq!(e.undo_depth, 1);

    // a look says nothing
    h.call_as("agent", "test.get", json!({"key": "a"}));
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "a read is not an event"
    );

    // a second writer: the next number, the new origin and a newer generation
    h.call_as("agent", "test.set", json!({"key": "a", "value": 2}));
    let e = rx.recv_timeout(WAIT).unwrap();
    assert_eq!((e.seq, e.origin.as_str()), (2, "agent"));
    assert!(e.docs[0].generation > first_generation);

    // a write that fails is still told, with ok false, and its change is put back
    h.call_as("agent", "test.fail", json!({"key": "b", "value": 1}));
    let e = rx.recv_timeout(WAIT).unwrap();
    assert!(!e.ok);
    assert_eq!(
        h.call("test.get", json!({"key": "b"}))["result"]["value"],
        Value::Null
    );

    // a command that fails before it changes anything is told too, with no document in it
    let nothing = host();
    let rx2 = nothing.subscribe();
    nothing.call_as("agent", "session.undo", json!({}));
    let e = rx2.recv_timeout(WAIT).unwrap();
    assert!(!e.ok && e.docs.is_empty() && e.origin == "agent", "{e:?}");

    // undo is a command like the others, and says the document changed
    h.call_as("gui", "session.undo", json!({}));
    let e = rx.recv_timeout(WAIT).unwrap();
    assert_eq!(e.command, "session.undo");
    assert_eq!(e.docs[0].change, Change::Changed);
    assert_eq!(e.redo_depth, 1);

    // closing: told as closed
    h.call_as("gui", "document.close", json!({"discard": true}));
    let e = rx.recv_timeout(WAIT).unwrap();
    assert_eq!(e.docs[0].change, Change::Closed);
}

#[test]
fn the_steps_remember_who_made_them_and_one_stack_serves_everyone() {
    let h = host();
    h.call_as("gui", "test.set", json!({"key": "a", "value": 1}));
    h.call_as("agent", "test.set", json!({"key": "a", "value": 2}));
    h.call_as("gui", "test.set", json!({"key": "a", "value": 3}));
    let origins = |h: &SessionHost| {
        h.run(|s, _| {
            let (u, r) = s.history_detailed();
            (
                u.into_iter()
                    .map(|i| i.origin.unwrap_or_default())
                    .collect::<Vec<_>>(),
                r.into_iter()
                    .map(|i| i.origin.unwrap_or_default())
                    .collect::<Vec<_>>(),
            )
        })
        .unwrap()
    };
    assert_eq!(
        origins(&h),
        (vec!["gui".into(), "agent".into(), "gui".into()], vec![])
    );
    let value =
        |h: &SessionHost| h.call("test.get", json!({"key": "a"}))["result"]["value"].clone();
    assert_eq!(value(&h), json!(3));
    // the agent undoes the person's last step, and the person the agent's
    h.call_as("agent", "session.undo", json!({}));
    assert_eq!(value(&h), json!(2));
    h.call_as("gui", "session.undo", json!({}));
    assert_eq!(value(&h), json!(1));
    // the steps keep their makers on the other stack too
    assert_eq!(
        origins(&h),
        (vec!["gui".into()], vec!["gui".into(), "agent".into()])
    );
    h.call_as("gui", "session.redo", json!({}));
    assert_eq!(value(&h), json!(2));
    assert_eq!(origins(&h).0, vec!["gui".to_string(), "agent".to_string()]);
}

#[test]
fn a_group_left_open_by_one_front_end_is_closed_when_another_writes() {
    let h = host();
    h.call_as(
        "agent",
        "session.begin_group",
        json!({"label": "agent's work"}),
    );
    h.call_as("agent", "test.set", json!({"key": "a", "value": 1}));
    // the person's own change does not become part of the agent's step, and can be undone
    h.call_as("gui", "test.set", json!({"key": "a", "value": 2}));
    let labels = h
        .run(|s, _| {
            s.history_detailed()
                .0
                .into_iter()
                .map(|i| (i.label, i.origin.unwrap_or_default()))
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(
        labels,
        vec![
            ("agent's work".to_string(), "agent".to_string()),
            ("test.set".to_string(), "gui".to_string())
        ]
    );
    let undone = h.call_as("gui", "session.undo", json!({}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert_eq!(
        h.call("test.get", json!({"key": "a"}))["result"]["value"],
        json!(1)
    );
    // the same front end's own work stays in its group
    h.call_as("agent", "session.begin_group", json!({"label": "again"}));
    h.call_as("agent", "test.set", json!({"key": "b", "value": 1}));
    h.call_as("agent", "test.set", json!({"key": "c", "value": 1}));
    assert_eq!(
        h.call_as("agent", "session.end_group", json!({}))["ok"],
        json!(true)
    );
    let n = h.run(|s, _| s.history().0.len()).unwrap();
    assert_eq!(n, 2, "the agent's group and the one step before it");
}

#[test]
fn code_can_be_run_on_the_session_thread_and_a_dropped_subscriber_does_no_harm() {
    let h = host();
    let rx = h.subscribe();
    drop(rx);
    h.call("test.set", json!({"key": "a", "value": 1}));
    let ids = h.run(|s, _| s.ids()).unwrap();
    assert_eq!(ids, vec!["doc1".to_string()]);
    // a second subscriber is told about what comes after it joined
    let rx = h.subscribe();
    h.call("test.set", json!({"key": "a", "value": 2}));
    assert_eq!(rx.recv_timeout(WAIT).unwrap().seq, 2);
}

#[test]
fn a_long_command_is_watched_and_stopped_while_the_session_is_busy() {
    // a command that works until it is asked to stop, reporting as it goes
    let host = std::sync::Arc::new(SessionHost::spawn(|| {
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        r.add(
            "test",
            "test.long",
            CommandKind::Read,
            "Work until cancelled.",
            |s: &mut Session, _: sf_core::command::NoInput| {
                let job = sf_core::progress::start(s, "test.long");
                let mut step = 0u32;
                loop {
                    step += 1;
                    job.report("Working", Some(f64::from(step % 10) / 10.0), 0.5);
                    job.check()?;
                    std::thread::sleep(Duration::from_millis(5));
                }
            },
        );
        (r, Session::new())
    }));
    let h = std::sync::Arc::clone(&host);
    let long = std::thread::spawn(move || h.call_as("agent", "test.long", json!({})));
    // the session is busy: progress is answered at once all the same
    let started = std::time::Instant::now();
    let jobs = loop {
        let p = host.call_as("gui", "session.progress", json!({}));
        assert_eq!(p["ok"], true, "{p}");
        if p["result"]["running"] == 1 {
            break p["result"]["jobs"].clone();
        }
        assert!(started.elapsed() < Duration::from_secs(20), "never started");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(jobs[0]["command"], "test.long");
    assert_eq!(jobs[0]["origin"], "agent");
    assert_eq!(jobs[0]["stage"], "Working");
    // someone else's cancel does not stop it; the one who started it can
    let other = host.call_as("other-agent", "session.cancel", json!({}));
    assert_eq!(other["result"]["cancelled"], json!([]));
    let asked = std::time::Instant::now();
    let c = host.call_as("agent", "session.cancel", json!({}));
    assert_eq!(c["result"]["cancelled"], json!([jobs[0]["job"]]));
    let answer = long.join().unwrap();
    assert!(
        asked.elapsed() < Duration::from_secs(1),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(answer["ok"], false);
    assert_eq!(answer["error"]["code"], "cancelled");
    assert_eq!(answer["error"]["message"], "Cancelled.");
    // the board is empty again, and the session answers as usual
    let p = host.call_as("gui", "session.progress", json!({}));
    assert_eq!(p["result"]["running"], 0);
    assert_eq!(host.call("document.list", json!({}))["ok"], true);
    assert!(host.jobs().list().is_empty());
}
