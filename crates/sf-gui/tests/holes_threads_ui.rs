#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The P2 options of holes and threads in the window: the Hole dialog asks for a drill point only
//! for a blind hole (and its angle only with the point), and for the hand and the starts of a
//! thread only for a tapped hole; the Thread dialog asks for both. A hole made with real pointer
//! events has the volume worked out here (a cylinder and the cone of a 118 degree point). A
//! tapped hole whose thread is not cut is drawn over the 3D view as a cosmetic thread, with its
//! callout, and goes when the hole is suppressed.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::featuredlg::{args, from_feature, initial, spec_for, visible};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A window tall enough that the Hole dialog's fields need no scrolling under the view cube.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-holes-ui-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1800.0, 1400.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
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

/// A box 40 x 30 x 20 and a sketch on its bottom with a circle at (20, 15).
fn block(h: &mut Harness<'static, App>) -> i64 {
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [20, 15], "radius": 2}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    s
}

fn there(h: &Harness<'static, App>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

/// Click a control with a real pointer, scrolled into sight first as a person would.
fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(5);
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(Role::TextInput, label)
        .scroll_to_me();
    h.run_steps(5);
    h.get_by_role_and_label(Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn exact_volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

#[test]
fn the_hole_dialog_asks_for_a_drill_point_only_for_a_blind_hole_and_ok_makes_the_cone() {
    let mut h = window();
    block(&mut h);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Hole").click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    type_in(&mut h, "Diameter (mm)", "6");
    // through the part: no bottom, so no point to ask for
    assert!(!there(&h, "Drill point at the bottom"));
    assert!(!there(&h, "Drill point angle (degrees)"));
    click(&mut h, "Through the whole part");
    type_in(&mut h, "Depth (mm)", "8");
    assert!(there(&h, "Drill point at the bottom"));
    assert!(!there(&h, "Drill point angle (degrees)"));
    click(&mut h, "Drill point at the bottom");
    assert!(there(&h, "Drill point angle (degrees)"));
    // no thread chosen: nothing about the hand or the starts
    assert!(!there(&h, "Left-hand thread") && !there(&h, "Number of starts"));
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(3);
    let want = 24000.0 - PI * 9.0 * 8.0 - PI * 9.0 * (3.0 / 59.0_f64.to_radians().tan()) / 3.0;
    settle(&mut h, "the hole", |a| {
        a.shell.dialog.is_none() && a.shell.docs[0].features.iter().any(|f| f.kind == "hole")
    });
    let got = exact_volume(&h);
    assert!((got - want).abs() < 1e-6 * want, "{got} against {want}");
}

#[test]
fn the_dialogs_ask_for_the_hand_and_the_starts_of_a_thread_and_the_command_keeps_them() {
    let hole = spec_for("Hole").unwrap();
    let mut v = initial(hole);
    v.insert("sketch_id".into(), json!(3));
    let keys = |v: &serde_json::Map<String, Value>| -> Vec<&str> {
        visible(hole, v).iter().map(|f| f.key).collect()
    };
    let k = keys(&v);
    assert!(!k.contains(&"left_hand") && !k.contains(&"starts"));
    assert!(!k.contains(&"drill_point") && !k.contains(&"point_angle"));
    v.insert("standard".into(), json!("M8"));
    assert!(
        !keys(&v).contains(&"left_hand"),
        "a clearance hole has no thread"
    );
    v.insert("purpose".into(), json!("tapped"));
    let k = keys(&v);
    assert!(k.contains(&"left_hand") && k.contains(&"starts"));
    v.insert("through".into(), json!(false));
    assert!(keys(&v).contains(&"drill_point") && !keys(&v).contains(&"point_angle"));
    v.insert("drill_point".into(), json!(true));
    assert!(keys(&v).contains(&"point_angle"));
    v.insert("left_hand".into(), json!(true));
    v.insert("starts".into(), json!("2"));
    let a = args(hole, &v).unwrap();
    assert_eq!(
        (a["left_hand"].clone(), a["drill_point"].clone()),
        (json!(true), json!(true))
    );
    // the command takes what the dialog gives, and the dialog reads it back
    let h = sf_mcp::start_session(None);
    h.call("part.new", json!({}));
    h.call(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let s = h.call("sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    h.call(
        "sketch.add_circle",
        json!({"sketch": s, "center": [20, 15], "radius": 3}),
    );
    let mut a = a;
    a["sketch_id"] = s;
    let r = h.call(hole.command, a.clone());
    assert_eq!(r["ok"], json!(true), "{a}: {r}");
    let id = r["result"]["feature"].as_i64().unwrap();
    let got = h.call("feature.get", json!({"feature": id}));
    let back = from_feature(hole, &got["result"]["feature"]);
    assert_eq!(back["left_hand"], json!(true));
    assert_eq!(back["drill_point"], json!(true));
    let th = h.call("part.threads", json!({}));
    assert_eq!(th["result"]["threads"][0]["starts"], json!(2), "{th}");
    assert_eq!(
        th["result"]["threads"][0]["cosmetic"][0]["callout"],
        json!("M8 (2 starts) LH")
    );
    // the Thread dialog asks for both always
    let thread = spec_for("Thread").unwrap();
    let k: Vec<&str> = visible(thread, &initial(thread))
        .iter()
        .map(|f| f.key)
        .collect();
    assert!(k.contains(&"left_hand") && k.contains(&"starts"), "{k:?}");
}

#[test]
fn a_tapped_hole_whose_thread_is_not_cut_is_drawn_in_the_view_as_a_cosmetic_thread() {
    let mut h = window();
    let s = block(&mut h);
    let made = call(
        &h,
        "feature.add_hole",
        json!({"sketch_id": s, "standard": "M8", "purpose": "tapped", "left_hand": true}),
    );
    let id = made["feature"].as_i64().unwrap();
    settle(&mut h, "the cosmetic thread", |a| {
        !a.shell.docs[0].sketch3d.thread_painted.is_empty()
    });
    // (the harness has no GPU picture that would frame the part: aim the camera at it)
    {
        let cam = &mut h.state_mut().shell.docs[0].camera;
        cam.target = [20.0, 15.0, 10.0];
        cam.distance = 150.0;
    }
    h.run_steps(5);
    let painted = h.state().shell.docs[0].sketch3d.thread_painted.clone();
    assert_eq!(painted.len(), 1, "{painted:?}");
    let p = &painted[0];
    assert_eq!(p.feature, id);
    assert_eq!(p.callout, "M8 LH");
    assert!(p.internal);
    // the rings a pitch apart up the 20 of the hole and the lines along it
    assert!(p.lines >= 5, "{}", p.lines);
    let screen = h.ctx.content_rect();
    let inside = p.at.iter().filter(|q| screen.contains(**q)).count();
    assert!(
        inside * 2 > p.at.len(),
        "{inside} of {} on the screen",
        p.at.len()
    );
    // the rings are round the hole: their points spread across the screen, not one spot
    let (lo, hi) = p.at.iter().fold(
        (
            egui::pos2(f32::MAX, f32::MAX),
            egui::pos2(f32::MIN, f32::MIN),
        ),
        |(lo, hi), q| (lo.min(*q), hi.max(*q)),
    );
    assert!(hi.x - lo.x > 5.0 && hi.y - lo.y > 5.0, "{lo:?} {hi:?}");
    // run 6: the callout is on a plate of the overlay colour, in the strong text (thin accent
    // text over the accent rings could not be read); the pair is held to 4.5:1 in every look
    // and mode by tests/theme.rs
    let plate = p.plate.expect("the callout's plate");
    let t = sf_gui::theme::tokens(&h.ctx);
    let (mut plates, mut texts) = (Vec::new(), Vec::new());
    fn walk(
        s: &egui::Shape,
        plates: &mut Vec<egui::Rect>,
        texts: &mut Vec<(String, egui::Rect, egui::Color32)>,
        ground: egui::Color32,
    ) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, plates, texts, ground)),
            egui::Shape::Rect(r) if r.fill == ground => plates.push(r.rect),
            egui::Shape::Text(x) => texts.push((
                x.galley.text().to_owned(),
                x.visual_bounding_rect(),
                x.fallback_color,
            )),
            _ => {}
        }
    }
    for c in &h.output().shapes {
        walk(&c.shape, &mut plates, &mut texts, t.overlay);
    }
    assert!(
        plates.iter().any(|r| (r.min - plate.min).length() < 0.5),
        "the plate {plate:?} filled with the overlay colour"
    );
    let (_, at, ink) = texts
        .iter()
        .find(|(s, _, _)| s == "M8 LH")
        .expect("the callout painted");
    assert!(plate.contains_rect(*at), "{at:?} on {plate:?}");
    assert_eq!(*ink, t.text_strong);
    // suppressed, none is drawn
    call(&h, "feature.suppress", json!({"feature": id}));
    settle(&mut h, "the thread gone", |a| {
        a.shell.docs[0].sketch3d.thread_painted.is_empty()
    });
}
