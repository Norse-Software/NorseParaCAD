#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The words on a sheet stand on the baseline the sheet gives them. Anchored by the bottom of
//! their line they stood on its descent instead, higher than the sheet says, so that the part
//! number of a title block climbed into the label over it.

use eframe::egui::{self, Pos2};
use sf_bridge::Item;

#[test]
fn a_word_of_the_sheet_has_its_baseline_where_the_sheet_puts_it() {
    let ctx = egui::Context::default();
    let items = vec![
        Item::Text {
            text: "BH-0150".into(),
            at: (100.0, 50.0),
            height: 5.0,
            bold: true,
            align: "left".into(),
            colour: "#101010".into(),
        },
        Item::Text {
            text: "gypsy".into(),
            at: (100.0, 120.0),
            height: 3.0,
            bold: false,
            align: "centre".into(),
            colour: "#101010".into(),
        },
        Item::Text {
            text: "Ra 3.2".into(),
            at: (100.0, 200.0),
            height: 3.0,
            bold: false,
            align: "right".into(),
            colour: "#101010".into(),
        },
    ];
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        sf_gui::drawingui::paint_items(
            &painter,
            &items,
            &|p| Pos2::new(p[0] as f32, p[1] as f32),
            4.0,
        );
    });
    out.textures_delta.clear();
    let mut seen = 0;
    for clipped in &out.shapes {
        if let egui::epaint::Shape::Text(t) = &clipped.shape {
            let row = &t.galley.rows[0];
            // the baseline of the first glyph, on the screen
            let baseline = t.pos.y + row.pos.y + row.glyphs[0].pos.y;
            let want = match t.galley.text() {
                "BH-0150" => 50.0,
                "gypsy" => 120.0,
                _ => 200.0,
            };
            assert!(
                (baseline - want).abs() < 0.6,
                "{}: baseline at {baseline}, the sheet says {want}",
                t.galley.text()
            );
            // (the line ends where it should: the right end of a right aligned word is at x = 100)
            let width = t.galley.size().x;
            let want_x = match t.galley.text() {
                "BH-0150" => 100.0,
                "gypsy" => 100.0 - width / 2.0,
                _ => 100.0 - width,
            };
            assert!(
                (t.pos.x - want_x).abs() < 0.6,
                "{} at x {}",
                t.galley.text(),
                t.pos.x
            );
            seen += 1;
        }
    }
    assert_eq!(seen, 3);
}
