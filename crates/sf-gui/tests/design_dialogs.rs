#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Welds, frames, the plastic-part features and the mould split, made from their windows with real
//! pointer events: faces and edges are picked by clicking in the 3D view, values are typed, and every
//! result is compared with a number worked out here (a fillet bead is leg squared over two times the
//! length, a frame of four mitred hollow sections is the section times the centre lines, a boss is a
//! tube, the halves of a mould are the block less the part). Each is opened again from the tree,
//! undone and redone, saved and opened again. The wheel pressed on each new ribbon button shows its
//! long tip.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const PI: f64 = std::f64::consts::PI;

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-design-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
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
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn ok(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn cancel(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| !d.inflight)
    });
    // The window is kept inside the view, so a sentence that arrives with the answer can push the
    // whole window up a little for a frame or two: click where the button stands once it stays.
    let mut last = None;
    for _ in 0..50 {
        h.step();
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
            .rect();
        if last == Some(at) {
            break;
        }
        last = Some(at);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
}

/// Bring a control of the dialog into sight: in a short view the fields of a tall dialog (the
/// weld) scroll, and one under the fold is not drawn at all, so the wheel goes down over the
/// dialog until it is there; then it is scrolled into sight and left to come to rest.
fn bring(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    let window = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    for _ in 0..60 {
        if h.query_by_role_and_label(role, label).is_some() {
            break;
        }
        if let Some(w) = h.ctx.memory(|m| m.area_rect(window)) {
            h.hover_at(w.center());
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -60.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            });
        }
        h.run_steps(2);
    }
    h.get_by_role_and_label(role, label).scroll_to_me();
    let mut last = h.get_by_role_and_label(role, label).rect();
    let mut still = 0;
    for _ in 0..80 {
        h.step();
        let now = h.get_by_role_and_label(role, label).rect();
        still = if now == last { still + 1 } else { 0 };
        if still >= 8 {
            break;
        }
        last = now;
    }
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    bring(h, egui::accesskit::Role::TextInput, label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
    } else {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
            .type_text(text);
    }
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    bring(h, egui::accesskit::Role::ComboBox, list);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    bring(h, egui::accesskit::Role::CheckBox, label);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn tab(name: &str) -> usize {
    sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == name)
        .unwrap()
}

fn button(h: &mut Harness<'static, App>, tab_name: &str, label: &str) {
    h.state_mut().shell.ribbon_tab = tab(tab_name);
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

#[derive(Debug, Clone, Copy)]
struct Measured {
    volume: f64,
    min: [f64; 3],
    max: [f64; 3],
}

fn measure(h: &Harness<'static, App>, doc: Option<&str>) -> Vec<Measured> {
    let args = doc.map_or_else(|| json!({}), |d| json!({"doc": d}));
    call(h, "part.measure", args)["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let v3 = |k: &str| {
                let a = &b["bbox"][k];
                [0, 1, 2].map(|i| a[i].as_f64().unwrap())
            };
            Measured {
                volume: b["volume"].as_f64().unwrap(),
                min: v3("min"),
                max: v3("max"),
            }
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * b.abs().max(1.0)
}

fn volume(h: &Harness<'static, App>) -> f64 {
    measure(h, None).iter().map(|m| m.volume).sum()
}

fn wait_volume(h: &mut Harness<'static, App>, what: &str, want: f64) {
    let t = Instant::now();
    loop {
        let now = volume(h);
        if near(now, want) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: volume {now}, wanted {want}"
        );
        h.run_steps(2);
    }
}

fn feature_id(h: &mut Harness<'static, App>, kind: &str) -> i64 {
    let want = kind.to_owned();
    settle(h, "the feature", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == want)
    });
    h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .id
}

fn stored(h: &mut Harness<'static, App>, kind: &str) -> Value {
    let id = feature_id(h, kind);
    call(h, "feature.get", json!({"feature": id}))["result"]["feature"].clone()
}

fn values(h: &Harness<'static, App>) -> serde_json::Map<String, Value> {
    h.state()
        .shell
        .dialog
        .as_ref()
        .expect("a dialog")
        .values
        .clone()
}

/// A double click on a feature in the tree, and the window that opens with it.
fn reopen(h: &mut Harness<'static, App>, kind: &str) {
    // (the session has made the feature before the window has its list: wait for the row)
    let want = kind.to_owned();
    settle(h, "the feature in the tree", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == want)
    });
    h.run_steps(20);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .name
        .clone();
    let row = h
        .get_all_by_label_contains(&name)
        .find(|n| {
            n.rect().left() < 300.0
                && n.rect().top() > 200.0
                && n.accesskit_node().role() == egui::accesskit::Role::Button
        })
        .unwrap_or_else(|| panic!("the row of {name}"));
    let at = row.rect().center();
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
    }
    h.run_steps(2);
    let t = Instant::now();
    while h.state().shell.dialog.is_none() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for its window; status: {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
}

fn add_face(h: &mut Harness<'static, App>, n: usize) {
    let nodes: Vec<_> = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .collect();
    nodes
        .get(n)
        .unwrap_or_else(|| panic!("face button {n} of {}", nodes.len()))
        .click();
    h.run_steps(3);
}

fn add_edge(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
}

fn undo_redo_save(
    h: &mut Harness<'static, App>,
    project: &std::path::Path,
    before: f64,
    after: f64,
) {
    h.state_mut().shell.run_command("Undo");
    h.run_steps(3);
    wait_volume(h, "undo", before);
    h.state_mut().shell.run_command("Redo");
    h.run_steps(3);
    wait_volume(h, "redo", after);
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": "design.sforge", "overwrite": true}),
    );
    let path = project.join("design.sforge");
    let opened = call(h, "document.open", json!({"path": path.to_string_lossy()}));
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let m = measure(h, Some(&other));
    call(h, "document.close", json!({"doc": other, "discard": true}));
    assert!(
        near(m.iter().map(|b| b.volume).sum::<f64>(), after),
        "{m:?}"
    );
}

fn feature(h: &mut Harness<'static, App>, name: &str, args: Value) {
    call(h, name, args);
    h.run_steps(3);
}

/// A sketch on XY with points at these places (the feature is waited for).
fn marks(h: &mut Harness<'static, App>, at: &[[f64; 2]]) -> i64 {
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    for p in at {
        call(h, "sketch.add_point", json!({"sketch": s, "at": p}));
    }
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    s
}

/// A floor 80 x 60 x 4 under the XY plane (its top at z = 0).
fn floor(h: &mut Harness<'static, App>) {
    feature(
        h,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 4, "origin": [-40, -30, -4]}),
    );
    settle(h, "the floor", |a| !a.shell.docs[0].bodies.is_empty());
    fit(h);
}

const FLOOR: f64 = 80.0 * 60.0 * 4.0;

// ------------------------------------------------------------------ the tab and the tips

#[test]
fn the_design_tab_fits_at_100_percent_and_its_buttons_are_there() {
    let (mut h, _) = window();
    h.state_mut().shell.ribbon_tab = tab("Design");
    h.run_steps(5);
    for l in [
        "Weld Prep",
        "Weld Report",
        "Frame",
        "Cut List",
        "Boss",
        "Rest",
        "Snap Hook",
        "Lip",
        "Groove",
        "Vent",
        "Mould Split",
        "Mould Report",
    ] {
        assert!(
            h.query_by_role_and_label(egui::accesskit::Role::Button, l)
                .is_some(),
            "{l}"
        );
    }
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
            .is_none(),
        "nothing is in the menu"
    );
}

#[test]
fn the_wheel_on_every_new_ribbon_button_shows_its_long_tip() {
    let (mut h, _) = window();
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    for (tab_name, label) in [
        ("3D Model", "Weld"),
        ("Design", "Weld Prep"),
        ("Design", "Weld Report"),
        ("Design", "Frame"),
        ("Design", "Cut List"),
        ("Design", "Boss"),
        ("Design", "Rest"),
        ("Design", "Snap Hook"),
        ("Design", "Lip"),
        ("Design", "Groove"),
        ("Design", "Vent"),
        ("Design", "Mould Split"),
        ("Design", "Mould Report"),
    ] {
        h.state_mut().shell.ribbon_tab = tab(tab_name);
        h.run_steps(4);
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        let (short, long) = sf_gui::tips::tip(label).unwrap_or_else(|| panic!("{label} has a tip"));
        assert!(long.len() <= 330, "{label}");
        h.get_by_label(short);
        assert!(
            h.query_by_label(long).is_none(),
            "{label}: the long text waits for the wheel"
        );
        middle(&mut h, at);
        h.run_steps(4);
        h.get_by_label(long);
        h.hover_at(egui::pos2(5.0, 890.0));
        h.run_steps(4);
    }
}

// ------------------------------------------------------------------ weld

/// A tee: a base 60 x 40 x 6 and a wall 6 x 40 x 30 on it at x 27..33. One body.
fn tee(h: &mut Harness<'static, App>) {
    feature(
        h,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 6}),
    );
    feature(
        h,
        "feature.add_primitive",
        json!({"a": 6, "b": 40, "c": 30, "origin": [27, 0, 6]}),
    );
    settle(h, "the tee", |a| !a.shell.docs[0].bodies.is_empty());
    fit(h);
}

const TEE: f64 = 60.0 * 40.0 * 6.0 + 6.0 * 40.0 * 30.0;

#[test]
fn a_fillet_weld_made_from_its_window_is_a_squared_over_two_times_the_length() {
    let (mut h, project) = window();
    tee(&mut h);
    // the faces and the edge, picked with the pointer in the 3D view
    button(&mut h, "3D Model", "Weld");
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    let wall = on_screen(&h, [33.0, 20.0, 20.0]);
    click(&mut h, wall);
    let selected = h.state().shell.docs[0].selected;
    assert!(selected.is_some(), "the wall is picked");
    assert!(
        h.state().shell.dialog.is_some(),
        "still open: {}",
        h.state().shell.status
    );
    add_face(&mut h, 0);
    let top = on_screen(&h, [50.0, 20.0, 6.0]);
    click(&mut h, top);
    add_face(&mut h, 1);
    // the joint edge, where the wall meets the base
    let edge = on_screen(&h, [33.0, 20.0, 6.0]);
    click(&mut h, edge);
    add_edge(&mut h);
    type_in(&mut h, "Leg size (mm)", "4");
    ok(&mut h);
    wait_volume(&mut h, "the weld", TEE + 16.0 / 2.0 * 40.0);
    let b = measure(&h, None);
    assert_eq!(b.len(), 2, "the bead is a body of its own: {b:?}");
    // and it lies in the corner: out from the wall (x 33) by 4, up from the base (z 6) by 4, along the joint
    let near3 = |a: [f64; 3], w: [f64; 3]| (0..3).all(|i| (a[i] - w[i]).abs() < 1e-3);
    assert!(near3(b[1].min, [33.0, 0.0, 6.0]), "{b:?}");
    assert!(near3(b[1].max, [37.0, 40.0, 10.0]), "{b:?}");
    let f = stored(&mut h, "weld");
    assert_eq!(f["kind"], json!("fillet"));
    assert_eq!(f["leg"], json!("4"));

    // opened again from the tree, with the leg 5
    reopen(&mut h, "weld");
    assert_eq!(values(&h)["leg"], json!("4"));
    type_in(&mut h, "Leg size (mm)", "5");
    ok(&mut h);
    wait_volume(&mut h, "the bigger weld", TEE + 25.0 / 2.0 * 40.0);
    undo_redo_save(&mut h, &project, TEE + 8.0 * 40.0, TEE + 12.5 * 40.0);
}

#[test]
fn a_weld_window_without_its_edges_and_faces_says_what_is_missing() {
    let (mut h, _) = window();
    tee(&mut h);
    button(&mut h, "3D Model", "Weld");
    h.get_by_label("Choose: Joint edges.");
    // with the edges but not the faces
    let edge = on_screen(&h, [33.0, 20.0, 6.0]);
    click(&mut h, edge);
    add_edge(&mut h);
    // the command's own sentence about the faces is in the window
    settle(&mut h, "the answer", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| d.error.is_some())
    });
    let said = h
        .state()
        .shell
        .dialog
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap();
    assert!(said.contains("needs the two faces it joins"), "{said}");
    cancel(&mut h);
    assert!(h.state().shell.dialog.is_none());
    assert!(near(volume(&h), TEE), "nothing was made");
}

#[test]
fn an_intermittent_weld_and_the_report_button() {
    let (mut h, _) = window();
    tee(&mut h);
    button(&mut h, "3D Model", "Weld");
    let wall = on_screen(&h, [33.0, 20.0, 20.0]);
    click(&mut h, wall);
    add_face(&mut h, 0);
    let top = on_screen(&h, [50.0, 20.0, 6.0]);
    click(&mut h, top);
    add_face(&mut h, 1);
    let edge = on_screen(&h, [33.0, 20.0, 6.0]);
    click(&mut h, edge);
    add_edge(&mut h);
    type_in(&mut h, "Leg size (mm)", "4");
    type_in(&mut h, "Piece length (mm, 0 = whole edge)", "10");
    type_in(&mut h, "Pitch (mm, 0 = continuous)", "15");
    choose(&mut h, "Symbol side", "Both sides");
    tick(&mut h, "Weld all round");
    type_in(&mut h, "Symbol tail", "135");
    ok(&mut h);
    // three pieces of 10 on an edge 40 long, 4 x 4 / 2 x 10 each
    wait_volume(&mut h, "the pieces", TEE + 3.0 * 8.0 * 10.0);
    let f = stored(&mut h, "weld");
    assert_eq!(f["symbol_side"], json!("both"));
    assert_eq!(f["all_around"], json!(true));
    assert_eq!(f["tail"], json!("135"));
    // the report button says it on the status bar
    button(&mut h, "Design", "Weld Report");
    settle(&mut h, "the report", |a| {
        a.shell.status.starts_with("Welds:")
    });
    let say = h.state().shell.status.clone();
    assert!(say.contains("Welds: 1") && say.contains("240 mm"), "{say}");
}

#[test]
fn a_weld_preparation_cuts_the_bevel_and_the_set_back_of_the_gap() {
    let (mut h, project) = window();
    feature(
        &mut h,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 10}),
    );
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    let plate = 60.0 * 40.0 * 10.0;
    button(&mut h, "Design", "Weld Prep");
    let top = on_screen(&h, [30.0, 20.0, 10.0]);
    click(&mut h, top);
    add_face(&mut h, 0);
    // the edge where the top meets the front end of the plate (y = 0): 60 long
    let edge = on_screen(&h, [30.0, 0.0, 10.0]);
    click(&mut h, edge);
    add_edge(&mut h);
    type_in(&mut h, "Bevel angle (degrees)", "30");
    type_in(&mut h, "Root face (mm)", "2");
    type_in(&mut h, "Root gap (mm)", "2");
    ok(&mut h);
    // the front is set back 1 over the whole thickness, and the bevel is 8 deep and 8 tan 30 wide; the edge is 60 long
    let cut = (1.0 * 10.0 + 0.5 * 64.0 * 30f64.to_radians().tan()) * 60.0;
    wait_volume(&mut h, "the groove", plate - cut);
    let f = stored(&mut h, "weld");
    assert_eq!(f["kind"], json!("groove"));
    reopen(&mut h, "weld");
    assert_eq!(values(&h)["bevel_angle"], json!("30"));
    type_in(&mut h, "Root gap (mm)", "0");
    ok(&mut h);
    let cut0 = 0.5 * 64.0 * 30f64.to_radians().tan() * 60.0;
    wait_volume(&mut h, "no gap", plate - cut0);
    undo_redo_save(&mut h, &project, plate - cut, plate - cut0);
}

// ------------------------------------------------------------------ frame

#[test]
fn a_frame_of_four_mitred_hollow_sections_and_its_cut_list() {
    let (mut h, project) = window();
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [0, 0], "corner2": [1000, 600]}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    button(&mut h, "Design", "Frame");
    // the starting profile is the square hollow section; the smallest size comes first
    assert_eq!(values(&h)["profile"], json!("rhs"));
    assert_eq!(values(&h)["size_rhs"], json!("20x20x2"));
    choose(&mut h, "Size", "40x40x4");
    ok(&mut h);
    let a = 40.0 * 40.0 - 32.0 * 32.0;
    wait_volume(&mut h, "the frame", a * 3200.0);
    assert_eq!(measure(&h, None).len(), 4);
    let f = stored(&mut h, "frame");
    assert_eq!(f["profile"], json!("rhs"));
    assert_eq!(f["size"], json!("40x40x4"));
    // the cut list on the status bar
    button(&mut h, "Design", "Cut List");
    settle(&mut h, "the cut list", |a| {
        a.shell.status.starts_with("Cut list:")
    });
    let say = h.state().shell.status.clone();
    assert!(
        say.contains("4 piece(s) in 2 line(s)") && say.contains("3360 mm"),
        "{say}"
    );
    assert!(
        say.contains(&format!("{:.2} kg", a * 3200.0 * 7.85e-6)),
        "{say}"
    );

    // a round tube instead: the sizes are those of the tube
    reopen(&mut h, "frame");
    choose(&mut h, "Profile", "Round tube");
    assert!(values(&h).contains_key("size_chs"));
    choose(&mut h, "Size", "48.3x3.2");
    ok(&mut h);
    let tube = PI / 4.0 * (48.3_f64.powi(2) - 41.9_f64.powi(2));
    wait_volume(&mut h, "the tube frame", tube * 3200.0);
    let f = stored(&mut h, "frame");
    assert_eq!(f["profile"], json!("chs"));
    assert_eq!(f["size"], json!("48.3x3.2"));
    // opened again, the window shows the size in the list of its profile
    reopen(&mut h, "frame");
    assert_eq!(values(&h)["size_chs"], json!("48.3x3.2"));
    cancel(&mut h);
    undo_redo_save(&mut h, &project, a * 3200.0, tube * 3200.0);
}

#[test]
fn the_frame_window_lists_flat_and_3d_sketches_and_builds_along_a_3d_line() {
    let (mut h, _project) = window();
    // a flat sketch first, then a 3D sketch with one straight line of 500 mm along X
    let flat = marks(&mut h, &[[0.0, 0.0]]);
    let sp = call(&h, "sketch.new_space", json!({}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_space_line",
        json!({"sketch": sp, "from": [0, 0, 0], "to": [500, 0, 0]}),
    );
    settle(&mut h, "the 3D sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == sp)
    });
    h.run_steps(3);
    button(&mut h, "Design", "Frame");
    // the 3D sketch is the last one drawn, so the window starts with it
    assert_eq!(values(&h)["sketch_id"], json!(sp));
    // the list offers both kinds
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Sketch with the lines")
        .click();
    h.run_steps(3);
    let names: Vec<String> = h.state().shell.docs[0]
        .features
        .iter()
        .filter(|f| f.id == flat || f.id == sp)
        .map(|f| f.name.clone())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    // (right of the tree: the window opens at either side of the view)
    for n in &names {
        assert!(
            h.query_all_by_label(n).any(|x| x.rect().left() > 300.0),
            "{n} is in the list"
        );
    }
    // pick the flat one, then the 3D one again by clicking its entry
    // (the entry in the open list, not the row of the tree on the left)
    let entry = h
        .get_all_by_label(&names[0])
        .rfind(|n| n.rect().left() > 300.0)
        .unwrap();
    entry.click();
    h.run_steps(3);
    assert_eq!(values(&h)["sketch_id"], json!(flat));
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Sketch with the lines")
        .click();
    h.run_steps(3);
    h.get_all_by_label(&names[1])
        .rfind(|n| n.rect().left() > 300.0)
        .unwrap()
        .click();
    h.run_steps(3);
    assert_eq!(values(&h)["sketch_id"], json!(sp));
    choose(&mut h, "Size", "40x40x4");
    ok(&mut h);
    // one member the length of the line: section area times 500
    let a = 40.0 * 40.0 - 32.0 * 32.0;
    wait_volume(&mut h, "the member", a * 500.0);
    assert_eq!(stored(&mut h, "frame")["sketch_id"], json!(sp));
}

#[test]
fn the_lists_of_sizes_in_the_window_are_the_tables_of_the_standards() {
    use sf_gui::designspecs::*;
    for (kind, list) in [
        ("rhs", SIZES_RHS),
        ("chs", SIZES_CHS),
        ("en10056", SIZES_ANGLE),
        ("en10058", SIZES_FLAT),
        ("ipe", SIZES_IPE),
        ("upn", SIZES_UPN),
    ] {
        let want = sf_standards::parts::sizes(kind);
        let got: Vec<&str> = list.iter().map(|(v, _)| *v).collect();
        assert_eq!(got, want, "{kind}");
    }
    let kinds: Vec<&str> = PROFILE_KINDS.iter().map(|(v, _)| *v).collect();
    assert_eq!(
        kinds,
        vec!["rhs", "chs", "en10056", "en10058", "ipe", "upn"]
    );
}

// ------------------------------------------------------------------ plastic

#[test]
fn a_boss_with_a_hole_draft_and_gussets_from_its_window() {
    let (mut h, project) = window();
    floor(&mut h);
    marks(&mut h, &[[0.0, 0.0]]);
    button(&mut h, "Design", "Boss");
    type_in(&mut h, "Outside diameter (mm)", "10");
    type_in(&mut h, "Hole diameter (mm, 0 = solid)", "4");
    type_in(&mut h, "Height (mm)", "12");
    ok(&mut h);
    let plain = FLOOR + PI * 21.0 * 12.0;
    wait_volume(&mut h, "the boss", plain);
    let f = stored(&mut h, "plastic");
    assert_eq!(f["kind"], json!("boss"));
    // the gusset fields come with the number of gussets
    reopen(&mut h, "plastic");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Gusset thickness (mm)")
            .is_none()
    );
    type_in(&mut h, "Gussets (0 to 12)", "2");
    type_in(&mut h, "Gusset height (mm, 0 = the boss)", "8");
    type_in(&mut h, "Gusset reach (mm, 0 = its height)", "6");
    // (the thickness stays 1.5)
    ok(&mut h);
    let integral = |t: f64, hh: f64, l: f64, r: f64| -> f64 {
        let n = 20000;
        let dy = t / f64::from(n);
        (0..n)
            .map(|i| {
                let y = -t / 2.0 + (f64::from(i) + 0.5) * dy;
                (0.5 * l * hh + hh * (r - (r * r - y * y).sqrt())) * dy
            })
            .sum()
    };
    let with = plain + 2.0 * integral(1.5, 8.0, 6.0, 5.0);
    wait_volume(&mut h, "the gussets", with);
    undo_redo_save(&mut h, &project, plain, with);
}

#[test]
fn a_rest_and_a_snap_hook_from_their_windows() {
    let (mut h, _) = window();
    floor(&mut h);
    marks(&mut h, &[[-20.0, 0.0]]);
    button(&mut h, "Design", "Rest");
    choose(&mut h, "Shape", "Square");
    type_in(&mut h, "Diameter or side (mm)", "6");
    type_in(&mut h, "Height (mm)", "2");
    type_in(&mut h, "Draft (degrees)", "3");
    ok(&mut h);
    let s2 = 6.0 - 2.0 * 2.0 * 3f64.to_radians().tan();
    let rest = 2.0 / 3.0 * (36.0 + (36.0_f64 * s2 * s2).sqrt() + s2 * s2);
    wait_volume(&mut h, "the rest", FLOOR + rest);

    marks(&mut h, &[[20.0, 0.0]]);
    button(&mut h, "Design", "Snap Hook");
    type_in(&mut h, "Beam length (mm)", "12");
    type_in(&mut h, "Beam thickness (mm)", "1.5");
    type_in(&mut h, "Beam width (mm)", "6");
    type_in(&mut h, "Hook height (mm)", "1");
    type_in(&mut h, "Lead-in angle (degrees)", "30");
    ok(&mut h);
    let hook = 6.0 * (1.5 * 12.0 + 0.5 / 30f64.to_radians().tan());
    wait_volume(&mut h, "the hook", FLOOR + rest + hook);
}

fn housing(h: &mut Harness<'static, App>) {
    feature(
        h,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 10}),
    );
    settle(h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(h);
    let top = on_screen(h, [30.0, 20.0, 10.0]);
    click(h, top);
}

fn ring(outer: f64, inner: f64) -> f64 {
    (60.0 - 2.0 * outer) * (40.0 - 2.0 * outer) - (60.0 - 2.0 * inner) * (40.0 - 2.0 * inner)
}

#[test]
fn a_lip_follows_the_loop_of_a_face() {
    let (mut h, project) = window();
    housing(&mut h);
    button(&mut h, "Design", "Lip");
    add_face(&mut h, 0);
    ok(&mut h);
    let boxed = 60.0 * 40.0 * 10.0;
    wait_volume(&mut h, "the lip", boxed + ring(1.0, 2.2));
    // wider: 1.6, and set in 2
    reopen(&mut h, "plastic");
    assert_eq!(values(&h)["width"], json!("1.2"));
    type_in(&mut h, "Distance from the edge (mm)", "2");
    type_in(&mut h, "Lip width (mm)", "1.6");
    ok(&mut h);
    wait_volume(&mut h, "the wider lip", boxed + ring(2.0, 3.6));
    undo_redo_save(
        &mut h,
        &project,
        boxed + ring(1.0, 2.2),
        boxed + ring(2.0, 3.6),
    );
}

#[test]
fn the_groove_is_wider_and_deeper_by_the_clearance() {
    let (mut h, _) = window();
    housing(&mut h);
    button(&mut h, "Design", "Groove");
    add_face(&mut h, 0);
    ok(&mut h);
    // from 0.9 to 2.3 in, 1.1 deep
    wait_volume(
        &mut h,
        "the groove",
        60.0 * 40.0 * 10.0 - ring(0.9, 2.3) * 1.1,
    );
}

#[test]
fn a_vent_cuts_ten_slots_through_the_wall() {
    let (mut h, _) = window();
    floor(&mut h);
    marks(&mut h, &[[0.0, 0.0]]);
    button(&mut h, "Design", "Vent");
    type_in(&mut h, "Slot length (mm)", "12");
    type_in(&mut h, "Slot width (mm)", "2");
    type_in(&mut h, "Slots side by side", "5");
    type_in(&mut h, "Pitch across (mm)", "4");
    type_in(&mut h, "Rows", "2");
    type_in(&mut h, "Pitch between rows (mm)", "16");
    ok(&mut h);
    let slot = 10.0 * 2.0 + PI;
    wait_volume(&mut h, "the vent", FLOOR - 10.0 * slot * 4.0);
}

// ------------------------------------------------------------------ mould

#[test]
fn a_mould_split_makes_the_cavity_and_the_core_and_reports_the_draft() {
    let (mut h, project) = window();
    feature(
        &mut h,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    button(&mut h, "Design", "Mould Split");
    type_in(&mut h, "Plane offset (mm)", "12");
    type_in(&mut h, "Margin round the part (mm)", "10");
    ok(&mut h);
    let part = 40.0 * 30.0 * 20.0;
    let tools = 60.0 * 50.0 * 40.0 - part;
    wait_volume(&mut h, "the halves", part + tools);
    assert_eq!(measure(&h, None).len(), 3);
    // the report: the four walls have no draft
    button(&mut h, "Design", "Mould Report");
    settle(&mut h, "the report", |a| {
        a.shell.status.starts_with("Mould:")
    });
    let say = h.state().shell.status.clone();
    assert!(
        say.contains("4 face(s) with low draft") && say.contains("0 undercut"),
        "{say}"
    );
    // a shrink of one percent, and the part not kept
    reopen(&mut h, "mould_split");
    type_in(&mut h, "Shrink (fraction)", "0.01");
    tick(&mut h, "Keep the part");
    ok(&mut h);
    let (bxy, pxy) = (60.4 * 50.3, 40.4 * 30.3);
    let cavity = bxy * (30.1 - 12.0) - pxy * (20.1 - 12.0);
    let core = bxy * (12.0 + 10.1) - pxy * (12.0 + 0.1);
    wait_volume(&mut h, "the shrunk halves", cavity + core);
    assert_eq!(measure(&h, None).len(), 2);
    undo_redo_save(&mut h, &project, part + tools, cavity + core);
}
