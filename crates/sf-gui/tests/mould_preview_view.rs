#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The 3D view while a dialog's preview is computed: the part stays in the view (never a blank
//! one), a small "Computing preview..." note stands in the dialog once the try has taken a
//! moment, and the result replaces the part when it comes back. The slow try is made certain by
//! holding the session's thread with a job that waits for a message from the test, so nothing
//! here depends on how busy the machine is.

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::featureui::PREVIEW_NOTE;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Body;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn window_with_a_box() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 1400.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let r = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h
}

fn names(bodies: &[Body]) -> Vec<String> {
    bodies.iter().map(|b| b.name.clone()).collect()
}

#[test]
fn the_view_keeps_the_part_while_the_mould_preview_is_computed_and_shows_the_result_after() {
    let mut h = window_with_a_box();
    let part = names(&h.state().shell.docs[0].bodies);
    assert_eq!(part, ["Solid1"]);

    // the session is busy: whatever is asked of it waits until the test lets go
    let (release, held) = channel::<()>();
    let host = h.state().shell.live.as_ref().unwrap().host.clone();
    let busy = std::thread::spawn(move || {
        host.run(move |_, _| {
            let _ = held.recv();
        })
    });

    let tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "Design")
        .unwrap();
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Mould Split")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_some());

    // right after it opens, and then for as long as the try is out: the part is what is drawn
    for _ in 0..3 {
        let s = &h.state().shell;
        assert!(s.dialog.as_ref().unwrap().inflight);
        assert!(s.docs[0].preview.is_none());
        assert_eq!(names(s.docs[0].shown_bodies()), part);
        h.step();
    }
    // the note stands once the try has taken a moment (not at once: a quick one would flicker)
    assert!(h.query_by_label(PREVIEW_NOTE).is_none());
    std::thread::sleep(Duration::from_millis(450));
    h.run_steps(3);
    h.get_by_label(PREVIEW_NOTE);
    assert!(h.state().shell.dialog.as_ref().unwrap().inflight);
    assert_eq!(names(h.state().shell.docs[0].shown_bodies()), part);

    // the session is free: the result comes, replaces the part in the view, and the note goes
    release.send(()).unwrap();
    busy.join().unwrap();
    settle(&mut h, "the preview", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| !d.inflight)
    });
    h.run_steps(3);
    let shown = names(h.state().shell.docs[0].shown_bodies());
    assert_eq!(shown, ["Solid1", "Mould Cavity", "Mould Core"]);
    assert!(h.query_by_label(PREVIEW_NOTE).is_none());
}

fn body(id: u32, name: &str) -> Body {
    Body {
        id,
        name: name.into(),
        colour: [200, 200, 200],
        revision: 1,
        faces: vec![],
        edges: vec![],
        surface: None,
        face_surfaces: Default::default(),
    }
}

#[test]
fn a_preview_with_no_body_in_it_never_blanks_the_view() {
    let mut d = Doc::new("P.sforge", Kind::Part, vec![body(0, "Solid1")], vec![]);
    assert_eq!(names(d.shown_bodies()), ["Solid1"]);
    d.set_preview(vec![]);
    assert!(d.preview.is_some());
    assert_eq!(names(d.shown_bodies()), ["Solid1"], "an empty result");
    d.set_preview(vec![body(7, "Result")]);
    assert_eq!(names(d.shown_bodies()), ["Result"]);
    d.clear_preview();
    assert_eq!(names(d.shown_bodies()), ["Solid1"]);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

#[test]
fn a_changed_value_asks_again_at_once_and_the_stale_try_is_dropped_unworked() {
    let mut h = window_with_a_box();
    let part = sf_viewport::bounds_of(&h.state().shell.docs[0].bodies).unwrap();

    // the session is busy: the first try (margin 10) waits for it
    let (release, held) = channel::<()>();
    let host = h.state().shell.live.as_ref().unwrap().host.clone();
    let busy = std::thread::spawn(move || {
        host.run(move |_, _| {
            let _ = held.recv();
        })
    });
    let tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "Design")
        .unwrap();
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Mould Split")
        .click();
    h.run_steps(3);
    let first = h.state().shell.dialog.as_ref().unwrap().token;
    assert!(h.state().shell.dialog.as_ref().unwrap().inflight);

    // a new margin, typed: asked for at once, while the first try still waits
    type_in(&mut h, "Margin round the part (mm)", "4");
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert!(
        d.token > first,
        "a newer try was asked: {} after {first}",
        d.token
    );
    assert_eq!(d.asked.as_ref().unwrap()["margin"], json!(4));
    assert!(d.inflight);
    assert_eq!(d.previews, 0);
    // the part is still what is drawn
    assert_eq!(names(h.state().shell.docs[0].shown_bodies()), ["Solid1"]);

    // the session is free: the first try is dropped without being worked out, and only the
    // newest comes back, with the block 4 mm round the part
    release.send(()).unwrap();
    busy.join().unwrap();
    settle(&mut h, "the newest preview", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| !d.inflight)
    });
    h.run_steps(3);
    let s = &h.state().shell;
    assert!(s.live.as_ref().unwrap().dropped_previews() >= 1);
    let d = s.dialog.as_ref().unwrap();
    assert_eq!(d.previews, 1, "only the newest try counted");
    assert!(d.error.is_none(), "{:?}", d.error);
    let cavity = s.docs[0]
        .shown_bodies()
        .iter()
        .find(|b| b.name == "Mould Cavity")
        .expect("the cavity half");
    let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(cavity)).unwrap();
    for k in 0..2 {
        let wide = hi[k] - lo[k];
        let want = part.1[k] - part.0[k] + 8.0;
        assert!(
            (wide - want).abs() < 1e-6,
            "axis {k}: {wide} against {want}"
        );
    }
}

/// A body with one triangle at these corners, for its box.
fn triangle(id: u32, name: &str, corners: [[f64; 3]; 3]) -> Body {
    let mut b = body(id, name);
    b.faces = vec![Some(sf_kernel::mesh::FaceMesh {
        deflection: 0.0,
        positions: corners.iter().flatten().copied().collect(),
        normals: [[0.0, 0.0, 1.0]; 3].iter().flatten().copied().collect(),
        indices: vec![0, 1, 2],
    })];
    b
}

/// A dialog that is open while the Print tab is in front (left open when the tab was entered,
/// or opened there by a shortcut) shows its preview where the part stands on the plate: a body
/// the plate knows where its namesake stands, a new body (a mould half) where the part stands.
/// As modelled when the plate is not drawn (every other tab).
#[test]
fn a_preview_while_the_plate_is_drawn_stands_where_the_part_stands_on_it() {
    use sf_gui::printview::{PlateBody, PlateView};
    let corners = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
    let part = triangle(0, "Solid1", corners);
    let half = triangle(1, "Mould Core", corners);
    let mut d = Doc::new("P.sforge", Kind::Part, vec![part.clone()], vec![]);
    let x = |bodies: &[Body], name: &str| {
        let b = bodies.iter().find(|b| b.name == name).unwrap();
        sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap().0[0]
    };
    // as modelled: nothing moves
    d.set_mould_preview(vec![part.clone(), half.clone()]);
    let p = d.preview.clone().unwrap();
    assert!(x(&p, "Solid1").abs() < 1e-9 && x(&p, "Mould Core").abs() < 1e-9);
    // on the plate, 100 mm along X
    d.set_plate_view(Some(PlateView {
        bodies: vec![PlateBody {
            name: "Solid1".into(),
            matrix: [
                [1.0, 0.0, 0.0, 100.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ],
            colour: [200, 200, 200],
            include: true,
        }],
        ..Default::default()
    }));
    d.set_mould_preview(vec![part, half]);
    let p = d.preview.clone().unwrap();
    assert!(
        (x(&p, "Solid1") - 100.0).abs() < 1e-9,
        "the part on the plate"
    );
    assert!(
        (x(&p, "Mould Core") - 100.0).abs() < 1e-9,
        "the half round the part"
    );
}
