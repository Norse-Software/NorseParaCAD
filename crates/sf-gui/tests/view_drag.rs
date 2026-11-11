#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Views on the sheet of a drawing in the window: a section view made from the Section View
//! window lands on the paper, clear of the other views, and any view is carried with the left
//! mouse button. The block is 150 x 150 x 64, the sheet A3 (420 x 297); the sizes are worked out
//! here from those, not read from the placing code.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A window on a session with a block saved as a part and an empty drawing in front.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-viewdrag-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 150, "b": 150, "c": 64}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "block.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    call(&h, "drawing.new", json!({"title": "Block"}));
    settle(&mut h, "the drawing", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(DocKind::Drawing) && d.drawing.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    h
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
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn info(h: &Harness<'static, App>) -> sf_bridge::DrawingInfo {
    let a = h.state().shell.active;
    h.state().shell.docs[a].drawing.clone().expect("a drawing")
}

fn wait_views(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.views.len() == n))
    });
    h.run_steps(3);
}

fn open(h: &mut Harness<'static, App>, button: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, button)
        .click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
}

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    // (the sheet's list of views has a button of the same name, lower down: the entry of the
    // open list is the first)
    h.get_all_by_label(entry)
        .next()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

/// The sheet as the readme scene lays it out: front above, plan below it, iso at the right.
fn housing_sheet(h: &mut Harness<'static, App>) {
    for v in [
        json!({"kind": "base", "file": "block.sforge", "orientation": "front", "scale": 1,
               "at": [110, 232], "name": "Front"}),
        json!({"kind": "projected", "parent": "Front", "side": "below", "at": [110, 105],
               "name": "Plan"}),
        json!({"kind": "base", "file": "block.sforge", "orientation": "iso", "scale": 0.8,
               "at": [312, 200], "name": "Iso"}),
    ] {
        call(h, "drawing.add_view", v);
    }
    wait_views(h, 3);
}

fn rect(v: &sf_bridge::ViewInfo) -> (f64, f64, f64, f64) {
    let s = v.size.expect("a drawn view");
    (
        v.at[0] - s[0] / 2.0,
        v.at[1] - s[1] / 2.0,
        v.at[0] + s[0] / 2.0,
        v.at[1] + s[1] / 2.0,
    )
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 2]) -> egui::Pos2 {
    let rect = h.get_by_label("Drawing sheet").rect();
    let cam = h.state().shell.sheet_cam[&h.state().shell.active];
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

#[test]
fn a_section_view_made_in_the_window_is_on_the_paper_and_clear_of_the_other_views() {
    let mut h = window();
    housing_sheet(&mut h);
    let plan = info(&h).sheet().unwrap().views[1].clone();
    open(&mut h, "Section View");
    choose(&mut h, "Cut the view", "Plan");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["parent"],
        json!(plan.id)
    );
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 4);
    let views = info(&h).sheet().unwrap().views.clone();
    let me = views[3].clone();
    assert_eq!(me.kind, "section");
    let r = rect(&me);
    assert!(
        r.0 >= 5.0 && r.1 >= 5.0 && r.2 <= 415.0 && r.3 <= 292.0,
        "on the paper: {r:?}"
    );
    for v in &views[..3] {
        let o = rect(v);
        assert!(
            !(r.0 < o.2 && o.0 < r.2 && r.1 < o.3 && o.1 < r.3),
            "overlaps {}: {r:?} {o:?}",
            v.label
        );
    }
    // and it is on the screen, in the sheet drawn in the window
    let p = on_screen(&h, me.at);
    assert!(h.get_by_label("Drawing sheet").rect().contains(p));
}

#[test]
fn a_view_is_carried_with_the_left_button_and_the_sheet_is_panned_where_there_is_no_view() {
    let mut h = window();
    housing_sheet(&mut h);
    // the iso view, 120 wide: press on its middle, carry it 40 left and 30 down, let go
    let iso = info(&h).sheet().unwrap().views[2].clone();
    let (from, to) = (
        on_screen(&h, iso.at),
        on_screen(&h, [iso.at[0] - 40.0, iso.at[1] - 30.0]),
    );
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at((from + to.to_vec2()) / 2.0);
    h.step();
    h.hover_at(to);
    h.step();
    assert!(h.state().shell.markup.view_drag.is_some(), "being carried");
    h.drop_at(to);
    h.run_steps(3);
    settle(&mut h, "the move", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().unwrap().views[2].at != iso.at)
    });
    let moved = info(&h).sheet().unwrap().views[2].clone();
    assert!(
        (moved.at[0] - (iso.at[0] - 40.0)).abs() < 0.6
            && (moved.at[1] - (iso.at[1] - 30.0)).abs() < 0.6,
        "{:?} from {:?}",
        moved.at,
        iso.at
    );
    // the other views stayed, and the drag did not pan the sheet
    let after = info(&h).sheet().unwrap().views.clone();
    assert_eq!(after[0].at, [110.0, 232.0]);
    assert_eq!(after[1].at, [110.0, 105.0]);
    assert!(h.state().shell.markup.view_drag.is_none());
    // where no view is, the same drag pans the sheet
    let cam = h.state().shell.sheet_cam[&h.state().shell.active];
    let (a, z) = (on_screen(&h, [400.0, 280.0]), on_screen(&h, [380.0, 270.0]));
    h.hover_at(a);
    h.step();
    h.drag_at(a);
    h.step();
    h.hover_at(z);
    h.step();
    h.drop_at(z);
    h.run_steps(3);
    let now = h.state().shell.sheet_cam[&h.state().shell.active];
    assert!(now.centre != cam.centre, "the sheet moved");
    assert_eq!(info(&h).sheet().unwrap().views[2].at, moved.at);
}
