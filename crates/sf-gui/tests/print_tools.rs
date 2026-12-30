#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The toolbar in the 3D view of the Print tab (F20 step 5), done with real pointer and key
//! events: it is there only on the Print tab, every tool opens from its button and from its key
//! (only when nobody types), shows a card with a green Return, Move and Rotate have gizmos a drag
//! works (the body moves by the distance dragged along the plate, turns by the angle dragged),
//! the changes can be undone, the selected body gets an outline, and every button and every field
//! of the cards has a short and a long tip that a real middle-button press opens.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printtools::{Grip, TOOLS, Tool, ring_angle, ring_basis, wrap};
use sf_gui::shell::Shell;
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::quiet;

static N: AtomicUsize = AtomicUsize::new(0);

fn window(w: f32, ht: f32, scale: f32) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-print-tools-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.show_print = true;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, ht))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    quiet(&mut h);
    h.state_mut().shell.ribbon_tab = 99;
    h.run_steps(5);
    // this test is about the view's own size: the right-hand panel the tab opens (printright.rs)
    // is put away, as a person with a small window would
    close_right_panel(&mut h);
    settle(&mut h, "the sidebar", |a| {
        a.shell.print.state.is_some() && a.shell.print.side.view.is_some()
    });
    quiet(&mut h);
    // frame the plate (the view-cube's Fit), as a person does
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(40);
    h
}

/// Close the Print tab's right-hand panel (the Properties panel it takes the place of).
fn close_right_panel(h: &mut Harness<'static, App>) {
    h.run_steps(3);
    h.state_mut().shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    h.run_steps(5);
}

fn standard() -> Harness<'static, App> {
    window(1400.0, 1000.0, 1.0)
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

fn tool(h: &Harness<'static, App>) -> Option<Tool> {
    h.state().shell.print.tools.tool
}

fn button(h: &Harness<'static, App>, name: &str) -> egui::Rect {
    h.get_by_label(&format!("Tool {name}")).rect()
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
        h.step();
    }
    h.run_steps(3);
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
}

fn press_key(h: &mut Harness<'static, App>, key: egui::Key) {
    h.key_press(key);
    h.run_steps(3);
}

fn view(h: &Harness<'static, App>) -> egui::Rect {
    h.state().shell.viewport_rects[&0]
}

/// A drag with the left button along `path` (screen points), stepping a frame between.
fn drag(h: &mut Harness<'static, App>, path: &[egui::Pos2]) {
    h.hover_at(path[0]);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: path[0],
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for p in &path[1..] {
        h.hover_at(*p);
        h.run_steps(2);
    }
    let last = *path.last().unwrap();
    h.event(egui::Event::PointerButton {
        pos: last,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    quiet(h);
    h.run_steps(5);
}

/// Where the pointer at `p` meets the plane z = `z`, by the camera (not by the code under test).
fn plane_hit(h: &Harness<'static, App>, p: egui::Pos2, z: f64) -> [f64; 3] {
    let rect = view(h);
    let (o, d) = h.state().shell.docs[0].camera.ray(
        f64::from(p.x - rect.min.x),
        f64::from(p.y - rect.min.y),
        f64::from(rect.width()),
        f64::from(rect.height()),
    );
    let t = (z - o[2]) / d[2];
    [o[0] + t * d[0], o[1] + t * d[1], z]
}

fn stand(h: &Harness<'static, App>) -> sf_gui::printtools::Stand {
    h.state()
        .shell
        .print_tool_stand()
        .expect("a body on the plate")
}

fn grip(h: &Harness<'static, App>, g: Grip) -> egui::Pos2 {
    h.state()
        .shell
        .print_tool_grip_point(0, view(h), g)
        .expect("the gizmo is drawn")
}

// ------------------------------------------------------------------ the bar

#[test]
fn the_toolbar_is_on_the_print_tab_only_with_nine_buttons_in_order_at_the_top_centre() {
    let mut h = standard();
    let v = view(&h);
    // the plate strip is at the top of the view, and the bar's buttons right under it (how far
    // down that is follows the strip's height, which follows the control height of the look)
    let strip = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::printplates::STRIP)))
        .expect("the plate strip is drawn");
    assert!(
        strip.top() - v.top() <= 8.0,
        "the plate strip is at the top: {strip:?} in {v:?}"
    );
    let mut last = f32::MIN;
    for t in &TOOLS {
        let r = button(&h, t.name);
        assert!(r.left() > last, "{} is after the one before", t.name);
        assert!(v.contains_rect(r), "{} is inside the view", t.name);
        let under = r.top() - strip.bottom();
        assert!(
            (0.0..=16.0).contains(&under),
            "{} is at the top, right under the plate strip: {r:?}, strip {strip:?}",
            t.name
        );
        last = r.left();
    }
    assert_eq!(TOOLS.len(), 9);
    let bar = h.state().shell.print.tools.bar.expect("drawn");
    assert!(
        (bar.center().x - v.center().x).abs() < 2.0,
        "the bar is in the middle of the view: {bar:?} in {v:?}"
    );
    // another ribbon tab: gone, and its keys do nothing
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(5);
    assert!(h.query_by_label("Tool Move").is_none());
    press_key(&mut h, egui::Key::M);
    assert_eq!(
        tool(&h),
        None,
        "the key of a tool does nothing outside the Print tab"
    );
    h.state_mut().shell.status = "quiet".into();
    press_key(&mut h, egui::Key::L);
    assert_eq!(
        h.state().shell.status,
        "quiet",
        "L did not open the supports"
    );
    assert!(!h.state().shell.print.support.open || h.state().shell.print.support.tool.is_none());
    // and back
    h.state_mut().shell.ribbon_tab = 99;
    h.run_steps(5);
    h.get_by_label("Tool Move");
}

#[test]
fn a_click_on_a_button_opens_the_tool_with_its_card_and_the_green_return_leaves() {
    let mut h = standard();
    for name in [
        "Move",
        "Rotate",
        "Scale to fit",
        "Support paint",
        "Colour paint",
        "Check",
    ] {
        let at = button(&h, name).center();
        click(&mut h, at);
        let t = TOOLS.iter().find(|t| t.name == name).unwrap().tool;
        assert_eq!(tool(&h), Some(t), "{name}");
        let card = h.state().shell.print.tools.card.expect("a card");
        let ret = h.get_by_label(&format!("Return from {name}")).rect();
        assert!(card.contains_rect(ret), "{name}: Return is on the card");
        // leave with the green button
        click(&mut h, ret.center());
        assert_eq!(tool(&h), None, "{name}: Return puts the tool away");
        assert!(h.state().shell.print.tools.card.is_none());
    }
    // the second click on the same button is a return too
    let at = button(&h, "Move").center();
    click(&mut h, at);
    assert_eq!(tool(&h), Some(Tool::Move));
    click(&mut h, at);
    assert_eq!(tool(&h), None);
}

#[test]
fn the_keys_open_the_tools_only_when_nobody_types() {
    let mut h = standard();
    for (key, t) in [
        (egui::Key::M, Tool::Move),
        (egui::Key::R, Tool::Rotate),
        (egui::Key::S, Tool::Scale),
        (egui::Key::L, Tool::Support),
        (egui::Key::N, Tool::Colour),
        (egui::Key::C, Tool::Cut),
    ] {
        press_key(&mut h, key);
        assert_eq!(tool(&h), Some(t), "{key:?}");
        press_key(&mut h, key);
        assert_eq!(tool(&h), None, "{key:?} again puts it away");
    }
    // F stays Fit: no tool
    press_key(&mut h, egui::Key::F);
    assert_eq!(tool(&h), None);
    // Esc puts the tool in hand away
    press_key(&mut h, egui::Key::M);
    assert_eq!(tool(&h), Some(Tool::Move));
    press_key(&mut h, egui::Key::Escape);
    assert_eq!(tool(&h), None);
    // a letter typed in a text field is no key of a tool: open the Move card, focus its X field
    press_key(&mut h, egui::Key::M);
    let field = h.get_by_label("Move x").rect().center();
    click(&mut h, field);
    assert!(
        h.ctx.egui_wants_keyboard_input(),
        "a click on the field starts editing it"
    );
    press_key(&mut h, egui::Key::R);
    assert_eq!(
        tool(&h),
        Some(Tool::Move),
        "R while a field has focus is no key of a tool"
    );
}

#[test]
fn tools_switch_what_they_use_and_put_it_away_again() {
    let mut h = standard();
    // colour paint: the brush is on while the tool is in hand
    press_key(&mut h, egui::Key::N);
    assert!(h.state().shell.print.brush.paint);
    assert_eq!(h.state().shell.print.colour.mode, "brush");
    h.get_by_label("Pen size");
    press_key(&mut h, egui::Key::Escape); // stops painting
    press_key(&mut h, egui::Key::Escape); // leaves the tool
    assert_eq!(tool(&h), None);
    assert!(!h.state().shell.print.brush.paint);
    // support paint: the Support tab is in use, a kind from the card is the one a click places
    press_key(&mut h, egui::Key::L);
    assert!(h.state().shell.print.support.open);
    let combo = h.get_by_label("Support to place").rect().center();
    click(&mut h, combo);
    let card = h.state().shell.print.tools.card.unwrap();
    let pillar = h
        .query_all_by_label("Pillar")
        .map(|n| n.rect())
        .find(|r| r.center().x > card.left() - 40.0)
        .expect("the entry in the open list")
        .center();
    click(&mut h, pillar);
    assert_eq!(
        h.state().shell.print.support.tool.as_deref(),
        Some("pillar")
    );
    let ret = h.get_by_label("Return from Support paint").rect().center();
    click(&mut h, ret);
    assert_eq!(h.state().shell.print.support.tool, None);
    // cut view with no cavity says why
    press_key(&mut h, egui::Key::C);
    h.get_by_label("No cavity is switched on, so there is nothing to cut open.");
    press_key(&mut h, egui::Key::C);
    // scale: the box fits the plate, the factor says so, Apply is grey
    press_key(&mut h, egui::Key::S);
    h.get_by_label("Fits the plate at 100 %.");
    assert!(h.get_by_label("Apply scale").accesskit_node().is_disabled());
    press_key(&mut h, egui::Key::S);
    // check: the card shows the headline once the answer is in
    let at = button(&h, "Check").center();
    click(&mut h, at);
    settle(&mut h, "the check", |a| a.shell.print.check.is_some());
    h.run_steps(3);
    assert!(h.query_by_label_contains("issue(s)").is_some());
}

// ------------------------------------------------------------------ the gizmos

#[test]
fn dragging_the_x_arrow_moves_the_body_along_x_by_the_distance_dragged_and_undo_puts_it_back() {
    let mut h = standard();
    press_key(&mut h, egui::Key::M);
    let before = stand(&h);
    let from = grip(&h, Grip::MoveX);
    let along = (from - grip(&h, Grip::MoveXY)).normalized();
    let to = from + along * 60.0 + egui::vec2(0.0, 12.0);
    drag(
        &mut h,
        &[from, from + along * 20.0, from + along * 40.0, to],
    );
    let dx = plane_hit(&h, to, 0.0)[0] - plane_hit(&h, from, 0.0)[0];
    let after = stand(&h);
    assert!(dx.abs() > 5.0, "a real distance: {dx}");
    assert!(
        (after.centre[0] - (before.centre[0] + dx)).abs() < 0.2,
        "x moved by {dx}: {:?} -> {:?}",
        before.centre,
        after.centre
    );
    assert!(
        (after.centre[1] - before.centre[1]).abs() < 0.01,
        "the X arrow does not move y: {:?} -> {:?}",
        before.centre,
        after.centre
    );
    // undo puts it back
    h.state().shell.live.as_ref().unwrap().undo_step();
    quiet(&mut h);
    h.run_steps(5);
    let back = stand(&h);
    assert!(
        (back.centre[0] - before.centre[0]).abs() < 0.01,
        "undone: {:?} against {:?}",
        back.centre,
        before.centre
    );
    // and redo does it again
    h.state().shell.live.as_ref().unwrap().redo_step();
    quiet(&mut h);
    h.run_steps(5);
    assert!((stand(&h).centre[0] - after.centre[0]).abs() < 0.01);
}

#[test]
fn dragging_the_square_moves_x_and_y_and_the_card_numbers_follow_and_place_works() {
    let mut h = standard();
    press_key(&mut h, egui::Key::M);
    let before = stand(&h);
    let from = grip(&h, Grip::MoveXY);
    let to = from + egui::vec2(-40.0, 30.0);
    drag(&mut h, &[from, from + egui::vec2(-20.0, 15.0), to]);
    let (a, b) = (plane_hit(&h, from, 0.0), plane_hit(&h, to, 0.0));
    let after = stand(&h);
    assert!((after.centre[0] - (before.centre[0] + b[0] - a[0])).abs() < 0.2);
    assert!((after.centre[1] - (before.centre[1] + b[1] - a[1])).abs() < 0.2);
    // the card shows the new numbers
    let tools = &h.state().shell.print.tools;
    assert!(
        (tools.place[0] - after.centre[0]).abs() < 0.01,
        "{:?}",
        tools.place
    );
    // type 100 in X and press Place: the same command
    h.state_mut().shell.print.tools.place = [100.0, 90.0];
    let place = h.get_by_label("Place from the card").rect().center();
    click(&mut h, place);
    quiet(&mut h);
    h.run_steps(4);
    let now = stand(&h);
    assert!(
        (now.centre[0] - 100.0).abs() < 0.01 && (now.centre[1] - 90.0).abs() < 0.01,
        "{now:?}"
    );
}

#[test]
fn dragging_a_ring_turns_the_body_by_the_angle_dragged_the_way_the_command_turns() {
    let mut h = standard();
    press_key(&mut h, egui::Key::R);
    let before = stand(&h);
    assert!((before.size[2] - 30.0).abs() < 0.01, "{before:?}");
    // a point on the ring about X, then 90 degrees further round it, in steps of 15
    let c = [before.centre[0], before.centre[1], 0.5 * before.size[2]];
    let start = grip(&h, Grip::Ring(0));
    let rect = view(&h);
    let cam = h.state().shell.docs[0].camera;
    // (the grip point is at 1/8 of the way round the ring: 45 degrees)
    let a0 = 45.0;
    let _ = &cam;
    let radius = 0.5 * before.size[0].max(before.size[1]).max(before.size[2]) + 10.0;
    let (u, v) = ring_basis(0);
    let mut path = vec![start];
    for k in 1..=6 {
        let a = (a0 + 15.0 * f64::from(k)).to_radians();
        let p = [0, 1, 2].map(|j| c[j] + radius * (a.cos() * u[j] + a.sin() * v[j]));
        let (x, y, _) = cam
            .project(p, f64::from(rect.width()), f64::from(rect.height()))
            .unwrap();
        path.push(egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32));
    }
    drag(&mut h, &path);
    let after = stand(&h);
    // 90 degrees about X: the 20 mm side stands up (either way of turning gives that)
    assert!((after.size[2] - 20.0).abs() < 0.2, "{after:?}");
    assert!((after.size[1] - 30.0).abs() < 0.2, "{after:?}");
    // the way it turned is the way the command turns: same rotation as rotate [90, 0, 0]
    let got = call(&h, "print.get", json!({}))["result"]["bodies"][0]["rotation"].clone();
    call(
        &h,
        "print.orient",
        json!({"body": after.name, "reset": true}),
    );
    call(
        &h,
        "print.orient",
        json!({"body": after.name, "rotate": [90, 0, 0]}),
    );
    let want = call(&h, "print.get", json!({}))["result"]["bodies"][0]["rotation"].clone();
    for r in 0..3 {
        for k in 0..3 {
            let (a, b) = (got[r][k].as_f64().unwrap(), want[r][k].as_f64().unwrap());
            assert!((a - b).abs() < 0.02, "rotation {got} against {want}");
        }
    }
}

#[test]
fn a_press_on_the_model_away_from_the_gizmo_leaves_the_view_to_the_camera() {
    let mut h = standard();
    press_key(&mut h, egui::Key::M);
    let before = stand(&h);
    let cam = h.state().shell.docs[0].camera;
    let v = view(&h);
    let from = v.min + egui::vec2(60.0, v.height() - 120.0);
    drag(
        &mut h,
        &[
            from,
            from + egui::vec2(30.0, 0.0),
            from + egui::vec2(60.0, 5.0),
        ],
    );
    assert_eq!(stand(&h).centre, before.centre, "the body did not move");
    assert_ne!(
        h.state().shell.docs[0].camera.towards,
        cam.towards,
        "the camera turned"
    );
}

#[test]
fn pure_angles_are_right_handed_and_wrap() {
    let c = [0.0; 3];
    assert!((ring_angle(0, c, [0.0, 1.0, 0.0]) - 0.0).abs() < 1e-9);
    assert!((ring_angle(0, c, [0.0, 0.0, 1.0]) - 90.0).abs() < 1e-9);
    assert!(
        (ring_angle(1, c, [1.0, 0.0, 0.0]) - 90.0).abs() < 1e-9,
        "Y: Z to X"
    );
    assert!(
        (ring_angle(2, c, [0.0, 1.0, 0.0]) - 90.0).abs() < 1e-9,
        "Z: X to Y"
    );
    assert!((wrap(190.0) + 170.0).abs() < 1e-9);
    assert!((wrap(-190.0) - 170.0).abs() < 1e-9);
    assert!((wrap(180.0) - 180.0).abs() < 1e-9);
}

// ------------------------------------------------------------------ cards, outline, tips

#[test]
fn the_rotate_card_turns_by_the_typed_degrees_and_resets() {
    let mut h = standard();
    press_key(&mut h, egui::Key::R);
    h.state_mut().shell.print.tools.rot = [90.0, 0.0, 0.0];
    h.run_steps(2);
    let turn = h.get_by_label("Turn from the card").rect().center();
    click(&mut h, turn);
    quiet(&mut h);
    h.run_steps(4);
    assert!((stand(&h).size[2] - 20.0).abs() < 0.2);
    assert_eq!(
        h.state().shell.print.tools.rot,
        [0.0; 3],
        "the fields go back to zero"
    );
    let reset = h.get_by_label("Reset turn from the card").rect().center();
    click(&mut h, reset);
    quiet(&mut h);
    h.run_steps(4);
    assert!((stand(&h).size[2] - 30.0).abs() < 0.2);
}

#[test]
fn the_scale_card_applies_the_typed_factor_fits_the_plate_and_undo_puts_it_back() {
    let mut h = standard();
    press_key(&mut h, egui::Key::S);
    // nothing typed yet: the field has the present scale and there is nothing to apply
    assert!((h.state().shell.print.tools.scale - 1.0).abs() < 1e-12);
    assert!(h.get_by_label("Apply scale").accesskit_node().is_disabled());
    h.state_mut().shell.print.tools.scale = 2.0;
    h.run_steps(2);
    assert!(!h.get_by_label("Apply scale").accesskit_node().is_disabled());
    let apply = h.get_by_label("Apply scale").rect().center();
    click(&mut h, apply);
    quiet(&mut h);
    h.run_steps(4);
    // 10 x 20 x 30 at 2 is 20 x 40 x 60, and the card follows
    let s = stand(&h);
    assert!(
        (s.size[0] - 20.0).abs() < 1e-6 && (s.size[1] - 40.0).abs() < 1e-6,
        "{s:?}"
    );
    assert!((s.size[2] - 60.0).abs() < 1e-6 && (s.scale - 2.0).abs() < 1e-12);
    assert!(h.get_by_label("Apply scale").accesskit_node().is_disabled());
    // Fit fills in the largest factor that keeps the body inside the 256 mm plate: 256 / 30 of
    // the size as modelled, to three decimals rounded down; nothing is sent before Apply
    let fit = h.get_by_label("Fit to the plate").rect().center();
    click(&mut h, fit);
    h.run_steps(3);
    let want = (256.0_f64 / 30.0 * 1000.0).floor() / 1000.0;
    assert!((h.state().shell.print.tools.scale - want).abs() < 1e-9);
    assert!((stand(&h).size[2] - 60.0).abs() < 1e-6, "not sent yet");
    let apply = h.get_by_label("Apply scale").rect().center();
    click(&mut h, apply);
    quiet(&mut h);
    h.run_steps(4);
    let h30 = stand(&h).size[2];
    assert!(
        h30 <= 256.0 && (h30 - 30.0 * want).abs() < 1e-6,
        "height {h30}"
    );
    // undo goes back to the scale before (2), and the card field follows
    h.state().shell.live.as_ref().unwrap().undo_step();
    quiet(&mut h);
    h.run_steps(5);
    assert!((stand(&h).size[2] - 60.0).abs() < 1e-6);
    assert!((h.state().shell.print.tools.scale - 2.0).abs() < 1e-12);
}

#[test]
fn the_selected_body_gets_an_outline_with_corner_brackets() {
    let mut h = standard();
    let name = stand(&h).name;
    h.state_mut().shell.print_side_select(Some(name));
    h.run_steps(3);
    let v = view(&h);
    let shape_count = |h: &Harness<'static, App>| {
        h.output()
            .shapes
            .iter()
            .filter(|s| {
                matches!(&s.shape, egui::epaint::Shape::LineSegment { stroke, .. }
                    if stroke.width == 2.0)
            })
            .count()
    };
    let _ = v;
    assert!(
        shape_count(&h) >= 8,
        "eight bracket lines: {}",
        shape_count(&h)
    );
    h.state_mut().shell.print.side.selected = None;
}

#[test]
fn every_toolbar_button_and_every_card_control_has_a_short_and_a_long_tip_that_the_wheel_opens() {
    let mut h = standard();
    let mut missing: Vec<String> = Vec::new();
    // the toolbar
    for t in &TOOLS {
        let at = button(&h, t.name).center();
        check_tip(&mut h, at, t.tip, &mut missing);
    }
    // the cards: (tool, label of the control, tip key)
    let cards: [(Tool, &[(&str, &str)]); 7] = [
        (
            Tool::Move,
            &[
                ("Move x", "print:Tool place x"),
                ("Move y", "print:Tool place y"),
                ("Place from the card", "print:Tool place apply"),
            ],
        ),
        (
            Tool::Rotate,
            &[
                ("Turn about X", "print:Tool turn field"),
                ("Turn from the card", "print:Tool turn apply"),
                ("Reset turn from the card", "print:Tool turn reset"),
            ],
        ),
        (
            Tool::LayFlat,
            &[("Show as modelled", "print:Tool lay flat pick")],
        ),
        (
            Tool::Scale,
            &[
                ("Scale factor", "print:Tool scale field"),
                ("Fit to the plate", "print:Tool scale fit"),
                ("Apply scale", "print:Tool scale apply"),
            ],
        ),
        (
            Tool::Support,
            &[("Support to place", "print:Tool support kind")],
        ),
        (
            Tool::Colour,
            &[
                ("Pen size", "print:Tool pen size"),
                ("Paint from the card", "print:Tool paint"),
                ("Erase from the card", "print:Tool erase"),
            ],
        ),
        (Tool::Check, &[("Check again", "print:Tool check again")]),
    ];
    for (t, controls) in cards {
        h.state_mut().shell.print_tool_set(Some(t));
        h.run_steps(4);
        for (label, key) in controls {
            let at = h.get_by_label(label).rect().center();
            check_tip(&mut h, at, key, &mut missing);
        }
        let name = t.info().name;
        let at = h
            .get_by_label(&format!("Return from {name}"))
            .rect()
            .center();
        check_tip(&mut h, at, "print:Tool return", &mut missing);
        h.state_mut().shell.print_tool_set(None);
        h.run_steps(3);
    }
    assert!(
        missing.is_empty(),
        "no long tip on a real middle press:\n{}",
        missing.join("\n")
    );
}

fn check_tip(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str, missing: &mut Vec<String>) {
    let (short, long) = tip(key).unwrap_or_else(|| panic!("{key} has no tip"));
    assert!(long.len() <= 330 && long.len() > short.len(), "{key}");
    h.hover_at(at + egui::vec2(1.0, 0.0));
    h.run_steps(3);
    h.hover_at(at);
    h.run_steps(3);
    if h.query_by_label(short).is_none() {
        missing.push(format!("{key}: no short tip on hover"));
    }
    middle(h, at);
    if h.query_by_label(long).is_none() {
        missing.push(format!("{key}: no long tip after a middle press"));
    }
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run_steps(3);
}

#[test]
fn the_bar_stays_inside_the_view_at_other_sizes_and_is_left_out_where_the_view_is_too_narrow() {
    // (in a narrow view the buttons are in two rows)
    for (w, ht, scale) in [
        (1000.0, 800.0, 1.25),
        (1200.0, 900.0, 1.5),
        (1400.0, 1000.0, 1.0),
    ] {
        let h = window(w, ht, scale);
        let v = view(&h);
        for t in &TOOLS {
            let r = button(&h, t.name);
            assert!(
                v.contains_rect(r),
                "{} at {w}x{ht} x{scale}: {r:?} not in {v:?}",
                t.name
            );
        }
    }
    // a view too narrow even for two rows: nothing over it
    let h = window(720.0, 720.0, 2.0);
    assert!(h.query_by_label("Tool Move").is_none(), "no room: no bar");
    assert!(h.state().shell.print.tools.bar.is_none());
}
