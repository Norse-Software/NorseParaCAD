//! The side panels' common parts (`theme::panel`, wave 2): the rows of one tree level stand in
//! one column whether they have an open/close arrow or not, a row is as high as the tree says it
//! is (the tree's scroll area counts rows by that height), and captions and empty states are in
//! the muted text colour of the look.
#![allow(clippy::unwrap_used)]

use eframe::egui;
use sf_gui::theme::{self, Look, Tokens, panel};

fn in_panel(t: &Tokens, f: impl FnMut(&mut egui::Ui)) {
    let ctx = egui::Context::default();
    sf_gui::fonts::install(&ctx);
    // (the fonts are there after a first frame; the theme asks for them)
    ctx.run_ui(egui::RawInput::default(), |_| {})
        .textures_delta
        .clear();
    theme::install(&ctx, t, false);
    let mut f = f;
    ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| f(ui));
    })
    .textures_delta
    .clear();
}

#[test]
fn rows_with_and_without_an_arrow_line_up_and_are_as_high_as_the_tree_counts() {
    for look in Look::ALL {
        for dark in [true, false] {
            let t = Tokens::of_dark(look, dark);
            let mut lefts = Vec::new();
            let mut heights = Vec::new();
            let mut counted = 0.0;
            in_panel(&t, |ui| {
                counted = panel::row_height(ui);
                for (arrow, depth) in [(true, 0), (false, 0), (true, 2), (false, 2)] {
                    let r = ui.horizontal(|ui| {
                        panel::indent(ui, depth);
                        if arrow {
                            panel::expander(ui, false);
                        } else {
                            panel::no_expander(ui);
                        }
                        let row = theme::paint::selectable_row(ui, false, "Extrusion1");
                        lefts.push((depth, row.rect.left()));
                    });
                    heights.push(r.response.rect.height());
                }
            });
            assert!(
                (lefts[0].1 - lefts[1].1).abs() < 0.5 && (lefts[2].1 - lefts[3].1).abs() < 0.5,
                "{look:?} dark {dark}: the names of a level stand in one column: {lefts:?}"
            );
            assert!(
                (lefts[2].1 - lefts[0].1 - 2.0 * panel::INDENT).abs() < 0.5,
                "a level is one indent: {lefts:?}"
            );
            assert!(counted >= sf_gui::icons::size::TREE);
            for h in heights {
                assert!(
                    (h - counted).abs() < 0.5,
                    "a row is {h} high, the tree counts {counted}"
                );
            }
        }
    }
}

#[test]
fn a_panel_title_is_bigger_than_a_section_caption() {
    let t = Tokens::of_dark(Look::Frost, true);
    let mut sizes = (0.0, 0.0, 0.0);
    in_panel(&t, |ui| {
        let title = panel::title(ui, "Model: Part1");
        let caption = panel::section(ui, "Components");
        panel::empty(ui, "None yet. Use Place to add a part.");
        let row = theme::paint::selectable_row(ui, false, "Extrusion1");
        sizes = (
            title.rect.height(),
            caption.rect.height(),
            row.rect.height(),
        );
    });
    let (title, caption, _) = sizes;
    assert!(
        title > caption,
        "the title {title} over the caption {caption}"
    );
}
