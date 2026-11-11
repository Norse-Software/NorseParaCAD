#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bridge between a session and a window, tested without a window: a person works, an agent
//! comes in over the socket and changes a parameter and a rule, and what the window would draw
//! changes within a second. The pictures are drawn by the viewport on a software Vulkan device and
//! compared.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sf_bridge::{Bridge, Scene, Update};
use sf_core::host::SessionHost;
use sf_mcp::gate::{Gate, WriteLevel};
use sf_mcp::local::{LocalServer, serve_local};
use sf_mcp::start_session;
use sf_render::StandardView;
use sf_viewport::{Gpu, OrbitCamera, Prefer, Viewport};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-bridge-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct World {
    host: Arc<SessionHost>,
    #[allow(dead_code)]
    gate: Gate,
    server: LocalServer,
}

fn world(name: &str) -> World {
    let project = scratch(name);
    let host = Arc::new(start_session(Some(project.clone())));
    let gate = Gate::new(WriteLevel::AskDestructive);
    let server = serve_local(Arc::clone(&host), gate.clone(), &project.join("run")).unwrap();
    World { host, gate, server }
}

fn person(w: &World, name: &str, args: Value) -> Value {
    let r = w.host.call_as("gui", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

/// The person makes a plate 60 wide, 40 deep, 30 high.
fn plate(w: &World) {
    person(w, "part.new", json!({"title": "Plate"}));
    person(w, "param.set", json!({"name": "width", "expression": 60}));
    person(w, "param.set", json!({"name": "height", "expression": 30}));
    person(
        w,
        "feature.add_primitive",
        json!({"a": "width", "b": 40, "c": "height"}),
    );
}

struct Agent {
    write: UnixStream,
    read: BufReader<UnixStream>,
    next: u64,
}

impl Agent {
    fn connect(w: &World) -> Agent {
        let key = std::fs::read_to_string(&w.server.key_file).unwrap();
        let stream = UnixStream::connect(&w.server.socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut write = stream.try_clone().unwrap();
        let mut read = BufReader::new(stream);
        writeln!(write, "KEY {}", key.trim()).unwrap();
        let mut line = String::new();
        read.read_line(&mut line).unwrap();
        assert_eq!(line.trim_end(), "OK");
        let mut a = Agent {
            write,
            read,
            next: 1,
        };
        a.request("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "agent", "version": "0"}}));
        writeln!(
            a.write,
            "{}",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        a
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
            assert!(
                self.read.read_line(&mut line).unwrap() > 0,
                "connection closed"
            );
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    fn ok(&mut self, tool: &str, args: Value) -> Value {
        let v = self.request("tools/call", json!({"name": tool, "arguments": args}))["result"]["structuredContent"].clone();
        assert_eq!(v["ok"], json!(true), "{tool}: {v}");
        v
    }
}

/// Everything the bridge sends, kept: the latest scene and the events.
struct Window {
    bridge: Bridge,
    scene: Option<Scene>,
    events: Vec<sf_core::host::Event>,
    history: (
        Vec<sf_core::session::HistoryItem>,
        Vec<sf_core::session::HistoryItem>,
    ),
}

impl Window {
    fn new(w: &World) -> Window {
        Window {
            bridge: Bridge::start(Arc::clone(&w.host), || {}),
            scene: None,
            events: Vec::new(),
            history: Default::default(),
        }
    }

    /// Wait until the window's scene satisfies `ok`, and say how long it took.
    fn until(&mut self, what: &str, ok: impl Fn(&Scene) -> bool) -> Duration {
        let t = Instant::now();
        loop {
            if let Some(s) = &self.scene
                && ok(s)
            {
                return t.elapsed();
            }
            let left = Duration::from_secs(20).saturating_sub(t.elapsed());
            match self.bridge.updates.recv_timeout(left) {
                Ok(Update::Scene(s)) => self.scene = Some(s),
                Ok(Update::Event(e)) => self.events.push(e),
                Ok(Update::Nothing) => self.scene = None,
                Ok(Update::History(u, r)) => self.history = (u, r),
                Ok(Update::Docs(_)) => {}
                Err(_) => panic!("waited for {what}"),
            }
        }
    }
}

/// The size of the box round the bodies.
fn size(s: &Scene) -> [f64; 3] {
    let (lo, hi) = sf_viewport::bounds_of(&s.bodies).expect("something drawn");
    [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
}

fn is_size(s: &Scene, want: [f64; 3]) -> bool {
    !s.bodies.is_empty() && (0..3).all(|i| (size(s)[i] - want[i]).abs() < 1e-6)
}

fn picture(vp: &mut Viewport, scene: &Scene, cam: &sf_render::Camera) -> Vec<u8> {
    vp.sync(&scene.bodies);
    vp.render_rgba((320, 240), cam, [255, 255, 255])
}

#[test]
fn what_an_agent_changes_shows_in_the_window_within_a_second_and_undo_takes_it_back() {
    let w = world("g5");
    plate(&w);
    let mut win = Window::new(&w);
    win.until("the person's plate", |s| is_size(s, [60.0, 40.0, 30.0]));
    let before = win.scene.clone().unwrap();
    assert_eq!(before.kind, sf_core::model::DocKind::Part);
    assert_eq!(before.bodies.len(), 1);

    let gpu =
        Gpu::request(Prefer::Software).expect("software Vulkan: these tests are red without it");
    let mut vp = Viewport::new(
        gpu.device.clone(),
        gpu.queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
    );
    vp.set_show_edges(false);
    // one camera for all pictures: sees a plate of every size the test makes
    let mut orbit = OrbitCamera::default();
    orbit.look_from(StandardView::Iso);
    orbit.fit(([0.0, 0.0, 0.0], [110.0, 45.0, 60.0]), 320.0 / 240.0, 1.1);
    let cam = orbit.camera_for(Some(([0.0, 0.0, 0.0], [110.0, 45.0, 60.0])));
    let picture_before = picture(&mut vp, &before, &cam);
    assert!(
        picture_before.chunks(4).any(|p| p[..3] != [255, 255, 255]),
        "the plate is drawn"
    );

    // the agent writes a rule that makes the height half the width, then changes the width
    let mut agent = Agent::connect(&w);
    agent.ok("rule_add", json!({"name": "Proportions", "source": "params.height = params.width * 0.5;", "on_rebuild": true}));
    win.until("the rule to run", |_| true);
    let told = Instant::now();
    agent.ok("param_set", json!({"name": "width", "expression": 100}));
    let replied = told.elapsed();
    let took = win.until("the new plate", |s| is_size(s, [100.0, 40.0, 50.0]));
    println!(
        "agent's change answered after {replied:?}, the window had the new scene {took:?} later"
    );
    assert!(
        replied + took < Duration::from_secs(1),
        "the window follows within a second: {replied:?} + {took:?}"
    );
    let after = win.scene.clone().unwrap();
    assert!(after.generation > before.generation);

    // the event and the history come in their own time, a moment after the scene
    let waited = Instant::now();
    while waited.elapsed() < Duration::from_secs(5)
        && !(win
            .events
            .iter()
            .any(|e| e.command == "param.set" && e.origin.starts_with("agent#"))
            && win
                .history
                .0
                .last()
                .is_some_and(|i| i.origin.as_deref().is_some_and(|o| o.starts_with("agent#"))))
    {
        match win.bridge.updates.recv_timeout(Duration::from_millis(100)) {
            Ok(Update::Scene(s)) => win.scene = Some(s),
            Ok(Update::Event(e)) => win.events.push(e),
            Ok(Update::History(u, r)) => win.history = (u, r),
            _ => {}
        }
    }
    // the history says who made each step, as the window shows it
    let who: Vec<_> = win
        .history
        .0
        .iter()
        .map(|i| i.origin.clone().unwrap_or_default())
        .collect();
    assert!(
        who.last().unwrap().starts_with("agent#")
            && who.iter().filter(|o| *o == "gui").count() >= 3,
        "{who:?}"
    );
    // what the rule did is in the events, with who made the change
    let e = win
        .events
        .iter()
        .find(|e| e.command == "param.set" && e.origin.starts_with("agent#"))
        .expect("the agent's change is an event");
    assert!(
        e.warnings
            .iter()
            .any(|t| t.contains("rule Proportions set height")),
        "{:?}",
        e.warnings
    );

    // the picture changed, and is the picture of a plate of that size made some other way
    let picture_after = picture(&mut vp, &after, &cam);
    assert_ne!(picture_before, picture_after, "the picture changes");
    let other = world("g5-expected");
    person(&other, "part.new", json!({"title": "Plate"}));
    person(
        &other,
        "param.set",
        json!({"name": "width", "expression": 100}),
    );
    person(
        &other,
        "param.set",
        json!({"name": "height", "expression": 50}),
    );
    person(
        &other,
        "feature.add_primitive",
        json!({"a": "width", "b": 40, "c": "height"}),
    );
    let mut other_win = Window::new(&other);
    other_win.until("the expected plate", |s| is_size(s, [100.0, 40.0, 50.0]));
    let mut fresh = Viewport::new(
        gpu.device.clone(),
        gpu.queue.clone(),
        wgpu::TextureFormat::Rgba8Unorm,
    );
    fresh.set_show_edges(false);
    assert_eq!(
        picture_after,
        picture(&mut fresh, other_win.scene.as_ref().unwrap(), &cam),
        "the same picture as a plate made directly"
    );

    // the person undoes the agent's step: the window shows the old plate, picture and all
    person(&w, "session.undo", json!({}));
    win.until("the old plate again", |s| is_size(s, [60.0, 40.0, 30.0]));
    assert_eq!(
        picture(&mut vp, win.scene.as_ref().unwrap(), &cam),
        picture_before
    );
}

#[test]
fn a_body_that_did_not_change_keeps_its_revision_so_it_is_not_uploaded_again() {
    let w = world("revisions");
    plate(&w);
    let mut win = Window::new(&w);
    win.until("the plate", |s| is_size(s, [60.0, 40.0, 30.0]));
    let first = win.scene.clone().unwrap();
    // the parameters come with the scene, for a window to show and edit
    let p = |name: &str| {
        first
            .params
            .iter()
            .find(|p| p.name == name)
            .cloned()
            .unwrap()
    };
    assert_eq!(
        (p("width").expression.as_str(), p("width").value),
        ("60", 60.0)
    );
    assert_eq!(p("height").value, 30.0);
    person(&w, "param.set", json!({"name": "unused", "expression": 5}));
    win.until("a newer scene", |s| s.generation > first.generation);
    let second = win.scene.clone().unwrap();
    assert_eq!(
        first.bodies[0].revision, second.bodies[0].revision,
        "same mesh, same revision"
    );
    person(&w, "param.set", json!({"name": "width", "expression": 61}));
    win.until("the wider plate", |s| is_size(s, [61.0, 40.0, 30.0]));
    assert_ne!(
        first.bodies[0].revision,
        win.scene.as_ref().unwrap().bodies[0].revision
    );
}

#[test]
fn the_window_follows_the_active_document_and_an_assembly_is_a_scene_too() {
    let w = world("follow");
    plate(&w);
    let mut win = Window::new(&w);
    win.until("the plate", |s| is_size(s, [60.0, 40.0, 30.0]));
    // the excavator, opened by the person from its folder
    let project = w.host.run(|s, _| s.project_dir.clone().unwrap()).unwrap();
    let from = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/examples/excavator");
    copy_dir(&from, &project.join("excavator"));
    person(
        &w,
        "document.open",
        json!({"path": "excavator/Excavator.adat"}),
    );
    let took = win.until("the excavator", |s| {
        s.kind == sf_core::model::DocKind::Assembly && s.bodies.len() == 48
    });
    println!(
        "the excavator: 48 bodies, {took:?} to wait, {:?} to build on the session thread",
        win.scene.as_ref().unwrap().took
    );
    // back to the plate
    person(&w, "document.activate", json!({"doc": "doc1"}));
    win.until("the plate again", |s| is_size(s, [60.0, 40.0, 30.0]));
    // closing everything leaves nothing to draw
    person(
        &w,
        "document.close",
        json!({"doc": "doc2", "discard": true}),
    );
    person(
        &w,
        "document.close",
        json!({"doc": "doc1", "discard": true}),
    );
    let t = Instant::now();
    while win.scene.is_some() {
        assert!(t.elapsed() < Duration::from_secs(5), "waited for nothing");
        if let Ok(u) = win.bridge.updates.recv_timeout(Duration::from_millis(100)) {
            match u {
                Update::Nothing => win.scene = None,
                Update::Scene(s) => win.scene = Some(s),
                Update::Event(e) => win.events.push(e),
                Update::History(..) | Update::Docs(_) => {}
            }
        }
    }
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}
