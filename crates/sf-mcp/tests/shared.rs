#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A session shared by a person's window and an agent: the agent comes in over a socket that
//! only its owner can use, sees what the person has open, changes it in the person's undo stack,
//! and the person is told at once. What the agent may change is the person's to decide, and one
//! press of stop ends it.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_core::host::{Change, Event, SessionHost};
use sf_mcp::gate::{Gate, Outcome, WriteLevel};
use sf_mcp::local::{LocalServer, serve_local};
use sf_mcp::start_session;

struct World {
    host: Arc<SessionHost>,
    gate: Gate,
    server: LocalServer,
    events: Receiver<Event>,
}

/// What the person's window holds: the session, the gate, and the way in for an agent.
fn world(name: &str, level: WriteLevel) -> World {
    let project = scratch(&format!("shared-{name}"));
    let run_dir = project.join("run");
    let host = Arc::new(start_session(Some(project)));
    let gate = Gate::new(level);
    let server = serve_local(Arc::clone(&host), gate.clone(), &run_dir).unwrap();
    let events = host.subscribe();
    World {
        host,
        gate,
        server,
        events,
    }
}

/// The person makes the plate: 60 wide, 30 high, 40 deep.
fn the_person_makes_a_plate(w: &World) {
    let call = |name: &str, args: Value| {
        let r = w.host.call_as("gui", name, args);
        assert_eq!(r["ok"], json!(true), "{name}: {r}");
        r
    };
    call("part.new", json!({"title": "Plate"}));
    call("param.set", json!({"name": "width", "expression": 60}));
    call("param.set", json!({"name": "height", "expression": 30}));
    call(
        "feature.add_primitive",
        json!({"a": "width", "b": 40, "c": "height"}),
    );
}

fn param(w: &World, name: &str) -> f64 {
    let r = w.host.call("param.list", json!({}));
    r["result"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no parameter {name}: {r}"))["value"]
        .as_f64()
        .unwrap()
}

/// An agent on the socket, speaking MCP by hand.
struct Agent {
    write: UnixStream,
    read: BufReader<UnixStream>,
    next: u64,
}

impl Agent {
    fn connect_with(w: &World, key: &str) -> Result<Agent, String> {
        let stream = UnixStream::connect(&w.server.socket).map_err(|e| e.to_string())?;
        // (patience for a busy machine; a closed connection is seen at once)
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .unwrap();
        let mut write = stream.try_clone().unwrap();
        let mut read = BufReader::new(stream);
        writeln!(write, "KEY {key}").map_err(|e| e.to_string())?;
        let mut line = String::new();
        read.read_line(&mut line).map_err(|e| e.to_string())?;
        if line.trim_end() != "OK" {
            return Err(line.trim_end().to_owned());
        }
        let mut a = Agent {
            write,
            read,
            next: 1,
        };
        let init = a
            .request(
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test-agent", "version": "0"}}),
            )
            .expect("initialize answered");
        assert!(init["result"].is_object(), "{init}");
        writeln!(
            a.write,
            "{}",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        Ok(a)
    }

    fn connect(w: &World) -> Agent {
        let key = std::fs::read_to_string(&w.server.key_file).unwrap();
        Agent::connect_with(w, key.trim()).expect("the key is accepted")
    }

    /// `None` when the connection was closed (or nothing came in time).
    fn request(&mut self, method: &str, params: Value) -> Option<Value> {
        let id = self.next;
        self.next += 1;
        writeln!(
            self.write,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )
        .ok()?;
        loop {
            let mut line = String::new();
            if self.read.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let v: Value =
                serde_json::from_str(&line).unwrap_or_else(|e| panic!("not JSON: {line:?}: {e}"));
            if v["id"] == json!(id) {
                return Some(v);
            }
        }
    }

    /// The tool's answer as the registry gave it, or `None` if the connection is gone.
    fn tool(&mut self, tool: &str, args: Value) -> Option<Value> {
        let v = self.request("tools/call", json!({"name": tool, "arguments": args}))?;
        Some(v["result"]["structuredContent"].clone())
    }

    fn ok(&mut self, tool: &str, args: Value) -> Value {
        let v = self.tool(tool, args).expect("connected");
        assert_eq!(v["ok"], json!(true), "{tool}: {v}");
        v
    }
}

fn wait_for<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "waited for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn drain(rx: &Receiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn an_agent_attached_to_a_running_window_changes_the_persons_document_and_the_person_is_told() {
    let w = world("attach", WriteLevel::AskDestructive);
    the_person_makes_a_plate(&w);
    drain(&w.events);

    // the real program, started the way an agent's client starts it
    let mut c = Client::start(&["--attach", w.server.dir.to_str().unwrap()]);
    let names = c.tool_names();
    assert!(names.contains(&"param_set".to_owned()) && names.contains(&"view_render".to_owned()));
    // it sees what the person made
    let info = c.ok("document_info", json!({}));
    assert_eq!(info["kind"], "part");
    assert_eq!(
        c.ok("param_list", json!({}))["parameters"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let t = Instant::now();
    let answer = c.ok("param_set", json!({"name": "width", "expression": 80}));
    let _ = answer;
    // the person is told, with who did it
    let e = w
        .events
        .recv_timeout(Duration::from_secs(1))
        .expect("the window is told");
    assert!(e.origin.starts_with("agent#"), "{}", e.origin);
    assert_eq!(e.command, "param.set");
    assert_eq!(e.docs[0].change, Change::Changed);
    println!("told {:?} after the agent asked", t.elapsed());
    assert_eq!(param(&w, "width"), 80.0);

    // one stack: the person undoes the agent's step, and the agent the person's
    w.host.call_as(
        "gui",
        "param.set",
        json!({"name": "height", "expression": 31}),
    );
    assert_eq!(param(&w, "height"), 31.0);
    w.host.call_as("gui", "session.undo", json!({}));
    assert_eq!(param(&w, "height"), 30.0, "the person's own last step");
    w.host.call_as("gui", "session.undo", json!({}));
    assert_eq!(
        param(&w, "width"),
        60.0,
        "the agent's step, undone by the person"
    );
    w.host.call_as("gui", "session.redo", json!({}));
    assert_eq!(param(&w, "width"), 80.0);
    // the agent can undo what the person did too: here the step is the agent's own
    c.ok("session_undo", json!({}));
    assert_eq!(param(&w, "width"), 60.0);
    let origins = w
        .host
        .run(|s, _| {
            s.history_detailed()
                .1
                .into_iter()
                .map(|i| i.origin.unwrap_or_default())
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert!(
        origins
            .iter()
            .all(|o| o.starts_with("agent#") || o == "gui"),
        "{origins:?}"
    );
    c.finish();
}

#[test]
fn only_the_owner_gets_in_and_only_with_the_key() {
    let w = world("key", WriteLevel::AskDestructive);
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&w.server.dir), 0o700, "the folder");
    assert_eq!(mode(&w.server.key_file), 0o600, "the key");
    assert_eq!(mode(&w.server.socket), 0o600, "the socket");
    let key = std::fs::read_to_string(&w.server.key_file).unwrap();
    assert_eq!(key.len(), 64);
    assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    // a wrong key, and one that is nearly right
    assert_eq!(
        Agent::connect_with(&w, "wrong").err().as_deref(),
        Some("DENIED")
    );
    let mut nearly = key.clone();
    nearly.pop();
    nearly.push(if key.ends_with('0') { '1' } else { '0' });
    assert_eq!(
        Agent::connect_with(&w, &nearly).err().as_deref(),
        Some("DENIED")
    );
    // speaking MCP at once, with no key, gets nothing
    let mut s = UnixStream::connect(&w.server.socket).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    writeln!(
        s,
        "{}",
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})
    )
    .unwrap();
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).unwrap();
    assert_eq!(line.trim_end(), "DENIED");
    // the right one works, and a second program can come in at the same time
    let mut a = Agent::connect(&w);
    let mut b = Agent::connect(&w);
    assert!(a.tool("param_list", json!({})).is_some() && b.tool("param_list", json!({})).is_some());
    assert_eq!(w.gate.view().connections, 2);
    // stopping the server takes the socket and the key away
    let (socket, key_file) = (w.server.socket.clone(), w.server.key_file.clone());
    drop(w);
    assert!(!socket.exists() && !key_file.exists());
}

#[test]
fn a_folder_that_was_open_to_others_is_closed_to_them() {
    let project = scratch("shared-folder");
    let run_dir = project.join("run");
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::set_permissions(&run_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let host = Arc::new(start_session(Some(project)));
    let server = serve_local(host, Gate::new(WriteLevel::Never), &run_dir).unwrap();
    assert_eq!(
        std::fs::metadata(&server.dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn the_agent_can_always_look_and_the_level_decides_what_it_may_change() {
    let w = world("levels", WriteLevel::Never);
    the_person_makes_a_plate(&w);
    let mut a = Agent::connect(&w);

    // never: looks pass, changes are refused with a way forward
    assert_eq!(
        a.ok("param_list", json!({}))["result"]["parameters"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let refused = a
        .tool("param_set", json!({"name": "width", "expression": 80}))
        .unwrap();
    assert_eq!(refused["error"]["code"], "agent_writes_off");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("ask the person")
    );
    assert_eq!(param(&w, "width"), 60.0);
    // also what looks like a look but changes the session, and undo
    assert_eq!(
        a.tool("session_undo", json!({})).unwrap()["error"]["code"],
        "agent_writes_off"
    );
    assert_eq!(
        a.tool("document_activate", json!({"doc": "doc1"})).unwrap()["error"]["code"],
        "agent_writes_off"
    );
    assert!(
        w.gate
            .view()
            .log
            .iter()
            .any(|e| e.outcome == Outcome::Blocked && e.command == "param.set")
    );

    // only what removes something asks
    w.gate.set_level(WriteLevel::AskDestructive);
    a.ok("param_set", json!({"name": "width", "expression": 80}));
    assert_eq!(param(&w, "width"), 80.0);
    let handle = std::thread::spawn(move || {
        let r = a.tool("param_remove", json!({"name": "height"}));
        (a, r)
    });
    let waiting = wait_for("a request to wait", || {
        w.gate.view().pending.first().cloned()
    });
    assert_eq!(waiting.command, "param.remove");
    assert!(waiting.destructive);
    assert!(
        waiting.input.contains("height"),
        "the person sees what is asked: {}",
        waiting.input
    );
    assert!(
        w.gate.view().writing,
        "the window can show that the agent is writing"
    );
    assert!(!handle.is_finished());
    // the person says no
    assert!(w.gate.deny(waiting.id));
    let (mut a, r) = handle.join().unwrap();
    assert_eq!(r.unwrap()["error"]["code"], "refused_by_person");
    assert!(
        w.host.call("param.list", json!({}))["result"]["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "height")
    );
    assert!(!w.gate.view().writing);

    // and yes
    let handle = std::thread::spawn(move || {
        let r = a.tool("param_remove", json!({"name": "height"}));
        (a, r)
    });
    let waiting = wait_for("a request to wait", || {
        w.gate.view().pending.first().cloned()
    });
    assert!(w.gate.approve(waiting.id));
    let (mut a, r) = handle.join().unwrap();
    assert_eq!(r.unwrap()["ok"], json!(true));
    assert!(
        !w.host.call("param.list", json!({}))["result"]["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "height")
    );
    assert!(!w.gate.approve(waiting.id), "an answer is given once");

    // every change asks
    w.gate.set_level(WriteLevel::AskAlways);
    let handle = std::thread::spawn(move || {
        let r = a.tool("param_set", json!({"name": "width", "expression": 90}));
        (a, r)
    });
    let waiting = wait_for("a request to wait", || {
        w.gate.view().pending.first().cloned()
    });
    assert_eq!(waiting.command, "param.set");
    assert!(w.gate.approve(waiting.id));
    let (mut a, r) = handle.join().unwrap();
    assert_eq!(r.unwrap()["ok"], json!(true));
    assert_eq!(param(&w, "width"), 90.0);

    // nobody answers: refused after the time given, and nothing is left waiting
    w.gate.set_timeout(Duration::from_millis(300));
    let t = Instant::now();
    let r = a
        .tool("param_set", json!({"name": "width", "expression": 99}))
        .unwrap();
    assert_eq!(r["error"]["code"], "approval_timed_out");
    assert!(t.elapsed() >= Duration::from_millis(300) && t.elapsed() < Duration::from_secs(3));
    assert!(w.gate.view().pending.is_empty());
    assert_eq!(param(&w, "width"), 90.0);

    let outcomes: Vec<Outcome> = w
        .gate
        .view()
        .log
        .iter()
        .map(|e| e.outcome.clone())
        .collect();
    for want in [
        Outcome::Blocked,
        Outcome::Done(true),
        Outcome::Refused,
        Outcome::TimedOut,
    ] {
        assert!(outcomes.contains(&want), "{want:?} in {outcomes:?}");
    }
}

#[test]
fn stop_refuses_what_waits_shuts_the_level_and_cuts_the_connection() {
    let w = world("stop", WriteLevel::AskAlways);
    the_person_makes_a_plate(&w);
    let mut a = Agent::connect(&w);
    let mut other = Agent::connect(&w);
    assert_eq!(w.gate.view().connections, 2);
    let handle = std::thread::spawn(move || {
        let r = a.tool("param_set", json!({"name": "width", "expression": 80}));
        (a, r)
    });
    wait_for("a request to wait", || {
        w.gate.view().pending.first().cloned()
    });

    w.gate.stop();
    let (mut a, r) = handle.join().unwrap();
    assert_eq!(
        r.map(|v| v["error"]["code"].clone()),
        Some(json!("refused_by_person"))
    );
    assert_eq!(param(&w, "width"), 60.0, "what waited did not happen");
    assert_eq!(w.gate.level(), WriteLevel::Never);
    assert!(w.gate.view().pending.is_empty());
    // both connections are cut: the next request meets a closed door
    wait_for("the connections to close", || {
        (w.gate.view().connections == 0).then_some(())
    });
    assert!(
        a.tool("param_list", json!({})).is_none(),
        "the agent's connection is closed"
    );
    assert!(other.tool("param_list", json!({})).is_none());
    assert!(
        w.gate
            .view()
            .log
            .iter()
            .any(|e| e.outcome == Outcome::Stopped)
    );

    // the agent can come back, and can look, but not change, until the person says so
    let mut again = Agent::connect(&w);
    assert!(again.tool("param_list", json!({})).unwrap()["ok"] == json!(true));
    assert_eq!(
        again
            .tool("param_set", json!({"name": "width", "expression": 80}))
            .unwrap()["error"]["code"],
        "agent_writes_off"
    );
    w.gate.set_level(WriteLevel::AskDestructive);
    again.ok("param_set", json!({"name": "width", "expression": 80}));
    assert_eq!(param(&w, "width"), 80.0);
}

#[test]
fn an_agent_that_leaves_a_group_open_does_not_hold_up_the_person() {
    let w = world("group", WriteLevel::AskDestructive);
    the_person_makes_a_plate(&w);
    let mut a = Agent::connect(&w);
    a.ok("session_begin_group", json!({"label": "agent's work"}));
    a.ok("param_set", json!({"name": "width", "expression": 80}));
    drop(a); // gone, with the group still open
    // the person changes something, and can undo it
    let r = w.host.call_as(
        "gui",
        "param.set",
        json!({"name": "height", "expression": 31}),
    );
    assert_eq!(r["ok"], json!(true));
    let r = w.host.call_as("gui", "session.undo", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    assert_eq!(param(&w, "height"), 30.0);
    assert_eq!(param(&w, "width"), 80.0, "the agent's step is still there");
    let (undo, _) = w.host.run(|s, _| s.history_detailed()).unwrap();
    assert_eq!(undo.last().unwrap().label, "agent's work");
    assert!(
        undo.last()
            .unwrap()
            .origin
            .as_deref()
            .unwrap()
            .starts_with("agent#")
    );
}

#[test]
fn a_folder_with_too_long_a_path_is_refused_in_words() {
    let long = std::env::temp_dir().join("x".repeat(120));
    let host = Arc::new(start_session(None));
    let e = serve_local(host, Gate::new(WriteLevel::Never), &long)
        .err()
        .expect("refused");
    assert!(e.to_string().contains("at most 107"), "{e}");
    assert!(!long.exists(), "nothing was made");
}

#[test]
fn attaching_to_nothing_says_what_to_do_and_stops() {
    let dir = scratch("shared-nothing");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_sf-mcp"))
        .args(["--attach", dir.to_str().unwrap()])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("no running Norse ParaCAD") && said.contains("Start the program"),
        "{said}"
    );
    assert!(
        out.stdout.is_empty(),
        "nothing but the protocol on standard output"
    );
}

#[test]
fn what_the_agent_is_told_about_working_beside_a_person_is_in_its_instructions() {
    assert!(
        sf_mcp::INSTRUCTIONS.contains("--attach")
            && sf_mcp::INSTRUCTIONS.contains("refused_by_person")
    );
}

#[test]
fn a_command_inside_commands_run_goes_through_the_gate_under_its_own_name() {
    let w = world("run-gate", WriteLevel::Never);
    the_person_makes_a_plate(&w);
    let mut a = Agent::connect(&w);
    let run = |command: &str, args: Value| json!({"command": command, "args": args});
    // looking is free; with the level at never nothing is changed
    a.ok("commands_run", run("param.list", json!({})));
    a.ok("commands_find", json!({"query": "parameter"}));
    a.ok("commands_help", json!({"commands": ["param.set"]}));
    let set = run("param.set", json!({"name": "width", "expression": 70}));
    let r = a.tool("commands_run", set.clone()).unwrap();
    assert_eq!(r["error"]["code"], "agent_writes_off");
    assert_eq!(param(&w, "width"), 60.0);
    // asking for what removes: a change goes through, a removal waits, under its own name
    w.gate.set_level(WriteLevel::AskDestructive);
    a.ok("commands_run", set);
    assert_eq!(param(&w, "width"), 70.0);
    let gate = w.gate.clone();
    let person = std::thread::spawn(move || {
        let p = wait_for("the request", || gate.view().pending.first().cloned());
        gate.deny(p.id);
        (p.command, p.destructive, p.input)
    });
    let r = a
        .tool(
            "commands_run",
            run("feature_remove", json!({"feature": "Box"})),
        )
        .unwrap();
    assert_eq!(r["error"]["code"], "refused_by_person");
    let (command, destructive, input) = person.join().unwrap();
    assert_eq!((command.as_str(), destructive), ("feature.remove", true));
    assert!(input.contains("Box") && !input.contains("args"), "{input}");
    let log = w.gate.view().log;
    assert!(
        log.iter().all(|e| !e.command.starts_with("commands.run")),
        "{log:?}"
    );
}

#[test]
fn an_attached_agent_gets_the_short_list_and_every_command_when_it_asks() {
    let w = world("run-list", WriteLevel::Never);
    let count = |a: &mut Agent| {
        a.request("tools/list", json!({})).unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(
        count(&mut Agent::connect(&w)),
        sf_mcp::short::DIRECT.len() + 4
    );
    let key = std::fs::read_to_string(&w.server.key_file).unwrap();
    let mut all = Agent::connect_with(&w, &format!("{} all-tools", key.trim())).unwrap();
    assert!(count(&mut all) > 500);
    assert_eq!(
        Agent::connect_with(&w, "wrong all-tools").err().as_deref(),
        Some("DENIED")
    );
}
