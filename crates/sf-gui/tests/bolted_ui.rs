#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Bolted Connection window, used as a person uses it: the ribbon button pressed with the
//! pointer, the wall of a hole clicked in the drawn view, the preview, another washer and kind
//! chosen from the lists, OK as one undo step; a plate made thicker by its file, the message that
//! the bolt no longer fits, and Update. Two plates of 40 x 40, 10 and 12 thick, with holes of 6.6.
//!
//! Lengths by hand (M6: washers 1.6, nut 5.2, two pitches of 1): the stack + 10.4, so 22 gives
//! 32.4 and the 35; without washers 22 + 5.2 + 2 = 29.2 and the 30.

mod crisp_common;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crisp_common::CpuRenderer;
use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::boltui::BoltWin;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
/// One window at a time: the parts of a preview are written in a folder named by the process, which
/// two sessions in one process would share (the program has one).
static ONE: Mutex<()> = Mutex::new(());
type Alone = MutexGuard<'static, ()>;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}: {:?} {}",
            h.state().shell.bolts.win,
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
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

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, role: Role, label: &str) {
    let node = h.get_by_role_and_label(role, label);
    node.scroll_to_me();
    h.run_steps(3);
    let at = h.get_by_role_and_label(role, label).rect().center();
    click_at(h, at);
}

/// Open a drop-down list of the window and press the entry in it.
fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    press(h, Role::ComboBox, list);
    let label = format!("{list}: {entry}");
    h.get_by_label(&label).scroll_to_me();
    h.run_steps(3);
    let at = h.get_by_label(&label).rect().center();
    click_at(h, at);
}

fn plate(h: &Harness<'static, App>, file: &str, thick: f64) {
    let d = call(h, "part.new", json!({}))["doc"].clone();
    call(
        h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 40, "c": thick}),
    );
    call(
        h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "cylinder", "a": 3.3, "b": thick + 2.0, "operation": "cut",
               "origin": [20, 20, -1]}),
    );
    call(
        h,
        "document.save",
        json!({"doc": d, "path": file, "overwrite": true}),
    );
    call(h, "document.close", json!({"doc": d, "discard": true}));
}

/// A window on an assembly of the two plates, the 12 on the 10. No other test has one until the guard is dropped.
fn window(render: bool) -> (Harness<'static, App>, Alone) {
    window_of(render, egui::vec2(1600.0, 1000.0))
}

fn window_of(render: bool, size: egui::Vec2) -> (Harness<'static, App>, Alone) {
    let alone = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-boltui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    if render {
        shell.render = sf_gui::shell::software_render_state();
        assert!(
            shell.render.is_some(),
            "a software Vulkan device (lavapipe)"
        );
    }
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .renderer(CpuRenderer::default())
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    plate(&h, "a.sforge", 10.0);
    plate(&h, "b.sforge", 12.0);
    call(&h, "assembly.new", json!({}));
    call(
        &h,
        "assembly.place",
        json!({"path": "a.sforge", "grounded": true}),
    );
    call(
        &h,
        "assembly.place",
        json!({"path": "b.sforge", "position": [0, 0, 10], "grounded": true}),
    );
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.bodies.len() == 2)
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(5);
    (h, alone)
}

fn win<'a>(h: &'a Harness<'static, App>) -> &'a BoltWin {
    h.state().shell.bolts.win.as_ref().expect("the window")
}

/// The bodies the view shows, by name.
fn shown(h: &Harness<'static, App>) -> Vec<String> {
    let s = &h.state().shell;
    let mut v: Vec<String> = s.docs[s.active]
        .shown_bodies()
        .iter()
        .map(|b| b.name.clone())
        .collect();
    v.sort();
    v
}

fn bodies(h: &Harness<'static, App>) -> usize {
    let s = &h.state().shell;
    s.docs[s.active].bodies.len()
}

/// A picture of the window, when asked for (`SF_BOLT_SHOTS` names the folder).
fn picture(h: &mut Harness<'static, App>, name: &str) {
    if let Some(dir) = std::env::var_os("SF_BOLT_SHOTS") {
        let to = PathBuf::from(dir).join(format!("{name}.png"));
        h.render().unwrap().save(to).unwrap();
    }
}

fn has_answer(a: &App, title: &str) -> bool {
    a.shell.bolts.win.as_ref().is_some_and(|w| {
        w.answer.is_some()
            && w.summary()
                .iter()
                .any(|l| l.starts_with(&format!("{title}:")))
    })
}

/// Select the wall of the hole of plate `name`: the face whose points are 3.3 from the axis.
fn select_wall(h: &mut Harness<'static, App>, name: &str) {
    let s = &mut h.state_mut().shell;
    let d = &mut s.docs[s.active];
    let b = d.bodies.iter().find(|b| b.name == name).unwrap();
    let face = b
        .faces
        .iter()
        .position(|f| {
            f.as_ref().is_some_and(|f| {
                f.positions
                    .chunks(3)
                    .all(|p| near((p[0] - 20.0).hypot(p[1] - 20.0), 3.3))
            })
        })
        .expect("the wall");
    let sel = (b.id, Some(sf_viewport::Element::Face(face as u32)));
    d.select(Some(sel));
    h.run_steps(2);
}

#[test]
fn a_hole_clicked_in_the_view_gets_its_bolt_and_ok_is_one_undo_step() {
    let (mut h, _alone) = window(true);
    press(&mut h, Role::Button, "Bolt");
    assert!(win(&h).request().is_err(), "no hole yet");
    // the far side of the wall of the upper plate's hole, 1 mm under its top (22), as it is seen
    let (at, plates) = {
        let s = &h.state().shell;
        let r = s.viewport_rects[&s.active];
        let (w, hh) = (f64::from(r.width()), f64::from(r.height()));
        let cam = s.docs[s.active].camera;
        let (_, dir) = cam.ray(w / 2.0, hh / 2.0, w, hh);
        let l = dir[0].hypot(dir[1]);
        let p = [20.0 + 3.3 * dir[0] / l, 20.0 + 3.3 * dir[1] / l, 21.0];
        let (x, y, _) = cam.project(p, w, hh).unwrap();
        (r.min + egui::vec2(x as f32, y as f32), shown(&h))
    };
    assert_eq!(plates, ["a:1", "b:1"]);
    click_at(&mut h, at);
    settle(&mut h, "the proposal", |a| has_answer(a, "ISO 4017 M6x35"));
    let w = win(&h);
    assert_eq!(w.holes.len(), 1);
    assert_eq!(w.holes[0]["occurrence"], "b:1");
    let said = w.summary();
    assert_eq!(said[0], "Clamped 22 mm (b:1 12, a:1 10)");
    assert_eq!(
        said[1],
        "ISO 4017 M6x35: at least 32.4 mm long, 4.6 mm out of the nut"
    );
    assert!(
        w.numbers()
            .contains(&"nut height 5.2: ISO 4032, M6 m (cross-checked)".to_owned()),
        "{:?}",
        w.numbers()
    );
    assert_eq!(
        w.parts().as_deref(),
        Some("1 x ISO 4017 M6x35, 2 x ISO 7089 M6, 1 x ISO 4032 M6")
    );
    // the preview has the four parts, the assembly has not
    assert_eq!(shown(&h).len(), 6, "{:?}", shown(&h));
    assert_eq!(bodies(&h), 2);
    press(&mut h, Role::Button, "OK");
    settle(&mut h, "the parts", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 6
    });
    assert!(h.state().shell.bolts.win.is_none(), "OK closes the window");
    assert!(
        h.state()
            .shell
            .status
            .contains("Bolted:1 is ISO 4017 M6x35"),
        "{}",
        h.state().shell.status
    );
    let info = call(&h, "assembly.info", json!({}));
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
    call(&h, "session.undo", json!({}));
    settle(&mut h, "undo", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 2
    });
}

#[test]
fn another_kind_and_no_washers_are_chosen_from_the_lists_and_cancel_leaves_nothing() {
    let (mut h, _alone) = window(false);
    press(&mut h, Role::Button, "Bolt");
    select_wall(&mut h, "b:1");
    settle(&mut h, "the proposal", |a| has_answer(a, "ISO 4017 M6x35"));
    picture(&mut h, "new");
    let cap = sf_assembly::bolt_plan::kind_label("iso4762");
    choose(&mut h, "Bolt", &cap);
    settle(&mut h, "the cap screw", |a| has_answer(a, "ISO 4762 M6x35"));
    choose(&mut h, "Head washer", "No washer");
    choose(&mut h, "Nut washer", "No washer");
    settle(&mut h, "no washers", |a| has_answer(a, "ISO 4762 M6x30"));
    // a longer one that fits is in the list
    choose(&mut h, "Length", "45 mm");
    settle(&mut h, "the longer", |a| has_answer(a, "ISO 4762 M6x45"));
    // the head at the bottom: under z = 0
    press(&mut h, Role::CheckBox, "Head at the other end");
    settle(&mut h, "the bolt turned", |a| {
        a.shell.docs[a.shell.active].shown_bodies().iter().any(|b| {
            b.name.starts_with("ISO 4762")
                && near(
                    sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap().0[2],
                    -6.0,
                )
        })
    });
    // what does not go in the hole is refused where it is asked for, and OK is off
    choose(&mut h, "Bolt", "Automatic");
    h.state_mut().shell.bolts.win.as_mut().unwrap().want.size = Some("M8".into());
    settle(&mut h, "the refusal", |a| {
        a.shell
            .bolts
            .win
            .as_ref()
            .is_some_and(|w| w.error.as_ref().is_some_and(|e| e.contains("M8")))
    });
    assert_eq!(shown(&h).len(), 2, "no preview of what cannot be");
    press(&mut h, Role::Button, "OK");
    assert!(h.state().shell.bolts.win.is_some(), "OK does nothing");
    press(&mut h, Role::Button, "Cancel");
    assert!(h.state().shell.bolts.win.is_none());
    h.run_steps(5);
    assert_eq!((bodies(&h), shown(&h).len()), (2, 2));
}

#[test]
fn a_thicker_plate_is_told_of_and_update_makes_the_bolt_longer() {
    let (mut h, _alone) = window(false);
    press(&mut h, Role::Button, "Bolt");
    select_wall(&mut h, "b:1");
    settle(&mut h, "the proposal", |a| has_answer(a, "ISO 4017 M6x35"));
    press(&mut h, Role::Button, "OK");
    settle(&mut h, "the parts", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 6
    });
    let state = |a: &App| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .and_then(|i| i.bolted.first().map(|c| c.state.clone()))
    };
    assert_eq!(state(h.state()).as_deref(), Some("ok"));
    assert!(h.state().shell.msgs.problems().is_empty());
    // the upper plate becomes 18: 28 + 10.4 = 38.4
    let doc = {
        let s = &h.state().shell;
        s.docs[s.active].id.clone().unwrap()
    };
    std::thread::sleep(Duration::from_millis(20));
    plate(&h, "b.sforge", 18.0);
    call(&h, "document.activate", json!({"doc": doc}));
    call(&h, "assembly.info", json!({"doc": doc}));
    h.state().shell.live.as_ref().unwrap().refresh_view();
    settle(&mut h, "the assembly to know", |a| {
        state(a).as_deref() == Some("too_short")
    });
    // it is a problem of the Messages window, in words
    settle(&mut h, "the problem", |a| {
        a.shell.msgs.problems().iter().any(|p| {
            p.report.key.code == sf_gui::boltui::MISFIT
                && p.report.text.contains("38.4")
                && p.report.text.contains("ISO 4017 M6x40")
        })
    });
    // the window lists it, with Update
    press(&mut h, Role::Button, "Bolt");
    h.run_steps(3);
    picture(&mut h, "update");
    press(&mut h, Role::Button, "Update Bolted:1");
    settle(&mut h, "the longer bolt", |a| {
        state(a).as_deref() == Some("ok")
            && a.shell.docs[a.shell.active]
                .bodies
                .iter()
                .any(|b| b.name.starts_with("ISO 4017 M6x40"))
    });
    settle(&mut h, "the problem to go", |a| {
        a.shell.msgs.problems().is_empty()
    });
    // Change loads it: without washers it is 28 + 5.2 + 2 = 35.2, still 40; with M5 asked for
    // the hole is wide, and that is said
    press(&mut h, Role::Button, "Change Bolted:1");
    settle(&mut h, "the connection", |a| {
        has_answer(a, "ISO 4017 M6x40")
    });
    choose(&mut h, "Size", "M5");
    settle(&mut h, "the smaller", |a| {
        a.shell
            .bolts
            .win
            .as_ref()
            .is_some_and(|w| w.summary().iter().any(|l| l.starts_with("ISO 4017 M5x")))
    });
    press(&mut h, Role::Button, "OK");
    settle(&mut h, "the M5", |a| {
        a.shell.docs[a.shell.active]
            .bodies
            .iter()
            .any(|b| b.name.starts_with("ISO 4017 M5x"))
    });
    assert_eq!(bodies(&h), 6, "the same parts, changed");
    // thicker again, and put right from the card that tells of it: 40 clamped, M5 washers of 1, a
    // nut of 4.7 and two pitches of 0.8 make 48.3, so the 50
    std::thread::sleep(Duration::from_millis(20));
    plate(&h, "b.sforge", 30.0);
    call(&h, "document.activate", json!({"doc": doc}));
    h.state().shell.live.as_ref().unwrap().refresh_view();
    settle(&mut h, "the card", |a| {
        a.shell
            .msgs
            .problems()
            .iter()
            .any(|p| p.report.text.contains("48.3"))
    });
    h.run_steps(10);
    press(&mut h, Role::Button, "Update");
    settle(&mut h, "the bolt of 50", |a| {
        state(a).as_deref() == Some("ok")
            && a.shell.docs[a.shell.active]
                .bodies
                .iter()
                .any(|b| b.name.starts_with("ISO 4017 M5x50"))
    });
}

#[test]
fn the_wheel_on_the_controls_shows_their_long_tips() {
    let (mut h, _alone) = window(false);
    press(&mut h, Role::Button, "Bolt");
    select_wall(&mut h, "b:1");
    settle(&mut h, "the proposal", |a| has_answer(a, "ISO 4017 M6x35"));
    for (role, label, key) in [
        (Role::ComboBox, "Size", "bolt:Size"),
        (Role::ComboBox, "Head washer", "bolt:Head washer"),
        (
            Role::CheckBox,
            "Every hole like it",
            "bolt:Every hole like it",
        ),
    ] {
        h.get_by_role_and_label(role, label).scroll_to_me();
        h.run_steps(3);
        let at = h.get_by_role_and_label(role, label).rect().center();
        h.hover_at(at);
        h.run_steps(20);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        h.run_steps(5);
        let long = tip(key).unwrap().1;
        assert!(
            h.query_all_by_label_contains(&long[..40]).next().is_some(),
            "{key}: the long tip is not shown"
        );
        h.hover_at(egui::pos2(5.0, 995.0));
        h.run_steps(5);
    }
}

/// 1280 x 720 at 150 %: 853 x 480 points. The buttons at the end stay in the window, and the
/// lists above them are reached by scrolling.
#[test]
fn the_window_fits_a_small_screen_with_its_buttons_in_reach() {
    let (mut h, _alone) = window_of(false, egui::vec2(853.0, 480.0));
    // (the ribbon may have the button in its More menu here)
    h.state_mut().shell.run_command("Bolt");
    h.run_steps(3);
    select_wall(&mut h, "b:1");
    settle(&mut h, "the proposal", |a| has_answer(a, "ISO 4017 M6x35"));
    h.run_steps(5);
    picture(&mut h, "small");
    for label in ["OK", "Cancel"] {
        let r = h.get_by_role_and_label(Role::Button, label).rect();
        assert!(
            r.min.x >= 0.0 && r.min.y >= 0.0 && r.max.x <= 853.0 && r.max.y <= 480.0,
            "{label} at {r:?}"
        );
    }
    choose(&mut h, "Nut washer", "No washer");
    // 22 + 1.6 + 5.2 + 2 = 30.8
    settle(&mut h, "no washer", |a| {
        a.shell.bolts.win.as_ref().is_some_and(|w| {
            w.summary()
                .contains(&"ISO 4017 M6x35: at least 30.8 mm long, 6.2 mm out of the nut".into())
        })
    });
}
