#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `commands.batch` with commands of its own: all the steps or none of them, one undo step, what
//! a step may take from an earlier one, and what a batch refuses to run whoever asks for it.

use std::rc::Rc;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::batch::{self, MAX_STEPS};
use sf_core::command::{
    CommandError, CommandKind, CommandRegistry, NoInput, Output, register_core,
};
use sf_core::host::SessionHost;
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    key: String,
    value: Value,
    doc: Option<String>,
}

fn put(s: &mut Session, i: SetInput) -> Result<Output, CommandError> {
    let n = i.value.clone();
    s.document_mut(i.doc.as_deref())?
        .model
        .insert(i.key.clone(), i.value);
    Ok(Output::new(
        json!({"key": i.key, "value": n, "list": [{"name": "first"}, {"name": i.key}]}),
    ))
}

fn registry() -> Rc<CommandRegistry> {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    r.add("test", "test.set", CommandKind::Write, "Set.", put);
    r.add(
        "test",
        "test.set_then_fail",
        CommandKind::Write,
        "Changes, then fails.",
        |s: &mut Session, i: SetInput| {
            put(s, i)?;
            Err(CommandError::new("nope", "it failed after changing").with_hint("try less"))
        },
    );
    r.add(
        "test",
        "test.set_then_panic",
        CommandKind::Write,
        "Changes, then crashes.",
        |s: &mut Session, i: SetInput| -> Result<Output, CommandError> {
            s.set_quiet(true);
            put(s, i)?;
            panic!("boom")
        },
    );
    r.add(
        "test",
        "test.add_feature",
        CommandKind::Write,
        "Adds a feature that does not build.",
        |s: &mut Session, i: SetInput| {
            put(s, i)?;
            Ok(Output::new(
                json!({"feature": 7, "built": false, "error": "too big"}),
            ))
        },
    );
    r.add(
        "test",
        "test.add_features",
        CommandKind::Write,
        "Adds two features, the second of which does not build.",
        |s: &mut Session, i: SetInput| {
            put(s, i)?;
            Ok(Output::new(json!({"features": [
                {"name": "A", "built": true}, {"name": "B", "built": false, "error": "no wall"}]})))
        },
    );
    r.add(
        "test",
        "test.get",
        CommandKind::Read,
        "Look.",
        |s: &mut Session, _: NoInput| {
            let (_, e) = s.entry(None)?;
            // (a look that tells about an old feature is not an added one)
            Ok(Output::new(
                json!({"model": e.doc.model, "built": false, "id": "doc2"}),
            ))
        },
    );
    r.add(
        "test",
        "test.save",
        CommandKind::Session,
        "Stands for a command that works on the session.",
        |s: &mut Session, _: NoInput| {
            *s.ext::<Saves>() = Saves(s.ext::<Saves>().0 + 1);
            Ok(Output::new(json!({})))
        },
    );
    r.add(
        "test",
        "test.write_file",
        CommandKind::Write,
        "Stands for a command that writes a file.",
        |s: &mut Session, _: NoInput| {
            *s.ext::<Saves>() = Saves(s.ext::<Saves>().0 + 1);
            Ok(Output::new(json!({})))
        },
    );
    r.mark_writes_files("test.write_file");
    // a command that is let into a batch and tries, from the inside, one that is not
    r.add(
        "test",
        "test.sneaks",
        CommandKind::Write,
        "Calls another command.",
        |s: &mut Session, i: SneakInput| {
            let reg = s.registry().unwrap();
            reg.run(s, &i.command, json!({}))
        },
    );
    r.add(
        "test",
        "test.opens",
        CommandKind::Write,
        "Opens a document.",
        |s: &mut Session, _: NoInput| {
            let id = s.add_document(doc("new"), None);
            Ok(Output::new(json!({"doc": id})))
        },
    );
    Rc::new(r)
}

#[derive(Default)]
struct Saves(u32);

#[derive(Deserialize, JsonSchema)]
struct SneakInput {
    command: String,
}

fn doc(title: &str) -> Document {
    let mut d = Document::new(DocKind::Part);
    d.model.insert("title".into(), json!(title));
    d
}

/// Two documents, the first active, with one step done and one undone.
fn session(r: &Rc<CommandRegistry>) -> Session {
    let mut s = Session::new();
    s.attach_registry(Rc::clone(r));
    s.add_document(doc("one"), None);
    s.add_document(doc("two"), None);
    s.set_active("doc1").unwrap();
    s
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn set(key: &str, value: Value) -> Value {
    json!({"command": "test.set", "args": {"key": key, "value": value}})
}

fn batch(steps: Vec<Value>) -> Value {
    json!({"label": "Work", "steps": steps})
}

/// Everything a person could tell the documents apart by: the content of each, as the file has
/// it, whether it is unsaved, which is active, and the history.
fn picture(s: &Session) -> Value {
    let docs: Vec<Value> = s
        .ids()
        .iter()
        .map(|id| {
            let (_, e) = s.entry(Some(id)).unwrap();
            json!([id, e.doc.model, format!("{:?}", e.doc), e.dirty()])
        })
        .collect();
    let (undo, redo) = s.history();
    json!([docs, s.active(), undo, redo])
}

#[test]
fn a_batch_is_one_step_with_its_label_and_undo_takes_all_of_it() {
    let r = registry();
    let mut s = session(&r);
    let before = picture(&s);
    let v = run(
        &r,
        &mut s,
        batch::NAME,
        batch(vec![
            set("a", json!(1)),
            set("b", json!(2)),
            json!({"command": "test_set", "args": {"key": "c", "value": 3, "doc": "doc2"}}),
        ]),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    let rows = v["result"]["steps"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        (&rows[2]["step"], &rows[2]["command"]),
        (&json!(2), &json!("test.set"))
    );
    assert_eq!(rows[1]["result"]["value"], json!(2));
    assert_eq!(s.history().0, vec!["Work"], "one step, with its name");
    assert_eq!(s.entry(Some("doc2")).unwrap().1.doc.model["c"], json!(3));
    let after = picture(&s);
    run(&r, &mut s, "session.undo", json!({}));
    for (now, was) in [(&picture(&s), &before)] {
        for d in 0..2 {
            assert_eq!(now[0][d][1], was[0][d][1], "document {d}");
        }
    }
    run(&r, &mut s, "session.redo", json!({}));
    assert_eq!(picture(&s), after);
    // the next command has its own name again
    run(&r, &mut s, "test.set", json!({"key": "d", "value": 4}));
    assert_eq!(s.history().0, vec!["Work", "test.set"]);
}

#[test]
fn a_failure_in_any_step_leaves_every_document_as_it_was() {
    let r = registry();
    for (last, code) in [
        ("test.set_then_fail", "nope"),
        ("test.set_then_panic", "internal_error"),
        ("test.add_feature", "not_built"),
        ("test.add_features", "not_built"),
    ] {
        let mut s = session(&r);
        // something to undo and something to redo, and doc2 has nothing unsaved
        run(&r, &mut s, "test.set", json!({"key": "x", "value": 1}));
        run(&r, &mut s, "test.set", json!({"key": "x", "value": 2}));
        run(&r, &mut s, "session.undo", json!({}));
        let before = picture(&s);
        assert_eq!(before[0][1][3], json!(false), "doc2 is clean");
        assert_eq!(before[3], json!(["test.set"]), "a step to redo");
        let v = run(
            &r,
            &mut s,
            batch::NAME,
            batch(vec![
                set("a", json!(1)),
                json!({"command": "test.set", "args": {"key": "b", "value": 2, "doc": "doc2"}}),
                json!({"command": last, "args": {"key": "c", "value": 3, "doc": "doc2"}}),
                set("d", json!(4)),
                set("e", json!(5)),
            ]),
        );
        assert_eq!(v["error"]["code"], "batch_failed", "{v}");
        let d = &v["error"]["details"];
        assert_eq!((&d["step"], &d["of"]), (&json!(2), &json!(5)));
        assert_eq!(d["command"], json!(last));
        assert_eq!(d["error"]["code"], json!(code));
        assert_eq!(d["steps"].as_array().unwrap().len(), 2, "what had worked");
        assert_eq!(picture(&s), before, "{last}");
        // and the session is not left in the batch: a step of its own, a session command
        run(&r, &mut s, "test.set", json!({"key": "y", "value": 1}));
        assert_eq!(s.history().0.len(), 2);
        assert_eq!(run(&r, &mut s, "test.save", json!({}))["ok"], json!(true));
    }
}

#[test]
fn a_feature_that_does_not_build_is_kept_only_when_asked_for() {
    let r = registry();
    let mut s = session(&r);
    let step = json!({"command": "test.add_features", "args": {"key": "f", "value": 1}});
    let v = run(&r, &mut s, batch::NAME, batch(vec![step.clone()]));
    let e = &v["error"]["details"]["error"];
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("B does not build: no wall"),
        "{v}"
    );
    let mut b = batch(vec![step]);
    b["allow_unbuilt"] = json!(true);
    let v = run(&r, &mut s, batch::NAME, b);
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(s.history().0, vec!["Work"]);
    // a look that mentions something unbuilt is no reason to take anything back
    let v = run(
        &r,
        &mut s,
        batch::NAME,
        batch(vec![json!({"command": "test.get"})]),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(s.history().0.len(), 1, "looking makes no step");
}

#[test]
fn a_step_uses_what_an_earlier_step_answered() {
    let r = registry();
    let mut s = session(&r);
    let v = run(
        &r,
        &mut s,
        batch::NAME,
        batch(vec![
            set("a", json!(41)),
            set("b", json!({"$from": 0, "path": "value"})),
            set(
                "c",
                json!([{"n": {"$from": 0, "path": "list.1.name"}}, {"$from": 1, "path": "list"}]),
            ),
            set("d", json!({"$from": 0})),
        ]),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    let m = s.entry(None).unwrap().1.doc.model.clone();
    assert_eq!(m["b"], json!(41));
    assert_eq!(
        m["c"],
        json!([{"n": "a"}, [{"name": "first"}, {"name": "b"}]])
    );
    assert_eq!(m["d"]["key"], json!("a"));
    // a field that is not there is found out when the step comes, and takes all of it back
    let before = picture(&s);
    for (path, there) in [
        ("valu", "key, value, list"),
        ("list.2", "list of 2"),
        ("key.x", "single"),
    ] {
        let v = run(
            &r,
            &mut s,
            batch::NAME,
            batch(vec![
                set("a", json!(1)),
                set("b", json!({"$from": 0, "path": path})),
            ]),
        );
        assert_eq!(
            v["error"]["details"]["error"]["code"], "bad_reference",
            "{v}"
        );
        assert!(v["error"]["hint"].as_str().unwrap().contains(there), "{v}");
        assert_eq!(picture(&s), before);
    }
}

#[test]
fn what_is_wrong_with_the_list_is_said_before_anything_runs() {
    let r = registry();
    let mut s = session(&r);
    let before = picture(&s);
    let reference = |v: Value| batch(vec![set("a", json!(1)), v]);
    let many = |n: usize| batch((0..n).map(|i| set("a", json!(i))).collect());
    for (args, code) in [
        (batch(vec![]), "invalid_input"),
        (many(MAX_STEPS + 1), "invalid_input"),
        (
            json!({"label": "  ", "steps": [set("a", json!(1))]}),
            "invalid_input",
        ),
        (json!({"steps": [set("a", json!(1))]}), "invalid_input"),
        (json!({"label": "x", "steps": "no list"}), "invalid_input"),
        (
            json!({"label": "x", "steps": [set("a", json!(1))], "force": true}),
            "invalid_input",
        ),
        (
            reference(json!({"command": "test.set", "doc": "doc2"})),
            "invalid_input",
        ),
        (
            reference(json!({"command": "test.nothing"})),
            "unknown_command",
        ),
        // itself, a later step, no number, a field too many, a path that is no text
        (reference(set("b", json!({"$from": 1}))), "bad_reference"),
        (reference(set("b", json!({"$from": 7}))), "bad_reference"),
        (reference(set("b", json!({"$from": -1}))), "bad_reference"),
        (
            reference(set("b", json!({"$from": 0, "pth": "x"}))),
            "bad_reference",
        ),
        (
            reference(set("b", json!([{"deep": {"$from": 0, "path": 3}}]))),
            "bad_reference",
        ),
        // which document a step is about cannot be left open, in any of the ways to try
        (
            reference(
                json!({"command": "test.set", "args": {"key": "b", "value": 1, "doc": {"$from": 0, "path": "key"}}}),
            ),
            "bad_reference",
        ),
        (
            reference(json!({"command": "test.set", "args": {"$from": 0}})),
            "bad_reference",
        ),
        (
            reference(json!({"command": "test.set", "args": "{\"$from\": 0}"})),
            "bad_reference",
        ),
    ] {
        let v = run(&r, &mut s, batch::NAME, args.clone());
        assert_eq!(v["error"]["code"], json!(code), "{args}: {v}");
        assert_eq!(picture(&s), before, "{args}");
    }
    assert_eq!(
        run(&r, &mut s, batch::NAME, many(MAX_STEPS))["ok"],
        json!(true)
    );
}

#[test]
fn what_cannot_be_taken_back_is_refused_from_the_list_and_from_inside_a_step() {
    let r = registry();
    let mut s = session(&r);
    let before = picture(&s);
    for name in [
        "test.save",
        "test.write_file",
        "document.close",
        "document.activate",
        "session.undo",
        "session.redo",
        "session.begin_group",
        "session.end_group",
        "macro.play",
        "macro.save",
        "macro.record_start",
        "commands.batch",
        "commands_batch",
        " document.close ",
    ] {
        let v = run(
            &r,
            &mut s,
            batch::NAME,
            batch(vec![set("a", json!(1)), json!({"command": name})]),
        );
        assert_eq!(v["error"]["code"], "not_in_batch", "{name}: {v}");
        assert_eq!(v["error"]["details"]["step"], json!(1));
        assert_eq!(picture(&s), before, "{name}");
    }
    // a step that calls such a command itself
    for name in ["test.save", "test.write_file", "session.undo", batch::NAME] {
        let v = run(
            &r,
            &mut s,
            batch::NAME,
            batch(vec![
                set("a", json!(1)),
                json!({"command": "test.sneaks", "args": {"command": name}}),
            ]),
        );
        assert_eq!(
            v["error"]["details"]["error"]["code"], "not_in_batch",
            "{name}: {v}"
        );
        assert_eq!(picture(&s), before, "{name}");
    }
    assert_eq!(s.ext::<Saves>().0, 0, "none of them ran");
    // outside a batch they all still work
    let v = run(&r, &mut s, "test.sneaks", json!({"command": "test.save"}));
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(s.ext::<Saves>().0, 1);
}

#[test]
fn a_document_a_failed_batch_opened_is_closed_again() {
    let r = registry();
    let mut s = session(&r);
    let before = picture(&s);
    let v = run(
        &r,
        &mut s,
        batch::NAME,
        batch(vec![
            json!({"command": "test.opens"}),
            json!({"command": "test.set_then_fail", "args": {"key": "a", "value": 1}}),
        ]),
    );
    assert_eq!(v["error"]["code"], "batch_failed", "{v}");
    assert_eq!(picture(&s), before);
}

#[test]
fn a_batch_goes_into_an_open_group_and_a_read_only_document_stops_it() {
    let r = registry();
    let mut s = session(&r);
    run(
        &r,
        &mut s,
        "session.begin_group",
        json!({"label": "Bigger"}),
    );
    run(&r, &mut s, "test.set", json!({"key": "z", "value": 0}));
    let ok = run(&r, &mut s, batch::NAME, batch(vec![set("a", json!(1))]));
    assert_eq!(ok["ok"], json!(true), "{ok}");
    // one that fails in the group takes back its own steps, not the group's
    let bad = json!({"command": "test.set_then_fail", "args": {"key": "b", "value": 2}});
    run(
        &r,
        &mut s,
        batch::NAME,
        batch(vec![set("c", json!(1)), bad]),
    );
    run(&r, &mut s, "session.end_group", json!({}));
    assert_eq!(s.history().0, vec!["Bigger"]);
    let m = s.entry(None).unwrap().1.doc.model.clone();
    assert!(m.contains_key("z") && m.contains_key("a"));
    assert!(!m.contains_key("b") && !m.contains_key("c"));

    s.set_locked("doc2", true);
    let before = picture(&s);
    let v = run(
        &r,
        &mut s,
        batch::NAME,
        batch(vec![
            set("a", json!(9)),
            json!({"command": "test.set", "args": {"key": "a", "value": 9, "doc": "doc2"}}),
        ]),
    );
    assert_eq!(v["error"]["details"]["error"]["code"], "read_only", "{v}");
    assert_eq!(picture(&s), before);
}

#[test]
fn the_log_of_a_document_and_a_recording_have_the_batch_once() {
    let r = registry();
    let mut s = session(&r);
    run(&r, &mut s, "macro.record_start", json!({}));
    let good = batch(vec![
        json!({"command": "test.set", "args": {"key": "a", "value": 1, "doc": "doc1"}}),
        set("b", json!({"$from": 0, "path": "value"})),
        json!({"command": "test.get"}),
    ]);
    run(&r, &mut s, batch::NAME, good);
    let bad = json!({"command": "test.set_then_fail", "args": {"key": "b", "value": 2}});
    run(
        &r,
        &mut s,
        batch::NAME,
        batch(vec![set("c", json!(1)), bad]),
    );
    let rec = run(&r, &mut s, "macro.record_stop", json!({}));
    let steps = rec["result"]["recorded"].as_array().unwrap().clone();
    assert_eq!(steps.len(), 1, "{rec}");
    let log = run(&r, &mut s, "document.history", json!({}));
    let entries = log["result"]["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{log}");
    assert_eq!(entries[0]["c"], json!(batch::NAME));
    // played on the other document, it makes the same there: the recorded id is not kept
    s.set_active("doc2").unwrap();
    let v = run(&r, &mut s, "macro.play", json!({"steps": steps}));
    assert_eq!(v["ok"], json!(true), "{v}");
    let m = s.entry(Some("doc2")).unwrap().1.doc.model.clone();
    assert_eq!((&m["a"], &m["b"]), (&json!(1), &json!(1)));
}

#[test]
fn a_batch_can_be_stopped_between_two_steps_and_leaves_nothing() {
    use std::sync::mpsc::channel;
    let (there, arrived) = channel::<()>();
    let (go, wait) = channel::<()>();
    let host = SessionHost::spawn(move || {
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        r.add("test", "test.set", CommandKind::Write, "Set.", put);
        r.add(
            "test",
            "test.wait",
            CommandKind::Write,
            "Waits for the test.",
            move |_: &mut Session, _: NoInput| {
                there.send(()).unwrap();
                wait.recv().unwrap();
                Ok(Output::new(json!({})))
            },
        );
        let mut s = Session::new();
        s.add_document(doc("one"), None);
        (r, s)
    });
    let args = batch(vec![
        set("a", json!(1)),
        json!({"command": "test.wait"}),
        set("b", json!(2)),
    ]);
    let answer = host.submit_as("agent", batch::NAME, args);
    arrived.recv().unwrap();
    let p = host.call_as("agent", "session.progress", json!({}));
    let job = &p["result"]["jobs"][0];
    assert_eq!(job["command"], json!(batch::NAME));
    assert_eq!(job["stage"], json!("test.wait (2 of 3)"));
    host.call_as("agent", "session.cancel", json!({}));
    go.send(()).unwrap();
    let v = SessionHost::answer_of(&answer);
    assert_eq!(v["error"]["code"], "cancelled", "{v}");
    let (model, undo) = host
        .run(|s, _| (s.entry(None).unwrap().1.doc.model.clone(), s.history().0))
        .unwrap();
    assert!(!model.contains_key("a") && undo.is_empty());
}
