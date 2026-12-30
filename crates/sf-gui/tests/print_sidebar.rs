#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sidebar of the Print tab (F20 step 3) done with real pointer events: it is shown only on
//! the Print tab (and the Model panel makes room for it), its sections open and close and are
//! remembered, every control is within reach at four window sizes and four interface sizes and
//! no text sticks out of it, the buttons of the tab bring the matching section into view, a
//! click on an object row selects the body in the 3D view, a support selected in the 3D view is
//! the selected row (and the other way round), Remove on a support row removes it, the info card
//! gives the formula numbers of a 10 x 20 x 30 box, a pointer that goes over the sidebar paints
//! nothing, and there is no floating Print window any more.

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
use sf_gui::printsupport::{OVERHANG_BODY, SUPPORT_BODY, support_line};
use sf_gui::settings::{PRINT_SECTIONS, PRINT_TABS};
use sf_gui::shell::{Shell, Tab};
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::{quiet, reach, tab};

static N: AtomicUsize = AtomicUsize::new(0);

/// A part with a box 10 x 20 x 30 in a window `w` x `h` pixels at `scale`, with the Print tab in
/// front. `rows`: a brim round the box and a height band, so the Objects tree has a row of each.
fn window(w: f32, ht: f32, scale: f32, rows: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-print-side-{}-{n}", std::process::id()));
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
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    if rows {
        let r = call(
            &h,
            "print.support_add",
            json!({"type": "brim", "body": "Solid1"}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
        let r = call(
            &h,
            "print.region_add",
            json!({"mode": "height", "from": 12, "to": 30, "slot": 2, "body": "Solid1"}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    // the answers to the commands above change what the sidebar shows
    quiet(&mut h);
    // the last tab of the ribbon is the Print tab
    h.state_mut().shell.ribbon_tab = 99;
    h.run_steps(5);
    settle(&mut h, "the sidebar", |a| {
        a.shell.print.state.is_some() && a.shell.print.side.view.is_some()
    });
    quiet(&mut h);
    h
}

fn standard() -> Harness<'static, App> {
    window(1400.0, 1000.0, 1.0, true)
}

/// Show the part as modelled (not on the plate, no bed): faces can be clicked where the model
/// is, as in the other mouse tests of the Print tab.
fn as_modelled(h: &mut Harness<'static, App>) {
    h.state_mut().shell.print.bed.hidden = true;
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(5);
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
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

fn view(h: &Harness<'static, App>) -> egui::Rect {
    h.state()
        .shell
        .print
        .side
        .view
        .expect("the sidebar is drawn")
}

fn side(h: &Harness<'static, App>) -> egui::Rect {
    h.state()
        .shell
        .print
        .side
        .rect
        .expect("the sidebar is drawn")
}

fn has(h: &Harness<'static, App>, role: Role, label: &str) -> bool {
    h.query_by_role_and_label(role, label).is_some()
}

fn sidebar_drawn(h: &Harness<'static, App>) -> bool {
    has(h, Role::Button, "Export 3MF from the sidebar")
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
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

// ------------------------------------------------------------------ shown only on the Print tab

#[test]
fn the_sidebar_is_shown_only_on_the_print_tab_and_the_model_panel_makes_room_for_it() {
    let mut h = standard();
    assert!(sidebar_drawn(&h));
    assert!(has(&h, Role::Button, "Check"));
    let side_w = side(&h).width();
    assert!(
        (side_w - 340.0).abs() < 20.0,
        "about 340 points to begin with: {side_w}"
    );
    // the Model panel is out of the dock while the sidebar is in
    assert!(h.state().dock.find_tab(&Tab::Model).is_none());
    // the sections are there, in this order
    let mut tops = Vec::new();
    for name in PRINT_SECTIONS {
        let r = h.get_by_label(name).rect();
        tops.push((name, r.top()));
    }
    let mut sorted = tops.clone();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(tops, sorted, "Printer, Filaments, Objects, Settings");
    // another ribbon tab: the sidebar goes, the Model panel comes back
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(5);
    assert!(!sidebar_drawn(&h));
    assert!(h.state().dock.find_tab(&Tab::Model).is_some());
    assert!(h.query_by_label("Objects").is_none());
    // and back
    h.state_mut().shell.ribbon_tab = 99;
    h.run_steps(5);
    assert!(sidebar_drawn(&h));
    assert!(h.state().dock.find_tab(&Tab::Model).is_none());
    // the sidebar can be dragged wider: its edge is a resize handle
    let edge = side(&h).right();
    let y = side(&h).center().y;
    let from = egui::pos2(edge + 3.0, y);
    h.hover_at(from);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for k in 1..=6 {
        h.hover_at(from + egui::vec2(10.0 * k as f32, 0.0));
        h.run_steps(2);
    }
    h.event(egui::Event::PointerButton {
        pos: from + egui::vec2(60.0, 0.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(4);
    assert!(
        side(&h).width() > side_w + 30.0,
        "dragged wider: {} against {side_w}",
        side(&h).width()
    );
}

#[test]
fn no_floating_print_window_is_left() {
    let mut h = standard();
    // every button of the old windows is on the tab and in the sidebar; none of the windows
    for title in ["Print (preview)", "Supports (preview)", "Print Check"] {
        // ("Print Check" is the button of the ribbon, not a window: a window would add a title)
        let windows = h
            .query_all_by_label(title)
            .filter(|n| n.accesskit_node().role() == Role::Window)
            .count();
        assert_eq!(windows, 0, "{title}");
    }
    for label in ["Close print window", "Close supports window"] {
        assert!(!has(&h, Role::Button, label), "{label}");
    }
    for b in ["Print Setup", "Supports", "Filament", "Print Check"] {
        reach(&mut h, Role::Button, b).click();
        h.run_steps(4);
        for title in ["Print (preview)", "Supports (preview)"] {
            assert!(h.query_by_label(title).is_none(), "{title} after {b}");
        }
    }
    // no egui window in the layers at all (the info card and the menus are areas)
    let ids = h.ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .map(|l| format!("{:?}", l.id))
            .collect::<Vec<_>>()
    });
    for id in &ids {
        assert!(
            !id.contains("print_window") && !id.contains("print_support_window"),
            "{id}"
        );
    }
}

// ------------------------------------------------------------------ sections and what is remembered

#[test]
fn each_section_opens_and_closes_with_the_mouse_and_is_remembered_in_the_settings_file() {
    let mut h = standard();
    // at first: Printer, Filaments, Objects and Settings open (Layers moved to the right-hand
    // panel, printright.rs; Plates is the strip over the 3D view)
    for (name, open) in [
        ("Printer", true),
        ("Filaments", true),
        ("Objects", true),
        ("Settings", true),
    ] {
        assert_eq!(
            h.state().shell.settings_sections.print_is_open(name),
            open,
            "{name}"
        );
    }
    // a control of each section is there while it is open and gone while it is shut
    let probes = [
        ("Printer", Role::ComboBox, "File written as"),
        ("Filaments", Role::ComboBox, "Colour of slot 1"),
        ("Objects", Role::ComboBox, "Slot of Solid1"),
        ("Settings", Role::Button, "Placement settings tab"),
    ];
    for (name, role, label) in probes {
        assert!(has(&h, role, label), "{name} open: {label}");
        reach_header(&mut h, name).click();
        h.run_steps(4);
        assert!(
            !h.state().shell.settings_sections.print_is_open(name),
            "{name} shut"
        );
        assert!(!has(&h, role, label), "{name} shut: {label} is gone");
        reach_header(&mut h, name).click();
        h.run_steps(4);
        assert!(h.state().shell.settings_sections.print_is_open(name));
        assert!(has(&h, role, label), "{name} open again: {label}");
    }
    // shut one, pick the Colour tab: both are in the file, and a new window reads them back
    reach_header(&mut h, "Filaments").click();
    h.run_steps(4);
    tab(&mut h, "Colour");
    let s = h.state().shell.settings();
    let path = std::env::temp_dir().join(format!("sf-print-side-gui-{}.json", std::process::id()));
    assert!(s.save(&path));
    let text = std::fs::read_to_string(&path).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["print_sidebar"]["sections"]["Filaments"], json!(false));
    assert_eq!(v["print_sidebar"]["sections"]["Objects"], json!(true));
    assert!(v["print_sidebar"]["sections"].get("Plates").is_none());
    assert_eq!(v["print_sidebar"]["tab"], json!("Colour"));
    let loaded = sf_gui::settings::Settings::load(&path);
    assert_eq!(loaded, s);
    let mut h2 = standard();
    h2.state_mut().shell.apply_settings(&loaded);
    h2.run_steps(5);
    assert!(
        !h2.state()
            .shell
            .settings_sections
            .print_is_open("Filaments")
    );
    assert_eq!(h2.state().shell.settings_sections.print_tab(), "Colour");
    assert!(!has(&h2, Role::ComboBox, "Colour of slot 1"));
    assert!(has(&h2, Role::ComboBox, "Region mode"));
    // damage: unknown names and wrong kinds are left out, the rest stays
    std::fs::write(
        &path,
        r#"{"print_sidebar": {"sections": {"Objects": false, "Nothing": true, "Layers": 3}, "tab": "Nowhere"}}"#,
    )
    .unwrap();
    let l = sf_gui::settings::Settings::load(&path);
    assert!(!l.sections.print_is_open("Objects"));
    // (a name that is no section any more: false, and nothing is made of it)
    assert!(!l.sections.print_is_open("Layers"));
    assert!(l.sections.print_is_open("Printer"));
    assert_eq!(l.sections.print_tab(), "Placement");
    let _ = std::fs::remove_file(&path);
}

fn reach_header<'a>(h: &'a mut Harness<'static, App>, name: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_label(name).scroll_to_me();
    h.run_steps(3);
    h.get_by_label(name)
}

// ------------------------------------------------------------------ the buttons of the tab

#[test]
fn the_buttons_of_the_tab_bring_the_matching_section_into_view() {
    let mut h = standard();
    // Print Setup -> Printer; Filament -> Filaments (each shut first and scrolled away)
    for (button, section) in [("Print Setup", "Printer"), ("Filament", "Filaments")] {
        h.state_mut()
            .shell
            .settings_sections
            .print_set_open(section, false);
        h.run_steps(3);
        assert!(h.query_by_label("Reading").is_none());
        h.get_by_role_and_label(Role::Button, button).click();
        h.run_steps(8);
        assert!(
            h.state().shell.settings_sections.print_is_open(section),
            "{button} opens {section}"
        );
        let r = h.get_by_label(section).rect();
        assert!(
            view(&h).expand(1.0).contains_rect(r),
            "{button}: {section} header {r:?} is in view {:?}",
            view(&h)
        );
    }
    // Supports -> the Support tab; Print Check -> the Check tab (it also runs the check)
    for (button, tab_name) in [("Supports", "Support"), ("Print Check", "Check")] {
        h.state_mut()
            .shell
            .settings_sections
            .print_set_open("Settings", false);
        h.state_mut()
            .shell
            .settings_sections
            .print_set_tab("Placement");
        h.run_steps(3);
        h.get_by_role_and_label(Role::Button, button).click();
        h.run_steps(8);
        assert!(h.state().shell.settings_sections.print_is_open("Settings"));
        assert_eq!(h.state().shell.settings_sections.print_tab(), tab_name);
        let r = h.get_by_label("Settings").rect();
        assert!(view(&h).expand(1.0).contains_rect(r), "{button}: {r:?}");
    }
    settle(&mut h, "the check", |a| a.shell.print.check.is_some());
    h.run_steps(3);
    h.get_by_label("Ready: nothing to warn about");
    // Lay Flat (it needs a face): the Placement tab; select the top face first
    as_modelled(&mut h);
    // (the front face: the toolbar of the 3D view lies over the top of a model that fills the view)
    let p = on_screen(&h, [5.0, 0.0, 15.0]);
    press(&mut h, p);
    settle(&mut h, "the face", |a| a.shell.docs[0].face_selected());
    h.state_mut()
        .shell
        .settings_sections
        .print_set_open("Settings", false);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Lay Flat").click();
    h.run_steps(8);
    assert_eq!(h.state().shell.settings_sections.print_tab(), "Placement");
    assert!(h.state().shell.settings_sections.print_is_open("Settings"));
    // Export 3MF -> the file dialog
    h.get_by_role_and_label(Role::Button, "Export 3MF").click();
    h.run_steps(8);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportPrint)
    );
}

// ------------------------------------------------------------------ the tree

#[test]
fn a_click_on_an_object_row_selects_the_body_in_the_3d_view_and_a_second_click_lets_go() {
    let mut h = standard();
    assert!(h.state().shell.docs[0].selected.is_none());
    reach(&mut h, Role::Button, "Solid1").click();
    h.run_steps(4);
    {
        let d = &h.state().shell.docs[0];
        let (id, _) = d.selected.expect("the body is selected");
        assert_eq!(d.body(id).unwrap().name, "Solid1");
    }
    // the row shows it
    let row = h.get_by_role_and_label(Role::Button, "Solid1");
    assert_eq!(
        row.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    reach(&mut h, Role::Button, "Solid1").click();
    h.run_steps(4);
    assert!(h.state().shell.docs[0].selected.is_none());
    // selected in the 3D view (Esc clears, a click selects): the row follows
    reach(&mut h, Role::Button, "Solid1").click();
    h.run_steps(4);
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(
        h.state().shell.docs[0].selected.is_none(),
        "selected {:?}, support {:?}, tool {:?}, status {}",
        h.state().shell.docs[0].selected,
        h.state().shell.print.support.selected,
        h.state().shell.print.support.tool,
        h.state().shell.status
    );
    let row = h.get_by_role_and_label(Role::Button, "Solid1");
    assert_eq!(
        row.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    // the other rows of the body are under it: slot, role, the brim, the height band
    assert!(has(&h, Role::ComboBox, "Role of Solid1"));
    let line = support_line(&call(&h, "print.support_list", json!({}))["result"]["supports"][0]);
    assert!(has(&h, Role::Button, &line), "{line}");
    assert!(has(&h, Role::Button, "Remove region 1"));
}

#[test]
fn the_remove_button_of_a_support_row_removes_it_and_a_support_clicked_in_the_view_is_the_row_selected()
 {
    let mut h = standard();
    let before = call(&h, "print.support_list", json!({}))["result"]["supports"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(before, 1);
    // a click on the row selects the support, and again lets go
    let list = call(&h, "print.support_list", json!({}))["result"]["supports"].clone();
    let line = support_line(&list[0]);
    let id = list[0]["id"].as_u64().unwrap() as u32;
    reach(&mut h, Role::Button, &line).click();
    h.run_steps(3);
    assert_eq!(h.state().shell.print.support.selected, Some(id));
    assert_eq!(
        h.get_by_role_and_label(Role::Button, &line)
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    // Esc lets go; then a click on the brim in the 3D view selects it, and the row shows it
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().shell.print.support.selected, None);
    as_modelled(&mut h);
    settle(&mut h, "the brim drawn as modelled", |a| {
        a.shell.docs[0]
            .bodies
            .iter()
            .any(|b| b.id == SUPPORT_BODY + id)
    });
    let at = find_support_pixel(&h, id);
    press(&mut h, at);
    assert_eq!(h.state().shell.print.support.selected, Some(id));
    assert_eq!(
        h.get_by_role_and_label(Role::Button, &line)
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True),
        "the row of the support clicked in the 3D view is the selected one"
    );
    // Remove
    reach(&mut h, Role::Button, &format!("Remove support {id}")).click();
    settle(&mut h, "the support gone", |a| {
        a.shell
            .print
            .support
            .list
            .as_ref()
            .is_some_and(|l| l["count"].as_u64() == Some(0))
    });
    h.run_steps(4);
    assert!(!has(&h, Role::Button, &line));
    assert!(!has(&h, Role::Button, &format!("Remove support {id}")));
    let after = call(&h, "print.support_list", json!({}))["result"]["supports"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(after, 0);
    // and the region row's Remove: the same
    reach(&mut h, Role::Button, "Remove region 1").click();
    settle(&mut h, "the region gone", |a| {
        a.shell
            .print
            .state
            .as_ref()
            .is_some_and(|s| s["regions"].as_array().is_some_and(Vec::is_empty))
    });
}

/// A place on the screen where support `id` is the first thing under the pointer.
fn find_support_pixel(h: &Harness<'static, App>, id: u32) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let d = &h.state().shell.docs[0];
    let mut found = Vec::new();
    let mut y = rect.min.y + 2.0;
    while y < rect.max.y {
        let mut x = rect.min.x + 2.0;
        while x < rect.max.x {
            let (o, dir) = d.camera.ray(
                f64::from(x - rect.min.x),
                f64::from(y - rect.min.y),
                f64::from(rect.width()),
                f64::from(rect.height()),
            );
            let hit =
                sf_viewport::ray_hit(d.bodies.iter().filter(|b| b.id < OVERHANG_BODY), o, dir);
            if hit.is_some_and(|hit| hit.body == SUPPORT_BODY + id) {
                found.push(egui::pos2(x, y));
            }
            x += 2.0;
        }
        y += 2.0;
    }
    assert!(!found.is_empty(), "support {id} is not seen in {rect:?}");
    found[found.len() / 2]
}

// ------------------------------------------------------------------ the info card

#[test]
fn the_info_card_gives_the_name_size_volume_and_triangles_of_the_selected_body() {
    let mut h = window(1400.0, 1000.0, 1.0, false);
    // nothing selected: no card
    assert!(h.query_by_label("Volume 6000 mm3").is_none());
    reach(&mut h, Role::Button, "Solid1").click();
    h.run_steps(5);
    // 10 x 20 x 30: the volume is 6000 mm3 (worked out here from the sides), and the box has 12
    // triangles
    h.get_by_label("Size 10 x 20 x 30 mm");
    h.get_by_label(&format!("Volume {} mm3", 10 * 20 * 30));
    h.get_by_label("Triangles 12");
    // the card is at the lower right of the 3D view
    let card = h.get_by_label("Volume 6000 mm3").rect();
    let v = h.state().shell.viewport_rects[&0];
    assert!(v.contains_rect(card), "{card:?} in {v:?}");
    assert!(
        card.right() > v.right() - 120.0 && card.bottom() > v.bottom() - 120.0,
        "{card:?} in {v:?}"
    );
    // the same numbers as the formula and as the placement the session worked out
    let info = sf_gui::printsidebar::body_info(&h.state().shell.docs[0].bodies[0]);
    assert!((info.volume - 6000.0).abs() < 1e-6, "{}", info.volume);
    assert_eq!(info.triangles, 12);
    let st = call(&h, "print.get", json!({}))["result"]["bodies"][0].clone();
    let f = &st["footprint"];
    let (w, d) = (
        f["max"][0].as_f64().unwrap() - f["min"][0].as_f64().unwrap(),
        f["max"][1].as_f64().unwrap() - f["min"][1].as_f64().unwrap(),
    );
    assert!(
        (w - info.size[0]).abs() < 1e-3
            && (d - info.size[1]).abs() < 1e-3
            && (st["height"].as_f64().unwrap() - info.size[2]).abs() < 1e-3,
        "{st} against {info:?}"
    );
    // turned a quarter about Z: the size follows what stands on the plate
    call(
        &h,
        "print.orient",
        json!({"body": "Solid1", "rotate": [0, 0, 90]}),
    );
    settle(&mut h, "the turn", |a| {
        a.shell.docs[0]
            .body(a.shell.docs[0].selected.map_or(0, |s| s.0))
            .is_some_and(|b| (sf_gui::printsidebar::body_info(b).size[0] - 20.0).abs() < 1e-6)
    });
    h.run_steps(4);
    h.get_by_label("Size 20 x 10 x 30 mm");
    h.get_by_label("Volume 6000 mm3");
    // Esc lets go of it: the card goes
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label("Volume 6000 mm3").is_none());
    // a body drawn in parts (a colour region cuts it): one body, the same numbers
    let mut h = window(1400.0, 1000.0, 1.0, true);
    reach(&mut h, Role::Button, "Solid1").click();
    h.run_steps(5);
    h.get_by_label("Size 10 x 20 x 30 mm");
    h.get_by_label("Volume 6000 mm3");
}

// ------------------------------------------------------------------ the pointer over the sidebar

#[test]
fn a_pointer_that_goes_over_the_sidebar_paints_nothing() {
    let mut h = standard();
    as_modelled(&mut h);
    tab(&mut h, "Colour");
    {
        let s = &mut h.state_mut().shell;
        s.print.colour.mode = "brush".into();
        s.print.brush.paint = true;
    }
    h.run_steps(3);
    assert!(h.state().shell.print_brush_wanted());
    // press on the sidebar (on its "Plate 1" label) and drag over the model
    let from = h.get_by_label("Plate 1").rect().center();
    let to = on_screen(&h, [5.0, 10.0, 30.0]);
    h.hover_at(from);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.run_steps(2);
        assert!(h.state().shell.print.brush.stroking.is_none());
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(5);
    std::thread::sleep(Duration::from_millis(300));
    h.run_steps(3);
    let regions = call(&h, "print.region_list", json!({}))["result"]["regions"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(regions, 1, "only the height band: the drag painted nothing");
}

// ------------------------------------------------------------------ every control within reach

const ROLES: [Role; 5] = [
    Role::Button,
    Role::CheckBox,
    Role::ComboBox,
    Role::SpinButton,
    Role::RadioButton,
];

/// (role, label, rect) of every control and every label in the column of the sidebar below the
/// ribbon.
fn controls(h: &Harness<'static, App>) -> Vec<(Role, String, egui::Rect)> {
    let s = side(h);
    let mut out = Vec::new();
    for role in ROLES {
        for n in h.query_all_by_role(role) {
            let r = n.rect();
            let label = n.accesskit_node().label().unwrap_or_default();
            // ("Show plate N" belongs to the plate strip over the 3D view, not to the sidebar)
            // ("What is this?" is the help button of the status bar, not a control of the sidebar)
            if label.starts_with("Show plate")
                || label.starts_with("Add plate")
                || label == "What is this?"
                || h.ctx.layer_id_at(r.center()).is_some_and(|l| {
                    let id = format!("{:?}", l.id);
                    // (the toolbar and its card are over the 3D view too, printtools.rs)
                    id.contains("print_plates")
                        || id.contains("print_toolbar")
                        || id.contains("print_tool_card")
                })
            {
                continue;
            }
            if r.center().x >= s.left()
                && r.center().x <= s.right()
                && r.top() >= view(h).top() - 1.0
            {
                out.push((role, label, r));
            }
        }
    }
    out
}

/// Scroll every control of the sidebar into view in turn: it is inside the sidebar (the scrolled
/// part, or the bottom bar), inside the window, and nothing sticks out at the side.
fn assert_all_within_reach(h: &mut Harness<'static, App>, what: &str) {
    // (when the window is wide enough for the sidebar's own width, nothing may stick out of
    // it; in a narrower window the rows that cannot wrap are reached by scrolling sideways)
    let wide = h.ctx.content_rect().width() >= 570.0;
    let screen = h.ctx.content_rect();
    // from the top (the Printer header is brought to the top of the scrolled part)
    h.state_mut().shell.print.side.focus = Some("Printer");
    h.run_steps(4);
    let list = controls(h);
    assert!(list.len() >= 8, "{what}: {} controls", list.len());
    for (role, label, _) in &list {
        let nodes: Vec<_> = h
            .query_all_by_role_and_label(*role, label)
            .map(|n| n.rect())
            .collect();
        assert!(!nodes.is_empty(), "{what}: {label} vanished");
        for i in 0..nodes.len() {
            let mut r = egui::Rect::NOTHING;
            let mut ok = false;
            for _ in 0..4 {
                h.query_all_by_role_and_label(*role, label)
                    .nth(i)
                    .unwrap()
                    .scroll_to_me();
                h.run_steps(2);
                r = h
                    .query_all_by_role_and_label(*role, label)
                    .nth(i)
                    .unwrap()
                    .rect();
                let v = view(h);
                let bar = side(h);
                // (a control wider than the scrolled part, in a very narrow window, is reached
                // when its middle, where a click lands, is inside it)
                ok = v.expand(1.0).contains_rect(r)
                    || (r.width() > v.width() && v.contains(r.center()))
                    || (r.top() >= v.bottom() - 1.0 && bar.expand(1.0).contains_rect(r));
                if ok {
                    break;
                }
            }
            let v = view(h);
            let bar = side(h);
            let (in_view, in_bar) = (ok, ok);
            assert!(
                in_view || in_bar,
                "{what}: {label:?} ({role:?}) is not within reach: {r:?}, scrolled part {v:?}, sidebar {bar:?}"
            );
            assert!(
                screen.expand(1.0).contains_rect(r),
                "{what}: {label:?} is outside the window: {r:?} {screen:?}"
            );
            // the middle of it is the sidebar's, not a window over it
            // (the plate strip over the 3D view, printplates.rs, may lie over the sidebar's
            // edge in a narrow window; that is its own placement, noted in the report)
            let layer = h.ctx.layer_id_at(r.center());
            let strip = layer.is_some_and(|l| format!("{:?}", l.id).contains("print_plates"));
            assert!(
                layer == Some(egui::LayerId::background()) || strip,
                "{what}: {label:?} is covered by {layer:?}"
            );
        }
    }
    // text and controls that stick out: nothing is wider than the sidebar
    let s = side(h);
    let mut all: Vec<_> = h.query_all_by_role(Role::Label).collect();
    for role in ROLES {
        all.extend(h.query_all_by_role(role));
    }
    for n in all {
        let r = n.rect();
        // (what lies in a layer over the panel, the plate strip, is not the sidebar's; the
        // Print tab's cards are in the background order too, under the windows, so it is any
        // layer but the panels' own; nor is what lies below the sidebar: the status line,
        // whose text starts after its mark, inside the sidebar's width)
        let over = h
            .ctx
            .layer_id_at(r.center())
            .is_some_and(|l| l != egui::LayerId::background());
        if wide
            && !over
            && r.left() >= s.left() - 1.0
            && r.left() < s.right()
            && r.top() >= view(h).top() - 1.0
            && r.top() < s.bottom()
            && h.state()
                .shell
                .viewport_rects
                .get(&0)
                .is_none_or(|v| r.left() < v.left() - 2.0)
        {
            assert!(
                r.right() <= s.right() + 1.0 && r.left() >= s.left() - 1.0,
                "{what}: the text {:?} sticks out of the sidebar: {r:?} {s:?}",
                n.accesskit_node().label().or(n.accesskit_node().value())
            );
        }
    }
}

fn all_tabs(h: &mut Harness<'static, App>, what: &str) {
    for t in PRINT_TABS {
        tab(h, t);
        assert_all_within_reach(h, &format!("{what} / {t}"));
    }
}

#[test]
fn every_control_of_the_sidebar_is_within_reach_at_four_window_sizes_and_four_interface_sizes() {
    for width in [720.0, 900.0, 1000.0, 1440.0] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut h = window(width, 800.0, scale, true);
            all_tabs(&mut h, &format!("{width} px wide at {scale}"));
        }
    }
}

#[test]
fn every_control_of_the_sidebar_is_within_reach_at_four_window_heights() {
    for height in [720.0, 900.0, 1000.0, 1440.0] {
        for scale in [1.0, 2.0] {
            let mut h = window(1400.0, height, scale, true);
            all_tabs(&mut h, &format!("{height} px high at {scale}"));
        }
    }
}

#[test]
fn the_support_tab_with_a_support_selected_and_a_cavity_on_fits_the_sidebar() {
    for scale in [1.0, 1.5, 2.0] {
        let mut h = window(1000.0, 900.0, scale, true);
        let list = call(&h, "print.support_list", json!({}))["result"]["supports"].clone();
        let id = list[0]["id"].as_u64().unwrap() as u32;
        h.state_mut().shell.print.support.selected = Some(id);
        let (name, _, _, _) = sf_gui::printsupport::CAVITY_SWITCHES[0];
        tab(&mut h, "Support");
        reach(&mut h, Role::CheckBox, name).click();
        let t = Instant::now();
        loop {
            let c = call(&h, "print.get", json!({}))["result"]["cavities"].clone();
            if c.as_array().is_some_and(|a| !a.is_empty()) {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(15));
            h.step();
        }
        h.run_steps(10);
        assert_all_within_reach(&mut h, &format!("support tab at {scale}"));
    }
}

#[test]
fn the_filament_list_shows_the_names_given_by_print_set_colour() {
    let mut h = standard();
    let said = |h: &Harness<'static, App>, slot: u32| {
        h.get_by_role_and_label(Role::ComboBox, &format!("Colour of slot {slot}"))
            .accesskit_node()
            .value()
            .unwrap_or_default()
            .to_string()
    };
    // slot 1 keeps its default name and a colour that is not in the list's palette: the colour
    // is told with the name, not alone
    call(
        &h,
        "print.set_colour",
        json!({"slot": 1, "colour": "#E07A1F"}),
    );
    settle(&mut h, "the colour", |a| {
        a.shell
            .print
            .state
            .as_ref()
            .is_some_and(|s| s["filaments"][0]["colour"].as_str() == Some("#E07A1F"))
    });
    h.run_steps(4);
    assert_eq!(said(&h, 1), "1: Filament 1 (#E07A1F)");
    // a name given by the agent is the name in the list
    call(
        &h,
        "print.set_colour",
        json!({"slot": 1, "name": "Copper PLA"}),
    );
    call(
        &h,
        "print.set_colour",
        json!({"slot": 2, "colour": "#FF0000", "name": "Signal red"}),
    );
    settle(&mut h, "the names", |a| {
        a.shell.print.state.as_ref().is_some_and(|s| {
            s["filaments"][0]["name"].as_str() == Some("Copper PLA")
                && s["filaments"][1]["name"].as_str() == Some("Signal red")
        })
    });
    h.run_steps(4);
    assert_eq!(said(&h, 1), "1: Copper PLA");
    assert_eq!(said(&h, 2), "2: Signal red");
}
