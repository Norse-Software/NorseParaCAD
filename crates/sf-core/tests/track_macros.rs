#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Read-only documents, the log of changes, the lifecycle state and macros, tested with small
//! commands of their own (the real geometry is in sf-assembly's `file_management` test).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{
    CommandError, CommandKind, CommandRegistry, NoInput, Output, register_core,
};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    key: String,
    value: Value,
    doc: Option<String>,
}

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
        "test.fail",
        CommandKind::Write,
        "Always fails.",
        |_: &mut Session, _: NoInput| Err(CommandError::new("nope", "this step cannot work")),
    );
    r.add(
        "test",
        "test.look",
        CommandKind::Read,
        "Only looks.",
        |_: &mut Session, _: NoInput| Ok(Output::new(json!({}))),
    );
    r.add(
        "view",
        "view.zoom",
        CommandKind::Session,
        "Moves the camera.",
        |_: &mut Session, _: NoInput| Ok(Output::new(json!({}))),
    );
    r.add(
        "test",
        "test.new",
        CommandKind::Session,
        "Open an empty part.",
        |s: &mut Session, _: NoInput| {
            let id = s.add_document(Document::new(DocKind::Part), None);
            Ok(Output::new(json!({"doc": id})))
        },
    );
    r
}

fn session(name: &str) -> (CommandRegistry, Session, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-core-track-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = registry();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(std::rc::Rc::new(registry()));
    s.add_document(Document::new(DocKind::Part), None);
    (r, s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn set(r: &CommandRegistry, s: &mut Session, key: &str, value: Value) -> Value {
    run(r, s, "test.set", json!({"key": key, "value": value}))
}

// ---------------------------------------------------------------- read-only

#[test]
fn a_read_only_document_refuses_edits_with_a_plain_message_and_is_left_alone() {
    let (r, mut s, _) = session("readonly");
    ok(&set(&r, &mut s, "a", json!(1)));
    let before = s.entry(None).unwrap().1.doc.clone();
    let steps = s.history().0.len();
    ok(&run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"read_only": true}),
    ));
    let refused = set(&r, &mut s, "a", json!(2));
    assert_eq!(code(&refused), "read_only");
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("read-only") && message.contains("doc1"),
        "{message}"
    );
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("Save a copy")
    );
    // nothing changed, no undo step, nothing logged
    let now = &s.entry(None).unwrap().1.doc;
    assert_eq!(now.model, before.model);
    assert_eq!(s.history().0.len(), steps);
    let log = run(&r, &mut s, "document.history", json!({}));
    assert!(
        ok(&log)["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["c"] != "test.set" || e["a"] != "{\"key\":\"a\",\"value\":2}")
    );
    assert_eq!(ok(&log)["read_only"], true);
    // the other documents are not affected
    let other = ok(&run(&r, &mut s, "test.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "b", "value": 1, "doc": other}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.activate",
        json!({"doc": "doc1"}),
    ));
    // looking still works, and so does turning it off
    ok(&run(&r, &mut s, "test.look", json!({})));
    assert_eq!(
        ok(&run(&r, &mut s, "document.info", json!({"doc": "doc1"})))["read_only"],
        true
    );
    ok(&run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"doc": "doc1", "read_only": false}),
    ));
    ok(&set(&r, &mut s, "a", json!(3)));
    assert_eq!(s.entry(Some("doc1")).unwrap().1.doc.model["a"], 3);
}

#[test]
fn a_file_the_disk_keeps_read_only_cannot_be_unlocked_from_inside() {
    let (r, mut s, _) = session("locked");
    s.set_locked("doc1", true);
    assert_eq!(code(&set(&r, &mut s, "a", json!(1))), "read_only");
    let e = run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"read_only": false}),
    );
    assert_eq!(code(&e), "locked_on_disk");
    assert_eq!(
        ok(&run(&r, &mut s, "document.list", json!({})))["documents"][0]["read_only"],
        true
    );
}

// -------------------------------------------------------------- change log

#[test]
fn every_change_is_logged_with_who_and_which_command_and_nothing_else() {
    let (r, mut s, _) = session("log");
    ok(&run(
        &r,
        &mut s,
        "document.set_user_name",
        json!({"name": "Ragnhild"}),
    ));
    ok(&set(&r, &mut s, "width", json!(20)));
    ok(&run(&r, &mut s, "test.look", json!({})));
    ok(&run(&r, &mut s, "view.zoom", json!({})));
    assert_eq!(code(&run(&r, &mut s, "test.fail", json!({}))), "nope");
    ok(&set(&r, &mut s, "depth", json!(5)));
    let log = run(&r, &mut s, "document.history", json!({}));
    let entries = ok(&log)["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{log}");
    assert_eq!(entries[0]["c"], "test.set");
    assert_eq!(entries[0]["u"], "Ragnhild");
    assert!(entries[0]["a"].as_str().unwrap().contains("\"width\""));
    assert!(entries[1]["a"].as_str().unwrap().contains("\"depth\""));
    // the time is an ISO time not before the year this was written
    let t = entries[0]["t"].as_str().unwrap();
    assert!(
        t.len() == 25 && t.as_bytes()[4] == b'-' && t.as_str_year() >= 2026,
        "{t}"
    );
    assert_eq!(ok(&log)["user"], "Ragnhild");
    // undo does not take the note away
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let after = run(&r, &mut s, "document.history", json!({"last": 1}));
    assert_eq!(ok(&after)["total"], 2);
    assert_eq!(ok(&after)["entries"].as_array().unwrap().len(), 1);
}

trait Year {
    fn as_str_year(&self) -> u32;
}
impl Year for &str {
    fn as_str_year(&self) -> u32 {
        self[..4].parse().unwrap()
    }
}

#[test]
fn the_log_keeps_only_the_last_five_hundred_entries_when_it_goes_into_the_file() {
    let (r, mut s, _) = session("cap");
    for i in 0..sf_core::track::MAX_ENTRIES + 7 {
        ok(&set(&r, &mut s, "n", json!(i)));
    }
    let log = run(&r, &mut s, "document.history", json!({}));
    let entries = ok(&log)["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 500);
    // the oldest seven are the ones gone
    assert!(
        entries[0]["a"].as_str().unwrap().contains("\"value\":7}"),
        "{}",
        entries[0]
    );
    assert!(
        entries[499]["a"]
            .as_str()
            .unwrap()
            .contains("\"value\":506}")
    );
    sf_core::track::flush(&mut s, "doc1");
    let member = &s.entry(None).unwrap().1.doc.extra["history.json"];
    assert_eq!(member["entries"].as_array().unwrap().len(), 500);
}

#[test]
fn the_log_in_a_file_is_read_back_and_added_to() {
    let (r, mut s, _) = session("reload");
    ok(&set(&r, &mut s, "a", json!(1)));
    sf_core::track::flush(&mut s, "doc1");
    // a document that arrives with the member (as one read from a file does)
    let doc = s.entry(None).unwrap().1.doc.clone();
    let id = s.add_document(doc, None);
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "b", "value": 2, "doc": id}),
    ));
    let log = run(&r, &mut s, "document.history", json!({"doc": id}));
    let entries = ok(&log)["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{log}");
    assert!(entries[0]["a"].as_str().unwrap().contains("\"a\""));
    assert!(entries[1]["a"].as_str().unwrap().contains("\"b\""));
}

// --------------------------------------------------------------- lifecycle

#[test]
fn the_lifecycle_state_is_kept_in_the_properties_and_is_one_undo_step() {
    let (r, mut s, _) = session("state");
    assert_eq!(
        ok(&run(&r, &mut s, "document.info", json!({})))["state"],
        "Draft"
    );
    ok(&run(
        &r,
        &mut s,
        "document.set_state",
        json!({"state": "in review"}),
    ));
    assert_eq!(
        s.entry(None).unwrap().1.doc.model["properties"]["Lifecycle"],
        "In review"
    );
    ok(&run(
        &r,
        &mut s,
        "document.set_state",
        json!({"state": "Released"}),
    ));
    assert_eq!(
        ok(&run(&r, &mut s, "document.list", json!({})))["documents"][0]["state"],
        "Released"
    );
    let bad = run(
        &r,
        &mut s,
        "document.set_state",
        json!({"state": "Finished"}),
    );
    assert_eq!(code(&bad), "invalid_state");
    assert!(
        bad["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("Draft, In review or Released")
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(
        ok(&run(&r, &mut s, "document.info", json!({})))["state"],
        "In review"
    );
    // a read-only document keeps its state
    ok(&run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"read_only": true}),
    ));
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "document.set_state",
            json!({"state": "Draft"})
        )),
        "read_only"
    );
}

// ------------------------------------------------------------------ macros

fn record_three(r: &CommandRegistry, s: &mut Session) {
    ok(&run(r, s, "macro.record_start", json!({})));
    ok(&set(r, s, "width", json!(20)));
    ok(&run(r, s, "test.look", json!({})));
    ok(&run(r, s, "view.zoom", json!({})));
    ok(&run(r, s, "document.set_user_name", json!({"name": "X"})));
    ok(&run(
        r,
        s,
        "test.set",
        json!({"key": "depth", "value": 10, "doc": "doc1"}),
    ));
    ok(&set(r, s, "height", json!(5)));
}

#[test]
fn a_recording_keeps_the_commands_that_changed_something_and_nothing_that_only_looked() {
    let (r, mut s, dir) = session("record");
    record_three(&r, &mut s);
    assert_eq!(ok(&run(&r, &mut s, "macro.status", json!({})))["steps"], 3);
    let stopped = run(
        &r,
        &mut s,
        "macro.record_stop",
        json!({"name": "box", "note": "a box"}),
    );
    let steps = ok(&stopped)["recorded"].as_array().unwrap();
    assert_eq!(steps.len(), 3, "{stopped}");
    assert_eq!(
        steps[0],
        json!({"command": "test.set", "args": {"key": "width", "value": 20}})
    );
    // naming the active document means "the document it is played in"
    assert_eq!(steps[1]["args"], json!({"key": "depth", "value": 10}));
    let file = dir.join("macros/box.sfmacro");
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(saved["steps"].as_array().unwrap().len(), 3);
    assert_eq!(saved["note"], "a box");
    assert_eq!(
        ok(&run(&r, &mut s, "macro.list", json!({})))["macros"][0]["name"],
        "box"
    );
    assert_eq!(
        code(&run(&r, &mut s, "macro.record_stop", json!({}))),
        "not_recording"
    );
}

#[test]
fn playing_a_macro_in_another_document_gives_the_same_model_in_one_undo_step() {
    let (r, mut s, _) = session("play");
    record_three(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "macro.record_stop",
        json!({"name": "box"}),
    ));
    let fresh = ok(&run(&r, &mut s, "test.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let steps_before = s.history().0.len();
    let played = run(&r, &mut s, "macro.play", json!({"macro": "box"}));
    assert_eq!(ok(&played)["played"], 3, "{played}");
    let model = &s.entry(Some(&fresh)).unwrap().1.doc.model;
    assert_eq!(
        (&model["width"], &model["depth"], &model["height"]),
        (&json!(20), &json!(10), &json!(5))
    );
    // one step for the whole macro, labelled with its name
    let (undo, _) = s.history();
    assert_eq!(undo.len(), steps_before + 1, "{undo:?}");
    assert_eq!(undo.last().unwrap(), "Macro box");
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let model = &s.entry(Some(&fresh)).unwrap().1.doc.model;
    assert!(model.get("width").is_none() && model.get("height").is_none());
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(s.entry(Some(&fresh)).unwrap().1.doc.model["height"], 5);
    // playing is not recorded again when a recording is on... it is refused instead
    ok(&run(&r, &mut s, "macro.record_start", json!({})));
    assert_eq!(
        code(&run(&r, &mut s, "macro.play", json!({"macro": "box"}))),
        "recording"
    );
}

#[test]
fn a_step_that_fails_stops_the_macro_and_says_which_step_it_was() {
    let (r, mut s, _) = session("fail");
    let steps = json!([
        {"command": "test.set", "args": {"key": "a", "value": 1}},
        {"command": "test.set", "args": {"key": "b", "value": 2}},
        {"command": "test.fail", "args": {}},
        {"command": "test.set", "args": {"key": "c", "value": 3}},
    ]);
    let before = s.history().0.len();
    let e = run(&r, &mut s, "macro.play", json!({"steps": steps}));
    assert_eq!(code(&e), "macro_failed");
    let message = e["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("Step 3 of 4") && message.contains("this step cannot work"),
        "{message}"
    );
    assert!(message.contains("Steps 1 to 2 were done"), "{message}");
    assert_eq!(e["error"]["details"]["step"], 3);
    let model = &s.entry(None).unwrap().1.doc.model;
    assert_eq!(
        (model.get("a"), model.get("b"), model.get("c")),
        (Some(&json!(1)), Some(&json!(2)), None)
    );
    // the steps that ran are one undo step
    assert_eq!(s.history().0.len(), before + 1);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(s.entry(None).unwrap().1.doc.model.get("a").is_none());
    // a macro cannot run macros, and an unknown command is a step that fails
    let nested = run(
        &r,
        &mut s,
        "macro.play",
        json!({"steps": [{"command": "macro.play", "args": {}}]}),
    );
    assert_eq!(code(&nested), "invalid_macro");
    let unknown = run(
        &r,
        &mut s,
        "macro.play",
        json!({"steps": [{"command": "test.nothing", "args": {}}]}),
    );
    assert!(
        unknown["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Step 1 of 1")
    );
}

#[test]
fn a_marked_argument_is_asked_for_when_the_macro_is_played() {
    let (r, mut s, _) = session("variables");
    record_three(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "macro.record_stop",
        json!({"name": "box"}),
    ));
    let marked = run(
        &r,
        &mut s,
        "macro.set_variable",
        json!({"name": "box", "variable": "size", "step": 1, "pointer": "/value", "prompt": "Width (mm)"}),
    );
    assert_eq!(ok(&marked)["variables"][0]["default"], 20);
    // the same variable in a second place
    ok(&run(
        &r,
        &mut s,
        "macro.set_variable",
        json!({"name": "box", "variable": "size", "step": 3, "pointer": "/value"}),
    ));
    let bad = run(
        &r,
        &mut s,
        "macro.set_variable",
        json!({"name": "box", "variable": "q", "step": 1, "pointer": "/nope"}),
    );
    assert_eq!(code(&bad), "invalid_input");
    let fresh = ok(&run(&r, &mut s, "test.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&run(
        &r,
        &mut s,
        "macro.play",
        json!({"macro": "box", "variables": {"size": 7}}),
    ));
    let model = &s.entry(Some(&fresh)).unwrap().1.doc.model;
    assert_eq!(
        (&model["width"], &model["height"], &model["depth"]),
        (&json!(7), &json!(7), &json!(10))
    );
    // left out: the recorded value
    let again = ok(&run(&r, &mut s, "test.new", json!({})))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(&run(&r, &mut s, "macro.play", json!({"macro": "box"})));
    assert_eq!(s.entry(Some(&again)).unwrap().1.doc.model["width"], 20);
    let unknown = run(
        &r,
        &mut s,
        "macro.play",
        json!({"macro": "box", "variables": {"nope": 1}}),
    );
    assert_eq!(code(&unknown), "unknown_variable");
    assert!(unknown["error"]["hint"].as_str().unwrap().contains("size"));
}

#[test]
fn macros_can_be_listed_renamed_and_deleted() {
    let (r, mut s, dir) = session("manage");
    record_three(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "macro.record_stop",
        json!({"name": "first"}),
    ));
    ok(&run(&r, &mut s, "macro.save", json!({"name": "second"})));
    let names = |s: &mut Session| -> Vec<String> {
        ok(&run(&registry(), s, "macro.list", json!({})))["macros"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(&mut s), ["first", "second"]);
    ok(&run(
        &r,
        &mut s,
        "macro.rename",
        json!({"name": "first", "new_name": "Alpha"}),
    ));
    assert_eq!(names(&mut s), ["Alpha", "second"]);
    assert!(
        dir.join("macros/Alpha.sfmacro").exists() && !dir.join("macros/first.sfmacro").exists()
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "macro.rename",
            json!({"name": "Alpha", "new_name": "second"})
        )),
        "macro_exists"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "macro.rename",
            json!({"name": "Alpha", "new_name": "../evil"})
        )),
        "invalid_name"
    );
    ok(&run(&r, &mut s, "macro.delete", json!({"name": "second"})));
    assert_eq!(names(&mut s), ["Alpha"]);
    let gone = run(&r, &mut s, "macro.play", json!({"macro": "second"}));
    assert_eq!(code(&gone), "unknown_macro");
    assert!(
        gone["error"]["message"]
            .as_str()
            .unwrap()
            .contains("second")
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "macro.save",
            json!({"name": "ok", "steps": []})
        )),
        "empty_recording"
    );
}

// ------------------------------------------- what the log must not carry

#[test]
fn the_log_names_the_default_user_never_the_login_name_and_keeps_no_folders() {
    let (r, mut s, _) = session("privacy");
    // no name has been set: the entry says "user", whoever is logged in on this machine
    ok(&set(&r, &mut s, "width", json!(20)));
    // a path given as an argument is cut down to its file name, with either kind of slash
    ok(&set(
        &r,
        &mut s,
        "file",
        json!("/home/someone/projects/part.step"),
    ));
    ok(&set(
        &r,
        &mut s,
        "files",
        json!([
            "~/work/a.stl",
            "C:\\Users\\someone\\b.dxf",
            "relative/c.svg"
        ]),
    ));
    let log = run(&r, &mut s, "document.history", json!({}));
    let entries = ok(&log)["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 3, "{log}");
    assert!(entries.iter().all(|e| e["u"] == "user"), "{log}");
    assert_eq!(ok(&log)["user"], "user");
    assert_eq!(entries[0]["a"], r#"{"key":"width","value":20}"#);
    assert_eq!(entries[1]["a"], r#"{"key":"file","value":"part.step"}"#);
    assert_eq!(
        entries[2]["a"],
        r#"{"key":"files","value":["a.stl","b.dxf","relative/c.svg"]}"#
    );
    // nothing in the log is the login name or a home folder
    let text = log.to_string();
    for key in ["USER", "LOGNAME", "USERNAME"] {
        if let Ok(name) = std::env::var(key)
            && name.len() > 2
            && name != "user"
        {
            assert!(!text.contains(&name), "{key} = {name} is in {text}");
        }
    }
    assert!(
        !text.contains("/home/") && !text.contains("Users"),
        "{text}"
    );
    // a name set on purpose is used, and an empty one goes back to the default
    ok(&run(
        &r,
        &mut s,
        "document.set_user_name",
        json!({"name": "Ragnhild"}),
    ));
    ok(&set(&r, &mut s, "depth", json!(5)));
    ok(&run(
        &r,
        &mut s,
        "document.set_user_name",
        json!({"name": " "}),
    ));
    ok(&set(&r, &mut s, "height", json!(6)));
    let log = run(&r, &mut s, "document.history", json!({}));
    let who: Vec<_> = ok(&log)["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["u"].as_str().unwrap())
        .collect();
    assert_eq!(who, ["user", "user", "user", "Ragnhild", "user"]);
}
