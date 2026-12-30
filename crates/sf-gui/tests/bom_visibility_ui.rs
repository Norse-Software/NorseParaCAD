#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 3, agent 3.3, with a real pointer: the Bill of materials window (parts only, sorting by a
//! heading, the type of a line, CSV), the components' hide, saved isolation and see-through from
//! the right-click menu, and the Section window's cut kept with the assembly. What should come out
//! is counted here by hand (two plates and a post; which ones are hidden; what the CSV file holds).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Modifiers, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-bomvis-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
        .with_size(egui::vec2(1600.0, 1000.0))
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
        assert!(
            t.elapsed() < Duration::from_secs(40),
            "waited for {what}; the status line: {}",
            h.state().shell.status
        );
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

fn active(h: &Harness<'static, App>) -> usize {
    h.state().shell.active
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> Pos2 {
    let a = active(h);
    let rect = h.state().shell.viewport_rects[&a];
    let cam = h.state().shell.docs[a].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn press(h: &mut Harness<'static, App>, b: egui::PointerButton, at: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: b,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

fn right_click(h: &mut Harness<'static, App>, at: Pos2) {
    h.hover_at(at);
    h.step();
    h.step();
    press(h, egui::PointerButton::Secondary, at, true);
    h.step();
    press(h, egui::PointerButton::Secondary, at, false);
    h.run_steps(3);
}

fn click_at(h: &mut Harness<'static, App>, at: Pos2) {
    h.hover_at(at);
    h.step();
    press(h, egui::PointerButton::Primary, at, true);
    h.step();
    press(h, egui::PointerButton::Primary, at, false);
    h.run_steps(3);
}

fn click_named(h: &mut Harness<'static, App>, name: &str) {
    let at = h.get_by_label(name).rect().center();
    click_at(h, at);
}

/// The middle button over a control shows its long tip.
fn long_tip(h: &mut Harness<'static, App>, name: &str, key: &str) {
    let at = h.get_by_label(name).rect().center();
    h.hover_at(at);
    h.run_steps(16);
    let (short, long) = sf_gui::tips::tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    assert!(short.len() <= 60 && long.len() <= 330, "{key}");
    h.get_by_label(short);
    for pressed in [true, false] {
        press(h, egui::PointerButton::Middle, at, pressed);
        h.step();
    }
    h.run_steps(16);
    h.get_by_label(long);
    h.hover_at(pos2(5.0, 5.0));
    h.run_steps(4);
}

/// Two plates 80 x 60 x 6 (one beside the other) and a post 6 x 6 x 40 on the first, fitted.
fn assembly() -> (Harness<'static, App>, std::path::PathBuf) {
    let (mut h, dir) = window();
    for (name, size) in [("plate", [80, 60, 6]), ("post", [6, 6, 40])] {
        let d = call(&h, "part.new", json!({}))["result"]["doc"].clone();
        call(
            &h,
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{name}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    for (f, p) in [
        ("plate.sforge", [0, 0, 0]),
        ("post.sforge", [60, 40, 6]),
        ("plate.sforge", [100, 0, 0]),
    ] {
        call(&h, "assembly.place", json!({"path": f, "position": p}));
    }
    settle(&mut h, "three components", |a| {
        let d = &a.shell.docs[a.shell.active];
        d.assembly.as_ref().is_some_and(|i| i.components.len() == 3) && d.bodies.len() == 3
    });
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    (h, dir)
}

fn shown_of(h: &Harness<'static, App>) -> Vec<(String, bool)> {
    h.state().shell.docs[active(h)]
        .assembly
        .as_ref()
        .unwrap()
        .components
        .iter()
        .map(|c| (c.name.clone(), c.visible))
        .collect()
}

fn table_rows(h: &Harness<'static, App>) -> Vec<(String, i64)> {
    h.state()
        .shell
        .bom_view
        .table
        .as_ref()
        .map(|t| {
            t["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    (
                        r["part_number"].as_str().unwrap().to_owned(),
                        r["total"].as_i64().unwrap(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn the_bill_of_materials_window_lists_parts_only_sorts_by_a_heading_and_writes_csv() {
    let (mut h, dir) = assembly();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Bill of Materials")
        .click();
    settle(&mut h, "the table", |a| a.shell.bom_view.table.is_some());
    h.run_steps(3);
    // in the assembly's order: the plate (placed twice) and the post
    assert_eq!(
        table_rows(&h),
        [("plate".to_owned(), 2), ("post".to_owned(), 1)]
    );
    // neither part has a material: the window says its masses are not real ones
    assert!(
        h.query_all_by_label_contains("No material").count() >= 1,
        "{:?}",
        h.state().shell.bom_view.warnings
    );
    // Parts only: the same two here (no sub-assembly), counted through every level
    click_named(&mut h, "Parts only");
    settle(&mut h, "the parts list", |a| {
        a.shell
            .bom_view
            .table
            .as_ref()
            .is_some_and(|t| t["view"] == "parts")
    });
    h.run_steps(3);
    long_tip(&mut h, "Parts only", "bom:Parts only");
    // a click on the Quantity heading: smallest first (the post 1, then the plates 2)
    click_named(&mut h, "Quantity");
    settle(&mut h, "sorted up", |a| {
        a.shell.bom_view.sort == Some(("quantity".to_owned(), false))
            && !a.shell.bom_view.asked
            && a.shell.bom_view.table.is_some()
    });
    h.run_steps(3);
    assert_eq!(
        table_rows(&h),
        [("post".to_owned(), 1), ("plate".to_owned(), 2)]
    );
    // again: the other way
    click_named(&mut h, "Quantity");
    settle(&mut h, "sorted down", |a| {
        a.shell.bom_view.sort == Some(("quantity".to_owned(), true)) && !a.shell.bom_view.asked
    });
    h.run_steps(3);
    assert_eq!(
        table_rows(&h),
        [("plate".to_owned(), 2), ("post".to_owned(), 1)]
    );
    long_tip(&mut h, "Quantity", "bom:Sort");
    // written to a file in the project folder, by the button
    h.state_mut().shell.bom_view.file = "list.csv".to_owned();
    h.run_steps(2);
    long_tip(&mut h, "Export CSV", "bom:Export CSV");
    click_named(&mut h, "Export CSV");
    let file = dir.join("list.csv");
    settle(&mut h, "the CSV file", |_| file.exists());
    settle(&mut h, "the warning with it", |a| {
        a.shell.status.contains("list.csv") && a.shell.status.contains("No material")
    });
    let text = std::fs::read_to_string(&file).unwrap();
    let lines: Vec<&str> = text.split("\r\n").filter(|l| !l.is_empty()).collect();
    // the heading, then the plates (2) and the post (1), as sorted; the shown columns
    assert_eq!(lines.len(), 3, "{text}");
    // the columns shown: Total mass (g) is left out until it is ticked
    assert_eq!(
        lines[0], "Item,Quantity,Type,Part number,Description,Material,Unit mass (g)",
        "{text}"
    );
    assert!(lines[1].starts_with("1,2,normal,plate"), "{text}");
    assert!(lines[2].starts_with("2,1,normal,post"), "{text}");
    // the post made a reference component: it leaves the list (by hand: only the plates)
    let item = h.state().shell.bom_view.table.as_ref().unwrap()["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["part_number"] == "post")
        .unwrap()["item"]
        .as_str()
        .unwrap()
        .to_owned();
    click_named(&mut h, &format!("Type of item {item}"));
    h.run_steps(3);
    click_named(&mut h, "Reference");
    settle(&mut h, "the post left out", |a| {
        a.shell.bom_view.table.as_ref().is_some_and(|t| {
            t["rows"].as_array().unwrap().len() == 1 && t["rows"][0]["part_number"] == "plate"
        })
    });
    let v = call(&h, "assembly.visibility", json!({}));
    let types: Vec<&str> = v["result"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["bom_type"].as_str().unwrap())
        .collect();
    assert_eq!(types, ["normal", "reference", "normal"]);
}

#[test]
fn components_are_hidden_isolated_and_made_see_through_from_their_menu_and_kept() {
    let (mut h, _) = assembly();
    let a = active(&h);
    // the first plate, away from the post
    let plate = on_screen(&h, [20.0, 20.0, 6.0]);
    right_click(&mut h, plate);
    // hovering the entry shows its short tip (a middle press closes a right-click menu, so the
    // long tips of menu entries are checked by key in contextmenu.rs, not by the mouse)
    let at = h.get_by_label("Component menu See-through").rect().center();
    h.hover_at(at);
    h.run_steps(16);
    let (short, long) = sf_gui::tips::tip("menu:See-through").unwrap();
    assert!(short.len() <= 60 && long.len() <= 330);
    h.get_by_label(short);
    // the menu is still open: the entry is clicked
    click_named(&mut h, "Component menu See-through");
    settle(&mut h, "the plate faint", |s| {
        s.shell.docs[a].bodies.iter().any(|b| {
            b.name.starts_with("plate")
                && b.surface
                    .as_ref()
                    .is_some_and(|f| (f.opacity - 0.3).abs() < 1e-6)
        })
    });
    // only the plate that was clicked is faint
    let faint = h.state().shell.docs[a]
        .bodies
        .iter()
        .filter(|b| b.surface.as_ref().is_some_and(|f| f.opacity < 1.0))
        .count();
    assert_eq!(faint, 1);
    // hide the post: two bodies left, the post hidden in the file
    let post = on_screen(&h, [63.0, 43.0, 40.0]);
    right_click(&mut h, post);
    click_named(&mut h, "Component menu Hide component");
    settle(&mut h, "the post hidden", |s| {
        s.shell.docs[a].bodies.len() == 2
            && s.shell.docs[a].assembly.as_ref().is_some_and(|i| {
                i.components
                    .iter()
                    .any(|c| c.name.starts_with("post") && !c.visible)
            })
    });
    // isolate (saved) the first plate: the other plate hidden too, by hand [plate, post, plate]
    // = [shown, hidden, hidden]
    let plate = on_screen(&h, [20.0, 20.0, 6.0]);
    right_click(&mut h, plate);
    click_named(&mut h, "Component menu Isolate (saved)");
    settle(&mut h, "isolated", |s| s.shell.docs[a].bodies.len() == 1);
    let seen: Vec<bool> = shown_of(&h).into_iter().map(|(_, v)| v).collect();
    assert_eq!(seen, [true, false, false]);
    // given again it ends, and gives back what was seen before: the post still hidden
    let plate = on_screen(&h, [20.0, 20.0, 6.0]);
    right_click(&mut h, plate);
    click_named(&mut h, "Component menu Isolate (saved)");
    settle(&mut h, "isolation ended", |s| {
        s.shell.docs[a].bodies.len() == 2
    });
    let seen: Vec<bool> = shown_of(&h).into_iter().map(|(_, v)| v).collect();
    assert_eq!(seen, [true, false, true]);
    // Show all components
    let plate = on_screen(&h, [20.0, 20.0, 6.0]);
    right_click(&mut h, plate);
    click_named(&mut h, "Component menu Show all components");
    settle(&mut h, "all shown", |s| s.shell.docs[a].bodies.len() == 3);
    // the plate is still faint: kept in the file, not in the window
    let v = call(&h, "assembly.visibility", json!({}));
    let ops: Vec<f64> = v["result"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["opacity"].as_f64().unwrap())
        .collect();
    assert_eq!(ops, [0.3, 1.0, 1.0]);
}

#[test]
fn the_section_window_keeps_its_cut_in_the_assembly() {
    let (mut h, _) = assembly();
    let a = active(&h);
    // the Section window, cut across X at 40 keeping the smaller side
    h.state_mut().shell.section_open = true;
    h.state_mut().shell.docs[a].section = Some(sf_viewport::Section {
        axis: 0,
        position: 40.0,
        keep_below: true,
    });
    h.run_steps(4);
    long_tip(
        &mut h,
        "Keep in the assembly",
        sf_gui::compvis::KEEP_CUT_TIP,
    );
    click_named(&mut h, "Keep in the assembly");
    settle(&mut h, "the cut kept", |s| {
        s.shell.status.starts_with("The cut is kept")
    });
    // by hand: x = 40 cuts the first plate (0..80); the post (60..66) and the second plate
    // (100..180) are beyond it
    assert!(
        h.state().shell.status.contains("(1 component(s) cut)"),
        "{}",
        h.state().shell.status
    );
    let v = call(&h, "assembly.visibility", json!({}));
    assert_eq!(
        v["result"]["section"],
        json!({"axis": "x", "position": 40.0, "keep": "below"})
    );
    // opened again from the file, the cut is shown with its window
    call(
        &h,
        "document.save",
        json!({"path": "cut.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"discard": true}));
    h.state_mut().shell.close_section();
    h.run_steps(4);
    call(&h, "document.open", json!({"path": "cut.sforge"}));
    settle(&mut h, "the cut shown again", |s| {
        s.shell.section_open
            && s.shell.docs.get(s.shell.active).is_some_and(|d| {
                d.kind == Kind::Assembly
                    && d.section
                        == Some(sf_viewport::Section {
                            axis: 0,
                            position: 40.0,
                            keep_below: true,
                        })
            })
    });
}
