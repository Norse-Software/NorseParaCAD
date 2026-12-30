#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The command layer, tested with commands of its own: what a caller sees when it
//! asks for something that is not there, how a write is made atomic and undone,
//! and that nothing cached against a document is ever mistaken for newer content.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{
    CommandError, CommandKind, CommandRegistry, NoInput, Output, register_core,
};
use sf_core::host::SessionHost;
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    /// The model key to set.
    key: String,
    value: Value,
    doc: Option<String>,
}

#[derive(Default)]
struct Counter(u32);

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    r.add(
        "test",
        "test.set",
        CommandKind::Write,
        "Set a key in the model.",
        |s: &mut Session, i: SetInput| {
            s.document_mut(i.doc.as_deref())?
                .model
                .insert(i.key, i.value);
            Ok(Output::new(json!({})))
        },
    );
    r.add(
        "test",
        "test.set_then_fail",
        CommandKind::Write,
        "Changes, then fails.",
        |s: &mut Session, i: SetInput| {
            s.document_mut(i.doc.as_deref())?
                .model
                .insert(i.key, i.value);
            Err(CommandError::new("nope", "it failed after changing"))
        },
    );
    r.add(
        "test",
        "test.set_then_panic",
        CommandKind::Write,
        "Changes, then crashes.",
        |s: &mut Session, i: SetInput| {
            s.document_mut(i.doc.as_deref())?
                .model
                .insert(i.key, i.value);
            panic!("boom");
        },
    );
    r.add(
        "test",
        "test.noop",
        CommandKind::Write,
        "Writes nothing.",
        |_: &mut Session, _: NoInput| Ok(Output::new(json!({})).with_warning("nothing to do")),
    );
    r.add(
        "test",
        "test.get",
        CommandKind::Read,
        "Read a key.",
        |s: &mut Session, i: GetInput| {
            let (_, e) = s.entry(i.doc.as_deref())?;
            Ok(Output::new(json!({"value": e.doc.model.get(&i.key)})))
        },
    );
    r.add(
        "test",
        "test.count",
        CommandKind::Read,
        "Count calls.",
        |s: &mut Session, _: NoInput| {
            let c = s.ext::<Counter>();
            c.0 += 1;
            Ok(Output::new(json!({"calls": c.0})))
        },
    );
    r
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GetInput {
    key: String,
    doc: Option<String>,
}

fn session_with_a_part() -> (CommandRegistry, Session) {
    let mut s = Session::new();
    s.add_document(Document::new(DocKind::Part), None);
    (registry(), s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn value_of(r: &CommandRegistry, s: &mut Session, key: &str) -> Value {
    run(r, s, "test.get", json!({"key": key}))["result"]["value"].clone()
}

#[test]
fn an_answer_is_always_a_json_envelope() {
    let (r, mut s) = session_with_a_part();
    let ok = run(&r, &mut s, "test.noop", Value::Null);
    assert_eq!(
        ok,
        json!({"ok": true, "result": {}, "warnings": ["nothing to do"]})
    );
    let bad = run(&r, &mut s, "test.get", json!({}));
    assert_eq!(bad["ok"], json!(false));
    assert!(bad["error"]["code"].is_string() && bad["error"]["message"].is_string());
}

#[test]
fn an_unknown_command_names_the_nearest_ones() {
    let (r, mut s) = session_with_a_part();
    let e = run(&r, &mut s, "document.lst", json!({}));
    assert_eq!(e["error"]["code"], "unknown_command");
    assert!(
        e["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("document.list"),
        "{e}"
    );
    let far = run(&r, &mut s, "zzzzzzzzzzzzzz", json!({}));
    assert!(
        far["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("commands.list")
    );
}

#[test]
fn bad_input_says_which_field_and_where_to_look() {
    let (r, mut s) = session_with_a_part();
    let missing = run(&r, &mut s, "test.set", json!({"key": "a"}));
    assert_eq!(missing["error"]["code"], "invalid_input");
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("value"),
        "{missing}"
    );
    assert!(
        missing["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("test.set")
    );
    let typo = run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "a", "value": 1, "valeu": 2}),
    );
    assert!(
        typo["error"]["message"].as_str().unwrap().contains("valeu"),
        "{typo}"
    );
}

#[test]
fn the_catalog_describes_every_command_with_a_schema() {
    let (r, mut s) = session_with_a_part();
    let all = run(&r, &mut s, "commands.list", json!({}))["result"]["commands"].clone();
    let names: Vec<&str> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    for n in ["commands.list", "document.info", "session.undo", "test.set"] {
        assert!(names.contains(&n), "{n} missing from {names:?}");
    }
    let set = all
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "test.set")
        .unwrap();
    assert_eq!(set["kind"], "write");
    assert_eq!(set["module"], "test");
    assert!(set["description"].as_str().unwrap().len() > 5);
    let props = &set["input_schema"]["properties"];
    assert!(props["key"].is_object() && props.get("value").is_some());
    assert!(
        set["input_schema"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("key"))
    );
    let only =
        run(&r, &mut s, "commands.list", json!({"module": "test"}))["result"]["commands"].clone();
    assert!(
        only.as_array()
            .unwrap()
            .iter()
            .all(|c| c["module"] == "test")
    );
}

#[test]
fn a_module_that_is_switched_off_is_gone() {
    let (mut r, mut s) = session_with_a_part();
    r.set_module_enabled("test", false);
    let e = run(&r, &mut s, "test.noop", json!({}));
    assert_eq!(e["error"]["code"], "unknown_command");
    let all = run(&r, &mut s, "commands.list", json!({}))["result"]["commands"].clone();
    assert!(
        all.as_array()
            .unwrap()
            .iter()
            .all(|c| c["module"] != "test")
    );
    r.set_module_enabled("test", true);
    assert_eq!(run(&r, &mut s, "test.noop", json!({}))["ok"], json!(true));
}

#[test]
fn a_write_is_one_undo_step_and_can_be_redone() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 2}));
    assert_eq!(value_of(&r, &mut s, "a"), json!(2));
    let h = run(&r, &mut s, "session.history", json!({}))["result"].clone();
    assert_eq!(h["undo"], json!(["test.set", "test.set"]));

    assert_eq!(
        run(&r, &mut s, "session.undo", json!({}))["result"]["undone"],
        "test.set"
    );
    assert_eq!(value_of(&r, &mut s, "a"), json!(1));
    run(&r, &mut s, "session.undo", json!({}));
    assert_eq!(value_of(&r, &mut s, "a"), Value::Null);
    assert_eq!(
        run(&r, &mut s, "session.undo", json!({}))["error"]["code"],
        "nothing_to_undo"
    );

    run(&r, &mut s, "session.redo", json!({}));
    run(&r, &mut s, "session.redo", json!({}));
    assert_eq!(value_of(&r, &mut s, "a"), json!(2));
    assert_eq!(
        run(&r, &mut s, "session.redo", json!({}))["error"]["code"],
        "nothing_to_redo"
    );
}

#[test]
fn a_new_change_clears_what_could_be_redone() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    run(&r, &mut s, "session.undo", json!({}));
    run(&r, &mut s, "test.set", json!({"key": "b", "value": 1}));
    assert_eq!(
        run(&r, &mut s, "session.redo", json!({}))["error"]["code"],
        "nothing_to_redo"
    );
}

#[test]
fn a_write_that_fails_leaves_the_document_as_it_was() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    let failed = run(
        &r,
        &mut s,
        "test.set_then_fail",
        json!({"key": "a", "value": 99}),
    );
    assert_eq!(failed["error"]["code"], "nope");
    assert_eq!(
        value_of(&r, &mut s, "a"),
        json!(1),
        "the change was put back"
    );
    let h = run(&r, &mut s, "session.history", json!({}))["result"].clone();
    assert_eq!(
        h["undo"],
        json!(["test.set"]),
        "a failed command is not a step"
    );
}

#[test]
fn a_command_that_crashes_is_an_error_not_the_end_of_the_session() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    let crashed = run(
        &r,
        &mut s,
        "test.set_then_panic",
        json!({"key": "a", "value": 99}),
    );
    assert_eq!(crashed["error"]["code"], "internal_error");
    // the details are a report the person can copy: which command, with what, and what it said
    assert_eq!(
        crashed["error"]["details"]["command"],
        "test.set_then_panic"
    );
    assert_eq!(crashed["error"]["details"]["args"]["value"], json!(99));
    assert!(crashed["error"]["details"]["panic"].is_string());
    assert_eq!(value_of(&r, &mut s, "a"), json!(1));
    assert_eq!(
        run(&r, &mut s, "test.noop", json!({}))["ok"],
        json!(true),
        "still running"
    );
}

#[test]
fn a_write_that_changes_nothing_is_not_a_step() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.noop", json!({}));
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    let h = run(&r, &mut s, "session.history", json!({}))["result"].clone();
    assert_eq!(h["undo"], json!(["test.set"]));
}

#[test]
fn a_group_is_one_step_and_groups_nest() {
    let (r, mut s) = session_with_a_part();
    run(
        &r,
        &mut s,
        "session.begin_group",
        json!({"label": "Make the bracket"}),
    );
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    run(&r, &mut s, "session.begin_group", json!({"label": "inner"}));
    run(&r, &mut s, "test.set", json!({"key": "b", "value": 2}));
    run(&r, &mut s, "session.end_group", json!({}));
    assert_eq!(
        run(&r, &mut s, "session.undo", json!({}))["error"]["code"],
        "group_open"
    );
    run(&r, &mut s, "test.set", json!({"key": "c", "value": 3}));
    run(&r, &mut s, "session.end_group", json!({}));
    let h = run(&r, &mut s, "session.history", json!({}))["result"].clone();
    assert_eq!(h["undo"], json!(["Make the bracket"]));

    run(&r, &mut s, "session.undo", json!({}));
    for k in ["a", "b", "c"] {
        assert_eq!(value_of(&r, &mut s, k), Value::Null, "{k} undone together");
    }
    assert_eq!(
        run(&r, &mut s, "session.end_group", json!({}))["error"]["code"],
        "no_group"
    );
}

#[test]
fn a_failing_command_inside_a_group_does_not_spoil_the_rest() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "session.begin_group", json!({"label": "g"}));
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    run(
        &r,
        &mut s,
        "test.set_then_fail",
        json!({"key": "b", "value": 2}),
    );
    run(&r, &mut s, "session.end_group", json!({}));
    assert_eq!(value_of(&r, &mut s, "a"), json!(1));
    assert_eq!(value_of(&r, &mut s, "b"), Value::Null);
}

#[test]
fn a_generation_is_never_used_twice_so_a_cache_is_never_wrong() {
    let (r, mut s) = session_with_a_part();
    let mut seen = vec![s.entry(None).unwrap().1.generation];
    let mut note = |s: &Session| {
        let g = s.entry(None).unwrap().1.generation;
        assert!(
            !seen.contains(&g),
            "generation {g} came round again: {seen:?}"
        );
        seen.push(g);
    };
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    note(&s);
    run(&r, &mut s, "session.undo", json!({}));
    note(&s);
    run(&r, &mut s, "session.redo", json!({}));
    note(&s);
    run(&r, &mut s, "session.undo", json!({}));
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 2}));
    // undo took the generation to a new number and the edit after that to another
    let g = s.entry(None).unwrap().1.generation;
    assert_eq!(seen.iter().filter(|x| **x == g).count(), 0);
    // a failed change puts the content back but the generation is new, since the
    // command may have built something from the changed content in between
    let before = s.entry(None).unwrap().1.generation;
    run(
        &r,
        &mut s,
        "test.set_then_fail",
        json!({"key": "z", "value": 1}),
    );
    assert_ne!(s.entry(None).unwrap().1.generation, before);
}

#[test]
fn documents_are_numbered_and_the_numbers_are_not_reused() {
    let (r, mut s) = session_with_a_part();
    assert_eq!(s.active(), Some("doc1"));
    s.add_document(Document::new(DocKind::Part), None);
    assert_eq!(s.active(), Some("doc2"));
    run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "a", "value": 1, "doc": "doc1"}),
    );
    assert_eq!(
        value_of(&r, &mut s, "a"),
        Value::Null,
        "the active one is doc2"
    );

    let busy = run(&r, &mut s, "document.close", json!({"doc": "doc1"}));
    assert_eq!(busy["error"]["code"], "unsaved_changes");
    let closed = run(
        &r,
        &mut s,
        "document.close",
        json!({"doc": "doc1", "discard": true}),
    );
    assert_eq!(closed["result"]["closed"], "doc1");
    assert_eq!(s.add_document(Document::new(DocKind::Part), None), "doc3");
    let e = run(&r, &mut s, "document.info", json!({"doc": "doc1"}));
    assert_eq!(e["error"]["code"], "unknown_document");
    assert!(e["error"]["hint"].as_str().unwrap().contains("doc2"));
}

#[test]
fn document_info_lists_the_features_in_order() {
    let (r, mut s) = session_with_a_part();
    s.document_mut(None).unwrap().model.insert(
        "features".into(),
        json!([{"id": 1, "type": "sketch", "name": "Sketch1", "suppressed": false},
               {"id": 2, "type": "extrude", "name": "Extrude2", "suppressed": true}]),
    );
    let info = run(&r, &mut s, "document.info", json!({}))["result"].clone();
    assert_eq!(info["kind"], "part");
    assert_eq!(
        info["features"][1],
        json!({"id": 2, "type": "extrude", "name": "Extrude2", "suppressed": true})
    );
    assert_eq!(info["units"], "mm");
}

#[test]
fn no_open_document_is_an_error_that_says_what_to_do() {
    let r = registry();
    let mut s = Session::new();
    let e = run(&r, &mut s, "document.info", json!({}));
    assert_eq!(e["error"]["code"], "no_document");
    assert!(
        e["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("document.open")
    );
}

#[test]
fn a_module_keeps_its_own_state_in_the_session() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.count", json!({}));
    assert_eq!(
        run(&r, &mut s, "test.count", json!({}))["result"]["calls"],
        2
    );
}

#[test]
fn files_are_only_written_inside_the_project_folder() {
    let dir = std::env::temp_dir().join(format!("sf-core-project-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    let inside = s.resolve_path("sub/a.sforge", true).unwrap();
    assert!(inside.starts_with(&dir));
    assert_eq!(
        s.resolve_path("./sub/../b.sforge", true).unwrap(),
        dir.join("b.sforge")
    );
    for outside in ["../x.sforge", "/etc/x.sforge", "sub/../../x.sforge"] {
        let e = s.resolve_path(outside, true).unwrap_err();
        assert_eq!(e.code, "outside_project", "{outside}");
    }
    // reading is not restricted, only writing
    assert!(s.resolve_path("/etc/hostname", false).is_ok());
    assert_eq!(s.resolve_path("", true).unwrap_err().code, "invalid_input");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_session_host_runs_commands_for_callers_on_other_threads() {
    let host = std::sync::Arc::new(SessionHost::spawn(|| {
        let mut s = Session::new();
        s.add_document(Document::new(DocKind::Part), None);
        (registry(), s)
    }));
    let handles: Vec<_> = (0..8)
        .map(|n| {
            let host = std::sync::Arc::clone(&host);
            std::thread::spawn(move || {
                host.call("test.set", json!({"key": format!("k{n}"), "value": n}))
            })
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap()["ok"], json!(true));
    }
    let info = host.call("document.info", json!({}));
    assert_eq!(info["result"]["kind"], "part");
    let h = host.call("session.history", json!({}));
    assert_eq!(h["result"]["undo"].as_array().unwrap().len(), 8);
    let crashed = host.call("test.set_then_panic", json!({"key": "a", "value": 1}));
    assert_eq!(crashed["error"]["code"], "internal_error");
    assert_eq!(host.call("test.noop", json!({}))["ok"], json!(true));
}

#[test]
fn closing_the_active_document_activates_another() {
    let (r, mut s) = session_with_a_part();
    s.add_document(Document::new(DocKind::Part), None);
    assert_eq!(s.active(), Some("doc2"));
    let closed = run(&r, &mut s, "document.close", json!({}));
    assert_eq!(closed["result"]["active"], "doc1");
    assert_eq!(s.active(), Some("doc1"));
    run(&r, &mut s, "document.close", json!({}));
    assert_eq!(s.active(), None);
    assert_eq!(
        run(&r, &mut s, "document.info", json!({}))["error"]["code"],
        "no_document"
    );
}

#[test]
fn history_lists_steps_in_the_order_they_were_made() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    run(
        &r,
        &mut s,
        "session.begin_group",
        json!({"label": "second"}),
    );
    run(&r, &mut s, "test.set", json!({"key": "b", "value": 1}));
    run(&r, &mut s, "session.end_group", json!({}));
    let h = run(&r, &mut s, "session.history", json!({}))["result"].clone();
    assert_eq!(h["undo"], json!(["test.set", "second"]));
    run(&r, &mut s, "session.undo", json!({}));
    run(&r, &mut s, "session.undo", json!({}));
    let h = run(&r, &mut s, "session.history", json!({}))["result"].clone();
    assert_eq!(
        h["redo"],
        json!(["second", "test.set"]),
        "the next one to redo is last, like the undo list"
    );
}

#[test]
fn an_empty_group_leaves_no_step() {
    let (r, mut s) = session_with_a_part();
    run(
        &r,
        &mut s,
        "session.begin_group",
        json!({"label": "nothing"}),
    );
    run(&r, &mut s, "test.noop", json!({}));
    run(&r, &mut s, "session.end_group", json!({}));
    assert_eq!(
        run(&r, &mut s, "session.history", json!({}))["result"]["undo"],
        json!([])
    );
}

#[test]
#[should_panic(expected = "registered twice")]
fn two_commands_with_one_name_is_a_bug_found_at_start() {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    register_core(&mut r);
}

#[test]
fn command_names_are_module_dot_verb_so_front_ends_can_swap_the_dot() {
    for bad in [
        "nodot",
        "Upper.case",
        "a.b.c",
        ".verb",
        "mod.",
        "mod.Verb",
        "mo_d.verb",
        "mod.verb1",
    ] {
        let result = std::panic::catch_unwind(|| {
            let mut r = CommandRegistry::new();
            r.add(
                "t",
                bad,
                CommandKind::Read,
                "x",
                |_: &mut Session, _: NoInput| Ok(Output::new(json!({}))),
            );
        });
        assert!(result.is_err(), "{bad} was accepted");
    }
    let mut r = CommandRegistry::new();
    r.add(
        "t",
        "mod.verb_two",
        CommandKind::Read,
        "x",
        |_: &mut Session, _: NoInput| Ok(Output::new(json!({}))),
    );
}

#[test]
fn the_catalog_says_which_commands_are_destructive_or_write_files() {
    let (mut r, mut s) = session_with_a_part();
    r.mark_destructive("test.set");
    r.mark_writes_files("test.get");
    let list = run(&r, &mut s, "commands.list", json!({}))["result"]["commands"].clone();
    let find = |n: &str| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == n)
            .unwrap()
            .clone()
    };
    assert_eq!(find("test.set")["destructive"], json!(true));
    assert_eq!(find("test.set")["writes_files"], json!(false));
    assert_eq!(find("test.get")["writes_files"], json!(true));
    assert_eq!(find("document.close")["destructive"], json!(true));
    assert_eq!(find("document.info")["destructive"], json!(false));
}

#[test]
fn undo_takes_back_content_and_never_opens_or_closes_documents() {
    let (r, mut s) = session_with_a_part();
    // a group that begins before a second document is made: undoing it must not close that
    run(&r, &mut s, "session.begin_group", json!({"label": "work"}));
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    s.add_document(Document::new(DocKind::Part), None);
    run(&r, &mut s, "test.set", json!({"key": "b", "value": 2}));
    run(&r, &mut s, "session.end_group", json!({}));
    assert_eq!(s.ids(), ["doc1", "doc2"]);
    run(&r, &mut s, "session.undo", json!({}));
    assert_eq!(
        s.ids(),
        ["doc1", "doc2"],
        "undo does not close what the group opened"
    );
    assert_eq!(s.active(), Some("doc2"));
    assert_eq!(
        value_of(&r, &mut s, "b"),
        Value::Null,
        "the content of doc2 went back"
    );
    let a = run(&r, &mut s, "test.get", json!({"key": "a", "doc": "doc1"}));
    assert_eq!(a["result"]["value"], Value::Null, "and doc1's");
    run(&r, &mut s, "session.redo", json!({}));
    assert_eq!(value_of(&r, &mut s, "b"), json!(2));
}

#[test]
fn undo_does_not_reopen_a_document_that_was_closed() {
    let (r, mut s) = session_with_a_part();
    s.add_document(Document::new(DocKind::Part), None);
    run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "a", "value": 1, "doc": "doc1"}),
    );
    run(
        &r,
        &mut s,
        "document.close",
        json!({"doc": "doc1", "discard": true}),
    );
    assert_eq!(s.ids(), ["doc2"]);
    // there is nothing to put back, and the step is spent without bringing doc1 back
    assert_eq!(
        run(&r, &mut s, "session.undo", json!({}))["ok"],
        json!(true)
    );
    assert_eq!(s.ids(), ["doc2"]);
    assert_eq!(s.active(), Some("doc2"));
}

#[test]
fn undo_leaves_file_names_and_the_saved_state_alone() {
    let (r, mut s) = session_with_a_part();
    run(&r, &mut s, "test.set", json!({"key": "a", "value": 1}));
    s.mark_saved("doc1", std::path::PathBuf::from("/somewhere/part.sforge"));
    run(&r, &mut s, "session.undo", json!({}));
    assert_eq!(
        s.entry(None).unwrap().1.path.as_deref(),
        Some(std::path::Path::new("/somewhere/part.sforge"))
    );
}

#[test]
fn a_closed_document_does_not_stop_the_others_going_back() {
    let (r, mut s) = session_with_a_part();
    s.add_document(Document::new(DocKind::Part), None);
    run(&r, &mut s, "session.begin_group", json!({"label": "both"}));
    run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "a", "value": 1, "doc": "doc1"}),
    );
    run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "b", "value": 2, "doc": "doc2"}),
    );
    run(&r, &mut s, "session.end_group", json!({}));
    run(
        &r,
        &mut s,
        "document.close",
        json!({"doc": "doc1", "discard": true}),
    );
    run(&r, &mut s, "session.undo", json!({}));
    assert_eq!(s.ids(), ["doc2"]);
    assert_eq!(
        value_of(&r, &mut s, "b"),
        Value::Null,
        "doc2 went back although doc1 was gone"
    );
}

#[test]
fn an_edition_hides_what_is_for_industry_and_refuses_it_and_the_full_one_brings_it_back() {
    use sf_core::command::{Edition, Tier};
    let mut r = registry();
    r.add(
        "shop",
        "shop.bend",
        CommandKind::Read,
        "Bend sheet metal.",
        |_: &mut Session, _: NoInput| Ok(Output::new(json!({"bent": true}))),
    );
    r.mark_module_tier("shop", Tier::Industrial);
    let mut s = Session::new();
    // by default everything is there, and each command says who it is for
    let listed = |r: &CommandRegistry, name: &str| r.specs().iter().any(|c| c.name == name);
    assert!(listed(&r, "shop.bend") && listed(&r, "test.get"));
    let spec = run(&r, &mut s, "commands.list", json!({}));
    let tiers: std::collections::HashMap<String, String> = spec["result"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["name"].as_str().unwrap().to_owned(),
                c["tier"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        (tiers["shop.bend"].as_str(), tiers["test.get"].as_str()),
        ("industrial", "basic")
    );
    assert_eq!(run(&r, &mut s, "shop.bend", json!({}))["ok"], json!(true));

    r.set_edition(Edition::Basic);
    assert!(!listed(&r, "shop.bend"), "gone from the list");
    assert!(
        listed(&r, "test.get") && listed(&r, "document.info"),
        "what everyone uses stays"
    );
    let refused = run(&r, &mut s, "shop.bend", json!({}));
    assert_eq!(refused["error"]["code"], "not_in_edition");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("full edition")
    );

    // nothing was removed
    r.set_edition(Edition::Full);
    assert_eq!(
        run(&r, &mut s, "shop.bend", json!({}))["result"]["bent"],
        json!(true)
    );
    assert_eq!(r.edition(), Edition::Full);
}
