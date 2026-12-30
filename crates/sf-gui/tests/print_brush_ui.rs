#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The brush for filament zones done with the mouse: Region mode "Brush", Paint on, a drag on
//! the top of a 20 x 20 x 10 box makes a colour region (the skin under the painted patch), the
//! next drag adds to it, Erase takes paint away, Esc stops, one drag is one step for Undo, and
//! Remove takes the region away. The expected volumes are worked out here from the
//! formula of a capsule (the drag is 10 mm long), within what the sampling of the pointer allows.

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

mod print_side;
use print_side::{reach, tab};

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-brush-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 10}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn regions(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "print.region_list", json!({}))["result"]["regions"]
        .as_array()
        .cloned()
        .unwrap()
}

fn show_print(h: &mut Harness<'static, App>) {
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    // since F20 the Print tab switches Show on plate on by itself and draws the bed (its bodies
    // count in the view's bounds and list); this test is about the part as before
    h.state_mut().shell.print.bed.hidden = true;
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(2);
    reach(h, Role::Button, "Print Setup").click();
    h.run_steps(3);
    settle(h, "the recipe", |a| a.shell.print.state.is_some());
    h.run_steps(3);
    // the brush controls are on the Colour tab of the sidebar's Settings section
    tab(h, "Colour");
}

fn norm(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|x| x / l)
}

/// Look down at the box (a little from the front) and fit it in the view.
fn look_down(h: &mut Harness<'static, App>) {
    let rect = h.state().shell.viewport_rects[&0];
    let d = &mut h.state_mut().shell.docs[0];
    let t = norm([0.0, -0.05, 1.0]);
    d.camera.towards = t;
    d.camera.up = norm([0.0, 1.0, 0.05]);
    d.camera.fit(
        d.bounds.unwrap(),
        f64::from(rect.width()) / f64::from(rect.height()),
        2.2,
    );
    // a little to the left, clear of the cards over the middle of the view (the view is narrower
    // now that the Print tab's right-hand panel is open: a pan of 250 put the model off its edge)
    d.camera.pan(-80.0, 0.0, f64::from(rect.height()));
    d.dirty = true;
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

fn drag_px(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    assert_eq!(
        h.ctx.layer_id_at(from),
        Some(egui::LayerId::background()),
        "a window is over {from:?}"
    );
    for k in 1..=12 {
        let t = k as f32 / 12.0;
        h.hover_at(from + (to - from) * t);
        h.run_steps(2);
    }
    h.drop_at(to);
    h.run_steps(3);
}

fn choose_brush(h: &mut Harness<'static, App>) {
    reach(h, Role::ComboBox, "Region mode").click();
    h.run_steps(3);
    h.get_all_by_label("Brush").last().unwrap().click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Role::CheckBox, label).click();
    h.run_steps(3);
}

#[test]
fn painting_with_the_mouse_makes_a_region_and_the_next_drags_add_and_erase() {
    let mut h = window();
    show_print(&mut h);
    choose_brush(&mut h);
    // Add Region is grey in this mode: painting makes the regions
    assert!(
        h.get_by_role_and_label(Role::Button, "Add Region")
            .accesskit_node()
            .is_disabled()
    );
    {
        let b = &mut h.state_mut().shell.print.brush;
        b.radius = 2.0;
    }
    h.state_mut().shell.print.colour.slot = 2;
    h.state_mut().shell.print.colour.depth = 1.0;
    h.run_steps(2);
    tick(&mut h, "Paint");
    // Paint switched Show on plate on, so the regions are drawn
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    look_down(&mut h);
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    assert!((hi[2] - 10.0).abs() < 1e-6, "{lo:?} {hi:?}");
    // the circle follows the pointer on the surface
    let p1 = on_screen(&h, [lo[0] + 5.0, lo[1] + 6.0, hi[2]]);
    let p2 = on_screen(&h, [lo[0] + 15.0, lo[1] + 6.0, hi[2]]);
    h.hover_at(p1);
    h.run_steps(3);
    let hover = h
        .state()
        .shell
        .print
        .brush
        .hover
        .expect("a circle under the pointer");
    assert!((hover.normal[2] - 1.0).abs() < 1e-6, "{:?}", hover.normal);
    assert!(
        (hover.point[0] - (lo[0] + 5.0)).abs() < 0.2,
        "{:?}",
        hover.point
    );
    // a drag across the top
    drag_px(&mut h, p1, p2);
    settle(&mut h, "the region", |a| {
        a.shell
            .print
            .colour
            .regions
            .as_ref()
            .is_some_and(|r| r["regions"][0]["volume_mm3"].is_number())
    });
    h.run_steps(5);
    let list = regions(&h);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["mode"], json!("brush"));
    assert_eq!(list[0]["slot"], json!(2));
    assert_eq!(list[0]["strokes"], json!(1));
    // capsule of radius 2 along 10 mm (the drag), 1 mm deep: (2 r L + pi r^2) within what the
    // sampling of the pointer path allows
    let v1 = list[0]["volume_mm3"].as_f64().unwrap();
    let want = 2.0 * 2.0 * 10.0 + std::f64::consts::PI * 4.0;
    assert!((v1 - want).abs() / want < 0.06, "{v1} {want}");
    // the line in the window and the plate drawn cut: the red patch is its own body
    h.get_by_label_contains("1 stroke(s), brush 2 mm, 1 mm skin, slot 2");
    settle(&mut h, "the parts", |a| a.shell.docs[0].bodies.len() == 2);
    let d = &h.state().shell.docs[0];
    assert!(d.bodies.iter().any(|b| b.colour == [0xD6, 0x28, 0x28]));
    // a second drag goes to the same region
    let q1 = on_screen(&h, [lo[0] + 5.0, lo[1] + 14.0, hi[2]]);
    let q2 = on_screen(&h, [lo[0] + 15.0, lo[1] + 14.0, hi[2]]);
    drag_px(&mut h, q1, q2);
    settle(&mut h, "the second stroke", |a| {
        a.shell.print.colour.regions.as_ref().is_some_and(|r| {
            r["regions"][0]["strokes"] == json!(2) && r["regions"][0]["volume_mm3"].is_number()
        })
    });
    h.run_steps(5);
    let list = regions(&h);
    assert_eq!(list.len(), 1, "{list:?}");
    let v2 = list[0]["volume_mm3"].as_f64().unwrap();
    assert!(v2 > 1.8 * v1 && v2 < 2.2 * v1, "{v2} {v1}");
    // Erase: a drag across the first stroke's middle takes paint away
    tick(&mut h, "Erase");
    // (over the second stroke: the first is under the Print window by now)
    let e1 = on_screen(&h, [lo[0] + 8.0, lo[1] + 14.0, hi[2]]);
    let e2 = on_screen(&h, [lo[0] + 12.0, lo[1] + 14.0, hi[2]]);
    drag_px(&mut h, e1, e2);
    settle(&mut h, "the erasing", |a| {
        a.shell.print.colour.regions.as_ref().is_some_and(|r| {
            r["regions"][0]["strokes"] == json!(3) && r["regions"][0]["volume_mm3"].is_number()
        })
    });
    h.run_steps(5);
    let v3 = regions(&h)[0]["volume_mm3"].as_f64().unwrap();
    assert!(v3 < v2 - 5.0, "{v3} {v2}");
    assert_eq!(regions(&h)[0]["erasing_strokes"], json!(1));
    // one drag is one step for Undo
    let done = call(&h, "session.undo", json!({}));
    assert_eq!(done["ok"], json!(true), "{done}");
    assert_eq!(regions(&h)[0]["strokes"], json!(2));
    // Esc turns Paint off
    tick(&mut h, "Erase");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.print.brush.paint);
    // Remove takes the region away
    reach(&mut h, Role::Button, "Remove region 1").click();
    settle(&mut h, "removed", |a| {
        a.shell.print.state.as_ref().unwrap()["regions"]
            .as_array()
            .unwrap()
            .is_empty()
    });
    assert!(regions(&h).is_empty());
}

#[test]
fn a_press_without_a_drag_is_a_round_dab_and_an_off_model_drag_paints_nothing() {
    let mut h = window();
    show_print(&mut h);
    choose_brush(&mut h);
    h.state_mut().shell.print.brush.radius = 3.0;
    h.state_mut().shell.print.colour.depth = 1.0;
    tick(&mut h, "Paint");
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    look_down(&mut h);
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    // beside the box: nothing under the pointer
    let rect = h.state().shell.viewport_rects[&0];
    let off = egui::pos2(rect.min.x + 60.0, rect.min.y + 60.0);
    drag_px(&mut h, off, off + egui::vec2(-30.0, 0.0));
    h.run_steps(5);
    assert!(regions(&h).is_empty());
    // a press and release in the middle of the top
    let p = on_screen(&h, [lo[0] + 10.0, lo[1] + 14.0, hi[2]]);
    h.hover_at(p);
    h.step();
    h.drag_at(p);
    h.step();
    h.drop_at(p);
    h.run_steps(3);
    settle(&mut h, "the dab", |a| {
        a.shell
            .print
            .colour
            .regions
            .as_ref()
            .is_some_and(|r| r["regions"][0]["volume_mm3"].is_number())
    });
    let v = regions(&h)[0]["volume_mm3"].as_f64().unwrap();
    let want = std::f64::consts::PI * 9.0;
    assert!((v - want).abs() / want < 0.02, "{v} {want}");
}
