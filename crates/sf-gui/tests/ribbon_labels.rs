#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Every caption of a ribbon group (Pattern, Create, ...) is drawn whole inside the ribbon panel,
//! in every tab, at every size of the interface.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::ribbon;
use sf_gui::shell::Shell;

fn window(kind: Kind, scale: f32, sketching: bool) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", kind, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    if sketching {
        shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
    }
    shell.ui_scale = scale;
    let mut h = Harness::builder()
        .with_size(egui::vec2(2600.0, 1400.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    h
}

#[test]
fn every_group_caption_lies_whole_inside_the_ribbon_at_every_scale() {
    for (kind, sketching) in [
        (Kind::Part, false),
        (Kind::Assembly, false),
        (Kind::Part, true),
    ] {
        for scale in [1.0_f32, 1.1, 1.25, 1.5] {
            let mut h = window(kind, scale, sketching);
            let tabs = ribbon::tabs_now(kind == Kind::Assembly, sketching);
            for (i, tab) in tabs.iter().enumerate() {
                h.state_mut().shell.ribbon_tab = i;
                h.run_steps(5);
                let ribbon_rect = h.state().shell.ribbon_rect;
                let mut seen = 0;
                for g in ribbon::edition_groups(tab, h.state().shell.edition) {
                    let found: Vec<_> = h
                        .query_all_by_role_and_label(egui::accesskit::Role::Label, g.name)
                        .map(|n| n.rect())
                        .filter(|r| {
                            r.min.y > ribbon_rect.min.y && r.min.y < ribbon_rect.max.y + 40.0
                        })
                        .collect();
                    for r in found {
                        seen += 1;
                        // and under the buttons of its own group, not painted over them
                        for it in &g.items {
                            let name = it.label.replace('\n', " ");
                            for b in h
                                .query_all_by_role_and_label(egui::accesskit::Role::Button, &name)
                                .map(|n| n.rect())
                                .filter(|b| {
                                    b.min.y > ribbon_rect.min.y
                                        && b.max.y < ribbon_rect.max.y + 40.0
                                })
                                .filter(|b| {
                                    b.min.x >= r.min.x - 200.0 && b.max.x <= r.max.x + 200.0
                                })
                            {
                                assert!(
                                    b.max.y <= r.min.y + 0.5,
                                    "caption {} of tab {tab} at {scale} overlaps button {name}: {r:?} vs {b:?}",
                                    g.name
                                );
                            }
                        }
                        assert!(
                            ribbon_rect.contains_rect(r),
                            "caption {} of tab {tab} at {scale} ({kind:?}, sketch {sketching}) is cut: {r:?} not inside {ribbon_rect:?}",
                            g.name
                        );
                    }
                }
                assert!(seen > 0, "tab {tab} at {scale} shows some caption");
            }
        }
    }
}

/// The caption of a group keeps this much air, in points, to the buttons of the next group
/// (at 100 %, a window wide enough for the whole tab): the longest caption ("Work Features",
/// over a group of one button) used to run out of its group and nearly touch the buttons of
/// "Pattern".
const CAPTION_AIR: f32 = 12.0;

#[test]
fn a_group_caption_keeps_air_to_the_buttons_of_the_next_group() {
    for (kind, tab) in [(Kind::Part, "3D Model"), (Kind::Assembly, "Assembly")] {
        let mut h = window(kind, 1.0, false);
        let tabs = ribbon::tabs_now(kind == Kind::Assembly, false);
        h.state_mut().shell.ribbon_tab = tabs.iter().position(|t| *t == tab).unwrap();
        h.run_steps(5);
        let ribbon_rect = h.state().shell.ribbon_rect;
        let groups = ribbon::edition_groups(tab, h.state().shell.edition);
        let in_bar =
            |r: &egui::Rect| r.min.y > ribbon_rect.min.y && r.max.y < ribbon_rect.max.y + 40.0;
        let mut checked = 0;
        for pair in groups.windows(2) {
            let caption = h
                .query_all_by_role_and_label(egui::accesskit::Role::Label, pair[0].name)
                .map(|n| n.rect())
                .find(in_bar);
            // the leftmost button of the next group
            let next = pair[1]
                .items
                .iter()
                .flat_map(|it| {
                    h.query_all_by_role_and_label(
                        egui::accesskit::Role::Button,
                        &it.label.replace('\n', " "),
                    )
                    .map(|n| n.rect())
                    .collect::<Vec<_>>()
                })
                .filter(in_bar)
                .map(|r| r.min.x)
                .min_by(f32::total_cmp);
            let (Some(c), Some(n)) = (caption, next) else {
                continue;
            };
            checked += 1;
            eprintln!(
                "AIR {tab}: {} -> {}: {}",
                pair[0].name,
                pair[1].name,
                n - c.max.x
            );
            assert!(
                n - c.max.x >= CAPTION_AIR,
                "{tab}: the caption {} ends {} points before the buttons of {}",
                pair[0].name,
                n - c.max.x,
                pair[1].name
            );
        }
        assert!(checked >= 4, "{tab}: {checked} pairs checked");
    }
}

#[test]
fn spare_width_is_shared_out_as_air_between_groups_and_never_more_than_the_most() {
    assert_eq!(
        ribbon::spare_air(1000.0, 1000.0, 5),
        0.0,
        "just enough room: none"
    );
    assert_eq!(ribbon::spare_air(1000.0, 900.0, 5), 0.0, "no room: none");
    assert_eq!(ribbon::spare_air(1000.0, 1020.0, 5), 5.0);
    assert_eq!(ribbon::spare_air(1000.0, 5000.0, 5), ribbon::MOST_EXTRA_AIR);
    assert_eq!(
        ribbon::spare_air(1000.0, 5000.0, 1),
        0.0,
        "one group has no gap"
    );
}

/// "Work Features" and "Pattern": in a wide window the air between them is the old air plus the
/// extra a wide window gives (it is not more than the old air in a window that is just wide enough:
/// `ribbon_fit.rs` keeps the 3D Model tab inside 1400 points).
#[test]
fn a_wide_window_gives_work_features_more_air_before_pattern() {
    let mut h = window(Kind::Part, 1.0, false);
    let tabs = ribbon::tabs_now(false, false);
    h.state_mut().shell.ribbon_tab = tabs.iter().position(|t| *t == "3D Model").unwrap();
    h.run_steps(5);
    let ribbon_rect = h.state().shell.ribbon_rect;
    let in_bar = |r: &egui::Rect| r.min.y > ribbon_rect.min.y && r.max.y < ribbon_rect.max.y + 40.0;
    let groups = ribbon::edition_groups("3D Model", h.state().shell.edition);
    let wf = groups
        .iter()
        .position(|g| g.name == "Work Features")
        .unwrap();
    let caption = h
        .query_all_by_role_and_label(egui::accesskit::Role::Label, "Work Features")
        .map(|n| n.rect())
        .find(in_bar)
        .unwrap();
    let next = groups[wf + 1]
        .items
        .iter()
        .flat_map(|it| {
            h.query_all_by_role_and_label(
                egui::accesskit::Role::Button,
                &it.label.replace('\n', " "),
            )
            .map(|n| n.rect())
            .collect::<Vec<_>>()
        })
        .filter(in_bar)
        .map(|r| r.min.x)
        .min_by(f32::total_cmp)
        .unwrap();
    let air = next - caption.max.x;
    assert!(
        air >= CAPTION_AIR + ribbon::MOST_EXTRA_AIR - 1.0,
        "in a 2600 point window the air is {air}"
    );
}

/// Run 4 polish: every caption of a tab is on one line, also under a group of small buttons only
/// (Pattern was 6 points higher than the rest), and the arrow of a large button's drop-down lies
/// inside its button, right of its middle (after the last line of the text, not in the corner
/// over the end of a second line).
#[test]
fn the_captions_of_a_tab_are_on_one_line_and_each_arrow_follows_its_text() {
    let mut h = window(Kind::Part, 1.0, false);
    let tabs = ribbon::tabs_now(false, false);
    for (i, tab) in tabs.iter().enumerate() {
        h.state_mut().shell.ribbon_tab = i;
        h.run_steps(5);
        let ribbon_rect = h.state().shell.ribbon_rect;
        let in_ribbon =
            |r: &egui::Rect| r.min.y > ribbon_rect.min.y && r.min.y < ribbon_rect.max.y + 40.0;
        let groups = ribbon::edition_groups(tab, h.state().shell.edition);
        let tops: Vec<f32> = groups
            .iter()
            .filter_map(|g| {
                h.query_all_by_role_and_label(egui::accesskit::Role::Label, g.name)
                    .map(|n| n.rect())
                    .find(in_ribbon)
                    .map(|r| r.min.y)
            })
            .collect();
        assert!(!tops.is_empty(), "{tab}");
        for t in &tops {
            assert!((t - tops[0]).abs() < 0.5, "{tab}: captions at {tops:?}");
        }
        for g in &groups {
            for it in g
                .items
                .iter()
                .filter(|i| i.large && !ribbon::drops(i).is_empty())
            {
                let name = it.label.replace('\n', " ");
                let Some(b) = h
                    .query_all_by_role_and_label(egui::accesskit::Role::Button, &name)
                    .map(|n| n.rect())
                    .find(in_ribbon)
                else {
                    continue;
                };
                let a = h
                    .get_by_role_and_label(egui::accesskit::Role::Button, &format!("{name} menu"))
                    .rect();
                assert!(
                    b.contains_rect(a),
                    "{tab} / {name}: arrow {a:?} outside {b:?}"
                );
                assert!(
                    a.center().x > b.center().x,
                    "{tab} / {name}: arrow {a:?} in {b:?}"
                );
                assert!(
                    a.center().y > b.top() + 26.0,
                    "{tab} / {name}: under the icon"
                );
            }
        }
    }
}
