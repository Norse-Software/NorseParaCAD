#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What an agent does in the window: a picture it asks for (`view.render`) is drawn in the colours
//! of the window's own view (Frost, Navy or Rose, dark or light), and a document it opens or makes from
//! the start screen leaves no "Start a new part..." hint in the status line.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use base64::Engine as _;
use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::home::HOME_HINT;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::{Look, Tokens};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-agentvs-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The window as `main` starts it: nothing open, Home in front.
fn on_home(project: Option<PathBuf>) -> Harness<'static, App> {
    let mut d = Doc::new("", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start_blank(project, None, WriteLevel::AskAlways));
    let mut app = App::new(shell);
    app.shell.home = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), app);
    h.run_steps(4);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn shown_status(a: &App) -> &str {
    a.shell.status.as_str()
}

#[test]
fn a_part_the_agent_makes_from_home_takes_the_hint_off_the_status_line() {
    let mut h = on_home(None);
    assert_eq!(shown_status(h.state()), HOME_HINT);
    call(&h, "part.new", json!({"title": "Bracket"}));
    settle(&mut h, "the part in front", |a| !a.shell.home);
    h.run_steps(3);
    let s = shown_status(h.state());
    assert_ne!(s, HOME_HINT);
    assert!(!s.contains("Start a new part"), "{s}");
    assert_eq!(s, "Bracket is open");
}

#[test]
fn a_file_the_agent_opens_from_home_is_named_in_the_status_line() {
    let dir = scratch("open");
    let file = dir.join("lid.sforge");
    let mut h = on_home(Some(dir.clone()));
    call(&h, "part.new", json!({}));
    call(
        &h,
        "document.save",
        json!({"path": file.display().to_string()}),
    );
    let id = call(&h, "document.list", json!({}))["documents"][0]["id"].clone();
    call(&h, "document.close", json!({"doc": id}));
    settle(&mut h, "Home again", |a| a.shell.home);
    h.run_steps(4);
    assert_eq!(shown_status(h.state()), HOME_HINT);
    call(
        &h,
        "document.open",
        json!({"path": file.display().to_string()}),
    );
    settle(&mut h, "the file in front", |a| !a.shell.home);
    h.run_steps(3);
    assert_eq!(shown_status(h.state()), "Opened lid.sforge");
}

/// The colour of the picture's top left pixel.
fn corner(result: &Value) -> [u8; 3] {
    let data = base64::engine::general_purpose::STANDARD
        .decode(result["image"]["data_base64"].as_str().unwrap())
        .unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(data))
        .read_info()
        .unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    [buf[0], buf[1], buf[2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
}

fn top_of(look: Look, dark: bool) -> [u8; 3] {
    let c = Tokens::of_dark(look, dark).view_top;
    [c.r(), c.g(), c.b()]
}

#[test]
fn the_agents_picture_has_the_ground_of_the_look_the_window_shows() {
    let mut h = on_home(None);
    call(&h, "part.new", json!({}));
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 20, "b": 20, "c": 10}),
    );
    settle(&mut h, "the part in front", |a| !a.shell.home);
    h.run_steps(3);
    let (look, dark) = (h.state().shell.look, h.state().shell.dark);
    let first = call(&h, "view.render", json!({"width": 160, "height": 120}));
    assert_eq!(first["colours"], "the window's look");
    let got = corner(&first);
    assert!(near(got, top_of(look, dark)), "{got:?} in {look:?} {dark}");

    // every look and mode the window can show: the picture follows at the next frame
    for (key, mode, look, dark) in [
        ("navy", "light", Look::Navy, false),
        ("navy", "dark", Look::Navy, true),
        ("rose", "light", Look::Rose, false),
        ("rose", "dark", Look::Rose, true),
        ("frost", "light", Look::Frost, false),
        ("frost", "dark", Look::Frost, true),
    ] {
        call(&h, "settings.set_look", json!({"look": key, "mode": mode}));
        settle(&mut h, "the look taken", |a| {
            a.shell.look == look && a.shell.dark == dark
        });
        h.run_steps(2);
        let r = call(&h, "view.render", json!({"width": 160, "height": 120}));
        let got = corner(&r);
        assert!(
            near(got, top_of(look, dark)),
            "{got:?} in {key} {mode}, wanted {:?}",
            top_of(look, dark)
        );
    }
    assert_ne!(top_of(Look::Navy, false), top_of(Look::Frost, true));
    assert_ne!(top_of(Look::Rose, true), top_of(Look::Frost, true));
    assert_ne!(top_of(Look::Rose, false), top_of(Look::Navy, false));
}
