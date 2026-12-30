#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The floating layout puts each ribbon group on a card of its own (the C design in
//! `docs/design-study/`), not one tray under all of them; the classic ribbon has no cards. The
//! oracles are the window's accessibility tree (the buttons and the group captions) and the
//! rectangles the ribbon reports, at 100, 125 and 150 %.

use eframe::egui::{self, Rect, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::floating;
use sf_gui::shell::Shell;
use sf_gui::theme::Layout;

fn window(layout: Layout, scale: f32, w: f32, h: f32) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.layout = layout;
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, h))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 10.0);
    h.run_steps(8);
    h
}

#[test]
fn each_ribbon_group_has_a_card_of_its_own_in_the_floating_layout() {
    for scale in [1.0_f32, 1.25, 1.5] {
        for (w, ht) in [(1280.0, 720.0), (1600.0, 900.0)] {
            let h = window(Layout::Floating, scale, w, ht);
            let groups = sf_gui::ribbon::group_rects(&h.ctx);
            let cards: Vec<Rect> = groups
                .iter()
                .map(|g| floating::group_card_rect(*g))
                .collect();
            let at = format!("x{scale} {w}x{ht}");
            assert!(cards.len() >= 2, "{at}: one card per group, got {cards:?}");
            // the cards do not overlap: each is round one group, not one tray under all
            for (i, a) in cards.iter().enumerate() {
                for b in &cards[i + 1..] {
                    assert!(!a.intersects(*b), "{at}: cards {a:?} and {b:?} overlap");
                }
            }
            // every card is inside the window
            let screen = h.ctx.content_rect();
            for c in &cards {
                assert!(
                    screen.contains_rect(*c),
                    "{at}: card {c:?} out of {screen:?}"
                );
            }
            // each group caption the ribbon shows is on exactly one card, with its buttons
            let tab = sf_gui::ribbon::tabs_now(false, false)[h.state().shell.ribbon_tab];
            let top = h.state().shell.ribbon_groups_top;
            let mut seen = 0;
            for g in sf_gui::ribbon::edition_groups(tab, h.state().shell.edition) {
                let Some(caption) = h
                    .query_all_by_label(g.name)
                    .filter(|n| n.accesskit_node().role() == Role::Label)
                    .map(|n| n.rect())
                    .find(|r| r.top() >= top - 1.0)
                else {
                    continue; // folded into "More buttons"
                };
                seen += 1;
                let on: Vec<&Rect> = cards.iter().filter(|c| c.contains_rect(caption)).collect();
                assert_eq!(on.len(), 1, "{at}: caption {} on {on:?}", g.name);
                let card = *on[0];
                for it in &g.items {
                    if let Some(b) = h
                        .query_all_by_label(it.label)
                        .filter(|n| n.accesskit_node().role() == Role::Button)
                        .map(|n| n.rect())
                        .find(|r| r.top() >= top - 1.0)
                    {
                        assert!(
                            card.expand(0.5).contains_rect(b),
                            "{at}: {} {b:?} is not on the card of {} {card:?}",
                            it.label,
                            g.name
                        );
                    }
                }
            }
            assert_eq!(seen, cards.len(), "{at}: one card per group shown");
        }
    }
}

#[test]
fn a_group_caption_has_room_under_it_and_at_its_sides_on_its_card() {
    use sf_gui::theme::space;
    for scale in [1.0_f32, 1.25, 1.5] {
        for (w, ht) in [(1280.0, 720.0), (1600.0, 900.0)] {
            let h = window(Layout::Floating, scale, w, ht);
            let at = format!("x{scale} {w}x{ht}");
            let cards: Vec<Rect> = sf_gui::ribbon::group_rects(&h.ctx)
                .iter()
                .map(|g| floating::group_card_rect(*g))
                .collect();
            // the cards stay inside the ribbon's bar: nothing under it is covered
            let bar = h.state().shell.ribbon_rect;
            for c in &cards {
                assert!(
                    c.bottom() <= bar.bottom() + 0.5,
                    "{at}: card {c:?} reaches below the ribbon {bar:?}"
                );
            }
            let tab = sf_gui::ribbon::tabs_now(false, false)[h.state().shell.ribbon_tab];
            let top = h.state().shell.ribbon_groups_top;
            let mut seen = 0;
            for g in sf_gui::ribbon::edition_groups(tab, h.state().shell.edition) {
                let Some(caption) = h
                    .query_all_by_label(g.name)
                    .filter(|n| n.accesskit_node().role() == Role::Label)
                    .map(|n| n.rect())
                    .find(|r| r.top() >= top - 1.0)
                else {
                    continue;
                };
                let card = cards.iter().find(|c| c.contains_rect(caption)).unwrap();
                seen += 1;
                // at least a small step of the spacing scale under the caption (it was 2 points)
                let under = card.bottom() - caption.bottom();
                assert!(
                    under >= space::SM + space::XS - 0.5,
                    "{at}: {} has {under} under its caption",
                    g.name
                );
                // and at least a step of the scale and the card's own pad at each side, also on
                // a card as narrow as its caption
                let least = space::MD - 0.5;
                let (l, r) = (caption.left() - card.left(), card.right() - caption.right());
                assert!(
                    l >= least && r >= least,
                    "{at}: {} has {l} and {r} beside its caption",
                    g.name
                );
            }
            assert!(seen >= 2, "{at}: captions seen");
        }
    }
}

#[test]
fn the_classic_ribbon_has_no_group_cards() {
    for scale in [1.0_f32, 1.25, 1.5] {
        let h = window(Layout::Classic, scale, 1280.0, 720.0);
        assert!(
            sf_gui::ribbon::group_rects(&h.ctx).is_empty(),
            "x{scale}: the classic ribbon is drawn as it was"
        );
    }
}
