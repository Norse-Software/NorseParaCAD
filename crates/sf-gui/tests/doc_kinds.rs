#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A button that cannot work on the kind of document in front is grey and says why; a drawing or
//! a cutting sheet brought to the front shows the Manage tab; the Sketch tab has Dimension in
//! Constrain and the name of each group under it. Real pointer events on the ribbon.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::ribbon;
use sf_gui::shell::Shell;

fn doc(title: &str, kind: Kind, session: DocKind) -> Doc {
    let mut d = Doc::new(title, kind, vec![], vec![]);
    d.session = true;
    d.session_kind = Some(session);
    d
}

fn window() -> Harness<'static, App> {
    let shell = Shell::new(vec![
        doc("Part1", Kind::Part, DocKind::Part),
        doc("Assembly1", Kind::Assembly, DocKind::Assembly),
        doc("Drawing1", Kind::Part, DocKind::Drawing),
        doc("Sheet1", Kind::Part, DocKind::Cam),
    ]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(2200.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    h
}

fn show(h: &mut Harness<'static, App>, i: usize) {
    h.state_mut().shell.show_document(i);
    h.run_steps(4);
}

fn tab(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

/// Whether the button of this name in the ribbon is grey (it must be there once).
fn grey(h: &Harness<'static, App>, name: &str) -> bool {
    let all: Vec<_> = h.query_all_by_label(name).collect();
    assert!(!all.is_empty(), "{name} is in the ribbon");
    all.iter().all(|n| n.accesskit_node().is_disabled())
}

#[test]
fn which_buttons_are_grey_in_which_document() {
    // (document, tab, button, grey)
    let table = [
        (0, "3D Model", "Extrude", false),
        (0, "3D Model", "Fillet", false),
        (0, "Manage", "Base View", true),
        (0, "Manage", "Dimension", true),
        (0, "Manage", "Parts List", true),
        (0, "Manage", "Sheet", true),
        (0, "Manage", "Nest", true),
        (0, "Manage", "G-code", true),
        (0, "File", "Export PDF", true),
        (0, "File", "Export DXF", true),
        (0, "File", "Export STEP", false),
        (1, "Assembly", "Mate", false),
        (1, "File", "Export STEP", false),
        (1, "File", "Export STL", true),
        (1, "Manage", "Base View", true),
        (1, "Manage", "Toolpath", true),
        (2, "Manage", "Base View", false),
        (2, "Manage", "Hole Table", false),
        (2, "Manage", "Sheet", true),
        (2, "File", "Export PDF", false),
        (2, "File", "Export DXF", false),
        (2, "File", "Export STEP", true),
        (2, "Inspect", "Mass Properties", true),
        (3, "Manage", "Sheet", false),
        (3, "Manage", "Toolpath", false),
        (3, "Manage", "Base View", true),
        (3, "File", "Export DXF", false),
        (3, "File", "Export PDF", true),
    ];
    let mut h = window();
    for (i, t, b, want) in table {
        show(&mut h, i);
        tab(&mut h, t);
        assert_eq!(grey(&h, b), want, "document {i}, {t}, {b}");
    }
    // the 3D Model tab and the Assembly tab in the kinds they do not belong to
    show(&mut h, 2);
    tab(&mut h, "3D Model");
    for b in ["Extrude", "Fillet", "Sphere", "Start 2D Sketch"] {
        assert!(grey(&h, b), "{b} in a drawing");
    }
    show(&mut h, 3);
    tab(&mut h, "3D Model");
    assert!(grey(&h, "Extrude"), "Extrude in a cutting sheet");
}

#[test]
fn a_grey_button_says_why_when_the_pointer_rests_on_it() {
    let mut h = window();
    show(&mut h, 0);
    tab(&mut h, "Manage");
    h.get_by_label("Base View").hover();
    h.run_steps(30);
    h.get_by_label_contains("Needs a drawing");
    show(&mut h, 2);
    tab(&mut h, "3D Model");
    h.get_by_label("Extrude").hover();
    h.run_steps(30);
    h.get_by_label_contains("Needs a part");
}

#[test]
fn a_drawing_or_a_cutting_sheet_in_front_shows_the_manage_tab() {
    let mut h = window();
    show(&mut h, 0);
    tab(&mut h, "3D Model");
    assert_eq!(h.state().shell.ribbon_tab, 1);
    let manage = ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    show(&mut h, 2);
    assert_eq!(h.state().shell.ribbon_tab, manage, "drawing");
    show(&mut h, 0);
    tab(&mut h, "3D Model");
    show(&mut h, 3);
    assert_eq!(h.state().shell.ribbon_tab, manage, "cutting sheet");
    // a tab picked by hand stays while the document stays
    tab(&mut h, "View");
    h.run_steps(5);
    assert_ne!(h.state().shell.ribbon_tab, manage);
}

#[test]
fn dimension_is_a_big_button_in_constrain_and_the_groups_have_names() {
    let groups = ribbon::groups("Sketch");
    let g = |n: &str| groups.iter().find(|g| g.name == n).unwrap();
    let dim = |gr: &str| g(gr).items.iter().find(|i| i.label == "Dimension");
    assert!(dim("Modify").is_none());
    assert!(dim("Constrain").is_some_and(|i| i.large));
    assert!(g("Format").items.iter().all(|i| i.label != "Slice"));
}
