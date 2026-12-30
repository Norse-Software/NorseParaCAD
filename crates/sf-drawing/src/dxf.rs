//! A sheet as DXF: the lines of the views, the frame and title block, hatching as the lines it
//! is made of, and the text. A DXF carries geometry and text, not pen weights or paper, so this is
//! the one export that converts instead of copying the scene.

use indexmap::IndexMap;
use sf_dxf::DxfDocument;

use crate::fields::{Context, properties_for, resolve_field};
use crate::generate::State;
use crate::model::{Drawing, Sheet};
use crate::paint::{note_items, table_items};
use crate::projection::{BREAK, CUT, HIDDEN, OUTLINE, SMOOTH, VISIBLE};
use crate::scene::Item;

fn layer_of(kind: &str) -> &'static str {
    match kind {
        VISIBLE => "VIEW_VISIBLE",
        HIDDEN => "VIEW_HIDDEN",
        OUTLINE => "VIEW_OUTLINE",
        SMOOTH => "VIEW_TANGENT",
        BREAK => "VIEW_BREAK",
        CUT => "VIEW_SECTION",
        crate::threads::THREAD | crate::threads::THREAD_HIDDEN => "VIEW_THREAD",
        _ => "VIEW_VISIBLE",
    }
}

/// Text as R12 writes the signs a drawing uses: `%%c` is the diameter sign, `%%p` plus-minus and
/// `%%d` the degree sign, which every reader turns back into the sign.
fn dxf_text(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\u{00D8}' | '\u{2300}' => out.push_str("%%c"),
            '\u{00B1}' => out.push_str("%%p"),
            '\u{00B0}' => out.push_str("%%d"),
            c => out.push(c),
        }
    }
    out
}

/// Things drawn, as the entities a DXF has.
fn put(out: &mut DxfDocument, items: Vec<(&'static str, Item)>) {
    for (layer, item) in items {
        match item {
            Item::Line { a, b, .. } => out.line([a.0, a.1], [b.0, b.1], layer),
            Item::Path { points, .. } => {
                for w in points.windows(2) {
                    out.line([w[0].0, w[0].1], [w[1].0, w[1].1], layer);
                }
            }
            Item::Rect { a, b, .. } => {
                let corners = [(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)];
                for i in 0..4 {
                    let (p, q) = (corners[i], corners[(i + 1) % 4]);
                    out.line([p.0, p.1], [q.0, q.1], layer);
                }
            }
            Item::Polygon { points, .. } => {
                // closed by lines: an R12 file has no light polyline
                for (i, p) in points.iter().enumerate() {
                    let q = points[(i + 1) % points.len()];
                    out.line([p.0, p.1], [q.0, q.1], layer);
                }
            }
            Item::Ellipse { centre, rx, .. } => out.circle([centre.0, centre.1], rx, layer),
            Item::Text {
                text,
                at,
                height,
                align,
                ..
            } => out.text([at.0, at.1], height, &dxf_text(&text), layer, &align),
            Item::FillRect { .. } | Item::FillPath { .. } => {}
        }
    }
}

/// The sheet's lines as R12 DXF, in millimetres. Layers follow the line kinds, so visible and
/// hidden edges stay apart in whatever opens it.
pub fn sheet_dxf(
    doc: &Drawing,
    sheet: &Sheet,
    state: &State,
    ctx: &Context,
    model: &IndexMap<String, String>,
) -> DxfDocument {
    let mut out = DxfDocument::new();
    let (width, height) = sheet.extent();
    let border = doc.borders.get(&sheet.border);
    if let Some(b) = border {
        let (x0, y0, x1, y1) = b.frame(width, height);
        for (a, c) in [
            ((x0, y0), (x1, y0)),
            ((x1, y0), (x1, y1)),
            ((x1, y1), (x0, y1)),
            ((x0, y1), (x0, y0)),
        ] {
            out.line([a.0, a.1], [c.0, c.1], "BORDER");
        }
    }

    for view in &sheet.views {
        let Some(projection) = state.get(&view.id).and_then(|s| s.projection.as_ref()) else {
            continue;
        };
        // (what a broken-out section covers is not drawn under it)
        let covered = crate::fx::covered_lines(sheet, view, state);
        let drawn = covered.as_deref().unwrap_or(&projection.lines);
        let look = crate::viewstyle::ViewStyle::of(view);
        for line in drawn {
            // (threads the view leaves out on paper are left out of the DXF too)
            let thread = [crate::threads::THREAD, crate::threads::THREAD_HIDDEN]
                .contains(&line.kind.as_str());
            if thread && !look.draws_threads() {
                continue;
            }
            let layer = layer_of(&line.kind);
            let pts: Vec<[f64; 2]> = line
                .points
                .iter()
                .map(|(x, y)| [view.x + x, view.y + y])
                .collect();
            for w in pts.windows(2) {
                out.line(w[0], w[1], layer);
            }
        }
        // A DXF has no fills here, so hatching goes out as the lines it is made of, on its own
        // layer to be turned off easily.
        // (each cut region with its own pattern, angle and spacing: `crate::viewstyle`; a dot
        // goes out as a short line along its run)
        // (as before: no hatching where no pattern was resolved when the view was drawn)
        let resolved = !projection.hatch.is_empty() || !view.hatch_pattern.is_empty();
        for f in crate::viewstyle::fills(view, projection)
            .into_iter()
            .filter(|_| resolved)
        {
            for (a, b) in &f.lines {
                out.line(
                    [view.x + a.0, view.y + a.1],
                    [view.x + b.0, view.y + b.1],
                    "VIEW_HATCH",
                );
            }
            for p in &f.dots {
                out.line(
                    [view.x + p.0 - 0.1, view.y + p.1],
                    [view.x + p.0 + 0.1, view.y + p.1],
                    "VIEW_HATCH",
                );
            }
        }
    }

    let values = properties_for(doc, sheet, ctx, model);
    if let (Some(block), Some(b)) = (doc.title_blocks.get(&sheet.title_block), border) {
        let frame = b.frame(width, height);
        let origin = (frame.2 - block.width, frame.1);
        for l in &block.lines {
            out.line(
                [origin.0 + l[0], origin.1 + l[1]],
                [origin.0 + l[2], origin.1 + l[3]],
                "BORDER",
            );
        }
        for item in &block.fields {
            let content = resolve_field(item, &values, Some(sheet));
            if !content.is_empty() {
                out.text(
                    [origin.0 + item.x, origin.1 + item.y],
                    item.height,
                    &content,
                    "ANNOTATION",
                    &item.align,
                );
            }
        }
    }

    for view in &sheet.views {
        let Some(projection) = state.get(&view.id).and_then(|s| s.projection.as_ref()) else {
            continue;
        };
        if !view.label_visible {
            continue;
        }
        out.text(
            [view.x, view.y + projection.bounds.1 - 6.0],
            3.5,
            &view.label(),
            "ANNOTATION",
            "centre",
        );
    }

    // what is written on the sheet: the older kinds of note as their words, the newer ones and
    // the tables as the lines, circles and text they are drawn from
    for note in &sheet.annotations {
        let Some(view) = sheet.view(note.view) else {
            continue;
        };
        if note.whole_in_dxf() {
            // (a formatted note's fields are filled in from the title block's values)
            let note = crate::richnote::with_fields(note, &values);
            put(&mut out, note_items(doc, sheet, state, &note));
            continue;
        }
        if note.points.is_empty() || note.points[0].len() < 2 {
            continue;
        }
        let scale = doc.view_scale(sheet, view);
        let anchor = &note.points[0];
        let mut o = note.offset.clone();
        o.extend([0.0, 0.0]);
        out.text(
            [view.x + anchor[0] + o[0], view.y + anchor[1] + o[1]],
            3.5,
            &crate::fx::with_true_length(view, note).caption(scale),
            "ANNOTATION",
            "left",
        );
    }
    for table in &sheet.tables {
        put(&mut out, table_items(doc, sheet, state, table));
    }
    out
}
