#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The gate and a batch: every command in it is judged as if it came by itself, before anything
//! runs, whichever way the batch comes in. Most of these tests try to get round that.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::scratch;
use serde_json::{Value, json};
use sf_core::host::SessionHost;
use sf_mcp::gate::{Gate, Outcome, PendingView, WriteLevel};
use sf_mcp::local::{LocalServer, serve_local};
use sf_mcp::start_session;

/// The person's session with two parts, `doc1` in front, and an agent on the socket.
struct World {
    host: Arc<SessionHost>,
    gate: Gate,
    _server: LocalServer,
    write: UnixStream,
    read: BufReader<UnixStream>,
    next: u64,
}

/// How the person answers what the gate asks.
#[derive(Clone, Copy, PartialEq)]
enum Person {
    Allows,
    Always,
    Refuses,
}

impl World {
    fn new(name: &str, level: WriteLevel) -> World {
        let project = scratch(&format!("batch-{name}"));
        let run_dir = project.join("run");
        let host = Arc::new(start_session(Some(project)));
        let gate = Gate::new(level);
        let server = serve_local(Arc::clone(&host), gate.clone(), &run_dir).unwrap();
        for title in ["One", "Two"] {
            let r = host.call_as("gui", "part.new", json!({"title": title}));
            assert_eq!(r["ok"], json!(true), "{r}");
            host.call_as("gui", "param.set", json!({"name": "w", "expression": 60}));
            host.call_as("gui", "param.set", json!({"name": "old", "expression": 1}));
        }
        host.call_as("gui", "document.activate", json!({"doc": "doc1"}));
        gate.set_active_doc(Some("doc1"));
        let key = std::fs::read_to_string(&server.key_file).unwrap();
        let stream = UnixStream::connect(&server.socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut write = stream.try_clone().unwrap();
        let mut read = BufReader::new(stream);
        writeln!(write, "KEY {}", key.trim()).unwrap();
        let mut line = String::new();
        read.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), "OK");
        let mut w = World {
            host,
            gate,
            _server: server,
            write,
            read,
            next: 1,
        };
        w.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}),
        );
        writeln!(
            w.write,
            "{}",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        w
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        writeln!(
            self.write,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )
        .unwrap();
        loop {
            let mut line = String::new();
            assert!(self.read.read_line(&mut line).unwrap() > 0, "cut off");
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    fn tool(&mut self, tool: &str, args: Value) -> Value {
        self.request("tools/call", json!({"name": tool, "arguments": args}))["result"]["structuredContent"]
            .clone()
    }

    /// Call a tool while a person answers everything that waits; gives the answer and what the
    /// person was asked.
    fn asked(&mut self, tool: &str, args: Value, person: Person) -> (Value, Vec<PendingView>) {
        let done = Arc::new(AtomicBool::new(false));
        let (gate, over) = (self.gate.clone(), Arc::clone(&done));
        let at_the_window = std::thread::spawn(move || {
            let mut seen = Vec::new();
            while !over.load(Ordering::SeqCst) {
                if let Some(p) = gate.view().pending.first().cloned() {
                    match person {
                        Person::Allows => gate.approve(p.id),
                        Person::Always => gate.approve_always(p.id),
                        Person::Refuses => gate.deny(p.id),
                    };
                    seen.push(p);
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            seen
        });
        let v = self.tool(tool, args);
        done.store(true, Ordering::SeqCst);
        (v, at_the_window.join().unwrap())
    }

    /// The parameters of both documents, and how many steps can be undone.
    fn state(&self) -> Value {
        let list = |doc: &str| {
            let r = self.host.call("param.list", json!({"doc": doc}));
            r["result"]["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p["name"].as_str().unwrap().to_owned(), p["value"].clone()))
                .collect::<serde_json::Map<_, _>>()
        };
        let undo = self.host.call("session.history", json!({}))["result"]["undo"].clone();
        json!({"doc1": list("doc1"), "doc2": list("doc2"), "undo": undo})
    }
}

fn set(doc: &str, w: u32) -> Value {
    json!({"command": "param.set", "args": {"doc": doc, "name": "w", "expression": w}})
}

fn remove(doc: &str) -> Value {
    json!({"command": "param.remove", "args": {"doc": doc, "name": "old"}})
}

fn batch(steps: Vec<Value>) -> Value {
    json!({"label": "Work", "steps": steps})
}

/// The same batch by every way in: the tool, and `commands_run` with either name and with the
/// input as an object or as text.
fn ways_in(b: &Value) -> Vec<(&'static str, Value)> {
    vec![
        ("commands_batch", b.clone()),
        (
            "commands_run",
            json!({"command": "commands.batch", "args": b}),
        ),
        (
            "commands_run",
            json!({"command": "commands_batch", "args": b}),
        ),
        (
            "commands_run",
            json!({"command": " commands.batch ", "args": b.to_string()}),
        ),
        (
            "commands_batch",
            json!({"label": b["label"], "steps": b["steps"].to_string()}),
        ),
    ]
}

#[test]
fn with_the_level_at_never_no_way_in_changes_anything_but_looking_is_free() {
    let mut w = World::new("never", WriteLevel::Never);
    let before = w.state();
    let look = json!({"command": "param.list"});
    for (tool, args) in ways_in(&batch(vec![look.clone(), set("doc1", 70)])) {
        let (v, seen) = w.asked(tool, args, Person::Allows);
        assert_eq!(v["error"]["code"], "agent_writes_off", "{v}");
        let said = v["error"]["message"].as_str().unwrap();
        assert!(
            said.contains("Step 1") && said.contains("param.set"),
            "{said}"
        );
        assert!(seen.is_empty(), "never does not ask");
        assert_eq!(w.state(), before);
    }
    let log = w.gate.view().log;
    let e = log.last().unwrap();
    assert_eq!(
        (e.command.as_str(), &e.outcome),
        ("commands.batch", &Outcome::Blocked)
    );
    assert_eq!(e.detail, "param.list, param.set");
    // a batch that only looks is a look
    let v = w.tool("commands_batch", batch(vec![look.clone(), look]));
    assert_eq!(v["ok"], json!(true), "{v}");
}

#[test]
fn one_step_that_removes_makes_the_whole_batch_wait_and_the_person_sees_every_step() {
    let mut w = World::new("ask", WriteLevel::AskDestructive);
    let before = w.state();
    let mut steps: Vec<Value> = (61..75).map(|n| set("doc1", n)).collect();
    steps.push(remove("doc1"));
    for (tool, args) in ways_in(&batch(steps.clone())) {
        let (v, seen) = w.asked(tool, args, Person::Refuses);
        assert_eq!(v["error"]["code"], "refused_by_person", "{v}");
        assert_eq!(w.state(), before, "nothing ran before the person answered");
        assert_eq!(seen.len(), 1, "one request for all of it");
        let p = &seen[0];
        assert_eq!(p.command, "commands.batch");
        assert!(p.destructive && !p.can_always);
        let lines: Vec<&str> = p.input.lines().collect();
        assert_eq!(lines.len(), steps.len() + 1, "{}", p.input);
        for (at, s) in steps.iter().enumerate() {
            let line = lines[at + 1];
            assert!(line.starts_with(&format!("{at}. {}", s["command"].as_str().unwrap())));
            assert!(line.ends_with(&s["args"].to_string()), "{line}");
        }
        assert!(lines[15].contains("takes something away") && !lines[1].contains("takes"));
    }
    let (v, _) = w.asked("commands_batch", batch(steps), Person::Allows);
    assert_eq!(v["ok"], json!(true), "{v}");
    let now = w.state();
    assert_eq!(now["doc1"], json!({"w": 74.0}));
    let undo = now["undo"].as_array().unwrap();
    assert_eq!(undo.len(), before["undo"].as_array().unwrap().len() + 1);
    assert_eq!(undo.last().unwrap(), "Work");
    let e = w.gate.view().log.last().unwrap().clone();
    assert_eq!(
        (e.detail.as_str(), &e.outcome),
        ("param.set x14, param.remove", &Outcome::Done(true))
    );
    // without the removal it does not wait at this level
    let (v, seen) = w.asked(
        "commands_batch",
        batch(vec![set("doc1", 80)]),
        Person::Refuses,
    );
    assert_eq!((&v["ok"], seen.len()), (&json!(true), 0), "{v}");
}

#[test]
fn allowing_a_batch_for_good_allows_neither_the_batch_nor_what_is_in_it() {
    let mut w = World::new("always", WriteLevel::AskAlways);
    let work = batch(vec![set("doc1", 70)]);
    let (v, seen) = w.asked("commands_batch", work.clone(), Person::Always);
    assert_eq!((&v["ok"], seen.len()), (&json!(true), 1), "{v}");
    assert!(!seen[0].destructive && !seen[0].can_always);
    assert!(
        w.gate.view().always.is_empty(),
        "{:?}",
        w.gate.view().always
    );
    // the command by itself, and the same batch again, are asked about
    let (v, seen) = w.asked(
        "param_set",
        set("doc1", 71)["args"].clone(),
        Person::Refuses,
    );
    assert_eq!(
        (&v["error"]["code"], seen.len()),
        (&json!("refused_by_person"), 1)
    );
    let (v, seen) = w.asked("commands_batch", work, Person::Refuses);
    assert_eq!(
        (&v["error"]["code"], seen.len()),
        (&json!("refused_by_person"), 1)
    );

    // what the person did allow for good counts for the steps that are that command, and for
    // no other step
    let (_, seen) = w.asked("param_set", set("doc1", 72)["args"].clone(), Person::Always);
    assert!(seen[0].can_always);
    let (v, seen) = w.asked(
        "commands_batch",
        batch(vec![set("doc1", 73)]),
        Person::Refuses,
    );
    assert_eq!((&v["ok"], seen.len()), (&json!(true), 0), "{v}");
    let state = json!({"command": "document.set_state", "args": {"state": "Released"}});
    let (v, seen) = w.asked(
        "commands_batch",
        batch(vec![set("doc1", 74), state]),
        Person::Refuses,
    );
    assert_eq!(
        (&v["error"]["code"], seen.len()),
        (&json!("refused_by_person"), 1)
    );
    assert_eq!(w.state()["doc1"]["w"], json!(73.0));
}

#[test]
fn a_document_the_agent_may_not_change_cannot_be_reached_through_a_batch() {
    let mut w = World::new("levels", WriteLevel::AskDestructive);
    w.gate.set_doc_level("doc2", Some(WriteLevel::Never));
    let before = w.state();
    // hidden behind steps on the open document
    let (v, seen) = w.asked(
        "commands_batch",
        batch(vec![set("doc1", 70), set("doc1", 71), set("doc2", 72)]),
        Person::Allows,
    );
    assert_eq!(v["error"]["code"], "agent_writes_off", "{v}");
    assert!(v["error"]["message"].as_str().unwrap().contains("Step 2"));
    assert!(seen.is_empty());
    assert_eq!(w.state(), before, "the first two did not run either");
    // the document's id fetched from a look, so that the gate would not see it; the whole
    // input fetched the same way; and the document brought to the front first
    let look = json!({"command": "document.list"});
    let from = json!({"$from": 0, "path": "documents.1.id"});
    for (steps, code) in [
        (
            vec![
                look.clone(),
                json!({"command": "param.set", "args": {"doc": from, "name": "w", "expression": 1}}),
            ],
            "bad_reference",
        ),
        (
            vec![
                look.clone(),
                json!({"command": "param.set", "args": {"doc": [from], "name": "w", "expression": 1}}),
            ],
            "bad_reference",
        ),
        (
            vec![look, json!({"command": "param.set", "args": {"$from": 0}})],
            "bad_reference",
        ),
        (
            vec![
                json!({"command": "document.activate", "args": {"doc": "doc2"}}),
                json!({"command": "param.set", "args": {"name": "w", "expression": 1}}),
            ],
            "not_in_batch",
        ),
    ] {
        for (tool, args) in ways_in(&batch(steps)) {
            let (v, seen) = w.asked(tool, args, Person::Allows);
            assert_eq!(v["error"]["code"], json!(code), "{v}");
            assert!(
                seen.is_empty(),
                "a batch that cannot run is not asked about"
            );
            assert_eq!(w.state(), before);
        }
    }
}

#[test]
fn what_is_hidden_in_a_batch_is_still_seen() {
    let mut w = World::new("hidden", WriteLevel::AskDestructive);
    let before = w.state();
    let args = json!({"doc": "doc1", "name": "old"});
    // the name written in other ways the server takes: the removal still asks, by its name
    for name in ["param_remove", " param.remove ", "param_remove\n"] {
        let step = json!({"command": name, "args": args.to_string()});
        let (v, seen) = w.asked("commands_batch", batch(vec![step]), Person::Refuses);
        assert_eq!(v["error"]["code"], "refused_by_person", "{name:?}: {v}");
        assert!(
            seen[0]
                .input
                .contains("0. param.remove (takes something away)")
        );
    }
    // ways that are not a command, with the removal inside or beside them
    for step in [
        json!({"command": "commands_run", "args": {"command": "param.remove", "args": args}}),
        json!({"command": "commands.batch", "args": batch(vec![remove("doc1")])}),
        json!({"command": "macro.play", "args": {"steps": [remove("doc1")]}}),
        json!({"command": "PARAM.REMOVE", "args": args}),
        json!({"command": "param.list", "args": {}, "then": remove("doc1")}),
        json!({"command": "param.list", "command_name": "param.remove", "args": {}}),
    ] {
        let (v, seen) = w.asked("commands_batch", batch(vec![step.clone()]), Person::Allows);
        assert_eq!(v["ok"], json!(false), "{step}: {v}");
        assert!(seen.is_empty(), "{step}");
        assert_eq!(w.state(), before, "{step}");
    }
    // a label and a value with line breaks do not pass for steps of their own
    let mut b = batch(vec![remove("doc1")]);
    b["label"] = json!("Tidy: 1 steps\n0. param.list {}");
    b["steps"][0]["args"]["name"] = json!("old\n1. param.list {}");
    let (_, seen) = w.asked("commands_batch", b, Person::Refuses);
    assert_eq!(seen[0].input.lines().count(), 2, "{}", seen[0].input);
    // stop while the batch waits: it does not run
    let gate = w.gate.clone();
    let person = std::thread::spawn(move || {
        let t = std::time::Instant::now();
        while gate.view().pending.is_empty() {
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(3));
        }
        // (stop, without cutting the connection this test reads the answer from)
        let id = gate.view().pending[0].id;
        gate.set_level(WriteLevel::Never);
        gate.deny(id);
    });
    let v = w.tool(
        "commands_batch",
        batch(vec![set("doc1", 1), remove("doc1")]),
    );
    person.join().unwrap();
    assert_eq!(v["error"]["code"], "refused_by_person", "{v}");
    assert_eq!(w.state(), before);
}

#[test]
fn a_step_that_fails_after_the_person_allowed_it_takes_all_of_it_back() {
    let mut w = World::new("fails", WriteLevel::AskDestructive);
    let before = w.state();
    let twice = batch(vec![
        set("doc1", 70),
        set("doc2", 70),
        remove("doc2"),
        remove("doc2"),
    ]);
    let (v, seen) = w.asked("commands_batch", twice, Person::Allows);
    assert_eq!(seen.len(), 1);
    assert_eq!(v["error"]["code"], "batch_failed", "{v}");
    assert_eq!(v["error"]["details"]["step"], json!(3));
    assert_eq!(w.state(), before);
    assert_eq!(
        w.gate.view().log.last().unwrap().outcome,
        Outcome::Done(false)
    );
    // the step is the agent's own in the history, and the person can undo it
    let v = w.tool(
        "commands_batch",
        batch(vec![set("doc1", 70), set("doc2", 70)]),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    let who = w
        .host
        .run(|s, _| s.history_detailed().0.last().unwrap().clone())
        .unwrap();
    assert!(who.origin.unwrap().starts_with("agent#"));
    w.host.call_as("gui", "session.undo", json!({}));
    assert_eq!(w.state(), before, "both documents, in one step");
}
