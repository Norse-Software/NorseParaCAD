#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The windows of the wave 2 commands, used with real pointer events: a sweep that is turned by a
//! guide curve and then twisted, a stretch that only reaches the material beyond a level, and a
//! thread with a tolerance class. Every number is worked out here: a square swept straight keeps
//! its area at every level whatever turn it gets (Cavalieri), so the volume is area x length; a
//! 10 cube stretched 3 times above z = 4 is 100 x (4 + 6 x 3), and below z = 6 by 2 it reaches
//! down to z = -6; M6 in class 6g has a major diameter between 5.794 and 5.974 (the table of
//! ISO 965-1). Each window also shows its new fields' tips: a hover shows the short one, the
//! middle button the long one.

mod dialog_reach;
use dialog_reach::reach;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Element;

static N: AtomicUsize = AtomicUsize::new(0);

const PI: f64 = std::f64::consts::PI;

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-wave2-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 900.0))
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
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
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

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(Role::Button, "Fit")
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
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert!(
        d.error.is_none() && d.missing.is_none(),
        "before OK: error {:?}, missing {:?}, values {:?}",
        d.error,
        d.missing,
        d.values
    );
    h.get_by_role_and_label(Role::Button, "OK").click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reach(h, Some(Role::TextInput), label);
    h.get_by_role_and_label(Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn clear(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Some(Role::TextInput), label);
    h.get_by_role_and_label(Role::TextInput, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Delete);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Some(Role::ComboBox), list);
    h.get_by_role_and_label(Role::ComboBox, list).click();
    h.run_steps(3);
    // (the entry of the open list, not the row of the same name in the feature tree on the left)
    h.get_all_by_label(entry)
        .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn there(h: &Harness<'static, App>, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn button(h: &mut Harness<'static, App>, tab_name: &str, label: &str) {
    h.state_mut().shell.ribbon_tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == tab_name)
        .unwrap();
    h.run_steps(3);
    h.get_all_by_role_and_label(Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn total(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn wait_total(h: &mut Harness<'static, App>, what: &str, want: f64) {
    let t = Instant::now();
    loop {
        let now = total(h);
        if (now - want).abs() <= 1e-4 * want.abs().max(1.0) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}: volume {now}, wanted {want}; status {}",
            h.state().shell.status
        );
        h.run_steps(2);
    }
}

fn name_of(h: &Harness<'static, App>, id: i64) -> String {
    h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == id)
        .unwrap()
        .name
        .clone()
}

/// A double click on the feature of this kind in the tree, and the window that opens with it.
fn reopen(h: &mut Harness<'static, App>, kind: &str) {
    settle(h, &format!("a {kind} feature in the tree"), |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == kind)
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
                && n.accesskit_node().role() == Role::Button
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
    settle(h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
}

fn stored(h: &Harness<'static, App>, name: &str) -> Value {
    call(h, "feature.get", json!({"feature": name}))["result"]["feature"].clone()
}

/// Hover the control: the short tip and the reminder show, the long one waits; a real press of
/// the middle button shows the long one.
fn tip_of(h: &mut Harness<'static, App>, role: Role, label: &str, key: &str) {
    use sf_gui::tips::{HINT, tip};
    reach(h, Some(role), label);
    let at = h.get_by_role_and_label(role, label).rect().center();
    h.hover_at(at);
    h.run_steps(16);
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    assert!(long.len() <= 330 && short.len() <= 60, "{key}");
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(h.query_by_label(long).is_none(), "{key}: long tip too soon");
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(16);
    h.get_by_label(long);
    h.hover_at(egui::pos2(5.0, 5.0));
    h.run_steps(4);
}

// ------------------------------------------------------------------ sweep: twist and guide

#[test]
fn a_sweep_turned_by_a_guide_curve_and_then_twisted_from_its_window() {
    let mut h = window();
    // a 20 square about the origin, a path straight up 60 and a guide beside it, both 3D sketches
    let sq = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sq, "corner1": [-10, -10], "corner2": [10, 10]}),
    );
    let line = |h: &Harness<'static, App>, pts: [[f64; 3]; 2]| -> i64 {
        let id = call(h, "sketch.new_space", json!({}))["result"]["sketch"]
            .as_i64()
            .unwrap();
        call(
            h,
            "sketch.add_space_polyline",
            json!({"sketch": id, "points": pts}),
        );
        id
    };
    let path = line(&h, [[0.0, 0.0, 0.0], [0.0, 0.0, 60.0]]);
    let guide = line(&h, [[40.0, 0.0, 0.0], [40.0, 40.0, 60.0]]);
    settle(&mut h, "the sketches", |a| {
        [sq, path, guide]
            .iter()
            .all(|id| a.shell.docs[0].features.iter().any(|f| f.id == *id))
    });
    h.run_steps(3);
    button(&mut h, "3D Model", "Sweep");
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    let (n_sq, n_path, n_guide) = (name_of(&h, sq), name_of(&h, path), name_of(&h, guide));
    choose(&mut h, "Profile sketch", &n_sq);
    choose(&mut h, "Path sketch", &n_path);
    // not turned: neither a twist nor a guide is asked for
    assert!(!there(&h, "Twist (degrees)") && !there(&h, "Guide curve"));
    choose(&mut h, "Turning along the path", "Turned by a guide curve");
    assert!(there(&h, "Guide curve") && !there(&h, "Twist (degrees)"));
    choose(&mut h, "Guide curve", &n_guide);
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["guide_id"],
        json!(guide),
        "{n_guide} chosen as the guide"
    );
    tip_of(
        &mut h,
        Role::ComboBox,
        "Turning along the path",
        "field:sweep.turn",
    );
    tip_of(
        &mut h,
        Role::ComboBox,
        "Guide curve",
        "field:sweep.guide_id",
    );
    tip_of(
        &mut h,
        Role::ComboBox,
        "The guide",
        "field:sweep.guide_mode",
    );
    ok(&mut h);
    // turning keeps the area of every level: 20 x 20 x 60
    wait_total(&mut h, "the guided sweep", 24000.0);
    let f = stored(&h, "Sweep");
    assert_eq!(f["guide_id"], json!(guide), "{f}");
    // (the default, orient, is not written to the file)
    assert!(
        f["guide_mode"].is_null() || f["guide_mode"] == json!("orient"),
        "{f}"
    );
    assert!(f["twist"].is_null(), "{f}");

    // the same window, twisted 90 degrees instead: the guide is let go
    reopen(&mut h, "sweep");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["turn"],
        json!("guide")
    );
    choose(&mut h, "Turning along the path", "Twisted");
    assert!(there(&h, "Twist (degrees)") && !there(&h, "Guide curve"));
    tip_of(
        &mut h,
        Role::TextInput,
        "Twist (degrees)",
        "field:sweep.twist",
    );
    type_in(&mut h, "Twist (degrees)", "90");
    ok(&mut h);
    wait_total(&mut h, "the twisted sweep", 24000.0);
    let f = stored(&h, "Sweep");
    assert_eq!(f["twist"], json!("90"), "{f}");
    assert!(f["guide_id"].is_null(), "{f}");
    // and the window shows it as twisted when it is opened again
    reopen(&mut h, "sweep");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["turn"],
        json!("twist")
    );
}

// ------------------------------------------------------------------ stretch with a limit

#[test]
fn a_stretch_beyond_a_level_from_the_scale_window_leaves_the_rest_alone() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    button(&mut h, "Surface", "Scale");
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    let level = "Only beyond this level (mm, blank: all)";
    // the level and the side are for a stretch only
    assert!(!there(&h, level));
    choose(&mut h, "Scale", "Along one axis only (stretch)");
    assert!(there(&h, level));
    // (the side is asked for once there is a level)
    assert!(!there(&h, "Stretch the part"));
    type_in(&mut h, "Factor", "3");
    type_in(&mut h, level, "4");
    assert!(there(&h, "Stretch the part"));
    tip_of(&mut h, Role::TextInput, level, "field:scale.limit");
    tip_of(
        &mut h,
        Role::ComboBox,
        "Stretch the part",
        "field:scale.limit_side",
    );
    ok(&mut h);
    // 4 stay, the 6 above stretch to 18: 10 x 10 x 22
    wait_total(&mut h, "the limited stretch", 2200.0);
    let f = stored(&h, "Stretch");
    assert_eq!(f["limit"], json!("4"), "{f}");
    assert!(
        f["limit_side"].is_null() || f["limit_side"] == json!("above"),
        "{f}"
    );
    let b = call(&h, "part.measure", json!({}))["result"]["bodies"][0].clone();
    let top = b["bounds"]["max"][2]
        .as_f64()
        .or_else(|| b["bbox"]["max"][2].as_f64());
    if let Some(top) = top {
        assert!((top - 22.0).abs() < 1e-6, "{b}");
    }

    // below 6 by 2: the lower 6 become 12 and the part reaches down to -6
    reopen(&mut h, "scale");
    choose(
        &mut h,
        "Stretch the part",
        "Below the level (smaller coordinates)",
    );
    type_in(&mut h, level, "6");
    type_in(&mut h, "Factor", "2");
    ok(&mut h);
    wait_total(&mut h, "the stretch below", 1600.0);
    assert_eq!(stored(&h, "Stretch")["limit_side"], json!("below"));

    // no level: the whole part, about the origin
    reopen(&mut h, "scale");
    clear(&mut h, level);
    assert!(!there(&h, "Stretch the part"));
    ok(&mut h);
    wait_total(&mut h, "the whole stretch", 2000.0);
    assert!(stored(&h, "Stretch")["limit"].is_null());
}

// ------------------------------------------------------------------ thread: tolerance class

#[test]
fn a_thread_with_a_tolerance_class_from_the_thread_window_has_the_limits_of_the_class() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 30}),
    );
    settle(&mut h, "the shaft", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    let r = 3.0 * std::f64::consts::FRAC_1_SQRT_2;
    let at = on_screen(&h, [r, -r, 15.0]);
    click_at(&mut h, at);
    assert!(
        matches!(
            h.state().shell.docs[0].selected,
            Some((_, Some(Element::Face(_))))
        ),
        "{:?}",
        h.state().shell.docs[0].selected
    );
    button(&mut h, "3D Model", "Thread");
    reach(&mut h, Some(Role::Button), "Add selected face");
    h.get_by_role_and_label(Role::Button, "Add selected face")
        .click();
    h.run_steps(3);
    choose(&mut h, "Thread: kind", "Metric, coarse");
    choose(&mut h, "Thread: size", "M6");
    let label = "Tolerance class (blank: basic)";
    tip_of(
        &mut h,
        Role::TextInput,
        label,
        "field:thread.tolerance_class",
    );
    type_in(&mut h, label, "6g");
    ok(&mut h);
    settle(&mut h, "the thread", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "thread")
    });
    let f = stored(&h, "Thread");
    assert_eq!(f["tolerance_class"], json!("6g"), "{f}");
    // ISO 965-1: M6 6g, major diameter 5.794 to 5.974
    let th = call(&h, "part.threads", json!({}))["result"]["threads"][0].clone();
    let limits = &th["form"]["limits"];
    assert!(
        (limits["major_min"].as_f64().unwrap() - 5.794).abs() < 0.01
            && (limits["major_max"].as_f64().unwrap() - 5.974).abs() < 0.01,
        "{th}"
    );
    // the class is let go again from the same window
    reopen(&mut h, "thread");
    assert!(there(&h, label));
    clear(&mut h, label);
    ok(&mut h);
    let t = Instant::now();
    while !{
        let c = stored(&h, "Thread")["tolerance_class"].clone();
        c.is_null() || c == json!("")
    } {
        assert!(t.elapsed() < Duration::from_secs(30), "the class is kept");
        h.run_steps(2);
    }
}

// ------------------------------------------------------------------ inch clearance holes

#[test]
fn a_clearance_hole_for_a_unified_thread_from_the_hole_window_uses_the_inch_drill_and_counterbore()
{
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [20, 15], "radius": 2}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    button(&mut h, "3D Model", "Hole");
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    choose(
        &mut h,
        "Thread or screw size: kind",
        "Unified, coarse (UNC)",
    );
    choose(&mut h, "Thread or screw size: size", "1/4-20 UNC");
    ok(&mut h);
    // the usual fit asks for the letter H drill, 0.266 in, through the 20 mm block
    let inch = 25.4;
    let hole = |d_in: f64, length: f64| PI * (d_in * inch / 2.0).powi(2) * length;
    wait_total(&mut h, "the inch hole", 24000.0 - hole(0.266, 20.0));

    // a close fit (F, 0.257 in) with a socket head: the counterbore is the head's 0.375 in plus
    // 0.03 in, up to the next 1/64 in (26/64 in), as deep as the head is high (1/4 in)
    reopen(&mut h, "hole");
    choose(&mut h, "How loose", "Close");
    choose(&mut h, "Screw head", "Socket head (counterbore)");
    ok(&mut h);
    let depth = 0.25 * inch;
    let want = 24000.0 - hole(0.257, 20.0 - depth) - hole(26.0 / 64.0, depth);
    wait_total(&mut h, "the counterbored inch hole", want);
}
