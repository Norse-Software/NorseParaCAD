#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The classic layout's panels are dragged by their tabs (to a side, onto another tab bar) and
//! stay where they were put at the next start. Real pointer events.

use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::paneldock;
use sf_gui::settings::Settings;
use sf_gui::shell::{Shell, Tab};

fn window(settings: Option<&Settings>) -> Harness<'static, App> {
    let mut shell = Shell::new(vec![Doc::new("Doc1.sforge", Kind::Part, vec![], vec![])]);
    if let Some(s) = settings {
        shell.apply_settings(s);
    } else {
        shell.want_panel = Some(Tab::Properties);
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn tab_at(h: &Harness<'static, App>, name: &str) -> egui::Pos2 {
    h.get_by_role_and_label(Role::Button, &format!("{name} tab"))
        .rect()
        .center()
}

fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=10 {
        h.hover_at(from + (to - from) * (k as f32 / 10.0));
        h.run_steps(2);
    }
    h.run_steps(12);
    h.drop_at(to);
    h.run_steps(6);
}

fn leaf_of(h: &Harness<'static, App>, tab: Tab) -> (egui_dock::SurfaceIndex, egui_dock::NodeIndex) {
    let p = h.state().dock.find_tab(&tab).unwrap();
    (p.surface, p.node)
}

#[test]
fn a_panel_is_stacked_on_another_and_stays_there_at_the_next_start() {
    let mut h = window(None);
    assert_ne!(leaf_of(&h, Tab::Model), leaf_of(&h, Tab::Properties));
    // onto the right end of the Model panel's tab bar
    let model = tab_at(&h, "Model");
    let from = tab_at(&h, "Properties");
    drag(&mut h, from, model + egui::vec2(60.0, 0.0));
    assert_eq!(
        leaf_of(&h, Tab::Model),
        leaf_of(&h, Tab::Properties),
        "stacked"
    );
    let kept = h.state().shell.settings();
    let again = window(Some(&kept));
    assert_eq!(
        leaf_of(&again, Tab::Model),
        leaf_of(&again, Tab::Properties)
    );
    assert!(again.state().dock.find_tab(&Tab::View).is_some());
}

#[test]
fn an_arrangement_survives_the_file_and_nonsense_is_refused() {
    let ctx = egui::Context::default();
    let saved = serde_json::json!({"main": {"split": "above", "fraction": 0.7,
        "first": {"split": "beside", "fraction": 0.25,
            "first": {"tabs": ["Model", "Properties"], "active": 1},
            "second": {"tabs": ["View"], "active": 0}},
        "second": {"tabs": ["Agent"], "active": 0}}, "windows": []});
    let dock = paneldock::from_json(&saved).unwrap();
    assert_eq!(paneldock::to_json(&ctx, &dock), saved);
    for bad in [
        serde_json::json!(null),
        serde_json::json!({"main": {"tabs": ["Model"]}}),
        serde_json::json!({"main": {"tabs": ["View", "View"]}}),
    ] {
        assert!(paneldock::from_json(&bad).is_none(), "{bad}");
    }
}

#[test]
fn a_panel_pulled_out_is_narrow_and_stays_above_the_status_bar() {
    let mut h = window(None);
    let from = tab_at(&h, "Model");
    // over the middle of the view, low down
    drag(&mut h, from, egui::pos2(700.0, 780.0));
    h.run_steps(6);
    let (surface, _) = leaf_of(&h, Tab::Model);
    assert!(!surface.is_main(), "pulled out");
    let r = h
        .ctx
        .memory(|m| m.area_rect(sf_gui::floating::window_id(surface)))
        .unwrap();
    assert!(r.width() <= paneldock::PULLED_OUT.x + 30.0, "{r:?}");
    let middle = h.state().shell.central;
    assert!(r.bottom() <= middle.bottom() + 1.0, "{r:?} in {middle:?}");
}

#[test]
fn a_second_panel_pulled_out_does_not_cover_the_first() {
    let mut h = window(None);
    let rect = |h: &Harness<'static, App>, t: Tab| {
        let (s, _) = leaf_of(h, t);
        assert!(!s.is_main(), "{t:?} pulled out");
        h.ctx
            .memory(|m| m.area_rect(sf_gui::floating::window_id(s)))
            .unwrap()
    };
    for t in ["Model", "Properties"] {
        let from = tab_at(&h, t);
        drag(&mut h, from, egui::pos2(700.0, 450.0));
        h.run_steps(6);
    }
    let (a, b) = (rect(&h, Tab::Model), rect(&h, Tab::Properties));
    assert!(!a.intersects(b), "{a:?} {b:?}");
}
